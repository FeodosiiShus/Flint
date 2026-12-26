use std::{
    collections::{HashMap, HashSet, VecDeque},
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context as _, Result, anyhow};
use editor::{Editor, EditorElement, EditorStyle};
use file_icons::FileIcons;
use fs::{Fs, MTime};
use futures::{StreamExt as _, future::Either};
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla,
    ImageSource, ListAlignment, ListOffset, ListState, Pixels, ScrollHandle, ScrollStrategy,
    SharedString, Stateful, Subscription, Task, UniformListScrollHandle, Window, list, px,
    uniform_list,
};
use language::{Buffer, LanguageRegistry, language_settings::SoftWrap};
use media_viewer::{ImageView, VideoView};
use menu::{Cancel, Confirm, SelectNext, SelectPrevious};
use theme::ActiveTheme as _;
use ui::{
    CloseButton, CloseButtonSize, ContextMenu, ContextMenuEntry, GLASS_RADIUS_SMALL,
    IconButtonShape, LoadingGate, ToolbarWidgetColors, Tooltip, prelude::*, right_click_menu,
};
use util::ResultExt as _;
use zed_actions::editor::{MoveDown, MoveUp};

use crate::{
    CloseSession, ToggleReview, open_in_editor,
    sidebar::{search_field, splice_changed_items},
    text_style::AgentText,
    thread::{AgentThread, DiffLine, DiffState, FileDiff, FileKind, ThreadEntry, ThreadEvent},
    thread_view::{
        KnownCounts, PreparedDiff, TextMetrics, change_name, copyable, files_changed_label,
        line_counts, named, relative_path, render_diff, sum_of_counts,
    },
};

#[cfg(test)]
mod tests;

pub const INSPECTOR_WIDTH: f32 = 640.;
pub(crate) const INSPECTOR_MIN_WIDTH: f32 = 360.;
const INSPECTOR_WIDTH_FRACTION: f32 = 0.44;
const TREE_WIDTH: f32 = 180.;
/// How much of a narrow panel the tree takes once it was asked for.
const TREE_MAX_FRACTION: f32 = 0.5;
/// In a panel at least this wide the tree always shows.
const TREE_VISIBLE_MIN_WIDTH: f32 = 560.;
/// Files larger than this are not shown; they are rarely source code.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// How many bytes are checked for a NUL byte to tell binary files apart.
const BINARY_PROBE_BYTES: usize = 8 * 1024;
/// How far past the panel's edges changed files are laid out.
const CHANGES_OVERDRAW: Pixels = px(300.);
/// How long an opened file waits for its colors before it shows without them.
const COLORS_DEADLINE: Duration = Duration::from_millis(100);
/// How long the panel waits after a command of the agent before it reads the disk again. Commands
/// that end within that time cost one reading.
const DISK_REFRESH_DELAY: Duration = Duration::from_millis(300);
const MAX_WALK_ENTRIES: usize = 20_000;
const MAX_FILTER_RESULTS: usize = 200;
/// Directories the filter does not search: they are large and rarely what
/// anyone looks for.
const SKIPPED_DIRECTORIES: &[&str] = &[".git", "node_modules", "target"];
const HIDDEN_ENTRIES: &[&str] = &[".git"];

pub(crate) fn panel_width(viewport_width: Pixels) -> Pixels {
    px((viewport_width.as_f32() * INSPECTOR_WIDTH_FRACTION)
        .clamp(INSPECTOR_MIN_WIDTH, INSPECTOR_WIDTH))
}

pub enum InspectorEvent {
    OpenInFlint(PathBuf),
    Close,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TreeEntry {
    path: PathBuf,
    is_dir: bool,
}

#[derive(PartialEq)]
enum Listing {
    Loading,
    Loaded(Vec<TreeEntry>),
    Failed(SharedString),
}

enum FileContent {
    Loading,
    Loaded {
        buffer: Entity<Buffer>,
        editor: Entity<Editor>,
    },
    Image(Entity<ImageView>),
    Video(Entity<VideoView>),
    Failed(SharedString),
}

struct FileTab {
    path: PathBuf,
    content: FileContent,
    /// When the shown picture or video was last written.
    modified: Option<MTime>,
    _load: Task<()>,
}

/// One line of the folder's tree or of the files found in it.
#[derive(Clone, Debug, PartialEq)]
enum TreeRow {
    Directory {
        path: PathBuf,
        depth: usize,
        expanded: bool,
        changed: bool,
    },
    File {
        path: PathBuf,
        depth: usize,
        status: Option<Color>,
    },
    Match {
        path: PathBuf,
        parent: SharedString,
        status: Option<Color>,
    },
    Message {
        text: SharedString,
        depth: usize,
    },
    /// Holds the place of rows that are not there yet, and says so once that takes a while.
    Loading {
        text: &'static str,
        depth: usize,
    },
}

impl TreeRow {
    /// The file or folder of this line, unless the line only says something.
    fn path(&self) -> Option<&Path> {
        match self {
            Self::Directory { path, .. } | Self::File { path, .. } | Self::Match { path, .. } => {
                Some(path)
            }
            Self::Message { .. } | Self::Loading { .. } => None,
        }
    }

    fn is_directory(&self) -> bool {
        match self {
            Self::Directory { .. } => true,
            Self::File { .. }
            | Self::Match { .. }
            | Self::Message { .. }
            | Self::Loading { .. } => false,
        }
    }
}

struct ChangedFile {
    /// Shared with the thread: every streamed chunk refreshes the changes, which must not copy
    /// the files' texts each time.
    diff: Arc<FileDiff>,
    renamed_from: Option<PathBuf>,
    lines: Arc<[DiffLine]>,
    added: usize,
    removed: usize,
    /// How often the agent has written the file; the tool that will write it is announced before.
    writes: usize,
    state: DiffState,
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
    collapsed_changes: HashSet<PathBuf>,
    tabs: Vec<FileTab>,
    /// The file tab shown; `None` shows the changes.
    active_file: Option<PathBuf>,
    changes_tab_closed: bool,
    /// What was shown when the active file began to load, as `active_file`. It stays until the
    /// file is there or takes long enough to say that it loads.
    shown_before: Option<Option<PathBuf>>,
    listings: HashMap<PathBuf, Listing>,
    listing_tasks: HashMap<PathBuf, Task<()>>,
    expanded: HashSet<PathBuf>,
    filter_editor: Entity<Editor>,
    filter_query: String,
    filter_results: Vec<PathBuf>,
    /// What the results leave out, if they don't have every matching file.
    filter_note: Option<SharedString>,
    filter_searching: bool,
    filter_walk: Option<Task<()>>,
    /// Files changed while the walk was running.
    filter_is_outdated: bool,
    /// The line of the tree that the keyboard is on.
    selected_row: Option<PathBuf>,
    /// The changed files that are not on disk any more.
    deleted_files: HashSet<PathBuf>,
    deleted_files_check: Task<()>,
    disk_refresh: Option<Task<()>>,
    loading: LoadingGate,
    focus_handle: FocusHandle,
    changes_list: ListState,
    /// The files that `changes_list` has items for, with the lines they were measured with.
    listed_changes: Vec<(PathBuf, Arc<[DiffLine]>)>,
    text_metrics: Option<TextMetrics>,
    /// The diffs drawn so far, ready to draw again.
    prepared_diffs: HashMap<PathBuf, Rc<PreparedDiff>>,
    tree_scroll: UniformListScrollHandle,
    /// Whether the user last asked to show the tree or to hide it.
    tree_shown_by_choice: Option<bool>,
    placed_width: Option<Pixels>,
    covers_conversation: bool,
    /// The lines of the tree, until something they are made of changes.
    tree_rows: Option<Rc<[TreeRow]>>,
    diff_scrolls: HashMap<PathBuf, ScrollHandle>,
    #[cfg(test)]
    pub(crate) renders: usize,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<InspectorEvent> for Inspector {}

impl Inspector {
    pub fn new(
        directory: PathBuf,
        thread: Entity<AgentThread>,
        fs: Arc<dyn Fs>,
        language_registry: Option<Arc<LanguageRegistry>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter_editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Filter files…", window, cx);
            editor
        });
        let subscriptions = vec![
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
            cx.observe(&filter_editor, |this, editor, cx| {
                let query = editor.read(cx).text(cx);
                if query != this.filter_query {
                    this.set_filter(query, cx);
                }
            }),
        ];
        let mut this = Self {
            directory: directory.clone(),
            thread,
            fs,
            language_registry,
            changes: Vec::new(),
            collapsed_changes: HashSet::default(),
            tabs: Vec::new(),
            active_file: None,
            changes_tab_closed: false,
            shown_before: None,
            listings: HashMap::default(),
            listing_tasks: HashMap::default(),
            expanded: HashSet::default(),
            filter_editor,
            filter_query: String::new(),
            filter_results: Vec::new(),
            filter_note: None,
            filter_searching: false,
            filter_walk: None,
            filter_is_outdated: false,
            selected_row: None,
            deleted_files: HashSet::default(),
            deleted_files_check: Task::ready(()),
            disk_refresh: None,
            loading: LoadingGate::new(),
            focus_handle: cx.focus_handle(),
            changes_list: ListState::new(0, ListAlignment::Top, CHANGES_OVERDRAW).measure_all(),
            listed_changes: Vec::new(),
            text_metrics: None,
            prepared_diffs: HashMap::default(),
            tree_scroll: UniformListScrollHandle::new(),
            tree_shown_by_choice: None,
            placed_width: None,
            covers_conversation: false,
            tree_rows: None,
            diff_scrolls: HashMap::default(),
            #[cfg(test)]
            renders: 0,
            _subscriptions: subscriptions,
        };
        this.changes = this.read_changes(cx);
        this.sync_changes();
        this.check_deleted_files(cx);
        this.load_directory(directory, cx);
        this
    }

