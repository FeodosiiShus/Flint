use agent_client_protocol_schema::v1::PlanEntryStatus;
use ui::{Spinner, Tooltip, prelude::*};

use crate::{design, thread::PlanItem};

pub(super) fn render_plan_item((index, item): (usize, &PlanItem)) -> impl IntoElement {
    // Only what is being done now stands out: what is done steps back, what comes next waits.
    let (icon, color) = match item.status {
        PlanEntryStatus::Completed => (IconName::TodoComplete, Color::Placeholder),
        PlanEntryStatus::InProgress => (IconName::Spinner, Color::Default),
        _ => (IconName::TodoPending, Color::Muted),
    };
    let mark = if item.status == PlanEntryStatus::InProgress {
        Spinner::new(("thread-plan-ring", index))
            .size(IconSize::Small)
            .still()
            .into_any_element()
    } else {
        Icon::new(icon)
            .size(IconSize::Small)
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
        .gap_2()
        .items_center()
        .child(mark)
        .child(
            div()
                .debug_selector(move || format!("thread-plan-item-text-{index}"))
                .flex_1()
                .min_w_0()
                .child(Label::new(item.content.clone()).truncate().color(color)),
        )
}
