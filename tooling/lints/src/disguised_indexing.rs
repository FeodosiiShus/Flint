use clippy_utils::diagnostics::span_lint_and_then;
use clippy_utils::macros::{find_assert_args, is_panic, macro_backtrace, span_is_local};
use clippy_utils::ty::deref_chain;
use clippy_utils::visitors::for_each_value_source;
use clippy_utils::{
    expr_or_init, fn_def_id, is_from_proc_macro, is_inside_always_const_context, is_none_expr,
    is_none_pattern, sym,
};
use rustc_ast::ast::LitKind;
use rustc_errors::MultiSpan;
use rustc_hir::attrs::CfgEntry;
use rustc_hir::def_id::DefId;
use rustc_hir::{
    Arm, BinOpKind, Block, Expr, ExprKind, HirId, LangItem, LetStmt, MatchSource, Pat, PatKind,
    StmtKind, UnOp, find_attr,
};
use rustc_lint::{LateContext, LateLintPass};
use rustc_middle::ty::Ty;
use rustc_span::{Span, Symbol};
use std::ops::ControlFlow;

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags code that panics when an element is missing, like `items[i]` and
    /// `text[a..b]` do, but is written in a form that Clippy's
    /// `indexing_slicing`, `string_slice` and `unwrap_used` don't report:
    ///
    /// * a lookup by index, range or key (`get`, `first`, `split_at_checked`,
    ///   `front`, `Iterator::nth`, ...) whose `None` is turned into a panic by
    ///   `expect`, a closure, `let ... else`, `if let ... else`, `match` or an
    ///   `is_none` check;
    /// * a slice pattern such as `[first, ..]` with a panic for a slice that is too short;
    /// * `[]` on a type other than a slice, an array, a `Vec` or a string, and
    ///   `Index::index` called as a function;
    /// * `split_at`, and `get_unchecked` and its relatives.
    ///
    /// A lookup counts only on a string, a slice, an array, a collection of
    /// std, or a type that has an `Index` implementation itself. Methods are
    /// resolved by definition, so `OnceCell::get` or a `get` of a type without
    /// `[]` is left alone. The lint looks through adapters such as `copied`,
    /// `map` and `ok_or`, and through immutable local bindings.
    ///
    /// An arm that ends in `return`, `continue`, `break` or an exit of the
    /// process doesn't panic. Constants and code from macros of other crates
    /// are not checked, and neither is what no build of the app contains: tests,
    /// examples, benches, and code whose `cfg` needs `test` or the feature
    /// `test-support` or `bench-support`.
    ///
    /// ### Why is this bad?
    ///
    /// A panic ends the whole app, with every window in it.
    pub DISGUISED_INDEXING,
    Warn,
    "code that panics on a missing element, like indexing does, in a form that Clippy doesn't see"
}

pub(crate) struct DisguisedIndexing;

rustc_session::impl_lint_pass!(DisguisedIndexing => [DISGUISED_INDEXING]);

/// Methods that give an `Option` or a `Result` for a position or a key.
const LOOKUPS: &[&str] = &[
    "back",
    "back_mut",
    "first",
    "first_chunk",
    "first_chunk_mut",
    "first_entry",
    "first_key_value",
    "first_mut",
    "front",
    "front_mut",
    "get",
    "get_disjoint_mut",
    "get_full",
    "get_full_mut",
    "get_index",
    "get_index_mut",
    "get_key_value",
    "get_mut",
    "last",
    "last_chunk",
    "last_chunk_mut",
    "last_entry",
    "last_key_value",
    "last_mut",
    "split_at_checked",
    "split_at_mut_checked",
    "split_first",
    "split_first_chunk",
    "split_first_chunk_mut",
    "split_first_mut",
    "split_last",
    "split_last_chunk",
    "split_last_chunk_mut",
    "split_last_mut",
];

/// Methods of `Option` and `Result`, two of them from anyhow, that leave a missing element missing.
const ADAPTERS: &[&str] = &[
    "and_then",
    "as_deref",
    "as_deref_mut",
    "as_mut",
    "as_ref",
    "clone",
    "cloned",
    "context",
    "copied",
    "filter",
    "flatten",
    "inspect",
    "inspect_err",
    "map",
    "map_err",
    "ok",
    "ok_or",
    "ok_or_else",
    "with_context",
    "zip",
];

