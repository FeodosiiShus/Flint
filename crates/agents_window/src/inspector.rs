use collections::{HashMap, HashSet};
use std::{
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context as _, Result, anyhow};
use editor::{Editor, SplittableEditor};
use file_icons::FileIcons;
use fs::Fs;
use futures::StreamExt as _;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable,
    ImageSource, Pixels, ScrollHandle, SharedString, Subscription, Task, WeakEntity, Window, px,
    uniform_list,
};
use language::{Buffer, LanguageRegistry};
use media_viewer::{ImageView, VideoView};
use theme::ActiveTheme as _;
use ui::{
    CloseButton, CloseButtonSize, ContextMenu, ContextMenuEntry, EmptyState, IconButtonShape,
    LIST_ROW_HEIGHT, LoadingGate, PillTab, SIDEBAR_INSET, TAB_ROW_HEIGHT, TabCloseSlot, Tooltip,
    prelude::*, right_click_menu, tab_row_button,
};
use util::ResultExt as _;

use crate::{
    CloseSession, ToggleReview, open_in_editor,
    thread::{AgentThread, DiffLine, DiffState, FileDiff, FileKind, ThreadEntry, ThreadEvent},
    thread_view::{
        KnownCounts, files_changed_label, line_counts, named, relative_path, sum_of_counts,
    },
};

mod change_refresh;
mod changes;
mod changes_view;
mod diff_comment;
mod diff_note_blocks;
mod diff_note_origin;
mod diff_notes;
mod disk_sync;
mod disk_watch;
mod editor_files;
mod file_actions;
mod file_tree;
mod file_view;
mod folder_changes;
mod folder_files;
mod media;
mod messages;
mod moved_files;
mod note_count;
mod open_tabs;
mod outdated_notes;
mod panel_place;
mod session_folder;
mod tab_strip;
#[cfg(test)]
mod tests;
mod text_diff;
mod toolbar;
mod working_folder_sync;

use changes_view::{ChangesView, ChangesViewEvent};
use disk_sync::DiskSync;
use file_actions::FileActions;
pub(crate) use file_actions::{
    DraggedFiles, PathMenuAction, PathMenuActions, path_menu, reveal_in_file_manager,
};
use file_tree::FileTree;
pub(crate) use file_tree::{
    Folder, Listing, MAX_WALK_ENTRIES, is_skipped_directory, read_metadata,
};
use folder_changes::FolderChanges;
use folder_files::FolderFiles;
use messages::loading_message;
use moved_files::FileIdentity;
use open_tabs::OpenTabs;
use panel_place::PanelPlace;
use session_folder::SessionFolder;
pub(crate) use session_folder::SessionSpec;
use text_diff::TextDiff;
use toolbar::PanelToolbar;

pub const INSPECTOR_WIDTH: f32 = 640.;
pub(crate) const INSPECTOR_MIN_WIDTH: f32 = 360.;
const INSPECTOR_WIDTH_FRACTION: f32 = 0.44;
/// Files larger than this are not shown; they are rarely source code.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// How long the panel waits after a command of the agent before it reads the disk again. Commands
/// that end within that time cost one reading.
const DISK_REFRESH_DELAY: Duration = Duration::from_millis(300);

pub(crate) fn panel_width(viewport_width: Pixels) -> Pixels {
    px((viewport_width.as_f32() * INSPECTOR_WIDTH_FRACTION)
        .clamp(INSPECTOR_MIN_WIDTH, INSPECTOR_WIDTH))
}

pub enum InspectorEvent {
    OpenInFlint(PathBuf, Option<u32>),
    Close,
    ToggleExpanded,
    AddToMessage(Vec<PathBuf>),
}

/// How the panel stands in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelLayout {
    Beside,
    /// The user gave it the place of the conversation.
    Expanded,
    /// The window has no room for both.
    Covering,
}

enum FileContent {
    Loading,
    Loaded {
        text_diff: TextDiff,
        editor: Entity<SplittableEditor>,
    },
    Image(Entity<ImageView>),
    Video(Entity<VideoView>),
    Failed(SharedString),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileTabPlace {
    FirstChange,
    Row(u32),
}

#[derive(Clone, Debug)]
enum FileTabBase {
    Text,
    Committed(Arc<FileDiff>),
}

impl PartialEq for FileTabBase {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text, Self::Text) => true,
            (Self::Committed(one), Self::Committed(other)) => {
                Arc::ptr_eq(one, other) || one.old_text == other.old_text
            }
            (Self::Text, Self::Committed(_)) | (Self::Committed(_), Self::Text) => false,
        }
    }
}

