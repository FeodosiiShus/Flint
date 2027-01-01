use anyhow::Result;
use futures::channel::oneshot;
use git::{
    repository::RepoPath,
    status::{FileStatus, StatusCode},
};
use util::rel_path::RelPath;

use super::{LocalRepositoryState, Repository, RepositoryState};

/// A file the continue would commit differs from the index: it is staged
/// (index differs from HEAD) and edited again in the worktree. An unstaged
/// change to a file that was never staged is left alone by the commit, so
/// it does not count.
fn has_unstaged(status: FileStatus) -> bool {
    matches!(status, FileStatus::Tracked(t)
        if t.index_status != StatusCode::Unmodified
            && t.worktree_status != StatusCode::Unmodified)
}

impl Repository {
    /// Asks git itself instead of the cached status, so a file saved just
    /// before the call is seen even if no rescan has caught up yet.
    pub fn has_unstaged_changes(&mut self) -> oneshot::Receiver<Result<bool>> {
        let this = self.this.clone();
        self.send_job(
            "has_unstaged_changes",
            None,
            move |state, mut cx| async move {
                match state {
                    RepositoryState::Local(LocalRepositoryState { backend, .. }) => {
                        let status = backend
                            .status(&[RepoPath::from_rel_path(RelPath::empty())])
                            .await?;
                        Ok(status
                            .entries
                            .iter()
                            .any(|(_, status)| has_unstaged(*status)))
                    }
                    RepositoryState::Remote(_) => this.update(&mut cx, |repository, _| {
                        repository
                            .cached_status()
                            .any(|entry| has_unstaged(entry.status))
                    }),
                }
            },
        )
    }
}
