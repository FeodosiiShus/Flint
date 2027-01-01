use clippy_utils::diagnostics::span_lint;
use clippy_utils::is_in_test;
use clippy_utils::source::snippet_opt;
use clippy_utils::sym;
use clippy_utils::visitors::for_each_expr;
use rustc_hir::def::{DefKind, Res};
use rustc_hir::def_id::DefId;
use rustc_hir::{BinOpKind, Expr, ExprKind, HirId, LoopSource, Node, QPath};
use rustc_lint::{LateContext, LateLintPass};
use rustc_middle::ty::Ty;
use rustc_span::{Span, Symbol};
use std::collections::HashMap;
use std::ops::ControlFlow;
use std::path::PathBuf;

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags waiting for a fixed time in a test: a call to
    /// `std::thread::sleep`, whatever its duration, and a `.timer(..)` call
    /// with a constant duration on a real clock (for example
    /// `smol::Timer::after`), in a `#[test]` function, a `#[gpui::test]`
    /// function, or code under `#[cfg(test)]`, including the files of an
    /// integration test crate below a `tests` folder.
    ///
    /// It does not flag code outside tests, a sleep between two looks in a
    /// loop that ends as soon as what it waits for is there (a condition or
    /// a conditional exit around the sleep) or after a time limit, a sleep
    /// whose real elapsed time is the quantity a spawned-task test asserts
    /// on, or the sleep of a spawned thread that then delivers its result
    /// over a channel the test awaits. A `.timer(..)` on a GPUI executor:
    /// `cx.background_executor().timer(..)` and `cx.executor().timer(..)`
    /// of a test run on the simulated clock of GPUI, which the test moves
    /// forward itself, and neither do timers on a test scheduler.
    ///
    /// Clippy's `disallowed_methods` in `clippy.toml` cannot do this: it
    /// cannot tell a test from other code, where a sleep can be right.
    ///
    /// ### Why is this bad?
    ///
    /// A test that waits for a fixed time passes only because the code is
    /// fast or slow enough, and fails now and then on a busy machine. Wait
    /// for the end itself instead, such as with `run_until_parked`,
    /// `advance_clock` or a condition, instead of for a fixed time.
    pub FIXED_WAIT_IN_TEST,
    Allow,
    "waiting for a fixed time in a test passes only because the code is fast or slow enough"
}

pub(crate) struct FixedWaitInTest {
    workspace_root: Option<Option<PathBuf>>,
    tests_folders: HashMap<PathBuf, bool>,
}

impl FixedWaitInTest {
    pub(crate) fn new() -> Self {
        Self {
            workspace_root: None,
            tests_folders: HashMap::new(),
        }
    }
}

rustc_session::impl_lint_pass!(FixedWaitInTest => [FIXED_WAIT_IN_TEST]);

/// `.timer(..)` definitions that run on a simulated clock in a test, by
/// type. The same types backed by a real scheduler cannot be told apart
/// from the call alone, so they are left alone.
const SIMULATED_TIMER_PATHS: &[&str] = &[
    "gpui::BackgroundExecutor::timer",
    "scheduler::BackgroundExecutor::timer",
    "scheduler::LocalExecutor::timer",
];

/// Real-clock timers called as associated functions.
const REAL_TIMER_PATHS: &[&str] = &[
    "smol::Timer::after",
    "smol::Timer::at",
    "async_io::Timer::after",
    "async_io::Timer::at",
];

/// Iterator searches that poll a closure until a condition holds. Their
/// return value is the look: `for_each` is not one, it has no condition.
const POLLING_METHODS: &[&str] = &["any", "all", "find", "find_map", "position"];

/// Ways a spawned producer hands its result to the test that awaits it.
const CHANNEL_SEND_METHODS: &[&str] = &["send", "unbounded_send", "send_async"];

