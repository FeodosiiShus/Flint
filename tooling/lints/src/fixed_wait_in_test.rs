use clippy_utils::diagnostics::span_lint;
use clippy_utils::{expr_or_init, sym};
use rustc_ast::ast::LitKind;
use rustc_hir::attrs::CfgEntry;
use rustc_hir::def::{DefKind, Res};
use rustc_hir::def_id::DefId;
use rustc_hir::intravisit::{Visitor, walk_block, walk_expr};
use rustc_hir::{
    AssignOpKind, BinOpKind, CRATE_HIR_ID, Expr, ExprKind, HirId, Item, ItemKind, LoopSource, Node,
    QPath, find_attr,
};
use rustc_lint::{LateContext, LateLintPass};
use rustc_middle::mir::ConstValue;
use rustc_middle::mir::interpret::Scalar;
use rustc_middle::ty::{self, Ty};
use rustc_span::{DesugaringKind, Span};

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a test that waits for a fixed time:
    ///
    /// * `std::thread::sleep` with any duration;
    /// * `.timer(..)` with a constant duration on the real clock.
    ///
    /// A test is a `#[test]`, a `#[gpui::test]` or code under `#[cfg(test)]`.
    /// A sleep between two checks in a loop that ends when what it waits for
    /// is there or after a time limit is not reported: that is how a test
    /// waits for a real process. A `.timer(..)` on the simulated clock of a
    /// GPUI test, such as `cx.background_executor.timer(..)`, is not reported
    /// either, because the test moves that clock forward itself. Code outside
    /// tests is not checked.
    ///
    /// ### Why is this bad?
    ///
    /// A test that waits for a fixed time passes only because the code is
    /// fast or slow enough, and fails now and then on a busy machine. Wait
    /// for the end itself, such as with `run_until_parked`, `advance_clock`
    /// or a condition, instead of a fixed time.
    pub FIXED_WAIT_IN_TEST,
    Allow,
    "a test waits for a fixed time instead of for the end of the work"
}

pub(crate) struct FixedWaitInTest;

rustc_session::impl_lint_pass!(FixedWaitInTest => [FIXED_WAIT_IN_TEST]);

/// A closure passed to one of these iterator methods runs once per item and
/// stops as soon as the predicate decides, so a sleep in it is a poll interval.
const SHORT_CIRCUIT_ITERATOR_METHODS: &[&str] = &[
    "any",
    "all",
    "find",
    "find_map",
    "position",
    "rposition",
    "try_find",
];

const DURATION_CONSTRUCTORS: &[&str] = &[
    "new",
    "from_secs",
    "from_millis",
    "from_micros",
    "from_nanos",
    "from_nanos_u128",
    "from_secs_f32",
    "from_secs_f64",
    "from_weeks",
    "from_days",
    "from_hours",
    "from_mins",
];

const DISPATCHER_TYPE_NAMES: &[&str] = &["ThreadedDispatcher", "PlatformScheduler"];
const TEST_DISPATCHER_TYPE_NAMES: &[&str] = &["TestDispatcher", "TestScheduler", "TestPlatform"];

impl<'tcx> LateLintPass<'tcx> for FixedWaitInTest {
    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if expr.span.from_expansion() {
            return;
        }
        if is_std_thread_sleep(cx, expr) {
            report_unless_waiting_in_loop(cx, expr);
            return;
        }
        if let Some((receiver, duration)) = timer_call(cx, expr)
            && is_constant_duration(cx, duration)
            && timer_uses_real_clock(cx, receiver)
        {
            report_unless_waiting_in_loop(cx, expr);
        }
    }
}

fn report_unless_waiting_in_loop<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
    if !is_in_test_code(cx, expr.hir_id) || is_in_polling_loop(cx, expr.hir_id) {
        return;
    }
    span_lint(
        cx,
        FIXED_WAIT_IN_TEST,
        expr.span,
        "a test waits for a fixed time instead of for the end of the work",
    );
}

fn is_std_thread_sleep(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    let ExprKind::Call(callee, _) = &expr.kind else {
        return false;
    };
    let ExprKind::Path(qpath) = &callee.kind else {
        return false;
    };
    let Res::Def(DefKind::Fn, def_id) = cx.qpath_res(qpath, callee.hir_id) else {
        return false;
    };
    cx.tcx.def_path_str(def_id) == "std::thread::sleep"
}

