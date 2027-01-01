//! Keeps the panel as the files are on disk and in the editor.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use collections::HashSet;
use gpui::{AppContext as _, Context, Entity, Subscription, Task, Window};
use language::LanguageRegistry;
use smol::channel::Sender;
use util::ResultExt as _;

use super::changes_view::ChangesView;
use super::disk_watch::{ChangeCollector, Changes, watch_folders};
use super::editor_files::EditorFiles;
use super::file_actions::NameEdit;
use super::file_tab::{FileTab, LoadIntent, LoadRequest};
use super::file_view::{
    FileTabBase, apply_place, base_text, configure_file_editor_sides, deleted_note,
    desired_file_base,
};
use super::media::{color_buffer, load_media_content};
use super::moved_files::{FileIdentity, MovedFiles};
use super::{ChangedFile, FileContent, Inspector};
use crate::thread::{DiffState, FileKind, ThreadEntry, ThreadEvent};

const PAUSE_BETWEEN_READINGS: Duration = Duration::from_millis(200);
const DISK_REFRESH_DELAY: Duration = Duration::from_millis(300);

pub(super) struct FolderWatch {
    folders: HashSet<PathBuf>,
    wanted: Sender<HashSet<PathBuf>>,
    _task: Task<()>,
    _new_editors: Subscription,
}

pub(crate) struct Panel<'a> {
    pub(crate) tabs: &'a mut Vec<FileTab>,
    pub(crate) tree: &'a mut super::FileTree,
    pub(crate) changes: &'a [ChangedFile],
    pub(crate) edit: Option<NameEdit>,
    pub(crate) active_file: &'a mut Option<PathBuf>,
    pub(crate) shown_before: &'a mut Option<Option<PathBuf>>,
}

pub(crate) fn set_tab_content(
    panel: &mut Panel<'_>,
    path: &Path,
    content: FileContent,
    cx: &mut Context<Inspector>,
) {
    let is_loaded = matches!(&content, FileContent::Loaded { .. });
    if let Some(tab) = panel.tabs.iter_mut().find(|tab| tab.path() == path) {
        tab.set_content(content);
    }
    if panel.active_file.as_deref() == Some(path) && is_loaded {
        *panel.shown_before = None;
    }
    cx.notify();
}

pub(crate) struct DiskSetup {
    pub(crate) fs: Arc<dyn fs::Fs>,
    pub(crate) directory: PathBuf,
    pub(crate) language_registry: Option<Arc<LanguageRegistry>>,
    pub(crate) changes_view: Entity<ChangesView>,
}

pub(crate) struct DiskSync {
    pub(super) changes: ChangeCollector,
    pub(super) editor_files: EditorFiles,
    pub(super) moved_files: MovedFiles,
    pub(crate) fs: Arc<dyn fs::Fs>,
    pub(super) directory: PathBuf,
    pub(super) language_registry: Option<Arc<LanguageRegistry>>,
    pub(crate) changes_view: Entity<ChangesView>,
    watch: Option<FolderWatch>,
    refresh: Option<Task<()>>,
    _show_changes: Task<()>,
}

fn begin_loaded_file(
    this: &mut Inspector,
    intent: LoadIntent<'_>,
    is_missing: bool,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) -> Option<Task<()>> {
    let index = FileTab::index_being_loaded(&this.tabs, &intent)?;
    let tab = this.tabs.get_mut(index)?;
    if tab.path() != intent.path {
        let (current, outdated) = tab.abandon_load();
        if outdated {
            let mut panel = panel_of!(this);
            this.disk_sync.start_load(&mut panel, &current, window, cx);
        }
        return None;
    }
    if is_missing && let Some(identity) = tab.disk.identity.take() {
        let path = intent.path.to_path_buf();
        this.disk_sync
            .look_for_moved_file(path, identity, window, cx);
        return None;
    }
    if tab.disk.is_deleted != is_missing {
        tab.disk.is_deleted = is_missing;
        cx.notify();
    }
    let request = this.disk_sync.load_request(&this.changes);
    let path = intent.path.to_path_buf();
    Some(
        this.disk_sync
            .load_file_from_request(path, tab, request, window, cx),
    )
}

fn finish_loaded_file(
    this: &mut Inspector,
    intent: LoadIntent<'_>,
    identity: Option<FileIdentity>,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let Some(index) = FileTab::index_being_loaded(&this.tabs, &intent) else {
        return;
    };
    let Some(tab) = this.tabs.get_mut(index) else {
        return;
    };
    let outdated = tab.finish_load(identity);
    if outdated {
        let current = tab.path().to_path_buf();
        drop(tab);
        let mut panel = panel_of!(this);
        this.disk_sync.start_load(&mut panel, &current, window, cx);
    }
}

