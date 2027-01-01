use clippy_utils::diagnostics::span_lint;
use clippy_utils::path_to_local_with_projections;
use rustc_hir::def_id::{DefId, LOCAL_CRATE};
use rustc_hir::{Arm, Expr, ExprKind, LangItem, MatchSource, Node, Pat, PatKind, QPath};
use rustc_lint::{LateContext, LateLintPass};
use rustc_middle::ty::{Ty, TyKind};
use std::path::PathBuf;

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags an error that is thrown away:
    ///
    /// * `.ok()` on a `Result` whose error is `std::io::Error`,
    ///   `serde_json::Error`, `anyhow::Error`, or an error type of this
    ///   workspace;
    /// * `.unwrap_or(..)`, `.unwrap_or_else(..)` and
    ///   `.unwrap_or_default()` on such a `Result`;
    /// * `if let Ok(..)` without an `else` on such a `Result`;
    /// * a match arm `Err(_)` on such a `Result`.
    ///
    /// `.ok()` on an `Option`, and these forms on a `Result` with any other
    /// error type, are not reported.
    ///
    /// ### Why is this bad?
    ///
    /// Throwing the error away makes the failure invisible: a file that
    /// could not be read, written or parsed looks exactly like "nothing
    /// was there". The caller is left with the old state, a default, or an
    /// empty result, and nothing says why. Propagating the error with `?`,
    /// logging it with `.log_err()`, or handling it in a match arm that
    /// uses it keeps the failure visible where it happened.
    ///
    /// Updating a `WeakEntity` is not reported: there the error only says
    /// that the entity is already gone, which is the normal end of the
    /// update, not a failure anybody can act on.
    pub LOST_ERROR,
    Allow,
    "an error thrown away with `.ok()`, `.unwrap_or(..)`, a match arm that ignores it, or `if let Ok(..)` without an `else`"
}

pub(crate) struct LostError {
    workspace_root: Option<Option<PathBuf>>,
}

impl LostError {
    pub(crate) fn new() -> Self {
        Self {
            workspace_root: None,
        }
    }
}

rustc_session::impl_lint_pass!(LostError => [LOST_ERROR]);

const LOST_METHODS: &[&str] = &["ok", "unwrap_or", "unwrap_or_else", "unwrap_or_default"];
const WEAK_UPDATE_METHODS: &[&str] = &["update", "update_in", "read_with"];

impl<'tcx> LateLintPass<'tcx> for LostError {
    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if expr.span.from_expansion() || cx.tcx.sess.is_test_crate() {
            return;
        }
        match &expr.kind {
            ExprKind::MethodCall(..) => {
                self.check_lost_method(cx, expr);
            }
            ExprKind::If(..) => {
                self.check_if_let_ok(cx, expr);
            }
            ExprKind::Match(scrutinee, arms, MatchSource::Normal) => {
                self.check_match(cx, scrutinee, arms);
            }
            _ => {}
        }
    }
}

impl LostError {
    fn check_lost_method<'tcx>(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        let ExprKind::MethodCall(segment, receiver, args, _) = &expr.kind else {
            return;
        };
        let name = segment.ident.name.as_str();
        if !method_is_lost(name) || is_weak_entity_update(cx, receiver) {
            return;
        }
        if is_exempt_call(
            cx,
            ExemptCall {
                expr,
                name,
                receiver,
                args,
            },
        ) {
            return;
        }
        if !self.is_lost_result(cx, receiver) {
            return;
        }
        span_lint(cx, LOST_ERROR, expr.span, lost_message(name));
    }

    fn check_if_let_ok<'tcx>(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        let ExprKind::If(condition, _then, otherwise) = &expr.kind else {
            return;
        };
        if otherwise.is_some() {
            return;
        }
        let ExprKind::Let(let_expr) = &condition.kind else {
            return;
        };
        if is_variant_pattern(cx, &let_expr.pat, LangItem::ResultOk)
            && !is_weak_entity_update(cx, let_expr.init)
            && self.is_lost_result(cx, let_expr.init)
        {
            span_lint(
                cx,
                LOST_ERROR,
                expr.span,
                "this error is thrown away by `if let Ok(..)` without an `else`: \
                 handle it or log it with `.log_err()`",
            );
        }
    }

    fn check_match<'tcx>(
        &mut self,
        cx: &LateContext<'tcx>,
        scrutinee: &'tcx Expr<'tcx>,
        arms: &'tcx [Arm<'tcx>],
    ) {
        let Some(error_arm) = arms
            .iter()
            .find(|arm| is_variant_pattern(cx, &arm.pat, LangItem::ResultErr))
        else {
            return;
        };
        if pat_ignores_error(cx, error_arm)
            && !is_weak_entity_update(cx, scrutinee)
            && self.is_lost_result(cx, scrutinee)
        {
            span_lint(
                cx,
                LOST_ERROR,
                error_arm.span,
                "this error is thrown away by a match arm that ignores it: use the \
                 error, log it with `.log_err()`, or propagate it with `?`",
            );
        }
    }
}

