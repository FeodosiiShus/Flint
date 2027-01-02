//! Keeps the panel as the files are on disk and in the editor.

use disk_watch::{ChangeCollector, Changes};
use gpui::AppContext;
use smol::channel::Sender;

use super::{
    editor_files::EditorFiles,
    file_actions::NameEdit,
    file_loading::LoadNext,
    file_tree::expanded_folders,
    moved_files::{MovedFiles, MovedOutcome},
    *,
};

/// The least time between two readings while files go on changing.
const PAUSE_BETWEEN_READINGS: Duration = Duration::from_millis(200);

pub(crate) struct DiskSync {
    pub(super) changes: ChangeCollector,
    pub(super) editor_files: EditorFiles,
    pub(super) moved_files: MovedFiles,
    /// Only while the panel is on screen.
    watch: Option<FolderWatch>,
    _show_changes: Task<()>,
}

struct FolderWatch {
    folders: HashSet<PathBuf>,
    wanted: Sender<HashSet<PathBuf>>,
    _task: Task<()>,
    _new_editors: Subscription,
}

/// The parts of the panel that following files on disk works on. What the panel itself has to do
/// afterwards comes back from the operations.
pub(in crate::inspector) struct DiskParts<'a> {
    pub(in crate::inspector) file_tree: &'a mut FileTree,
    pub(in crate::inspector) tabs: &'a mut Vec<FileTab>,
    pub(in crate::inspector) changed_files: &'a [ChangedFile],
    pub(in crate::inspector) edit: Option<&'a NameEdit>,
    pub(in crate::inspector) directory: &'a mut PathBuf,
    pub(in crate::inspector) active_file: &'a mut Option<PathBuf>,
    pub(in crate::inspector) shown_before: &'a mut Option<Option<PathBuf>>,
    pub(in crate::inspector) language_registry: Option<Arc<LanguageRegistry>>,
    pub(in crate::inspector) fs: Arc<dyn Fs>,
    pub(in crate::inspector) changes_view: Entity<ChangesView>,
}

macro_rules! disk_parts {
    ($inspector:expr) => {{
        let Inspector {
            disk_sync,
            disk_refresh,
            file_tree,
            tabs,
            changes,
            file_actions,
            directory,
            active_file,
            shown_before,
            language_registry,
            fs,
            changes_view,
            ..
        } = $inspector;
        (
            disk_sync,
            disk_refresh,
            DiskParts {
                file_tree,
                tabs,
                changed_files: changes.as_slice(),
                edit: file_actions.edit(),
                directory,
                active_file,
                shown_before,
                language_registry: language_registry.clone(),
                fs: fs.clone(),
                changes_view: changes_view.clone(),
            },
        )
    }};
}

pub(crate) use disk_parts;

fn move_shown(shown: &mut Option<PathBuf>, from: &Path, to: &Path) {
    if shown.as_deref() == Some(from) {
        *shown = Some(to.to_path_buf());
    }
}

/// A load of `path` that started at `started_at`, while the tab may have moved to another path.
struct LoadTarget<'a> {
    path: &'a Path,
    started_at: usize,
    previous_identity: Option<FileIdentity>,
}

/// What is left after a load looked at the file on disk.
enum LoadStep {
    Done,
    FindMoved(FileIdentity),
    Read(Option<Task<()>>),
}

