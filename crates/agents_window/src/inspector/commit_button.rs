use std::time::Duration;

use super::*;
use crate::{
    AgentsWindow,
    thread::{AgentThread, ChangesState, ThreadStatus, changed_files::commit_target},
};
use commit_button_widget::open_window;

pub(super) use commit_button_widget::CommitButton;

const NO_CHANGES_TOOLTIP: &str = "No changes to commit";
const NO_REPOSITORY_TOOLTIP: &str = "This folder is not in a Git repository.";
const READING_TOOLTIP: &str = "Reading the changes…";

pub(super) fn is_working(thread: &AgentThread) -> bool {
    matches!(thread.status, ThreadStatus::Working { .. })
}

fn blocker(thread: &AgentThread) -> Option<SharedString> {
    let target = commit_target(thread);
    match &target.state {
        ChangesState::NoRepository => Some(SharedString::new_static(NO_REPOSITORY_TOOLTIP)),
        ChangesState::Reading => Some(SharedString::new_static(READING_TOOLTIP)),
        ChangesState::Failed(error) => {
            Some(format!("Git could not read the changes: {error}").into())
        }
        ChangesState::Read if !target.has_uncommitted_changes => {
            Some(SharedString::new_static(NO_CHANGES_TOOLTIP))
        }
        ChangesState::Read => None,
    }
}

pub(super) fn render(button: &CommitButton, thread: &Entity<AgentThread>, cx: &App) -> AnyElement {
    let thread_ref = thread.read(cx);
    let blocker = blocker(thread_ref);
    let working = is_working(thread_ref);
    let thread = thread.clone();
    button.render(blocker, working, move |window, cx| {
        activate_if_ready(thread.clone(), window, cx);
    })
}

fn activate_if_ready(thread: Entity<AgentThread>, window: &mut Window, cx: &mut App) {
    if blocker(thread.read(cx)).is_some() {
        return;
    }
    open_commit_window(thread, window, cx);
}

fn open_commit_window(thread: Entity<AgentThread>, window: &mut Window, cx: &mut App) {
    let folder = thread.read(cx).working_directory().to_path_buf();
    open_window::<AgentsWindow, _>(folder, window, cx, move |this, cx, outcome| {
        if outcome.may_have_changed
            && let Some(id) = this.session_of(&thread)
        {
            this.read_checkout(id, Duration::ZERO, cx);
        }
    });
}