impl<'tcx> LateLintPass<'tcx> for FixedWaitInTest {
    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        // Cheap shape first: only sleep and timer calls can fire, so the
        // common production expression never pays for the test check.
        let shape = wait_shape(cx, expr);
        let Some(shape) = shape else {
            return;
        };
        if expr.span.from_expansion() || !self.is_test_code(cx, expr) {
            return;
        }
        match shape {
            WaitShape::Sleep => {
                if is_thread_sleep(cx, expr) && !is_exempt_sleep(cx, expr) {
                    span_lint(
                        cx,
                        FIXED_WAIT_IN_TEST,
                        expr.span,
                        "this test waits for a fixed time with `std::thread::sleep`: wait for the end itself, such as with `run_until_parked`, `advance_clock` or a condition",
                    );
                }
            }
            WaitShape::Timer => {
                if is_real_timer_call(cx, expr) {
                    span_lint(
                        cx,
                        FIXED_WAIT_IN_TEST,
                        expr.span,
                        "this test waits for a fixed time with a real-clock timer: wait for the end itself, such as with `run_until_parked`, `advance_clock` or a condition",
                    );
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum WaitShape {
    Sleep,
    Timer,
}

/// Whether this expression could be a fixed wait, by its written shape
/// alone, without resolving any definition.
fn wait_shape(cx: &LateContext<'_>, expr: &Expr<'_>) -> Option<WaitShape> {
    match &expr.kind {
        ExprKind::Call(func, _) => {
            let ExprKind::Path(qpath) = &func.kind else {
                return None;
            };
            let resolved = cx.qpath_res(qpath, func.hir_id);
            let name = resolved.opt_def_id().map(|def_id| cx.tcx.item_name(def_id));
            let name = name.as_ref().map(|name| name.as_str());
            match name {
                Some("sleep") => Some(WaitShape::Sleep),
                Some("after" | "at") => Some(WaitShape::Timer),
                _ => None,
            }
        }
        ExprKind::MethodCall(segment, ..) if segment.ident.name.as_str() == "timer" => {
            Some(WaitShape::Timer)
        }
        _ => None,
    }
}

impl FixedWaitInTest {
    fn is_test_code(&mut self, cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
        is_in_test(cx.tcx, expr.hir_id)
            || in_gpui_test_shape(cx, expr.hir_id)
            || self.in_tests_folder(cx, expr.span)
    }

    /// Whether the file stands below a `tests` folder of this workspace,
    /// relative to the workspace root, so a checkout below a folder named
    /// `tests` does not turn production code into test code. Cached per
    /// file: a run asks for every finding, not once per file.
    fn in_tests_folder(&mut self, cx: &LateContext<'_>, span: Span) -> bool {
        let rustc_span::FileName::Real(real) = cx.tcx.sess.source_map().span_to_filename(span)
        else {
            return false;
        };
        let Some(path) = real.local_path() else {
            return false;
        };
        let path = path.to_path_buf();
        if let Some(found) = self.tests_folders.get(&path) {
            return *found;
        }
        let found = self.workspace_root(cx).is_some_and(|root| {
            path.strip_prefix(root).is_ok_and(|relative| {
                relative.components().any(|component| {
                    matches!(component, std::path::Component::Normal(name) if name == "tests")
                })
            })
        });
        self.tests_folders.insert(path, found);
        found
    }

    fn workspace_root(&mut self, cx: &LateContext<'_>) -> Option<&PathBuf> {
        if self.workspace_root.is_none() {
            self.workspace_root = Some(find_workspace_root(cx));
        }
        self.workspace_root.as_ref().and_then(Option::as_ref)
    }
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
    // No `crates` ancestor (tooling fixture crates, top-level crates):
    // fall back to the crate root, so a `tests` folder below it still
    // counts without matching a checkout folder named `tests` above it.
    let mut root = path.to_path_buf();
    loop {
        if root.file_name().is_some_and(|name| name == "tests") {
            return root.parent().map(|parent| parent.to_path_buf());
        }
        if !root.pop() {
            return None;
        }
    }
}

/// `#[gpui::test]` expands to an outer `#[test]` function holding the
/// renamed inner function (`__<name>`, see `crates/gpui_macros/src/test.rs`).
/// `is_in_test` finds the outer marker only through its name walk; a sleep
/// in the inner body counts when an enclosing `__` function sits inside an
/// enclosing function that carries `#[test]`.
fn in_gpui_test_shape(cx: &LateContext<'_>, hir_id: HirId) -> bool {
    let mut inner_is_gpui_test = false;
    for (_parent_id, node) in cx.tcx.hir_parent_iter(hir_id) {
        let Node::Item(item) = node else {
            continue;
        };
        let rustc_hir::ItemKind::Fn { ident, .. } = &item.kind else {
            continue;
        };
        if clippy_utils::has_attr(cx.tcx.hir_attrs(item.hir_id()), sym::test) {
            return inner_is_gpui_test;
        }
        if ident.name.as_str().starts_with("__") {
            inner_is_gpui_test = true;
        }
    }
    false
}

fn is_exempt_sleep<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) -> bool {
    is_polling_wait(cx, expr.hir_id)
        || is_measured_sleep(cx, expr.hir_id)
        || is_spawned_producer_sleep(cx, expr)
}

fn is_thread_sleep(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    let ExprKind::Call(func, _) = &expr.kind else {
        return false;
    };
    call_def_id(cx, func).is_some_and(|def_id| {
        matches!(
            cx.tcx.def_path_str(def_id).as_str(),
            "std::thread::sleep" | "core::thread::sleep"
        )
    })
}

fn is_real_timer_call<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) -> bool {
    match &expr.kind {
        ExprKind::Call(func, args) => {
            args.first()
                .is_some_and(|arg| is_constant_duration(cx, arg))
                && call_def_id(cx, func).is_some_and(|def_id| {
                    REAL_TIMER_PATHS.contains(&cx.tcx.def_path_str(def_id).as_str())
                })
        }
        ExprKind::MethodCall(segment, receiver, args, _) => {
            if segment.ident.name.as_str() != "timer"
                || !args
                    .first()
                    .is_some_and(|arg| is_constant_duration(cx, arg))
                || is_simulated_timer(cx, expr, receiver)
            {
                return false;
            }
            // A `.timer(..)` that is not proven simulated runs on a real
            // clock: flag only those, never an unknown trait object.
            cx.typeck_results()
                .type_dependent_def_id(expr.hir_id)
                .is_some()
        }
        _ => false,
    }
}

fn is_simulated_timer<'tcx>(
    cx: &LateContext<'tcx>,
    expr: &Expr<'tcx>,
    receiver: &Expr<'tcx>,
) -> bool {
    if receiver_ty_is_test_scheduler(cx, receiver) {
        return true;
    }
    // The `Scheduler` trait method: a receiver proven to be the real
    // platform scheduler is real; a test scheduler was handled above and
    // a trait object cannot be proven real from the call alone.
    if is_scheduler_trait_timer(cx, expr) {
        return !receiver_ty_is(cx, receiver, "PlatformScheduler");
    }
    cx.typeck_results()
        .type_dependent_def_id(expr.hir_id)
        .is_some_and(|def_id| SIMULATED_TIMER_PATHS.contains(&cx.tcx.def_path_str(def_id).as_str()))
}

fn is_scheduler_trait_timer(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    cx.typeck_results()
        .type_dependent_def_id(expr.hir_id)
        .is_some_and(|def_id| cx.tcx.def_path_str(def_id) == "scheduler::Scheduler::timer")
}

fn receiver_ty_is(cx: &LateContext<'_>, receiver: &Expr<'_>, type_name: &str) -> bool {
    let ty = cx.typeck_results().expr_ty(receiver);
    ty_is_named(cx, ty, type_name)
}

fn ty_is_named(cx: &LateContext<'_>, ty: Ty<'_>, type_name: &str) -> bool {
    let ty = ty.peel_refs();
    if let Some(adt) = ty.ty_adt_def()
        && cx.tcx.item_name(adt.did()).as_str() == type_name
        && matches!(
            cx.tcx.crate_name(adt.did().krate).as_str(),
            "scheduler" | "gpui"
        )
    {
        return true;
    }
    // `Arc<TestScheduler>`, `Rc<_>`, `Box<_>`: look through the wrapper.
    if let rustc_middle::ty::TyKind::Adt(adt, args) = ty.kind()
        && matches!(cx.tcx.item_name(adt.did()).as_str(), "Arc" | "Rc" | "Box")
        && let Some(inner) = args.types().next()
    {
        return ty_is_named(cx, inner, type_name);
    }
    false
}

fn receiver_ty_is_test_scheduler(cx: &LateContext<'_>, receiver: &Expr<'_>) -> bool {
    receiver_ty_is(cx, receiver, "TestScheduler")
}

fn call_def_id(cx: &LateContext<'_>, func: &Expr<'_>) -> Option<DefId> {
    let ExprKind::Path(qpath) = &func.kind else {
        return None;
    };
    match cx.qpath_res(qpath, func.hir_id) {
        Res::Def(DefKind::Fn | DefKind::AssocFn, def_id) => Some(def_id),
        _ => None,
    }
}

/// Whether the sleep sits between two looks: in a `while` loop (its
/// condition is a look), in a loop whose body conditionally exits, or in
/// the closure of an iterator search that polls it. A closure boundary
/// stops the search; a loop inside a spawned closure is found first. A
/// count-only or unconditional loop is not a look and does not exempt.
fn is_polling_wait(cx: &LateContext<'_>, hir_id: HirId) -> bool {
    let mut parents = cx.tcx.hir_parent_iter(hir_id).peekable();
    while let Some((_parent_id, node)) = parents.next() {
        match node {
            Node::Expr(parent) => match &parent.kind {
                ExprKind::Loop(block, _, source, _) => {
                    if loop_block_is_polling(cx, block, *source) {
                        return true;
                    }
                }
                ExprKind::Closure(_) => {
                    return parents
                        .next()
                        .is_some_and(|(_, next)| is_polling_call(next));
                }
                _ => {}
            },
            Node::Item(_) | Node::ImplItem(_) | Node::TraitItem(_) => return false,
            _ => {}
        }
    }
    false
}

fn loop_block_is_polling<'tcx>(
    cx: &LateContext<'tcx>,
    block: &'tcx rustc_hir::Block<'tcx>,
    source: LoopSource,
) -> bool {
    if source == LoopSource::While {
        return block_ends_look(cx, block);
    }
    block_has_conditional_exit(cx, block)
}

