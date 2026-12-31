//! Whether a detached panel has nothing running.

use super::*;

impl GitPanel {
    /// Ends a buffer load that never lands, keeping the stand-in buffer the
    /// panel already shows, so a dialog waiting on it cannot wait forever.
    pub(crate) fn finish_loading_for_detached(&mut self, cx: &mut Context<Self>) {
        if !self.is_loading_commit_message() {
            return;
        }
        if let Some(repository) = self.active_repository.clone() {
            let work_directory = repository
                .read(cx)
                .work_directory_abs_path
                .to_string_lossy()
                .into_owned();
            self.keep_loading_commit_buffer(&repository, &work_directory, cx);
        }
    }
    pub(crate) fn is_detached_idle(&self) -> bool {
        // Only the detached panel of another window's dialog is held by its holder,
        // and only while a commit or push it started still runs.
        self.detached_repository.is_some()
            && self.commit_and_push_task.is_none()
            && self.pending_commit.is_none()
            && self.pending_remote_operation.is_none()
    }
}
