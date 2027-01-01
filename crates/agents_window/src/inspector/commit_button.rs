use std::path::PathBuf;

use futures::FutureExt as _;
use git_ui_core::commit_window::{CommitWindowOutcome, open_commit_window};
use gpui::{Context, FocusHandle, PromptLevel, Window};
use ui::{Button, ButtonStyle, IconName, IconSize, Tooltip, prelude::*};

use crate::thread::ChangesState;

use super::Inspector;

const AGENT_WORKING_MESSAGE: &str =
    "The agent is still working. Files may change while you commit.";

/// The Commit button in the Changes panel header.
pub(super) struct CommitButton;

impl CommitButton {
    pub(super) fn render(&self, inspector: &Inspector, cx: &mut Context<Inspector>) -> AnyElement {
        let (directory, state, is_running, has_uncommitted) = {
            let thread = inspector.thread.read(cx);
            let has_uncommitted = match thread.changes_range() {
                crate::thread::ChangesRange::Uncommitted => !thread.changed_diffs().is_empty(),
                crate::thread::ChangesRange::Branch => !thread.changed_diffs().is_empty(),
            };
            (
                thread.working_directory().to_path_buf(),
                thread.changes_state().clone(),
                thread.status.is_running(),
                has_uncommitted,
            )
        };
        let disabled_reason = disabled_reason(&state, has_uncommitted);
        let mut button = Button::new("inspector-commit", "Commit…")
            .style(ButtonStyle::Ghost)
            .label_size(LabelSize::Small);

        if let Some(reason) = disabled_reason.clone() {
            button = button.disabled(true).tooltip(Tooltip::text(reason));
        } else if is_running {
            button = button.tooltip(Tooltip::text(AGENT_WORKING_MESSAGE));
        } else {
            button = button.tooltip(Tooltip::text("Commit these changes"));
        }

        let reason = disabled_reason;
        let directory_for_click = directory;
        button = button.on_click(cx.listener(move |this, _, window, cx| {
            if reason.is_some() {
                return;
            }
            let focus = window.focused(cx);
            open_commit_for_changes(this, focus, window, cx);
        }));

        button.into_any_element()
    }
}

fn disabled_reason(state: &ChangesState, has_uncommitted: bool) -> Option<SharedString> {
    match state {
        ChangesState::NoRepository => Some(SharedString::new_static("Not a Git repository.")),
        ChangesState::Read if !has_uncommitted => {
            Some(SharedString::new_static("Nothing to commit."))
        }
        ChangesState::Reading | ChangesState::Failed(_) | ChangesState::Read => None,
    }
}

fn open_commit_for_changes(
    this: &mut Inspector,
    focus: Option<FocusHandle>,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let (directory, is_running) = {
        let thread = this.thread.read(cx);
        (
            thread.working_directory().to_path_buf(),
            thread.status.is_running(),
        )
    };
    if is_running {
        let answer = window.prompt(
            PromptLevel::Warning,
            AGENT_WORKING_MESSAGE,
            Some("Commit anyway?"),
            &["Commit Anyway", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(0) {
                restore_focus(focus, cx);
                return;
            }
            open_after_confirm(this, directory, focus, cx).await;
        })
        .detach();
        return;
    }

    let closed = open_commit_window(directory, window, cx);
    cx.spawn_in(window, async move |this, cx| {
        finish_commit(this, closed, focus, cx).await;
    })
    .detach();
}

async fn open_after_confirm(
    this: gpui::WeakEntity<Inspector>,
    directory: PathBuf,
    focus: Option<FocusHandle>,
    cx: &mut gpui::AsyncWindowContext,
) {
    let Some(closed) = this
        .update_in(cx, |_, window, cx| {
            open_commit_window(directory, window, cx)
        })
        .ok()
    else {
        return;
    };
    finish_commit(this, closed, focus, cx).await;
}

async fn finish_commit(
    this: gpui::WeakEntity<Inspector>,
    mut closed: futures::channel::oneshot::Receiver<CommitWindowOutcome>,
    focus: Option<FocusHandle>,
    cx: &mut gpui::AsyncWindowContext,
) {
    let outcome = closed.map(|result| result.ok()).await;
    restore_focus(focus, cx);
    let Some(outcome) = outcome else {
        return;
    };
    if !outcome.closed {
        return;
    }
    let _ = this.update_in(cx, |this, window, cx| {
        this.refresh_changes(window, cx);
        this.read_disk_again(window, cx);
        if outcome.may_have_changed {
            this.file_tree.invalidate_filter_index(cx);
        }
        cx.notify();
    });
}

fn restore_focus(focus: Option<FocusHandle>, cx: &mut gpui::AsyncWindowContext) {
    let _ = cx.update(|window, cx| {
        if let Some(focus) = focus {
            window.focus(&focus, cx);
        }
        window.activate_window();
    });
}
