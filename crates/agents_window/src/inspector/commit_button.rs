use std::path::PathBuf;

use futures::channel::oneshot;
use gpui::{App, Context, FocusHandle, SharedString, WeakEntity, Window};
use ui::{Button, ButtonStyle, Tooltip, prelude::*};

use crate::thread::{AgentThread, ChangesState};

use super::Inspector;

const NOT_A_REPOSITORY: &str = "Not in a Git repository";
const NOTHING_TO_COMMIT: &str = "Nothing to commit";
const AGENT_IS_WORKING: &str = "The agent is still working. Files may still change. Commit anyway?";

pub(super) struct CommitButton {
    inspector: WeakEntity<Inspector>,
    thread: gpui::Entity<AgentThread>,
}

impl CommitButton {
    pub(super) fn new(inspector: WeakEntity<Inspector>, thread: gpui::Entity<AgentThread>) -> Self {
        Self { inspector, thread }
    }

    pub(super) fn render(&self, cx: &mut Context<Inspector>) -> AnyElement {
        let reason = disabled_reason(&self.thread, cx);
        let mut button = Button::new("inspector-commit", "Commit…").style(ButtonStyle::Secondary);
        button = match reason {
            Some(reason) => button.disabled(true).tooltip(Tooltip::text(reason)),
            None => button.tooltip(Tooltip::text("Commit changes")),
        };
        let inspector = self.inspector.clone();
        let thread = self.thread.clone();
        crate::thread_view::named(
            "inspector-commit",
            button.on_click(cx.listener(move |_, _, window, cx| {
                open_commit(inspector.clone(), thread.clone(), window, cx);
            })),
        )
        .into_any_element()
    }
}

fn disabled_reason(thread: &gpui::Entity<AgentThread>, cx: &App) -> Option<SharedString> {
    let thread = thread.read(cx);
    match thread.changes_state() {
        ChangesState::NoRepository => Some(SharedString::new_static(NOT_A_REPOSITORY)),
        ChangesState::Read | ChangesState::Failed(_) | ChangesState::Reading => {
            if crate::thread::changed_files::uncommitted_change_count(&thread) == 0 {
                Some(SharedString::new_static(NOTHING_TO_COMMIT))
            } else {
                None
            }
        }
    }
}

fn open_commit(
    inspector: WeakEntity<Inspector>,
    thread: gpui::Entity<AgentThread>,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    if disabled_reason(&thread, cx).is_some() {
        return;
    }
    let folder = thread.read(cx).working_directory().to_path_buf();
    let focus = window.focused(cx).unwrap_or_else(|| cx.focus_handle());
    if thread.read(cx).status.is_running() {
        confirm_then_open(inspector, folder, focus, window, cx);
        return;
    }
    open_window(inspector, folder, focus, window, cx);
}

fn confirm_then_open(
    inspector: WeakEntity<Inspector>,
    folder: PathBuf,
    focus: FocusHandle,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let answer = window.prompt(
        gpui::PromptLevel::Warning,
        AGENT_IS_WORKING,
        None,
        &["Commit anyway", "Cancel"],
        cx,
    );
    cx.spawn_in(window, async move |_, cx| {
        if answer.await.ok() != Some(0) {
            return;
        }
        cx.update(|window, cx| {
            let inspector_handle = inspector.clone();
            open_window_from_async(inspector_handle, folder, focus, window, cx);
        })
        .ok();
    })
    .detach();
}

fn open_window_from_async(
    inspector: WeakEntity<Inspector>,
    folder: PathBuf,
    focus: FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    let closed = git_ui_core::commit_window::open_commit_window(folder, window, cx);
    window
        .spawn(cx, async move |cx| {
            let outcome = match closed.await {
                Ok(outcome) => outcome,
                Err(_) => return,
            };
            cx.update(|window, cx| {
                window.focus(&focus, cx);
                if outcome.may_have_changed {
                    inspector
                        .update(cx, |inspector, cx| inspector.read_disk_again(window, cx))
                        .ok();
                }
            })
            .ok();
        })
        .detach();
}

fn open_window(
    inspector: WeakEntity<Inspector>,
    folder: PathBuf,
    focus: FocusHandle,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let closed = git_ui_core::commit_window::open_commit_window(folder, window, cx);
    wait_for_close(inspector, closed, focus, window, cx);
}

fn wait_for_close(
    inspector: WeakEntity<Inspector>,
    closed: oneshot::Receiver<git_ui_core::commit_window::CommitWindowOutcome>,
    focus: FocusHandle,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    cx.spawn_in(window, async move |_, cx| {
        let outcome = match closed.await {
            Ok(outcome) => outcome,
            Err(_) => return,
        };
        cx.update(|window, cx| {
            window.focus(&focus, cx);
            if outcome.may_have_changed {
                inspector
                    .update(cx, |inspector, cx| inspector.read_disk_again(window, cx))
                    .ok();
            }
        })
        .ok();
    })
    .detach();
}