impl DiskSync {
    pub(super) fn new(setup: DiskSetup, window: &mut Window, cx: &mut Context<Inspector>) -> Self {
        let DiskSetup {
            fs,
            directory,
            language_registry,
            changes_view,
        } = setup;
        let (changes, woken) = ChangeCollector::new();
        let show_changes = cx.spawn_in(window, {
            let changes = changes.clone();
            async move |this, cx| {
                while woken.recv().await.is_ok() {
                    let taken = changes.take();
                    let shown = this.update_in(cx, |this, window, cx| {
                        let mut panel = panel_of!(this);
                        this.disk_sync
                            .apply_disk_changes(&mut panel, taken, window, cx);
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
            fs,
            directory,
            language_registry,
            changes_view,
            watch: None,
            refresh: None,
            _show_changes: show_changes,
        }
    }

    pub(super) fn is_watching(&self) -> bool {
        self.watch.is_some()
    }

    pub(super) fn set_directory(&mut self, directory: PathBuf) {
        self.directory = directory;
    }

    pub(super) fn load_request(&self, changes: &[ChangedFile]) -> LoadRequest {
        LoadRequest {
            fs: self.fs.clone(),
            directory: self.directory.clone(),
            language_registry: self.language_registry.clone(),
            changes: changes.to_vec(),
        }
    }

    pub(crate) fn set_on_screen(
        &mut self,
        panel: &mut Panel<'_>,
        on_screen: bool,
        cx: &mut Context<Inspector>,
    ) {
        if self.is_watching() == on_screen {
            return;
        }
        if !on_screen {
            self.watch = None;
            self.editor_files = EditorFiles::default();
            return;
        }
        let (wanted, folders) = smol::channel::unbounded();
        let new_editors = EditorFiles::follow_new_editors(self.changes.clone(), cx);
        let task = cx.background_spawn(watch_folders(
            self.fs.clone(),
            self.directory.clone(),
            folders,
            self.changes.clone(),
        ));
        self.watch = Some(FolderWatch {
            folders: HashSet::default(),
            wanted,
            _task: task,
            _new_editors: new_editors,
        });
        self.sync_watch(panel, cx);
    }

    pub(super) fn sync_watch(&mut self, panel: &mut Panel<'_>, cx: &mut Context<Inspector>) {
        let root = self.directory.clone();
        let mut folders = super::file_tree::expanded_folders(&panel.tree.listings)
            .into_iter()
            .filter(|folder| is_in_open_folders(&panel.tree.listings, &root, folder))
            .collect::<HashSet<_>>();
        folders.extend(
            panel
                .tree
                .visible_chain_folders(panel.changes, panel.edit.as_ref()),
        );
        folders.extend(
            panel
                .tabs
                .iter()
                .filter_map(|tab| tab.path().parent().map(Path::to_path_buf)),
        );
        folders.insert(root);
        let Some(watch) = &mut self.watch else { return };
        if watch.folders != folders {
            watch.folders = folders.clone();
            watch.wanted.try_send(folders).ok();
        }
        self.editor_files.sync(&self.changes, panel.tabs, cx);
    }

    pub(super) fn apply_disk_changes(
        &mut self,
        panel: &mut Panel<'_>,
        changes: Changes,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        if !self.is_watching() {
            return;
        }
        if changes.editor_files {
            let collector = self.changes.clone();
            let tabs: &[FileTab] = panel.tabs;
            self.editor_files.sync(&collector, tabs, cx);
        }
        for path in changed_open_files(panel.tabs, &changes) {
            self.read_file_again(panel, &path, window, cx);
        }
        let chain_folders = panel
            .tree
            .visible_chain_folders(panel.changes, panel.edit.as_ref());
        let to_load = folders_to_load(FoldersToLoad {
            listings: &panel.tree.listings,
            changes: &changes,
            root: &self.directory,
            chain_folders: &chain_folders,
        });
        for folder in to_load {
            panel.tree.listings.load(self.fs.clone(), folder, cx);
        }
        if !changes.listings.is_empty() || !changes.folders.is_empty() {
            refresh_tree(self, panel, window, cx);
        }
    }
}

fn refresh_tree(
    sync: &DiskSync,
    panel: &mut Panel<'_>,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    panel.tree.invalidate_filter_index(cx);
    panel
        .tree
        .ignored
        .refresh(sync.fs.clone(), sync.directory.clone(), cx);
    let context = panel
        .tree
        .search_context_for(sync.fs.clone(), sync.directory.clone());
    panel.tree.rerun_filter(context, cx);
    let changes_vec = panel.changes.to_vec();
    let fs = sync.fs.clone();
    let changes_view = sync.changes_view.clone();
    panel
        .tree
        .check_deleted_files(&changes_vec, fs, changes_view, window, cx);
}

impl DiskSync {
    pub(crate) fn read_disk_again(
        &mut self,
        panel: &mut Panel<'_>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        self.refresh = None;
        let open_files: Vec<PathBuf> = panel
            .tabs
            .iter()
            .map(|tab| tab.path().to_path_buf())
            .collect();
        self.editor_files.sync(&self.changes, panel.tabs, cx);
        for path in open_files {
            self.read_file_again(panel, &path, window, cx);
        }
        let mut directories = super::file_tree::expanded_folders(&panel.tree.listings);
        directories.push(self.directory.clone());
        for directory in directories {
            panel.tree.listings.load(self.fs.clone(), directory, cx);
        }
        refresh_tree(self, panel, window, cx);
    }

    pub(super) fn read_file_again(
        &mut self,
        panel: &mut Panel<'_>,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let Some(is_loading) = panel
            .tabs
            .iter()
            .find(|tab| tab.path() == path)
            .map(|tab| tab.loading.is_loading)
        else {
            return;
        };
        if is_loading {
            if let Some(tab) = panel.tabs.iter_mut().find(|tab| tab.path() == path) {
                tab.loading.is_outdated = true;
            }
        } else {
            self.start_load(panel, path, window, cx);
        }
    }

    pub(super) fn start_load(
        &mut self,
        panel: &mut Panel<'_>,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let Some(started_at) = panel.tabs.iter().position(|tab| tab.path() == path) else {
            return;
        };
        let Some(tab) = panel.tabs.get_mut(started_at) else {
            return;
        };
        let previous_identity = tab.begin_load();
        let fs = self.fs.clone();
        let path = path.to_path_buf();
        let spawned = cx.spawn_in(window, async move |this, cx| {
            let metadata = fs.metadata(&path).await;
            let is_missing = matches!(metadata, Ok(None));
            let identity = metadata.log_err().flatten().as_ref().map(FileIdentity::of);
            let load = this.update_in(cx, |this, window, cx| {
                begin_loaded_file(
                    this,
                    LoadIntent {
                        path: &path,
                        started_at,
                        previous_identity,
                    },
                    is_missing,
                    window,
                    cx,
                )
            });
            let Ok(Some(load)) = load else { return };
            load.await;
            this.update_in(cx, |this, window, cx| {
                finish_loaded_file(
                    this,
                    LoadIntent {
                        path: &path,
                        started_at,
                        previous_identity,
                    },
                    identity,
                    window,
                    cx,
                );
            })
            .log_err();
        });
        if let Some(tab) = panel.tabs.get_mut(started_at) {
            tab.loading.task = spawned;
        }
    }

    pub(super) fn load_file_from_request(
        &self,
        path: PathBuf,
        tab: &FileTab,
        request: LoadRequest,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> Task<()> {
        let change = request
            .changes
            .iter()
            .find(|change| change.diff.path.as_path() == path.as_path());
        let deleted_change = tab.is_deleted() && change.is_some();
        if !deleted_change {
            match FileKind::of(&path) {
                kind @ (FileKind::Image | FileKind::Video)
                    if !path.extension().is_some_and(|extension| extension == "svg") =>
                {
                    return self.load_media(path, kind, cx);
                }
                FileKind::Image | FileKind::Video | FileKind::Audio | FileKind::Other => {}
            }
        }
        tab.load_text(request, window, cx)
    }

    pub(super) fn load_media(
        &self,
        path: PathBuf,
        kind: FileKind,
        cx: &mut Context<Inspector>,
    ) -> Task<()> {
        let fs = self.fs.clone();
        cx.spawn(async move |this, cx| {
            let metadata = fs.metadata(&path).await;
            this.update(cx, |this, cx| {
                let content = match metadata {
                    Ok(Some(metadata)) if !metadata.is_dir => {
                        let Some(tab) = this
                            .tabs
                            .iter_mut()
                            .find(|tab| tab.path() == path.as_path())
                        else {
                            return;
                        };
                        let is_shown =
                            matches!(tab.content, FileContent::Image(_) | FileContent::Video(_));
                        if is_shown && tab.disk.identity == Some(FileIdentity::of(&metadata)) {
                            return;
                        }
                        load_media_content(path.clone(), kind, cx)
                    }
                    Ok(_) => FileContent::Failed(gpui::SharedString::new_static(
                        "The file no longer exists.",
                    )),
                    Err(error) => FileContent::Failed(format!("{error:#}").into()),
                };
                let mut panel = panel_of!(this);
                set_tab_content(&mut panel, &path, content, cx);
            })
            .ok();
        })
    }

    pub(super) fn color(
        &self,
        buffer: Entity<language::Buffer>,
        path: PathBuf,
        cx: &mut Context<Inspector>,
    ) -> Task<()> {
        color_buffer(buffer, path, self.language_registry.clone(), cx)
    }

    pub(super) fn sync_file_diffs(
        &mut self,
        panel: &mut Panel<'_>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        for index in 0..panel.tabs.len() {
            if sync_deleted_tab(self, panel, index, window, cx) {
                continue;
            }
            sync_loaded_tab(self, panel, index, window, cx);
        }
    }

    pub(super) fn apply_file_place(
        &mut self,
        panel: &mut Panel<'_>,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let pending = panel
            .changes
            .iter()
            .find(|change| change.diff.path.as_path() == path)
            .is_some_and(|change| change.state == DiffState::Pending);
        let Some(tab) = panel.tabs.iter_mut().find(|tab| tab.path() == path) else {
            return;
        };
        apply_place(tab, pending, window, cx);
    }

    pub(super) fn handle_thread_event(
        &mut self,
        thread: &Entity<crate::thread::AgentThread>,
        event: &ThreadEvent,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        if !may_have_changed_files(thread, event, cx) || self.refresh.is_some() {
            return;
        }
        self.refresh = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(DISK_REFRESH_DELAY).await;
            this.update_in(cx, |this, window, cx| read_disk_again_of(this, window, cx))
                .log_err();
        }));
    }
}

fn may_have_changed_files(
    thread: &Entity<crate::thread::AgentThread>,
    event: &ThreadEvent,
    cx: &gpui::App,
) -> bool {
    let entries = thread.read(cx).shown_entries();
    match event {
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
    }
}

fn sync_deleted_tab(
    sync: &mut DiskSync,
    panel: &mut Panel<'_>,
    index: usize,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) -> bool {
    let Some(tab) = panel.tabs.get(index) else {
        return true;
    };
    if !tab.is_deleted() {
        return false;
    }
    let path = tab.path().to_path_buf();
    let change = panel
        .changes
        .iter()
        .find(|c| c.diff.path.as_path() == path.as_path());
    match deleted_failure(tab, change) {
        DeletedFailure::NotDeleted => false,
        DeletedFailure::Failed(message) => {
            set_failed_if_new(panel, index, message, cx);
            true
        }
        DeletedFailure::LoadAgain => {
            sync.read_file_again(panel, &path, window, cx);
            true
        }
        DeletedFailure::ShowLoaded => false,
    }
}

enum DeletedFailure {
    NotDeleted,
    Failed(gpui::SharedString),
    LoadAgain,
    ShowLoaded,
}

fn deleted_failure(tab: &FileTab, change: Option<&ChangedFile>) -> DeletedFailure {
    if let Some(note) = change.and_then(deleted_note) {
        return DeletedFailure::Failed(gpui::SharedString::from(note));
    }
    if change.is_none() {
        return DeletedFailure::Failed(gpui::SharedString::new_static(
            "The file no longer exists.",
        ));
    }
    if matches!(
        &tab.content,
        FileContent::Loaded { .. } | FileContent::Loading
    ) {
        DeletedFailure::ShowLoaded
    } else {
        DeletedFailure::LoadAgain
    }
}

fn set_failed_if_new(
    panel: &mut Panel<'_>,
    index: usize,
    message: gpui::SharedString,
    cx: &mut Context<Inspector>,
) {
    let already = panel
        .tabs
        .get(index)
        .is_some_and(|tab| matches!(&tab.content, FileContent::Failed(e) if e == &message));
    if !already {
        if let Some(t) = panel.tabs.get_mut(index) {
            t.set_content(FileContent::Failed(message))
        }
        cx.notify();
    }
}

fn sync_loaded_tab(
    sync: &mut DiskSync,
    panel: &mut Panel<'_>,
    index: usize,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let Some(tab) = panel.tabs.get(index) else {
        return;
    };
    let FileContent::Loaded { text_diff, editor } = &tab.content else {
        return;
    };
    let path = tab.path().to_path_buf();
    let base = desired_file_base(panel.changes, &path)
        .or_else(|| tab.diff.synced_base.clone())
        .unwrap_or(FileTabBase::Text);
    if tab.diff.is_synced(&base) {
        if tab.diff.place.is_some() {
            sync.apply_file_place(panel, &path, window, cx)
        }
        return;
    }
    let has_entry = panel
        .changes
        .iter()
        .any(|c| c.diff.path.as_path() == path.as_path());
    let buffer = text_diff.buffer.clone();
    let base_text = base_text(&base, &buffer, cx);
    let editor_id = editor.entity_id();
    let editor_handle = editor.downgrade();
    if has_entry {
        let multibuffer = editor.read(cx).rhs_editor().read(cx).buffer().clone();
        let buffer_id = buffer.read(cx).remote_id();
        let diff = text_diff.diff.clone();
        multibuffer.update(cx, |m, cx| {
            if m.diff_for(buffer_id).is_none() {
                m.add_diff(diff, cx)
            }
        });
    }
    let set_base = text_diff.set_base_text(base_text, cx);
    let task = cx.spawn_in(window, {
        let path = path.clone();
        async move |this, cx| {
            set_base.await;
            this.update_in(cx, |this, window, cx| {
                finish_diff_sync(
                    this,
                    DiffFinish {
                        path: &path,
                        editor_id,
                        base: &base,
                    },
                    window,
                    cx,
                )
            })
            .log_err();
        }
    });
    let _ = &editor_handle;
    if let Some(tab) = panel.tabs.get_mut(index) {
        tab.diff.task = task
    }
}

struct DiffFinish<'a> {
    path: &'a Path,
    editor_id: gpui::EntityId,
    base: &'a FileTabBase,
}

