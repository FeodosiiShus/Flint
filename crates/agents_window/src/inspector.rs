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
    KeyContext, Pixels, ScrollHandle, SharedString, Subscription, Task, WeakEntity, Window, px,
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
    thread::{AgentThread, DiffLine, DiffState, FileDiff},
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
pub(crate) mod disk_sync;
mod disk_watch;
mod editor_files;
mod file_actions;
pub(crate) mod file_tab;
pub(crate) mod file_tree;
mod file_view;
mod media;
mod messages;
mod moved_files;
mod note_count;
mod outdated_notes;
mod tab_strip;
#[cfg(test)]
mod tests;
mod text_diff;
mod toolbar;
pub(crate) mod working_folder_sync;

use changes_view::{ChangesView, ChangesViewEvent};
use disk_sync::{DiskSetup, DiskSync};
use file_actions::FileActions;
pub(crate) use file_actions::{
    DraggedFiles, PathMenuAction, PathMenuActions, path_menu, reveal_in_file_manager,
};
use file_tab::{FileParts, FileTab};
use file_tree::FileTree;
#[cfg(test)]
pub(crate) use file_tree::Listing;
pub(crate) use file_tree::{Folder, MAX_WALK_ENTRIES};
use file_view::FileTabPlace;
use text_diff::TextDiff;
use toolbar::PanelToolbar;

pub const INSPECTOR_WIDTH: f32 = 640.;
pub(crate) const INSPECTOR_MIN_WIDTH: f32 = 360.;
const INSPECTOR_WIDTH_FRACTION: f32 = 0.44;
/// Files larger than this are not shown; they are rarely source code.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
pub(super) const DISK_REFRESH_DELAY: Duration = Duration::from_millis(300);
pub(crate) fn panel_width(viewport_width: Pixels) -> Pixels {
    px((viewport_width.as_f32() * INSPECTOR_WIDTH_FRACTION)
        .clamp(INSPECTOR_MIN_WIDTH, INSPECTOR_WIDTH))
}

