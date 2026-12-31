//! What the end of the timeline shows while a session starts or has failed.

use gpui::{AnyElement, App, SharedString, px, relative};
use ui::{GLASS_RADIUS_XSMALL, prelude::*};

use super::{ThreadStatus, Timeline};
use crate::shell_environment;

impl Timeline {
    pub(super) fn render_start_state(&self, cx: &App) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        match &thread.status {
            // What is there of the conversation already shows, and the composer says the rest.
            ThreadStatus::Starting if thread.stored_tail().is_some() => None,
            ThreadStatus::Starting if !self.starting_visible(cx) => None,
            ThreadStatus::Starting => Some(self.render_starting(thread.harness, cx)),
            ThreadStatus::Failed(reason) => Some(super::render_failure(
                reason.clone(),
                super::FailureKind::Failed,
                cx,
            )),
            ThreadStatus::Closed(reason) => Some(super::render_failure(
                reason.clone(),
                super::FailureKind::Closed,
                cx,
            )),
            _ => None,
        }
    }

    /// The placeholder while the agent starts: a few lines where its first answer will be, breathing
    /// unless the user asked macOS to reduce motion.
    fn render_starting(&self, harness: crate::harness::Harness, cx: &App) -> AnyElement {
        let thread = self.thread.read(cx);
        let label: SharedString = if !thread.has_agent_command() && shell_environment::is_slow(cx) {
            SharedString::new_static("Waiting for your shell to start…")
        } else {
            format!("Starting {}…", harness.name()).into()
        };
        let fill = ui::raised_fill(cx);
        let lines = [0.92, 0.78, 0.55].into_iter().map(|width| {
            self.pulses
                .bar(fill, GLASS_RADIUS_XSMALL)
                .h(px(10.))
                .w(relative(width))
        });
        v_flex()
            .debug_selector(|| "thread-starting".into())
            .w_full()
            .gap(px(8.))
            .child(
                Label::new(label)
                    .size(LabelSize::Small)
                    .color(Color::Placeholder),
            )
            .children(lines)
            .into_any_element()
    }
}