impl DiskSync {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Inspector>) -> Self {
        let (changes, woken) = ChangeCollector::new();
        let show_changes = cx.spawn_in(window, {
            let changes = changes.clone();
            async move |this, cx| {
                while woken.recv().await.is_ok() {
                    let shown = this.update_in(cx, |this, window, cx| {
                        let (disk_sync, _disk_refresh, mut parts) = disk_parts!(this);
                        disk_sync.show_changes_on_disk(changes.take(), &mut parts, window, cx)
                    });
                    if shown.is_err() {
                        return;
                    }
                    cx.background_executor().timer(PAUSE_BETWEEN_READINGS).await;
                }
            }
        });
        Self {
            changes,
            editor_files: EditorFiles::default(),
            moved_files: MovedFiles::default(),
            watch: None,
            _show_changes: show_changes,
        }
    }

    pub(super) fn is_watching(&self) -> bool {
        self.watch.is_some()
    }

    /// Applies what the search for moved files found to the open tabs, the tree and the disk
    /// watch.
    pub(super) fn apply_moved_files(
        &mut self,
        parts: &mut DiskParts<'_>,
        outcomes: Vec<MovedOutcome>,
        focus_handle: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        for outcome in outcomes {
            let (file, moved_to) = match outcome {
                MovedOutcome::Missing(file) => {
                    self.start_load(parts, &file.path, window, cx);
                    continue;
                }
                MovedOutcome::Found { file, moved_to } => (file, moved_to),
            };
            let Some(index) = parts.tabs.iter().position(|tab| tab.path == file.path) else {
                continue;
            };
            move_shown(parts.active_file, &file.path, &moved_to);
            parts
                .shown_before
                .as_mut()
                .into_iter()
                .for_each(|shown| move_shown(shown, &file.path, &moved_to));
            parts
                .file_tree
                .selection
                .rename_focused(&file.path, &moved_to);
            let language_registry = parts.language_registry.clone();
            if parts.tabs.iter().any(|tab| tab.path == moved_to) {
                let closed = parts.tabs.remove(index);
                closed.content.keep_focus(focus_handle, window, cx);
                self.read_file_again(parts, &moved_to, window, cx);
            } else {
                if let Some(tab) = parts.tabs.get_mut(index) {
                    tab.follow_moved(&file, &moved_to, language_registry, cx);
                }
                self.start_load(parts, &moved_to, window, cx);
            }
            self.sync_disk_watch(parts, cx);
            cx.notify();
        }
    }

    /// Follows the files that are shown while the panel is on screen. What changed before has to
    /// be read by the caller.
    pub(super) fn apply_on_screen(
        &mut self,
        parts: &mut DiskParts<'_>,
        on_screen: bool,
        cx: &mut Context<Inspector>,
    ) {
        if !on_screen {
            parts
                .tabs
                .iter()
                .for_each(|tab| tab.content.pause_video(cx));
        }
        if self.is_watching() == on_screen {
            return;
        }
        if !on_screen {
            self.watch = None;
            self.editor_files = EditorFiles::default();
            return;
        }
        let (wanted, folders) = smol::channel::unbounded();
        self.watch = Some(FolderWatch {
            folders: HashSet::default(),
            wanted,
            _task: cx.background_spawn(self.changes.clone().watch_folders(
                parts.fs.clone(),
                parts.directory.to_path_buf(),
                folders,
            )),
            _new_editors: self.editor_files.follow_new_editors(&self.changes, cx),
        });
        self.sync_disk_watch(parts, cx);
    }

    /// Watches the folders that the tree shows and those of the open files, and nothing else.
    pub(super) fn sync_disk_watch(
        &mut self,
        parts: &mut DiskParts<'_>,
        cx: &mut Context<Inspector>,
    ) {
        let mut folders = expanded_folders(&parts.file_tree.listings)
            .into_iter()
            .filter(|folder| {
                parts
                    .file_tree
                    .listings
                    .is_in_open_folders(folder, parts.directory)
            })
            .collect::<HashSet<_>>();
        folders.extend(
            parts
                .file_tree
                .visible_chain_folders(parts.changed_files, parts.edit),
        );
        folders.extend(
            parts
                .tabs
                .iter()
                .filter_map(|tab| tab.path.parent().map(Path::to_path_buf)),
        );
        folders.insert(parts.directory.to_path_buf());
        let Some(watch) = &mut self.watch else {
            return;
        };
        if watch.folders != folders {
            watch.folders = folders.clone();
            // Nobody receives them if the session's folder is gone.
            watch.wanted.try_send(folders).ok();
        }
        self.editor_files
            .sync_editor_files(parts.tabs.as_slice(), &self.changes, true, cx);
    }

    fn show_changes_on_disk(
        &mut self,
        changes: Changes,
        parts: &mut DiskParts<'_>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        if !self.is_watching() {
            return;
        }
        if changes.editor_files {
            self.editor_files
                .sync_editor_files(parts.tabs.as_slice(), &self.changes, true, cx);
        }
        for path in changed_open_files(parts.tabs.as_slice(), &changes) {
            self.read_file_again(parts, &path, window, cx);
        }
        let chain_folders = parts
            .file_tree
            .visible_chain_folders(parts.changed_files, parts.edit);
        for folder in folders_to_load(
            &parts.file_tree.listings,
            FoldersToLoad {
                changes: &changes,
                root: parts.directory,
                chain_folders: &chain_folders,
            },
        ) {
            parts.file_tree.listings.load(parts.fs.clone(), folder, cx);
        }
        if !changes.listings.is_empty() || !changes.folders.is_empty() {
            parts.file_tree.invalidate_filter_index(cx);
            parts
                .file_tree
                .ignored
                .refresh(parts.fs.clone(), parts.directory.to_path_buf(), cx);
            parts.file_tree.rerun_filter(
                parts
                    .file_tree
                    .search_context_for(parts.fs.clone(), parts.directory.to_path_buf()),
                cx,
            );
            parts.file_tree.check_deleted_files(
                parts.changed_files,
                parts.fs.clone(),
                parts.changes_view.clone(),
                window,
                cx,
            );
        }
    }

    /// Reads again what the panel shows of the disk, which the user, a command or another agent
    /// may have changed.
    pub(super) fn read_disk(
        &mut self,
        parts: &mut DiskParts<'_>,
        refresh: &mut Option<Task<()>>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        *refresh = None;
        let open_files = parts
            .tabs
            .iter()
            .map(|tab| tab.path.clone())
            .collect::<Vec<_>>();
        let watching = self.is_watching();
        self.editor_files
            .sync_editor_files(parts.tabs.as_slice(), &self.changes, watching, cx);
        for path in open_files {
            self.read_file_again(parts, &path, window, cx);
        }
        let mut directories = expanded_folders(&parts.file_tree.listings);
        directories.push(parts.directory.to_path_buf());
        for directory in directories {
            parts
                .file_tree
                .listings
                .load(parts.fs.clone(), directory, cx);
        }
        parts.file_tree.invalidate_filter_index(cx);
        parts
            .file_tree
            .ignored
            .refresh(parts.fs.clone(), parts.directory.to_path_buf(), cx);
        parts.file_tree.rerun_filter(
            parts
                .file_tree
                .search_context_for(parts.fs.clone(), parts.directory.to_path_buf()),
            cx,
        );
        parts.file_tree.check_deleted_files(
            parts.changed_files,
            parts.fs.clone(),
            parts.changes_view.clone(),
            window,
            cx,
        );
    }

    /// Reads an open file again, after the reading that is under way, if there is one.
    pub(super) fn read_file_again(
        &mut self,
        parts: &mut DiskParts<'_>,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let start = parts
            .tabs
            .iter_mut()
            .find(|tab| tab.path == path)
            .is_some_and(|tab| tab.loading.request_again());
        if start {
            self.start_load(parts, path, window, cx);
        }
    }

    pub(super) fn start_load(
        &mut self,
        parts: &mut DiskParts<'_>,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let Some((started_at, tab)) = parts
            .tabs
            .iter_mut()
            .enumerate()
            .find(|(_, tab)| tab.path == path)
        else {
            return;
        };
        let previous_identity = tab.disk.identity();
        tab.loading.begin();
        let fs = parts.fs.clone();
        let path = path.to_path_buf();
        let spawned = cx.spawn_in(window, async move |this, cx| {
            let metadata = fs.metadata(&path).await;
            let is_missing = metadata.as_ref().is_ok_and(Option::is_none);
            let identity = metadata.log_err().flatten().as_ref().map(FileIdentity::of);
            let load = this.update_in(cx, |this, window, cx| {
                let step = {
                    let (disk_sync, _disk_refresh, mut parts) = disk_parts!(this);
                    disk_sync.next_load(
                        &mut parts,
                        LoadTarget {
                            path: &path,
                            started_at,
                            previous_identity,
                        },
                        is_missing,
                        window,
                        cx,
                    )
                };
                match step {
                    LoadStep::Done => None,
                    LoadStep::FindMoved(identity) => {
                        let fs = this.fs.clone();
                        let directory = this.directory.clone();
                        this.disk_sync.moved_files.look_for_moved_file(
                            crate::inspector::moved_files::MovedFile::new(path.clone(), identity),
                            fs,
                            directory,
                            window,
                            cx,
                        );
                        None
                    }
                    LoadStep::Read(load) => load,
                }
            });
            // Whoever looks for the file reads it afterwards.
            let Ok(Some(load)) = load else {
                return;
            };
            load.await;
            this.update_in(cx, |this, window, cx| {
                let current = {
                    let (_, _disk_refresh, mut parts) = disk_parts!(this);
                    loading_tab(
                        &mut parts,
                        &LoadTarget {
                            path: &path,
                            started_at,
                            previous_identity,
                        },
                    )
                    .and_then(|tab| tab.finish_load(identity))
                };
                if let Some(current) = current {
                    let (disk_sync, _disk_refresh, mut parts) = disk_parts!(this);
                    disk_sync.start_load(&mut parts, &current, window, cx);
                }
            })
            .log_err();
        });
        tab.loading.keep_load(spawned);
    }

    fn next_load(
        &mut self,
        parts: &mut DiskParts<'_>,
        target: LoadTarget<'_>,
        is_missing: bool,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> LoadStep {
        let Some(tab) = loading_tab(parts, &target) else {
            return LoadStep::Done;
        };
        let next = tab.after_metadata(target.path, is_missing, cx);
        match next {
            LoadNext::Restart(Some(current)) => {
                self.start_load(parts, &current, window, cx);
                LoadStep::Done
            }
            LoadNext::Restart(None) => LoadStep::Done,
            LoadNext::FindMoved(identity) => LoadStep::FindMoved(identity),
            LoadNext::Read => LoadStep::Read(
                parts
                    .tabs
                    .iter()
                    .find(|tab| tab.path == target.path)
                    .map(|tab| tab.load_file(parts.changed_files, parts.fs.clone(), window, cx)),
            ),
        }
    }

    pub(super) fn handle_thread_event(
        &mut self,
        thread: &Entity<AgentThread>,
        event: &ThreadEvent,
        refresh: &mut Option<Task<()>>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let entries = thread.read(cx).shown_entries();
        let may_have_changed_files = match event {
            ThreadEvent::NewEntry(row) | ThreadEvent::EntryUpdated(row) => entries
                .get(*row)
                .is_some_and(ThreadEntry::may_have_changed_files),
            ThreadEvent::EntriesReset
            | ThreadEvent::SessionChanged { .. }
            | ThreadEvent::TurnFinished
            | ThreadEvent::SubagentRanCommand => true,
            ThreadEvent::WorkingFolderMoved => false,
            ThreadEvent::EntriesRemoved(_)
            | ThreadEvent::QueueChanged
            | ThreadEvent::OptionsChanged
            | ThreadEvent::MessageSent
            | ThreadEvent::StatusChanged
            | ThreadEvent::TitleChanged
            | ThreadEvent::SpawnSession { .. } => false,
        };
        if !may_have_changed_files || refresh.is_some() {
            return;
        }
        *refresh = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(DISK_REFRESH_DELAY).await;
            this.update_in(cx, |this, window, cx| {
                let (disk_sync, disk_refresh, mut parts) = disk_parts!(this);
                disk_sync.read_disk(&mut parts, disk_refresh, window, cx)
            })
            .log_err();
        }));
    }

    pub(crate) fn set_on_screen(
        inspector: &Entity<Inspector>,
        on_screen: bool,
        cx: &mut impl AppContext,
    ) {
        inspector.update(cx, |inspector, cx| {
            let (disk_sync, _disk_refresh, mut parts) = disk_parts!(inspector);
            disk_sync.apply_on_screen(&mut parts, on_screen, cx);
        });
    }

    pub(crate) fn read_disk_again(
        inspector: &Entity<Inspector>,
        window: &mut Window,
        cx: &mut impl AppContext,
    ) {
        inspector.update(cx, |inspector, cx| {
            let (disk_sync, disk_refresh, mut parts) = disk_parts!(inspector);
            disk_sync.read_disk(&mut parts, disk_refresh, window, cx);
        });
    }
}

