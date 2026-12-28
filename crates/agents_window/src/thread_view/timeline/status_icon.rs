use gpui::{AnyElement, App};
use ui::prelude::*;

use super::super::{child_session_view::SubagentState, pulse::Pulses};

pub(in crate::thread_view) fn state_icon(
    state: SubagentState,
    pulses: &Pulses,
    cx: &App,
) -> AnyElement {
    let place = div()
        .flex_none()
        .size(px(16.))
        .flex()
        .items_center()
        .justify_center();
    match state {
        SubagentState::Running => place
            .child(pulses.spinner(IconSize::Small, Color::Muted, cx))
            .into_any_element(),
        SubagentState::Pending
        | SubagentState::NeedsInput
        | SubagentState::Completed
        | SubagentState::Failed
        | SubagentState::Stopped => {
            let (icon, color) = state.icon();
            let color = if state == SubagentState::NeedsInput {
                ui::waiting_color(cx)
            } else {
                color
            };
            place
                .child(Icon::new(icon).size(IconSize::Medium).color(color))
                .into_any_element()
        }
    }
}
