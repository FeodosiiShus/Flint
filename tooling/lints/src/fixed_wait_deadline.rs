use rustc_hir::def::Res;
use rustc_hir::{Expr, ExprKind};
use rustc_lint::LateContext;
use rustc_middle::ty::Ty;
use std::ops::ControlFlow;

use crate::fixed_wait_in_test::call_def_id;

pub(crate) fn is_assert_call(cx: &LateContext<'_>, func: &Expr<'_>) -> bool {
    let ExprKind::Path(qpath) = &func.kind else {
        return false;
    };
    matches!(cx.qpath_res(qpath, func.hir_id), Res::Def(_, def_id)
        if cx.tcx.item_name(def_id).as_str() == "assert")
}

/// Whether `expr` reads a time value: `Instant::now`, `elapsed()`,
/// `duration_since(..)`, or a local of type `Instant`/`Duration`.
pub(crate) fn expr_mentions_time_value(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    use clippy_utils::visitors::for_each_expr_without_closures;
    let mut found = false;
    for_each_expr_without_closures(expr, |inner| -> ControlFlow<()> {
        if expr_is_time_value(cx, inner) {
            found = true;
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    });
    found
}

fn expr_is_time_value(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    match &expr.kind {
        ExprKind::Call(func, _) => call_def_id(cx, func).is_some_and(|def_id| {
            let path = cx.tcx.def_path_str(def_id);
            path.ends_with("::elapsed")
                || path.ends_with("::duration_since")
                || path == "std::time::Instant::now"
                || path == "core::time::Instant::now"
        }),
        ExprKind::MethodCall(segment, ..) => {
            matches!(segment.ident.name.as_str(), "elapsed" | "duration_since")
        }
        ExprKind::Path(_) => {
            let ty = cx.typeck_results().expr_ty(expr).peel_refs();
            ty_is_instant_or_duration(cx, ty)
        }
        _ => false,
    }
}

pub(crate) fn ty_is_instant_or_duration(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let ty = ty.peel_refs();
    ty.ty_adt_def().is_some_and(|adt| {
        let did = adt.did();
        matches!(
            cx.tcx.crate_name(did.krate).as_str(),
            "std" | "core" | "alloc"
        ) && matches!(cx.tcx.item_name(did).as_str(), "Instant" | "Duration")
    })
}

/// Whether `expr` itself (at this level, not nested under an `if`) is a
/// time-conditioned assert, allowing a plain block wrapper.
pub(crate) fn top_level_deadline_assert(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    match &expr.kind {
        ExprKind::Block(block, _) => block
            .expr
            .is_some_and(|tail| top_level_deadline_assert(cx, tail)),
        ExprKind::Call(func, args) if is_assert_call(cx, func) => args
            .first()
            .is_some_and(|condition| expr_mentions_time_value(cx, condition)),
        _ => false,
    }
}
