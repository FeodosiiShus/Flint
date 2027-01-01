use rustc_hir::{Expr, ExprKind, HirId, LoopSource, Node, QPath};
use rustc_lint::LateContext;
use std::ops::ControlFlow;

/// Whether the sleep sits between two looks: in a `while` loop (its
/// condition is a look), in a loop whose body conditionally exits, or in
/// the closure of an iterator search that polls it. A closure boundary
/// stops the search; a loop inside a spawned closure is found first. A
/// count-only or unconditional loop is not a look and does not exempt.
pub(crate) fn is_polling_wait(cx: &LateContext<'_>, hir_id: HirId) -> bool {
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

const POLLING_METHODS: &[&str] = &["any", "all", "find", "find_map", "position"];

fn is_polling_call(node: Node<'_>) -> bool {
    let Node::Expr(parent) = node else {
        return false;
    };
    let ExprKind::MethodCall(segment, ..) = &parent.kind else {
        return false;
    };
    POLLING_METHODS.contains(&segment.ident.name.as_str())
}

/// A `for` loop desugars to a `loop` holding an iterator match whose arm
/// breaks when the iterator ends: that arm is the iterator-end break, not
/// a conditional exit, so it cannot make the loop a look.
fn loop_block_is_polling<'tcx>(
    cx: &LateContext<'tcx>,
    block: &'tcx rustc_hir::Block<'tcx>,
    source: LoopSource,
) -> bool {
    if source == LoopSource::While {
        return block_ends_look(cx, block);
    }
    for_user_bodies(block, source)
        .iter()
        .any(|body| body_looks_polling(cx, body))
}

fn body_looks_polling<'tcx>(cx: &LateContext<'tcx>, body: &UserBody<'tcx>) -> bool {
    body.stmts
        .iter()
        .any(|stmt| statement_has_exit(cx, stmt) || stmt_is_top_deadline(cx, stmt))
        || body.tail.is_some_and(|tail| {
            own_flow_has_conditional_exit(tail) || stmt_is_top_deadline_expr(cx, tail)
        })
}

/// Statements/expressions the writer wrote in a loop body, including the
/// block tail, for `for` (non-None arm bodies) and plain `loop`.
struct UserBody<'a> {
    stmts: Vec<&'a rustc_hir::Stmt<'a>>,
    tail: Option<&'a Expr<'a>>,
}

fn for_user_bodies<'a>(block: &'a rustc_hir::Block<'a>, source: LoopSource) -> Vec<UserBody<'a>> {
    if source == LoopSource::While {
        return vec![UserBody {
            stmts: block.stmts.iter().collect(),
            tail: block.expr,
        }];
    }
    let (mut bodies, top_stmts) = collect_for_bodies(block);
    if !top_stmts.is_empty() || block.expr.is_some() {
        bodies.push(UserBody {
            stmts: top_stmts,
            tail: block.expr,
        });
    }
    bodies
}

fn collect_for_bodies<'a>(
    block: &'a rustc_hir::Block<'a>,
) -> (Vec<UserBody<'a>>, Vec<&'a rustc_hir::Stmt<'a>>) {
    let mut bodies = Vec::new();
    let mut top_stmts = Vec::new();
    for stmt in block.stmts.iter() {
        match &stmt.kind {
            rustc_hir::StmtKind::Expr(expr) if is_desugar_match(expr) => {
                bodies.extend(match_arm_bodies(expr));
            }
            rustc_hir::StmtKind::Let(local) if local.els.is_some() => {}
            _ => top_stmts.push(stmt),
        }
    }
    (bodies, top_stmts)
}

fn match_arm_bodies<'a>(expr: &'a Expr<'a>) -> Vec<UserBody<'a>> {
    let ExprKind::Match(_, arms, _) = &expr.kind else {
        return Vec::new();
    };
    arms.iter()
        .filter(|arm| !is_iterator_end_arm(arm))
        .map(|arm| match &arm.body.kind {
            ExprKind::Block(block, _) => UserBody {
                stmts: block.stmts.iter().collect(),
                tail: block.expr,
            },
            _ => UserBody {
                stmts: Vec::new(),
                tail: Some(arm.body),
            },
        })
        .collect()
}

fn stmt_is_top_deadline_expr(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    top_level_deadline(cx, expr)
}

fn is_desugar_match(expr: &Expr<'_>) -> bool {
    matches!(&expr.kind, ExprKind::Match(..)) && expr.span.from_expansion()
}

fn block_ends_look<'tcx>(cx: &LateContext<'tcx>, block: &'tcx rustc_hir::Block<'tcx>) -> bool {
    block_has_conditional_exit(cx, block) || block_has_deadline_exit(cx, block)
}