fn block_ends_look<'tcx>(cx: &LateContext<'tcx>, block: &'tcx rustc_hir::Block<'tcx>) -> bool {
    block_has_conditional_exit(cx, block) || block_has_deadline_exit(cx, block)
}

fn block_has_deadline_exit<'tcx>(
    cx: &LateContext<'tcx>,
    block: &'tcx rustc_hir::Block<'tcx>,
) -> bool {
    let mut found = false;
    for stmt in block.stmts.iter() {
        if let rustc_hir::StmtKind::Expr(inner) = &stmt.kind
            && stmt_is_deadline_exit(cx, inner)
        {
            found = true;
        }
    }
    if let Some(tail) = block.expr
        && stmt_is_deadline_exit(cx, tail)
    {
        found = true;
    }
    found
}

fn stmt_is_deadline_exit<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) -> bool {
    let mut found = false;
    for_each_expr(cx, expr, |inner| -> ControlFlow<()> {
        if is_assert_or_panic(cx, inner) {
            found = true;
        }
        ControlFlow::Continue(())
    });
    found
}

fn block_has_conditional_exit<'tcx>(
    cx: &LateContext<'tcx>,
    block: &'tcx rustc_hir::Block<'tcx>,
) -> bool {
    block.stmts.iter().any(|stmt| statement_has_exit(cx, stmt))
        || block.expr.is_some_and(|tail| body_has_exit(cx, tail))
}

