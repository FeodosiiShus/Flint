//! Says what changed in the Git directory of a checkout, whoever runs Git.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    time::Duration,
};

use fs::{Fs, PathEvent, PathEventKind, Watcher};
use futures::{Stream, StreamExt as _};
use git::{REFS_DIR, REFTABLE_DIR, repository::GitRepository};
use project::git_dir_watches::{is_in_watched_tree, watch_dir_tree, watch_git_dir_subdirectories};
use util::ResultExt as _;

const WATCH_LATENCY: Duration = Duration::from_millis(100);
const MAX_WAITING_EVENTS: usize = 1024;
const HEAD: &str = "HEAD";
const INDEX: &str = "index";
const PACKED_REFS: &str = "packed-refs";
const WORKTREES_DIR: &str = "worktrees";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GitChanges {
    /// The commit or the branch that is checked out, or the index. Git writes the index for a
    /// stash, its pop, a checkout of files, a reset or a commit, and only the file of the branch
    /// for `git reset --soft` and `git update-ref`. Our own reads pass `--no-optional-locks`, so
    /// they write none of them.
    pub checkout: bool,
    /// Which branches and worktrees the repository has, and what the worktrees have checked out.
    pub refs: bool,
}

impl GitChanges {
    fn any(self) -> bool {
        self.checkout || self.refs
    }

    fn and(self, other: Self) -> Self {
        Self {
            checkout: self.checkout || other.checkout,
            refs: self.refs || other.refs,
        }
    }
}

/// The directories of a checkout, without symlinks, as the system reports events only so.
struct GitDirs {
    /// Where the checkout has its `HEAD` and index.
    own: PathBuf,
    /// Where all worktrees of the repository have their branches.
    common: PathBuf,
    /// The checked out branch, such as `refs/heads/main`.
    branch: Option<PathBuf>,
}

impl GitDirs {
    fn changes(&self, event: &PathEvent) -> GitChanges {
        if matches!(event.kind, Some(PathEventKind::Rescan)) {
            return GitChanges {
                checkout: true,
                refs: true,
            };
        }
        if event
            .path
            .extension()
            .is_some_and(|extension| extension == "lock")
        {
            return GitChanges::default();
        }
        let in_own = event.path.strip_prefix(&self.own).ok();
        let in_common = event.path.strip_prefix(&self.common).ok();
        let is_own_head = in_own == Some(Path::new(HEAD));
        let is_reftable = in_own.is_some_and(|path| path.starts_with(REFTABLE_DIR))
            || in_common.is_some_and(|path| path.starts_with(REFTABLE_DIR));
        GitChanges {
            checkout: is_own_head
                || is_reftable
                || in_own == Some(Path::new(INDEX))
                || self.branch.is_some() && in_common == self.branch.as_deref(),
            refs: is_own_head
                || is_reftable
                || in_common.is_some_and(|path| {
                    path == Path::new(HEAD)
                        || path == Path::new(PACKED_REFS)
                        || is_listed_ref(path)
                        || is_worktree_change(path, event.kind)
                }),
        }
    }
}

fn is_listed_ref(path_in_common_dir: &Path) -> bool {
    path_in_common_dir
        .strip_prefix(REFS_DIR)
        .is_ok_and(|path| path.starts_with("heads") || path.starts_with("remotes"))
}

/// Whether a linked worktree came, went or has another `HEAD`. Its index says nothing about that
/// and changes with every file that an agent stages there.
fn is_worktree_change(path_in_common_dir: &Path, kind: Option<PathEventKind>) -> bool {
    let Ok(path) = path_in_common_dir.strip_prefix(WORKTREES_DIR) else {
        return false;
    };
    let mut components = path.components().skip(1);
    match (components.next(), components.next()) {
        (None, _) => !matches!(kind, Some(PathEventKind::Changed)),
        (Some(name), None) => [HEAD, "gitdir", REFTABLE_DIR]
            .map(OsStr::new)
            .contains(&name.as_os_str()),
        (Some(name), Some(_)) => name.as_os_str() == OsStr::new(REFTABLE_DIR),
    }
}

pub struct GitDirWatch {
    fs: Arc<dyn Fs>,
    dirs: GitDirs,
    events: Pin<Box<dyn Send + Stream<Item = Vec<PathEvent>>>>,
    watcher: Arc<dyn Watcher>,
}

