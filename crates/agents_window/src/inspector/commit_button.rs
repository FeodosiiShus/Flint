use std::path::PathBuf;

use gpui::{AnyElement, AnyWindowHandle, Entity, FocusHandle, IntoElement};

use crate::inspector::Inspector;
use crate::thread::{AgentThread, ChangesState};
use ui::{Button, ButtonCommon, ButtonStyle, Clickable, Disableable, SharedString, Tooltip};
use util::ResultExt;

pub fn render_commit_button(
    thread: Entity<AgentThread>,
    directory: PathBuf,
    has_uncommitted: bool,
    cx: &mut gpui::Context<Inspector>,
) -> AnyElement {
    let state = thread.read(cx).changes_state().clone();
    let agent_running = thread.read(cx).status.is_running();
    let (disabled, reason) = commit_reason(&state, !has_uncommitted, agent_running);
    let dir = directory;
    let th = thread;
    Button::new("inspector-commit-changes", "Commit…")
        .style(ButtonStyle::Secondary)
        .disabled(disabled)
        .tooltip(Tooltip::text(reason))
        .on_click(move |_, window, cx| {
            let focused: Option<FocusHandle> = window.focused(cx);
            let agents_window: AnyWindowHandle = window.window_handle();
            let th = th.clone();
            let dir = dir.clone();
            let receiver = git_ui_core::commit_window::open_commit_window(dir, window, cx);
            cx.spawn(async move |cx| {
                if let Ok(outcome) = receiver.await {
                    if outcome.may_have_changed {
                        cx.update(|cx| {
                            th.update(cx, |_thread, cx| {
                                cx.notify();
                            });
                        });
                    }
                    cx.update(|cx| {
                        if let Some(handle) = focused {
                            agents_window
                                .update(cx, move |_, window, cx| {
                                    window.focus(&handle, cx);
                                })
                                .log_err();
                        }
                        agents_window
                            .update(cx, |_, window, _| {
                                window.activate_window();
                            })
                            .log_err();
                    });
                }
            })
            .detach();
        })
        .into_any_element()
}

fn commit_reason(
    state: &ChangesState,
    no_changes: bool,
    agent_running: bool,
) -> (bool, SharedString) {
    match state {
        ChangesState::NoRepository => (true, SharedString::new_static("Not in a Git repository")),
        ChangesState::Reading => (true, SharedString::new_static("Reading changes…")),
        _ if no_changes => (true, SharedString::new_static("Nothing to commit")),
        _ if agent_running => (
            false,
            SharedString::new_static("The agent is still working; files may change."),
        ),
        _ => (
            false,
            SharedString::new_static("Commit the uncommitted changes"),
        ),
    }
}
