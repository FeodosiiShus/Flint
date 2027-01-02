//! Finds open files again that were renamed or moved.

use std::collections::VecDeque;

use super::*;

/// Tells a file from others, whatever its name is. Systems give the inode of a deleted file to a
/// new one, so it isn't enough alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct FileIdentity {
    inode: u64,
    modified: fs::MTime,
}

impl FileIdentity {
    pub fn of(metadata: &fs::Metadata) -> Self {
        Self {
            inode: metadata.inode,
            modified: metadata.mtime,
        }
    }
}

/// The open files that are looked for. All that went missing during a search share the next one.
#[derive(Default)]
pub(super) struct MovedFiles {
    missing: Vec<(PathBuf, FileIdentity)>,
    search: Option<Task<()>>,
}

impl Inspector {
    /// The tab keeps its text until the search has ended. The file is read then.
    pub(super) fn look_for_moved_file(
        &mut self,
        path: PathBuf,
        identity: FileIdentity,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.disk_sync.moved_files.missing.push((path, identity));
        if self.disk_sync.moved_files.search.is_none() {
            self.search_moved_files(window, cx);
        }
    }

    fn search_moved_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let missing = std::mem::take(&mut self.disk_sync.moved_files.missing);
        if missing.is_empty() {
            return;
        }
        let search = cx.background_spawn(find_moved_files(
            self.fs.clone(),
            self.directory.clone(),
            missing.clone(),
        ));
        self.disk_sync.moved_files.search = Some(cx.spawn_in(window, async move |this, cx| {
            let found = search.await;
            this.update_in(cx, |this, window, cx| {
                this.disk_sync.moved_files.search = None;
                for (path, identity) in missing {
                    match found.get(&path) {
                        Some(moved_to) => {
                            this.follow_moved_file(&path, identity, moved_to, window, cx)
                        }
                        None => {
                            let (disk_sync, _disk_refresh, mut parts) = disk_parts!(this);
                            disk_sync.start_load(&mut parts, &path, window, cx);
                        }
                    }
                }
                this.search_moved_files(window, cx);
            })
            .log_err();
        }));
    }

    fn follow_moved_file(
        &mut self,
        path: &Path,
        identity: FileIdentity,
        moved_to: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.tabs.iter().position(|tab| tab.path == path) else {
            return;
        };
        let language_registry = self.language_registry.clone();
        for shown in [Some(&mut self.active_file), self.shown_before.as_mut()]
            .into_iter()
            .flatten()
        {
            if shown.as_deref() == Some(path) {
                *shown = Some(moved_to.to_path_buf());
            }
        }
        self.file_tree.selection.rename_focused(path, moved_to);
        if self.tabs.iter().any(|tab| tab.path == moved_to) {
            let closed = self.tabs.remove(index);
            self.keep_focus_of_content(&closed.content, window, cx);
            let (disk_sync, _disk_refresh, mut parts) = disk_parts!(self);
            disk_sync.read_file_again(&mut parts, moved_to, window, cx);
        } else if let Some(tab) = self.tabs.get_mut(index) {
            tab.path = moved_to.to_path_buf();
            tab.disk.set_identity(Some(identity));
            if path.extension() != moved_to.extension() {
                tab.recolor(language_registry, cx).detach();
            }
            let (disk_sync, _disk_refresh, mut parts) = disk_parts!(self);
            disk_sync.start_load(&mut parts, moved_to, window, cx);
        }
        let (disk_sync, _disk_refresh, mut parts) = disk_parts!(self);
        disk_sync.sync_disk_watch(&mut parts, cx);
        cx.notify();
    }
}

/// Where the `missing` files are now. Looks into their old folders first, as most are only
/// renamed, and then through the session's folder.
async fn find_moved_files(
    fs: Arc<dyn Fs>,
    session_folder: PathBuf,
    missing: Vec<(PathBuf, FileIdentity)>,
) -> HashMap<PathBuf, PathBuf> {
    let mut found = HashMap::default();
    let mut pending = VecDeque::new();
    for (path, _) in &missing {
        if let Some(folder) = path.parent()
            && !pending.iter().any(|known| known == folder)
        {
            pending.push_back(folder.to_path_buf());
        }
    }
    pending.push_back(session_folder);
    let mut visited_folders = HashSet::default();
    let mut entries = 0;
    while found.len() < missing.len()
        && entries < MAX_WALK_ENTRIES
        && let Some(folder) = pending.pop_front()
    {
        if !visited_folders.insert(folder.clone()) {
            continue;
        }
        let Ok(mut listed) = fs.read_dir(&folder).await else {
            continue;
        };
        let mut paths = Vec::new();
        while let Some(path) = listed.next().await {
            paths.extend(path.log_err());
        }
        entries += paths.len();
        let metadata = read_metadata(fs.as_ref(), &paths).await;
        for (path, metadata) in paths.into_iter().zip(metadata) {
            let Some(metadata) = metadata.filter(|metadata| !metadata.is_symlink) else {
                continue;
            };
            if metadata.is_dir {
                if !is_skipped_directory(&path) {
                    pending.push_back(path);
                }
                continue;
            }
            let identity = FileIdentity::of(&metadata);
            for (old_path, _) in missing.iter().filter(|(_, missing)| *missing == identity) {
                found.insert(old_path.clone(), path.clone());
            }
        }
    }
    // Some programs move a file away for a moment to write it anew.
    for (path, _) in &missing {
        if !matches!(fs.metadata(path).await, Ok(None)) {
            found.remove(path);
        }
    }
    found
}