fn timer_call<'tcx>(
    cx: &LateContext<'tcx>,
    expr: &'tcx Expr<'tcx>,
) -> Option<(&'tcx Expr<'tcx>, &'tcx Expr<'tcx>)> {
    let ExprKind::MethodCall(segment, receiver, args, _) = &expr.kind else {
        return None;
    };
    if segment.ident.name.as_str() != "timer" {
        return None;
    }
    let receiver_type = cx.typeck_results().expr_ty(receiver);
    if !is_clock_type(cx, receiver_type) {
        return None;
    }
    let duration = args.first()?;
    Some((receiver, duration))
}

fn is_clock_type(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let Some(adt) = ty.peel_refs().ty_adt_def() else {
        return false;
    };
    let crate_name = cx.tcx.crate_name(adt.did().krate);
    let type_name = cx.tcx.item_name(adt.did());
    match crate_name.as_str() {
        "gpui" => type_name.as_str() == "BackgroundExecutor",
        "scheduler" => matches!(
            type_name.as_str(),
            "BackgroundExecutor" | "LocalExecutor" | "TestScheduler" | "PlatformScheduler"
        ),
        _ => false,
    }
}

fn is_in_test_code(cx: &LateContext<'_>, id: HirId) -> bool {
    if is_integration_test_crate(cx) || crate_is_cfg_test(cx) {
        return true;
    }
    std::iter::once(id)
        .chain(cx.tcx.hir_parent_id_iter(id))
        .any(|ancestor| {
            is_test_marker(cx, ancestor)
                || matches!(
                    cx.tcx.hir_node(ancestor),
                    Node::Item(item) if item_is_test_function(cx, item)
                )
        })
}

fn item_is_test_function(cx: &LateContext<'_>, item: &Item<'_>) -> bool {
    let ItemKind::Fn { ident, .. } = &item.kind else {
        return false;
    };
    let module = cx.tcx.parent_module(item.hir_id());
    let name = ident.name.as_str();
    cx.tcx
        .hir_module_items(module)
        .free_items()
        .any(|sibling_id| {
            let sibling = cx.tcx.hir_item(sibling_id);
            find_attr!(cx.tcx.hir_attrs(sibling.hir_id()), RustcTestMarker(symbol) => symbol)
                .is_some_and(|symbol| {
                    let symbol = symbol.as_str();
                    symbol == name || symbol.ends_with(&format!("::{name}"))
                })
        })
}

fn is_integration_test_crate(cx: &LateContext<'_>) -> bool {
    if !cx.tcx.sess.is_test_crate() {
        return false;
    }
    let root = cx.tcx.sess.local_crate_source_file();
    root.as_ref()
        .and_then(|root| root.local_path())
        .is_some_and(|root| {
            root.ancestors()
                .skip(1)
                .any(|folder| folder.ends_with("tests"))
        })
}

fn crate_is_cfg_test(cx: &LateContext<'_>) -> bool {
    cfg_trace_requires_test(cx, CRATE_HIR_ID)
}

fn is_test_marker(cx: &LateContext<'_>, id: HirId) -> bool {
    find_attr!(cx.tcx.hir_attrs(id), RustcTestMarker(..)) || cfg_trace_requires_test(cx, id)
}

fn cfg_trace_requires_test(cx: &LateContext<'_>, id: HirId) -> bool {
    find_attr!(cx.tcx.hir_attrs(id), CfgTrace(conditions) => conditions).is_some_and(|conditions| {
        conditions
            .iter()
            .any(|(condition, _)| requires_test(condition))
    })
}

fn requires_test(condition: &CfgEntry) -> bool {
    match condition {
        CfgEntry::Any(parts, _) => parts.iter().all(requires_test),
        CfgEntry::All(parts, _) => parts.iter().any(requires_test),
        CfgEntry::NameValue { name, value, .. } => value.is_none() && *name == sym::test,
        CfgEntry::Not(..) | CfgEntry::Bool(..) | CfgEntry::Version(..) => false,
    }
}