/// Methods of `Option` and `Result` that give `None` when their argument does.
const TAKES_RESULT_OF_ARGUMENT: &[&str] = &["and_then", "or", "or_else", "zip"];

/// Methods of `Option` and `Result` that call their first argument when there is no element.
const CALLS_ARGUMENT_WHEN_MISSING: &[&str] =
    &["map_or_else", "ok_or_else", "or_else", "unwrap_or_else"];

const HELP_FOR_TEXT: &str = "handle the missing text with `let Some(..) = .. else { return .. }`, \
     `?` or `unwrap_or_default()`, or use `char_indices`, `strip_prefix` or `split_once` instead of \
     cutting at a computed index";

const HELP_FOR_ELEMENTS: &str = "handle the missing element with \
     `let Some(..) = .. else { return .. }`, `?` or `unwrap_or_default()`, or iterate instead of \
     using an index";

impl<'tcx> LateLintPass<'tcx> for DisguisedIndexing {
    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if !span_is_local(expr.span) {
            return;
        }
        let finding = match &expr.kind {
            ExprKind::Index(container, index, _) => {
                check_index_operator(cx, expr, container, index)
            }
            ExprKind::MethodCall(..) | ExprKind::Call(..) => {
                Call::of(cx, expr).and_then(|call| check_call(cx, expr, call))
            }
            ExprKind::If(condition, then, otherwise) => check_if(cx, condition, then, *otherwise),
            ExprKind::Match(scrutinee, arms, MatchSource::Normal) => {
                check_match(cx, scrutinee, arms)
            }
            _ => None,
        };
        if let Some(finding) = finding {
            report(cx, expr, finding);
        }
    }

    fn check_local(&mut self, cx: &LateContext<'tcx>, local: &'tcx LetStmt<'tcx>) {
        if span_is_local(local.span)
            && let Some(init) = local.init
            && let Some(otherwise) = local.els
            && let Some(lookup) = lookup_that_pattern_needs(cx, local.pat, init)
            && let Some(panic) = panic_in_block(cx, otherwise)
        {
            report(cx, init, lookup.panics_at(panic));
        }
    }
}

struct Finding {
    span: MultiSpan,
    message: String,
    help: String,
}

fn report<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>, finding: Finding) {
    if is_outside_the_app(cx, expr.hir_id)
        || is_inside_always_const_context(cx.tcx, expr.hir_id)
        || is_from_proc_macro(cx, expr)
    {
        return;
    }
    span_lint_and_then(
        cx,
        DISGUISED_INDEXING,
        finding.span,
        finding.message,
        |diagnostic| {
            diagnostic.help(finding.help);
        },
    );
}

/// Features that only tests and benches turn on.
const FEATURES_OUTSIDE_THE_APP: &[&str] = &["bench-support", "test-support"];

/// Whether no build of the app contains the code at `id`. CI compiles the crates with the features
/// for tests, so such code isn't only in the builds of the tests.
fn is_outside_the_app(cx: &LateContext<'_>, id: HirId) -> bool {
    // A build of the tests is skipped as a whole, because a helper in it can lack an attribute.
    // The code of the app is in the build without the tests too, and is checked there.
    cx.tcx.sess.is_test_crate()
        || is_example_or_bench(cx)
        || std::iter::once(id)
            .chain(cx.tcx.hir_parent_id_iter(id))
            .any(|id| has_condition_outside_the_app(cx, id))
}

/// Whether the root of the crate is `examples/name.rs` or `examples/name/main.rs`, or the same in
/// `benches`.
fn is_example_or_bench(cx: &LateContext<'_>) -> bool {
    let root = cx.tcx.sess.local_crate_source_file();
    root.as_ref()
        .and_then(|root| root.local_path())
        .is_some_and(|root| {
            root.ancestors()
                .skip(1)
                .take(2)
                .any(|folder| folder.ends_with("examples") || folder.ends_with("benches"))
        })
}

fn has_condition_outside_the_app(cx: &LateContext<'_>, id: HirId) -> bool {
    find_attr!(cx.tcx.hir_attrs(id), CfgTrace(conditions) => conditions).is_some_and(|conditions| {
        conditions
            .iter()
            .any(|(condition, _)| is_never_in_the_app(condition))
    })
}

