//! Whether the panel's commit button can be used, and why not.

use super::*;

impl GitPanel {
    pub fn configure_commit_button(&self, cx: &mut Context<Self>) -> (bool, &'static str) {
        self.configure_commit_button_for_index(false, cx)
    }

    pub(crate) fn configure_commit_button_for_index(
        &self,
        allow_empty_index: bool,
        cx: &mut Context<Self>,
    ) -> (bool, &'static str) {
        if self.has_unstaged_conflicts() {
            (false, "You must resolve conflicts before committing")
        } else if self.commit_blocked_by_buffer_error() {
            (false, "The commit message could not be loaded")
        } else if !allow_empty_index
            && !self.has_staged_changes()
            && !self.has_tracked_changes()
            && !self.amend_pending
            && !self.has_merge_to_conclude(cx)
        {
            (false, "No changes to commit")
        } else if self.pending_commit.is_some() {
            (false, "Commit in progress")
        } else if self.is_loading_commit_message()
            || (self.detached_repository.is_some() && !self.status_read)
        {
            (false, "Loading the commit message")
        } else if !self.has_commit_message(cx) {
            (false, "No commit message")
        } else if !self.has_write_access(cx) {
            (false, "You do not have write access to this project")
        } else {
            (true, self.commit_button_title())
        }
    }

    pub fn commit_button_title(&self) -> &'static str {
        if self.amend_pending {
            if self.has_staged_changes() {
                "Amend"
            } else if self.has_tracked_changes() {
                "Amend Tracked"
            } else {
                "Amend"
            }
        } else if self.has_staged_changes() {
            "Commit"
        } else {
            "Commit Tracked"
        }
    }
}