fn finish_diff_sync(
    this: &mut Inspector,
    finish: DiffFinish<'_>,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let DiffFinish {
        path,
        editor_id,
        base,
    } = finish;
    let Some(index) = this.tabs.iter().position(|tab| tab.path() == path) else {
        return;
    };
    let Some(tab) = this.tabs.get(index) else {
        return;
    };
    let same = match &tab.content {
        FileContent::Loaded { editor, .. } => editor.entity_id() == editor_id,
        _ => false,
    };
    if !same {
        return;
    }
    let editor_clone = tab.editor().cloned();
    if let Some(tab) = this.tabs.get_mut(index) {
        tab.diff.mark_loaded(base.clone())
    }
    if let Some(editor) = editor_clone {
        editor.update(cx, |e, cx| e.update_split(window, cx));
        let inspector = cx.weak_entity();
        configure_file_editor_sides(&editor, path, inspector, cx);
    }
    let mut panel = panel_of!(this);
    this.disk_sync
        .apply_file_place(&mut panel, path, window, cx);
}

pub(crate) fn read_disk_again_of(
    inspector: &mut Inspector,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let mut panel = panel_of!(inspector);
    inspector.disk_sync.read_disk_again(&mut panel, window, cx);
}

pub(crate) fn set_on_screen_of(
    inspector: &mut Inspector,
    on_screen: bool,
    cx: &mut Context<Inspector>,
) {
    let mut panel = panel_of!(inspector);
    inspector.disk_sync.set_on_screen(&mut panel, on_screen, cx);
}