/// Whether a condition is false in the app, whatever the settings are that don't belong to tests.
fn is_never_in_the_app(condition: &CfgEntry) -> bool {
    match condition {
        CfgEntry::Any(parts, _) => parts.iter().all(is_never_in_the_app),
        CfgEntry::All(parts, _) => parts.iter().any(is_never_in_the_app),
        CfgEntry::NameValue { name, value, .. } => match value {
            None => *name == sym::test,
            Some(value) => {
                name.as_str() == "feature" && FEATURES_OUTSIDE_THE_APP.contains(&value.as_str())
            }
        },
        CfgEntry::Not(..) | CfgEntry::Bool(..) | CfgEntry::Version(..) => false,
    }
}

/// A call of a function or a method. `first` is the receiver of a method.
#[derive(Clone, Copy)]
struct Call<'tcx> {
    function: DefId,
    name: Symbol,
    first: &'tcx Expr<'tcx>,
    others: &'tcx [Expr<'tcx>],
}

impl<'tcx> Call<'tcx> {
    fn of(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) -> Option<Self> {
        let (first, others) = match &expr.kind {
            ExprKind::MethodCall(_, receiver, arguments, _) => (*receiver, *arguments),
            ExprKind::Call(_, arguments) => arguments.split_first()?,
            _ => return None,
        };
        let function = fn_def_id(cx, expr)?;
        Some(Self {
            function,
            name: cx.tcx.opt_item_name(function)?,
            first,
            others,
        })
    }

    fn is_one_of(&self, names: &[&str]) -> bool {
        names.contains(&self.name.as_str())
    }

    fn is_on_option_or_result(&self, cx: &LateContext<'tcx>) -> bool {
        let ty = cx.typeck_results().expr_ty(self.first).peel_refs();
        ty.ty_adt_def().is_some_and(|definition| {
            matches!(
                cx.tcx.get_diagnostic_name(definition.did()),
                Some(sym::Option | sym::Result)
            )
        })
    }

    /// The type whose own `impl` block, not that of a trait, has the method.
    fn type_with_method(&self, cx: &LateContext<'tcx>) -> Option<Ty<'tcx>> {
        let implementation = cx.tcx.inherent_impl_of_assoc(self.function)?;
        Some(cx.tcx.type_of(implementation).instantiate_identity())
    }

    fn is_method_of_iterator(&self, cx: &LateContext<'tcx>) -> bool {
        cx.tcx.trait_of_assoc(self.function).is_some_and(|name| {
            cx.tcx.is_diagnostic_item(sym::Iterator, name)
                || cx.tcx.is_diagnostic_item(sym::DoubleEndedIterator, name)
        })
    }

    fn as_lookup(&self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) -> Option<Lookup<'tcx>> {
        let mut in_text = false;
        let is_lookup = if self.is_one_of(LOOKUPS) {
            self.type_with_method(cx).is_some_and(|ty| {
                in_text = ty.is_str();
                has_elements(cx, ty)
            })
        } else {
            let takes_position = self.is_one_of(&["nth", "nth_back"])
                || (self.is_one_of(&["next"])
                    && Call::of(cx, self.first).is_some_and(|skip| {
                        skip.is_one_of(&["skip"]) && skip.is_method_of_iterator(cx)
                    }));
            takes_position && self.is_method_of_iterator(cx)
        };
        is_lookup.then_some(Lookup {
            expr,
            in_text,
            position: None,
        })
    }
}

/// Whether `[]` works on the type itself, or it is one of the collections of std without `[]`.
fn has_elements<'tcx>(cx: &LateContext<'tcx>, ty: Ty<'tcx>) -> bool {
    let has_index = cx
        .tcx
        .lang_items()
        .index_trait()
        .is_some_and(|index| cx.tcx.non_blanket_impls_for_ty(index, ty).next().is_some());
    has_index
        || ty.ty_adt_def().is_some_and(|definition| {
            matches!(
                cx.tcx.get_diagnostic_name(definition.did()),
                Some(sym::HashSet | sym::BTreeSet | sym::LinkedList)
            )
        })
}

