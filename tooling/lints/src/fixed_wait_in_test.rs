use clippy_utils::diagnostics::span_lint;
use clippy_utils::is_in_test;
use clippy_utils::source::snippet_opt;
use clippy_utils::sym;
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

/// The nearest ancestor that holds a `Cargo.toml`: the crate root.
fn crate_root_for(path: &std::path::Path) -> Option<PathBuf> {
    let mut ancestor = path.parent()?.to_path_buf();
    loop {
        if ancestor.join("Cargo.toml").exists() {
            return Some(ancestor);
        }
        if !ancestor.pop() {
            return None;
        }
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
    // anchor to the crate root — the nearest ancestor holding a
    // `Cargo.toml` — so a `tests` folder below that crate counts without
    // a checkout folder named `tests` above the crate turning its
    // production code into test code.
    crate_root_for(path)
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
    crate::fixed_wait_polling::is_polling_wait(cx, expr.hir_id)
        || crate::fixed_wait_measured::is_measured_sleep(cx, expr.hir_id)
        || crate::fixed_wait_producer::is_spawned_producer_sleep(cx, expr)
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

pub(crate) fn call_def_id(cx: &LateContext<'_>, func: &Expr<'_>) -> Option<DefId> {
    let ExprKind::Path(qpath) = &func.kind else {
        return None;
    };
    match cx.qpath_res(qpath, func.hir_id) {
        Res::Def(DefKind::Fn | DefKind::AssocFn, def_id) => Some(def_id),
        _ => None,
    }
}

pub(crate) fn local_of_expr(expr: &Expr<'_>) -> Option<HirId> {
    match &expr.kind {
        ExprKind::Path(qpath) => local_of(qpath),
        ExprKind::AddrOf(_, _, inner) => local_of_expr(inner),
        _ => None,
    }
}

fn local_of(qpath: &QPath<'_>) -> Option<HirId> {
    let QPath::Resolved(_, path) = qpath else {
        return None;
    };
    match path.segments.first() {
        Some(segment) if path.segments.len() == 1 => match segment.res {
            Res::Local(local) => Some(local),
            _ => None,
        },
        _ => None,
    }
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
