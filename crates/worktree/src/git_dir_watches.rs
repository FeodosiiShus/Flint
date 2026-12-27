//! The folders of a Git directory that are watched.

use super::*;

/// Where git keeps the `HEAD` of each linked worktree.
const WORKTREES_DIR: &str = "worktrees";

/// Watches the directories inside a git directory that git writes ref updates to.
///
/// On Linux and FreeBSD the native file watcher is non-recursive, so a watch on the git
/// directory itself does not report changes to files nested below it, such as the loose
/// refs that git updates on commit, fetch, and branch operations. Watch the `refs` tree
/// (its directories are watched individually because branch names may contain slashes)
/// and, for repositories using the reftable backend, the `reftable` directory. The
/// `worktrees` tree tells which other worktrees there are and what they have checked out. On
/// platforms with recursive watchers these calls are deduplicated against the existing
/// recursive registration, making them effectively free.
pub async fn watch_git_dir_subdirectories(
    git_dir_abs_path: &Path,
    fs: &dyn Fs,
    watcher: &dyn Watcher,
) {
    let reftable_dir_abs_path = git_dir_abs_path.join(REFTABLE_DIR);
    if fs.is_dir(&reftable_dir_abs_path).await {
        watcher
            .add(&reftable_dir_abs_path)
            .context("failed to add reftable directory to watcher")
            .log_err();
    }

    for tree in [REFS_DIR, WORKTREES_DIR] {
        watch_dir_tree(git_dir_abs_path.join(tree), fs, watcher).await;
    }
}

/// Whether directories that appear at this path of a git directory need watches of their own.
pub fn is_in_watched_tree(path_in_git_dir: &Path) -> bool {
    path_in_git_dir.components().any(|component| {
        [REFS_DIR, WORKTREES_DIR]
            .into_iter()
            .any(|tree| component.as_os_str() == OsStr::new(tree))
    })
}

/// Watches a directory and all of its descendant directories.
///
/// Each directory is watched before its children are enumerated, so that a child
/// created concurrently is either seen by the enumeration or reported by the watch.
pub async fn watch_dir_tree(root_abs_path: PathBuf, fs: &dyn Fs, watcher: &dyn Watcher) {
    let mut dirs_to_watch = vec![root_abs_path];
    while let Some(dir_abs_path) = dirs_to_watch.pop() {
        if !fs.is_dir(&dir_abs_path).await {
            continue;
        }
        watcher
            .add(&dir_abs_path)
            .with_context(|| format!("failed to watch directory {dir_abs_path:?}"))
            .log_err();
        let Some(mut children) = fs.read_dir(&dir_abs_path).await.log_err() else {
            continue;
        };
        while let Some(child_abs_path) = children.next().await {
            let Some(child_abs_path) = child_abs_path.log_err() else {
                continue;
            };
            if fs.is_dir(&child_abs_path).await {
                dirs_to_watch.push(child_abs_path);
            }
        }
    }
}