fn is_in_polling_loop<'tcx>(cx: &LateContext<'tcx>, id: HirId) -> bool {
    for (_parent_id, node) in cx.tcx.hir_parent_iter(id) {
        match node {
            Node::Expr(expr) => match &expr.kind {
                ExprKind::Closure(_) => {
                    return is_short_circuit_iterator_closure(cx, expr.hir_id);
                }
                ExprKind::Loop(block, _, source, _) => {
                    if block_has_user_exit(cx, block)
                        || while_exits_on_condition(cx, block, *source)
                    {
                        return true;
                    }
                }
                _ => {}
            },
            Node::Item(_) | Node::ImplItem(_) | Node::TraitItem(_) | Node::AnonConst(_) => {
                return false;
            }
            _ => {}
        }
    }
    false
}

fn is_short_circuit_iterator_closure<'tcx>(cx: &LateContext<'tcx>, closure_id: HirId) -> bool {
    let Some((_parent_id, parent)) = cx.tcx.hir_parent_iter(closure_id).next() else {
        return false;
    };
    let Node::Expr(expr) = parent else {
        return false;
    };
    let ExprKind::MethodCall(segment, _, _, _) = &expr.kind else {
        return false;
    };
    SHORT_CIRCUIT_ITERATOR_METHODS.contains(&segment.ident.name.as_str())
}

fn while_exits_on_condition<'tcx>(
    cx: &LateContext<'tcx>,
    block: &'tcx rustc_hir::Block<'tcx>,
    source: LoopSource,
) -> bool {
    if !matches!(source, LoopSource::While) || !block.stmts.is_empty() {
        return false;
    }
    let Some(expr) = block.expr else {
        return false;
    };
    let ExprKind::If(condition, body, _) = &expr.kind else {
        return false;
    };
    !is_always_true(condition) && !is_fixed_count_bound(cx, condition, body)
}

fn is_always_true(expr: &Expr<'_>) -> bool {
    matches!(
        &expr.kind,
        ExprKind::Lit(literal) if matches!(literal.node, LitKind::Bool(true))
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CounterMovement {
    Up,
    Down,
    Either,
}

impl CounterMovement {
    fn allows(self, actual: CounterMovement) -> bool {
        self == CounterMovement::Either || self == actual
    }
}

#[derive(Clone, Copy)]
struct CounterBound<'a> {
    counter: &'a Expr<'a>,
    bound: &'a Expr<'a>,
    movement: CounterMovement,
}

fn is_fixed_count_bound<'tcx>(
    cx: &LateContext<'tcx>,
    expr: &'tcx Expr<'tcx>,
    body: &'tcx Expr<'tcx>,
) -> bool {
    let ExprKind::Binary(op, left, right) = &expr.kind else {
        return false;
    };
    match op.node {
        BinOpKind::Lt | BinOpKind::Le => {
            let upto = CounterBound {
                counter: left,
                bound: right,
                movement: CounterMovement::Up,
            };
            let beyond = CounterBound {
                counter: right,
                bound: left,
                movement: CounterMovement::Down,
            };
            counter_moves_to_bound(cx, body, upto) || counter_moves_to_bound(cx, body, beyond)
        }
        BinOpKind::Gt | BinOpKind::Ge => {
            let above = CounterBound {
                counter: left,
                bound: right,
                movement: CounterMovement::Down,
            };
            let below = CounterBound {
                counter: right,
                bound: left,
                movement: CounterMovement::Up,
            };
            counter_moves_to_bound(cx, body, above) || counter_moves_to_bound(cx, body, below)
        }
        BinOpKind::Ne => {
            let left_bound = CounterBound {
                counter: left,
                bound: right,
                movement: CounterMovement::Either,
            };
            let right_bound = CounterBound {
                counter: right,
                bound: left,
                movement: CounterMovement::Either,
            };
            counter_moves_to_bound(cx, body, left_bound)
                || counter_moves_to_bound(cx, body, right_bound)
        }
        _ => false,
    }
}

fn counter_moves_to_bound<'tcx>(
    cx: &LateContext<'tcx>,
    body: &'tcx Expr<'tcx>,
    test: CounterBound<'tcx>,
) -> bool {
    let Some(counter_id) = local_binding_id(cx, test.counter) else {
        return false;
    };
    if !positive_integer_constant(cx, test.bound) {
        return false;
    }
    let mut finder = CounterMovementFinder {
        cx,
        counter: counter_id,
        movement: test.movement,
        found: false,
    };
    walk_expr(&mut finder, body);
    finder.found
}

