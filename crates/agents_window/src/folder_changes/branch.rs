use std::collections::{HashMap, HashSet};

use fs::Fs;
use git::{
    repository::GitRepository,
    status::{DiffTreeType, FileStatus, StatusCode, TreeDiff, TreeDiffStatus},
};
use gpui::SharedString;
use project::git_store::RepositorySnapshot;
use util::ResultExt as _;

use super::{FileSource, ScannedFile};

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
) -> BranchScan {
    let Some(base_ref) = base_branch_ref(snapshot, backend).await else {
        return BranchScan::default();
    };
    let base = backend
        .merge_base(base_ref.to_string(), "HEAD".to_string())
        .await
        .log_err()
        .flatten();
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
    let files = changed_files(snapshot, fs, &tree, &base).await;
    BranchScan {
        files,
        commits,
        base: Some(SharedString::from(base)),
    }
}

async fn base_branch_ref(
    snapshot: &RepositorySnapshot,
    backend: &dyn GitRepository,
) -> Option<SharedString> {
    if let Some(upstream) = snapshot
        .branch
        .as_ref()
        .and_then(|branch| branch.upstream.as_ref())
    {
        return Some(upstream.ref_name.clone());
    }
    match backend.default_branch(true).await.log_err().flatten() {
        Some(branch) => Some(branch),
        None => backend.default_branch(false).await.log_err().flatten(),
    }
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
    fs: &dyn Fs,
    tree: &TreeDiff,
    base: &str,
) -> Vec<ScannedFile> {
    let mut statuses = HashMap::new();
    for entry in snapshot.status() {
        statuses.insert(entry.repo_path.clone(), entry.status);
    }
    let mut paths = HashSet::new();
    paths.extend(tree.entries.keys().cloned());
    paths.extend(statuses.keys().cloned());
    let mut paths = paths.into_iter().collect::<Vec<_>>();
    paths.sort();
    let head = Some(SharedString::from(base.to_string()));
    let mut files = Vec::new();
    for repo_path in paths {
        let committed = tree.entries.get(&repo_path);
        let entry = statuses.get(&repo_path);
        let path = snapshot.repo_path_to_abs_path(&repo_path);
        let metadata = fs.metadata(&path).await.log_err().flatten();
        let is_folder = metadata.is_some_and(|metadata| metadata.is_dir && !metadata.is_symlink);
        let base_exists = match committed {
            Some(TreeDiffStatus::Added) => false,
            Some(TreeDiffStatus::Modified { .. } | TreeDiffStatus::Deleted { .. }) => true,
            None => entry.is_some_and(|status| !status.is_created()),
        };
        if !base_exists && metadata.is_none() {
            continue;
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
