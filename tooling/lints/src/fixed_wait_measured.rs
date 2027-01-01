use rustc_hir::{Expr, ExprKind, HirId, Node, QPath};
use rustc_lint::LateContext;
use rustc_middle::ty::Ty;
use rustc_span::Span;
use std::ops::ControlFlow;

use crate::fixed_wait_deadline::is_assert_call;
use crate::fixed_wait_in_test::{call_def_id, local_of_expr};

/// Whether the sleep is the workload of a spawned async task whose real
/// duration the enclosing function asserts on: the elapsed time is the
/// quantity under test, so no simulated clock can stand in for it. The
/// exemption needs all of: an async `spawn` above, a completion of the
/// spawned task (an await on it, or a call consuming it such as
/// `run_task_to_completion`), and an assert on elapsed/duration measured
/// after that completion. A spawn nobody awaits, or an elapsed taken while
/// the task may still be sleeping, is a fixed wait and fires.
pub(crate) fn is_measured_sleep(cx: &LateContext<'_>, hir_id: HirId) -> bool {
    let Some(spawn) = spawn_above_async(cx, hir_id) else {
        return false;
    };
    let Some(task) = spawn_task_local(cx, spawn) else {
        return false;
    };
    let Some(owner) = enclosing_fn_owner(cx, hir_id) else {
        return false;
    };
    let body = cx.tcx.hir_body_owned_by(owner);
    completed_and_asserted_after(cx, body.value, task)
}

/// The exact local bound to this spawn's result, tied to the spawn call the
/// sleep sits under. A spawn returned through a closure yields the local
/// bound at that closure's call site only when the call is the let-init
/// whose closure body is the spawn; otherwise no exemption.
fn spawn_task_local(cx: &LateContext<'_>, spawn: &Expr<'_>) -> Option<TaskRef> {
    if let Some(local) = spawn_result_local(cx, spawn) {
        return Some(TaskRef {
            local: Some(local),
            name: binding_name(cx, local),
        });
    }
    // Closure-returned spawn: find the enclosing closure, then the let
    // binding initialised by a direct call to that closure in the same fn.
    // The enclosing closure is the whole `|e| e.spawn(async move {...})`
    // (spawn is in its body tail), not the inner async closure.
    let closure_hir = enclosing_non_async_closure(cx, spawn.hir_id)?;
    let owner = enclosing_fn_owner(cx, spawn.hir_id)?;
    let body = cx.tcx.hir_body_owned_by(owner);
    let call_local = closure_call_local(cx, body.value, closure_hir)?;
    Some(TaskRef {
        local: Some(call_local),
        name: binding_name(cx, call_local),
    })
}

struct TaskRef {
    local: Option<HirId>,
    name: Option<String>,
}

/// The local bound by `let x = closure_var(..)` in `root` where the callee
/// resolves (by binding HirId or name) to `closure_hir`.
fn closure_call_local<'t>(
    cx: &LateContext<'t>,
    root: &'t Expr<'t>,
    closure_hir: HirId,
) -> Option<HirId> {
    let closure_name = binding_name(cx, closure_hir);
    let mut found = None;
    walk_own_flow(cx, root, |inner| {
        if found.is_some() {
            return;
        }
        if let ExprKind::Block(block, _) = &inner.kind {
            for stmt in block.stmts {
                let call = ClosureCall {
                    stmt,
                    closure: ClosureRef {
                        hir: closure_hir,
                        name: closure_name.clone(),
                    },
                };
                if let Some(binding) = closure_call_binding(cx, &call) {
                    found = Some(binding);
                }
            }
        }
    });
    found
}

struct ClosureCall<'a> {
    stmt: &'a rustc_hir::Stmt<'a>,
    closure: ClosureRef,
}

#[derive(Clone)]
struct ClosureRef {
    hir: HirId,
    name: Option<String>,
}

