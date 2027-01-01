use clippy_utils::diagnostics::span_lint;
use rustc_hir::def::Res;
use rustc_hir::intravisit::{Visitor, walk_expr};
use rustc_hir::{Closure, ClosureKind, Expr, ExprKind, HirId, QPath};
use rustc_lint::{LateContext, LateLintPass};
use rustc_middle::hir::nested_filter;
use rustc_span::Span;
use std::collections::HashSet;

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a call to `update`, `update_in`, `read` or `read_with` on an
    /// entity inside the closure of an `update` or `update_in` on the same
    /// entity. The same entity is the same local variable, or the same path
    /// of fields, such as `self.panel`. A call inside a closure that runs at
    /// once, such as in `map` or `for_each`, is flagged too.
    ///
    /// It does not flag another entity or another variable, a call inside
    /// `cx.spawn`, `cx.defer`, `cx.on_next_frame`, a listener or a
    /// subscription (those run later), a variable that was given another
    /// value in between, or a call reached through another function.
    ///
    /// ### Why is this bad?
    ///
    /// While an entity is being updated it is out of the entity map, and
    /// GPUI panics when it is updated or read again: "cannot update .. while
    /// it is already being updated". A panic closes all of Flint. The
    /// closure is already given the entity as `this` and its own `cx`, so
    /// the inner call is never needed.
    pub UPDATE_INSIDE_OWN_UPDATE,
    Allow,
    "an entity updated or read inside its own `update` closure on the same entity panics"
}

pub(crate) struct UpdateInsideOwnUpdate {
    reported: HashSet<Span>,
}

impl UpdateInsideOwnUpdate {
    pub(crate) fn new() -> Self {
        Self {
            reported: HashSet::new(),
        }
    }
}

rustc_session::impl_lint_pass!(UpdateInsideOwnUpdate => [UPDATE_INSIDE_OWN_UPDATE]);

/// The calls whose closure runs while the entity is being updated.
const OUTER_METHODS: &[&str] = &["update", "update_in"];

/// The calls that panic on an entity that is being updated.
const INNER_METHODS: &[&str] = &["update", "update_in", "read", "read_with"];

/// Calls whose closure runs later, after the update has ended.
const DEFERRED_METHODS: &[&str] = &[
    "spawn",
    "spawn_in",
    "spawn_in_with_priority",
    "spawn_local",
    "defer",
    "defer_in",
    "on_next_frame",
    "on_app_quit",
    "subscribe",
    "subscribe_in",
    "subscribe_to",
    "observe",
    "observe_in",
    "listener",
    "processor",
    "on_drop",
];

/// An entity being updated: a local variable and the fields taken from it,
/// and the name of the call that is updating it.
struct TrackedEntity {
    local: HirId,
    fields: Vec<String>,
    outer: &'static str,
}

impl TrackedEntity {
    fn same_place(&self, other_local: HirId, other_fields: &[String]) -> bool {
        self.local == other_local && self.fields == other_fields
    }
}

impl<'tcx> LateLintPass<'tcx> for UpdateInsideOwnUpdate {
    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if expr.span.from_expansion() {
            return;
        }
        let ExprKind::MethodCall(segment, receiver, args, _) = &expr.kind else {
            return;
        };
        let outer = OUTER_METHODS
            .iter()
            .find(|name| segment.ident.name.as_str() == **name);
        let Some(outer) = outer else {
            return;
        };
        if !is_entity_handle(cx, receiver) {
            return;
        }
        let Some((local, fields)) = local_with_fields(receiver) else {
            return;
        };
        let Some(closure) = args.last().and_then(closure_of) else {
            return;
        };
        if matches!(closure.kind, ClosureKind::Coroutine(..)) {
            return;
        }
        let tracked = TrackedEntity {
            local,
            fields,
            outer,
        };
        let body = cx.tcx.hir_body(closure.body);
        let mut walker = ClosureWalker {
            cx: cx as *const LateContext<'tcx>,
            tracked: vec![tracked],
            reported: &mut self.reported,
        };
        walker.visit_expr(body.value);
    }
}

