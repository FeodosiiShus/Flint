use gpui::{AnyElement, App, SharedString, px};
use ui::prelude::*;

use super::super::{
    format::{thought_body_repeats_preview, thought_preview},
    timeline::on_rail,
};
use super::{OpenedSubagent, Subject, report_repeats_last_message};
use crate::thread::child_sessions::ChildEntry;

pub(super) fn render_child_thought(
    id: &SharedString,
    place: usize,
    thought: &str,
    text: AnyElement,
    cx: &App,
) -> AnyElement {
    let selector = format!("thread-child-said-{id}-Thought({place})");
    let preview = thought_preview(thought);
    let repeats = preview
        .as_deref()
        .is_some_and(|preview| thought_body_repeats_preview(thought, preview));
    let preview = preview.unwrap_or_else(|| "Thought".into());
    let row = h_flex()
        .w_full()
        .min_w_0()
        .min_h(px(28.))
        .gap(px(8.))
        .child(
            Icon::new(IconName::ToolThink)
                .size(IconSize::Medium)
                .color(Color::Muted),
        )
        .child(
            div().flex_1().min_w_0().child(
                Label::new(preview)
                    .size(LabelSize::Default)
                    .color(Color::Muted)
                    .when(!repeats, |label| label.truncate()),
            ),
        );
    v_flex()
        .debug_selector(move || selector)
        .w_full()
        .min_w_0()
        .child(on_rail(
            v_flex()
                .w_full()
                .min_w_0()
                .child(row)
                .when(!repeats, |this| {
                    this.child(div().w_full().min_w_0().pb(px(8.)).child(text))
                }),
            ui::separator_color(cx),
        ))
        .into_any_element()
}

pub(super) fn subagent_conversation_text(
    subject: Option<&Subject<'_>>,
    opened: &OpenedSubagent,
    entries: &[ChildEntry],
) -> String {
    use std::fmt::Write as _;

    let mut conversation = String::new();
    if let Some(task) = subject.and_then(|subject| subject.task(&opened.transcript))
        && !task.trim().is_empty()
    {
        write!(conversation, "## Task\n\n{}\n\n", task.trim()).ok();
    }
    for entry in entries {
        let text = match entry {
            ChildEntry::Message(text) | ChildEntry::Received(text) => text.trim(),
            ChildEntry::Thought(_) | ChildEntry::Tool(_) | ChildEntry::Child(_) => continue,
        };
        if !text.is_empty() {
            write!(conversation, "{text}\n\n").ok();
        }
    }
    if let Some(report) = subject.and_then(|subject| subject.report(&opened.transcript))
        && !report.trim().is_empty()
        && !report_repeats_last_message(Some(report), entries)
    {
        write!(conversation, "## Report\n\n{}\n\n", report.trim()).ok();
    }
    conversation.truncate(conversation.trim_end().len());
    conversation
}