fn local_binding_id(cx: &LateContext<'_>, expr: &Expr<'_>) -> Option<HirId> {
    let ExprKind::Path(qpath) = &expr.kind else {
        return None;
    };
    match cx.qpath_res(qpath, expr.hir_id) {
        Res::Local(id) => Some(id),
        _ => None,
    }
}

fn positive_integer_constant(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    match &expr.kind {
        ExprKind::Lit(literal) => matches!(literal.node, LitKind::Int(value, _) if value > 0),
        ExprKind::Path(qpath) => positive_named_constant(cx, qpath, expr.hir_id),
        _ => false,
    }
}

fn positive_named_constant(cx: &LateContext<'_>, qpath: &QPath<'_>, hir_id: HirId) -> bool {
    let Res::Def(DefKind::Const { .. } | DefKind::AssocConst { .. }, def_id) =
        cx.qpath_res(qpath, hir_id)
    else {
        return false;
    };
    let Ok(ConstValue::Scalar(Scalar::Int(value))) = cx.tcx.const_eval_poly(def_id) else {
        return false;
    };
    match cx.tcx.type_of(def_id).instantiate_identity().kind() {
        ty::Int(_) => value.to_int(value.size()) > 0,
        ty::Uint(_) => value.to_uint(value.size()) > 0,
        _ => false,
    }
}

struct CounterMovementFinder<'a, 'tcx> {
    cx: &'a LateContext<'tcx>,
    counter: HirId,
    movement: CounterMovement,
    found: bool,
}

impl<'tcx> Visitor<'tcx> for CounterMovementFinder<'_, 'tcx> {
    fn visit_expr(&mut self, expr: &'tcx Expr<'tcx>) {
        if self.found {
            return;
        }
        if let Some(direction) = assignment_movement(self.cx, expr, self.counter)
            && self.movement.allows(direction)
        {
            self.found = true;
            return;
        }
        match &expr.kind {
            ExprKind::Closure(_) => {}
            _ => walk_expr(self, expr),
        }
    }
}

fn assignment_movement(
    cx: &LateContext<'_>,
    expr: &Expr<'_>,
    counter: HirId,
) -> Option<CounterMovement> {
    if let ExprKind::AssignOp(op, lhs, _) = &expr.kind {
        if local_binding_id(cx, lhs) != Some(counter) {
            return None;
        }
        return assign_op_movement(op.node);
    }
    assign_value_movement(cx, expr, counter)
}

fn assign_op_movement(kind: AssignOpKind) -> Option<CounterMovement> {
    match kind {
        AssignOpKind::AddAssign => Some(CounterMovement::Up),
        AssignOpKind::SubAssign => Some(CounterMovement::Down),
        _ => None,
    }
}

fn assign_value_movement(
    cx: &LateContext<'_>,
    expr: &Expr<'_>,
    counter: HirId,
) -> Option<CounterMovement> {
    let ExprKind::Assign(lhs, rhs, _) = &expr.kind else {
        return None;
    };
    if local_binding_id(cx, lhs) != Some(counter) {
        return None;
    }
    movement_from_update(cx, rhs, counter)
}

fn movement_from_update(
    cx: &LateContext<'_>,
    rhs: &Expr<'_>,
    counter: HirId,
) -> Option<CounterMovement> {
    let ExprKind::Binary(op, left, right) = &rhs.kind else {
        return None;
    };
    let updates_counter =
        local_binding_id(cx, left) == Some(counter) || local_binding_id(cx, right) == Some(counter);
    if !updates_counter {
        return None;
    }
    arithmetic_movement(op.node)
}

fn arithmetic_movement(kind: BinOpKind) -> Option<CounterMovement> {
    match kind {
        BinOpKind::Add => Some(CounterMovement::Up),
        BinOpKind::Sub => Some(CounterMovement::Down),
        _ => None,
    }
}

fn block_has_user_exit<'tcx>(cx: &LateContext<'tcx>, block: &'tcx rustc_hir::Block<'tcx>) -> bool {
    let mut finder = LoopExitFinder {
        cx,
        nested_loops: 0,
        found: false,
    };
    walk_block(&mut finder, block);
    finder.found
}

struct LoopExitFinder<'a, 'tcx> {
    cx: &'a LateContext<'tcx>,
    nested_loops: usize,
    found: bool,
}