fn statement_has_exit<'tcx>(cx: &LateContext<'tcx>, stmt: &'tcx rustc_hir::Stmt<'tcx>) -> bool {
    match &stmt.kind {
        rustc_hir::StmtKind::Expr(inner) => body_has_exit(cx, inner),
        rustc_hir::StmtKind::Let(local) => {
            local.els.is_some() || local.init.is_some_and(|init| body_has_exit(cx, init))
        }
        _ => false,
    }
}

fn body_has_exit<'tcx>(cx: &LateContext<'tcx>, body: &'tcx Expr<'tcx>) -> bool {
    let mut found = false;
    for_each_expr(cx, body, |expr| -> ControlFlow<()> {
        if branch_has_exit(expr) {
            found = true;
        }
        ControlFlow::Continue(())
    });
    found
}

/// A conditional whose branch leaves the loop or the function: `break`,
/// `return` or `continue` inside an `if`, a match arm, or a `let ... else`.
fn branch_has_exit(expr: &Expr<'_>) -> bool {
    match &expr.kind {
        ExprKind::If(_, then, otherwise) => {
            branch_expr_has_exit(then) || otherwise.is_some_and(|branch| branch_has_exit(branch))
        }
        ExprKind::Match(_, arms, _) => arms.iter().any(|arm| branch_expr_has_exit(arm.body)),
        ExprKind::Let(let_expr) => branch_expr_has_exit(let_expr.init),
        ExprKind::Block(block, _) => block_has_branch_exit(block),
        ExprKind::Loop(..) if is_while_loop(expr) => {
            // The sleeper may sit in the body of the `if` that the while
            // desugars to, which `for_each_expr` already visits; the
            // condition itself is the look, and a nested while may be the
            // polling loop even when an outer count loop is not.
            false
        }
        _ => false,
    }
}

