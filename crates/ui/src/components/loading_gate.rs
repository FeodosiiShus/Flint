//! Keeps signs of work from flickering. Which guard a surface takes depends on what waits:
//!
//! | What waits | Guard |
//! |---|---|
//! | A surface that opens and loads its content | [`ReadyGate`](crate::ReadyGate): the surface stays unseen |
//! | Content that loads again inside a surface on screen | [`LoadingGate`] |
//! | A status that changes faster than it can be read | [`SettledValue`] |

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Context, Task};
use web_time::Instant;

/// How long work runs before anything on screen says so. Most local work ends sooner, and a sign
/// that shows for a few milliseconds only flashes.
pub const LOADING_SHOW_DELAY: Duration = Duration::from_millis(200);

/// How long an indicator that did show stays, so work that ends right after it appeared does not
/// make it blink.
pub const LOADING_MIN_VISIBLE: Duration = Duration::from_millis(400);

/// How long a value has to hold before [`Urgency::AfterMinimum`] shows it.
pub const SETTLE_MINIMUM: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadingPhase {
    Idle,
    Waiting,
    Shown { since: Instant },
    Lingering { since: Instant },
}

/// Decides when a view that loads something says so: after [`LOADING_SHOW_DELAY`], and then for
/// [`LOADING_MIN_VISIBLE`] at least.
///
/// Content is never held back: draw it as soon as it arrives. Until then keep drawing what was
/// there before, or blank space of the final size, never a statement about the result such as
/// "No matches".
///
/// ```ignore
/// self.gate.set_loading(true, cx);
/// // ... once the work is done:
/// self.gate.set_loading(false, cx);
///
/// h_flex()
///     .child(content)
///     .when(self.gate.indicator_visible(), |this| {
///         this.child(ActivityIndicator::new(ActivityIndicatorKind::Running))
///     })
/// ```
pub struct LoadingGate {
    phase: Rc<Cell<LoadingPhase>>,
    timer: Task<()>,
}

impl Default for LoadingGate {
    fn default() -> Self {
        Self::new()
    }
}

impl LoadingGate {
    pub fn new() -> Self {
        Self {
            phase: Rc::new(Cell::new(LoadingPhase::Idle)),
            timer: Task::ready(()),
        }
    }

    /// Tells the gate whether work is under way. Work that starts while other work runs counts as
    /// one stretch, so neither the delay nor the indicator starts over.
    pub fn set_loading<V: 'static>(&mut self, loading: bool, cx: &mut Context<V>) {
        match (self.phase.get(), loading) {
            (LoadingPhase::Idle, true) => {
                self.phase.set(LoadingPhase::Waiting);
                self.start_timer(LOADING_SHOW_DELAY, cx);
            }
            (LoadingPhase::Lingering { since }, true) => {
                self.timer = Task::ready(());
                self.phase.set(LoadingPhase::Shown { since });
                cx.notify();
            }
            (LoadingPhase::Waiting, false) => {
                self.timer = Task::ready(());
                self.phase.set(LoadingPhase::Idle);
            }
            (LoadingPhase::Shown { since }, false) => {
                let visible_for = cx.background_executor().now() - since;
                match LOADING_MIN_VISIBLE.checked_sub(visible_for) {
                    Some(rest) if !rest.is_zero() => {
                        self.phase.set(LoadingPhase::Lingering { since });
                        self.start_timer(rest, cx);
                    }
                    Some(_) | None => self.phase.set(LoadingPhase::Idle),
                }
                cx.notify();
            }
            (LoadingPhase::Waiting | LoadingPhase::Shown { .. }, true)
            | (LoadingPhase::Idle | LoadingPhase::Lingering { .. }, false) => {}
        }
    }

    fn start_timer<V: 'static>(&mut self, duration: Duration, cx: &mut Context<V>) {
        let phase = self.phase.clone();
        self.timer = cx.spawn(async move |view, cx| {
            cx.background_executor().timer(duration).await;
            phase.set(match phase.get() {
                LoadingPhase::Waiting | LoadingPhase::Shown { .. } => LoadingPhase::Shown {
                    since: cx.background_executor().now(),
                },
                LoadingPhase::Idle | LoadingPhase::Lingering { .. } => LoadingPhase::Idle,
            });
            view.update(cx, |_, cx| cx.notify()).ok();
        });
    }

    /// Whether to draw an indicator beside the content. It may outlast the work.
    pub fn indicator_visible(&self) -> bool {
        match self.phase.get() {
            LoadingPhase::Shown { .. } | LoadingPhase::Lingering { .. } => true,
            LoadingPhase::Idle | LoadingPhase::Waiting => false,
        }
    }

    /// Whether to draw a placeholder in place of the content. It never outlasts the work.
    pub fn placeholder_visible(&self) -> bool {
        match self.phase.get() {
            LoadingPhase::Shown { .. } => true,
            LoadingPhase::Idle | LoadingPhase::Waiting | LoadingPhase::Lingering { .. } => false,
        }
    }

    pub fn is_loading(&self) -> bool {
        match self.phase.get() {
            LoadingPhase::Waiting | LoadingPhase::Shown { .. } => true,
            LoadingPhase::Idle | LoadingPhase::Lingering { .. } => false,
        }
    }
}

