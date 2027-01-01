//! The Commit… button of the Changes panel: opens the commit window for the
//! folder the session works in now, over the Agents window.

use std::path::PathBuf;

use futures::channel::oneshot;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, PromptLevel, Render, SharedString,
    Subscription, Task, Window,
};
use menu::Confirm;
use ui::{Button, ButtonStyle, Disableable as _, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::{
    thread::{AgentThread, ChangesState},
    thread_view::named,
};

const WORKING_PROMPT: &str = "The agent is still working. Files may still change.";

fn tooltip_for(state: &ChangesState, has_uncommitted: bool, is_working: bool) -> SharedString {
    match state {
        ChangesState::NoRepository => SharedString::new_static("No Git repository"),
        ChangesState::Reading => SharedString::new_static("Reading the changes…"),
        ChangesState::Failed(_) => SharedString::new_static("Git could not read the changes"),
        ChangesState::Read if !has_uncommitted => SharedString::new_static("Nothing to commit"),
        ChangesState::Read if is_working => SharedString::from(WORKING_PROMPT.to_string()),
        ChangesState::Read => SharedString::new_static("Commit…"),
    }
}

/// What a click on Commit… needs: the session, the panel to refresh after
/// the commit window closes, and the focus to give back.
pub(super) struct CommitButton {
    thread: Entity<AgentThread>,
    focus_handle: FocusHandle,
    _open: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl CommitButton {
    pub(super) fn new(thread: Entity<AgentThread>, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle().tab_index(0).tab_stop(true);
        let subscriptions = vec![cx.observe(&thread, |_, _, cx| cx.notify())];
        Self {
            thread,
            focus_handle,
            _open: None,
            _subscriptions: subscriptions,
        }
    }

    fn snapshot(&self, cx: &App) -> (PathBuf, bool, bool) {
        let thread = self.thread.read(cx);
        let has_uncommitted = thread.uncommitted_change_count() > 0;
        let enabled = matches!(thread.changes_state(), ChangesState::Read) && has_uncommitted;
        (
            thread.working_directory().to_path_buf(),
            enabled,
            thread.status.is_running(),
        )
    }

    fn activate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (directory, enabled, is_working) = self.snapshot(cx);
        if !enabled {
            return;
        }
        let previous_focus = window.focused(cx);
        if !is_working {
            self.open_now(directory, previous_focus, window, cx);
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            WORKING_PROMPT,
            Some("Commit anyway? Files may still change."),
            &["Commit anyway", "Cancel"],
            cx,
        );
        self._open = Some(cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(0) {
                this.update_in(cx, |this, window, cx| {
                    restore_focus(&this.focus_handle, previous_focus, window, cx);
                    cx.notify();
                })
                .log_err();
                return;
            }
            this.update_in(cx, |this, window, cx| {
                this.open_now(directory, previous_focus, window, cx);
            })
            .log_err();
        }));
    }

    fn open_now(
        &mut self,
        directory: PathBuf,
        previous_focus: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let outcome = git_ui_core::commit_window::open_commit_window(directory, window, cx);
        self._open = Some(cx.spawn_in(window, async move |this, cx| {
            let result = outcome.await;
            this.update_in(cx, |this, window, cx| {
                this.on_closed(result, previous_focus, window, cx);
            })
            .log_err();
        }));
    }

    fn on_closed(
        &mut self,
        result: Result<git_ui_core::commit_window::CommitWindowOutcome, oneshot::Canceled>,
        previous_focus: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(outcome) if outcome.may_have_changed => {
                self.thread
                    .update(cx, |thread, cx| thread.note_commit_window_closed(cx));
            }
            Ok(_) => {}
            Err(error) => log::warn!("the commit window closed without answering: {error}"),
        }
        window.activate_window();
        restore_focus(&self.focus_handle, previous_focus, window, cx);
        cx.notify();
    }
}

fn restore_focus(
    fallback: &FocusHandle,
    previous: Option<FocusHandle>,
    window: &mut Window,
    cx: &mut App,
) {
    let handle = previous.unwrap_or_else(|| fallback.clone());
    window.focus(&handle, cx);
}

impl Focusable for CommitButton {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for CommitButton {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (state, has_uncommitted, is_working) = {
            let thread = self.thread.read(cx);
            (
                thread.changes_state().clone(),
                thread.uncommitted_change_count() > 0,
                thread.status.is_running(),
            )
        };
        let enabled = matches!(state, ChangesState::Read) && has_uncommitted;
        let tooltip = tooltip_for(&state, has_uncommitted, is_working);
        let weak = cx.weak_entity();
        let button = Button::new("inspector-commit", "Commit…")
            .style(ButtonStyle::Secondary)
            .disabled(!enabled)
            .track_focus(&self.focus_handle)
            .tab_index(0isize)
            .tooltip(Tooltip::text(tooltip))
            .on_click(move |_, window, cx| {
                window.defer(cx, {
                    let weak = weak.clone();
                    move |window, cx| {
                        weak.update(cx, |this, cx| this.activate(window, cx))
                            .log_err();
                    }
                });
            });
        named(
            "inspector-commit",
            div()
                .flex_none()
                .track_focus(&self.focus_handle)
                .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                    cx.stop_propagation();
                    this.activate(window, cx);
                }))
                .child(button),
        )
    }
}
