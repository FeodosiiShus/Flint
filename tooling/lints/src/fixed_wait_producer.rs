use rustc_hir::{Expr, ExprKind, HirId, Node};
use rustc_lint::LateContext;
use rustc_middle::ty::Ty;
use rustc_span::{Span, Symbol};
use std::ops::ControlFlow;

use crate::fixed_wait_in_test::{call_def_id, local_of_expr};
use crate::fixed_wait_measured::{
    binding_name, enclosing_fn_owner, for_each_expr_without_nested_closures,
};

/// Ways a spawned producer hands its result to the test that awaits it.
pub(crate) const CHANNEL_SEND_METHODS: &[&str] = &["send", "unbounded_send", "send_async"];

/// Whether the sleep is in a thread spawned by the enclosing function,
/// which then sends on a channel whose paired receiver the same function
/// awaits after the spawn.
pub(crate) fn is_spawned_producer_sleep<'tcx>(
    cx: &LateContext<'tcx>,
    expr: &'tcx Expr<'tcx>,
) -> bool {
    let mut parents = cx.tcx.hir_parent_iter(expr.hir_id).peekable();
    while let Some((_parent_id, node)) = parents.next() {
        match node {
            Node::Expr(parent) => match &parent.kind {
                ExprKind::Closure(closure) => {
                    let spawned = parents
                        .by_ref()
                        .take(4)
                        .any(|(_, next)| is_thread_spawn_call(cx, next));
                    return spawned_inserted(ProducerCheck {
                        cx,
                        closure,
                        expr,
                        spawned,
                    });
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
    spawned: bool,
}

fn spawned_inserted<'tcx>(check: ProducerCheck<'_, 'tcx>) -> bool {
    let ProducerCheck {
        cx,
        closure,
        expr,
        spawned,
    } = check;
    if !spawned {
        return false;
    }
    let Some(sender_local) = closure_sends_on_channel_after(cx, closure, expr.span) else {
        return false;
    };
    let Some(owner) = enclosing_fn_owner(cx, expr.hir_id) else {
        return false;
    };
    let body = cx.tcx.hir_body_owned_by(owner);
    let Some(receiver_local) = paired_receiver_local(cx, body.value, sender_local) else {
        return false;
    };
    fn_awaits_receiver_local(cx, body.value, receiver_local)
}

/// The local used as a known channel sender by a send call after `sleep_span`
/// in the closure body (not descending into nested closures).
fn closure_sends_on_channel_after<'tcx>(
    cx: &LateContext<'tcx>,
    closure: &'tcx rustc_hir::Closure<'tcx>,
    sleep_span: Span,
) -> Option<HirId> {
    let body = cx.tcx.hir_body(closure.body);
    let mut found: Option<HirId> = None;
    use clippy_utils::visitors::for_each_expr_without_closures;
    let _ = for_each_expr_without_closures(body.value, |expr| -> ControlFlow<()> {
        if found.is_some() {
            return ControlFlow::Break(());
        }
        if expr.span.lo() > sleep_span.lo()
            && let ExprKind::MethodCall(segment, receiver, ..) = &expr.kind
            && CHANNEL_SEND_METHODS.contains(&segment.ident.as_str())
            && receiver_is_sender_shaped(cx, receiver)
            && let Some(local) = local_of_expr(receiver)
        {
            found = Some(local);
        }
        ControlFlow::Continue(())
    });
    found
}

fn receiver_is_sender_shaped(cx: &LateContext<'_>, receiver: &Expr<'_>) -> bool {
    let ty = cx.typeck_results().expr_ty(receiver).peel_refs();
    ty_is_channel_sender(cx, ty)
}

/// A sender/receiver type from a known channel crate, not merely a type
/// named `Sender` somewhere.
fn ty_is_channel_sender(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let ty = ty.peel_refs();
    let Some(adt) = ty.ty_adt_def() else {
        return false;
    };
    let name = cx.tcx.item_name(adt.did()).as_str().to_owned();
    let krate = cx.tcx.crate_name(adt.did().krate).as_str().to_owned();
    matches!(name.as_str(), "Sender" | "UnboundedSender" | "SyncSender")
        && matches!(
            krate.as_str(),
            "futures_channel" | "futures" | "flume" | "std" | "alloc" | "gpui"
        )
}

fn ty_is_channel_receiver(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let ty = ty.peel_refs();
    let Some(adt) = ty.ty_adt_def() else {
        return false;
    };
    let name = cx.tcx.item_name(adt.did()).as_str().to_owned();
    let krate = cx.tcx.crate_name(adt.did().krate).as_str().to_owned();
    matches!(name.as_str(), "Receiver" | "UnboundedReceiver")
        && matches!(
            krate.as_str(),
            "futures_channel" | "futures" | "flume" | "std" | "alloc" | "gpui"
        )
}

/// The receiver local paired with `sender_local` in a `let (sender,
/// receiver) = <channel>()` tuple binding in `root`.
fn paired_receiver_local<'p>(
    cx: &LateContext<'_>,
    root: &'p Expr<'p>,
    sender_local: HirId,
) -> Option<HirId> {
    let (pair, pat) = find_tuple_pair(cx, root, sender_local)?;
    receiver_is_known(cx, pair, pat).then_some(pair)
}

fn find_tuple_pair<'p>(
    cx: &LateContext<'_>,
    root: &'p Expr<'p>,
    sender_local: HirId,
) -> Option<(HirId, &'p rustc_hir::Pat<'p>)> {
    let mut found: Option<(HirId, &'p rustc_hir::Pat<'p>)> = None;
    use clippy_utils::visitors::for_each_expr_without_closures;
    let _: Option<()> = for_each_expr_without_closures(root, |inner| {
        if found.is_none()
            && let ExprKind::Block(block, _) = &inner.kind
        {
            found = pair_in_block(cx, block, sender_local);
        }
        ControlFlow::Continue(())
    });
    found
}

