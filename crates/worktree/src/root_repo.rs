//! Finding the repository a worktree root belongs to.

use std::{path::Path, sync::Arc};

use anyhow::Context as _;
use fs::Fs;
use git::DOT_GIT;

use crate::git_dir_spelling::discover_git_paths;

pub(crate) fn parse_gitfile(content: &str) -> anyhow::Result<&Path> {
    let path = content
        .strip_prefix("gitdir:")
        .with_context(|| format!("parsing gitfile content {content:?}"))?;
    Ok(Path::new(path.trim()))
}

pub(crate) fn resolve_gitfile_path(
    dot_git_abs_path: &Path,
    gitfile_path: &Path,
) -> std::path::PathBuf {
    if gitfile_path.is_absolute() {
        gitfile_path.into()
    } else {
        dot_git_abs_path
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .join(gitfile_path)
    }
}

pub(crate) fn resolve_commondir_path(
    repository_dir_abs_path: &Path,
    commondir_path: &str,
) -> std::path::PathBuf {
    let commondir_path = Path::new(commondir_path.trim());
    if commondir_path.is_absolute() {
        commondir_path.into()
    } else {
        repository_dir_abs_path.join(commondir_path)
    }
}

pub async fn discover_root_repo_common_dir(root_abs_path: &Path, fs: &dyn Fs) -> Option<Arc<Path>> {
    discover_root_repo_metadata(root_abs_path, fs)
        .await
        .map(|(common_dir, _)| common_dir)
}

pub async fn discover_root_repo_metadata(
    root_abs_path: &Path,
    fs: &dyn Fs,
) -> Option<(Arc<Path>, bool)> {
    let root_dot_git = root_abs_path.join(DOT_GIT);
    if !fs.metadata(&root_dot_git).await.is_ok_and(|m| m.is_some()) {
        return None;
    }
    let dot_git_path: Arc<Path> = root_dot_git.into();
    let (repository_dir, common_dir) = discover_git_paths(&dot_git_path, fs).await;
    let is_linked_worktree = repository_dir != common_dir;
    Some((common_dir, is_linked_worktree))
}