fn closure_call_binding(cx: &LateContext<'_>, call: &ClosureCall<'_>) -> Option<HirId> {
    let local = closure_call_let(call.stmt)?;
    if !callee_is_closure(cx, local.init?, &call.closure) {
        return None;
    }
    match &local.pat.kind {
        rustc_hir::PatKind::Binding(_, b, _, _) => Some(*b),
        _ => None,
    }
}

fn closure_call_let<'t>(stmt: &'t rustc_hir::Stmt<'t>) -> Option<&'t rustc_hir::LetStmt<'t>> {
    let rustc_hir::StmtKind::Let(local) = &stmt.kind else {
        return None;
    };
    local.init?;
    Some(local)
}

fn callee_is_closure(cx: &LateContext<'_>, init: &Expr<'_>, closure: &ClosureRef) -> bool {
    let ExprKind::Call(func, _) = &init.kind else {
        return false;
    };
    let Some(callee) = local_of_expr(func) else {
        return false;
    };
    callee == closure.hir
        || closure
            .name
            .as_deref()
            .is_some_and(|name| binding_name(cx, callee).as_deref() == Some(name))
}

fn completed_and_asserted_after<'t>(
    cx: &LateContext<'t>,
    root: &'t Expr<'t>,
    task: TaskRef,
) -> bool {
    let end_opt = yield_completion_end(cx, root, &task);
    let Some(end) = end_opt else {
        return false;
    };
    assertion_after_completion(cx, root, end)
}

/// Span end of an actual await (`Yield`) of the exact task local in `root`'s
/// own flow (not inside a nested closure/coroutine body).
fn yield_completion_end<'t>(
    cx: &LateContext<'t>,
    root: &'t Expr<'t>,
    task: &TaskRef,
) -> Option<Span> {
    let scan = scan_task_flow(cx, root, task);
    if scan.direct.is_some() {
        return scan.direct;
    }
    yield_after_anchor(cx, root, scan.anchor())
}

struct TaskFlowScan {
    direct: Option<Span>,
    bound_at: Option<Span>,
    used_at: Option<Span>,
}

impl TaskFlowScan {
    fn anchor(&self) -> Option<Span> {
        self.bound_at.or(self.used_at)
    }
}

fn scan_task_flow<'t>(cx: &LateContext<'t>, root: &'t Expr<'t>, task: &TaskRef) -> TaskFlowScan {
    let mut scan = TaskFlowScan {
        direct: None,
        bound_at: None,
        used_at: None,
    };
    let ctx = ScanCtx { cx, task };
    walk_own_flow(cx, root, |inner| {
        scan_task_use(&mut scan, inner, task);
        scan_yield_direct(&ctx, &mut scan, inner);
        scan_bound_lets(&ctx, &mut scan, inner);
    });
    scan
}

fn scan_task_use(scan: &mut TaskFlowScan, inner: &Expr<'_>, task: &TaskRef) {
    if local_of_expr(inner) == task.local
        && scan.bound_at.is_none_or(|at| inner.span.lo() > at.lo())
    {
        scan.used_at = Some(inner.span);
    }
}

struct ScanCtx<'a, 't> {
    cx: &'a LateContext<'t>,
    task: &'a TaskRef,
}

fn scan_yield_direct(ctx: &ScanCtx<'_, '_>, scan: &mut TaskFlowScan, inner: &Expr<'_>) {
    let cx = ctx.cx;
    let task = ctx.task;
    if let ExprKind::Yield(yielded, _) = &inner.kind
        && expr_is_task(cx, yielded, task)
    {
        scan.direct = Some(inner.span);
    }
}

fn scan_bound_lets(ctx: &ScanCtx<'_, '_>, scan: &mut TaskFlowScan, inner: &Expr<'_>) {
    let cx = ctx.cx;
    let task = ctx.task;
    let ExprKind::Block(block, _) = &inner.kind else {
        return;
    };
    for stmt in block.stmts {
        if let rustc_hir::StmtKind::Let(local) = &stmt.kind
            && local.init.is_some_and(|init| expr_is_task(cx, init, task))
        {
            scan.bound_at = Some(stmt.span);
        }
    }
}

