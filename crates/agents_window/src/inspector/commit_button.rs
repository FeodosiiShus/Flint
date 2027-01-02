use std::time::Duration;

use anyhow::anyhow;
use workspace::notifications::DetachAndPromptErr as _;

use crate::{
    AgentsWindow,
    thread::{AgentThread, ChangesState, changed_files::commit_target},
};

use super::*;

pub(super) const COMMIT_CHANGES_SELECTOR: &str = "inspector-commit-changes";

const COMMIT_LABEL: &str = "Commit…";
const COMMIT_ENABLED_TOOLTIP: &str = "Commit the uncommitted changes";
const NO_CHANGES_TOOLTIP: &str = "No changes to commit";
const NO_REPOSITORY_TOOLTIP: &str = "This folder is not in a Git repository.";
const READING_TOOLTIP: &str = "Reading the changes…";

pub(super) struct CommitButton;

impl CommitButton {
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

    pub(super) fn render(&self, thread: &Entity<AgentThread>, cx: &App) -> AnyElement {
        let blocker = Self::blocker(thread.read(cx));
        let tooltip = blocker
            .clone()
            .unwrap_or_else(|| SharedString::new_static(COMMIT_ENABLED_TOOLTIP));
        let disabled = blocker.is_some();
        let clicked_thread = thread.clone();
        named(
            COMMIT_CHANGES_SELECTOR,
            Button::new(COMMIT_CHANGES_SELECTOR, COMMIT_LABEL)
                .style(ButtonStyle::Secondary)
                .disabled(disabled)
                .tooltip(Tooltip::text(tooltip))
                .on_click(move |_, window, cx| {
                    open_commit_window(clicked_thread.clone(), window, cx);
                }),
        )
        .into_any_element()
    }
}

fn open_commit_window(thread: Entity<AgentThread>, window: &mut Window, cx: &mut App) {
    let folder = thread.read(cx).working_directory().to_path_buf();
    let message = format!("Could not open the commit window for {}", folder.display());
    let agents_window = window.window_handle().downcast::<AgentsWindow>();
    let outcome = git_ui_core::commit_window::open_commit_window(folder, window, cx);
    cx.spawn(async move |cx| -> anyhow::Result<()> {
        let outcome = outcome
            .await
            .map_err(|_| anyhow!("the commit window closed before it opened"))?;
        let Some(agents_window) = agents_window else {
            return Ok(());
        };
        cx.update(|cx| {
            agents_window
                .update(cx, |this, window, cx| {
                    if outcome.may_have_changed
                        && let Some(id) = this.session_of(&thread)
                    {
                        this.read_checkout(id, Duration::ZERO, cx);
                    }
                    if outcome.closed {
                        window.activate_window();
                        cx.activate(true);
                    }
                })
                .log_err();
        });
        Ok(())
    })
    .detach_and_prompt_err(&message, window, cx, |_, _, _| None);
}