fn pair_in_block<'p>(
    cx: &LateContext<'_>,
    block: &'p rustc_hir::Block<'p>,
    sender_local: HirId,
) -> Option<(HirId, &'p rustc_hir::Pat<'p>)> {
    block.stmts.iter().find_map(|stmt| {
        let rustc_hir::StmtKind::Let(local) = &stmt.kind else {
            return None;
        };
        let (first, second) = tuple_binding_locals(&local.pat)?;
        let is_sender = first == sender_local
            || (binding_name(cx, first).is_some()
                && binding_name(cx, first) == binding_name(cx, sender_local));
        let second = second?;
        let pat = second_pat(&local.pat)?;
        is_sender.then_some((second, pat))
    })
}

fn receiver_is_known(cx: &LateContext<'_>, receiver: HirId, pat: &rustc_hir::Pat<'_>) -> bool {
    let _ = receiver;
    ty_is_channel_receiver(cx, cx.typeck_results().pat_ty(pat))
}

fn tuple_binding_locals(pat: &rustc_hir::Pat<'_>) -> Option<(HirId, Option<HirId>)> {
    let rustc_hir::PatKind::Tuple(pats, _) = &pat.kind else {
        return None;
    };
    if pats.len() != 2 {
        return None;
    }
    let first = binding_local(&pats[0])?;
    let second = binding_local(&pats[1]);
    Some((first, second))
}

fn binding_local(pat: &rustc_hir::Pat<'_>) -> Option<HirId> {
    match &pat.kind {
        rustc_hir::PatKind::Binding(_, hir_id, _, _) => Some(*hir_id),
        _ => None,
    }
}

/// Whether `root` awaits (`.next().await` / `.recv()` under an await, or a
/// blocking `.recv()`) the receiver local `receiver_local`.
fn fn_awaits_receiver_local<'t>(
    cx: &LateContext<'t>,
    root: &'t Expr<'t>,
    receiver_local: HirId,
) -> bool {
    let mut found = false;
    for_each_expr_without_nested_closures(root, |inner| {
        if is_receiver_await(cx, inner, receiver_local) {
            found = true;
        }
        ControlFlow::Continue(())
    });
    found
}

fn is_receiver_await(cx: &LateContext<'_>, expr: &Expr<'_>, local: HirId) -> bool {
    match &expr.kind {
        ExprKind::Yield(yielded, _) => is_next_or_recv_on(cx, yielded, local),
        ExprKind::MethodCall(..) => is_blocking_recv_on(cx, expr, local),
        _ => false,
    }
}

struct AwaitedRecv {
    name: Symbol,
    receiver_local: Option<HirId>,
    receiver_hir: Option<HirId>,
}

fn is_next_or_recv_on(cx: &LateContext<'_>, expr: &Expr<'_>, local: HirId) -> bool {
    let call = awaited_recv(expr);
    call.is_some_and(|found| awaited_recv_matches(cx, found, local))
}

fn is_blocking_recv_on(cx: &LateContext<'_>, expr: &Expr<'_>, local: HirId) -> bool {
    let ExprKind::MethodCall(segment, receiver, ..) = &expr.kind else {
        return false;
    };
    segment.ident.as_str() == "recv"
        && local_of_expr(receiver) == Some(local)
        && receiver_is_channel_receiver_ty(cx, receiver)
}

fn awaited_recv(expr: &Expr<'_>) -> Option<AwaitedRecv> {
    let ExprKind::MethodCall(segment, receiver, ..) = &expr.kind else {
        return None;
    };
    Some(AwaitedRecv {
        name: segment.ident.name,
        receiver_local: local_of_expr(receiver),
        receiver_hir: Some(receiver.hir_id),
    })
}

fn awaited_recv_matches(cx: &LateContext<'_>, found: AwaitedRecv, local: HirId) -> bool {
    matches!(found.name.as_str(), "next" | "recv")
        && (found.receiver_local == Some(local)
            || found.receiver_hir.is_some_and(|hir| {
                binding_name(cx, hir) == binding_name(cx, local) && binding_name(cx, hir).is_some()
            }))
}

fn receiver_is_channel_receiver_ty(cx: &LateContext<'_>, receiver: &Expr<'_>) -> bool {
    let ty = cx.typeck_results().expr_ty(receiver).peel_refs();
    ty_is_channel_receiver(cx, ty)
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

fn second_pat<'p>(pat: &'p rustc_hir::Pat<'p>) -> Option<&'p rustc_hir::Pat<'p>> {
    let rustc_hir::PatKind::Tuple(pats, _) = &pat.kind else {
        return None;
    };
    pats.get(1)
}