    /// Brings what is kept for each changed file in line with the files.
    fn sync_changes(&mut self) {
        let paths = self
            .changes
            .iter()
            .map(|change| change.diff.path.clone())
            .collect::<HashSet<_>>();
        self.diff_scrolls.retain(|path, _| paths.contains(path));
        self.prepared_diffs.retain(|path, _| paths.contains(path));
        for path in paths {
            self.diff_scrolls.entry(path).or_default();
        }
        self.sync_changes_list();
        self.tree_rows = None;
    }

    /// Leaves the files that stay as they were measured, so that the one being read stays in its
    /// place.
    fn sync_changes_list(&mut self) {
        let listed = self
            .changes
            .iter()
            .map(|change| (change.diff.path.clone(), change.lines.clone()))
            .collect::<Vec<_>>();
        let previous = std::mem::replace(&mut self.listed_changes, listed);
        let paths_of = |changes: &[(PathBuf, Arc<[DiffLine]>)]| {
            changes
                .iter()
                .map(|(path, _)| path.clone())
                .collect::<Vec<_>>()
        };
        let previous_paths = paths_of(&previous);
        let paths = paths_of(&self.listed_changes);
        splice_changed_items(&self.changes_list, &previous_paths, &paths);

        let previous_first = previous_paths.first();
        let previous_lines = previous.into_iter().collect::<HashMap<_, _>>();
        for (index, (path, lines)) in self.listed_changes.iter().enumerate() {
            let has_same_lines = previous_lines
                .get(path)
                .is_some_and(|previous| Arc::ptr_eq(previous, lines));
            // Only the first file has a gap above it.
            let has_same_gap = (index == 0) == (previous_first == Some(path));
            if !has_same_lines || !has_same_gap {
                self.changes_list.remeasure_items(index..index + 1);
            }
        }
    }

    /// The diff of a change, worked out again only once its lines are others.
    fn prepared_diff(&mut self, path: &Path, lines: &Arc<[DiffLine]>) -> Rc<PreparedDiff> {
        if let Some(prepared) = self
            .prepared_diffs
            .get(path)
            .filter(|prepared| prepared.is_of(lines))
        {
            return prepared.clone();
        }
        let prepared = PreparedDiff::whole(lines.clone());
        self.prepared_diffs
            .insert(path.to_path_buf(), prepared.clone());
        prepared
    }

    pub(crate) fn request_tree(
        &mut self,
        requested: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tree_shown_by_choice = Some(requested);
        if !self.shows_tree(window) {
            self.keep_focus_of(&self.filter_editor.focus_handle(cx), window, cx);
        }
        cx.notify();
    }

    pub(crate) fn shows_tree(&self, window: &Window) -> bool {
        self.tree_shown_by_choice
            .unwrap_or_else(|| self.width(window) >= px(TREE_VISIBLE_MIN_WIDTH))
    }

    pub(crate) fn place(
        &mut self,
        width: Pixels,
        covers_conversation: bool,
        cx: &mut Context<Self>,
    ) {
        if self.placed_width == Some(width) && self.covers_conversation == covers_conversation {
            return;
        }
        self.placed_width = Some(width);
        self.covers_conversation = covers_conversation;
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

    fn keep_focus_of_content(&self, content: &FileContent, window: &mut Window, cx: &mut App) {
        match content {
            FileContent::Loaded { editor, .. } => {
                self.keep_focus_of(&editor.focus_handle(cx), window, cx)
            }
            FileContent::Image(view) => self.keep_focus_of(&view.focus_handle(cx), window, cx),
            FileContent::Video(view) => self.keep_focus_of(&view.focus_handle(cx), window, cx),
            FileContent::Loading | FileContent::Failed(_) => {}
        }
    }

    fn find_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.request_tree(true, window, cx);
        self.filter_editor.focus_handle(cx).focus(window, cx);
    }