#[derive(Clone, Copy)]
struct Lookup<'tcx> {
    expr: &'tcx Expr<'tcx>,
    in_text: bool,
    /// Where the lookup is in the tuple that is matched, if it is in one.
    position: Option<usize>,
}

impl Lookup<'_> {
    fn panics_at(&self, panic: Span) -> Finding {
        let lookup = self.expr.span;
        let span = if panic.contains(lookup) {
            MultiSpan::from_span(panic)
        } else {
            MultiSpan::from_spans(vec![lookup, panic])
        };
        let help = if self.in_text {
            HELP_FOR_TEXT
        } else {
            HELP_FOR_ELEMENTS
        };
        Finding {
            span,
            message: "this panics when the element is missing, like indexing does".to_owned(),
            help: help.to_owned(),
        }
    }
}

/// Finds the lookup whose missing element makes the value of `expr` a `None` or an `Err`.
fn find_lookup<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) -> Option<Lookup<'tcx>> {
    for_each_value_source(expr, &mut |source| match lookup_behind_value(cx, source) {
        Some(lookup) => ControlFlow::Break(lookup),
        None => ControlFlow::Continue(()),
    })
    .break_value()
}

fn lookup_behind_value<'tcx>(
    cx: &LateContext<'tcx>,
    expr: &'tcx Expr<'tcx>,
) -> Option<Lookup<'tcx>> {
    let init = expr_or_init(cx, expr);
    if init.hir_id != expr.hir_id {
        return find_lookup(cx, init);
    }
    let call = Call::of(cx, expr)?;
    if let Some(lookup) = call.as_lookup(cx, expr) {
        return Some(lookup);
    }
    if !call.is_on_option_or_result(cx) {
        return None;
    }
    if call.is_one_of(ADAPTERS)
        && let Some(lookup) = find_lookup(cx, call.first)
    {
        return Some(lookup);
    }
    if !call.is_one_of(TAKES_RESULT_OF_ARGUMENT) {
        return None;
    }
    let argument = call.others.first()?;
    find_lookup(cx, body_of_closure(cx, argument).unwrap_or(argument))
}

fn body_of_closure<'tcx>(
    cx: &LateContext<'tcx>,
    expr: &'tcx Expr<'tcx>,
) -> Option<&'tcx Expr<'tcx>> {
    match &expr.kind {
        ExprKind::Closure(closure) => Some(cx.tcx.hir_body(closure.body).value),
        _ => None,
    }
}

/// The lookups that a `match`, `if let` or `let ... else` takes apart: several if it is a tuple.
/// A pattern such as `[first, ..]` is a lookup too, of the elements of the slice itself.
fn lookups_in<'a, 'tcx>(
    cx: &LateContext<'tcx>,
    scrutinee: &'tcx Expr<'tcx>,
    mut patterns: impl Iterator<Item = &'a Pat<'a>>,
) -> Vec<Lookup<'tcx>> {
    let is_slice = cx
        .typeck_results()
        .expr_ty(scrutinee)
        .peel_refs()
        .is_slice();
    if is_slice && patterns.any(names_elements) {
        return vec![Lookup {
            expr: scrutinee,
            in_text: false,
            position: None,
        }];
    }
    let ExprKind::Tup(elements) = &scrutinee.kind else {
        return find_lookup(cx, scrutinee).into_iter().collect();
    };
    elements
        .iter()
        .enumerate()
        .filter_map(|(position, element)| {
            Some(Lookup {
                position: Some(position),
                ..find_lookup(cx, element)?
            })
        })
        .collect()
}

fn names_elements(pattern: &Pat<'_>) -> bool {
    match &pattern.kind {
        PatKind::Slice(before, _, after) => !(before.is_empty() && after.is_empty()),
        PatKind::Ref(inner, _, _) => names_elements(inner),
        PatKind::Or(alternatives) => alternatives.iter().any(names_elements),
        _ => false,
    }
}

