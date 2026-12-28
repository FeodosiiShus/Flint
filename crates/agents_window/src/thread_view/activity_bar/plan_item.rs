use agent_client_protocol_schema::v1::PlanEntryStatus;
use ui::{Tooltip, prelude::*};

use super::super::pulse::Pulses;
use crate::{design, thread::PlanItem};

pub(super) fn render_plan_item(
    (index, item): (usize, &PlanItem),
    pulses: &Pulses,
    cx: &App,
) -> impl IntoElement {
    // Only what is being done now stands out: what is done steps back, what comes next waits.
    let (icon, color, text_color) = match item.status {
        PlanEntryStatus::Completed => (
            IconName::TodoComplete,
            Color::Placeholder,
            Color::Placeholder,
        ),
        PlanEntryStatus::InProgress => (
            IconName::Spinner,
            Color::Muted,
            Color::Custom(ui::strong_text(cx)),
        ),
        _ => (IconName::TodoPending, Color::Muted, Color::Muted),
    };
    let mark = if item.status == PlanEntryStatus::InProgress {
        pulses
            .spinner(IconSize::Small, Color::Muted, cx)
            .into_any_element()
    } else {
        Icon::new(icon)
            .size(IconSize::Medium)
            .color(color)
            .into_any_element()
    };
    h_flex()
        .id(("thread-plan-item", index))
        .tooltip(Tooltip::text(item.content.clone()))
        .debug_selector(move || format!("thread-plan-item-{index}"))
        .flex_none()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .h(design::PLAN_ROW_HEIGHT)
        .gap(px(8.))
        .items_center()
        .child(
            h_flex()
                .w(px(16.))
                .h(px(16.))
                .flex_none()
                .justify_center()
                .child(mark),
        )
        .child(
            div()
                .debug_selector(move || format!("thread-plan-item-text-{index}"))
                .flex_1()
                .min_w_0()
                .child(
                    Label::new(item.content.clone())
                        .truncate()
                        .color(text_color),
                ),
        )
}