    /// Opens a file in a tab, or shows its tab as the file is now if it is open already.
    pub fn open_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.iter().any(|tab| tab.path == path) {
            let load = self.load_file(path.clone(), window, cx);
            self.tabs.push(FileTab {
                path: path.clone(),
                content: FileContent::Loading,
                modified: None,
                _load: load,
            });
            if self.shown_before.is_none() {
                self.shown_before = Some(self.active_file.clone());
            }
        } else {
            self.shown_before = None;
            self.read_file_again(&path, window, cx);
        }
        self.active_file = Some(path);
        cx.notify();
    }

    /// Reads an open file again, unless it is still being read for the first time.
    fn read_file_again(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.path == path && !matches!(tab.content, FileContent::Loading))
        else {
            return;
        };
        let load = self.load_file(path.to_path_buf(), window, cx);
        if let Some(tab) = self.tabs.get_mut(index) {
            tab._load = load;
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
        for path in open_files {
            self.read_file_again(&path, window, cx);
        }
        let directories = self
            .expanded
            .iter()
            .chain([&self.directory])
            .cloned()
            .collect::<Vec<_>>();
        for directory in directories {
            self.load_directory(directory, cx);
        }
        self.rerun_filter(cx);
        self.check_deleted_files(cx);
    }

    fn handle_thread_event(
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
                .is_some_and(ThreadEntry::may_have_run_a_command),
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
                .ok();
        }));
    }

    /// A diff is the same whether its file was emptied or deleted, so the disk has to tell.
    fn check_deleted_files(&mut self, cx: &mut Context<Self>) {
        let without_text = self
            .changes
            .iter()
            .filter(|change| change.diff.old_text.is_some() && change.diff.new_text.is_empty())
            .map(|change| change.diff.path.clone())
            .collect::<Vec<_>>();
        if without_text.is_empty() {
            self.deleted_files.clear();
            self.deleted_files_check = Task::ready(());
            return;
        }
        let fs = self.fs.clone();
        self.deleted_files_check = cx.spawn(async move |this, cx| {
            let mut deleted_files = HashSet::default();
            for path in without_text {
                if matches!(fs.metadata(&path).await, Ok(None)) {
                    deleted_files.insert(path);
                }
            }
            this.update(cx, |this, cx| {
                if this.deleted_files != deleted_files {
                    this.deleted_files = deleted_files;
                    this.tree_rows = None;
                    cx.notify();
                }
            })
            .ok();
        });
    }

    pub fn close_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.iter().position(|tab| tab.path == path) else {
            return;
        };
        let closed = self.tabs.remove(index);
        self.shown_before = None;
        self.keep_focus_of_content(&closed.content, window, cx);
        if self.active_file.as_deref() == Some(path) {
            // The tab that slides into the closed one's place, as browsers do.
            self.active_file = self
                .tabs
                .get(index)
                .or_else(|| index.checked_sub(1).and_then(|index| self.tabs.get(index)))
                .map(|tab| tab.path.clone());
        }
        if self.changes_tab_closed && self.tabs.is_empty() {
            self.close_with_last_tab(cx);
        }
        cx.notify();
    }

    fn close_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_file.clone() {
            Some(path) => self.close_file(&path, window, cx),
            None => self.close_changes(cx),
        }
    }

    fn close_changes(&mut self, cx: &mut Context<Self>) {
        let Some(first_file) = self.tabs.first().map(|tab| tab.path.clone()) else {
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

    /// Shows the changes with those of `path` open and at the top.
    pub(crate) fn show_change(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.show_changes(cx);
        self.collapsed_changes.remove(path);
        if let Some(index) = self
            .changes
            .iter()
            .position(|change| change.diff.path == path)
        {
            self.changes_list.remeasure_items(index..index + 1);
            self.changes_list.scroll_to(ListOffset {
                item_ix: index,
                offset_in_item: px(0.),
            });
        }
    }

    #[cfg(test)]
    pub(crate) fn active_file(&self) -> Option<&Path> {
        self.active_file.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn active_file_text(&self, cx: &App) -> Option<String> {
        let path = self.active_file.as_ref()?;
        let tab = self.tabs.iter().find(|tab| &tab.path == path)?;
        match &tab.content {
            FileContent::Loaded { buffer, .. } => Some(buffer.read(cx).text()),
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

    /// A file whose lines are still the ones counted before keeps its counts.
    fn read_changes(&self, cx: &App) -> Vec<ChangedFile> {
        let thread = self.thread.read(cx);
        thread
            .changed_diffs()
            .iter()
            .zip(thread.changed_file_writes())
            .map(|(computed, writes)| {
                let diff = computed.file.clone();
                let (added, removed) = self
                    .changes
                    .iter()
                    .find(|previous| Arc::ptr_eq(&previous.lines, &computed.lines))
                    .map(|previous| (previous.added, previous.removed))
                    .unwrap_or((computed.added, computed.removed));
                ChangedFile {
                    diff,
                    renamed_from: computed.renamed_from.clone(),
                    lines: computed.lines.clone(),
                    added,
                    removed,
                    writes,
                    state: computed.state,
                }
            })
            .collect()
    }

    fn total_line_counts(&self) -> Option<(usize, usize)> {
        total_line_counts(&self.changes)
    }

    fn refresh_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changes = self.read_changes(cx);
        let unchanged = changes.len() == self.changes.len()
            && changes.iter().zip(&self.changes).all(|(change, previous)| {
                Arc::ptr_eq(&change.diff, &previous.diff)
                    && Arc::ptr_eq(&change.lines, &previous.lines)
                    && change.writes == previous.writes
            });
        if unchanged {
            return;
        }
        let mut written_files = Vec::new();
        let mut edited_files = Vec::new();
        for change in &changes {
            let previous = self
                .changes
                .iter()
                .find(|previous| previous.diff.path == change.diff.path);
            match previous {
                Some(previous) if previous.writes == change.writes => {
                    if !Arc::ptr_eq(&previous.diff, &change.diff)
                        && previous.diff.new_text != change.diff.new_text
                    {
                        edited_files.push(change.diff.path.clone());
                    }
                }
                Some(_) | None => {
                    written_files.push(change.diff.path.clone());
                    edited_files.push(change.diff.path.clone());
                }
            }
        }
        let has_other_files = !written_files.is_empty() || changes.len() < self.changes.len();
        self.changes = changes;
        self.sync_changes();
        self.check_deleted_files(cx);

        let written_parents = written_files
            .iter()
            .filter_map(|path| {
                path.ancestors()
                    .skip(1)
                    .find(|ancestor| self.listings.contains_key(*ancestor))
            })
            .map(Path::to_path_buf)
            .collect::<HashSet<_>>();
        for parent in written_parents {
            self.load_directory(parent, cx);
        }
        for path in edited_files {
            if self.tabs.iter().any(|tab| tab.path == path) {
                let load = self.load_file(path.clone(), window, cx);
                if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.path == path) {
                    tab._load = load;
                }
            }
        }
        if has_other_files {
            self.rerun_filter(cx);
        }
        cx.notify();
    }

    /// Shows a picture or a video in the viewer the editor has for it, which reads the file itself.
    fn load_media(&self, path: PathBuf, kind: FileKind, cx: &mut Context<Self>) -> Task<()> {
        let fs = self.fs.clone();
        cx.spawn(async move |this, cx| {
            let metadata = fs.metadata(&path).await;
            this.update(cx, |this, cx| {
                let content = match metadata {
                    Ok(Some(metadata)) if !metadata.is_dir => {
                        let Some(tab) = this.tabs.iter_mut().find(|tab| tab.path == path) else {
                            return;
                        };
                        // A file that is shown and was not written since goes on, as a video
                        // that plays.
                        let is_shown =
                            matches!(tab.content, FileContent::Image(_) | FileContent::Video(_));
                        if is_shown && tab.modified == Some(metadata.mtime) {
                            return;
                        }
                        tab.modified = Some(metadata.mtime);
                        if kind == FileKind::Video {
                            FileContent::Video(cx.new(|cx| VideoView::for_file(path.clone(), cx)))
                        } else {
                            // gpui would go on showing what it read before.
                            ImageSource::from(path.clone()).remove_asset(cx);
                            FileContent::Image(cx.new(|cx| ImageView::for_file(path.clone(), cx)))
                        }
                    }
                    Ok(_) => FileContent::Failed("The file no longer exists.".into()),
                    Err(error) => FileContent::Failed(format!("{error:#}").into()),
                };
                this.set_content(&path, content, cx);
            })
            .ok();
        })
    }

    /// Stops what would go on being heard although the panel is out of sight.
    pub(crate) fn pause_videos(&mut self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if let FileContent::Video(view) = &tab.content {
                view.update(cx, |view, cx| view.pause(cx));
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn is_playing(&self, cx: &App) -> bool {
        self.tabs.iter().any(
            |tab| matches!(&tab.content, FileContent::Video(view) if view.read(cx).is_playing()),
        )
    }

    /// A video that is out of sight would go on being heard.
    fn pause_hidden_videos(&mut self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if let FileContent::Video(view) = &tab.content
                && self.active_file.as_ref() != Some(&tab.path)
            {
                view.update(cx, |view, cx| view.pause(cx));
            }
        }
    }

    fn load_file(&self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        match FileKind::of(&path) {
            // An SVG is also read as the text it is.
            kind @ (FileKind::Image | FileKind::Video)
                if !path.extension().is_some_and(|extension| extension == "svg") =>
            {
                return self.load_media(path, kind, cx);
            }
            FileKind::Image | FileKind::Video | FileKind::Audio | FileKind::Other => {}
        }
        let fs = self.fs.clone();
        let language_registry = self.language_registry.clone();
        cx.spawn_in(window, async move |this, cx| {
            let text = match load_text(fs.as_ref(), &path).await {
                Ok(text) => text,
                Err(error) => {
                    this.update_in(cx, |this, window, cx| {
                        if let Some(tab) = this.tabs.iter().find(|tab| tab.path == path) {
                            this.keep_focus_of_content(&tab.content, window, cx);
                        }
                        this.set_content(
                            &path,
                            FileContent::Failed(format!("{error:#}").into()),
                            cx,
                        )
                    })
                    .ok();
                    return;
                }
            };
            let shown = this
                .read_with(cx, |this, _| {
                    let tab = this.tabs.iter().find(|tab| tab.path == path)?;
                    match &tab.content {
                        FileContent::Loaded { buffer, .. } => Some(buffer.clone()),
                        FileContent::Loading
                        | FileContent::Image(_)
                        | FileContent::Video(_)
                        | FileContent::Failed(_) => None,
                    }
                })
                .ok()
                .flatten();
            if let Some(buffer) = shown {
                // Only what changed is replaced, so the rest keeps its colors and its place.
                let diff = buffer.update(cx, |buffer, cx| buffer.diff(text, cx)).await;
                buffer.update(cx, |buffer, cx| buffer.apply_diff(diff, cx));
                return;
            }

            let buffer = cx.new(|cx| Buffer::local(text, cx));
            let colored = cx.spawn({
                let (buffer, path) = (buffer.clone(), path.clone());
                async move |cx| {
                    // Files of no known language stay plain text.
                    let Some(language_registry) = language_registry
                        .filter(|registry| registry.language_for_file_path(&path).is_some())
                    else {
                        return;
                    };
                    let Some(language) = language_registry
                        .load_language_for_file_path(&path)
                        .await
                        .log_err()
                    else {
                        return;
                    };
                    buffer
                        .update(cx, |buffer, cx| {
                            buffer.set_language_registry(language_registry);
                            buffer.set_language(Some(language), cx);
                            buffer.parsing_idle()
                        })
                        .await;
                }
            });
            // The colors come with the text unless they take longer than a reader would wait.
            let deadline = cx.background_executor().timer(COLORS_DEADLINE);
            let late_colors = match futures::future::select(colored, deadline).await {
                Either::Left(_) => None,
                Either::Right((_, colored)) => Some(colored),
            };
            this.update_in(cx, |this, window, cx| {
                let editor = cx.new(|cx| read_only_editor(buffer.clone(), window, cx));
                let content = FileContent::Loaded { buffer, editor };
                this.set_content(&path, content, cx);
            })
            .ok();
            // Not a part of this task, which ends early when the file is read again.
            if let Some(colored) = late_colors {
                colored.detach();
            }
        })
    }

    fn set_content(&mut self, path: &Path, content: FileContent, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.path == path) {
            tab.content = content;
        }
        if self.active_file.as_deref() == Some(path) {
            self.shown_before = None;
        }
        cx.notify();
    }

    /// Shows `folder` as the session's folder until it has been read again.
    pub(crate) fn show_folder(&mut self, folder: Folder) {
        self.listings
            .insert(self.directory.clone(), Listing::Loaded(folder.0));
        self.tree_rows = None;
    }

    fn load_directory(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        self.listings
            .entry(directory.clone())
            .or_insert(Listing::Loading);
        let fs = self.fs.clone();
        let task = cx.spawn({
            let directory = directory.clone();
            async move |this, cx| {
                let listing = match list_directory(fs.as_ref(), &directory).await {
                    Ok(entries) => Listing::Loaded(entries),
                    Err(error) => Listing::Failed(format!("{error:#}").into()),
                };
                this.update(cx, |this, cx| {
                    this.listing_tasks.remove(&directory);
                    if this.listings.get(&directory) == Some(&listing) {
                        return;
                    }
                    this.listings.insert(directory, listing);
                    this.tree_rows = None;
                    cx.notify();
                })
                .log_err();
            }
        });
        self.listing_tasks.insert(directory, task);
    }

    fn toggle_directory(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        if !self.expanded.remove(&directory) {
            // The folders in it that are open show, too.
            let shown = self
                .expanded
                .iter()
                .filter(|expanded| expanded.starts_with(&directory))
                .chain([&directory])
                .cloned()
                .collect::<Vec<_>>();
            for directory in shown {
                self.load_directory(directory, cx);
            }
            self.expanded.insert(directory);
        }
        self.tree_rows = None;
        cx.notify();
    }

    fn set_filter(&mut self, query: String, cx: &mut Context<Self>) {
        self.filter_query = query;
        self.tree_rows = None;
        let query = self.filter_query.trim().to_lowercase();
        if query.is_empty() {
            self.filter_results.clear();
            self.filter_note = None;
            self.selected_row = None;
            self.filter_searching = false;
            self.filter_walk = None;
            cx.notify();
            return;
        }
        self.filter_searching = true;
        self.search_filter(query, false, cx);
        cx.notify();
    }

    /// Lets the running walk end first: files can change faster than a large folder is walked.
    fn rerun_filter(&mut self, cx: &mut Context<Self>) {
        if self.filter_walk.is_some() {
            self.filter_is_outdated = true;
            return;
        }
        let query = self.filter_query.trim().to_lowercase();
        if !query.is_empty() {
            self.search_filter(query, true, cx);
        }
    }

    fn search_filter(&mut self, query: String, keep_selection: bool, cx: &mut Context<Self>) {
        let fs = self.fs.clone();
        let root = self.directory.clone();
        let search = cx.background_spawn(async move { find_files(fs, root, query).await });
        self.filter_is_outdated = false;
        // Replacing the task drops the walk of the previous query.
        self.filter_walk = Some(cx.spawn(async move |this, cx| {
            let found = search.await;
            this.update(cx, |this, cx| {
                this.filter_walk = None;
                let selected = keep_selection
                    .then(|| this.selected_row.as_deref())
                    .flatten()
                    .and_then(|selected| {
                        found
                            .paths
                            .iter()
                            .find(|path| path.as_path() == selected)
                            .cloned()
                    });
                if let Some(selected) = selected {
                    this.selected_row = Some(selected);
                } else {
                    this.selected_row = found.paths.first().cloned();
                    this.tree_scroll.scroll_to_item(0, ScrollStrategy::Top);
                }
                this.filter_results = found.paths;
                this.filter_note = found.note;
                this.filter_searching = false;
                this.tree_rows = None;
                if this.filter_is_outdated {
                    this.rerun_filter(cx);
                }
                cx.notify();
            })
            .log_err();
        }));
    }

    fn clear_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_row = None;
        self.filter_editor.update(cx, |editor, cx| {
            editor.set_text("", window, cx);
        });
        self.filter_editor.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn cancel_search(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.filter_query.is_empty() && self.selected_row.is_none() {
            cx.propagate();
        } else {
            self.clear_filter(window, cx);
        }
    }

    /// Moves the keyboard to the next file or folder of the tree, from the last one to the first.
    fn select_next_row(&mut self, cx: &mut Context<Self>) {
        self.select_row(
            |selected, count| selected.map_or(0, |selected| (selected + 1) % count),
            cx,
        );
    }

    fn select_previous_row(&mut self, cx: &mut Context<Self>) {
        self.select_row(
            |selected, count| match selected {
                Some(selected) if selected > 0 => selected - 1,
                Some(_) | None => count - 1,
            },
            cx,
        );
    }

    /// `choose` gets the selected one of the files and folders and their number, which isn't 0.
    fn select_row(
        &mut self,
        choose: impl FnOnce(Option<usize>, usize) -> usize,
        cx: &mut Context<Self>,
    ) {
        let rows = self.tree_rows();
        let paths = rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| Some((index, row.path()?)))
            .collect::<Vec<_>>();
        if paths.is_empty() {
            return;
        }
        let selected = paths
            .iter()
            .position(|(_, path)| Some(*path) == self.selected_row.as_deref());
        if let Some((index, path)) = paths.get(choose(selected, paths.len())) {
            self.selected_row = Some(path.to_path_buf());
            self.tree_scroll
                .scroll_to_item(*index, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn open_selected_row(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        // Until the search ends, the rows are those of the last one.
        let Some(selected) = self.selected_row.clone().filter(|_| !self.filter_searching) else {
            return;
        };
        let row = self
            .tree_rows()
            .iter()
            .find(|row| row.path() == Some(&selected))
            .map(TreeRow::is_directory);
        match row {
            Some(true) => self.toggle_directory(selected, cx),
            Some(false) => self.open_file(selected, window, cx),
            None => {}
        }
    }

    /// The menu of a changed file or of a line of the tree.
    fn path_menu(
        &self,
        path: &Path,
        is_directory: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ContextMenu> {
        let inspector = cx.weak_entity();
        let open_inspector = inspector.clone();
        let open: PathMenuAction = Rc::new(move |path, window, cx| {
            inspector
                .update(cx, |this, cx| this.open_file(path, window, cx))
                .ok();
        });
        let open_in_flint: PathMenuAction = Rc::new(move |path, _window, cx| {
            open_inspector
                .update(cx, |_, cx| cx.emit(InspectorEvent::OpenInFlint(path)))
                .ok();
        });
        let fs = self.fs.clone();
        let reveal: Rc<dyn Fn(PathBuf, bool, &mut Window, &mut App)> =
            Rc::new(move |path, is_directory, window, cx| {
                let missing = if is_directory {
                    open_in_editor::FOLDER_IS_MISSING
                } else {
                    open_in_editor::FILE_IS_MISSING
                };
                reveal_in_file_manager(fs.clone(), path, missing, window, cx);
            });
        path_menu(
            path,
            is_directory,
            self.deleted_files.contains(path),
            &self.directory,
            window,
            cx,
            PathMenuActions {
                open,
                open_in_flint,
                reveal,
            },
        )
    }

    /// `element` with the menu of `path` under the right mouse button.
    fn with_path_menu(
        path: &Path,
        is_directory: bool,
        element: impl IntoElement + 'static,
        cx: &Context<Self>,
    ) -> AnyElement {
        let inspector = cx.weak_entity();
        let menu_path = path.to_path_buf();
        right_click_menu(SharedString::from(format!("menu-{}", path.display())))
            .trigger(move |_, _, _| element)
            .maybe_menu(move |window, cx| {
                inspector
                    .update(cx, |this, cx| {
                        this.path_menu(&menu_path, is_directory, window, cx)
                    })
                    .ok()
            })
            .into_any_element()
    }

    /// Whether something the panel shows is still being read.
    fn is_loading(&self) -> bool {
        self.tabs
            .iter()
            .any(|tab| matches!(tab.content, FileContent::Loading))
            || self
                .listings
                .values()
                .any(|listing| matches!(listing, Listing::Loading))
            || self.filter_searching
    }

    fn change_status(&self, path: &Path) -> Option<Color> {
        let status = change_status(&self.changes, path)?;
        Some(if self.deleted_files.contains(path) {
            Color::Deleted
        } else {
            status
        })
    }

    fn contains_changes(&self, directory: &Path) -> bool {
        contains_changes(&self.changes, directory)
    }

    fn render_tab_strip(&self, cx: &mut Context<Self>) -> AnyElement {
        let changes_tab = tab_pill("inspector-changes-tab", self.active_file.is_none(), cx)
            .debug_selector(|| "inspector-changes-tab".into())
            .child(
                Icon::new(IconName::FileDiff)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .child(Label::new("Changes").size(LabelSize::Default))
            .when(!self.changes.is_empty(), |this| {
                this.child(
                    Label::new(self.changes.len().to_string())
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
            })
            .child(named(
                "inspector-close-changes",
                CloseButton::new("inspector-close-changes", CloseButtonSize::Inline)
                    .aria_label("Close tab")
                    .tooltip(Tooltip::text("Close Tab"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.close_changes(cx);
                    })),
            ))
            .on_click(cx.listener(|this, _, _, cx| this.show_changes(cx)));

        let file_tabs = self.tabs.iter().enumerate().map(|(index, tab)| {
            let is_active = self.active_file.as_ref() == Some(&tab.path);
            let name = tab
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| tab.path.to_string_lossy().into_owned());
            let open_path = tab.path.clone();
            let close_path = tab.path.clone();
            tab_pill(("inspector-file-tab", index), is_active, cx)
                .debug_selector(move || format!("inspector-file-tab-{index}"))
                .child(file_icon(&tab.path, cx))
                .child(
                    Label::new(name)
                        .size(LabelSize::Default)
                        .when_some(self.change_status(&tab.path), |this, color| {
                            this.color(color)
                        }),
                )
                .child(named(
                    format!("inspector-close-tab-{index}"),
                    CloseButton::new(("inspector-close-tab", index), CloseButtonSize::Inline)
                        .aria_label("Close tab")
                        .tooltip(Tooltip::text("Close Tab"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_file(&close_path, window, cx);
                        })),
                ))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_file(open_path.clone(), window, cx)
                }))
        });

        h_flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .px_2()
            .py_1p5()
            .gap_1()
            .border_b_1()
            .border_color(divider_color(cx))
            .child(
                h_flex()
                    .id("inspector-tabs")
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .overflow_x_scroll()
                    .when(!self.changes_tab_closed, |this| this.child(changes_tab))
                    .children(file_tabs)
                    .child(
                        div()
                            .flex_none()
                            .debug_selector(|| "inspector-find-file".into())
                            .child(
                                IconButton::new("inspector-find-file", IconName::Plus)
                                    .shape(IconButtonShape::Square)
                                    .icon_size(IconSize::Small)
                                    .icon_color(Color::Muted)
                                    .tooltip(Tooltip::text("Find a File"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.find_file(window, cx)
                                    })),
                            ),
                    ),
            )
            .when(self.covers_conversation, |this| {
                this.child(named(
                    "inspector-close",
                    CloseButton::new("inspector-close", CloseButtonSize::Header)
                        .aria_label("Close Panel")
                        .tooltip(Tooltip::for_action_title("Close Panel", &ToggleReview))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(InspectorEvent::Close))),
                ))
            })
            .into_any_element()
    }

    fn render_change(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((path, lines)) = self
            .changes
            .get(index)
            .map(|change| (change.diff.path.clone(), change.lines.clone()))
        else {
            return gpui::Empty.into_any_element();
        };
        let prepared =
            (!self.collapsed_changes.contains(&path)).then(|| self.prepared_diff(&path, &lines));
        let diff_scroll = self.diff_scrolls.get(&path).cloned().unwrap_or_default();
        let Some(change) = self.changes.get(index) else {
            return gpui::Empty.into_any_element();
        };
        let colors = cx.theme().colors();
        let collapsed = self.collapsed_changes.contains(&change.diff.path);
        let toggle_path = change.diff.path.clone();
        let open_path = change.diff.path.clone();
        let card_selector = format!("inspector-change-card-{index}");
        let header_selector = format!("inspector-change-{index}");
        let diff_selector = format!("inspector-change-diff-{index}");
        let card = ui::flat_card(ui::GLASS_RADIUS_MEDIUM, cx)
            .v_flex()
            .debug_selector(move || card_selector)
            .w_full()
            .min_w_0()
            .flex_none()
            .overflow_hidden()
            .child(
                h_flex()
                    .id(("inspector-change", index))
                    .debug_selector(move || header_selector)
                    .w_full()
                    .min_w_0()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.element_hover.opacity(0.5)))
                    .child(
                        Icon::new(if collapsed {
                            IconName::ChevronRight
                        } else {
                            IconName::ChevronDown
                        })
                        .size(IconSize::Small)
                        .color(Color::Muted),
                    )
                    .child(file_icon(&change.diff.path, cx))
                    // Only the name opens the file; the rest of the header folds the diff.
                    .child(
                        h_flex().flex_1().min_w_0().child(
                            div()
                                .id(("inspector-change-name", index))
                                .debug_selector(move || format!("inspector-change-name-{index}"))
                                .min_w_0()
                                .cursor_pointer()
                                .hover(|style| style.underline())
                                .child(
                                    Label::new(change_name(
                                        &change.diff.path,
                                        change.renamed_from.as_deref(),
                                        &self.directory,
                                    ))
                                    .size(LabelSize::Default)
                                    .truncate(),
                                )
                                .tooltip(Tooltip::text("Open File"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.open_file(open_path.clone(), window, cx);
                                })),
                        ),
                    )
                    .children(self.change_status(&path).map(|status| {
                        named(
                            format!("inspector-change-status-{index}-{}", status_letter(status)),
                            status_label(status),
                        )
                    }))
                    .children(
                        change
                            .counts()
                            .lines()
                            .map(|(added, removed)| line_counts(added, removed)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.collapsed_changes.remove(&toggle_path) {
                            this.collapsed_changes.insert(toggle_path.clone());
                        }
                        this.changes_list.remeasure_items(index..index + 1);
                        cx.notify();
                    })),
            )
            .when_some(prepared, |this, prepared| {
                this.child(
                    div()
                        .debug_selector(move || diff_selector)
                        .w_full()
                        .min_w_0()
                        .border_t_1()
                        .border_color(colors.border_variant.opacity(0.4))
                        .child(copyable(
                            format!("inspector-diff-{index}"),
                            render_diff(
                                format!("inspector-diff-{index}"),
                                &prepared,
                                Some(&diff_scroll),
                                window,
                                cx,
                            ),
                            move |_| prepared.text(),
                            cx,
                        )),
                )
            });
        // The gap belongs to the row, so that rows only depend on themselves.
        div()
            .w_full()
            .min_w_0()
            .px_3()
            .pb_3()
            .when(index == 0, |this| this.pt_3())
            .child(Self::with_path_menu(&path, false, card, cx))
            .into_any_element()
    }

    fn render_changes(&self, cx: &mut Context<Self>) -> AnyElement {
        let counts = self.total_line_counts();
        let header = h_flex()
            .debug_selector(|| "inspector-changes-header".into())
            .w_full()
            .min_w_0()
            .flex_none()
            .px_3()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(divider_color(cx))
            .child(
                Icon::new(IconName::FileDiff)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(Label::new(files_changed_label(self.changes.len())).size(LabelSize::Default))
            .children(counts.map(|(added, removed)| line_counts(added, removed)));

        let changes = if self.changes.is_empty() {
            div()
                .p_3()
                .child(
                    v_flex()
                        .debug_selector(|| "inspector-changes-empty".into())
                        .w_full()
                        .p_4()
                        .gap_1()
                        .child(
                            Label::new("No changes")
                                .size(LabelSize::Default)
                                .color(Color::Default),
                        )
                        .child(
                            Label::new("Changed files show here until you commit them.")
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                )
                .into_any_element()
        } else {
            list(
                self.changes_list.clone(),
                cx.processor(|this, index, window, cx| this.render_change(index, window, cx)),
            )
            .size_full()
            .into_any_element()
        };

        v_flex()
            .w_full()
            .min_w_0()
            .min_h_0()
            .size_full()
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .id("inspector-changes")
                    .debug_selector(|| "inspector-changes".into())
                    .w_full()
                    .min_w_0()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(changes),
            )
            .into_any_element()
    }

    fn render_file(&self, tab: &FileTab, cx: &mut Context<Self>) -> AnyElement {
        let copy_path = tab.path.clone();
        let flint_path = tab.path.clone();
        let header = h_flex()
            .debug_selector(|| "inspector-file-header".into())
            .w_full()
            .min_w_0()
            .flex_none()
            .px_3()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(divider_color(cx))
            .child(file_icon(&tab.path, cx))
            .child(
                Label::new(relative_path(&tab.path, &self.directory))
                    .flex_1()
                    .size(LabelSize::Default)
                    .truncate(),
            )
            .child(named(
                "inspector-copy-path",
                IconButton::new("inspector-copy-path", IconName::Copy)
                    .shape(IconButtonShape::Square)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .tooltip(Tooltip::text("Copy Path"))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            copy_path.to_string_lossy().into_owned(),
                        ));
                    })),
            ))
            .child(named(
                "inspector-open-in-flint",
                IconButton::new("inspector-open-in-flint", IconName::ArrowUpRight)
                    .shape(IconButtonShape::Square)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .tooltip(Tooltip::text("Open in Flint"))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(InspectorEvent::OpenInFlint(flint_path.clone()));
                    })),
            ));
        let body = match &tab.content {
            FileContent::Loading => div()
                .when(self.loading.placeholder_visible(), |this| {
                    this.child(message("Loading…"))
                })
                .into_any_element(),
            FileContent::Failed(error) => message(error.clone()).into_any_element(),
            FileContent::Loaded { editor, .. } => div()
                .size_full()
                .child(file_editor(editor, cx))
                .into_any_element(),
            FileContent::Image(view) => div().size_full().child(view.clone()).into_any_element(),
            FileContent::Video(view) => div().size_full().child(view.clone()).into_any_element(),
        };
        v_flex()
            .w_full()
            .min_w_0()
            .min_h_0()
            .size_full()
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .debug_selector(|| "inspector-file-body".into())
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .child(body),
            )
            .into_any_element()
    }

    fn tree_rows(&mut self) -> Rc<[TreeRow]> {
        match &self.tree_rows {
            Some(rows) => rows.clone(),
            None => {
                let mut rows = Vec::new();
                if self.filter_query.trim().is_empty() {
                    self.collect_tree_rows(&self.directory, 0, &mut rows);
                } else {
                    self.collect_matches(&mut rows);
                }
                let rows = Rc::<[TreeRow]>::from(rows);
                self.tree_rows = Some(rows.clone());
                rows
            }
        }
    }

    fn render_tree(
        &mut self,
        width: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self.tree_rows();
        let clear = CloseButton::new("inspector-clear-filter", CloseButtonSize::Inline)
            .aria_label("Clear search")
            .tooltip(Tooltip::text("Clear Search"))
            .on_click(cx.listener(|this, _, window, cx| this.clear_filter(window, cx)));
        let filter = search_field(&self.filter_editor, Some(clear), window, cx).mt_1p5();
        let note = self.filter_note.clone().map(|note| {
            div()
                .debug_selector(|| "inspector-search-note".into())
                .flex_none()
                .w_full()
                .px_2()
                .pb_1()
                .child(Label::new(note).size(LabelSize::Small).color(Color::Muted))
        });

        v_flex()
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.select_next_row(cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.select_previous_row(cx)))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| this.select_next_row(cx)))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| this.select_previous_row(cx)))
            .on_action(cx.listener(Self::open_selected_row))
            .on_action(cx.listener(Self::cancel_search))
            .w(width)
            .min_w_0()
            .h_full()
            .min_h_0()
            .flex_none()
            .overflow_hidden()
            .border_l_1()
            .border_color(divider_color(cx))
            .child(
                div()
                    .flex_none()
                    .debug_selector(|| "inspector-filter".into())
                    .child(filter),
            )
            .children(note)
            .child(
                div()
                    .debug_selector(|| "inspector-tree".into())
                    .w_full()
                    .min_w_0()
                    .flex_1()
                    .min_h_0()
                    .px_1()
                    .child(
                        uniform_list(
                            "inspector-tree-rows",
                            rows.len(),
                            cx.processor(move |this, range: Range<usize>, _, cx| {
                                rows.get(range)
                                    .unwrap_or_default()
                                    .iter()
                                    .map(|row| this.render_tree_row(row, cx))
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.tree_scroll)
                        .size_full()
                        .pb_2(),
                    ),
            )
            .into_any_element()
    }

    fn collect_tree_rows(&self, directory: &Path, depth: usize, rows: &mut Vec<TreeRow>) {
        let entries = match self.listings.get(directory) {
            Some(Listing::Loaded(entries)) => entries,
            Some(Listing::Failed(error)) => {
                rows.push(TreeRow::Message {
                    text: error.clone(),
                    depth,
                });
                return;
            }
            Some(Listing::Loading) | None => {
                rows.push(TreeRow::Loading {
                    text: "Loading…",
                    depth,
                });
                return;
            }
        };
        for entry in entries {
            if entry.is_dir {
                let expanded = self.expanded.contains(&entry.path);
                rows.push(TreeRow::Directory {
                    path: entry.path.clone(),
                    depth,
                    expanded,
                    changed: self.contains_changes(&entry.path),
                });
                if expanded {
                    self.collect_tree_rows(&entry.path, depth + 1, rows);
                }
            } else {
                rows.push(TreeRow::File {
                    path: entry.path.clone(),
                    depth,
                    status: self.change_status(&entry.path),
                });
            }
        }
    }

    fn collect_matches(&self, rows: &mut Vec<TreeRow>) {
        if self.filter_results.is_empty() {
            rows.push(if self.filter_searching {
                TreeRow::Loading {
                    text: "Searching…",
                    depth: 0,
                }
            } else {
                TreeRow::Message {
                    text: "No matching files".into(),
                    depth: 0,
                }
            });
            return;
        }
        rows.extend(self.filter_results.iter().map(|path| {
            TreeRow::Match {
                path: path.clone(),
                parent: path
                    .parent()
                    .map(|parent| relative_path(parent, &self.directory))
                    .unwrap_or_default()
                    .into(),
                status: self.change_status(path),
            }
        }));
    }

    fn render_tree_row(&self, row: &TreeRow, cx: &Context<Self>) -> AnyElement {
        let content = self.render_tree_row_content(row, cx);
        let Some(path) = row.path() else {
            return content;
        };
        let is_selected = self.selected_row.as_deref() == Some(path);
        div()
            .w_full()
            .min_w_0()
            .when(is_selected, |this| {
                this.debug_selector(|| "inspector-tree-selected".into())
                    .rounded(GLASS_RADIUS_SMALL)
                    .bg(cx.theme().colors().element_selected)
            })
            .child(Self::with_path_menu(path, row.is_directory(), content, cx))
            .into_any_element()
    }

    fn render_tree_row_content(&self, row: &TreeRow, cx: &Context<Self>) -> AnyElement {
        match row {
            TreeRow::Directory {
                path,
                depth,
                expanded,
                changed,
            } => {
                let toggled = path.clone();
                tree_row(path, *depth, cx)
                    .child(
                        Icon::new(if *expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                    )
                    .child(named(tree_selector(path), folder_icon(path, *expanded, cx)))
                    .child(
                        Label::new(file_name(path))
                            .flex_1()
                            .size(LabelSize::Default)
                            .color(if *changed {
                                Color::Modified
                            } else {
                                Color::Default
                            })
                            .truncate(),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_row = Some(toggled.clone());
                        this.toggle_directory(toggled.clone(), cx)
                    }))
                    .into_any_element()
            }
            TreeRow::File {
                path,
                depth,
                status,
            } => {
                let is_active = self.active_file.as_ref() == Some(path);
                let opened = path.clone();
                tree_row(path, *depth, cx)
                    .when(is_active, |this| {
                        this.bg(cx.theme().colors().element_selected.opacity(0.5))
                    })
                    // Lines file names up with the folder names beside
                    // their chevrons.
                    .child(div().w(IconSize::XSmall.rems()).flex_none())
                    .child(named(tree_selector(path), file_icon(path, cx)))
                    .child(
                        Label::new(file_name(path))
                            .flex_1()
                            .size(LabelSize::Default)
                            .when_some(*status, |this, color| this.color(color))
                            .truncate(),
                    )
                    .when_some(*status, |this, color| this.child(status_label(color)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.selected_row = Some(opened.clone());
                        this.open_file(opened.clone(), window, cx)
                    }))
                    .into_any_element()
            }
            TreeRow::Match {
                path,
                parent,
                status,
            } => {
                let opened = path.clone();
                tree_row(path, 0, cx)
                    .child(named(tree_selector(path), file_icon(path, cx)))
                    .child(
                        Label::new(file_name(path))
                            .size(LabelSize::Default)
                            .when_some(*status, |this, color| this.color(color)),
                    )
                    .child(
                        Label::new(parent.clone())
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    )
                    .tooltip(Tooltip::text(relative_path(path, &self.directory)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.selected_row = Some(opened.clone());
                        this.open_file(opened.clone(), window, cx)
                    }))
                    .into_any_element()
            }
            TreeRow::Message { text, depth } => {
                tree_message(text.clone(), *depth).into_any_element()
            }
            TreeRow::Loading { text, depth } => {
                if self.loading.placeholder_visible() {
                    named("inspector-tree-loading", tree_message(*text, *depth)).into_any_element()
                } else {
                    tree_message("", *depth).into_any_element()
                }
            }
        }
    }
}