/// Whether a missing element matches `pattern`. In a tuple, the element is at `position`.
fn accepts_missing(cx: &LateContext<'_>, pattern: &Pat<'_>, position: Option<usize>) -> bool {
    match &pattern.kind {
        PatKind::Wild | PatKind::Binding(_, _, _, None) => true,
        PatKind::Binding(_, _, _, Some(inner))
        | PatKind::Ref(inner, _, _)
        | PatKind::Box(inner)
        | PatKind::Deref(inner) => accepts_missing(cx, inner, position),
        PatKind::Or(alternatives) => alternatives
            .iter()
            .any(|alternative| accepts_missing(cx, alternative, position)),
        PatKind::Slice(before, _, after) => before.is_empty() && after.is_empty(),
        PatKind::Tuple(elements, rest) if let Some(position) = position => {
            // `..` stands for the elements between those before it and those after it. Without the
            // length of the tuple, an element after it isn't found and counts as accepted.
            let is_before_rest = rest.as_opt_usize().is_none_or(|rest| position < rest);
            let element = elements.get(position).filter(|_| is_before_rest);
            element.is_none_or(|element| accepts_missing(cx, element, None))
        }
        PatKind::TupleStruct(path, _, _) => cx
            .qpath_res(path, pattern.hir_id)
            .opt_def_id()
            .and_then(|constructor| cx.tcx.opt_parent(constructor))
            .is_some_and(|variant| cx.tcx.is_lang_item(variant, LangItem::ResultErr)),
        _ => is_none_pattern(cx, pattern),
    }
}

/// The lookup without whose element `pattern` doesn't match.
fn lookup_that_pattern_needs<'tcx>(
    cx: &LateContext<'tcx>,
    pattern: &Pat<'_>,
    scrutinee: &'tcx Expr<'tcx>,
) -> Option<Lookup<'tcx>> {
    lookups_in(cx, scrutinee, std::iter::once(pattern))
        .into_iter()
        .find(|lookup| !accepts_missing(cx, pattern, lookup.position))
}

fn check_match<'tcx>(
    cx: &LateContext<'tcx>,
    scrutinee: &'tcx Expr<'tcx>,
    arms: &'tcx [Arm<'tcx>],
) -> Option<Finding> {
    lookups_in(cx, scrutinee, arms.iter().map(|arm| arm.pat))
        .into_iter()
        .find_map(|lookup| {
            let arm = arms
                .iter()
                .find(|arm| arm.guard.is_none() && accepts_missing(cx, arm.pat, lookup.position))?;
            Some(lookup.panics_at(panic_at_end(cx, arm.body)?))
        })
}

fn check_if<'tcx>(
    cx: &LateContext<'tcx>,
    condition: &'tcx Expr<'tcx>,
    then: &'tcx Expr<'tcx>,
    otherwise: Option<&'tcx Expr<'tcx>>,
) -> Option<Finding> {
    let (lookup, value) = condition_when_missing(cx, condition)?;
    let branch = if value { then } else { otherwise? };
    Some(lookup.panics_at(panic_at_end(cx, branch)?))
}

/// The lookup that a condition checks, and the value of the condition if the element is missing.
fn condition_when_missing<'tcx>(
    cx: &LateContext<'tcx>,
    condition: &'tcx Expr<'tcx>,
) -> Option<(Lookup<'tcx>, bool)> {
    match &condition.kind {
        ExprKind::DropTemps(inner) => condition_when_missing(cx, inner),
        ExprKind::Unary(UnOp::Not, inner) => {
            condition_when_missing(cx, inner).map(|(lookup, value)| (lookup, !value))
        }
        ExprKind::Binary(operator, left, right) => {
            // One side decides about the whole condition only with this value.
            let deciding = match operator.node {
                BinOpKind::And => false,
                BinOpKind::Or => true,
                _ => return None,
            };
            [left, right]
                .into_iter()
                .filter_map(|side| condition_when_missing(cx, side))
                .find(|(_, value)| *value == deciding)
        }
        ExprKind::Let(binding) => lookup_that_pattern_needs(cx, binding.pat, binding.init)
            .map(|lookup| (lookup, false))
            .or_else(|| {
                let lookup = find_lookup(cx, binding.init)?;
                Some((lookup, true))
            }),
        ExprKind::MethodCall(..) => {
            let call = Call::of(cx, condition)?;
            let value = match call.name.as_str() {
                "is_none" | "is_none_or" | "is_err" => true,
                "is_some" | "is_some_and" | "is_ok" | "is_ok_and" => false,
                _ => return None,
            };
            if !call.is_on_option_or_result(cx) {
                return None;
            }
            find_lookup(cx, call.first).map(|lookup| (lookup, value))
        }
        _ => None,
    }
}

