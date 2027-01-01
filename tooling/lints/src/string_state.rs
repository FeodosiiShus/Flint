use clippy_utils::diagnostics::span_lint;
use clippy_utils::macros::macro_backtrace;
use clippy_utils::sym;
use rustc_ast::ast::LitKind;
use rustc_hir::{BinOpKind, Expr, ExprKind, MatchSource, Pat, PatExprKind, PatKind, QPath, UnOp};
use rustc_lint::{LateContext, LateLintPass};
use rustc_middle::ty::Ty;
use rustc_span::Span;

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a string compared with a literal with `==`, `!=`, `match` or
    /// `matches!`, where the value is a field, variable or method named
    /// `status`, `state`, `kind`, `phase` or `mode`, as in
    /// `status == "running"`.
    ///
    /// ### Why is this bad?
    ///
    /// A stringly-typed state hides the set of values it can hold: typos
    /// compile, and other code cannot tell from the type which cases exist.
    /// An enum with serde, read once where the data arrives and with a
    /// variant for unknown values, names the cases and lets the compiler
    /// check every use.
    ///
    /// A `kind()` method on a foreign type (for example `tree_sitter::Node`,
    /// whose grammar kind strings are dictated by the grammar) is not
    /// reported: there is no data arriving to define an enum over.
    pub STRING_STATE,
    Allow,
    "a string named `status`, `state`, `kind`, `phase` or `mode` compared with a literal"
}

pub(crate) struct StringState;

rustc_session::impl_lint_pass!(StringState => [STRING_STATE]);

const STATE_NAMES: &[&str] = &["status", "state", "kind", "phase", "mode"];

impl<'tcx> LateLintPass<'tcx> for StringState {
    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if is_macro_expansion(cx, expr) {
            return;
        }
        match &expr.kind {
            ExprKind::Binary(op, left, right)
                if matches!(op.node, BinOpKind::Eq | BinOpKind::Ne) =>
            {
                check_comparison(&Comparison {
                    cx,
                    expr,
                    left,
                    right,
                });
            }
            ExprKind::Match(scrutinee, arms, MatchSource::Normal | MatchSource::Postfix) => {
                check_match(&MatchCheck {
                    cx,
                    expr,
                    scrutinee,
                    arms,
                });
            }
            _ => {}
        }
    }
}

fn is_macro_expansion(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    expr.span.from_expansion()
        && !is_matches_macro(cx, expr.span)
        && !is_matches_macro(cx, expr.span.source_callsite())
}

struct Comparison<'a, 'tcx> {
    cx: &'a LateContext<'tcx>,
    expr: &'a Expr<'a>,
    left: &'a Expr<'a>,
    right: &'a Expr<'a>,
}

fn check_comparison(check: &Comparison<'_, '_>) {
    let flagged = match (check.left, check.right) {
        (value, literal) | (literal, value)
            if is_string_literal_expr(literal) && is_state_value(check.cx, value) =>
        {
            true
        }
        _ => false,
    };
    if flagged {
        report(check.cx, check.expr.span.source_callsite(), "compared");
    }
}

struct MatchCheck<'a, 'tcx> {
    cx: &'a LateContext<'tcx>,
    expr: &'a Expr<'a>,
    scrutinee: &'a Expr<'a>,
    arms: &'a [rustc_hir::Arm<'a>],
}

fn check_match(check: &MatchCheck<'_, '_>) {
    if !is_state_value(check.cx, check.scrutinee) {
        return;
    }
    if !check
        .arms
        .iter()
        .any(|arm| pattern_has_string_literal(arm.pat))
    {
        return;
    }
    let span = if is_matches_macro(check.cx, check.expr.span) {
        check.expr.span.source_callsite()
    } else {
        check.expr.span
    };
    report(check.cx, span, "matched");
}

fn is_matches_macro(cx: &LateContext<'_>, span: Span) -> bool {
    macro_backtrace(span).any(|call| {
        cx.tcx.is_diagnostic_item(sym::matches_macro, call.def_id)
            || cx.tcx.item_name(call.def_id).as_str() == "matches"
    })
}

fn report(cx: &LateContext<'_>, span: Span, how: &str) {
    span_lint(
        cx,
        STRING_STATE,
        span,
        format!(
            "`status`, `state`, `kind`, `phase` or `mode` {how} with a string literal: \
             use an enum with serde that is read once where the data arrives, \
             with a variant for unknown values"
        ),
    );
}