pub(crate) type PathMenuAction = Rc<dyn Fn(PathBuf, &mut Window, &mut App)>;

pub(crate) struct PathMenuActions {
    pub open: PathMenuAction,
    pub open_in_flint: PathMenuAction,
    pub reveal: Rc<dyn Fn(PathBuf, bool, &mut Window, &mut App)>,
}

pub(crate) fn path_menu(
    path: &Path,
    is_directory: bool,
    deleted: bool,
    directory: &Path,
    window: &mut Window,
    cx: &mut App,
    actions: PathMenuActions,
) -> Entity<ContextMenu> {
    let PathMenuActions {
        open,
        open_in_flint,
        reveal,
    } = actions;
    let full_path = path.to_string_lossy().into_owned();
    let relative_path = relative_path(path, directory);
    let path = path.to_path_buf();
    ContextMenu::build(window, cx, move |mut menu, _, _| {
        let entry = |label: &'static str, action: PathMenuAction| {
            let path = path.clone();
            ContextMenuEntry::new(label)
                .disabled(deleted)
                .handler(move |window, cx| action(path.clone(), window, cx))
        };
        if !is_directory {
            menu = menu
                .item(entry("Open", open))
                .item(entry("Open in Flint", open_in_flint))
                .separator();
        }
        let reveal_action: PathMenuAction = {
            let reveal = reveal.clone();
            Rc::new(move |path, window, cx| reveal(path, is_directory, window, cx))
        };
        menu.item(entry(
            ui::utils::reveal_in_file_manager_label(false),
            reveal_action,
        ))
        .separator()
        .entry("Copy Path", None, move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(full_path.clone()))
        })
        .entry("Copy Relative Path", None, move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(relative_path.clone()))
        })
    })
}

