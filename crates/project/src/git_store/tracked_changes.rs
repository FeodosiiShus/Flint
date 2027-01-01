use anyhow::Result;
use futures::channel::oneshot;
use git::{
    repository::RepoPath,
    status::{FileStatus, StageStatus},
};
use util::rel_path::RelPath;

use super::{LocalRepositoryState, Repository, RepositoryState};

/// Whether an entry blocks a continue. A partially staged file (index
/// differs from HEAD and from the worktree) would commit its staged text
/// and leave the last edit behind, so it always blocks. A purely unstaged
/// tracked file blocks only when nothing is staged at all: then the
/// continue would find an empty pick, and git could silently skip it
/// (e.g. resolved to HEAD, then edited again). With something staged, a
/// purely unstaged unrelated file is left unstaged by the commit, as git
/// leaves it.
fn blocks_continue(status: FileStatus, any_staged: bool) -> bool {
    match status {
        FileStatus::Tracked(_) => match status.staging() {
            StageStatus::PartiallyStaged => true,
            StageStatus::Unstaged => !any_staged,
            StageStatus::Staged => false,
        },
        _ => false,
    }
}

fn any_staged(status: FileStatus) -> bool {
    status.staging().has_staged()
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
                        let staged_anywhere = status.entries.iter().any(|(_, s)| any_staged(*s));
                        Ok(status
                            .entries
                            .iter()
                            .any(|(_, status)| blocks_continue(*status, staged_anywhere)))
                    }
                    RepositoryState::Remote(_) => this.update(&mut cx, |repository, _| {
                        let entries: Vec<_> = repository.cached_status().collect();
                        let staged_anywhere = entries.iter().any(|e| any_staged(e.status));
                        entries
                            .iter()
                            .any(|entry| blocks_continue(entry.status, staged_anywhere))
                    }),
                }
            },
        )
    }
}
