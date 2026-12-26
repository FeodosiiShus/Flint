//! The end of a turn in the transcript: that the agent still works on it, or what it took and
//! where to go from there.

use gpui::{AnyElement, ClipboardItem, Context};
use ui::{Tooltip, prelude::*};

use super::{format::turn_summary, named, timeline::Timeline};
use crate::thread::{AgentThread, ThreadEntry, ThreadStatus, TurnStats};

/// The row of the message that began the turn the entry before `end` belongs to.
pub(super) fn prompt_before(entries: &[ThreadEntry], end: usize) -> Option<usize> {
    entries
        .iter()
        .take(end)
        .rposition(|entry| matches!(entry, ThreadEntry::User { .. }))
}

/// What the agent wrote in the turn that ends before `end`.
fn answers_before(entries: &[ThreadEntry], end: usize) -> impl Iterator<Item = &str> {
    let first = prompt_before(entries, end).map_or(0, |prompt| prompt + 1);
    entries
        .iter()
        .take(end)
        .skip(first)
        .filter_map(|entry| match entry {
            ThreadEntry::Assistant { text, .. } => Some(text.trim()),
            ThreadEntry::User { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Tool(_)
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => None,
        })
        .filter(|text| !text.is_empty())
}

/// Whether the transcript ends in a turn that is over, but whose agent said nothing about it.
fn ends_without_numbers(thread: &AgentThread) -> bool {
    let is_over = match thread.status {
        ThreadStatus::Idle | ThreadStatus::Failed(_) | ThreadStatus::Closed(_) => true,
        ThreadStatus::Starting | ThreadStatus::Working { .. } | ThreadStatus::NeedsApproval => {
            false
        }
    };
    let turn = prompt_before(thread.shown_entries(), thread.shown_entries().len())
        .map_or(0, |prompt| prompt + 1);
    is_over
        && !thread
            .shown_entries()
            .iter()
            .skip(turn)
            .any(|entry| matches!(entry, ThreadEntry::TurnEnd(_)))
}

impl Timeline {
    /// What the turn that ends before row `end` took, and ways to use its answer.
    pub(super) fn render_turn_footer(
        &self,
        end: usize,
        stats: Option<&TurnStats>,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let entries = self.thread.read(cx).shown_entries();
        let prompt = prompt_before(entries, end);
        let has_answer = answers_before(entries, end).next().is_some();
        if stats.is_none() && !has_answer {
            return None;
        }
        let group = SharedString::from(format!("turn-{end}"));
        let button = |name: &'static str, icon: IconName, tooltip: &'static str| {
            IconButton::new((name, end), icon)
                .icon_size(IconSize::Small)
                .icon_color(Color::Muted)
                .tooltip(Tooltip::text(tooltip))
        };
        let copy = has_answer.then(|| {
            button("copy-turn", IconName::Copy, "Copy This Agent Response").on_click(cx.listener(
                move |this, _, _, cx| {
                    let answer = answers_before(this.thread.read(cx).shown_entries(), end)
                        .collect::<Vec<_>>()
                        .join("\n\n");
                    cx.write_to_clipboard(ClipboardItem::new_string(answer));
                },
            ))
        });
        let to_prompt = prompt.map(|prompt| {
            button(
                "scroll-to-prompt",
                IconName::UserArrowUp,
                "Scroll to User Message",
            )
            .on_click(cx.listener(move |this, _, _, cx| this.scroll_to_row(prompt, cx)))
        });
        let to_top = button("scroll-to-top", IconName::ArrowUp, "Scroll to Top")
            .on_click(cx.listener(|this, _, _, cx| this.scroll_to_row(0, cx)));
        Some(
            h_flex()
                .group(group.clone())
                .debug_selector(move || format!("turn-footer-{end}"))
                .w_full()
                .min_w_0()
                .py_1()
                .gap_2()
                .children(stats.map(|stats| {
                    div().min_w_0().child(
                        Label::new(turn_summary(stats))
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .truncate(),
                    )
                }))
                .child(div().flex_1())
                .child(
                    h_flex()
                        .flex_none()
                        .gap_0p5()
                        .opacity(0.5)
                        .group_hover(group, |style| style.opacity(1.))
                        .children(copy.map(|copy| named(format!("copy-turn-{end}"), copy)))
                        .children(
                            to_prompt
                                .map(|button| named(format!("scroll-to-prompt-{end}"), button)),
                        )
                        .child(named(format!("scroll-to-top-{end}"), to_top)),
                )
                .into_any_element(),
        )
    }

    /// The footer of a turn that has no row of its own at its end.
    pub(super) fn render_last_turn_footer(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        if !ends_without_numbers(thread) {
            return None;
        }
        self.render_turn_footer(thread.shown_entries().len(), None, cx)
    }

    /// That the agent still works on the turn, and for how long already.
    pub(super) fn render_generating(&self, cx: &App) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let ThreadStatus::Working { since } = thread.status else {
            return None;
        };
        let retry = thread.retry_line();
        // A thought that is being written counts its own time.
        if retry.is_none()
            && let Some(ThreadEntry::Thought { duration: None, .. }) = thread.shown_entries().last()
        {
            return None;
        }
        let label = if let Some(retry) = retry {
            retry.to_string()
        } else if thread.is_waiting_for_background() {
            match thread.background_work_label() {
                Some(name) => format!("Waiting for a background command: {name}"),
                None => "Waiting for a background command".to_string(),
            }
        } else {
            "Working…".to_string()
        };
        Some(
            h_flex()
                .debug_selector(|| "thread-generating".into())
                .w_full()
                .py_2()
                .gap_2()
                .child(self.pulses.spinner(IconSize::Small, Color::Muted, cx))
                .child(
                    div().min_w_0().child(
                        Label::new(label)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
                )
                .child(self.pulses.clock(since, Color::Placeholder, cx).flex_1())
                .into_any_element(),
        )
    }
}