pub(crate) fn reveal_in_file_manager(
    fs: Arc<dyn Fs>,
    path: PathBuf,
    missing: &'static str,
    window: &Window,
    cx: &mut App,
) {
    window
        .spawn(cx, async move |cx| {
            if open_in_editor::is_on_disk(fs.as_ref(), &path, missing, cx).await {
                cx.update(|_, cx| cx.reveal_path(&path)).ok();
            }
        })
        .detach();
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
        let text_metrics = TextMetrics::current(window, cx);
        let text_size_changed = self
            .text_metrics
            .is_some_and(|previous| previous != text_metrics);
        self.text_metrics = Some(text_metrics);
        if text_size_changed {
            self.changes_list.remeasure();
        }
        self.loading.set_loading(self.is_loading(), cx);
        let width = self.width(window);
        let show_tree = self.shows_tree(window);
        let shown_file = match &self.shown_before {
            Some(before) if !self.loading.placeholder_visible() => before,
            Some(_) | None => &self.active_file,
        };
        let content = match shown_file
            .as_ref()
            .and_then(|path| self.tabs.iter().find(|tab| &tab.path == path))
        {
            Some(tab) => self.render_file(tab, cx),
            None => self.render_changes(cx),
        };
        let tab_strip = self.render_tab_strip(cx);
        let tree_width = px(TREE_WIDTH).min(width * TREE_MAX_FRACTION);
        let tree = show_tree.then(|| self.render_tree(tree_width, window, cx));
        let panel = v_flex()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .uncovered_surface(cx)
            .child(tab_strip)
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
        div()
            .key_context("Inspector")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &CloseSession, window, cx| {
                this.close_active_tab(window, cx);
            }))
            .debug_selector(|| "agents-inspector".into())
            .w(width)
            .min_w_0()
            .h_full()
            .min_h_0()
            .flex_none()
            .child(panel)
    }
}

