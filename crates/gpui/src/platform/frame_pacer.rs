use scheduler::Instant;
use std::time::Duration;

/// How long a window asks for no frame before its display link stops. Shorter than the blinking of
/// a cursor, which would otherwise keep the link of the focused window running all the time.
const IDLE_BEFORE_SLEEP: Duration = Duration::from_millis(150);

/// Decides when a window needs its display link, on platforms where the link calls the window on
/// every refresh of the display, whether there is something to draw or not.
///
/// A window that asks for no frames falls asleep. A single request, such as a blinking cursor, is
/// then answered with a single frame while the link stays stopped. Another request soon after it
/// means typing, scrolling or an animation, and starts the link again.
///
/// The platform reports what happens and does what the answers say:
///
/// - [`Self::link_started`] and [`Self::link_stopped`] when it starts or stops the link for
///   reasons of its own, such as another display or a hidden window;
/// - [`Self::frame_requested`] whenever the window's frame waker is called;
/// - [`Self::frame_started`] and [`Self::frame_finished`] around each frame, no matter whether
///   the link or a single request led to it.
#[derive(Debug)]
pub struct FramePacer {
    state: FramePacerState,
    never_sleeps: bool,
}

#[derive(Debug)]
enum FramePacerState {
    /// The window is hidden or has no display. Its frames wait until the link starts.
    Stopped,
    Running {
        last_request: Instant,
    },
    Asleep {
        /// A single frame is on its way. It also answers the requests made until it starts.
        frame_pending: bool,
        last_request: Option<Instant>,
    },
}

/// What the platform has to do for a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameRequestAnswer {
    /// The frame comes without further action.
    Nothing,
    /// Deliver one frame right away, without the link.
    DeliverFrame,
    /// Start the link, and deliver one frame right away instead of waiting for its first tick.
    StartLinkAndDeliverFrame,
}

impl FramePacer {
    /// With `never_sleeps` the link runs for as long as the window is visible.
    pub fn new(never_sleeps: bool) -> Self {
        Self {
            state: FramePacerState::Stopped,
            never_sleeps,
        }
    }

    #[expect(missing_docs)]
    pub fn link_started(&mut self, now: Instant) {
        self.state = FramePacerState::Running { last_request: now };
    }

    #[expect(missing_docs)]
    pub fn link_stopped(&mut self) {
        self.state = FramePacerState::Stopped;
    }

    /// The link could not start after [`FrameRequestAnswer::StartLinkAndDeliverFrame`]. Every
    /// further request is answered with a frame right away.
    pub fn link_failed(&mut self) {
        self.state = FramePacerState::Asleep {
            frame_pending: true,
            last_request: None,
        };
    }

    /// The window needs a frame.
    pub fn frame_requested(&mut self, now: Instant) -> FrameRequestAnswer {
        match &mut self.state {
            FramePacerState::Stopped => FrameRequestAnswer::Nothing,
            FramePacerState::Running { last_request } => {
                *last_request = now;
                FrameRequestAnswer::Nothing
            }
            FramePacerState::Asleep {
                frame_pending: true,
                ..
            } => FrameRequestAnswer::Nothing,
            FramePacerState::Asleep {
                frame_pending,
                last_request,
            } => {
                let is_follow_up = last_request.is_some_and(|last_request| {
                    now.saturating_duration_since(last_request) < IDLE_BEFORE_SLEEP
                });
                if is_follow_up {
                    self.state = FramePacerState::Running { last_request: now };
                    FrameRequestAnswer::StartLinkAndDeliverFrame
                } else {
                    *frame_pending = true;
                    *last_request = Some(now);
                    FrameRequestAnswer::DeliverFrame
                }
            }
        }
    }

    /// The window is about to draw. Requests from now on need another frame.
    pub fn frame_started(&mut self) {
        if let FramePacerState::Asleep { frame_pending, .. } = &mut self.state {
            *frame_pending = false;
        }
    }

