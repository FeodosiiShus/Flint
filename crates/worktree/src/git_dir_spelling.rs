use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use fs::Fs;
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

/// The spelling of a Git directory from a file event that the repositories are known by. A Git
/// directory that a gitfile points to is known by its real path, so that spelling is kept.
pub(crate) fn git_dir_as_known<'a>(
    repositories: impl Iterator<Item = &'a LocalRepositoryEntry>,
    reported: PathBuf,
    spelled: Option<PathBuf>,
) -> PathBuf {
    let Some(spelled) = spelled else {
        return reported;
    };
    for repository in repositories {
        let known = [
            &repository.dot_git_abs_path,
            &repository.common_dir_abs_path,
            &repository.repository_dir_abs_path,
        ];
        if known.iter().any(|path| path.as_ref() == reported) {
            return reported;
        }
    }
    spelled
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
