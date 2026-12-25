//! Holds the agents back until the environment of the user's shell is there. An app started from
//! the Dock has a short `PATH` before that, on which neither the agents nor what they run is found.

use std::time::Duration;

use gpui::{App, Global};
use util::ResultExt as _;

use crate::{agents_window_handle, services_for_new_window};

/// How long the shell takes before the window says that it is waited for.
const QUIET_WAIT: Duration = Duration::from_secs(1);
/// How long a slow shell may keep the agents from starting.
const LONGEST_WAIT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct ShellEnvironmentPending {
    is_slow: bool,
}

impl Global for ShellEnvironmentPending {}

/// Looks for the agents once `loaded` resolves, also for a window that is open by then.
pub fn wait_for_shell_environment(loaded: impl Future<Output = ()> + 'static, cx: &mut App) {
    cx.set_global(ShellEnvironmentPending::default());
    cx.spawn(async move |cx| {
        cx.background_executor().timer(QUIET_WAIT).await;
        cx.update(|cx| {
            if is_pending(cx) {
                cx.global_mut::<ShellEnvironmentPending>().is_slow = true;
                cx.refresh_windows();
            }
        });
    })
    .detach();
    let started = std::time::Instant::now();
    let log_loaded = move || {
        log::info!(
            "the environment of the shell was there {} ms after the app started",
            started.elapsed().as_millis()
        );
    };
    cx.spawn(async move |cx| {
        let loaded = std::pin::pin!(loaded);
        let timeout = cx.background_executor().timer(LONGEST_WAIT);
        let outcome = futures::future::select(loaded, timeout).await;
        let late = match outcome {
            futures::future::Either::Left(_) => {
                log_loaded();
                None
            }
            futures::future::Either::Right((_, loaded)) => {
                log::warn!("the shell is slow, so agents are looked for without its environment");
                Some(loaded)
            }
        };
        cx.update(find_agents_again);
        if let Some(loaded) = late {
            loaded.await;
            log_loaded();
            cx.update(find_agents_again);
        }
    })
    .detach();
}

pub(crate) fn is_pending(cx: &App) -> bool {
    cx.has_global::<ShellEnvironmentPending>()
}

/// Whether the agents have waited so long that the user should know why.
pub(crate) fn is_slow(cx: &App) -> bool {
    cx.try_global::<ShellEnvironmentPending>()
        .is_some_and(|pending| pending.is_slow)
}

fn find_agents_again(cx: &mut App) {
    if is_pending(cx) {
        cx.remove_global::<ShellEnvironmentPending>();
    }
    if let Some(agents_window) = agents_window_handle(cx).filter(|_| false) {
        agents_window
            .update(cx, |this, _, cx| {
                this.services.search_path = services_for_new_window(cx).search_path;
                this.detect_harnesses(cx);
            })
            .log_err();
    }
}