struct FileTab {
    path: PathBuf,
    content: FileContent,
    /// The file that was read last, to find it again under another name.
    identity: Option<FileIdentity>,
    is_deleted: bool,
    is_loading: bool,
    /// The file changed while it was being read.
    is_outdated: bool,
    place: Option<FileTabPlace>,
    text_revision: u64,
    synced_text: u64,
    synced_base: Option<FileTabBase>,
    _editor_sides: Option<Subscription>,
    _diff_sync: Task<()>,
    _load: Task<()>,
}

#[derive(Clone)]
pub(crate) struct ChangedFile {
    /// Shared with the thread: every streamed chunk refreshes the changes, which must not copy
    /// the files' texts each time.
    diff: Arc<FileDiff>,
    lines: Arc<[DiffLine]>,
    added: usize,
    removed: usize,
    version: usize,
    state: DiffState,
    renamed_from: Option<PathBuf>,
}

impl ChangedFile {
    fn counts(&self) -> KnownCounts {
        KnownCounts::new(self.state, &self.lines, (self.added, self.removed))
    }
}

/// The files of one agent session: what the agent changed, the files opened
/// to read, and the folder's tree.
pub struct Inspector {
    session: SessionFolder,
    focus_handle: FocusHandle,
    folder: FolderChanges,
    files: FolderFiles,
    open_tabs: OpenTabs,
    disk: DiskSync,
    placement: PanelPlace,
    #[cfg(test)]
    pub(crate) renders: usize,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<InspectorEvent> for Inspector {}

impl Inspector {
    pub fn new(spec: SessionSpec, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let SessionSpec {
            directory,
            thread,
            fs,
            language_registry,
        } = spec;
        let file_tree = FileTree::new(window, cx);
        let file_actions = FileActions::new(window, cx);
        let inspector = cx.weak_entity();
        let changes_view = cx.new(|cx| {
            ChangesView::new(
                directory.clone(),
                language_registry.clone(),
                inspector,
                window,
                cx,
            )
        });
        let subscriptions = vec![
            cx.subscribe_in(
                &changes_view,
                window,
                |this, _, event: &ChangesViewEvent, window, cx| match event {
                    ChangesViewEvent::OpenFile { path, row } => {
                        this.open_file_at(path.clone(), Some(*row), window, cx);
                    }
                },
            ),
            cx.observe(&changes_view, |_, _, cx| cx.notify()),
            cx.observe_self(Self::pause_hidden_videos),
            cx.observe_in(&thread, window, |this, _, window, cx| {
                this.refresh_changes(window, cx)
            }),
            cx.subscribe_in(&thread, window, Self::handle_thread_event),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.read_disk_again(window, cx);
                }
            }),
        ];
        let changes_revision = thread.read(cx).changes_revision();
        let mut this = Self {
            session: SessionFolder::from_spec(SessionSpec {
                directory: directory.clone(),
                thread,
                fs,
                language_registry: language_registry.clone(),
            }),
            focus_handle: cx.focus_handle(),
            folder: FolderChanges {
                changes: Vec::new(),
                revision: changes_revision,
                #[cfg(test)]
                reads: 0,
                view: changes_view,
            },
            files: FolderFiles::new(file_tree, file_actions),
            open_tabs: OpenTabs::new(),
            disk: DiskSync::new(window, cx),
            placement: PanelPlace::new(PanelToolbar::new(language_registry, window, cx)),
            #[cfg(test)]
            renders: 0,
            _subscriptions: subscriptions,
        };
        this.folder.changes = this.read_changes(cx);
        this.sync_changes();
        let changes = this.folder.changes.clone();
        let deleted_files = this.files.tree.deleted_files.clone();
        let changes_view = this.folder.view.clone();
        changes_view.update(cx, |view, cx| {
            view.set_changes(&changes, &deleted_files, window, cx);
        });
        this.refresh_ignored(cx);
        this.check_deleted_files(window, cx);
        this.load_directory(directory, cx);
        this
    }

    pub(crate) fn place(&mut self, width: Pixels, layout: PanelLayout, cx: &mut Context<Self>) {
        if self.placement.place(width, layout) {
            cx.notify();
        }
    }

    fn width(&self, window: &Window) -> Pixels {
        self.placement.width(window)
    }

    /// Takes the focus from a part of the panel that goes, so that the keys keep working.
    fn keep_focus_of(&self, part: &FocusHandle, window: &mut Window, cx: &mut App) {
        if part.contains_focused(window, cx) {
            window.focus(&self.focus_handle, cx);
        }
    }

    fn keep_focus_of_editor(
        &self,
        editor: &Entity<SplittableEditor>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (rhs_editor, lhs_editor) = {
            let editor = editor.read(cx);
            (editor.rhs_editor().clone(), editor.lhs_editor().cloned())
        };
        self.keep_focus_of(&rhs_editor.focus_handle(cx), window, cx);
        if let Some(lhs_editor) = lhs_editor {
            self.keep_focus_of(&lhs_editor.focus_handle(cx), window, cx);
        }
    }

    fn keep_focus_of_content(&self, content: &FileContent, window: &mut Window, cx: &mut App) {
        match content {
            FileContent::Loaded { editor, .. } => {
                self.keep_focus_of_editor(editor, window, cx);
            }
            FileContent::Image(view) => self.keep_focus_of(&view.focus_handle(cx), window, cx),
            FileContent::Video(view) => self.keep_focus_of(&view.focus_handle(cx), window, cx),
            FileContent::Loading | FileContent::Failed(_) => {}
        }
    }

    fn keep_focus_of_changes_view(&self, window: &mut Window, cx: &mut App) {
        let editor = self.folder.view.read(cx).editor().clone();
        self.keep_focus_of_editor(&editor, window, cx);
    }

    fn keep_focus_of_shown(&self, window: &mut Window, cx: &mut App) {
        match self.open_tabs.file() {
            Some(path) => {
                if let Some(tab) = self.open_tabs.tabs.iter().find(|tab| tab.path == path) {
                    self.keep_focus_of_content(&tab.content, window, cx);
                }
            }
            None => self.keep_focus_of_changes_view(window, cx),
        }
    }

    /// Opens a file in a tab, or shows its tab as the file is now if it is open already.
    pub fn open_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_file_at(path, None, window, cx);
    }

    pub(crate) fn open_file_at(
        &mut self,
        path: PathBuf,
        row: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.open_tabs.is_showing_file(path.as_path()) {
            self.keep_focus_of_shown(window, cx);
        }
        let reveal_path = path.clone();
        let is_open = self.open_tabs.tabs.iter().any(|tab| tab.path == path);
        if is_open {
            self.open_tabs.show_open_file(path.clone());
        }
        if let Some(tab) = self.open_tabs.tabs.iter_mut().find(|tab| tab.path == path) {
            if let Some(row) = row {
                tab.place = Some(FileTabPlace::Row(row));
            }
            self.apply_file_place(&path, window, cx);
            self.read_file_again(&path, window, cx);
        } else {
            self.open_tabs.tabs.push(FileTab::new(path.clone()));
            if let Some(tab) = self.open_tabs.tabs.last_mut() {
                tab.place = Some(match row {
                    Some(row) => FileTabPlace::Row(row),
                    None => FileTabPlace::FirstChange,
                });
            }
            self.start_load(&path, window, cx);
            self.sync_disk_watch(cx);
            self.open_tabs.show_loading_file(path);
        }
        if self.files.tree.auto_reveal_entries {
            self.reveal_in_tree(&reveal_path, cx);
        }
        cx.notify();
    }

    pub fn close_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.open_tabs.tabs.iter().position(|tab| tab.path == path) else {
            return;
        };
        let closed = self.open_tabs.tabs.remove(index);
        self.sync_disk_watch(cx);
        self.keep_focus_of_content(&closed.content, window, cx);
        // The tab that slides into the closed one's place, as browsers do.
        self.open_tabs.show_after_closing(index, path);
        if self.open_tabs.is_changes_tab_closed() && self.open_tabs.is_empty() {
            self.close_with_last_tab(cx);
        }
        cx.notify();
    }

    fn close_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.open_tabs.file().map(Path::to_path_buf) {
            Some(path) => self.close_file(&path, window, cx),
            None => self.close_changes(window, cx),
        }
    }

    fn close_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_tabs.shows_changes() {
            self.keep_focus_of_changes_view(window, cx);
        }
        if self.open_tabs.close_changes_tab().is_none() {
            self.close_with_last_tab(cx);
            return;
        }
        cx.notify();
    }

    fn close_with_last_tab(&mut self, cx: &mut Context<Self>) {
        self.open_tabs.reopen_changes_tab();
        cx.emit(InspectorEvent::Close);
    }

    pub fn show_changes(&mut self, cx: &mut Context<Self>) {
        self.open_tabs.show_changes();
        cx.notify();
    }

    /// Shows the changes tab and takes the diff to the first note of `path`.
    pub(crate) fn show_first_note(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_tabs.file().is_some() {
            self.keep_focus_of_shown(window, cx);
        }
        self.show_changes(cx);
        self.folder.view.update(cx, |view, cx| {
            view.reveal_first_note_for_path(path, window, cx)
        });
    }

    /// Shows the changes with those of `path` open and at the top.
    pub(crate) fn show_change(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_tabs.file().is_some() {
            self.keep_focus_of_shown(window, cx);
        }
        self.show_changes(cx);
        self.folder
            .view
            .update(cx, |view, cx| view.reveal(path, window, cx));
    }

    #[cfg(test)]
    pub(crate) fn active_file(&self) -> Option<&Path> {
        self.open_tabs.file()
    }

    #[cfg(test)]
    pub(crate) fn active_file_text(&self, cx: &App) -> Option<String> {
        let path = self.open_tabs.file()?;
        let tab = self.open_tabs.tabs.iter().find(|tab| &tab.path == path)?;
        match &tab.content {
            FileContent::Loaded { text_diff, .. } => Some(text_diff.buffer.read(cx).text()),
            FileContent::Loading
            | FileContent::Image(_)
            | FileContent::Video(_)
            | FileContent::Failed(_) => None,
        }
    }

    /// Opens a terminal in the session's folder: Ghostty when it is
    /// installed, otherwise the system's terminal.
    pub fn open_terminal(&self, cx: &App) {
        let directory = self.session.directory.clone();
        cx.background_spawn(async move {
            util::external_terminal::open_in_external_terminal(&directory).await
        })
        .detach_and_log_err(cx);
    }

    fn set_content(&mut self, path: &Path, content: FileContent, cx: &mut Context<Self>) {
        let is_loaded = matches!(&content, FileContent::Loaded { .. });
        if let Some(tab) = self.open_tabs.tabs.iter_mut().find(|tab| tab.path == path) {
            if is_loaded {
                tab.text_revision += 1;
                tab.synced_base = None;
            }
            tab.content = content;
        }
        self.open_tabs.finish_loading(path);
        cx.notify();
    }

    /// Whether something the panel shows is still being read.
    fn is_loading(&self) -> bool {
        self.open_tabs
            .tabs
            .iter()
            .any(|tab| matches!(tab.content, FileContent::Loading))
            || self
                .files
                .tree
                .listings
                .values()
                .any(|listing| matches!(listing, Listing::Loading))
            || self.files.tree.filter_searching
    }
}