fn block_has_branch_exit(block: &rustc_hir::Block<'_>) -> bool {
    block.stmts.iter().any(|stmt| match &stmt.kind {
        rustc_hir::StmtKind::Expr(inner) => branch_has_exit(inner),
        rustc_hir::StmtKind::Let(local) => local.els.is_some(),
        _ => false,
    }) || block.expr.is_some_and(branch_has_exit)
}

fn is_while_loop(expr: &Expr<'_>) -> bool {
    matches!(&expr.kind, ExprKind::Loop(_, _, LoopSource::While, _))
}

fn branch_expr_has_exit(expr: &Expr<'_>) -> bool {
    use clippy_utils::visitors::for_each_expr_without_closures;
    for_each_expr_without_closures(expr, |inner| -> ControlFlow<()> {
        if matches!(inner.kind, ExprKind::Break(..) | ExprKind::Ret(..)) {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })
    .is_some()
}

/// Whether the sleep is the workload of a spawned async task whose real
/// duration the enclosing test asserts on: the elapsed time is the
/// quantity under test, so no simulated clock can stand in for it.
fn is_measured_sleep(cx: &LateContext<'_>, hir_id: HirId) -> bool {
    has_spawn_above_async(cx, hir_id)
}

fn has_spawn_above_async(cx: &LateContext<'_>, hir_id: HirId) -> bool {
    let mut parents = cx.tcx.hir_parent_iter(hir_id).peekable();
    let mut seen_async = false;
    while let Some((_parent_id, node)) = parents.next() {
        match spawn_search_step(node, &mut seen_async) {
            SpawnStep::Found => return true,
            SpawnStep::Stop => return false,
            SpawnStep::Continue => {}
        }
    }
    false
}

enum SpawnStep {
    Found,
    Stop,
    Continue,
}

fn spawn_search_step(node: Node<'_>, seen_async: &mut bool) -> SpawnStep {
    match node {
        Node::Expr(parent) if is_async_closure(parent) => {
            *seen_async = true;
            SpawnStep::Continue
        }
        Node::Expr(_) if *seen_async && is_spawn_call(node) => SpawnStep::Found,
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

fn is_spawn_call(node: Node<'_>) -> bool {
    let Node::Expr(parent) = node else {
        return false;
    };
    match &parent.kind {
        ExprKind::MethodCall(segment, ..) => {
            let name = segment.ident.name.as_str();
            name == "spawn" || name.starts_with("spawn_")
        }
        ExprKind::Call(func, _) => {
            let ExprKind::Path(qpath) = &func.kind else {
                return false;
            };
            matches!(qpath, QPath::Resolved(_, path) if path.segments.last().is_some_and(|seg| seg.ident.name.as_str().starts_with("spawn")))
        }
        _ => false,
    }
}

fn is_spawned_producer_sleep<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) -> bool {
    let mut parents = cx.tcx.hir_parent_iter(expr.hir_id).peekable();
    while let Some((_parent_id, node)) = parents.next() {
        match node {
            Node::Expr(parent) => match &parent.kind {
                ExprKind::Closure(closure) => {
                    let spawned = parents
                        .by_ref()
                        .take(4)
                        .any(|(_, next)| is_thread_spawn_call(cx, next));
                    return spawned_inserted(ProducerCheck { cx, closure, expr }, spawned);
                }
                ExprKind::Loop(..) => {}
                _ => {}
            },
            Node::Item(_) | Node::ImplItem(_) | Node::TraitItem(_) => return false,
            _ => {}
        }
    }
    false
}

struct ProducerCheck<'a, 'tcx> {
    cx: &'a LateContext<'tcx>,
    closure: &'tcx rustc_hir::Closure<'tcx>,
    expr: &'tcx Expr<'tcx>,
}

fn spawned_inserted<'tcx>(check: ProducerCheck<'_, 'tcx>, spawned: bool) -> bool {
    let ProducerCheck { cx, closure, expr } = check;
    spawned
        && (closure_sends_on_channel_after(cx, closure, expr.span)
            && enclosing_fn_awaits_receiver(cx, expr.hir_id)
            || closure_text_sends_and_fn_awaits(cx, closure, expr))
}

fn closure_text_sends_and_fn_awaits<'tcx>(
    cx: &LateContext<'tcx>,
    closure: &'tcx rustc_hir::Closure<'tcx>,
    sleep: &'tcx Expr<'tcx>,
) -> bool {
    let closure_span = cx.tcx.hir_body(closure.body).value.span;
    let Some(closure_text) = snippet_opt(cx, closure_span) else {
        return false;
    };
    let Some(sleep_text) = snippet_opt(cx, sleep.span) else {
        return false;
    };
    let Some(sleep_pos) = closure_text.find(&sleep_text) else {
        return false;
    };
    let after = closure_text
        .get(sleep_pos + sleep_text.len()..)
        .unwrap_or("");
    let sends = CHANNEL_SEND_METHODS
        .iter()
        .any(|method| after.contains(&format!(".{method}(")));
    if !sends {
        return false;
    }
    let owner = cx.tcx.hir_enclosing_body_owner(sleep.hir_id);
    let fn_span = cx.tcx.def_span(owner.to_def_id());
    snippet_opt(cx, fn_span).is_some_and(|text| {
        (text.contains(".next()") || text.contains(".recv()"))
            && CHANNEL_SEND_METHODS
                .iter()
                .any(|method| text.contains(&format!(".{method}(")))
    })
}

