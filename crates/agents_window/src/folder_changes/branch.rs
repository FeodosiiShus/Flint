use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::Result;

use fs::Fs;
use git::{
    repository::GitRepository,
    status::{DiffTreeType, FileStatus, StatusCode, TreeDiff, TreeDiffStatus},
};
use git_ui_core::worktree_dialog::{NewWorktreeRequest, WorktreeBranch};
use gpui::SharedString;
use project::git_store::RepositorySnapshot;
use util::ResultExt as _;

use super::{FileSource, ScannedFile, renamed};
use crate::worktree::FolderRepository;

const BASE_FILE: &str = "flint-base";

#[derive(Default)]
pub(super) struct BranchScan {
    pub(super) files: Vec<ScannedFile>,
    pub(super) commits: usize,
    pub(super) base: Option<SharedString>,
}

pub(super) async fn read(
    snapshot: &RepositorySnapshot,
    backend: &dyn GitRepository,
    fs: &dyn Fs,
    cache: &parking_lot::Mutex<renamed::RenameCache>,
) -> BranchScan {
    let base = match stored_base_ref(snapshot, fs).await {
        Some(base_ref) => merge_base_with(backend, &base_ref).await,
        None => None,
    };
    let base = match base {
        Some(base) => Some(base),
        None => match default_branch_ref(backend).await {
            Some(base_ref) => merge_base_with(backend, &base_ref).await,
            None => None,
        },
    };
    let Some(base) = base else {
        return BranchScan::default();
    };
    let commits = if snapshot
        .head_commit
        .as_ref()
        .is_some_and(|commit| commit.sha == base)
    {
        0
    } else {
        commit_count(backend, &base).await
    };
    if commits == 0 {
        return BranchScan {
            files: Vec::new(),
            commits,
            base: Some(SharedString::from(base)),
        };
    }
    let tree = match backend
        .diff_tree(DiffTreeType::MergeBaseWithWorktree {
            base: SharedString::from(base.clone()),
        })
        .await
    {
        Ok(tree) => tree,
        Err(error) => {
            log::warn!("reading the branch diff: {error:#}");
            return BranchScan {
                files: Vec::new(),
                commits: 0,
                base: Some(SharedString::from(base)),
            };
        }
    };
    let mut files = changed_files(snapshot, backend, fs, &tree, &base).await;
    renamed::pair_renamed_files(&mut files, &base, backend, fs, cache).await;
    BranchScan {
        files,
        commits,
        base: Some(SharedString::from(base)),
    }
}

pub(crate) async fn remember_base(
    fs: &dyn Fs,
    repository: &FolderRepository,
    worktree: &Path,
    request: &NewWorktreeRequest,
) {
    let base = match &request.branch {
        WorktreeBranch::New { base_ref, .. } => base_ref.clone(),
        WorktreeBranch::Tracking { remote } => format!("refs/remotes/{}", remote.display_name()),
        WorktreeBranch::Existing { .. } => return,
    };
    let backend = repository.repository.as_ref();
    let base = backend
        .revparse_batch(vec![format!("{base}^{{commit}}")])
        .await
        .log_err()
        .and_then(|mut revisions| revisions.pop().flatten())
        .unwrap_or(base);
    let Ok(content) = fs.load(&worktree.join(".git")).await else {
        return;
    };
    let Some(git_dir) = content.trim().strip_prefix("gitdir:").map(str::trim) else {
        return;
    };
    let git_dir = worktree.join(git_dir);
    fs.write(&git_dir.join(BASE_FILE), base.as_bytes())
        .await
        .log_err();
}

async fn stored_base_ref(snapshot: &RepositorySnapshot, fs: &dyn Fs) -> Option<SharedString> {
    let path = snapshot.repository_dir_abs_path.join(BASE_FILE);
    stored_base(fs.load(&path).await).log_err().flatten()
}

fn stored_base(result: Result<String>) -> Result<Option<SharedString>> {
    let base = match result {
        Ok(base) => base,
        Err(error) if is_not_found(&error) => return Ok(None),
        Err(error) => return Err(error),
    };
    let base = base.trim();
    Ok((!base.is_empty()).then(|| SharedString::from(base.to_string())))
}