pub(crate) struct InspectorRegistration {
    pub(crate) directory: PathBuf,
    pub(crate) thread: Entity<AgentThread>,
    pub(crate) fs: Arc<dyn Fs>,
    pub(crate) language_registry: Option<Arc<LanguageRegistry>>,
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
    directory: PathBuf,
    thread: Entity<AgentThread>,
    fs: Arc<dyn Fs>,
    language_registry: Option<Arc<LanguageRegistry>>,
    changes: Vec<ChangedFile>,
    changes_revision: u64,
    #[cfg(test)]
    changes_reads: usize,
    changes_view: Entity<ChangesView>,
    file_tree: FileTree,
    open_tree_menu: Option<WeakEntity<ContextMenu>>,
    tabs: Vec<FileTab>,
    /// The file tab shown; `None` shows the changes.
    active_file: Option<PathBuf>,
    changes_tab_closed: bool,
    /// What was shown when the active file began to load, as `active_file`. It stays until the
    /// file is there or takes long enough to say that it loads.
    shown_before: Option<Option<PathBuf>>,
    toolbar: PanelToolbar,
    disk_refresh: Option<Task<()>>,
    disk_sync: DiskSync,
    file_actions: FileActions,
    loading: LoadingGate,
    focus_handle: FocusHandle,
    tabs_scroll: ScrollHandle,
    outdated_scroll: ScrollHandle,
    placed_width: Option<Pixels>,
    layout: PanelLayout,
    #[cfg(test)]
    pub(crate) renders: usize,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<InspectorEvent> for Inspector {}

impl Inspector {
    pub fn new(
        registration: InspectorRegistration,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let InspectorRegistration {
            directory,
            thread,
            fs,
            language_registry,
        } = registration;
        let file_tree = FileTree::new(directory.clone(), window, cx);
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
            cx.observe_self(|this, cx| {
                for tab in &this.tabs {
                    tab.pause_video_hidden(this.active_file.as_deref(), cx);
                }
            }),
            cx.observe_in(&thread, window, |this, _, window, cx| {
                this.refresh_changes(window, cx)
            }),
            cx.subscribe_in(&thread, window, |this, thread, event, window, cx| {
                this.disk_sync
                    .handle_thread_event(thread, event, window, cx);
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.disk_sync.read_disk_again(
                        &mut this.tabs,
                        &mut this.file_tree,
                        &this.changes,
                        window,
                        cx,
                    );
                }
            }),
        ];
        let changes_revision = thread.read(cx).changes_revision();
        let changes_view_for_disk = changes_view.clone();
        let mut this = Self {
            directory: directory.clone(),
            thread,
            fs: fs.clone(),
            language_registry: language_registry.clone(),
            changes: Vec::new(),
            changes_revision,
            #[cfg(test)]
            changes_reads: 0,
            changes_view,
            file_tree,
            open_tree_menu: None,
            tabs: Vec::new(),
            active_file: None,
            changes_tab_closed: false,
            shown_before: None,
            toolbar: PanelToolbar::new(language_registry.clone(), window, cx),
            disk_refresh: None,
            disk_sync: DiskSync::new(
                DiskSetup {
                    fs: fs.clone(),
                    directory: directory.clone(),
                    language_registry: language_registry.clone(),
                    changes_view: changes_view_for_disk,
                },
                window,
                cx,
            ),
            file_actions,
            loading: LoadingGate::new(),
            focus_handle: cx.focus_handle(),
            tabs_scroll: ScrollHandle::new(),
            outdated_scroll: ScrollHandle::new(),
            placed_width: None,
            layout: PanelLayout::Beside,
            #[cfg(test)]
            renders: 0,
            _subscriptions: subscriptions,
        };
        this.changes = this.read_changes(cx);
        this.sync_changes();
        let changes = this.changes.clone();
        let deleted_files = this.file_tree.deleted.snapshot();
        let changes_view = this.changes_view.clone();
        changes_view.update(cx, |view, cx| {
            view.set_changes(&changes, &deleted_files, window, cx);
        });
        this.file_tree
            .ignored
            .refresh(this.fs.clone(), this.directory.clone(), cx);
        this.file_tree.check_deleted_files(
            &this.changes.clone(),
            this.fs.clone(),
            this.changes_view.clone(),
            window,
            cx,
        );
        this.file_tree.listings.load(this.fs.clone(), directory, cx);
        let _ = &this.disk_refresh;
        this.disk_sync.language_registry = this.language_registry.clone();
        this
    }

    pub(crate) fn place(&mut self, width: Pixels, layout: PanelLayout, cx: &mut Context<Self>) {
        if self.placed_width == Some(width) && self.layout == layout {
            return;
        }
        self.placed_width = Some(width);
        self.layout = layout;
        cx.notify();
    }

    fn width(&self, window: &Window) -> Pixels {
        self.placed_width
            .unwrap_or_else(|| panel_width(window.viewport_size().width))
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
        let editor = self.changes_view.read(cx).editor().clone();
        self.keep_focus_of_editor(&editor, window, cx);
    }

    fn keep_focus_of_shown(&self, window: &mut Window, cx: &mut App) {
        match &self.active_file {
            Some(path) => {
                if let Some(tab) = self.tabs.iter().find(|tab| tab.path() == path.as_path()) {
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
        if self.active_file.as_deref() != Some(path.as_path()) {
            self.keep_focus_of_shown(window, cx);
        }
        let reveal_path = path.clone();
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|tab| tab.path() == path.as_path())
        {
            self.shown_before = None;
            if let Some(row) = row {
                tab.diff.place = Some(FileTabPlace::Row(row));
            }
            self.active_file = Some(path.clone());
            self.disk_sync
                .apply_file_place(&mut self.tabs, &self.changes, &path, window, cx);
            self.disk_sync
                .read_file_again(&mut self.tabs, &path, window, cx);
        } else {
            self.tabs.push(FileTab::new(path.clone()));
            if let Some(tab) = self.tabs.last_mut() {
                tab.diff.place = Some(match row {
                    Some(row) => FileTabPlace::Row(row),
                    None => FileTabPlace::FirstChange,
                });
            }
            self.disk_sync.start_load(&mut self.tabs, &path, window, cx);
            let folders = crate::inspector::file_tree::folders_to_watch(
                &mut self.file_tree,
                crate::inspector::file_tree::WatchArgs {
                    changes: &self.changes,
                    edit: self.file_actions.edit(),
                    tab_parents: crate::inspector::file_tree::tab_parents(&self.tabs),
                },
            );
            self.disk_sync.sync_watch(folders, &self.tabs, cx);
            if self.shown_before.is_none() {
                self.shown_before = Some(self.active_file.clone());
            }
            self.active_file = Some(path);
        }
        if self.file_tree.settings.auto_reveal_entries() {
            file_tree::reveal_path(self, &reveal_path, cx);
        }
        cx.notify();
    }

    pub fn close_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.iter().position(|tab| tab.path() == path) else {
            return;
        };
        let closed = self.tabs.remove(index);
        let folders = crate::inspector::file_tree::folders_to_watch(
            &mut self.file_tree,
            crate::inspector::file_tree::WatchArgs {
                changes: &self.changes,
                edit: self.file_actions.edit(),
                tab_parents: crate::inspector::file_tree::tab_parents(&self.tabs),
            },
        );
        self.disk_sync.sync_watch(folders, &self.tabs, cx);
        self.shown_before = None;
        file_tab::keep_focus_of_content(&closed.content, &self.focus_handle, window, cx);
        if self.active_file.as_deref() == Some(path) {
            // The tab that slides into the closed one's place, as browsers do.
            self.active_file = self
                .tabs
                .get(index)
                .or_else(|| index.checked_sub(1).and_then(|index| self.tabs.get(index)))
                .map(|tab| tab.path().to_path_buf());
        }
        if self.changes_tab_closed && self.tabs.is_empty() {
            self.close_with_last_tab(cx);
        }
        cx.notify();
    }

    fn close_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_file.clone() {
            Some(path) => self.close_file(&path, window, cx),
            None => self.close_changes(window, cx),
        }
    }

    fn close_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_file.is_none() {
            self.keep_focus_of_changes_view(window, cx);
        }
        let Some(first_file) = self.tabs.first().map(|tab| tab.path().to_path_buf()) else {
            self.close_with_last_tab(cx);
            return;
        };
        self.changes_tab_closed = true;
        self.shown_before = None;
        self.active_file.get_or_insert(first_file);
        cx.notify();
    }

    fn close_with_last_tab(&mut self, cx: &mut Context<Self>) {
        self.changes_tab_closed = false;
        cx.emit(InspectorEvent::Close);
    }

    pub fn show_changes(&mut self, cx: &mut Context<Self>) {
        self.changes_tab_closed = false;
        self.active_file = None;
        self.shown_before = None;
        cx.notify();
    }

    /// Shows the changes tab and takes the diff to the first note of `path`.
    pub(crate) fn show_first_note(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_file.is_some() {
            self.keep_focus_of_shown(window, cx);
        }
        self.show_changes(cx);
        self.changes_view.update(cx, |view, cx| {
            view.reveal_first_note_for_path(path, window, cx)
        });
    }

    /// Shows the changes with those of `path` open and at the top.
    pub(crate) fn show_change(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_file.is_some() {
            self.keep_focus_of_shown(window, cx);
        }
        self.show_changes(cx);
        self.changes_view
            .update(cx, |view, cx| view.reveal(path, window, cx));
    }

    #[cfg(test)]
    pub(crate) fn active_file(&self) -> Option<&Path> {
        self.active_file.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn active_file_text(&self, cx: &App) -> Option<String> {
        let path = self.active_file.as_ref()?;
        let tab = self.tabs.iter().find(|tab| tab.path() == path.as_path())?;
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
        let directory = self.directory.clone();
        cx.background_spawn(async move {
            util::external_terminal::open_in_external_terminal(&directory).await
        })
        .detach_and_log_err(cx);
    }

    /// Whether something the panel shows is still being read.
    fn is_loading(&self) -> bool {
        self.tabs
            .iter()
            .any(|tab| matches!(tab.content, FileContent::Loading))
            || self.file_tree.listings.any_loading()
            || self.file_tree.filter.searching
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
        if self.file_tree.settings.sync_settings(cx) {
            self.file_tree.display.invalidate_rows();
        }
        self.loading.set_loading(self.is_loading(), cx);
        let width = self.width(window);
        let show_tree = self.file_tree.display.shows_tree();
        let shown_file = match &self.shown_before {
            Some(before) if !self.loading.placeholder_visible() => before,
            Some(_) | None => &self.active_file,
        };
        let content = match shown_file
            .as_ref()
            .and_then(|path| self.tabs.iter().find(|tab| tab.path() == path.as_path()))
        {
            Some(tab) => {
                let change = self
                    .changes
                    .iter()
                    .find(|change| change.diff.path.as_path() == tab.path());
                let counts = change.and_then(|change| change.counts().lines());
                let has_change = change.is_some();
                let has_editor = tab.editor().is_some();
                let change_controls = (has_change && has_editor)
                    .then(|| self.change_controls(tab.editor().expect("checked"), cx));
                let diff_controls = (has_change && has_editor)
                    .then(|| self.diff_style_controls(tab.editor().expect("checked"), cx));
                tab.render(
                    FileParts {
                        directory: &self.directory,
                        counts,
                        change_controls,
                        diff_controls,
                        placeholder_visible: self.loading.placeholder_visible(),
                    },
                    cx,
                )
            }
            None => self.render_changes(cx),
        };
        let tab_strip = self.render_tab_strip(window, cx);
        let search_row = self.render_search_row(cx);
        let tree = show_tree.then(|| {
            let paint = file_tree::TreePaint {
                changes: Rc::from(self.changes.clone()),
                directory: self.directory.clone(),
                fs: self.disk_sync.fs.clone(),
                active_file: self.active_file.clone(),
                open_menu: self.open_tree_menu.clone(),
                changes_view: self.changes_view.clone(),
                placeholder_visible: self.loading.placeholder_visible(),
                sizing: file_tree::TreeSizing {
                    width: file_tree::size::TreeWidth::at(width, cx),
                },
                editing: file_tree::TreeEditing {
                    name_edit: self.file_actions.edit().cloned(),
                    name_editor: self.file_actions.name_editor().clone(),
                    validation: self.file_actions.validation().clone(),
                },
            };
            self.file_tree.render(&paint, window, cx)
        });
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