/// Where `expr` panics, if it does so whenever it is run to its end. An early `return` before the
/// panic doesn't change that, a panic in only one branch of an `if` does.
fn panic_at_end<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) -> Option<Span> {
    for call in macro_backtrace(expr.span) {
        let is_failing_assert = || {
            cx.tcx.is_diagnostic_item(sym::assert_macro, call.def_id)
                && find_assert_args(cx, expr, call.expn).is_some_and(|(condition, _)| {
                    matches!(&condition.kind, ExprKind::Lit(literal) if literal.node == LitKind::Bool(false))
                })
        };
        if is_panicking_macro(cx, call.def_id) || is_failing_assert() {
            return Some(expr.span.source_callsite());
        }
    }
    match &expr.kind {
        ExprKind::DropTemps(inner) => panic_at_end(cx, inner),
        ExprKind::Block(block, _) => panic_in_block(cx, block),
        ExprKind::If(_, then, Some(otherwise)) => {
            panic_at_end(cx, then)?;
            panic_at_end(cx, otherwise)
        }
        ExprKind::MethodCall(segment, receiver, _, _)
            if matches!(segment.ident.as_str(), "expect" | "unwrap")
                && is_none_expr(cx, receiver) =>
        {
            Some(expr.span)
        }
        ExprKind::Call(..) | ExprKind::MethodCall(..) => {
            let function = fn_def_id(cx, expr)?;
            let panics = is_helper_that_panics(cx, function)
                || matches!(
                    cx.tcx.def_path_str(function).as_str(),
                    "std::hint::unreachable_unchecked"
                        | "std::panic::panic_any"
                        | "std::panic::resume_unwind"
                );
            panics.then_some(expr.span)
        }
        _ => None,
    }
}

fn panic_in_block<'tcx>(cx: &LateContext<'tcx>, block: &'tcx Block<'tcx>) -> Option<Span> {
    block
        .stmts
        .iter()
        .filter_map(|statement| match statement.kind {
            StmtKind::Expr(expr) | StmtKind::Semi(expr) => Some(expr),
            _ => None,
        })
        .chain(block.expr)
        .find_map(|expr| panic_at_end(cx, expr))
}

/// Whether `function` is one like `fn missing() -> ! { panic!("missing") }` in the same crate.
fn is_helper_that_panics(cx: &LateContext<'_>, function: DefId) -> bool {
    let signature = cx.tcx.fn_sig(function).skip_binder();
    if !signature.output().skip_binder().is_never() {
        return false;
    }
    let body = function
        .as_local()
        .and_then(|function| cx.tcx.hir_maybe_body_owned_by(function));
    let mut last = body.map(|body| body.value);
    while let Some(expr) = last {
        if macro_backtrace(expr.span).any(|call| is_panicking_macro(cx, call.def_id)) {
            return true;
        }
        last = match &expr.kind {
            ExprKind::DropTemps(inner) => Some(inner),
            ExprKind::Block(block, _) => block.expr.or_else(|| match block.stmts.last()?.kind {
                StmtKind::Expr(expr) | StmtKind::Semi(expr) => Some(expr),
                _ => None,
            }),
            _ => None,
        };
    }
    false
}

fn is_panicking_macro(cx: &LateContext<'_>, definition: DefId) -> bool {
    is_panic(cx, definition)
        || cx.tcx.get_diagnostic_name(definition).is_some_and(|name| {
            matches!(
                name.as_str(),
                "todo_macro" | "unimplemented_macro" | "unreachable_macro"
            )
        })
}