fn yield_after_anchor<'t>(
    cx: &LateContext<'t>,
    root: &'t Expr<'t>,
    anchor: Option<Span>,
) -> Option<Span> {
    let mut found = None;
    walk_own_flow(cx, root, |inner| {
        if matches!(inner.kind, ExprKind::Yield(..))
            && anchor.is_some_and(|at| inner.span.lo() > at.lo())
        {
            found = found.or(Some(inner.span));
        }
    });
    found
}

fn expr_is_task(cx: &LateContext<'_>, expr: &Expr<'_>, task: &TaskRef) -> bool {
    if let Some(local) = local_of_expr(expr) {
        return task.local == Some(local)
            || task
                .name
                .as_deref()
                .is_some_and(|name| binding_name(cx, local).as_deref() == Some(name));
    }
    // `task.await` desugars with the future wrapped (poll call/block):
    // search the yielded subtree (without entering nested closures) for
    // the exact local.
    use clippy_utils::visitors::for_each_expr_without_closures;
    let mut found = false;
    let _: Option<()> = for_each_expr_without_closures(expr, |inner| {
        if local_of_expr(inner).is_some_and(|local| {
            task.local == Some(local)
                || task
                    .name
                    .as_deref()
                    .is_some_and(|name| binding_name(cx, local).as_deref() == Some(name))
        }) {
            found = true;
        }
        ControlFlow::Continue(())
    });
    found
}

pub(crate) fn for_each_expr_without_nested_closures<'t>(
    root: &'t Expr<'t>,
    mut visit: impl FnMut(&Expr<'_>) -> ControlFlow<()>,
) {
    use clippy_utils::visitors::for_each_expr_without_closures;
    let _ = for_each_expr_without_closures(root, |inner| visit(inner));
}

/// The enclosing function-item owner of `hir_id`, walking past closure
/// body owners (whose body is the closure's, not the function's).
pub(crate) fn enclosing_fn_owner(
    cx: &LateContext<'_>,
    hir_id: HirId,
) -> Option<rustc_hir::def_id::LocalDefId> {
    // The first fn-like item/impl/trait encountered walking up is the
    // innermost owning function (a nested `async fn` inside a test fn is
    // its own owner, unlike `hir_enclosing_body_owner` which can jump out).
    innermost_fn_owner(cx, hir_id).or_else(|| body_owner_fn(cx, hir_id))
}

fn innermost_fn_owner(
    cx: &LateContext<'_>,
    hir_id: HirId,
) -> Option<rustc_hir::def_id::LocalDefId> {
    for (_id, node) in cx.tcx.hir_parent_iter(hir_id) {
        if let Some(owner) = fn_like_owner(node) {
            return Some(owner);
        }
    }
    None
}

fn fn_like_owner(node: Node<'_>) -> Option<rustc_hir::def_id::LocalDefId> {
    match node {
        Node::Item(item) if matches!(item.kind, rustc_hir::ItemKind::Fn { .. }) => {
            Some(item.owner_id.def_id)
        }
        Node::ImplItem(item) if matches!(item.kind, rustc_hir::ImplItemKind::Fn(..)) => {
            Some(item.owner_id.def_id)
        }
        Node::TraitItem(item) if matches!(item.kind, rustc_hir::TraitItemKind::Fn(..)) => {
            Some(item.owner_id.def_id)
        }
        _ => None,
    }
}

fn body_owner_fn(cx: &LateContext<'_>, hir_id: HirId) -> Option<rustc_hir::def_id::LocalDefId> {
    let owner = cx.tcx.hir_enclosing_body_owner(hir_id);
    fn_like_owner(cx.tcx.hir_node(cx.tcx.local_def_id_to_hir_id(owner)))
}