fn changed_open_files(tabs: &[FileTab], changes: &Changes) -> Vec<PathBuf> {
    tabs.iter()
        .map(|t| t.path())
        .filter(|p| {
            changes.files.contains(*p) || p.parent().is_some_and(|f| changes.folders.contains(f))
        })
        .map(|p| p.to_path_buf())
        .collect()
}

struct FoldersToLoad<'a> {
    listings: &'a super::file_tree::FolderListings,
    changes: &'a Changes,
    root: &'a Path,
    chain_folders: &'a HashSet<PathBuf>,
}

fn folders_to_load(request: FoldersToLoad<'_>) -> Vec<PathBuf> {
    let FoldersToLoad {
        listings,
        changes,
        root,
        chain_folders,
    } = request;
    changes
        .listings
        .union(&changes.folders)
        .filter(|f| *f == root || listings.is_expanded(f) || chain_folders.contains(*f))
        .cloned()
        .collect()
}

fn is_in_open_folders(
    listings: &super::file_tree::FolderListings,
    root: &Path,
    folder: &Path,
) -> bool {
    folder
        .ancestors()
        .skip(1)
        .take_while(|a| *a != root)
        .all(|a| listings.is_expanded(a))
}

macro_rules! panel_of {
    ($this:expr) => {
        crate::inspector::disk_sync::Panel {
            tabs: &mut $this.tabs,
            tree: &mut $this.file_tree,
            changes: &$this.changes,
            edit: $this.file_actions.edit().cloned(),
            active_file: &mut $this.active_file,
            shown_before: &mut $this.shown_before,
        }
    };
}
pub(crate) use panel_of;
