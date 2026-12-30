//! Shows a streamed answer at an even pace. Agents send text in bursts; the
//! markdown of the answer gets it a little at a time instead.

use std::time::Duration;

use gpui::{App, Context, Entity, Task};
use markdown::Markdown;

use super::{AgentThread, ThreadEntry};

/// The time between two steps of the text.
pub(super) const REVEAL_INTERVAL: Duration = Duration::from_millis(16);
/// How long it takes until all of the text that waits shows.
pub(super) const REVEAL_TIME: Duration = Duration::from_millis(200);

/// Text the last entry already has but its markdown does not show yet.
pub(super) struct StreamingText {
    markdown: Entity<Markdown>,
    waiting: String,
    bytes_per_step: usize,
    _reveal: Task<()>,
}

impl StreamingText {
    fn push(&mut self, text: &str) {
        self.waiting.push_str(text);
        self.bytes_per_step = bytes_per_step(self.waiting.len());
    }

    fn reveal(&mut self, bytes: usize, cx: &mut App) {
        let rest = self
            .waiting
            .split_off(self.waiting.ceil_char_boundary(bytes));
        let revealed = std::mem::replace(&mut self.waiting, rest);
        if !revealed.is_empty() {
            self.markdown
                .update(cx, |markdown, cx| markdown.append(&revealed, cx));
        }
    }
}

fn bytes_per_step(waiting: usize) -> usize {
    let steps = (REVEAL_TIME.as_millis() / REVEAL_INTERVAL.as_millis()).max(1) as usize;
    waiting.div_ceil(steps)
}

impl AgentThread {
    /// Shows `text`, which the last entry already has, in its `markdown`.
    pub(super) fn stream_text(
        &mut self,
        markdown: Entity<Markdown>,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.on_screen {
            self.flush_streamed_text(cx);
            if !text.is_empty() {
                markdown.update(cx, |markdown, cx| markdown.append(text, cx));
            }
            return;
        }
        if let Some(streaming) = &mut self.streaming_text
            && streaming.markdown == markdown
        {
            streaming.push(text);
            return;
        }
        self.flush_streamed_text(cx);
        self.streaming_text = Some(StreamingText {
            markdown,
            waiting: text.to_string(),
            bytes_per_step: bytes_per_step(text.len()),
            _reveal: cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(REVEAL_INTERVAL).await;
                    let is_done = this.update(cx, |this, cx| this.reveal_streamed_text(cx));
                    if is_done.unwrap_or(true) {
                        break;
                    }
                }
            }),
        });
    }

    fn reveal_streamed_text(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(streaming) = &mut self.streaming_text else {
            return true;
        };
        streaming.reveal(streaming.bytes_per_step, cx);
        let is_done = streaming.waiting.is_empty();
        if is_done {
            self.streaming_text = None;
        }
        is_done
    }

    pub(crate) fn is_on_screen(&self) -> bool {
        self.on_screen
    }

    /// Tells whether the session is shown and its window is visible.
    pub(crate) fn set_on_screen(&mut self, on_screen: bool, cx: &mut Context<Self>) {
        if self.on_screen == on_screen {
            return;
        }
        self.on_screen = on_screen;
        self.flush_streamed_text(cx);
    }

    /// Shows all of the text at once.
    pub(super) fn flush_streamed_text(&mut self, cx: &mut Context<Self>) {
        if let Some(mut streaming) = self.streaming_text.take() {
            streaming.reveal(streaming.waiting.len(), cx);
        }
    }

    /// Shows all of the text at once when nothing more will be added to it,
    /// or when it should not appear gradually: a replayed session is not being
    /// written, and some users want no motion.
    pub(super) fn settle_streamed_text(&mut self, cx: &mut Context<Self>) {
        let Some(streaming) = &self.streaming_text else {
            return;
        };
        let is_last = matches!(
            self.entries.last(),
            Some(ThreadEntry::Assistant { markdown, .. }) if *markdown == streaming.markdown
        );
        if !is_last || self.loading.is_some() || cx.reduce_motion() {
            self.flush_streamed_text(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backlog_of_any_size_shows_within_the_reveal_time() {
        for waiting in [1_usize, 11, 12, 13, 1000, 1_000_000] {
            let steps = waiting.div_ceil(bytes_per_step(waiting));
            assert!(
                REVEAL_INTERVAL * steps as u32 <= REVEAL_TIME,
                "{waiting} bytes take {steps} steps"
            );
        }
    }
}

impl AgentThread {
    /// Markdown of something the agent wrote, with its code highlighted.
    pub(crate) fn reply_markdown(
        source: gpui::SharedString,
        thread: Option<&Entity<Self>>,
        cx: &mut App,
    ) -> Entity<Markdown> {
        let registry = thread.and_then(|thread| thread.read(cx).language_registry.clone());
        gpui::AppContext::new(cx, |cx| Markdown::new_answer(source, registry, cx))
    }

    /// Markdown of what the user sent, where HTML stays as typed.
    pub(crate) fn sent_markdown(
        source: gpui::SharedString,
        thread: Option<&Entity<Self>>,
        cx: &mut App,
    ) -> Entity<Markdown> {
        let registry = thread.and_then(|thread| thread.read(cx).language_registry.clone());
        gpui::AppContext::new(cx, |cx| Markdown::new_sent(source, registry, cx))
    }

    pub(crate) fn asked_markdown(
        question: gpui::SharedString,
        thread: &gpui::WeakEntity<Self>,
        cx: &mut App,
    ) -> Entity<Markdown> {
        Self::reply_markdown(question, thread.upgrade().as_ref(), cx)
    }
}
