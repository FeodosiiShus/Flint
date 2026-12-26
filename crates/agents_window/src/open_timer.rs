//! Tells in the log how long the agents window took to come up, and where the time went.

use std::time::{Duration, Instant};

use gpui::{Context, IntoElement, Styled as _, canvas};

use crate::{AgentsWindow, thread::ThreadStatus};

/// Follows one opening of the window, from the shortcut to the first frame with all there is to
/// show, and on until the agent can work.
pub(crate) struct OpenTimer {
    started: Instant,
    last: Instant,
    stages: Vec<(&'static str, Duration)>,
    awaits_frame: bool,
    is_shown: bool,
    awaits_programs: bool,
    awaits_agent: bool,
    awaits_models: bool,
}

impl OpenTimer {
    pub(crate) fn start() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            last: now,
            stages: Vec::new(),
            awaits_frame: false,
            is_shown: false,
            awaits_programs: true,
            awaits_agent: false,
            awaits_models: false,
        }
    }

    /// Ends the stage `name`, which began where the one before it ended.
    pub(crate) fn mark(&mut self, name: &'static str) {
        let now = Instant::now();
        self.stages.push((name, now.duration_since(self.last)));
        self.last = now;
    }

    fn summary(&self) -> String {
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

fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.
}

impl AgentsWindow {
    pub(crate) fn mark_opening(&mut self, stage: &'static str) {
        if let Some(timer) = &mut self.open_timer
            && !timer.is_shown
        {
            timer.mark(stage);
        }
    }

    /// The next frame is the first one seen.
    pub(crate) fn time_next_frame(&mut self, cx: &mut Context<Self>) {
        let awaits_agent = self
            .active_session()
            .is_some_and(|session| session.thread.read(cx).status == ThreadStatus::Starting);
        let awaits_models = !self.model_catalogs.contains_key(&self.selected_harness);
        if let Some(timer) = &mut self.open_timer {
            timer.awaits_agent = awaits_agent;
            timer.awaits_models = awaits_models;
            timer.awaits_frame = true;
        }
        cx.notify();
    }

    /// Goes last into the first frame that is seen, and writes the times to the log when all of
    /// it is painted.
    pub(crate) fn render_open_timer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let timer = self.open_timer.as_ref()?;
        if !timer.awaits_frame {
            return None;
        }
        let this = cx.weak_entity();
        let painted = canvas(
            |_, _, _| {},
            move |_, _, _, cx| {
                this.update(cx, |this, _| {
                    this.mark_opening("frame");
                    if let Some(timer) = &mut this.open_timer {
                        timer.awaits_frame = false;
                        timer.is_shown = true;
                        log::info!("the agents window came up in {}", timer.summary());
                    }
                })
                .ok();
            },
        );
        Some(painted.absolute().size_0())
    }

    /// The agent of the session shown at the opening has loaded it, or failed to.
    pub(crate) fn log_agent_ready(&mut self, has_failed: bool) {
        if let Some(timer) = &mut self.open_timer
            && std::mem::take(&mut timer.awaits_agent)
        {
            let elapsed = milliseconds(timer.started.elapsed());
            let outcome = if has_failed { "failed" } else { "was ready" };
            log::info!("the agent {outcome} {elapsed:.1} ms after the agents window was asked for");
        }
    }

    /// Which agents are on `PATH`, and when that was known.
    pub(crate) fn log_agents_found(&mut self) {
        if let Some(timer) = &mut self.open_timer
            && std::mem::take(&mut timer.awaits_programs)
        {
            let found = self
                .installed
                .iter()
                .filter(|(_, command)| command.is_some())
                .map(|(harness, _)| harness.name())
                .collect::<Vec<_>>();
            let found = if found.is_empty() {
                "none".to_string()
            } else {
                found.join(", ")
            };
            let elapsed = milliseconds(timer.started.elapsed());
            log::info!(
                "the agents on PATH ({found}) were known {elapsed:.1} ms after the agents window \
                 was asked for"
            );
        }
    }

    pub(crate) fn log_models_listed(&mut self) {
        if let Some(timer) = &mut self.open_timer
            && std::mem::take(&mut timer.awaits_models)
        {
            let elapsed = milliseconds(timer.started.elapsed());
            log::info!(
                "the models were listed {elapsed:.1} ms after the agents window was asked for"
            );
        }
    }
}