impl Focusable for Inspector {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Inspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        if self.files.tree.sync_settings(cx) {
            self.files.tree.tree_rows = None;
        }
        self.open_tabs.loading.set_loading(self.is_loading(), cx);
        let width = self.width(window);
        let show_tree = self.shows_tree();
        let content = match self
            .open_tabs
            .drawn_file()
            .and_then(|path| self.open_tabs.tabs.iter().find(|tab| tab.path == path))
        {
            Some(tab) => self.render_file(tab, cx),
            None => self.render_changes(cx),
        };
        let tab_strip = self.render_tab_strip(window, cx);
        let search_row = self.render_search_row(cx);
        let tree_width = self.tree_width(width, cx);
        let tree = show_tree.then(|| self.render_tree(tree_width, window, cx));
        let panel = v_flex()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .uncovered_surface(cx)
            .child(tab_strip)
            .children(search_row)
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .h_full()
                            .overflow_hidden()
                            .child(content),
                    )
                    .children(tree),
            );
        let content = div()
            .key_context("Inspector")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &CloseSession, window, cx| {
                this.close_active_tab(window, cx);
            }))
            .debug_selector(|| "agents-inspector".into())
            .size_full()
            .child(panel);
        self.with_search_actions(content, cx)
            .w(width)
            .min_w_0()
            .h_full()
            .min_h_0()
            .flex_none()
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(crate) fn file_icon(path: &Path, cx: &App) -> Icon {
    FileIcons::get_icon(path, cx)
        .map(Icon::from_path)
        .unwrap_or_else(|| Icon::new(IconName::File))
        .size(IconSize::Medium)
}

async fn load_text(fs: &dyn Fs, path: &Path) -> Result<String> {
    let metadata = fs
        .metadata(path)
        .await?
        .context("The file no longer exists.")?;
    if metadata.is_dir {
        return Err(anyhow!("This is a folder."));
    }
    if metadata.len > MAX_FILE_BYTES {
        return Err(anyhow!(
            "This file is too large to show ({:.1} MB).",
            metadata.len as f64 / (1024. * 1024.)
        ));
    }
    let bytes = fs.load_bytes(path).await?;
    if (bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]))
        && bytes.len() % 2 != 0
    {
        return Err(anyhow!("This is a binary file."));
    }
    project::git_store::decode_git_text(bytes).map_err(|_| anyhow!("This is a binary file."))
}