pub(crate) fn block_has_deadline_exit<'tcx>(
    cx: &LateContext<'tcx>,
    block: &'tcx rustc_hir::Block<'tcx>,
) -> bool {
    block
        .stmts
        .iter()
        .any(|stmt| stmt_is_top_deadline(cx, stmt))
        || block.expr.is_some_and(|tail| top_level_deadline(cx, tail))
}

/// A deadline assert that runs unconditionally: a top-level statement of
/// the loop body (not nested under an `if`/closure/loop).
fn stmt_is_top_deadline<'tcx>(cx: &LateContext<'tcx>, stmt: &'tcx rustc_hir::Stmt<'tcx>) -> bool {
    match &stmt.kind {
        rustc_hir::StmtKind::Expr(inner) => top_level_deadline(cx, inner),
        rustc_hir::StmtKind::Let(local) => {
            local.init.is_some_and(|init| top_level_deadline(cx, init))
        }
        _ => false,
    }
}

fn top_level_deadline(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    crate::fixed_wait_deadline::top_level_deadline_assert(cx, expr)
}

fn block_has_conditional_exit<'tcx>(
    cx: &LateContext<'tcx>,
    block: &'tcx rustc_hir::Block<'tcx>,
) -> bool {
    block.stmts.iter().any(|stmt| statement_has_exit(cx, stmt))
        || block
            .expr
            .is_some_and(|tail| own_flow_has_conditional_exit(tail))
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
    let _ = cx;
    let mut found = false;
    use clippy_utils::visitors::for_each_expr_without_closures;
    let _ = for_each_expr_without_closures(body, |expr| -> ControlFlow<()> {
        if branch_has_exit(expr) {
            found = true;
        }
        ControlFlow::Continue(())
    });
    found
}

/// Whether `expr` contains a conditional exit in its own flow: inside an
/// `if`/match/let-else of this body, without entering nested closures or
/// nested loops (a `break` there exits the inner loop / closure, not ours).
fn own_flow_has_conditional_exit(body: &Expr<'_>) -> bool {
    use clippy_utils::visitors::for_each_expr_without_closures;
    let mut found = false;
    let _ = for_each_expr_without_closures(body, |expr| -> ControlFlow<()> {
        if is_nested_loop(expr) {
            return ControlFlow::Continue(());
        }
        if branch_has_exit(expr) {
            found = true;
        }
        ControlFlow::Continue(())
    });
    found
}

fn is_nested_loop(expr: &Expr<'_>) -> bool {
    matches!(expr.kind, ExprKind::Loop(..))
}

/// A conditional whose branch leaves the loop or the function: `break`,
/// `return` or `continue` inside an `if`, a match arm, or a `let ... else`.
/// The `for` iterator match's `None` arm is excluded.
fn branch_has_exit(expr: &Expr<'_>) -> bool {
    match &expr.kind {
        ExprKind::If(_, then, otherwise) => {
            branch_expr_has_exit(then) || otherwise.is_some_and(|branch| branch_has_exit(branch))
        }
        ExprKind::Match(_, arms, _) => arms
            .iter()
            .filter(|arm| !is_iterator_end_arm(arm))
            .any(|arm| branch_expr_has_exit(arm.body)),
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

/// The arm of a `for` loop's desugared iterator match whose pattern is
/// `None` and whose body only breaks: that is the iterator-end exit, not a
/// condition the writer wrote.
fn is_iterator_end_arm(arm: &rustc_hir::Arm<'_>) -> bool {
    pat_is_none(&arm.pat) && {
        use clippy_utils::visitors::for_each_expr_without_closures;
        let mut only_break = true;
        let mut saw_break = false;
        for_each_expr_without_closures(arm.body, |inner| -> ControlFlow<()> {
            match &inner.kind {
                ExprKind::Break(..) => saw_break = true,
                ExprKind::Block(block, _) => {
                    only_break &= block.stmts.is_empty();
                }
                _ => {}
            }
            ControlFlow::Continue(())
        });
        only_break && saw_break
    }
}

fn pat_is_none(pat: &rustc_hir::Pat<'_>) -> bool {
    let rustc_hir::PatKind::Expr(expr) = &pat.kind else {
        return false;
    };
    let rustc_hir::PatExprKind::Path(qpath) = &expr.kind else {
        return false;
    };
    matches!(qpath, QPath::Resolved(_, path)
        if path.segments.last().is_some_and(|seg| seg.ident.name.as_str() == "None"))
}

fn is_while_loop(expr: &Expr<'_>) -> bool {
    matches!(&expr.kind, ExprKind::Loop(_, _, LoopSource::While, _))
}

fn branch_expr_has_exit(expr: &Expr<'_>) -> bool {
    use clippy_utils::visitors::for_each_expr_without_closures;
    for_each_expr_without_closures(expr, |inner| -> ControlFlow<()> {
        if is_nested_loop(inner) {
            return ControlFlow::Continue(());
        }
        if matches!(inner.kind, ExprKind::Break(..) | ExprKind::Ret(..)) {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })
    .is_some()
}