/// The spawn call expression above the sleep, under an async closure.
fn spawn_above_async<'tcx>(cx: &LateContext<'tcx>, hir_id: HirId) -> Option<&'tcx Expr<'tcx>> {
    let mut parents = cx.tcx.hir_parent_iter(hir_id).peekable();
    let mut seen_async = false;
    while let Some((_, node)) = parents.next() {
        match spawn_search_step(node, &mut seen_async) {
            SpawnStep::Found(parent) => return Some(parent),
            SpawnStep::Stop => return None,
            SpawnStep::Continue => {}
        }
    }
    None
}

enum SpawnStep<'a> {
    Found(&'a Expr<'a>),
    Stop,
    Continue,
}

fn spawn_search_step<'x>(node: Node<'x>, seen_async: &mut bool) -> SpawnStep<'x> {
    match node {
        Node::Expr(parent) if is_async_closure(parent) => {
            *seen_async = true;
            SpawnStep::Continue
        }
        Node::Expr(parent) if *seen_async && is_spawn_call(parent) => SpawnStep::Found(parent),
        Node::Item(_) | Node::ImplItem(_) | Node::TraitItem(_) if *seen_async => SpawnStep::Stop,
        _ => SpawnStep::Continue,
    }
}

fn is_async_closure(parent: &Expr<'_>) -> bool {
    matches!(
        &parent.kind,
        ExprKind::Closure(closure)
            if matches!(closure.kind, rustc_hir::ClosureKind::Coroutine(_))
    )
}

fn is_spawn_call(parent: &Expr<'_>) -> bool {
    match &parent.kind {
        ExprKind::MethodCall(segment, ..) => {
            let name = segment.ident.as_str();
            name == "spawn" || name.starts_with("spawn_")
        }
        ExprKind::Call(func, _) => {
            let ExprKind::Path(qpath) = &func.kind else {
                return false;
            };
            matches!(qpath, QPath::Resolved(_, path) if path.segments.last().is_some_and(|seg| seg.ident.as_str().starts_with("spawn")))
        }
        _ => false,
    }
}

/// The local bound to the spawn's result, when the spawn call is the
/// initialiser of a `let`. Closure-returned tasks have no local here.
fn spawn_result_local(cx: &LateContext<'_>, spawn: &Expr<'_>) -> Option<HirId> {
    // The spawn is some let's initialiser iff a let-init in an enclosing
    // block has exactly this span (the let may sit in the same fn or in a
    // closure returning it; the caller decides by locality).
    let mut found = None;
    for (_id, node) in cx.tcx.hir_parent_iter(spawn.hir_id) {
        if let Node::Stmt(stmt) = node {
            if let rustc_hir::StmtKind::Let(local) = &stmt.kind
                && local.init.is_some_and(|init| init.span == spawn.span)
                && let rustc_hir::PatKind::Binding(_, binding, _, _) = &local.pat.kind
            {
                found = Some(*binding);
                break;
            }
            if matches!(node, Node::Item(_) | Node::ImplItem(_) | Node::TraitItem(_)) {
                break;
            }
        }
        if matches!(node, Node::Item(_) | Node::ImplItem(_) | Node::TraitItem(_)) {
            break;
        }
    }
    found
}

fn assertion_after_completion<'t>(cx: &LateContext<'t>, root: &'t Expr<'t>, end: Span) -> bool {
    let mut found = false;
    walk_own_flow(cx, root, |inner| {
        if inner.span.lo() > end.lo() && is_duration_assert(cx, inner) {
            found = true;
        }
    });
    found
}