impl FileTab {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            path,
            content: FileContent::Loading,
            disk: DiskFile::new(),
            loading: FileLoading::new(),
            diff_sync: FileDiffSync::new(),
            place: None,
        }
    }
}

fn loading_tab<'a>(
    parts: &'a mut DiskParts<'_>,
    target: &LoadTarget<'_>,
) -> Option<&'a mut FileTab> {
    if let Some(index) = parts.tabs.iter().position(|tab| tab.path == target.path) {
        return parts.tabs.get_mut(index);
    }
    let tab = parts.tabs.get_mut(target.started_at)?;
    (tab.loading.is_loading()
        && tab.path != target.path
        && tab.disk.identity() == target.previous_identity)
        .then_some(tab)
}

fn changed_open_files(tabs: &[FileTab], changes: &Changes) -> Vec<PathBuf> {
    tabs.iter()
        .map(|tab| &tab.path)
        .filter(|path| {
            changes.files.contains(*path)
                || path
                    .parent()
                    .is_some_and(|folder| changes.folders.contains(folder))
        })
        .cloned()
        .collect()
}

struct FoldersToLoad<'a> {
    changes: &'a Changes,
    root: &'a Path,
    chain_folders: &'a HashSet<PathBuf>,
}

fn folders_to_load(
    listings: &super::file_tree::FolderListings,
    request: FoldersToLoad<'_>,
) -> Vec<PathBuf> {
    let FoldersToLoad {
        changes,
        root,
        chain_folders,
    } = request;
    changes
        .listings
        .union(&changes.folders)
        .filter(|folder| {
            *folder == root || listings.is_expanded(folder) || chain_folders.contains(*folder)
        })
        .cloned()
        .collect()
}
