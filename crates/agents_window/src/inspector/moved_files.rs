//! Finds open files again that were renamed or moved.

use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
};

use collections::HashSet;
use futures::StreamExt as _;
use gpui::{AppContext as _, Context, Task, Window};
use util::ResultExt as _;

use super::disk_sync::DiskSync;
use super::file_tab::keep_focus_of_content;
use super::file_tree::{is_skipped_directory, read_metadata};
use super::{Inspector, MAX_WALK_ENTRIES};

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

pub(super) struct MoveRequest<'a> {
    pub(super) path: &'a Path,
    pub(super) identity: FileIdentity,
    pub(super) moved_to: &'a Path,
}

/// The open files that are looked for. All that went missing during a search share the next one.
#[derive(Default)]
pub(super) struct MovedFiles {
    pub(super) missing: Vec<(PathBuf, FileIdentity)>,
    pub(super) search: Option<Task<()>>,
}

pub(super) struct FollowMovedArgs<'a> {
    pub(super) tabs: &'a mut Vec<super::file_tab::FileTab>,
    pub(super) tree: &'a mut super::FileTree,
    pub(super) active_file: &'a mut Option<PathBuf>,
    pub(super) shown_before: &'a mut Option<Option<PathBuf>>,
    pub(super) panel_focus: gpui::FocusHandle,
    pub(super) changes: &'a [super::ChangedFile],
    pub(super) edit: Option<&'a super::file_actions::NameEdit>,
}

impl DiskSync {
    /// The tab keeps its text until the search has ended. The file is read then.
    pub(super) fn look_for_moved_file(
        &mut self,
        path: PathBuf,
        identity: FileIdentity,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        self.moved_files.missing.push((path, identity));
        if self.moved_files.search.is_none() {
            self.search_moved_files(window, cx);
        }
    }

    fn search_moved_files(&mut self, window: &mut Window, cx: &mut Context<Inspector>) {
        let missing = std::mem::take(&mut self.moved_files.missing);
        if missing.is_empty() {
            return;
        }
        let search = cx.background_spawn(find_moved_files(
            self.fs.clone(),
            self.directory.clone(),
            missing.clone(),
        ));
        self.moved_files.search = Some(cx.spawn_in(window, async move |this, cx| {
            let found = search.await;
            this.update_in(cx, |this, window, cx| {
                this.disk_sync.moved_files.search = None;
                for (path, identity) in missing {
                    match found.get(&path) {
                        Some(moved_to) => {
                            let moved_to = moved_to.clone();
                            this.disk_sync.follow_moved_file(
                                FollowMovedArgs {
                                    tabs: &mut this.tabs,
                                    tree: &mut this.file_tree,
                                    active_file: &mut this.active_file,
                                    shown_before: &mut this.shown_before,
                                    panel_focus: this.focus_handle.clone(),
                                    changes: &this.changes.clone(),
                                    edit: this.file_actions.edit(),
                                },
                                MoveRequest {
                                    path: &path.clone(),
                                    identity,
                                    moved_to: &moved_to,
                                },
                                window,
                                cx,
                            )
                        }
                        None => {
                            this.disk_sync.start_load(&mut this.tabs, &path, window, cx);
                        }
                    }
                }
                this.disk_sync.search_moved_files(window, cx);
            })
            .log_err();
        }));
    }

    pub(super) fn follow_moved_file(
        &mut self,
        args: FollowMovedArgs<'_>,
        moved: MoveRequest<'_>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let FollowMovedArgs {
            tabs,
            tree,
            active_file,
            shown_before,
            panel_focus,
            changes,
            edit,
        } = args;
        let MoveRequest {
            path,
            identity,
            moved_to,
        } = moved;
        let Some(index) = tabs.iter().position(|tab| tab.path() == path) else {
            return;
        };
        for shown in [Some(active_file), shown_before.as_mut()]
            .into_iter()
            .flatten()
        {
            if shown.as_deref() == Some(path) {
                *shown = Some(moved_to.to_path_buf());
            }
        }
        tree.selection.rename_focused(path, moved_to);
        if tabs.iter().any(|tab| tab.path() == moved_to) {
            let closed = tabs.remove(index);
            keep_focus_of_content(&closed.content, &panel_focus, window, cx);
            self.read_file_again(tabs, moved_to, window, cx);
        } else if let Some(tab) = tabs.get_mut(index) {
            let extension_changed = path.extension() != moved_to.extension();
            tab.rename_path(moved_to.to_path_buf());
            tab.disk.identity = Some(identity);
            if let Some(text_diff) = tab.text_diff()
                && extension_changed
            {
                let buffer = text_diff.buffer.clone();
                super::media::color_buffer(
                    buffer,
                    moved_to.to_path_buf(),
                    self.language_registry.clone(),
                    cx,
                )
                .detach();
            }
            self.start_load(tabs, moved_to, window, cx);
        }
        let folders = crate::inspector::file_tree::folders_to_watch(
            tree,
            crate::inspector::file_tree::WatchArgs {
                changes,
                edit,
                tab_parents: crate::inspector::file_tree::tab_parents(tabs),
            },
        );
        self.sync_watch(folders, tabs, cx);
        cx.notify();
    }
}

struct FolderSearch<'a> {
    fs: &'a Arc<dyn fs::Fs>,
    missing: &'a [(PathBuf, FileIdentity)],
    pending: &'a mut VecDeque<PathBuf>,
    found: &'a mut HashMap<PathBuf, PathBuf>,
}

async fn search_folders(search: FolderSearch<'_>) {
    let FolderSearch {
        fs,
        missing,
        pending,
        found,
    } = search;
    let mut visited_folders = HashSet::default();
    let mut entries = 0;
    while found.len() < missing.len()
        && entries < MAX_WALK_ENTRIES
        && let Some(folder) = pending.pop_front()
    {
        if !visited_folders.insert(folder.clone()) {
            continue;
        }
        entries += scan_folder(
            FolderSearch {
                fs,
                missing,
                pending,
                found,
            },
            &folder,
        )
        .await;
    }
}

async fn scan_folder(search: FolderSearch<'_>, folder: &Path) -> usize {
    let FolderSearch {
        fs,
        missing,
        pending,
        found,
    } = search;
    let Ok(mut listed) = fs.read_dir(folder).await else {
        return 0;
    };
    let mut paths = Vec::new();
    while let Some(path) = listed.next().await {
        paths.extend(path.log_err());
    }
    let count = paths.len();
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
    count
}

/// Where the `missing` files are now. Looks into their old folders first, as most are only
/// renamed, and then through the session's folder.
pub(super) async fn find_moved_files(
    fs: Arc<dyn fs::Fs>,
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
    search_folders(FolderSearch {
        fs: &fs,
        missing: &missing,
        pending: &mut pending,
        found: &mut found,
    })
    .await;
    // Some programs move a file away for a moment to write it anew.
    for (path, _) in &missing {
        if !matches!(fs.metadata(path).await, Ok(None)) {
            found.remove(path);
        }
    }
    found
}