impl<'tcx> Visitor<'tcx> for LoopExitFinder<'_, 'tcx> {
    fn visit_expr(&mut self, expr: &'tcx Expr<'tcx>) {
        if self.found {
            return;
        }
        match &expr.kind {
            ExprKind::Closure(_) => {}
            ExprKind::Loop(block, _, _, _) => self.visit_nested_loop(block),
            ExprKind::Call(..) | ExprKind::Break(..) | ExprKind::Ret(_) => {
                if self.is_loop_exit(expr) {
                    self.found = true;
                }
            }
            _ => walk_expr(self, expr),
        }
    }
}

impl<'tcx> LoopExitFinder<'_, 'tcx> {
    fn visit_nested_loop(&mut self, block: &'tcx rustc_hir::Block<'tcx>) {
        self.nested_loops += 1;
        walk_block(self, block);
        self.nested_loops -= 1;
    }

    fn is_loop_exit(&self, expr: &'tcx Expr<'tcx>) -> bool {
        match &expr.kind {
            ExprKind::Call(callee, _) => is_panicking_call(self.cx, callee),
            ExprKind::Break(..) => self.nested_loops == 0 && !is_desugared_loop_control(expr.span),
            ExprKind::Ret(_) => true,
            _ => false,
        }
    }
}

fn is_panicking_call(cx: &LateContext<'_>, callee: &Expr<'_>) -> bool {
    let ExprKind::Path(qpath) = &callee.kind else {
        return false;
    };
    let Res::Def(DefKind::Fn, def_id) = cx.qpath_res(qpath, callee.hir_id) else {
        return false;
    };
    cx.tcx.def_path_str(def_id).contains("::panicking::")
}

fn is_desugared_loop_control(span: Span) -> bool {
    matches!(
        span.desugaring_kind(),
        Some(DesugaringKind::ForLoop | DesugaringKind::WhileLoop)
    )
}

fn timer_uses_real_clock<'tcx>(cx: &LateContext<'tcx>, receiver: &'tcx Expr<'tcx>) -> bool {
    let receiver = resolve_local_aliases(cx, receiver);
    if let Some(real) = type_dispatcher_kind(cx, cx.typeck_results().expr_ty(receiver)) {
        return real;
    }
    match &receiver.kind {
        ExprKind::Call(callee, args) => {
            let Some(index) = executor_constructor_dispatcher_index(cx, callee) else {
                return false;
            };
            args.get(index)
                .is_some_and(|dispatcher| dispatcher_is_real(cx, dispatcher))
        }
        ExprKind::MethodCall(segment, inner, _, _) => {
            if segment.ident.name.as_str() == "clone" {
                timer_uses_real_clock(cx, inner)
            } else {
                type_dispatcher_kind(cx, cx.typeck_results().expr_ty(inner)) == Some(true)
            }
        }
        _ => false,
    }
}

fn resolve_local_aliases<'tcx>(
    cx: &LateContext<'tcx>,
    expression: &'tcx Expr<'tcx>,
) -> &'tcx Expr<'tcx> {
    let mut expression = expression;
    loop {
        let resolved = expr_or_init(cx, expression);
        if resolved.hir_id == expression.hir_id {
            return expression;
        }
        expression = resolved;
    }
}

fn executor_constructor_dispatcher_index(cx: &LateContext<'_>, callee: &Expr<'_>) -> Option<usize> {
    let ExprKind::Path(qpath) = &callee.kind else {
        return None;
    };
    let Res::Def(DefKind::AssocFn, def_id) = cx.qpath_res(qpath, callee.hir_id) else {
        return None;
    };
    let path = cx.tcx.def_path_str(def_id);
    if !path.ends_with("::new") {
        return None;
    }
    if path.contains("BackgroundExecutor::new") {
        Some(0)
    } else if path.contains("LocalExecutor::new") {
        Some(1)
    } else {
        None
    }
}

