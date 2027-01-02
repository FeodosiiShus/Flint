//! The Commit… button of the Changes panel: it opens the commit window of
//! `git_ui` over the Agents window for the folder the session works in now,
//! through `git_ui_core`, which `agents_window` may depend on. The button
//! belongs to `PanelToolbar`, which owns what the toolbar shows; the panel
//! only lends it the thread, the folder and the changes of that folder.

use std::{path::Path, path::PathBuf};

use anyhow::{Context as _, Result};
use gpui::{Context, FocusHandle, Focusable as _, PromptLevel, Task, WeakEntity, Window};
use ui::{Tooltip, prelude::*};

use super::{Inspector, toolbar::PanelToolbar};
use crate::{
    agents_window_handle,
    thread::{AgentThread, ChangesState, ThreadStatus},
    thread_view::named,
};

/// How the commit window of a folder may be opened right now, and why not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommitState {
    Ready,
    NoRepository,
    NothingToCommit,
    Reading,
    Failed,
}

/// What the panel asks of the button, gathered as one value, for the folder
/// the session works in now.
pub(super) struct CommitRequest {
    pub(super) state: ChangesState,
    pub(super) counts: usize,
    pub(super) working: bool,
}

/// The question before a commit while the agent works, and its detail.
const WORKING_QUESTION: &str = "The agent is still working. Its files may still change.";
const WORKING_DETAIL: &str =
    "Committing now takes the files as they are. The agent may change more after the commit.";
const OPEN_FAILED_QUESTION: &str = "The commit window could not be opened.";
const OPEN_FAILED_DETAIL: &str = "Nothing was committed. Please try again.";

/// The request for the button: the state and count of the folder the
/// session works in now, and whether the agent works.
pub(super) fn request_for(thread: &gpui::Entity<AgentThread>, cx: &gpui::App) -> CommitRequest {
    let thread_read = thread.read(cx);
    let folder = thread_read.working_directory().to_path_buf();
    let working = matches!(thread_read.status, ThreadStatus::Working { .. });
    let (state, counts) = snapshot_for(&folder, thread, cx);
    CommitRequest {
        state,
        counts,
        working,
    }
}

/// The state of the changes and their count for `folder` alone, read from
/// the followed folders of the session `thread` belongs to. Falls back to
/// the thread's aggregate when the Agents window cannot be read.
fn snapshot_for(
    folder: &Path,
    thread: &gpui::Entity<AgentThread>,
    cx: &gpui::App,
) -> (ChangesState, usize) {
    let fallback = || {
        let thread = thread.read(cx);
        (
            thread.changes_state().clone(),
            thread.uncommitted_file_count(),
        )
    };
    let Some(handle) = agents_window_handle(cx) else {
        return fallback();
    };
    match handle.read(cx) {
        Ok(agents) => agents
            .sessions
            .iter()
            .find(|session| session.thread == *thread)
            .map_or_else(fallback, |session| {
                session.followed.commit_state(folder, cx)
            }),
        Err(error) => {
            log::warn!("reading the folder's changes for the Commit… button: {error:#}");
            fallback()
        }
    }
}

/// The Commit… button of the Changes panel, with the task that waits for
/// its window, refreshes the folder and gives the focus back.
pub(super) struct CommitButton {
    focus_handle: FocusHandle,
    _outcome: Task<()>,
}

impl CommitButton {
    pub(super) fn new(cx: &mut Context<crate::inspector::Inspector>) -> Self {
        Self {
            focus_handle: cx.focus_handle().tab_index(0isize).tab_stop(true),
            _outcome: Task::ready(()),
        }
    }

    pub(super) fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// What `request` says about a commit now.
    fn open_state(request: &CommitRequest) -> (CommitState, bool) {
        let state = match request.state {
            ChangesState::Reading => CommitState::Reading,
            ChangesState::NoRepository => CommitState::NoRepository,
            ChangesState::Failed(_) => CommitState::Failed,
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
            CommitState::Failed => "Commit… — the changes could not be read",
        }
    }

    /// Starts the commit flow: the folder is the one the session works in
    /// when the button is pressed, read from the thread in the task.
    fn start(
        &mut self,
        focused: FocusHandle,
        inspector: WeakEntity<Inspector>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        self._outcome = cx.spawn_in(window, async move |_this, cx| {
            if let Err(error) = open_and_refresh(focused, inspector, cx).await {
                log::error!("the commit window flow failed: {error:#}");
                tell_open_failed(cx).await;
            }
        });
    }
}

/// Asks the user that the commit window did not open.
async fn tell_open_failed(cx: &mut gpui::AsyncWindowContext) {
    let answer = cx.prompt(
        PromptLevel::Critical,
        OPEN_FAILED_QUESTION,
        Some(OPEN_FAILED_DETAIL),
        &["OK"],
    );
    match answer.await {
        Ok(_) => {}
        Err(error) => log::error!("telling the user the commit window failed: {error}"),
    }
}

