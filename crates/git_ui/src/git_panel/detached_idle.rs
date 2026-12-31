//! Whether a detached panel has nothing running.

use super::*;

impl GitPanel {
    /// Whether the commit message buffer is still loading, for the dialog that
    /// waits for it before it opens.
    pub(crate) fn is_detached_buffer_loading(&self) -> bool {
        self.is_loading_commit_message()
    }

    pub(crate) fn is_detached_idle(&self) -> bool {
        // Only the detached panel of another window's dialog is held by its holder,
        // and only while a commit or push it started still runs.
        self.detached_repository.is_some()
            && !self.detached_work_pending
            && self.pending_commit.is_none()
            && self.pending_remote_operation.is_none()
    }
}
