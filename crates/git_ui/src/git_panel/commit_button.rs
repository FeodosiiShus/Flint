use super::*;

/// Whether the commit button is enabled, and what it says.
pub(crate) struct CommitButton;

impl CommitButton {
    pub(crate) fn configure_commit_button(
        &self,
        panel: &GitPanel,
        cx: &mut Context<GitPanel>,
    ) -> (bool, &'static str) {
        self.configure_commit_button_for_index(panel, false, cx)
    }

    pub(crate) fn configure_commit_button_for_index(
        &self,
        panel: &GitPanel,
        allow_empty_index: bool,
        cx: &mut Context<GitPanel>,
    ) -> (bool, &'static str) {
        if panel.changes.has_unstaged_conflicts() {
            (false, "You must resolve conflicts before committing")
        } else if !allow_empty_index && self.nothing_to_commit(panel, cx) {
            (false, "No changes to commit")
        } else if let Some(reason) = self.late_block_reason(panel, cx) {
            (false, reason)
        } else {
            (true, self.commit_button_title(panel))
        }
    }

    fn late_block_reason(
        &self,
        panel: &GitPanel,
        cx: &mut Context<GitPanel>,
    ) -> Option<&'static str> {
        if panel.pending.commit_running() {
            Some("Commit in progress")
        } else if panel.active_repository.is_some() && panel.commit_message.is_loading() {
            Some("Loading the commit message")
        } else if !CommitTextSuggester.has_commit_message(panel, cx) {
            Some("No commit message")
        } else if panel.project.read(cx).is_read_only(cx) {
            Some("You do not have write access to this project")
        } else {
            None
        }
    }

    fn nothing_to_commit(&self, panel: &GitPanel, cx: &App) -> bool {
        !panel.changes.has_staged_changes()
            && !panel.changes.has_tracked_changes()
            && !panel.commit_toggles.amend_pending()
            && !self.has_merge_to_conclude(panel, cx)
    }

    pub(crate) fn commit_button_title(&self, panel: &GitPanel) -> &'static str {
        if panel.commit_toggles.amend_pending() {
            if panel.changes.has_staged_changes() {
                "Amend"
            } else if panel.changes.has_tracked_changes() {
                "Amend Tracked"
            } else {
                "Amend"
            }
        } else if panel.changes.has_staged_changes() {
            "Commit"
        } else {
            "Commit Tracked"
        }
    }

    pub(crate) fn has_merge_to_conclude(&self, panel: &GitPanel, cx: &App) -> bool {
        panel
            .active_repository
            .as_ref()
            .is_some_and(|repository| repository.read(cx).merge.message.is_some())
    }
}