/// Walks the body of an update closure, reporting calls on an entity that is
/// tracked as being updated.
struct ClosureWalker<'tcx, 'a> {
    cx: *const LateContext<'tcx>,
    tracked: Vec<TrackedEntity>,
    reported: &'a mut HashSet<Span>,
}

impl<'tcx, 'a> Visitor<'tcx> for ClosureWalker<'tcx, 'a> {
    type NestedFilter = nested_filter::All;

    fn maybe_tcx(&mut self) -> Self::MaybeTyCtxt {
        unsafe { &*self.cx }.tcx
    }

    fn visit_expr(&mut self, expr: &'tcx Expr<'tcx>) {
        if expr.span.from_expansion() || self.visit_special(expr) {
            return;
        }
        walk_expr(self, expr);
    }
}

#[derive(Clone, Copy)]
struct EntityCall<'x, 'tcx> {
    expr: &'x Expr<'tcx>,
    name: &'x str,
    receiver: &'x Expr<'tcx>,
    args: &'x [Expr<'tcx>],
}

impl<'tcx, 'a> ClosureWalker<'tcx, 'a> {
    /// Handles the expressions that need more than a plain walk; returns
    /// whether the expression was handled.
    fn visit_special(&mut self, expr: &'tcx Expr<'tcx>) -> bool {
        match &expr.kind {
            ExprKind::MethodCall(segment, receiver, args, _) => {
                let call = EntityCall {
                    expr,
                    name: segment.ident.name.as_str(),
                    receiver,
                    args,
                };
                self.visit_method_call(&call)
            }
            ExprKind::Call(func, args) if called_deferred(func) => {
                self.visit_now_args(args);
                true
            }
            ExprKind::Closure(closure) if matches!(closure.kind, ClosureKind::Coroutine(..)) => {
                // An async block or closure runs when it is polled, not now.
                true
            }
            ExprKind::Assign(lhs, rhs, _) | ExprKind::AssignOp(_, lhs, rhs) => {
                self.visit_expr(rhs);
                self.visit_expr(lhs);
                self.forget_assigned(lhs);
                true
            }
            _ => false,
        }
    }

    fn visit_method_call(&mut self, call: &EntityCall<'tcx, 'tcx>) -> bool {
        if is_deferred(call.name) {
            self.visit_now(call.receiver, call.args);
            return true;
        }
        if INNER_METHODS.contains(&call.name)
            && is_entity_handle(unsafe { &*self.cx }, call.receiver)
        {
            self.visit_entity_call(*call);
            return true;
        }
        false
    }

    /// A call on an entity: report it when the entity is already being
    /// updated, and walk its closure with that entity tracked as well.
    fn visit_entity_call(&mut self, call: EntityCall<'tcx, 'tcx>) {
        let place = local_with_fields(call.receiver);
        self.report_if_tracked(&call, &place);
        self.visit_expr(call.receiver);
        if OUTER_METHODS.contains(&call.name)
            && let Some((local, fields)) = place
        {
            let outer = if call.name == "update" {
                "update"
            } else {
                "update_in"
            };
            self.tracked.push(TrackedEntity {
                local,
                fields,
                outer,
            });
            self.visit_args(call.args);
            self.tracked.pop();
        } else {
            self.visit_args(call.args);
        }
    }

    fn report_if_tracked(
        &mut self,
        call: &EntityCall<'_, 'tcx>,
        place: &Option<(HirId, Vec<String>)>,
    ) {
        let Some(tracked) = place.as_ref().and_then(|(local, fields)| {
            self.tracked
                .iter()
                .find(|tracked| tracked.same_place(*local, fields))
        }) else {
            return;
        };
        if !self.reported.insert(call.expr.span) {
            return;
        }
        span_lint(
            unsafe { &*self.cx },
            UPDATE_INSIDE_OWN_UPDATE,
            call.expr.span,
            format!(
                "`{}` on the same entity inside its own `{}` closure panics: \
                 use the `this` and inner `cx` the closure is given instead",
                call.name, tracked.outer,
            ),
        );
    }