fn is_state_value(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    if is_foreign_kind_method(cx, expr) {
        return false;
    }
    value_name(expr).is_some_and(|name| STATE_NAMES.contains(&name.as_str()))
}

/// `tree_sitter::Node::kind()` and its kin: a method on a type from another
/// crate whose strings are dictated from outside this workspace.
fn is_foreign_kind_method(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    if !matches!(&expr.kind, ExprKind::MethodCall(segment, _, args, _) if args.is_empty() && segment.ident.name.as_str() == "kind")
    {
        return false;
    }
    let ExprKind::MethodCall(_, receiver, _, _) = &expr.kind else {
        return false;
    };
    let receiver_ty = cx.typeck_results().expr_ty(receiver).peel_refs();
    is_foreign_adt(cx, receiver_ty)
}

fn is_foreign_adt(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let Some(adt) = ty.ty_adt_def() else {
        return false;
    };
    let def_id = adt.did();
    // A method defined outside this crate, or on a type whose `kind()`
    // survived compilation from another crate.
    def_id.as_local().is_none() || cx.tcx.def_path_str(def_id).starts_with("tree_sitter::")
}

fn value_name(expr: &Expr<'_>) -> Option<String> {
    match &expr.kind {
        ExprKind::Path(qpath) => path_name(qpath),
        ExprKind::Field(_, ident) => Some(ident.name.as_str().to_owned()),
        ExprKind::AddrOf(_, _, inner)
        | ExprKind::Unary(UnOp::Deref, inner)
        | ExprKind::Use(inner, _)
        | ExprKind::DropTemps(inner) => value_name(inner),
        ExprKind::MethodCall(segment, receiver, args, _) => {
            method_value_name(segment.ident.name.as_str(), receiver, args)
        }
        ExprKind::Call(func, _) => match &func.kind {
            ExprKind::Path(qpath) => path_name(qpath),
            _ => None,
        },
        _ => None,
    }
}

fn method_value_name(name: &str, receiver: &Expr<'_>, args: &[Expr<'_>]) -> Option<String> {
    if !args.is_empty() {
        return None;
    }
    if matches!(name, "as_ref" | "as_str" | "to_string") {
        value_name(receiver)
    } else {
        Some(name.to_owned())
    }
}

fn path_name(qpath: &QPath<'_>) -> Option<String> {
    match qpath {
        QPath::Resolved(_, path) => path
            .segments
            .last()
            .map(|segment| segment.ident.name.as_str().to_owned()),
        QPath::TypeRelative(_, segment) => Some(segment.ident.name.as_str().to_owned()),
    }
}

fn is_string_literal_expr(expr: &Expr<'_>) -> bool {
    match &expr.kind {
        ExprKind::Lit(lit) => matches!(lit.node, LitKind::Str(..)),
        ExprKind::AddrOf(_, _, inner) => is_string_literal_expr(inner),
        _ => false,
    }
}

fn pattern_has_string_literal(pat: &Pat<'_>) -> bool {
    if is_literal_pat(pat) {
        return true;
    }
    subpatterns(pat)
        .iter()
        .any(|child| pattern_has_string_literal(child))
}

fn is_literal_pat(pat: &Pat<'_>) -> bool {
    matches!(&pat.kind, PatKind::Expr(patexpr) if matches!(&patexpr.kind, PatExprKind::Lit { lit, .. } if matches!(lit.node, LitKind::Str(..))))
}

fn subpatterns<'a>(pat: &'a Pat<'a>) -> Vec<&'a Pat<'a>> {
    match &pat.kind {
        PatKind::Ref(inner, ..) | PatKind::Box(inner) | PatKind::Deref(inner) => vec![inner],
        PatKind::Binding(_, _, _, Some(inner)) => vec![inner],
        PatKind::TupleStruct(_, patterns, _) | PatKind::Tuple(patterns, _) => {
            patterns.iter().collect()
        }
        PatKind::Slice(before, middle, after) => {
            let mut pats: Vec<&Pat<'a>> = before.iter().collect();
            pats.extend(middle.iter().copied());
            pats.extend(after.iter());
            pats
        }
        PatKind::Or(patterns) => patterns.iter().collect(),
        PatKind::Struct(_, fields, _) => fields.iter().map(|field| field.pat).collect(),
        PatKind::Guard(inner, _) => vec![inner],
        _ => Vec::new(),
    }
}
