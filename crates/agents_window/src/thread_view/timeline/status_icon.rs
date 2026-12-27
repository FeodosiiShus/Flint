use gpui::{AnyElement, App, ElementId};
use ui::{Spinner, prelude::*};

use super::super::child_session_view::SubagentState;

pub(in crate::thread_view) fn state_icon(
    state: SubagentState,
    id: impl Into<ElementId>,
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
            .child(Spinner::new(id).color(Color::Muted))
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