    /// Walks everything of a call that runs now: the receiver and the
    /// arguments that are not closures.
    fn visit_now(&mut self, receiver: &'tcx Expr<'tcx>, args: &'tcx [Expr<'tcx>]) {
        self.visit_expr(receiver);
        self.visit_now_args(args);
    }

    fn visit_now_args(&mut self, args: &'tcx [Expr<'tcx>]) {
        for arg in args {
            if closure_of(arg).is_none() {
                if !matches!(arg.kind, ExprKind::Closure(_)) {
                    self.visit_expr(arg);
                }
            }
        }
    }

    /// Walks every argument of an entity call: its closure runs now, with
    /// the tracked stack as it stands.
    fn visit_args(&mut self, args: &'tcx [Expr<'tcx>]) {
        for arg in args {
            self.visit_expr(arg);
        }
    }

    /// A variable that got another value is no longer the entity being
    /// updated through the old value.
    fn forget_assigned(&mut self, lhs: &Expr<'_>) {
        if let Some((local, fields)) = local_with_fields(lhs) {
            self.tracked
                .retain(|tracked| !tracked.same_place(local, &fields));
        }
    }
}

/// The closure an argument is, when it is one written here and not a function
/// passed by name.
fn closure_of<'tcx>(expr: &'tcx Expr<'tcx>) -> Option<&'tcx Closure<'tcx>> {
    match &expr.kind {
        ExprKind::Closure(closure) => Some(closure),
        ExprKind::DropTemps(inner) => closure_of(inner),
        ExprKind::Block(block, _) if block.stmts.is_empty() => block.expr.and_then(closure_of),
        _ => None,
    }
}

/// The local variable and field path an expression reads, such as `entity`
/// or `self.panel`. Anything else — a call, a clone, an index — is not a
/// place the lint can name.
fn local_with_fields(expr: &Expr<'_>) -> Option<(HirId, Vec<String>)> {
    match &expr.kind {
        ExprKind::Path(qpath) => local_of(qpath).map(|local| (local, Vec::new())),
        ExprKind::Field(base, field) => local_with_fields(base).map(|(local, mut fields)| {
            fields.push(field.name.as_str().to_owned());
            (local, fields)
        }),
        ExprKind::AddrOf(_, _, inner)
        | ExprKind::Unary(rustc_hir::UnOp::Deref, inner)
        | ExprKind::DropTemps(inner) => local_with_fields(inner),
        ExprKind::Block(block, _) if block.stmts.is_empty() => {
            block.expr.and_then(local_with_fields)
        }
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

/// Whether the receiver's type is `gpui::Entity<T>` or `gpui::WeakEntity<T>`.
fn is_entity_handle(cx: &LateContext<'_>, receiver: &Expr<'_>) -> bool {
    let ty = cx.typeck_results().expr_ty_adjusted(receiver).peel_refs();
    ty.ty_adt_def().is_some_and(|adt| {
        let did = adt.did();
        cx.tcx.crate_name(did.krate).as_str() == "gpui"
            && matches!(cx.tcx.item_name(did).as_str(), "Entity" | "WeakEntity")
    })
}

fn is_deferred(name: &str) -> bool {
    DEFERRED_METHODS.contains(&name)
        || name.starts_with("on_")
        || name.starts_with("observe_")
        || name.starts_with("subscribe_")
}

fn called_deferred(func: &Expr<'_>) -> bool {
    let ExprKind::Path(qpath) = &func.kind else {
        return false;
    };
    let segments: &[rustc_hir::PathSegment<'_>] = match qpath {
        QPath::Resolved(_, path) => path.segments,
        _ => return false,
    };
    segments
        .last()
        .is_some_and(|segment| is_deferred(segment.ident.name.as_str()))
}