fn check_call<'tcx>(
    cx: &LateContext<'tcx>,
    expr: &'tcx Expr<'tcx>,
    call: Call<'tcx>,
) -> Option<Finding> {
    if call.is_one_of(&["expect", "unwrap", "unwrap_unchecked"]) {
        if !call.is_on_option_or_result(cx) {
            return None;
        }
        return Some(find_lookup(cx, call.first)?.panics_at(expr.span));
    }
    if call.is_one_of(CALLS_ARGUMENT_WHEN_MISSING) {
        if !call.is_on_option_or_result(cx) {
            return None;
        }
        let when_missing = body_of_closure(cx, call.others.first()?)?;
        let panic = panic_at_end(cx, when_missing)?;
        return Some(find_lookup(cx, call.first)?.panics_at(panic));
    }
    if call.is_one_of(&["index", "index_mut"]) {
        let index = call.others.first()?;
        return is_trait_of_index(cx, call.function)
            .then(|| indexing_finding(cx, expr, index))
            .flatten();
    }
    check_panicking_method(cx, expr, call)
}

/// `split_at` and the unchecked methods, which strings and slices have a checked twin for.
fn check_panicking_method<'tcx>(
    cx: &LateContext<'tcx>,
    expr: &'tcx Expr<'tcx>,
    call: Call<'tcx>,
) -> Option<Finding> {
    let name = call.name.as_str();
    let (checked, is_unchecked) = match name {
        "split_at" => ("split_at_checked", false),
        "split_at_mut" => ("split_at_mut_checked", false),
        "split_at_unchecked" => ("split_at_checked", true),
        "split_at_mut_unchecked" => ("split_at_mut_checked", true),
        "get_unchecked" => ("get", true),
        "get_unchecked_mut" => ("get_mut", true),
        "get_disjoint_unchecked_mut" => ("get_disjoint_mut", true),
        _ => return None,
    };
    let ty = call.type_with_method(cx)?;
    if !has_elements(cx, ty) {
        return None;
    }
    let message = if is_unchecked {
        format!("`{name}` accesses foreign memory when the index is wrong")
    } else if ty.is_str() {
        format!("`{name}` panics when the index is out of bounds or inside a character")
    } else {
        format!("`{name}` panics when the index is out of bounds")
    };
    let help = if ty.is_str() {
        HELP_FOR_TEXT
    } else {
        HELP_FOR_ELEMENTS
    };
    Some(Finding {
        span: expr.span.into(),
        message,
        help: format!("use `{checked}` and {help}"),
    })
}

fn is_trait_of_index(cx: &LateContext<'_>, method: DefId) -> bool {
    let items = cx.tcx.lang_items();
    cx.tcx.trait_of_assoc(method).is_some_and(|name| {
        items.index_trait() == Some(name) || items.index_mut_trait() == Some(name)
    })
}

fn check_index_operator<'tcx>(
    cx: &LateContext<'tcx>,
    expr: &'tcx Expr<'tcx>,
    container: &'tcx Expr<'tcx>,
    index: &'tcx Expr<'tcx>,
) -> Option<Finding> {
    // Slices and arrays have no method for it, and Clippy reports them.
    let method = cx.typeck_results().type_dependent_def_id(expr.hir_id)?;
    let ty = cx.typeck_results().expr_ty_adjusted(container);
    if deref_chain(cx, ty).any(|ty| ty.is_str() || ty.is_slice() || ty.is_array()) {
        return None;
    }

    // Reading JSON gives `Null` when the key or the index is missing.
    let is_json = ty.peel_refs().ty_adt_def().is_some_and(|definition| {
        let crate_name = cx.tcx.crate_name(definition.did().krate);
        matches!(crate_name.as_str(), "serde_json" | "serde_json_lenient")
            && cx.tcx.item_name(definition.did()).as_str() == "Value"
    });
    let is_read = cx.tcx.trait_of_assoc(method) == cx.tcx.lang_items().index_trait();
    if is_json && is_read {
        return None;
    }

    indexing_finding(cx, expr, index)
}

fn indexing_finding<'tcx>(
    cx: &LateContext<'tcx>,
    expr: &'tcx Expr<'tcx>,
    index: &'tcx Expr<'tcx>,
) -> Option<Finding> {
    let is_full_range = cx
        .typeck_results()
        .expr_ty(index)
        .ty_adt_def()
        .is_some_and(|definition| cx.tcx.is_lang_item(definition.did(), LangItem::RangeFull));
    if is_full_range {
        return None;
    }
    Some(Finding {
        span: expr.span.into(),
        message: "indexing panics when the element is missing".to_owned(),
        help: format!("use `get` and {HELP_FOR_ELEMENTS}"),
    })
}