impl LostError {
    fn is_lost_result<'tcx>(&mut self, cx: &LateContext<'tcx>, expr: &Expr<'tcx>) -> bool {
        let ty = cx.typeck_results().expr_ty_adjusted(expr).peel_refs();
        result_error_ty(cx, ty).is_some_and(|error_ty| self.is_reportable_error(cx, error_ty))
    }

    fn is_reportable_error<'tcx>(&mut self, cx: &LateContext<'tcx>, error_ty: Ty<'tcx>) -> bool {
        let error_ty = error_ty.peel_refs();
        let Some(adt) = error_ty.ty_adt_def() else {
            return false;
        };
        let did = adt.did();
        if is_known_error(cx, did) {
            return true;
        }
        if !cx.tcx.item_name(did).as_str().ends_with("Error") {
            return false;
        }
        // A workspace error type implements `std::error::Error`; outside
        // code follows the same name but is not ours to police.
        let _ = error_ty;
        self.is_workspace_error(cx, did)
    }

    fn is_workspace_error(&mut self, cx: &LateContext<'_>, did: DefId) -> bool {
        if did.krate == LOCAL_CRATE {
            return true;
        }
        let Some(root) = self.workspace_root(cx) else {
            return false;
        };
        let def_span = cx.tcx.def_span(did);
        let file = cx.tcx.sess.source_map().lookup_source_file(def_span.lo());
        let rustc_span::FileName::Real(real) = &file.name else {
            return false;
        };
        real.local_path().is_some_and(|path| path.starts_with(root))
    }

    fn workspace_root(&mut self, cx: &LateContext<'_>) -> Option<&PathBuf> {
        if self.workspace_root.is_none() {
            self.workspace_root = Some(find_workspace_root(cx));
        }
        self.workspace_root.as_ref().and_then(Option::as_ref)
    }
}

fn is_known_error(cx: &LateContext<'_>, did: DefId) -> bool {
    let path = cx.tcx.def_path_str(did);
    if matches!(
        path.as_str(),
        "std::io::Error"
            | "std::io::error::Error"
            | "alloc::io::Error"
            | "alloc::io::error::Error"
            | "serde_json::error::Error"
            | "serde_json::Error"
            | "anyhow::error::Error"
            | "anyhow::Error"
    ) {
        return true;
    }
    if path.ends_with("::io::Error") || path.ends_with("::io::error::Error") {
        return true;
    }
    let krate_name = cx.tcx.crate_name(did.krate);
    let krate = krate_name.as_str();
    if cx.tcx.item_name(did).as_str() != "Error" {
        return false;
    }
    matches!(krate, "anyhow" | "serde_json")
}

fn find_workspace_root(cx: &LateContext<'_>) -> Option<PathBuf> {
    let source = cx.tcx.sess.local_crate_source_file()?;
    let path = source.local_path()?;
    for ancestor in path.ancestors() {
        if ancestor.file_name().is_some_and(|name| name == "crates") {
            return ancestor
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(|parent| parent.to_path_buf());
        }
    }
    None
}

fn result_error_ty<'tcx>(cx: &LateContext<'tcx>, ty: Ty<'tcx>) -> Option<Ty<'tcx>> {
    let TyKind::Adt(adt, args) = ty.kind() else {
        return None;
    };
    if !matches!(
        cx.tcx.def_path_str(adt.did()).as_str(),
        "core::result::Result" | "std::result::Result" | "alloc::result::Result"
    ) {
        return None;
    }
    args.types().nth(1)
}

fn is_weak_entity_update<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) -> bool {
    let ExprKind::MethodCall(segment, inner, _, _) = &expr.kind else {
        return false;
    };
    if !WEAK_UPDATE_METHODS.contains(&segment.ident.name.as_str()) {
        return false;
    }
    let inner_ty = cx.typeck_results().expr_ty_adjusted(inner).peel_refs();
    let Some(adt) = inner_ty.ty_adt_def() else {
        return false;
    };
    let did = adt.did();
    cx.tcx.crate_name(did.krate).as_str() == "gpui"
        && cx.tcx.item_name(did).as_str() == "WeakEntity"
}

fn is_variant_pattern(cx: &LateContext<'_>, pat: &Pat<'_>, variant: LangItem) -> bool {
    match &pat.kind {
        PatKind::TupleStruct(qpath, [inner], _) => {
            variant_pattern(
                cx,
                VariantPath {
                    qpath,
                    hir_id: pat.hir_id,
                    variant,
                },
            ) && matches!(
                inner.kind,
                PatKind::Wild | PatKind::Binding(..) | PatKind::Ref(..)
            )
        }
        PatKind::Ref(inner, _, _) => is_variant_pattern(cx, inner, variant),
        _ => false,
    }
}

