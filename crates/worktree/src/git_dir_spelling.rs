use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Context as _;
use fs::{Fs, Watcher};
use util::ResultExt as _;

use crate::{LocalRepositoryEntry, parse_gitfile, resolve_commondir_path, resolve_gitfile_path};

/// How a path under the real path of the root reads through the path the root was opened with.
///
/// macOS reports file events under the real path of a folder, also when it is watched through a
/// symlink, while the repositories of such a worktree are known by their paths through the link.
pub(crate) fn through_root(path: &Path, root: &Path, canonical_root: &Path) -> Option<PathBuf> {
    if path.starts_with(root) {
        return None;
    }
    let suffix = path.strip_prefix(canonical_root).ok()?;
    Some(root.components().chain(suffix.components()).collect())
}

/// The spellings of a Git directory from a file event that the repositories are known by. A Git
/// directory that a gitfile points to is known by its real path, and the repository that holds it
/// may be known by its path through a link.
pub(crate) fn git_dirs_as_known<'a>(
    repositories: impl Iterator<Item = &'a LocalRepositoryEntry>,
    reported: PathBuf,
    spelled: Option<PathBuf>,
) -> Vec<PathBuf> {
    let Some(spelled) = spelled else {
        return vec![reported];
    };
    let (mut reported_is_known, mut spelled_is_known) = (false, false);
    for git_dir in repositories.flat_map(|repository| repository.git_dirs()) {
        reported_is_known |= git_dir.as_ref() == reported;
        spelled_is_known |= git_dir.as_ref() == spelled;
    }
    if !reported_is_known {
        vec![spelled]
    } else if spelled_is_known {
        vec![spelled, reported]
    } else {
        vec![reported]
    }
}

pub(crate) fn add_missing(git_dirs: &mut Vec<PathBuf>, added: &[PathBuf]) {
    for git_dir in added {
        if !git_dirs.contains(git_dir) {
            git_dirs.push(git_dir.clone());
        }
    }
}

/// Watches the directory that a `.git` symlink leads to and returns its real path. macOS does not
/// follow a link below a watched folder, and reports changes under the real path only.
pub(crate) async fn watch_linked_git_dir(
    dot_git_abs_path: &Path,
    fs: &dyn Fs,
    watcher: &dyn Watcher,
) -> Option<Arc<Path>> {
    let metadata = fs.metadata(dot_git_abs_path).await.log_err().flatten()?;
    if !metadata.is_symlink || !metadata.is_dir {
        return None;
    }
    let real_path: Arc<Path> = fs.canonicalize(dot_git_abs_path).await.log_err()?.into();
    watcher
        .add(&real_path)
        .context("failed to add the linked git directory to watcher")
        .log_err();
    Some(real_path)
}

pub(crate) async fn discover_git_paths(
    dot_git_abs_path: &Arc<Path>,
    fs: &dyn Fs,
) -> (Arc<Path>, Arc<Path>) {
    let mut repository_dir_abs_path = dot_git_abs_path.clone();
    let mut common_dir_abs_path = dot_git_abs_path.clone();

    if let Some(path) = fs
        .load(dot_git_abs_path)
        .await
        .ok()
        .as_ref()
        .and_then(|contents| parse_gitfile(contents).log_err())
    {
        let path = resolve_gitfile_path(dot_git_abs_path, path);
        if let Some(path) = fs.canonicalize(&path).await.log_err() {
            repository_dir_abs_path = Path::new(&path).into();
            common_dir_abs_path = repository_dir_abs_path.clone();

            if let Some(commondir_contents) = fs.load(&path.join("commondir")).await.ok()
                && let Some(commondir_path) = fs
                    .canonicalize(&resolve_commondir_path(&path, &commondir_contents))
                    .await
                    .log_err()
            {
                common_dir_abs_path = commondir_path.as_path().into();
            }
        }
    };
    (repository_dir_abs_path, common_dir_abs_path)
}
