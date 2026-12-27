use crate::{DiffStat, TOOLTIP_METRICS, Tooltip, prelude::*};
use gpui::{AnyView, App, ElementId, Entity};

use super::{AgentThreadStatus, ThreadItemWorktreeInfo};

pub(super) struct ThreadTooltipState {
    pub(super) title: SharedString,
    pub(super) status: AgentThreadStatus,
    pub(super) worktrees: Vec<ThreadItemWorktreeInfo>,
    pub(super) added: Option<usize>,
    pub(super) removed: Option<usize>,
}

pub(super) fn worktree_details(worktrees: &[ThreadItemWorktreeInfo]) -> Vec<SharedString> {
    worktrees
        .iter()
        .filter_map(
            |worktree| match (&worktree.worktree_name, &worktree.branch_name) {
                (Some(name), Some(branch)) => Some(format!("{name} / {branch}").into()),
                (Some(name), None) => Some(name.clone()),
                (None, Some(branch)) => Some(branch.clone()),
                (None, None) => None,
            },
        )
        .collect()
}

pub(super) fn tooltip(
    tooltip_state: Entity<ThreadTooltipState>,
    diff_stat_id: ElementId,
) -> impl Fn(&mut Window, &mut App) -> AnyView {
    Tooltip::element(move |_, cx| {
        let state = tooltip_state.read(cx);
        let status = render_tooltip_status(state.status, cx);
        let title_color = match state.status {
            AgentThreadStatus::Error | AgentThreadStatus::WaitingForConfirmation => Color::Muted,
            AgentThreadStatus::Completed | AgentThreadStatus::Running => Color::Default,
        };
        let details = render_tooltip_details(state, diff_stat_id.clone());
        v_flex()
            .debug_selector(|| "thread-item-tooltip".into())
            .max_w(TOOLTIP_METRICS.max_text_width)
            .line_height(px(20.))
            .gap(px(2.))
            .children(status)
            .child(Label::new(state.title.clone()).color(title_color))
            .children(details)
            .into_any_element()
    })
}

fn render_tooltip_details(
    state: &ThreadTooltipState,
    diff_stat_id: ElementId,
) -> Option<AnyElement> {
    let details = worktree_details(&state.worktrees);
    let has_diff = state.added.is_some() || state.removed.is_some();
    if details.is_empty() && !has_diff {
        return None;
    }
    let diff = has_diff.then(|| {
        div()
            .debug_selector(|| "thread-item-tooltip-diff".into())
            .flex_none()
            .child(DiffStat::new(
                diff_stat_id,
                state.added.unwrap_or(0),
                state.removed.unwrap_or(0),
            ))
    });
    let mut details = details.into_iter().enumerate().map(|(index, detail)| {
        div()
            .debug_selector(move || format!("thread-item-tooltip-detail-{index}"))
            .min_w_0()
            .child(
                Label::new(detail)
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .truncate(),
            )
    });
    let first_line = h_flex().gap(px(8.)).children(details.next()).children(diff);
    Some(
        v_flex()
            .debug_selector(|| "thread-item-tooltip-meta".into())
            .line_height(px(18.))
            .child(first_line)
            .children(details)
            .into_any_element(),
    )
}

fn render_tooltip_status(status: AgentThreadStatus, cx: &App) -> Option<AnyElement> {
    match status {
        AgentThreadStatus::Error => Some(
            h_flex()
                .debug_selector(|| "thread-item-tooltip-status".into())
                .gap(px(6.))
                .child(
                    Icon::new(IconName::XCircle)
                        .size(IconSize::Medium)
                        .color(Color::Custom(crate::danger_color(cx))),
                )
                .child(Label::new("Thread has an Error"))
                .into_any_element(),
        ),
        AgentThreadStatus::WaitingForConfirmation => Some(
            h_flex()
                .debug_selector(|| "thread-item-tooltip-status".into())
                .gap(px(6.))
                .child(
                    Icon::new(IconName::Warning)
                        .size(IconSize::Medium)
                        .color(crate::waiting_color(cx)),
                )
                .child(Label::new("Waiting for Confirmation"))
                .into_any_element(),
        ),
        AgentThreadStatus::Completed | AgentThreadStatus::Running => None,
    }
}