fn is_not_found(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

async fn default_branch_ref(backend: &dyn GitRepository) -> Option<SharedString> {
    match backend.default_branch(true).await.log_err().flatten() {
        Some(branch) => Some(branch),
        None => backend.default_branch(false).await.log_err().flatten(),
    }
}

async fn merge_base_with(backend: &dyn GitRepository, base_ref: &str) -> Option<String> {
    backend
        .merge_base(base_ref.to_string(), "HEAD".to_string())
        .await
        .log_err()
        .flatten()
}

async fn commit_count(backend: &dyn GitRepository, base: &str) -> usize {
    backend
        .commit_count(base.to_string(), "HEAD".to_string())
        .await
        .log_err()
        .unwrap_or(0)
}

async fn changed_files(
    snapshot: &RepositorySnapshot,
    backend: &dyn GitRepository,
    fs: &dyn Fs,
    tree: &TreeDiff,
    base: &str,
) -> Vec<ScannedFile> {
    let mut statuses = HashMap::new();
    for entry in snapshot.status() {
        statuses.insert(entry.repo_path.clone(), entry.status);
    }
    let untracked = statuses
        .iter()
        .filter(|(_, status)| status.is_untracked())
        .map(|(path, _)| path.clone())
        .collect::<Vec<_>>();
    let mut old_contents = if untracked.is_empty() {
        Vec::new()
    } else {
        let revisions = untracked
            .iter()
            .map(|path| format!("{base}:{}", path.as_unix_str()))
            .collect::<Vec<_>>();
        backend
            .load_revisions_filtered(revisions)
            .await
            .log_err()
            .unwrap_or_default()
    };
    old_contents.resize(untracked.len(), None);
    let old_by_path = untracked
        .into_iter()
        .zip(old_contents)
        .collect::<HashMap<_, _>>();
    let mut paths = HashSet::new();
    paths.extend(tree.entries.keys().cloned());
    paths.extend(
        statuses
            .iter()
            .filter(|(_, status)| status.is_untracked())
            .map(|(path, _)| path.clone()),
    );
    let mut paths = paths.into_iter().collect::<Vec<_>>();
    paths.sort();
    let head = Some(SharedString::from(base.to_string()));
    let mut files = Vec::new();
    for repo_path in paths {
        let committed = tree.entries.get(&repo_path);
        let old_base = old_by_path.get(&repo_path).and_then(|old| old.as_deref());
        let path = snapshot.repo_path_to_abs_path(&repo_path);
        let metadata = fs.metadata(&path).await.log_err().flatten();
        let is_folder = metadata.is_some_and(|metadata| metadata.is_dir && !metadata.is_symlink);
        let base_exists = match committed {
            Some(TreeDiffStatus::Added) => false,
            Some(TreeDiffStatus::Modified { .. } | TreeDiffStatus::Deleted { .. }) => true,
            None => old_base.is_some(),
        };
        if !base_exists && metadata.is_none() {
            continue;
        }
        if committed.is_none()
            && let Some(old) = old_base
        {
            let unchanged = fs.load_bytes(&path).await.ok().as_deref() == Some(old);
            if unchanged {
                continue;
            }
        }
        let status = if !base_exists {
            FileStatus::Untracked
        } else if metadata.is_none() {
            FileStatus::worktree(StatusCode::Deleted)
        } else {
            FileStatus::worktree(StatusCode::Modified)
        };
        files.push(ScannedFile {
            path,
            repo_path,
            source: FileSource {
                status,
                stat: None,
                head: head.clone(),
                on_disk: metadata.map(|metadata| (metadata.mtime, metadata.len)),
                renamed_from: None,
            },
            is_symlink: metadata.is_some_and(|metadata| metadata.is_symlink),
            is_folder,
            old_repo_path: None,
        });
    }
    files
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn a_missing_base_file_is_no_base_and_no_error() {
        let missing = stored_base(Err(anyhow::Error::new(io::Error::from(
            io::ErrorKind::NotFound,
        ))));
        assert!(matches!(missing, Ok(None)));

        let unreadable = Err::<String, anyhow::Error>(anyhow::Error::new(io::Error::from(
            io::ErrorKind::PermissionDenied,
        )));
        assert!(stored_base(unreadable).is_err());

        assert_eq!(
            stored_base(Ok(" main\n".to_string())).ok().flatten(),
            Some(SharedString::from("main"))
        );
        assert_eq!(stored_base(Ok("  ".to_string())).ok().flatten(), None);
    }
}
