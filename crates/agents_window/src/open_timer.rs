//! Tells in the log how long the agents window took to come up, and where the time went.

use std::time::{Duration, Instant};

use gpui::{Context, Window};

use crate::AgentsWindow;

/// Follows one opening of the window, from the shortcut to the first frame with all there is to
/// show.
pub(crate) struct OpenTimer {
    started: Instant,
    last: Instant,
    stages: Vec<(&'static str, Duration)>,
}

impl OpenTimer {
    pub(crate) fn start() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            last: now,
            stages: Vec::new(),
        }
    }

    /// Ends the stage `name`, which began where the one before it ended.
    pub(crate) fn mark(&mut self, name: &'static str) {
        let now = Instant::now();
        self.stages.push((name, now.duration_since(self.last)));
        self.last = now;
    }

    fn summary(&self) -> String {
        let milliseconds = |duration: Duration| duration.as_secs_f64() * 1000.;
        let stages = self
            .stages
            .iter()
            .map(|(name, duration)| format!("{name} {:.1}", milliseconds(*duration)))
            .collect::<Vec<_>>()
            .join(", ");
        let total = milliseconds(self.last.duration_since(self.started));
        format!("{total:.1} ms ({stages})")
    }
}

impl AgentsWindow {
    pub(crate) fn mark_opening(&mut self, stage: &'static str) {
        if let Some(timer) = &mut self.open_timer {
            timer.mark(stage);
        }
    }

    /// Writes the times to the log once the next frame is drawn, which is the first one seen.
    pub(crate) fn log_opening_after_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.on_next_frame(window, |_, _, cx| {
            // Runs when the frame that begins here has been drawn.
            cx.spawn(async move |this, cx| {
                this.update(cx, |this, _| {
                    this.mark_opening("frame");
                    if let Some(timer) = this.open_timer.take() {
                        log::info!("the agents window came up in {}", timer.summary());
                    }
                })
                .ok();
            })
            .detach();
        });
    }
}
