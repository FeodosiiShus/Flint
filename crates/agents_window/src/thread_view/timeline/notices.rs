use gpui::{AnyElement, App};
use ui::{EmptyState, VisibleOnHover as _, prelude::*};

use super::super::{code_blocks::copy_button, named};
use crate::{
    harness::Harness,
    text_style::{AgentText, StyledAgentText as _},
};

pub(super) fn render_notice_row(
    index: usize,
    text: &SharedString,
    is_error: bool,
    cx: &App,
) -> AnyElement {
    let color = if is_error {
        Color::Custom(ui::danger_color(cx))
    } else {
        Color::Muted
    };
    let icon = if is_error {
        IconName::XCircle
    } else {
        IconName::Info
    };
    let group = SharedString::from(format!("notice-{index}"));
    h_flex()
        .group(group.clone())
        .items_start()
        .w_full()
        .min_w_0()
        .min_h(px(23.))
        .gap(px(8.))
        .child(
            h_flex()
                .h(px(23.))
                .flex_none()
                .items_center()
                .child(Icon::new(icon).size(IconSize::Medium).color(color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .whitespace_normal()
                .debug_selector(move || format!("notice-text-{index}"))
                .agent_text(AgentText::Message, cx)
                .text_color(color.color(cx))
                .child(text.clone()),
        )
        .when(is_error, |this| {
            this.child(
                named(
                    format!("copy-notice-{index}"),
                    copy_button(("copy-notice", index), text.clone()),
                )
                .visible_on_hover(group),
            )
        })
        .into_any_element()
}

pub(super) fn render_empty(harness: Harness) -> AnyElement {
    h_flex()
        .debug_selector(|| "thread-empty".into())
        .w_full()
        .flex_none()
        .py(px(40.))
        .justify_center()
        .child(
            EmptyState::new(harness.icon(), format!("Ask {} anything", harness.name()))
                .detail("Type below; / lists commands, @ adds files."),
        )
        .into_any_element()
}