fn closure_sends_on_channel_after<'tcx>(
    cx: &LateContext<'tcx>,
    closure: &'tcx rustc_hir::Closure<'tcx>,
    sleep_span: Span,
) -> bool {
    let body = cx.tcx.hir_body(closure.body);
    let mut found = false;
    for_each_expr(cx, body.value, |expr| -> ControlFlow<()> {
        if expr.span.lo() > sleep_span.lo()
            && let ExprKind::MethodCall(segment, receiver, ..) = &expr.kind
            && CHANNEL_SEND_METHODS.contains(&segment.ident.name.as_str())
            && receiver_is_channel_sender(cx, receiver)
        {
            found = true;
        }
        ControlFlow::Continue(())
    });
    found
}

fn receiver_is_channel_sender(cx: &LateContext<'_>, receiver: &Expr<'_>) -> bool {
    let ty = cx.typeck_results().expr_ty(receiver).peel_refs();
    ty_is_channel_sender(cx, ty)
}

fn ty_is_channel_sender(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let ty = ty.peel_refs();
    let Some(adt) = ty.ty_adt_def() else {
        return false;
    };
    let name = cx.tcx.item_name(adt.did()).as_str().to_owned();
    let krate = cx.tcx.crate_name(adt.did().krate).as_str().to_owned();
    if matches!(name.as_str(), "Sender" | "UnboundedSender" | "SyncSender")
        && matches!(
            krate.as_str(),
            "futures_channel" | "futures" | "flume" | "std" | "alloc" | "gpui"
        )
    {
        return true;
    }
    if matches!(
        name.as_str(),
        "ChannelTx" | "Sender" | "UnboundedSender" | "SyncSender"
    ) {
        return true;
    }
    false
}

fn enclosing_fn_awaits_receiver(cx: &LateContext<'_>, hir_id: HirId) -> bool {
    let owner = cx.tcx.hir_enclosing_body_owner(hir_id);
    let body = cx.tcx.hir_body_owned_by(owner);
    let mut found = false;
    for_each_expr(cx, body.value, |expr| -> ControlFlow<()> {
        if looks_like_receiver_await(cx, expr) {
            found = true;
        }
        ControlFlow::Continue(())
    });
    found
}

