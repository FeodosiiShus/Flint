use std::{path::Path, sync::Arc};

use anyhow::Result;
use fs::Fs;
use git::repository::{Branch, GitRepository};
use gpui::{AppContext as _, AsyncApp, SharedString};
use util::ResultExt as _;

use super::{WorktreeEntry, repository_for_folder};

pub async fn list_worktrees(repository: &dyn GitRepository) -> Result<Vec<WorktreeEntry>> {
    let worktrees = repository.worktrees().await?;
    Ok(worktrees
        .into_iter()
        .filter(|worktree| !worktree.is_bare)
        .map(|worktree| WorktreeEntry {
            branch: worktree.branch_name().map(ToOwned::to_owned),
            path: worktree.path,
            sha: worktree.sha,
            is_main: worktree.is_main,
        })
        .collect())
}

pub async fn list_present_worktrees(
    fs: &dyn Fs,
    repository: &dyn GitRepository,
) -> Result<Vec<WorktreeEntry>> {
    let mut present = Vec::new();
    for worktree in list_worktrees(repository).await? {
        if fs.is_dir(&worktree.path).await {
            present.push(worktree);
        }
    }
    Ok(present)
}

pub struct RepositoryCheckouts {
    pub branches: Vec<Branch>,
    pub branches_error: Option<SharedString>,
    pub worktrees: Vec<WorktreeEntry>,
    pub missing_worktrees: Vec<WorktreeEntry>,
}

pub async fn load_checkouts(fs: &dyn Fs, repository: &dyn GitRepository) -> RepositoryCheckouts {
    let (branches, branches_error) = match repository.branches().await {
        Ok(scan) => (scan.branches, scan.error),
        Err(error) => (Vec::new(), Some(format!("{error:#}").into())),
    };
    let mut worktrees = Vec::new();
    let mut missing_worktrees = Vec::new();
    for worktree in list_worktrees(repository)
        .await
        .log_err()
        .unwrap_or_default()
    {
        if fs.is_dir(&worktree.path).await {
            worktrees.push(worktree);
        } else {
            missing_worktrees.push(worktree);
        }
    }
    RepositoryCheckouts {
        branches,
        branches_error,
        worktrees,
        missing_worktrees,
    }
}

/// The branch checked out in `folder`. A folder outside git, or a repository
/// git cannot read, still starts a session; it just shows no branch.
pub async fn local_branch(
    fs: &Arc<dyn Fs>,
    folder: &Path,
    git_binary: Option<&Path>,
    cx: &AsyncApp,
) -> Option<SharedString> {
    let fs = fs.clone();
    let folder = folder.to_path_buf();
    let git_binary = git_binary.map(Path::to_path_buf);
    cx.background_spawn(async move {
        checked_out_branch(fs.as_ref(), &folder, git_binary.as_deref())
            .await
            .log_err()?
            .flatten()
    })
    .await
}

/// `None` when `folder` is in no checkout, `Some(None)` when its head is detached.
async fn checked_out_branch(
    fs: &dyn Fs,
    folder: &Path,
    git_binary: Option<&Path>,
) -> anyhow::Result<Option<Option<SharedString>>> {
    let Some(repository) = repository_for_folder(fs, folder, git_binary).await? else {
        return Ok(None);
    };
    let work_directory = fs.canonicalize(&repository.work_directory).await?;
    Ok(list_worktrees(repository.repository.as_ref())
        .await?
        .into_iter()
        .find(|worktree| {
            worktree.path == work_directory || worktree.path == repository.work_directory
        })
        .map(|worktree| worktree.branch.map(Into::into)))
}