/// How soon [`SettledValue::set`] shows a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    /// At once: the user waits for it or has to act on it.
    Now,
    /// Once it has held for [`SETTLE_MINIMUM`]: it is often only passed through.
    AfterMinimum,
}

struct PendingValue<T> {
    value: T,
    settled: Rc<Cell<bool>>,
    _timer: Task<()>,
}

/// A value as the user should see it: one that is replaced before it settled is never shown, such
/// as the idle moment between two steps of a job. Draw [`Self::get`], but act on the real value.
pub struct SettledValue<T> {
    shown: T,
    pending: Option<PendingValue<T>>,
}

impl<T: PartialEq + Clone + 'static> SettledValue<T> {
    pub fn new(value: T) -> Self {
        Self {
            shown: value,
            pending: None,
        }
    }

    pub fn set<V: 'static>(&mut self, value: T, urgency: Urgency, cx: &mut Context<V>) {
        if let Some(pending) = self.pending.take_if(|pending| pending.settled.get()) {
            self.shown = pending.value;
        }
        if self.shown == value {
            self.pending = None;
            return;
        }
        match urgency {
            Urgency::Now => {
                self.pending = None;
                self.shown = value;
                cx.notify();
            }
            Urgency::AfterMinimum => {
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.value == value)
                {
                    return;
                }
                let settled = Rc::new(Cell::new(false));
                let timer = cx.spawn({
                    let settled = settled.clone();
                    async move |view, cx| {
                        cx.background_executor().timer(SETTLE_MINIMUM).await;
                        settled.set(true);
                        view.update(cx, |_, cx| cx.notify()).ok();
                    }
                });
                self.pending = Some(PendingValue {
                    value,
                    settled,
                    _timer: timer,
                });
            }
        }
    }

    pub fn get(&self) -> &T {
        match &self.pending {
            Some(pending) if pending.settled.get() => &pending.value,
            Some(_) | None => &self.shown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AppContext as _, Entity, TestAppContext};
    use std::cell::RefCell;

    struct Host<T> {
        guard: T,
        _notified: gpui::Subscription,
    }

    /// A view that owns a guard, and what the guard showed each time the view was told to redraw.
    fn host<T: 'static, S: Clone + 'static>(
        guard: T,
        shown: impl Fn(&T) -> S + 'static,
        cx: &mut TestAppContext,
    ) -> (Entity<Host<T>>, Rc<RefCell<Vec<S>>>) {
        let history = Rc::new(RefCell::new(Vec::new()));
        let host = cx.new(|cx| {
            let host = cx.entity();
            Host {
                guard,
                _notified: cx.observe(&host, {
                    let history = history.clone();
                    move |host: &mut Host<T>, _, _| history.borrow_mut().push(shown(&host.guard))
                }),
            }
        });
        cx.run_until_parked();
        (host, history)
    }

    fn gate(cx: &mut TestAppContext) -> (Entity<Host<LoadingGate>>, Rc<RefCell<Vec<bool>>>) {
        host(LoadingGate::new(), LoadingGate::indicator_visible, cx)
    }

    fn set_loading(host: &Entity<Host<LoadingGate>>, loading: bool, cx: &mut TestAppContext) {
        host.update(cx, |host, cx| host.guard.set_loading(loading, cx));
        cx.run_until_parked();
    }

    /// Whether the indicator shows, whether the placeholder shows, whether work is under way.
    fn state(host: &Entity<Host<LoadingGate>>, cx: &mut TestAppContext) -> (bool, bool, bool) {
        host.read_with(cx, |host, _| {
            (
                host.guard.indicator_visible(),
                host.guard.placeholder_visible(),
                host.guard.is_loading(),
            )
        })
    }

    const IDLE: (bool, bool, bool) = (false, false, false);
    const WAITING: (bool, bool, bool) = (false, false, true);
    const SHOWN: (bool, bool, bool) = (true, true, true);
    const LINGERING: (bool, bool, bool) = (true, false, false);

    fn wait(milliseconds: u64, cx: &mut TestAppContext) {
        cx.executor()
            .advance_clock(Duration::from_millis(milliseconds));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn work_that_ends_within_the_delay_is_never_seen(cx: &mut TestAppContext) {
        let (host, history) = gate(cx);
        assert_eq!(state(&host, cx), IDLE);

        set_loading(&host, true, cx);
        assert_eq!(state(&host, cx), WAITING);
        wait(190, cx);
        assert_eq!(state(&host, cx), WAITING);

        set_loading(&host, false, cx);
        assert_eq!(state(&host, cx), IDLE);
        wait(1000, cx);
        assert_eq!(state(&host, cx), IDLE);
        assert!(history.borrow().is_empty(), "nothing on screen changed");
    }

    #[gpui::test]
    fn an_indicator_that_showed_stays_for_the_minimum(cx: &mut TestAppContext) {
        let (host, history) = gate(cx);
        set_loading(&host, true, cx);
        wait(205, cx);
        assert_eq!(state(&host, cx), SHOWN);

        set_loading(&host, false, cx);
        assert_eq!(state(&host, cx), LINGERING);
        wait(380, cx);
        assert_eq!(state(&host, cx), LINGERING);
        wait(20, cx);
        assert_eq!(state(&host, cx), IDLE);
        assert_eq!(*history.borrow(), [true, true, false]);
    }

    #[gpui::test]
    fn an_indicator_seen_long_enough_goes_with_the_work(cx: &mut TestAppContext) {
        let (host, history) = gate(cx);
        set_loading(&host, true, cx);
        wait(200, cx);
        wait(400, cx);
        assert_eq!(state(&host, cx), SHOWN);

        set_loading(&host, false, cx);
        assert_eq!(state(&host, cx), IDLE);
        wait(1000, cx);
        assert_eq!(*history.borrow(), [true, false]);
    }

    #[gpui::test]
    fn work_that_starts_again_while_the_indicator_lingers_does_not_make_it_blink(
        cx: &mut TestAppContext,
    ) {
        let (host, history) = gate(cx);
        set_loading(&host, true, cx);
        wait(200, cx);
        set_loading(&host, false, cx);
        wait(200, cx);
        assert_eq!(state(&host, cx), LINGERING);

        set_loading(&host, true, cx);
        assert_eq!(state(&host, cx), SHOWN);
        wait(300, cx);
        assert_eq!(
            state(&host, cx),
            SHOWN,
            "the timer that would have hidden it is gone"
        );

        set_loading(&host, false, cx);
        assert_eq!(
            state(&host, cx),
            IDLE,
            "the minimum counts from when it first appeared"
        );
        assert_eq!(*history.borrow(), [true, true, true, false]);
    }

    #[gpui::test]
    fn telling_the_gate_the_same_thing_twice_changes_nothing(cx: &mut TestAppContext) {
        let (host, history) = gate(cx);
        set_loading(&host, false, cx);
        assert_eq!(state(&host, cx), IDLE);

        set_loading(&host, true, cx);
        wait(150, cx);
        set_loading(&host, true, cx);
        wait(60, cx);
        assert_eq!(
            state(&host, cx),
            SHOWN,
            "the delay counts from the first call"
        );
        set_loading(&host, true, cx);
        assert_eq!(state(&host, cx), SHOWN);

        set_loading(&host, false, cx);
        wait(350, cx);
        set_loading(&host, false, cx);
        assert_eq!(state(&host, cx), LINGERING);
        wait(60, cx);
        assert_eq!(state(&host, cx), IDLE);
        assert_eq!(*history.borrow(), [true, true, false]);
    }

    #[gpui::test]
    fn work_after_the_indicator_went_waits_for_the_delay_again(cx: &mut TestAppContext) {
        let (host, _) = gate(cx);
        set_loading(&host, true, cx);
        wait(1000, cx);
        set_loading(&host, false, cx);
        set_loading(&host, true, cx);
        assert_eq!(state(&host, cx), WAITING);
        wait(200, cx);
        assert_eq!(state(&host, cx), SHOWN);
    }

    #[gpui::test]
    fn a_gate_dropped_with_its_view_leaves_no_timer_behind(cx: &mut TestAppContext) {
        let (host, _) = gate(cx);
        set_loading(&host, true, cx);
        let phase = host.read_with(cx, |host, _| host.guard.phase.clone());
        drop(host);
        // Dropped entities are released with the next update.
        cx.update(|_| {});
        wait(1000, cx);
        assert_eq!(phase.get(), LoadingPhase::Waiting);
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Status {
        Starting,
        Working,
        Idle,
        NeedsApproval,
    }

    fn settled(
        status: Status,
        cx: &mut TestAppContext,
    ) -> (Entity<Host<SettledValue<Status>>>, Rc<RefCell<Vec<Status>>>) {
        host(SettledValue::new(status), |value| *value.get(), cx)
    }

    fn set_status(
        host: &Entity<Host<SettledValue<Status>>>,
        status: Status,
        urgency: Urgency,
        cx: &mut TestAppContext,
    ) {
        host.update(cx, |host, cx| host.guard.set(status, urgency, cx));
        cx.run_until_parked();
    }

    fn shown(host: &Entity<Host<SettledValue<Status>>>, cx: &mut TestAppContext) -> Status {
        host.read_with(cx, |host, _| *host.guard.get())
    }

    #[gpui::test]
    fn a_value_that_is_only_passed_through_is_never_shown(cx: &mut TestAppContext) {
        let (host, history) = settled(Status::Working, cx);
        wait(5000, cx);
        set_status(&host, Status::Idle, Urgency::AfterMinimum, cx);
        wait(290, cx);
        assert_eq!(shown(&host, cx), Status::Working);

        set_status(&host, Status::Working, Urgency::Now, cx);
        wait(1000, cx);
        assert_eq!(shown(&host, cx), Status::Working);
        assert!(history.borrow().is_empty());
    }

    #[gpui::test]
    fn a_value_that_holds_is_shown_once_it_settled(cx: &mut TestAppContext) {
        let (host, history) = settled(Status::Working, cx);
        set_status(&host, Status::Idle, Urgency::AfterMinimum, cx);
        wait(200, cx);
        set_status(&host, Status::Idle, Urgency::AfterMinimum, cx);
        wait(110, cx);
        assert_eq!(
            shown(&host, cx),
            Status::Idle,
            "hearing the same value again does not start the wait over"
        );
        assert_eq!(*history.borrow(), [Status::Idle]);

        set_status(&host, Status::Idle, Urgency::Now, cx);
        assert_eq!(*history.borrow(), [Status::Idle]);
    }

    #[gpui::test]
    fn an_urgent_value_is_shown_at_once_and_drops_the_one_that_waits(cx: &mut TestAppContext) {
        let (host, history) = settled(Status::Working, cx);
        set_status(&host, Status::Idle, Urgency::AfterMinimum, cx);
        wait(100, cx);
        set_status(&host, Status::NeedsApproval, Urgency::Now, cx);
        assert_eq!(shown(&host, cx), Status::NeedsApproval);
        wait(1000, cx);
        assert_eq!(shown(&host, cx), Status::NeedsApproval);
        assert_eq!(*history.borrow(), [Status::NeedsApproval]);
    }

    #[gpui::test]
    fn another_waiting_value_waits_for_its_own_minimum(cx: &mut TestAppContext) {
        let (host, history) = settled(Status::Starting, cx);
        set_status(&host, Status::Idle, Urgency::AfterMinimum, cx);
        wait(200, cx);
        set_status(&host, Status::Working, Urgency::AfterMinimum, cx);
        wait(200, cx);
        assert_eq!(shown(&host, cx), Status::Starting);
        wait(110, cx);
        assert_eq!(shown(&host, cx), Status::Working);
        assert_eq!(*history.borrow(), [Status::Working]);
    }

    #[gpui::test]
    fn a_settled_value_is_the_one_later_values_are_compared_with(cx: &mut TestAppContext) {
        let (host, history) = settled(Status::Working, cx);
        set_status(&host, Status::Idle, Urgency::AfterMinimum, cx);
        wait(310, cx);
        set_status(&host, Status::Working, Urgency::AfterMinimum, cx);
        assert_eq!(shown(&host, cx), Status::Idle);
        wait(310, cx);
        assert_eq!(shown(&host, cx), Status::Working);
        assert_eq!(*history.borrow(), [Status::Idle, Status::Working]);
    }
}