/// Asks while the agent works, opens the window for the folder the session
/// works in now, then reads the folder's changes again and puts the focus
/// back where it was.
async fn open_and_refresh(
    focused: FocusHandle,
    inspector: WeakEntity<Inspector>,
    cx: &mut gpui::AsyncWindowContext,
) -> Result<()> {
    let (folder, working) = inspector
        .read_with(cx, |inspector, cx| {
            let thread = inspector.thread.read(cx);
            (
                thread.working_directory().to_path_buf(),
                matches!(thread.status, ThreadStatus::Working { .. }),
            )
        })
        .context("reading the session for the commit failed")?;

    let outcome = if working {
        let answer = cx.prompt(
            PromptLevel::Warning,
            WORKING_QUESTION,
            Some(WORKING_DETAIL),
            &["Commit…", "Cancel"],
        );
        match answer.await {
            Ok(0) => open_window(folder, cx).await?,
            Ok(_) => git_ui_core::commit_window::CommitWindowOutcome::default(),
            Err(error) => {
                log::error!("the working question before the commit failed: {error}");
                git_ui_core::commit_window::CommitWindowOutcome::default()
            }
        }
    } else {
        open_window(folder, cx).await?
    };

    refresh_after(&inspector, outcome, focused, cx)
        .context("refreshing after the commit failed")?;
    Ok(())
}

/// Opens the window and answers with what it reports when it closes.
async fn open_window(
    folder: PathBuf,
    cx: &mut gpui::AsyncWindowContext,
) -> Result<git_ui_core::commit_window::CommitWindowOutcome> {
    let receiver = cx
        .update(|window, cx| git_ui_core::commit_window::open_commit_window(folder, window, cx))
        .context("opening the commit window failed")?;
    receiver
        .await
        .context("the commit window closed without an answer")
}

/// Reads the folder's changes again through the Agents window when the
/// commit may have changed them, and puts the focus back to where it was
/// when this panel is still on screen, else to the message field.
fn refresh_after(
    inspector: &WeakEntity<Inspector>,
    outcome: git_ui_core::commit_window::CommitWindowOutcome,
    focused: FocusHandle,
    cx: &mut gpui::AsyncWindowContext,
) -> Result<()> {
    let inspector_entity = inspector.upgrade();
    let may_have_changed = outcome.may_have_changed;
    let Some(inspector_entity) = inspector_entity else {
        log::error!("refreshing after the commit: the panel is gone");
        return Ok(());
    };
    let thread = inspector_entity.read_with(cx, |inspector, _| inspector.thread.clone());
    let panel_shown = panel_is_shown(&inspector_entity, &thread, cx);
    refresh_folders(&thread, may_have_changed, cx);
    if panel_shown {
        restore_panel(&inspector_entity, &focused, may_have_changed, cx);
    } else {
        focus_message_field(cx);
    }
    Ok(())
}

/// Whether `inspector` is still the active session's shown review panel.
fn panel_is_shown(
    inspector: &gpui::Entity<Inspector>,
    thread: &gpui::Entity<AgentThread>,
    cx: &mut gpui::AsyncWindowContext,
) -> bool {
    let handle = match cx.update(|_window, cx| agents_window_handle(cx)) {
        Ok(Some(handle)) => handle,
        Ok(None) => return false,
        Err(error) => {
            log::error!("reading the Agents window after the commit: {error:#}");
            return false;
        }
    };
    let result = cx.read_window(&handle, |agents_entity, cx| {
        let agents = agents_entity.read(cx);
        let Some(id) = agents.session_of(thread) else {
            return false;
        };
        if agents.active_session != Some(id) {
            return false;
        }
        agents
            .session(id)
            .and_then(|session| session.view.read(cx).review_panel().cloned())
            .is_some_and(|panel| panel == *inspector)
    });
    result.unwrap_or(false)
}

/// Refreshes every followed folder of `thread`'s session when the commit
/// may have changed them.
fn refresh_folders(
    thread: &gpui::Entity<AgentThread>,
    may_have_changed: bool,
    cx: &mut gpui::AsyncWindowContext,
) {
    if !may_have_changed {
        return;
    }
    let result = cx.update(|_window, cx| {
        let Some(agents) = agents_window_handle(cx) else {
            log::error!("refreshing after the commit: the Agents window is gone");
            return;
        };
        match agents.update(cx, |agents, _window, cx| {
            if let Some(id) = agents.session_of(thread) {
                agents.refresh_folders(id, crate::folder_changes::Refresh::Everything, cx);
            }
        }) {
            Ok(()) => {}
            Err(error) => log::error!("refreshing the folders after the commit: {error:#}"),
        }
    });
    if let Err(error) = result {
        log::error!("refreshing the folders after the commit: {error:#}");
    }
}

