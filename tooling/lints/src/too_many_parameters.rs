use clippy_utils::diagnostics::span_lint;
use rustc_hir::def_id::DefId;
use rustc_hir::{ClosureKind, Expr, ExprKind, ImplItem, Item, ItemKind, Node, TraitItem};
use rustc_lint::{LateContext, LateLintPass};
use rustc_middle::ty::{Ty, TyKind};
use rustc_span::Span;

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags functions, methods, trait methods and closures bound to a name
    /// with more than 3 parameters. `self` and the GPUI context types
    /// (`Window`, `App`, `Context<_>`, `AsyncApp` and `AsyncWindowContext`,
    /// and their test forms) do not count, recognized by type. A tuple
    /// parameter counts as many times as it has elements.
    ///
    /// ### Why is this bad?
    ///
    /// Many parameters are hard to call correctly: the caller has to know
    /// what every argument is, in which order, and which combinations make
    /// sense. Values that belong together belong in a type of their own, and
    /// values the receiver already owns belong on a method of that type.
    ///
    /// The implementation of a trait method is not reported: its signature
    /// is the trait's, and the trait method itself is reported instead.
    /// `extern` functions are not reported either.
    pub TOO_MANY_PARAMETERS,
    Allow,
    "a function, method or named closure with more than 3 parameters"
}

pub(crate) struct TooManyParameters;

rustc_session::impl_lint_pass!(TooManyParameters => [TOO_MANY_PARAMETERS]);

/// The most parameters a function, method or named closure may have.
const MAX_PARAMETERS: usize = 3;

/// GPUI types that never count as parameters, recognized by type in the
/// `gpui` crate: the context a function runs in is not a value the caller
/// chooses among its arguments.
const EXEMPT_TYPES: &[&str] = &[
    "Window",
    "App",
    "Context",
    "AsyncApp",
    "AsyncWindowContext",
    "TestApp",
    "TestAppContext",
    "VisualTestContext",
    "VisualTestAppContext",
    "BenchAppContext",
    "BenchWindowContext",
    "HeadlessAppContext",
];

impl<'tcx> LateLintPass<'tcx> for TooManyParameters {
    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        if let ItemKind::Fn { ident, .. } = &item.kind {
            check_function(
                cx,
                item.owner_id.def_id.to_def_id(),
                "function",
                ident.name.as_str(),
                ident.span,
            );
        }
    }

    fn check_impl_item(&mut self, cx: &LateContext<'tcx>, impl_item: &'tcx ImplItem<'tcx>) {
        let def_id = impl_item.owner_id.def_id.to_def_id();
        // An implementation of a trait method has the trait's signature, so
        // the trait method is reported instead of every implementation.
        if cx.tcx.trait_item_of(def_id).is_some() {
            return;
        }
        check_function(
            cx,
            def_id,
            "method",
            impl_item.ident.name.as_str(),
            impl_item.ident.span,
        );
    }

    fn check_trait_item(&mut self, cx: &LateContext<'tcx>, trait_item: &'tcx TraitItem<'tcx>) {
        let def_id = trait_item.owner_id.def_id.to_def_id();
        check_function(
            cx,
            def_id,
            "trait method",
            trait_item.ident.name.as_str(),
            trait_item.ident.span,
        );
    }

    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if expr.span.from_expansion() {
            return;
        }
        let ExprKind::Closure(closure) = &expr.kind else {
            return;
        };
        if closure.kind != ClosureKind::Closure {
            return;
        }
        if !is_bound_to_name(cx, expr) {
            return;
        }
        // Count the closure's arguments from its tupled signature
        // directly: `signature_unclosure` panics on an `unsafe` closure
        // and on a signature whose first input is not a tuple.
        let ty = cx.typeck_results().node_type(expr.hir_id);
        let TyKind::Closure(_, subs) = ty.kind() else {
            return;
        };
        let sig = subs.as_closure().sig().skip_binder();
        let Some(first) = sig.inputs().first() else {
            return;
        };
        let TyKind::Tuple(parameters) = first.kind() else {
            return;
        };
        let count: usize = parameters.iter().map(|ty| count_type(cx, ty, None)).sum();
        report(cx, "closure", "", expr.span, count);
    }
}

fn check_function(cx: &LateContext<'_>, def_id: DefId, what: &str, name: &str, span: Span) {
    if span.from_expansion() {
        return;
    }
    if !is_function(cx, def_id) || is_extern(cx, def_id) {
        return;
    }
    let Some(count) = counted_parameters(cx, def_id) else {
        return;
    };
    report(cx, what, name, span, count);
}

fn report(cx: &LateContext<'_>, what: &str, name: &str, span: Span, count: usize) {
    if count <= MAX_PARAMETERS {
        return;
    }
    let whom = if name.is_empty() {
        what.to_string()
    } else {
        format!("{what} `{name}`")
    };
    span_lint(
        cx,
        TOO_MANY_PARAMETERS,
        span,
        format!(
            "{whom} has {count} parameters, limit {MAX_PARAMETERS}: \
             put values that belong together in a type of their own, \
             or make it a method on the type that owns them"
        ),
    );
}

/// The parameters of `def_id` that count, or `None` when they cannot be
/// read. A tuple counts as many times as it has elements (recursively), so
/// a tuple cannot smuggle parameters past the limit.
fn counted_parameters(cx: &LateContext<'_>, def_id: DefId) -> Option<usize> {
    let sig = cx.tcx.fn_sig(def_id).instantiate_identity();
    let inputs = sig.inputs().skip_binder();
    let counted = inputs
        .iter()
        .enumerate()
        .filter(|(index, _ty)| !(*index == 0 && has_self_parameter(cx, def_id)))
        .map(|(_index, ty)| count_type(cx, *ty, Some(def_id)))
        .sum();
    Some(counted)
}

