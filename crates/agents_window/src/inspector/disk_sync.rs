//! Keeps the panel as the files are on disk and in the editor.

use smol::channel::Sender;

use super::{
    disk_watch::{ChangeCollector, Changes, watch_folders},
    editor_files::EditorFiles,
    moved_files::MovedFiles,
    *,
};

/// The least time between two readings while files go on changing.
const PAUSE_BETWEEN_READINGS: Duration = Duration::from_millis(200);

pub(super) struct DiskSync {
    pub changes: ChangeCollector,
    pub editor_files: EditorFiles,
    pub moved_files: MovedFiles,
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

impl DiskSync {
    pub fn new(window: &mut Window, cx: &mut Context<Inspector>) -> Self {
        let (changes, woken) = ChangeCollector::new();
        let show_changes = cx.spawn_in(window, {
            let changes = changes.clone();
            async move |this, cx| {
                while woken.recv().await.is_ok() {
                    let shown = this.update_in(cx, |this, window, cx| {
                        this.show_changes_on_disk(changes.take(), window, cx)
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

    pub fn is_watching(&self) -> bool {
        self.watch.is_some()
    }
}

impl FileTab {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            path,
            content: FileContent::Loading,
            identity: None,
            is_deleted: false,
            is_loading: false,
            is_outdated: false,
            place: None,
            text_revision: 0,
            synced_text: 0,
            synced_base: None,
            _editor_sides: None,
            _diff_sync: Task::ready(()),
            _load: Task::ready(()),
        }
    }
}

impl Inspector {
    /// Follows the files that are shown while the panel is on screen. What changed before has to
    /// be read by the caller.
    pub(crate) fn set_on_screen(&mut self, on_screen: bool, cx: &mut Context<Self>) {
        if !on_screen {
            self.pause_videos(cx);
        }
        if self.disk_sync.is_watching() == on_screen {
            return;
        }
        if !on_screen {
            self.disk_sync.watch = None;
            self.disk_sync.editor_files = EditorFiles::default();
            return;
        }
        let (wanted, folders) = smol::channel::unbounded();
        self.disk_sync.watch = Some(FolderWatch {
            folders: HashSet::default(),
            wanted,
            _task: cx.background_spawn(watch_folders(
                self.fs.clone(),
                self.directory.clone(),
                folders,
                self.disk_sync.changes.clone(),
            )),
            _new_editors: self.follow_new_editors(cx),
        });
        self.sync_disk_watch(cx);
    }

    /// Watches the folders that the tree shows and those of the open files, and nothing else.
    pub(super) fn sync_disk_watch(&mut self, cx: &mut Context<Self>) {
        let folders = self
            .file_tree
            .expanded
            .iter()
            .filter(|folder| self.is_in_open_folders(folder))
            .map(PathBuf::as_path)
            .chain(self.tabs.iter().filter_map(|tab| tab.path.parent()))
            .chain([self.directory.as_path()])
            .map(Path::to_path_buf)
            .collect::<HashSet<_>>();
        let Some(watch) = &mut self.disk_sync.watch else {
            return;
        };
        if watch.folders != folders {
            watch.folders = folders.clone();
            // Nobody receives them if the session's folder is gone.
            watch.wanted.try_send(folders).ok();
        }
        self.sync_editor_files(cx);
    }

    fn is_in_open_folders(&self, folder: &Path) -> bool {
        folder
            .ancestors()
            .skip(1)
            .take_while(|ancestor| *ancestor != self.directory)
            .all(|ancestor| self.file_tree.expanded.contains(ancestor))
    }

    fn show_changes_on_disk(
        &mut self,
        changes: Changes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.disk_sync.is_watching() {
            return;
        }
        if changes.editor_files {
            self.sync_editor_files(cx);
        }
        let changed_files = self
            .tabs
            .iter()
            .map(|tab| &tab.path)
            .filter(|path| {
                changes.files.contains(*path)
                    || path
                        .parent()
                        .is_some_and(|folder| changes.folders.contains(folder))
            })
            .cloned()
            .collect::<Vec<_>>();
        for path in changed_files {
            self.read_file_again(&path, window, cx);
        }
        for folder in changes.listings.union(&changes.folders) {
            if *folder == self.directory || self.file_tree.expanded.contains(folder) {
                self.load_directory(folder.clone(), cx);
            }
        }
        if !changes.listings.is_empty() || !changes.folders.is_empty() {
            self.invalidate_filter_index(cx);
            self.refresh_ignored(cx);
        }
        if !changes.listings.is_empty() || !changes.folders.is_empty() {
            self.check_deleted_files(window, cx);
        }
    }

    /// Reads again what the panel shows of the disk, which the user, a command or another agent
    /// may have changed.
    pub(crate) fn read_disk_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.disk_refresh = None;
        let open_files = self
            .tabs
            .iter()
            .map(|tab| tab.path.clone())
            .collect::<Vec<_>>();
        self.sync_editor_files(cx);
        for path in open_files {
            self.read_file_again(&path, window, cx);
        }
        let directories = self
            .file_tree
            .expanded
            .iter()
            .chain([&self.directory])
            .cloned()
            .collect::<Vec<_>>();
        for directory in directories {
            self.load_directory(directory, cx);
        }
        self.invalidate_filter_index(cx);
        self.refresh_ignored(cx);
        self.rerun_filter(cx);
        self.check_deleted_files(window, cx);
    }

    /// Reads an open file again, after the reading that is under way, if there is one.
    pub(super) fn read_file_again(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.path == path) else {
            return;
        };
        if tab.is_loading {
            tab.is_outdated = true;
        } else {
            self.start_load(path, window, cx);
        }
    }

    pub(super) fn start_load(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.path == path) else {
            return;
        };
        tab.is_loading = true;
        tab.is_outdated = false;
        let fs = self.fs.clone();
        let path = path.to_path_buf();
        tab._load = cx.spawn_in(window, async move |this, cx| {
            let metadata = fs.metadata(&path).await;
            let is_missing = matches!(metadata, Ok(None));
            let identity = metadata.log_err().flatten().as_ref().map(FileIdentity::of);
            let load = this.update_in(cx, |this, window, cx| {
                let tab = this.tabs.iter_mut().find(|tab| tab.path == path)?;
                if is_missing && let Some(identity) = tab.identity.take() {
                    this.look_for_moved_file(path.clone(), identity, window, cx);
                    return None;
                }
                if tab.is_deleted != is_missing {
                    tab.is_deleted = is_missing;
                    cx.notify();
                }
                Some(this.load_file(path.clone(), window, cx))
            });
            // Whoever looks for the file reads it afterwards.
            let Ok(Some(load)) = load else {
                return;
            };
            load.await;
            this.update_in(cx, |this, window, cx| {
                let Some(tab) = this.tabs.iter_mut().find(|tab| tab.path == path) else {
                    return;
                };
                tab.identity = identity;
                tab.is_loading = false;
                if tab.is_outdated {
                    this.start_load(&path, window, cx);
                }
            })
            .log_err();
        });
    }

    pub(super) fn handle_thread_event(
        &mut self,
        thread: &Entity<AgentThread>,
        event: &ThreadEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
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
        if !may_have_changed_files || self.disk_refresh.is_some() {
            return;
        }
        self.disk_refresh = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(DISK_REFRESH_DELAY).await;
            this.update_in(cx, |this, window, cx| this.read_disk_again(window, cx))
                .log_err();
        }));
    }
}