fn dispatcher_is_real<'tcx>(cx: &LateContext<'tcx>, expression: &'tcx Expr<'tcx>) -> bool {
    let expression = resolve_local_aliases(cx, expression);
    if let Some(real) = type_dispatcher_kind(cx, cx.typeck_results().expr_ty(expression)) {
        return real;
    }
    match &expression.kind {
        ExprKind::Call(callee, args) => {
            if !is_wrapper_constructor(cx, callee) {
                return false;
            }
            args.first()
                .is_some_and(|inner| dispatcher_is_real(cx, inner))
        }
        ExprKind::MethodCall(segment, inner, _, _) if segment.ident.name.as_str() == "clone" => {
            dispatcher_is_real(cx, inner)
        }
        _ => false,
    }
}

fn is_wrapper_constructor(cx: &LateContext<'_>, callee: &Expr<'_>) -> bool {
    let ExprKind::Path(qpath) = &callee.kind else {
        return false;
    };
    let Res::Def(DefKind::AssocFn, def_id) = cx.qpath_res(qpath, callee.hir_id) else {
        return false;
    };
    let path = cx.tcx.def_path_str(def_id);
    path.ends_with("::Arc::new") || path.ends_with("::Rc::new")
}

fn type_dispatcher_kind(cx: &LateContext<'_>, ty: Ty<'_>) -> Option<bool> {
    let mut real = false;
    for arg in ty.walk() {
        let Some(part) = arg.as_type() else {
            continue;
        };
        let Some(adt) = part.peel_refs().ty_adt_def() else {
            continue;
        };
        let type_name = cx.tcx.item_name(adt.did());
        let type_name = type_name.as_str();
        if TEST_DISPATCHER_TYPE_NAMES.contains(&type_name) {
            return Some(false);
        }
        if DISPATCHER_TYPE_NAMES.contains(&type_name) {
            real = true;
        }
    }
    real.then_some(true)
}

fn is_constant_duration(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    match &expr.kind {
        ExprKind::Lit(_) => true,
        ExprKind::Path(qpath) => is_const_path(cx, qpath, expr.hir_id),
        ExprKind::Call(callee, args) => is_constant_call(cx, callee, args),
        ExprKind::MethodCall(_, receiver, args, _) => is_constant_pair(cx, receiver, args),
        ExprKind::Binary(_, left, right) => {
            is_constant_duration(cx, left) && is_constant_duration(cx, right)
        }
        _ => is_constant_wrapped(cx, expr),
    }
}

fn is_constant_call(cx: &LateContext<'_>, callee: &Expr<'_>, args: &[Expr<'_>]) -> bool {
    is_duration_constructor_call(cx, callee) && args.iter().all(|arg| is_constant_duration(cx, arg))
}

fn is_constant_pair(cx: &LateContext<'_>, receiver: &Expr<'_>, args: &[Expr<'_>]) -> bool {
    is_constant_duration(cx, receiver) && args.iter().all(|arg| is_constant_duration(cx, arg))
}

fn is_constant_wrapped(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    match &expr.kind {
        ExprKind::Unary(_, inner)
        | ExprKind::Cast(inner, _)
        | ExprKind::Type(inner, _)
        | ExprKind::DropTemps(inner)
        | ExprKind::Use(inner, _)
        | ExprKind::AddrOf(_, _, inner) => is_constant_duration(cx, inner),
        ExprKind::Block(block, _) => {
            block.stmts.is_empty()
                && block
                    .expr
                    .is_some_and(|inner| is_constant_duration(cx, inner))
        }
        _ => false,
    }
}

fn is_const_path(cx: &LateContext<'_>, qpath: &QPath<'_>, hir_id: HirId) -> bool {
    matches!(
        cx.qpath_res(qpath, hir_id),
        Res::Def(DefKind::Const { .. } | DefKind::AssocConst { .. }, _)
    )
}

fn is_duration_constructor_call(cx: &LateContext<'_>, callee: &Expr<'_>) -> bool {
    let ExprKind::Path(qpath) = &callee.kind else {
        return false;
    };
    let Res::Def(DefKind::AssocFn, def_id) = cx.qpath_res(qpath, callee.hir_id) else {
        return false;
    };
    is_duration_constructor(cx, def_id)
}

fn is_duration_constructor(cx: &LateContext<'_>, def_id: DefId) -> bool {
    let path = cx.tcx.def_path_str(def_id);
    if !path.starts_with("core::time::Duration::") && !path.starts_with("std::time::Duration::") {
        return false;
    }
    cx.tcx
        .opt_item_name(def_id)
        .is_some_and(|name| DURATION_CONSTRUCTORS.contains(&name.as_str()))
}