fn expr_mentions_elapsed_or_duration(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    use clippy_utils::visitors::for_each_expr_without_closures as walk;
    let mut found = false;
    walk(expr, |inner| -> ControlFlow<()> {
        if expr_is_elapsed_or_duration_local(cx, inner) {
            found = true;
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    });
    found
}

fn expr_is_elapsed_or_duration_local(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    match &expr.kind {
        ExprKind::MethodCall(segment, ..) => matches!(
            segment.ident.as_str(),
            "elapsed" | "duration_since" | "as_secs" | "as_millis" | "as_micros"
        ),
        ExprKind::Call(func, _) => call_def_id(cx, func).is_some_and(|def_id| {
            let path = cx.tcx.def_path_str(def_id);
            path.ends_with("::elapsed") || path.ends_with("::duration_since")
        }),
        ExprKind::Binary(_, lhs, rhs) => {
            ty_is_duration(cx, cx.typeck_results().expr_ty(lhs))
                || ty_is_duration(cx, cx.typeck_results().expr_ty(rhs))
        }
        ExprKind::Path(_) => ty_is_duration(cx, cx.typeck_results().expr_ty(expr)),
        _ => false,
    }
}

fn ty_is_duration(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let ty = ty.peel_refs();
    ty.ty_adt_def().is_some_and(|adt| {
        let did = adt.did();
        matches!(
            cx.tcx.crate_name(did.krate).as_str(),
            "std" | "core" | "alloc"
        ) && cx.tcx.item_name(did).as_str() == "Duration"
    })
}

fn is_duration_assert(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    match &expr.kind {
        ExprKind::Call(func, args) => {
            is_assert_call(cx, func)
                && args
                    .first()
                    .is_some_and(|condition| expr_mentions_elapsed_or_duration(cx, condition))
        }
        // `assert!(cond)` desugars to `if !cond { panic!(..) }`.
        ExprKind::If(condition, _, _) => expr_mentions_elapsed_or_duration(cx, condition),
        _ => false,
    }
}

pub(crate) fn binding_name(cx: &LateContext<'_>, hir_id: HirId) -> Option<String> {
    // `hir_name` panics on non-binding HirIds (e.g. upvar captures), so
    // only call it where the node is a pattern binding/param.
    match cx.tcx.hir_node(hir_id) {
        Node::Pat(pat) => match &pat.kind {
            rustc_hir::PatKind::Binding(_, _, ident, _) => Some(ident.name.as_str().to_owned()),
            _ => None,
        },
        Node::Param(_) => Some(cx.tcx.hir_name(hir_id).as_str().to_owned()),
        _ => None,
    }
}

/// Walk `root`'s own flow: every expression, without entering nested
/// closure/coroutine bodies (the root itself may be a coroutine body).
pub(crate) fn walk_own_flow<'t, F: FnMut(&'t Expr<'t>)>(
    cx: &LateContext<'t>,
    root: &'t Expr<'t>,
    mut visit: F,
) {
    use rustc_hir::intravisit::{Visitor, walk_expr};
    struct Own<'t, F: FnMut(&'t Expr<'t>)> {
        cx: *const LateContext<'t>,
        visit: *mut F,
        root_id: HirId,
    }
    impl<'t, F: FnMut(&'t Expr<'t>)> Visitor<'t> for Own<'t, F> {
        type NestedFilter = rustc_middle::hir::nested_filter::All;
        fn maybe_tcx(&mut self) -> Self::MaybeTyCtxt {
            unsafe { &*self.cx }.tcx
        }
        fn visit_expr(&mut self, expr: &'t Expr<'t>) {
            if expr.hir_id != self.root_id && matches!(expr.kind, ExprKind::Closure(_)) {
                return;
            }
            let visit: &mut F = unsafe { &mut *self.visit };
            visit(expr);
            walk_expr(self, expr);
        }
    }
    let mut v = Own {
        cx,
        visit: &mut visit as *mut _,
        root_id: root.hir_id,
    };
    v.visit_expr(root);
}

fn enclosing_non_async_closure(cx: &LateContext<'_>, hir_id: HirId) -> Option<HirId> {
    let mut found = None;
    for (_id, node) in cx.tcx.hir_parent_iter(hir_id) {
        if let Node::Expr(expr) = node
            && matches!(expr.kind, ExprKind::Closure(_))
            && !is_async_closure(expr)
            && found.is_none()
        {
            found = Some(expr.hir_id);
        }
        if matches!(node, Node::Item(_) | Node::ImplItem(_) | Node::TraitItem(_)) {
            break;
        }
    }
    found
}
