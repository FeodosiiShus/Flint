//! Keeps the panel as the files are on disk and in the editor.

use smol::channel::Sender;

use super::{
    disk_watch::{ChangeCollector, Changes, watch_folders},
    editor_files::EditorFiles,
    file_loading::LoadNext,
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
            disk: DiskFile::new(),
            loading: FileLoading::new(),
            diff_sync: FileDiffSync::new(),
            place: None,
        }
    }
}

impl Inspector {
    /// Follows the files that are shown while the panel is on screen. What changed before has to
    /// be read by the caller.
    pub(crate) fn set_on_screen(&mut self, on_screen: bool, cx: &mut Context<Self>) {
        if !on_screen {
            self.tabs.iter().for_each(|tab| tab.content.pause_video(cx));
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
        let mut folders = super::file_tree::expanded_folders(&self.file_tree.listings)
            .into_iter()
            .filter(|folder| self.is_in_open_folders(folder))
            .collect::<HashSet<_>>();
        folders.extend(self.file_tree.visible_chain_folders(
            &self.changes.clone(),
            self.file_actions.edit().cloned().as_ref(),
        ));
        folders.extend(
            self.tabs
                .iter()
                .filter_map(|tab| tab.path.parent().map(Path::to_path_buf)),
        );
        folders.insert(self.directory.clone());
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
            .all(|ancestor| self.file_tree.listings.is_expanded(ancestor))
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
        for path in changed_open_files(&self.tabs, &changes) {
            self.read_file_again(&path, window, cx);
        }
        let chain_folders = self.file_tree.visible_chain_folders(
            &self.changes.clone(),
            self.file_actions.edit().cloned().as_ref(),
        );
        for folder in folders_to_load(
            &self.file_tree.listings,
            FoldersToLoad {
                changes: &changes,
                root: &self.directory,
                chain_folders: &chain_folders,
            },
        ) {
            self.file_tree.listings.load(self.fs.clone(), folder, cx);
        }
        if !changes.listings.is_empty() || !changes.folders.is_empty() {
            self.file_tree.invalidate_filter_index(cx);
            self.file_tree
                .ignored
                .refresh(self.fs.clone(), self.directory.clone(), cx);
            self.file_tree.rerun_filter(
                self.file_tree
                    .search_context_for(self.fs.clone(), self.directory.clone()),
                cx,
            );
            self.file_tree.check_deleted_files(
                &self.changes.clone(),
                self.fs.clone(),
                self.changes_view.clone(),
                window,
                cx,
            );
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
        let mut directories = super::file_tree::expanded_folders(&self.file_tree.listings);
        directories.push(self.directory.clone());
        for directory in directories {
            self.file_tree.listings.load(self.fs.clone(), directory, cx);
        }
        self.file_tree.invalidate_filter_index(cx);
        self.file_tree
            .ignored
            .refresh(self.fs.clone(), self.directory.clone(), cx);
        self.file_tree.rerun_filter(
            self.file_tree
                .search_context_for(self.fs.clone(), self.directory.clone()),
            cx,
        );
        self.file_tree.check_deleted_files(
            &self.changes.clone(),
            self.fs.clone(),
            self.changes_view.clone(),
            window,
            cx,
        );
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
        if tab.loading.request_again() {
            self.start_load(path, window, cx);
        }
    }

    pub(super) fn start_load(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some((started_at, tab)) = self
            .tabs
            .iter_mut()
            .enumerate()
            .find(|(_, tab)| tab.path == path)
        else {
            return;
        };
        let previous_identity = tab.disk.identity();
        tab.loading.begin();
        let fs = self.fs.clone();
        let path = path.to_path_buf();
        let spawned = cx.spawn_in(window, async move |this, cx| {
            let metadata = fs.metadata(&path).await;
            let is_missing = metadata.as_ref().is_ok_and(Option::is_none);
            let identity = metadata.log_err().flatten().as_ref().map(FileIdentity::of);
            let load =
                this.update_in(cx, |this, window, cx| {
                    let tab = this.loading_tab(&path, started_at, previous_identity)?;
                    let next = tab.after_metadata(&path, is_missing, cx);
                    match next {
                        LoadNext::Restart(Some(current)) => this.start_load(&current, window, cx),
                        LoadNext::Restart(None) => {}
                        LoadNext::FindMoved(identity) => {
                            this.look_for_moved_file(path.clone(), identity, window, cx);
                        }
                        LoadNext::Read => {
                            return this.tabs.iter().find(|tab| tab.path == path).map(|tab| {
                                tab.load_file(&this.changes, this.fs.clone(), window, cx)
                            });
                        }
                    }
                    None
                });
            // Whoever looks for the file reads it afterwards.
            let Ok(Some(load)) = load else {
                return;
            };
            load.await;
            this.update_in(cx, |this, window, cx| {
                let Some(current) = this
                    .loading_tab(&path, started_at, previous_identity)
                    .and_then(|tab| tab.finish_load(identity))
                else {
                    return;
                };
                this.start_load(&current, window, cx);
            })
            .log_err();
        });
        tab.loading.keep_load(spawned);
    }

    fn loading_tab(
        &mut self,
        path: &Path,
        started_at: usize,
        previous_identity: Option<FileIdentity>,
    ) -> Option<&mut FileTab> {
        if let Some(index) = self.tabs.iter().position(|tab| tab.path == path) {
            return self.tabs.get_mut(index);
        }
        let tab = self.tabs.get_mut(started_at)?;
        (tab.loading.is_loading() && tab.path != path && tab.disk.identity() == previous_identity)
            .then_some(tab)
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
