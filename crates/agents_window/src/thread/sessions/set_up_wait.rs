//! How long setting a session's options may hold up its first prompt.

use std::time::Duration;

use futures::{FutureExt as _, channel::oneshot, future::Either};
use gpui::AsyncApp;

/// Runs `set_up` to its end and says whether `finished` was still not told after `time`.
///
/// The timer is armed only when there is something to wait for: a dropped one stays with the
/// scheduler until it is due.
pub(super) async fn outlasts(
    set_up: impl Future<Output = ()> + 'static,
    mut finished: oneshot::Receiver<()>,
    time: Duration,
    cx: &mut AsyncApp,
) -> bool {
    let mut set_up = Box::pin(set_up);
    if (&mut set_up).now_or_never().is_some() {
        return false;
    }
    cx.foreground_executor().spawn(set_up).detach();
    if (&mut finished).now_or_never().is_some() {
        return false;
    }
    let timer = cx.background_executor().timer(time);
    matches!(
        futures::future::select(finished, timer).await,
        Either::Right(_)
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::TestAppContext;
    use serde_json::json;

    use crate::{
        acp::tests::method,
        harness::Harness,
        thread::{
            ThreadStatus,
            lifecycle_tests::{agent, start_with},
        },
    };

    /// A dropped timer stays with the scheduler until it is due, so a timer that nothing waits
    /// for keeps memory long after its session was deleted.
    #[gpui::test]
    fn an_agent_with_nothing_to_set_up_arms_no_timer_for_it(cx: &mut TestAppContext) {
        let launcher = agent(|message, agent| {
            if method(message) != Some("session/new") {
                return false;
            }
            agent.respond(&message["id"], json!({"sessionId": "session-1"}));
            true
        });
        let started = cx.executor().now();
        let thread = start_with(Harness::Codex, None, None, &launcher, cx);
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            assert!(matches!(thread.status, ThreadStatus::Idle));
        });

        assert!(cx.dispatcher.scheduler().advance_clock_to_next_timer());
        let next_due = cx.executor().now() - started;
        assert!(
            next_due >= Duration::from_secs(60),
            "only the requests' timers of a minute are left, but one is due after {next_due:?}"
        );
    }
}
