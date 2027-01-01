//! The Commit… button of the Changes panel: it opens the commit window of
//! `git_ui` over the Agents window for the folder the session works in now,
//! through `git_ui_core`, which `agents_window` may depend on. The button
//! belongs to `PanelToolbar`, which owns what the toolbar shows; the panel
//! only lends it the thread, the folder and the changes of that folder.

use std::path::PathBuf;

use gpui::{Context, FocusHandle, Focusable as _, PromptLevel, Task, WeakEntity, Window};
use menu::Confirm;
use ui::{Tooltip, prelude::*};

use super::{Inspector, toolbar::PanelToolbar};
use crate::{
    agents_window_handle,
    thread::{ChangesState, ThreadStatus},
    thread_view::named,
};

/// How the commit window of a folder may be opened right now, and why not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommitState {
    Ready,
    NoRepository,
    NothingToCommit,
    Reading,
}

/// What the panel asks of the button, gathered as one value.
pub(super) struct CommitRequest {
    pub(super) folder: PathBuf,
    pub(super) state: ChangesState,
    pub(super) counts: usize,
    pub(super) working: bool,
}

/// The question before a commit while the agent works, and its detail.
const WORKING_QUESTION: &str = "The agent is still working. Its files may still change.";
const WORKING_DETAIL: &str =
    "Committing now takes the files as they are. The agent may change more after the commit.";

/// The Commit… button of the Changes panel, with the task that waits for
/// its window, refreshes the folder and gives the focus back.
pub(super) struct CommitButton {
    folder: Option<PathBuf>,
    focus_handle: FocusHandle,
    _outcome: Task<()>,
}

impl CommitButton {
    pub(super) fn new(cx: &mut Context<crate::inspector::Inspector>) -> Self {
        Self {
            folder: None,
            focus_handle: cx.focus_handle().tab_index(0isize).tab_stop(true),
            _outcome: Task::ready(()),
        }
    }
}

impl CommitButton {
    /// What `request` says about a commit now.
    fn open_state(request: &CommitRequest) -> (CommitState, bool) {
        let state = match request.state {
            ChangesState::Reading => CommitState::Reading,
            ChangesState::NoRepository | ChangesState::Failed(_) => CommitState::NoRepository,
            ChangesState::Read => {
                if request.counts > 0 {
                    CommitState::Ready
                } else {
                    CommitState::NothingToCommit
                }
            }
        };
        (state, request.working && state == CommitState::Ready)
    }

    /// The tooltip of the button: what it opens, or why it is disabled.
    fn tooltip(state: CommitState, warn: bool) -> &'static str {
        match state {
            CommitState::Ready if warn => {
                "Commit… — the agent is still working; its files may still change"
            }
            CommitState::Ready => "Commit…",
            CommitState::NoRepository => "Commit… — this folder is not in a Git repository",
            CommitState::NothingToCommit => "Commit… — there is nothing to commit",
            CommitState::Reading => "Commit… — the changes are still being read",
        }
    }

    pub(super) fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Opens the commit window for `folder`, after the question while the
    /// agent works, remembering where the focus was.
    fn open(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Inspector>) {
        let inspector = cx.weak_entity();
        let focused = window.focused(cx);
        self.folder = Some(folder.clone());
        self._outcome = cx.spawn_in(window, {
            let inspector = inspector.clone();
            async move |_this, cx| {
                open_and_refresh(folder, focused, inspector, cx).await;
            }
        });
    }
}

/// Asks while the agent works, opens the window for `folder`, then reads
/// the folder's changes again and puts the focus back where it was.
async fn open_and_refresh(
    folder: PathBuf,
    focused: Option<FocusHandle>,
    inspector: WeakEntity<Inspector>,
    cx: &mut gpui::AsyncWindowContext,
) {
    let working = inspector
        .read_with(cx, |inspector, cx| {
            matches!(
                inspector.thread.read(cx).status,
                ThreadStatus::Working { .. }
            )
        })
        .unwrap_or_default();
    let outcome = if working {
        let answer = cx.prompt(
            PromptLevel::Warning,
            WORKING_QUESTION,
            Some(WORKING_DETAIL),
            &["Commit…", "Cancel"],
        );
        if answer.await == Ok(0) {
            open_window(folder, cx).await
        } else {
            git_ui_core::commit_window::CommitWindowOutcome::default()
        }
    } else {
        open_window(folder, cx).await
    };
    refresh_after(&inspector, outcome, focused, cx);
}