fn looks_like_receiver_await(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    let _ = cx;
    match &expr.kind {
        ExprKind::MethodCall(segment, receiver, ..) => {
            let name = segment.ident.name.as_str();
            (name == "next" || name == "recv") && receiver_is_channel_receiver(cx, receiver)
        }
        ExprKind::Yield(inner, _) => matches!(
            &inner.kind,
            ExprKind::MethodCall(segment, receiver, ..)
                if (segment.ident.name.as_str() == "next" || segment.ident.name.as_str() == "recv")
                    && receiver_is_channel_receiver(cx, receiver)
        ),
        _ => false,
    }
}

fn receiver_is_channel_receiver(cx: &LateContext<'_>, receiver: &Expr<'_>) -> bool {
    let ty = cx.typeck_results().expr_ty(receiver).peel_refs();
    let ty = ty.peel_refs();
    if let Some(adt) = ty.ty_adt_def() {
        let name = cx.tcx.item_name(adt.did()).as_str().to_owned();
        return matches!(
            name.as_str(),
            "ChannelRx" | "Receiver" | "UnboundedReceiver"
        );
    }
    // `&mut rx` / `rx` through a local: fall back to the written shape.
    let _ = receiver;
    true
}

fn is_assert_or_panic(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    if snippet_opt(cx, expr.span)
        .is_some_and(|text| text.starts_with("assert") || text.starts_with("panic"))
    {
        return true;
    }
    match &expr.kind {
        ExprKind::Call(func, _) => {
            let ExprKind::Path(qpath) = &func.kind else {
                return false;
            };
            matches!(cx.qpath_res(qpath, func.hir_id), Res::Def(_, def_id)
            if {
                let name = cx.tcx.item_name(def_id).as_str().to_owned();
                name == "assert" || name == "panic"
            })
        }
        _ => false,
    }
}

fn is_thread_spawn_call(cx: &LateContext<'_>, node: Node<'_>) -> bool {
    let Node::Expr(parent) = node else {
        return false;
    };
    let ExprKind::Call(func, _) = &parent.kind else {
        return false;
    };
    call_def_id(cx, func).is_some_and(|def_id| cx.tcx.def_path_str(def_id) == "std::thread::spawn")
}

fn is_polling_call(node: Node<'_>) -> bool {
    let Node::Expr(parent) = node else {
        return false;
    };
    let ExprKind::MethodCall(segment, ..) = &parent.kind else {
        return false;
    };
    POLLING_METHODS.contains(&segment.ident.name.as_str())
}

/// A duration built from literals and constants, such as
/// `Duration::from_millis(10)`, a named constant, or constants added
/// together. A local variable is not a constant, even when it is only ever
/// given one value: the call sites that pass one are computed waits.
fn is_constant_duration(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    match &expr.kind {
        ExprKind::Lit(_) => true,
        ExprKind::Path(qpath) => is_constant_path(cx, qpath, expr.hir_id),
        ExprKind::Call(func, args) => {
            is_duration_constructor(cx, func)
                && args.iter().all(|arg| is_constant_duration(cx, arg))
        }
        ExprKind::Binary(..) => is_constant_binary(cx, expr),
        ExprKind::Block(block, _) => block
            .expr
            .is_some_and(|tail| is_constant_duration(cx, tail)),
        _ => false,
    }
}

fn is_constant_binary(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    let ExprKind::Binary(op, lhs, rhs) = &expr.kind else {
        return false;
    };
    matches!(
        op.node,
        BinOpKind::Add | BinOpKind::Sub | BinOpKind::Mul | BinOpKind::Div
    ) && is_constant_duration(cx, lhs)
        && is_constant_duration(cx, rhs)
}

fn is_constant_path(cx: &LateContext<'_>, qpath: &QPath<'_>, hir_id: HirId) -> bool {
    matches!(
        cx.qpath_res(qpath, hir_id),
        Res::Def(DefKind::Const { .. } | DefKind::AssocConst { .. }, _)
    )
}

fn is_duration_constructor(cx: &LateContext<'_>, func: &Expr<'_>) -> bool {
    let Some(def_id) = call_def_id(cx, func) else {
        return false;
    };
    let path = cx.tcx.def_path_str(def_id);
    let name: Symbol = cx.tcx.item_name(def_id);
    (path.starts_with("core::time::Duration::") || path.starts_with("std::time::Duration::"))
        && name.as_str().starts_with("from_")
}
