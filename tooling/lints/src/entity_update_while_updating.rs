use clippy_utils::diagnostics::span_lint;
use clippy_utils::{eq_expr_value, peel_hir_expr_refs};
use rustc_hir::def::Res;
use rustc_hir::{Expr, ExprKind, HirId, LetStmt, Node, PatKind, QPath, UnOp};
use rustc_lint::{LateContext, LateLintPass};

use crate::render_helpers::{is_gpui_context, is_gpui_entity_or_weak};

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags `update`, `read` and similar calls on an entity that is already being updated:
    /// `cx.entity().read(cx)` with the `Context` of that same entity, and
    /// `entity.update(cx, |_, cx| entity.read(cx))`.
    ///
    /// ### Why is this bad?
    ///
    /// GPUI takes an entity out of its map while it is updated, so these calls always panic.
    /// Use `self`, or the first argument of the closure.
    pub ENTITY_UPDATE_WHILE_UPDATING,
    Warn,
    "accessing an entity that is already being updated, which panics"
}

pub(crate) struct EntityUpdateWhileUpdating;

rustc_session::impl_lint_pass!(EntityUpdateWhileUpdating => [ENTITY_UPDATE_WHILE_UPDATING]);

const ACCESSORS: &[&str] = &["read", "read_with", "update", "update_in"];

impl<'tcx> LateLintPass<'tcx> for EntityUpdateWhileUpdating {
    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if expr.span.from_expansion() {
            return;
        }
        let Some((entity, context)) = entity_access(cx, expr) else {
            return;
        };
        // A closure that runs later gets a context of its own, so it is another variable.
        let Some(context) = local_of(context) else {
            return;
        };
        if !is_gpui_context(cx, cx.typeck_results().node_type(context)) {
            return;
        }
        if is_entity_of(cx, entity, context) || is_updated_with(cx, entity, context) {
            span_lint(
                cx,
                ENTITY_UPDATE_WHILE_UPDATING,
                expr.span,
                "this entity is already being updated here, so accessing it panics",
            );
        }
    }
}

/// The entity and the context in `entity.update(cx, ...)`.
fn entity_access<'tcx>(
    cx: &LateContext<'tcx>,
    expr: &'tcx Expr<'tcx>,
) -> Option<(&'tcx Expr<'tcx>, &'tcx Expr<'tcx>)> {
    let ExprKind::MethodCall(segment, entity, [context, ..], _) = expr.kind else {
        return None;
    };
    (ACCESSORS.contains(&segment.ident.name.as_str())
        && is_gpui_entity_or_weak(cx, cx.typeck_results().expr_ty(entity)))
    .then_some((entity, context))
}

/// The variable behind `cx`, `&cx`, `&mut *cx` and the like.
fn local_of(expr: &Expr<'_>) -> Option<HirId> {
    let (mut expr, _) = peel_hir_expr_refs(expr);
    while let ExprKind::Unary(UnOp::Deref, inner) = expr.kind {
        expr = peel_hir_expr_refs(inner).0;
    }
    let ExprKind::Path(QPath::Resolved(None, path)) = expr.kind else {
        return None;
    };
    match path.res {
        Res::Local(local) => Some(local),
        _ => None,
    }
}

/// Whether `entity` is `context.entity()`, or a variable that was set to it.
fn is_entity_of<'tcx>(cx: &LateContext<'tcx>, entity: &'tcx Expr<'tcx>, context: HirId) -> bool {
    let entity = match local_of(entity) {
        Some(local) => match cx.tcx.parent_hir_node(local) {
            Node::LetStmt(LetStmt {
                init: Some(init), ..
            }) => init,
            _ => return false,
        },
        None => entity,
    };
    matches!(
        entity.kind,
        ExprKind::MethodCall(segment, receiver, [], _)
            if matches!(segment.ident.name.as_str(), "entity" | "weak_entity")
                && local_of(receiver) == Some(context)
    )
}

/// Whether `context` is the argument of a closure in `entity.update(cx, |_, context| ...)`.
fn is_updated_with<'tcx>(cx: &LateContext<'tcx>, entity: &'tcx Expr<'tcx>, context: HirId) -> bool {
    let mut parents = cx.tcx.hir_parent_iter(context);
    let Some((_, Node::Param(parameter))) = parents.next() else {
        return false;
    };
    if !matches!(parameter.pat.kind, PatKind::Binding(..)) {
        return false;
    }
    parents
        .find_map(|(_, node)| match node {
            Node::Expr(expr) if !matches!(expr.kind, ExprKind::Closure(_)) => Some(expr),
            _ => None,
        })
        .and_then(|call| entity_access(cx, call))
        .is_some_and(|(updated, _)| eq_expr_value(cx, peel_hir_expr_refs(updated).0, peel_hir_expr_refs(entity).0))
}