    /// The window has drawn what was requested. Returns whether the link has to stop.
    #[must_use]
    pub fn frame_finished(&mut self, now: Instant) -> bool {
        let FramePacerState::Running { last_request } = self.state else {
            return false;
        };
        if self.never_sleeps || now.saturating_duration_since(last_request) < IDLE_BEFORE_SLEEP {
            return false;
        }
        self.state = FramePacerState::Asleep {
            frame_pending: false,
            last_request: None,
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use FrameRequestAnswer::{DeliverFrame, Nothing, StartLinkAndDeliverFrame};

    const REFRESH: Duration = Duration::from_micros(8_333);

    /// A window on a display that refreshes 120 times a second.
    struct TestWindow {
        pacer: FramePacer,
        now: Instant,
        link_runs: bool,
        frame_scheduled: bool,
        needs_frame: bool,
        frames: usize,
        link_ticks: usize,
    }

    impl TestWindow {
        fn new(never_sleeps: bool) -> Self {
            let mut window = Self {
                pacer: FramePacer::new(never_sleeps),
                now: Instant::now(),
                link_runs: false,
                frame_scheduled: false,
                needs_frame: false,
                frames: 0,
                link_ticks: 0,
            };
            window.start_link();
            window
        }

        fn asleep() -> Self {
            let mut window = Self::new(false);
            window.pass(Duration::from_secs(1));
            assert!(!window.link_runs);
            window
        }

        fn start_link(&mut self) {
            self.pacer.link_started(self.now);
            self.link_runs = true;
        }

        fn stop_link(&mut self) {
            self.pacer.link_stopped();
            self.link_runs = false;
        }

        fn request(&mut self) -> FrameRequestAnswer {
            self.needs_frame = true;
            let answer = self.pacer.frame_requested(self.now);
            match answer {
                Nothing => {}
                DeliverFrame => self.frame_scheduled = true,
                StartLinkAndDeliverFrame => {
                    self.link_runs = true;
                    self.frame_scheduled = true;
                }
            }
            answer
        }

        fn draw(&mut self, requests_another: bool) {
            self.pacer.frame_started();
            if self.needs_frame {
                self.needs_frame = false;
                self.frames += 1;
            }
            if requests_another {
                self.request();
            }
            if self.pacer.frame_finished(self.now) {
                self.link_runs = false;
            }
        }

        fn deliver_scheduled(&mut self, requests_another: bool) {
            if std::mem::take(&mut self.frame_scheduled) {
                self.draw(requests_another);
            }
        }

        fn pass_with(&mut self, duration: Duration, animates: bool) {
            let end = self.now + duration;
            while self.now < end {
                self.deliver_scheduled(animates);
                self.now += REFRESH;
                if self.link_runs {
                    self.link_ticks += 1;
                    self.draw(animates);
                }
            }
            self.deliver_scheduled(animates);
        }

        fn pass(&mut self, duration: Duration) {
            self.pass_with(duration, false);
        }
    }

    #[test]
    fn an_idle_window_stops_its_link() {
        let mut window = TestWindow::new(false);
        window.pass(IDLE_BEFORE_SLEEP / 2);
        assert!(window.link_runs, "a short pause keeps the link");
        window.pass(IDLE_BEFORE_SLEEP);
        assert!(!window.link_runs);

        let ticks = window.link_ticks;
        window.pass(Duration::from_secs(60));
        assert_eq!(window.link_ticks, ticks);
        assert_eq!(window.frames, 0);
    }

    #[test]
    fn a_blinking_cursor_draws_twice_a_second_without_the_link() {
        let mut window = TestWindow::asleep();
        let ticks = window.link_ticks;
        for blink in 1..=20 {
            assert_eq!(window.request(), DeliverFrame);
            window.pass(Duration::from_millis(500));
            assert_eq!(window.frames, blink);
        }
        assert_eq!(window.link_ticks, ticks);
    }

    #[test]
    fn an_animation_starts_the_link_with_its_second_frame() {
        let mut window = TestWindow::asleep();
        assert_eq!(window.request(), DeliverFrame);
        window.deliver_scheduled(true);
        assert!(window.link_runs);
        window.deliver_scheduled(true);
        assert_eq!(window.frames, 2, "neither frame waits for the link");

        window.pass_with(Duration::from_secs(1), true);
        assert!(
            window.frames >= 120,
            "the link paces every other frame, got {}",
            window.frames
        );
        window.pass(Duration::from_secs(1));
        assert!(!window.link_runs, "the end of the animation stops the link");
    }

    #[test]
    fn requests_before_a_frame_starts_share_it() {
        let mut window = TestWindow::asleep();
        assert_eq!(window.request(), DeliverFrame);
        assert_eq!(window.request(), Nothing);
        window.now += Duration::from_millis(10);
        assert_eq!(window.request(), Nothing);
        window.deliver_scheduled(false);
        assert_eq!(window.frames, 1);
        assert!(!window.needs_frame);
        assert!(!window.link_runs);
    }

    #[test]
    fn a_request_while_the_link_falls_asleep_is_not_lost() {
        // During the last frame before the window would fall asleep.
        let mut window = TestWindow::new(false);
        window.now += IDLE_BEFORE_SLEEP;
        window.draw(true);
        assert!(window.link_runs);
        window.pass(REFRESH);
        assert_eq!(window.frames, 1);

        // Right after it, with the link already stopped.
        let mut window = TestWindow::new(false);
        window.now += IDLE_BEFORE_SLEEP;
        window.draw(false);
        assert!(!window.link_runs);
        assert_eq!(window.request(), DeliverFrame);
        // A tick that the link sent before it stopped may come first.
        window.draw(false);
        assert_eq!(window.frames, 1);
        window.deliver_scheduled(false);
        assert!(!window.needs_frame);
    }

    #[test]
    fn typing_keeps_the_link_running_between_keys() {
        let mut window = TestWindow::asleep();
        window.request();
        window.pass(Duration::from_millis(100));
        assert_eq!(window.request(), StartLinkAndDeliverFrame);
        for _ in 0..10 {
            window.pass(Duration::from_millis(100));
            assert_eq!(window.request(), Nothing);
            assert!(window.link_runs);
        }
        window.pass(Duration::from_secs(1));
        assert_eq!(window.frames, 12, "each key is drawn");
        assert!(!window.link_runs);
    }

    #[test]
    fn a_hidden_window_waits_until_it_is_shown_again() {
        for mut window in [TestWindow::new(false), TestWindow::asleep()] {
            window.stop_link();
            assert_eq!(window.request(), Nothing);
            window.pass(Duration::from_secs(1));
            assert_eq!(window.frames, 0);

            window.start_link();
            window.pass(REFRESH);
            assert_eq!(window.frames, 1);
        }
    }

    #[test]
    fn a_window_whose_link_fails_to_start_still_gets_every_frame() {
        let mut window = TestWindow::asleep();
        for requested in 1..=10 {
            if window.request() == StartLinkAndDeliverFrame {
                window.link_runs = false;
                window.pacer.link_failed();
            }
            window.deliver_scheduled(false);
            assert_eq!(window.frames, requested);
        }
    }

    #[test]
    fn a_link_that_never_sleeps_runs_without_requests() {
        let mut window = TestWindow::new(true);
        window.pass(Duration::from_secs(1));
        assert!(window.link_runs);
        assert!(window.link_ticks >= 119);
    }
}