/// Re-reads the panel from disk and puts the focus back where it was, or
/// to the panel when that place is gone.
fn restore_panel(
    inspector: &gpui::Entity<Inspector>,
    focused: &FocusHandle,
    may_have_changed: bool,
    cx: &mut gpui::AsyncWindowContext,
) {
    match inspector.update_in(cx, |inspector, window, cx| {
        inspector.read_disk_again(window, cx);
        restore_focus(inspector, focused, may_have_changed, window, cx);
    }) {
        Ok(()) => {}
        Err(error) => {
            log::error!("restoring the panel after the commit: {error:#}");
            focus_message_field(cx);
        }
    }
}

/// Puts the keyboard in the message field: the active session's composer,
/// or the start page's editor when no session is on screen (the start-page
/// editor is not painted while a session is shown).
fn focus_message_field(cx: &mut gpui::AsyncWindowContext) {
    let result = cx.update(|_window, cx| {
        let Some(agents) = agents_window_handle(cx) else {
            return;
        };
        match agents.update(cx, |agents, window, cx| {
            let handle = match agents.active_session() {
                Some(session) => session.view.focus_handle(cx),
                None => agents.prompt_editor.focus_handle(cx),
            };
            window.focus(&handle, cx);
        }) {
            Ok(()) => {}
            Err(error) => log::error!("focusing the message field after the commit: {error:#}"),
        }
    });
    if let Err(error) = result {
        log::error!("focusing the message field after the commit: {error:#}");
    }
}

/// Puts the focus back to `focused` when it is still in the panel, or to
/// the panel itself when it is gone, as with a diff that the commit just
/// emptied.
fn restore_focus(
    inspector: &Inspector,
    focused: &FocusHandle,
    may_have_changed: bool,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let panel_focus = inspector.focus_handle(cx);
    let in_panel = panel_focus.contains(focused, window);
    let editor_gone = may_have_changed && focused_in_shown_editor(inspector, focused, cx);
    if in_panel && !editor_gone {
        window.focus(focused, cx);
    } else {
        window.focus(&panel_focus, cx);
    }
}

/// Whether `focused` is the focus of the diff currently shown.
fn focused_in_shown_editor(inspector: &Inspector, focused: &FocusHandle, cx: &gpui::App) -> bool {
    let Some(editor) = inspector.shown_editor(cx) else {
        return false;
    };
    let editor = editor.read(cx);
    let rhs = editor.rhs_editor().focus_handle(cx);
    if *focused == rhs {
        return true;
    }
    editor
        .lhs_editor()
        .as_ref()
        .is_some_and(|lhs| *focused == lhs.focus_handle(cx))
}

impl PanelToolbar {
    /// The Commit… button for `request`.
    pub(super) fn commit_button(
        &self,
        request: CommitRequest,
        cx: &mut Context<Inspector>,
    ) -> AnyElement {
        let (commit_state, warn) = CommitButton::open_state(&request);
        let disabled = commit_state != CommitState::Ready;
        let tooltip = CommitButton::tooltip(commit_state, warn);
        // The activation is the button's own click only: Enter/Space on the
        // focused button synthesizes that click on key-up, so there is no
        // wrapper Confirm listener (it would start the flow twice).
        // With an explicit tracked handle GPUI never applies the button's
        // own tab_stop(!disabled), so set the clone's tab stop from the
        // state here: only Ready is reachable by Tab.
        let focus_handle = self.commit.focus_handle().tab_stop(!disabled);
        named(
            "inspector-commit",
            h_flex().flex_none().child(
                Button::new("inspector-commit", "Commit…")
                    .style(ButtonStyle::Secondary)
                    .disabled(disabled)
                    .track_focus(&focus_handle)
                    .tab_index(0isize)
                    .tooltip(Tooltip::text(tooltip))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        open_commit(this, window, cx);
                    })),
            ),
        )
        .into_any_element()
    }
}

/// Opens the commit window for the folder the session works in now through
/// the toolbar's button, remembering where the focus was.
fn open_commit(inspector: &mut Inspector, window: &mut Window, cx: &mut Context<Inspector>) {
    let focused = window
        .focused(cx)
        .unwrap_or_else(|| inspector.toolbar.commit.focus_handle());
    let weak = cx.weak_entity();
    inspector.toolbar.commit.start(focused, weak, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_says_why_it_is_disabled() {
        let request = CommitRequest {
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
        let request = CommitRequest {
            counts: 0,
            working: false,
            state: ChangesState::Failed("boom".into()),
        };
        assert_eq!(
            CommitButton::open_state(&request),
            (CommitState::Failed, false)
        );
        assert!(CommitButton::tooltip(CommitState::Failed, false).contains("could not be read"));
    }
}

#[cfg(test)]
pub(crate) fn commit_button_focus(inspector: &Inspector) -> FocusHandle {
    inspector.toolbar.commit.focus_handle()
}

#[cfg(test)]
pub(crate) fn diff_focus(inspector: &Inspector, cx: &gpui::App) -> FocusHandle {
    let editor = inspector.shown_editor(cx).expect("the diff is shown");
    editor.read(cx).rhs_editor().read(cx).focus_handle(cx)
}
