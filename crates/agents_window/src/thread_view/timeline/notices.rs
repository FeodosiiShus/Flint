use gpui::{AnyElement, App};
use ui::{EmptyState, VisibleOnHover as _, prelude::*};

use super::super::{code_blocks::copy_button, named, pulse::Pulses};
use crate::{
    harness::Harness,
    text_style::{AgentText, StyledAgentText as _},
    thread::NoticeKind,
};

pub(super) fn render_notice_row(
    index: usize,
    text: &SharedString,
    kind: NoticeKind,
    pulses: &Pulses,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let (icon, icon_color, text_color) = match kind {
        NoticeKind::Error => (
            IconName::XCircle,
            Color::Custom(ui::danger_color(cx)),
            ui::danger_color(cx),
        ),
        NoticeKind::LimitReached => (IconName::Clock, ui::waiting_color(cx), colors.text),
        NoticeKind::Compacting | NoticeKind::Info => {
            (IconName::Info, Color::Muted, colors.text_muted)
        }
    };
    let mark = match kind {
        NoticeKind::Compacting => h_flex()
            .w(px(16.))
            .h(px(16.))
            .flex_none()
            .justify_center()
            .items_center()
            .child(pulses.spinner(IconSize::Small, Color::Muted, cx))
            .into_any_element(),
        NoticeKind::Error | NoticeKind::LimitReached | NoticeKind::Info => Icon::new(icon)
            .size(IconSize::Medium)
            .color(icon_color)
            .into_any_element(),
    };
    let group = SharedString::from(format!("notice-{index}"));
    h_flex()
        .group(group.clone())
        .items_start()
        .w_full()
        .min_w_0()
        .min_h(px(23.))
        .gap(px(8.))
        .child(h_flex().h(px(23.)).flex_none().items_center().child(mark))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .whitespace_normal()
                .debug_selector(move || format!("notice-text-{index}"))
                .agent_text(AgentText::Message, cx)
                .text_color(text_color)
                .child(text.clone()),
        )
        .when(kind == NoticeKind::Error, |this| {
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
                .detail("Type below; / lists commands, @ adds files.")
                .icon_color(Color::Placeholder),
        )
        .into_any_element()
}