/// Opens the window and answers with what it reports when it closes.
async fn open_window(
    folder: PathBuf,
    cx: &mut gpui::AsyncWindowContext,
) -> git_ui_core::commit_window::CommitWindowOutcome {
    let opened =
        cx.update(|window, cx| git_ui_core::commit_window::open_commit_window(folder, window, cx));
    match opened {
        Ok(receiver) => receiver.await.unwrap_or_default(),
        Err(_) => git_ui_core::commit_window::CommitWindowOutcome::default(),
    }
}

/// Reads the folder's changes again through the Agents window and puts
/// the focus back to where it was, or to the message field when that
/// handle is gone.
fn refresh_after(
    inspector: &WeakEntity<Inspector>,
    outcome: git_ui_core::commit_window::CommitWindowOutcome,
    focused: Option<FocusHandle>,
    cx: &mut gpui::AsyncWindowContext,
) {
    let _ = outcome.may_have_changed;
    if let Ok(()) = inspector.update_in(cx, |inspector, window, cx| {
        if let Some(focused) = &focused {
            window.focus(focused, cx);
        } else {
            window.focus(&inspector.focus_handle, cx);
        }
        inspector.read_disk_again(window, cx);
    }) {
        return;
    }
    let _ = cx.update(|_window, cx| {
        if let Some(agents) = agents_window_handle(cx)
            && let Ok(()) = agents.update(cx, |this, window, cx| {
                let handle = this.prompt_editor.focus_handle(cx);
                window.focus(&handle, cx);
            })
        {
            return;
        }
    });
}

impl PanelToolbar {
    /// The Commit… button for `request`.
    pub(super) fn commit_button(
        &self,
        request: CommitRequest,
        cx: &mut Context<Inspector>,
    ) -> AnyElement {
        let CommitRequest { folder, .. } = &request;
        let (commit_state, warn) = CommitButton::open_state(&request);
        let disabled = commit_state != CommitState::Ready;
        let tooltip = CommitButton::tooltip(commit_state, warn);
        let folder_for_click = folder.clone();
        let folder_for_key = folder.clone();
        named(
            "inspector-commit",
            h_flex()
                .flex_none()
                .track_focus(&self.commit.focus_handle)
                .tab_index(0isize)
                .on_action(cx.listener(move |this, _: &Confirm, window, cx| {
                    if !disabled {
                        cx.stop_propagation();
                        open_commit(this, folder_for_key.clone(), window, cx);
                    }
                }))
                .child(
                    Button::new("inspector-commit", "Commit…")
                        .style(ButtonStyle::Secondary)
                        .disabled(disabled)
                        .tooltip(Tooltip::text(tooltip))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            open_commit(this, folder_for_click.clone(), window, cx);
                        })),
                ),
        )
        .into_any_element()
    }
}

/// Opens the commit window for `folder` through the toolbar's button.
fn open_commit(
    inspector: &mut Inspector,
    folder: PathBuf,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    inspector.toolbar.commit.open(folder, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_says_why_it_is_disabled() {
        let request = CommitRequest {
            folder: PathBuf::from("/code/app"),
            state: ChangesState::NoRepository,
            counts: 0,
            working: false,
        };
        assert_eq!(
            CommitButton::open_state(&request),
            (CommitState::NoRepository, false)
        );
        assert_eq!(
            CommitButton::tooltip(CommitState::NoRepository, false),
            "Commit… — this folder is not in a Git repository"
        );
        let request = CommitRequest {
            state: ChangesState::Read,
            counts: 0,
            ..request
        };
        assert_eq!(
            CommitButton::open_state(&request),
            (CommitState::NothingToCommit, false)
        );
        let request = CommitRequest {
            counts: 2,
            working: true,
            ..request
        };
        assert_eq!(
            CommitButton::open_state(&request),
            (CommitState::Ready, true)
        );
        assert!(CommitButton::tooltip(CommitState::Ready, true).contains("still working"));
    }
}

#[cfg(test)]
pub(crate) fn commit_button_focus(inspector: &Inspector) -> FocusHandle {
    inspector.toolbar.commit.focus_handle()
}