impl GitDirWatch {
    pub async fn open(fs: Arc<dyn Fs>, repository: &dyn GitRepository) -> Self {
        let own = resolved(fs.as_ref(), repository.path()).await;
        let common = resolved(fs.as_ref(), repository.main_repository_path()).await;
        let (events, watcher) = fs.watch(&own, WATCH_LATENCY).await;
        if own != common {
            watcher.add(&common).log_err();
            watch_git_dir_subdirectories(&own, fs.as_ref(), watcher.as_ref()).await;
        }
        watch_git_dir_subdirectories(&common, fs.as_ref(), watcher.as_ref()).await;
        let mut watch = Self {
            fs,
            dirs: GitDirs {
                own,
                common,
                branch: None,
            },
            events: events
                .ready_chunks(MAX_WAITING_EVENTS)
                .map(|waiting| waiting.concat())
                .boxed(),
            watcher,
        };
        watch.read_branch().await;
        watch
    }

    /// Waits for the next change. `None` when the directory is no longer watched.
    pub async fn next(&mut self) -> Option<GitChanges> {
        loop {
            let events = self.events.next().await?;
            let changes = self.apply_events(&events).await;
            if changes.checkout {
                self.read_branch().await;
            }
            if changes.any() {
                return Some(changes);
            }
        }
    }

    async fn apply_events(&self, events: &[PathEvent]) -> GitChanges {
        let mut changes = GitChanges::default();
        for event in events {
            changes = changes.and(self.dirs.changes(event));
            // Where the system watches single directories, a new one needs its own watch.
            if matches!(event.kind, Some(PathEventKind::Created))
                && let Ok(path) = event.path.strip_prefix(&self.dirs.common)
                && is_in_watched_tree(path)
            {
                watch_dir_tree(event.path.clone(), self.fs.as_ref(), self.watcher.as_ref()).await;
            }
        }
        changes
    }

    async fn read_branch(&mut self) {
        let head = self.fs.load(&self.dirs.own.join(HEAD)).await.log_err();
        self.dirs.branch = head
            .as_deref()
            .and_then(|head| head.strip_prefix("ref: "))
            .map(|name| PathBuf::from(name.trim()));
    }
}

async fn resolved(fs: &dyn Fs, path: PathBuf) -> PathBuf {
    fs.canonicalize(&path).await.log_err().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(path: &str, kind: PathEventKind) -> (bool, bool) {
        let dirs = GitDirs {
            own: PathBuf::from("/app/.git/worktrees/own"),
            common: PathBuf::from("/app/.git"),
            branch: Some(PathBuf::from("refs/heads/topic/one")),
        };
        let changes = dirs.changes(&PathEvent {
            path: Path::new("/app/.git").join(path),
            kind: Some(kind),
        });
        (changes.checkout, changes.refs)
    }

    #[test]
    fn each_file_of_git_asks_only_for_what_it_changes() {
        for (path, checkout, refs) in [
            ("worktrees/own/HEAD", true, true),
            ("worktrees/own/index", true, false),
            ("worktrees/own/reftable/tables.list", true, true),
            ("worktrees/own/index.lock", false, false),
            ("worktrees/own/logs/HEAD", false, false),
            ("refs/heads/topic/one", true, true),
            ("refs/heads/topic/one.lock", false, false),
            ("refs/heads/other", false, true),
            ("refs/remotes/origin/main", false, true),
            ("refs/tags/v1", false, false),
            ("reftable/tables.list", true, true),
            ("packed-refs", false, true),
            ("HEAD", false, true),
            ("index", false, false),
            ("worktrees/other/HEAD", false, true),
            ("worktrees/other/index", false, false),
            ("worktrees/other", false, false),
            ("objects/aa/bb", false, false),
            ("FETCH_HEAD", false, false),
        ] {
            assert_eq!(
                changes(path, PathEventKind::Changed),
                (checkout, refs),
                "{path}"
            );
        }
        for kind in [PathEventKind::Created, PathEventKind::Removed] {
            assert_eq!(changes("worktrees/other", kind), (false, true));
        }
        assert_eq!(changes("", PathEventKind::Rescan), (true, true));
    }
}