struct VariantPath<'a> {
    qpath: &'a QPath<'a>,
    hir_id: rustc_hir::HirId,
    variant: LangItem,
}

fn variant_pattern(cx: &LateContext<'_>, path: VariantPath<'_>) -> bool {
    cx.qpath_res(path.qpath, path.hir_id)
        .opt_def_id()
        .and_then(|def_id| cx.tcx.opt_parent(def_id))
        .is_some_and(|parent| cx.tcx.is_lang_item(parent, path.variant))
}

struct ExemptCall<'a, 'tcx> {
    expr: &'tcx Expr<'tcx>,
    name: &'a str,
    receiver: &'tcx Expr<'tcx>,
    args: &'tcx [Expr<'tcx>],
}

fn method_is_lost(name: &str) -> bool {
    LOST_METHODS.contains(&name)
}

fn lost_message(name: &str) -> &'static str {
    match name {
        "ok" => {
            "this error is thrown away by `.ok()`: propagate it with `?` or log it with `.log_err()`"
        }
        "unwrap_or_default" => {
            "this error is thrown away by `.unwrap_or_default()`: propagate it with `?` or log it with `.log_err()`"
        }
        "unwrap_or_else" => {
            "this error is thrown away by `.unwrap_or_else(..)`: propagate it with `?` or log it with `.log_err()`"
        }
        _ => {
            "this error is thrown away by `.unwrap_or(..)`: propagate it with `?` or log it with `.log_err()`"
        }
    }
}

fn is_exempt_call<'tcx>(cx: &LateContext<'tcx>, call: ExemptCall<'_, 'tcx>) -> bool {
    if call.name == "ok" && ok_result_is_propagated(cx, call.expr) {
        return true;
    }
    call.name == "unwrap_or_else"
        && call
            .args
            .first()
            .is_some_and(|arg| closure_uses_its_argument(cx, arg))
}

/// `.ok()?` propagates the `None` from the `Option` result: `?` desugars to a
/// match whose scrutinee is the `.ok()` call.
fn ok_result_is_propagated(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    cx.tcx
        .hir_parent_iter(expr.hir_id)
        .take(4)
        .any(|(_id, node)| {
            matches!(
                node,
                Node::Expr(Expr {
                    kind: ExprKind::Match(_, _, MatchSource::TryDesugar(_)),
                    ..
                })
            )
        })
}

fn closure_uses_its_argument<'tcx>(cx: &LateContext<'tcx>, arg: &'tcx Expr<'tcx>) -> bool {
    let ExprKind::Closure(closure) = &arg.kind else {
        return false;
    };
    let body = cx.tcx.hir_body(closure.body);
    let param_ids: Vec<rustc_hir::HirId> = body
        .params
        .iter()
        .filter_map(|input| match &input.pat.kind {
            PatKind::Binding(_, hir_id, _, _) => Some(*hir_id),
            _ => None,
        })
        .collect();
    if param_ids.is_empty() {
        return false;
    }
    clause_body_uses(cx, body.value, &param_ids)
}

fn clause_body_uses<'tcx>(
    cx: &LateContext<'tcx>,
    root: &'tcx Expr<'tcx>,
    param_ids: &[rustc_hir::HirId],
) -> bool {
    use clippy_utils::visitors::for_each_expr;
    let mut found = false;
    for_each_expr(cx, root, |expr| -> std::ops::ControlFlow<()> {
        if let Some(local) = path_to_local_with_projections(expr)
            && param_ids.iter().any(|id| *id == local)
        {
            found = true;
        }
        std::ops::ControlFlow::Continue(())
    });
    found
}

fn pat_ignores_error<'tcx>(cx: &LateContext<'tcx>, arm: &'tcx Arm<'tcx>) -> bool {
    match error_binding(&arm.pat) {
        ErrorBinding::Wild => true,
        ErrorBinding::Named(binding) => {
            !clause_body_uses(cx, arm.body, &[binding])
                && !arm
                    .guard
                    .is_some_and(|guard| clause_body_uses(cx, guard, &[binding]))
        }
        ErrorBinding::None => false,
    }
}

enum ErrorBinding {
    Wild,
    Named(rustc_hir::HirId),
    None,
}

fn error_binding(pat: &Pat<'_>) -> ErrorBinding {
    match &pat.kind {
        PatKind::TupleStruct(_, [inner], _) => error_binding(inner),
        PatKind::Ref(inner, _, _) => error_binding(inner),
        PatKind::Wild => ErrorBinding::Wild,
        PatKind::Binding(_, hir_id, _, _) => ErrorBinding::Named(*hir_id),
        _ => ErrorBinding::None,
    }
}