fn read_only_editor(
    buffer: Entity<Buffer>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Editor {
    let mut editor = Editor::for_buffer(buffer, None, window, cx);
    editor.set_read_only(true);
    editor.set_input_enabled(false);
    editor.disable_inline_diagnostics();
    editor.disable_diagnostics(cx);
    editor.set_show_gutter(true, cx);
    editor.set_show_line_numbers(true, cx);
    editor.set_show_breakpoints(false, cx);
    editor.set_show_bookmarks(false, cx);
    editor.set_show_code_actions(false, cx);
    editor.set_show_git_diff_gutter(false, cx);
    editor.set_show_wrap_guides(false, cx);
    editor.set_show_indent_guides(false, cx);
    editor.set_soft_wrap_mode(SoftWrap::None, cx);
    editor
}

fn file_editor(editor: &Entity<Editor>, cx: &App) -> EditorElement {
    let colors = cx.theme().colors();
    EditorElement::new(
        editor,
        EditorStyle {
            background: colors.editor_background.opacity(0.35),
            border: colors.border_variant,
            local_player: cx.theme().players().local(),
            text: AgentText::Code.text_style(colors.editor_foreground, cx),
            scrollbar_width: ui::EDITOR_SCROLLBAR_WIDTH,
            syntax: cx.theme().syntax().clone(),
            status: cx.theme().status().clone(),
            ..Default::default()
        },
    )
}

fn divider_color(cx: &App) -> Hsla {
    let colors = cx.theme().colors();
    if cx.theme().appearance().is_light() {
        colors.border
    } else {
        colors.border_variant
    }
}

fn tab_pill(id: impl Into<ElementId>, is_active: bool, cx: &App) -> Stateful<Div> {
    let fills = ToolbarWidgetColors::on_frame(cx);
    h_flex()
        .id(id)
        .flex_none()
        .h_7()
        .pl_2()
        .pr_1()
        .gap_1()
        .rounded(GLASS_RADIUS_SMALL)
        .cursor_pointer()
        .map(|this| {
            if is_active {
                this.bg(fills.open)
            } else {
                this.hover(move |style| style.bg(fills.hover))
            }
        })
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn tree_row(path: &Path, depth: usize, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors();
    h_flex()
        .id(ElementId::Name(path.to_string_lossy().into_owned().into()))
        .debug_selector(|| "inspector-tree-row".into())
        .flex_none()
        .w_full()
        .min_w_0()
        .h_7()
        .pl(px(6. + depth as f32 * 12.))
        .pr_1p5()
        .gap_1()
        .rounded(GLASS_RADIUS_SMALL)
        .cursor_pointer()
        .hover(|style| style.bg(colors.element_hover.opacity(0.5)))
}

fn tree_selector(path: &Path) -> String {
    format!("inspector-tree-{}", file_name(path))
}

fn tree_message(text: impl Into<SharedString>, depth: usize) -> impl IntoElement {
    div()
        .flex_none()
        .h_7()
        .pl(px(6. + depth as f32 * 12.))
        .py_0p5()
        .child(
            Label::new(text.into())
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
}

fn message(text: impl Into<SharedString>) -> impl IntoElement {
    div().p_4().child(
        Label::new(text.into())
            .size(LabelSize::Default)
            .color(Color::Muted),
    )
}

fn status_letter(status: Color) -> &'static str {
    match status {
        Color::Created => "A",
        Color::Deleted => "D",
        _ => "M",
    }
}

fn status_label(status: Color) -> impl IntoElement {
    Label::new(status_letter(status))
        .size(LabelSize::Small)
        .color(status)
}

pub(crate) fn file_icon(path: &Path, cx: &App) -> Icon {
    FileIcons::get_icon(path, cx)
        .map(Icon::from_path)
        .unwrap_or_else(|| Icon::new(IconName::File))
        .size(IconSize::XSmall)
        .color(Color::Muted)
}

fn folder_icon(path: &Path, expanded: bool, cx: &App) -> Icon {
    FileIcons::get_folder_icon(expanded, path, cx)
        .map(Icon::from_path)
        .unwrap_or_else(|| {
            Icon::new(if expanded {
                IconName::FolderOpen
            } else {
                IconName::Folder
            })
        })
        .size(IconSize::XSmall)
        .color(Color::Muted)
}

fn total_line_counts(changes: &[ChangedFile]) -> Option<(usize, usize)> {
    if changes.is_empty() {
        return Some((0, 0));
    }
    sum_of_counts(changes.iter().map(ChangedFile::counts))
}

/// The colour the tree marks a changed file with: created or modified.
fn change_status(changes: &[ChangedFile], path: &Path) -> Option<Color> {
    changes
        .iter()
        .find(|change| change.diff.path == path)
        .map(|change| {
            if change.diff.old_text.is_none() {
                Color::Created
            } else {
                Color::Modified
            }
        })
}

fn contains_changes(changes: &[ChangedFile], directory: &Path) -> bool {
    changes
        .iter()
        .any(|change| change.diff.path.starts_with(directory))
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
    let probe = bytes.get(..BINARY_PROBE_BYTES).unwrap_or(&bytes);
    if probe.contains(&0) {
        return Err(anyhow!("This is a binary file."));
    }
    String::from_utf8(bytes).map_err(|_| anyhow!("This is a binary file."))
}

/// What is directly in a folder.
#[derive(Clone)]
pub(crate) struct Folder(Vec<TreeEntry>);

impl Folder {
    pub(crate) async fn read(fs: &dyn Fs, path: &Path) -> Result<Self> {
        Ok(Self(list_directory(fs, path).await?))
    }
}

async fn list_directory(fs: &dyn Fs, directory: &Path) -> Result<Vec<TreeEntry>> {
    let mut paths = Vec::new();
    let mut listed = fs.read_dir(directory).await?;
    while let Some(path) = listed.next().await {
        let Some(path) = path.log_err() else {
            continue;
        };
        if path
            .file_name()
            .is_some_and(|name| HIDDEN_ENTRIES.iter().any(|hidden| name == *hidden))
        {
            continue;
        }
        paths.push(path);
    }
    let metadata = read_metadata(fs, &paths).await;
    let mut entries = paths
        .into_iter()
        .zip(metadata)
        .map(|(path, metadata)| TreeEntry {
            path,
            is_dir: metadata.is_some_and(|metadata| metadata.is_dir),
        })
        .collect::<Vec<_>>();
    sort_entries(&mut entries);
    Ok(entries)
}

/// Reads the metadata of a folder's entries at once: one after another, a folder of thousands
/// of files took as many round trips to the file system before it could be shown.
async fn read_metadata(fs: &dyn Fs, paths: &[PathBuf]) -> Vec<Option<fs::Metadata>> {
    futures::future::join_all(
        paths
            .iter()
            .map(|path| async move { fs.metadata(path).await.log_err().flatten() }),
    )
    .await
}

fn sort_entries(entries: &mut [TreeEntry]) {
    entries.sort_by_cached_key(|entry| {
        let name = entry
            .path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        (!entry.is_dir, name)
    });
}

struct FoundFiles {
    /// Best matches first.
    paths: Vec<PathBuf>,
    /// What `paths` leaves out, if anything.
    note: Option<SharedString>,
}

/// Files under `root` whose path matches `query`.
async fn find_files(fs: Arc<dyn Fs>, root: PathBuf, query: String) -> FoundFiles {
    let mut pending = VecDeque::from([root.clone()]);
    let mut visited = 0;
    let mut matches = Vec::new();
    let mut walk_exhausted = false;
    while !walk_exhausted && let Some(directory) = pending.pop_front() {
        let Some(mut listed) = fs.read_dir(&directory).await.log_err() else {
            continue;
        };
        let mut paths = Vec::new();
        while let Some(path) = listed.next().await {
            let Some(path) = path.log_err() else {
                continue;
            };
            visited += 1;
            if visited > MAX_WALK_ENTRIES {
                walk_exhausted = true;
                break;
            }
            paths.push(path);
        }
        let metadata = read_metadata(fs.as_ref(), &paths).await;
        for (path, metadata) in paths.into_iter().zip(metadata) {
            let Some(metadata) = metadata else {
                continue;
            };
            if metadata.is_dir {
                let skipped = path
                    .file_name()
                    .is_some_and(|name| SKIPPED_DIRECTORIES.iter().any(|skipped| name == *skipped));
                // Following links to folders could walk in circles.
                if !skipped && !metadata.is_symlink {
                    pending.push_back(path);
                }
                continue;
            }
            let relative = relative_path(&path, &root);
            if let Some(score) = match_score(&relative, &query) {
                matches.push((score, relative, path));
            }
        }
    }
    matches.sort_by(|(score, relative, _), (other_score, other_relative, _)| {
        score
            .cmp(other_score)
            .then(relative.len().cmp(&other_relative.len()))
            .then_with(|| relative.cmp(other_relative))
    });
    let note = if walk_exhausted {
        Some("This folder is too large to search completely, so files may be missing here.")
    } else if matches.len() > MAX_FILTER_RESULTS {
        Some("There are more matching files. Type more to find them.")
    } else {
        None
    };
    FoundFiles {
        paths: matches
            .into_iter()
            .take(MAX_FILTER_RESULTS)
            .map(|(_, _, path)| path)
            .collect(),
        note: note.map(SharedString::new_static),
    }
}

/// How well a relative path matches a lowercase query, lower being better:
/// in the file name, elsewhere in the path, or as letters in order.
fn match_score(relative_path: &str, query: &str) -> Option<u8> {
    let path = relative_path.to_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    if name.contains(query) {
        return Some(0);
    }
    if path.contains(query) {
        return Some(1);
    }
    let mut characters = path.chars();
    query
        .chars()
        .filter(|character| !character.is_whitespace())
        .all(|wanted| characters.any(|character| character == wanted))
        .then_some(2)
}
