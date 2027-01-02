//! Watches the folders whose files the panel shows, and collects what changed in them.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]

pub mod git_dir_watch;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use collections::{HashMap, HashSet};
use fs::{Fs, PathEvent, PathEventKind, Watcher};
use futures::StreamExt as _;
use parking_lot::Mutex;
use smol::channel::{Receiver, Sender};
use util::ResultExt as _;

const WATCH_LATENCY: Duration = Duration::from_millis(100);

/// What the panel has to read again.
#[derive(Default)]
pub struct Changes {
    pub files: HashSet<PathBuf>,
    /// Folders with other entries than before.
    pub listings: HashSet<PathBuf>,
    /// Folders in which anything may have changed.
    pub folders: HashSet<PathBuf>,
    /// The editor may have opened a file that is shown here.
    pub editor_files: bool,
}

/// Collects changes until the panel takes them, so that a burst costs one reading.
#[derive(Clone)]
pub struct ChangeCollector {
    changes: Arc<Mutex<Changes>>,
    wake: Sender<()>,
}

impl ChangeCollector {
    pub fn new() -> (Self, Receiver<()>) {
        let (wake, woken) = smol::channel::bounded(1);
        let changes = Arc::default();
        (Self { changes, wake }, woken)
    }

    pub fn add(&self, add: impl FnOnce(&mut Changes)) {
        add(&mut self.changes.lock());
        // A full channel means that the panel is woken already.
        self.wake.try_send(()).ok();
    }

    pub fn take(&self) -> Changes {
        std::mem::take(&mut self.changes.lock())
    }

    /// Watches the folders received last from `wanted`, not the folders in them, until its sender is
    /// dropped.
    pub async fn watch_folders(
        self,
        fs: Arc<dyn Fs>,
        session_folder: PathBuf,
        wanted: Receiver<HashSet<PathBuf>>,
    ) {
        let Some(resolved) = fs.canonicalize(&session_folder).await.log_err() else {
            return;
        };
        let (events, watcher) = fs.watch(&resolved, WATCH_LATENCY).await;
        let mut events = events.fuse();
        let mut wanted = std::pin::pin!(wanted.fuse());
        let mut folders = WatchedFolders {
            fs,
            watcher,
            resolved: HashMap::default(),
        };
        loop {
            futures::select_biased! {
                folders_wanted = wanted.next() => match folders_wanted {
                    Some(folders_wanted) => folders.follow(folders_wanted, &self).await,
                    None => return,
                },
                events = events.next() => match events {
                    Some(events) => folders.collect(events, &self).await,
                    None => return,
                },
            }
        }
    }
}

/// The folders that are watched, under the path they are shown with and the one the system
/// reports events with.
struct WatchedFolders {
    fs: Arc<dyn Fs>,
    watcher: Arc<dyn Watcher>,
    resolved: HashMap<PathBuf, PathBuf>,
}

impl WatchedFolders {
    /// Follows `wanted` instead of what was followed before.
    async fn follow(&mut self, wanted: HashSet<PathBuf>, changes: &ChangeCollector) {
        let gone = self
            .resolved
            .extract_if(|shown, _| !wanted.contains(shown))
            .map(|(_, resolved)| resolved)
            .collect::<Vec<_>>();
        for folder in gone {
            if !self.resolved.values().any(|resolved| *resolved == folder) {
                self.watcher.remove(&folder).log_err();
            }
        }
        for folder in wanted {
            if self.resolved.contains_key(&folder) {
                continue;
            }
            // The watcher would look again and again for a folder that isn't there.
            let Ok(resolved) = self.fs.canonicalize(&folder).await else {
                continue;
            };
            self.watcher.add(&resolved).log_err();
            self.resolved.insert(folder.clone(), resolved);
            // It may have changed after it was read and before it was watched.
            changes.add(|changes| {
                changes.folders.insert(folder);
            });
        }
    }

    async fn collect(&self, events: Vec<PathEvent>, changes: &ChangeCollector) {
        let mut found = Changes::default();
        let mut replaced = HashSet::default();
        for event in &events {
            for (shown, resolved) in &self.resolved {
                if event.path.parent() == Some(resolved)
                    && let Some(name) = event.path.file_name()
                {
                    found.files.insert(shown.join(name));
                    found.listings.insert(shown.clone());
                } else if resolved.starts_with(&event.path)
                    || event.kind == Some(PathEventKind::Rescan) && event.path.starts_with(resolved)
                {
                    found.folders.insert(shown.clone());
                    replaced.insert(resolved.clone());
                }
            }
        }
        for folder in replaced {
            self.watch_again(&folder).await;
        }
        if found.files.is_empty() && found.folders.is_empty() {
            return;
        }
        changes.add(|changes| {
            changes.files.extend(found.files);
            changes.listings.extend(found.listings);
            changes.folders.extend(found.folders);
        });
    }

    /// On Linux a watch ends with its folder, also when another one takes its place.
    async fn watch_again(&self, folder: &Path) {
        if matches!(self.fs.metadata(folder).await, Ok(Some(_))) {
            self.watcher.add(folder).log_err();
        }
    }
}