fn count_type<'tcx>(cx: &LateContext<'tcx>, ty: Ty<'tcx>, owner: Option<DefId>) -> usize {
    let ty = cx
        .tcx
        .try_normalize_erasing_regions(cx.typing_env(), ty)
        .unwrap_or(ty);
    if let TyKind::Tuple(elements) = ty.kind() {
        if elements.is_empty() {
            return 1;
        }
        return elements
            .iter()
            .map(|element| count_type(cx, element, owner))
            .sum();
    }
    if is_exempt_type(cx, ty, owner) { 0 } else { 1 }
}

fn is_exempt_type<'tcx>(cx: &LateContext<'tcx>, ty: Ty<'tcx>, owner: Option<DefId>) -> bool {
    use rustc_middle::ty::{AliasTyKind, ClauseKind, PredicatePolarity};

    let peeled = ty.peel_refs();
    if let Some(adt) = peeled.ty_adt_def() {
        if cx.tcx.crate_name(adt.did().krate).as_str() == "gpui"
            && EXEMPT_TYPES.contains(&cx.tcx.item_name(adt.did()).as_str())
        {
            return true;
        }
    }
    // A generic context: `impl AppContext`, `&mut impl AppContext` or a
    // type parameter bounded by `gpui::AppContext` is the same context,
    // written without naming a concrete type.
    match peeled.kind() {
        TyKind::Alias(AliasTyKind::Opaque, alias) => cx
            .tcx
            .explicit_item_self_bounds(alias.def_id)
            .skip_binder()
            .iter()
            .any(|(predicate, _)| {
                matches!(
                    predicate.kind().skip_binder(),
                    ClauseKind::Trait(trait_predicate)
                        if is_gpui_app_context_trait(cx, trait_predicate.trait_ref.def_id)
                            && trait_predicate.polarity == PredicatePolarity::Positive
                )
            }),
        TyKind::Param(_param) => {
            let Some(owner) = owner else {
                return false;
            };
            let mut current = Some(owner);
            while let Some(def_id) = current {
                let preds = cx.tcx.predicates_of(def_id);
                current = preds.parent;
                if preds.predicates.iter().any(|(predicate, _)| {
                    matches!(
                        predicate.kind().skip_binder(),
                        ClauseKind::Trait(trait_predicate)
                            if is_gpui_app_context_trait(cx, trait_predicate.trait_ref.def_id)
                                && trait_predicate.polarity == PredicatePolarity::Positive
                                && trait_predicate.self_ty() == peeled
                    )
                }) {
                    return true;
                }
            }
            false
        }
        _ => false,
    }
}

fn is_gpui_app_context_trait(cx: &LateContext<'_>, trait_def_id: DefId) -> bool {
    cx.tcx.crate_name(trait_def_id.krate).as_str() == "gpui"
        && cx.tcx.item_name(trait_def_id).as_str() == "AppContext"
}

fn is_function(cx: &LateContext<'_>, def_id: DefId) -> bool {
    cx.tcx
        .opt_associated_item(def_id)
        .is_none_or(|item| item.is_fn())
}

/// Whether the definition is an `extern` function: its ABI is not ours to
/// change, so its parameters are not reported.
fn is_extern(cx: &LateContext<'_>, def_id: DefId) -> bool {
    use rustc_abi::ExternAbi;

    let sig = cx.tcx.fn_sig(def_id).instantiate_identity();
    sig.abi() != ExternAbi::Rust
}

fn has_self_parameter(cx: &LateContext<'_>, def_id: DefId) -> bool {
    cx.tcx
        .opt_associated_item(def_id)
        .is_some_and(|item| item.is_method())
}

/// Whether the closure is the value of a name: a `let` binding, an
/// assignment to a place, or a field of a struct literal. A closure passed
/// to a call or returned from another closure is not bound to a name here.
fn is_bound_to_name(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    let mut child_id = expr.hir_id;
    for (parent_id, node) in cx.tcx.hir_parent_iter(expr.hir_id) {
        match parent_decision(node, child_id) {
            ParentDecision::Bound => return true,
            ParentDecision::Climb => {}
            ParentDecision::NotBound => return false,
        }
        child_id = parent_id;
    }
    false
}

enum ParentDecision {
    Bound,
    Climb,
    NotBound,
}

fn parent_decision(node: Node<'_>, child_id: rustc_hir::HirId) -> ParentDecision {
    match node {
        Node::LetStmt(_) | Node::ExprField(_) => ParentDecision::Bound,
        Node::Expr(parent) => expr_parent_decision(parent, child_id),
        _ => ParentDecision::NotBound,
    }
}

fn expr_parent_decision(parent: &Expr<'_>, child_id: rustc_hir::HirId) -> ParentDecision {
    match &parent.kind {
        ExprKind::DropTemps(_) | ExprKind::Use(..) | ExprKind::AddrOf(_, _, _) => {
            ParentDecision::Climb
        }
        ExprKind::Block(block, _) if block.expr.is_some_and(|tail| tail.hir_id == child_id) => {
            ParentDecision::Climb
        }
        ExprKind::Assign(_, rhs, _) if rhs.hir_id == child_id => ParentDecision::Bound,
        _ => ParentDecision::NotBound,
    }
}
