use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, Result, anyhow};
use editor::{Editor, EditorElement, EditorStyle};
use file_icons::FileIcons;
use fs::Fs;
use futures::StreamExt as _;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels,
    ScrollHandle, SharedString, Stateful, Subscription, Task, TextStyle, Window, px,
};
use language::{Buffer, LanguageRegistry, language_settings::SoftWrap};
use settings::Settings as _;
use theme::ActiveTheme as _;
use ui::{
    CloseButton, CloseButtonSize, GLASS_RADIUS_SMALL, IconButtonShape, ToolbarWidgetColors,
    Tooltip, prelude::*,
};
use util::ResultExt as _;

use crate::{
    SESSION_HEADER_HEIGHT,
    thread::{AgentThread, ComputedDiff, DiffLine, DiffState, FileDiff},
    thread_view::{files_changed_label, line_counts, relative_path, render_diff_tracked},
};

#[cfg(test)]
mod tests;

pub const INSPECTOR_WIDTH: f32 = 640.;
const INSPECTOR_MIN_WIDTH: f32 = 360.;
const INSPECTOR_WIDTH_FRACTION: f32 = 0.44;
const TREE_WIDTH: f32 = 180.;
const TREE_VISIBLE_MIN_WIDTH: f32 = 560.;
/// Files larger than this are not shown; they are rarely source code.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// How many bytes are checked for a NUL byte to tell binary files apart.
const BINARY_PROBE_BYTES: usize = 8 * 1024;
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TreeEntry {
    path: PathBuf,
    is_dir: bool,
}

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
    Failed(SharedString),
}

struct FileTab {
    path: PathBuf,
    content: FileContent,
    _load: Task<()>,
}

struct ChangedFile {
    /// Shared with the thread: every streamed chunk refreshes the changes, which must not copy
    /// the files' texts each time.
    diff: Arc<FileDiff>,
    lines: Arc<[DiffLine]>,
    added: usize,
    removed: usize,
    state: DiffState,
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
    listings: HashMap<PathBuf, Listing>,
    listing_tasks: HashMap<PathBuf, Task<()>>,
    expanded: HashSet<PathBuf>,
    filter_editor: Entity<Editor>,
    filter_query: String,
    filter_results: Vec<PathBuf>,
    filter_searching: bool,
    filter_walk: Task<()>,
    focus_handle: FocusHandle,
    changes_scroll: ScrollHandle,
    tree_scroll: ScrollHandle,
    diff_scrolls: HashMap<PathBuf, ScrollHandle>,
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
            cx.observe_in(&thread, window, |this, _, window, cx| {
                this.refresh_changes(window, cx)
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
            listings: HashMap::default(),
            listing_tasks: HashMap::default(),
            expanded: HashSet::default(),
            filter_editor,
            filter_query: String::new(),
            filter_results: Vec::new(),
            filter_searching: false,
            filter_walk: Task::ready(()),
            focus_handle: cx.focus_handle(),
            changes_scroll: ScrollHandle::new(),
            tree_scroll: ScrollHandle::new(),
            diff_scrolls: HashMap::default(),
            _subscriptions: subscriptions,
        };
        this.changes = this.read_changes(cx);
        this.ensure_diff_scrolls();
        this.load_directory(directory, cx);
        this
    }

    fn ensure_diff_scrolls(&mut self) {
        let paths = self
            .changes
            .iter()
            .map(|change| change.diff.path.clone())
            .collect::<HashSet<_>>();
        self.diff_scrolls.retain(|path, _| paths.contains(path));
        for path in paths {
            self.diff_scrolls.entry(path).or_default();
        }
    }

    /// Opens a file in a tab, or shows its tab if it is open already.
    pub fn open_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.iter().any(|tab| tab.path == path) {
            let load = self.load_file(path.clone(), window, cx);
            self.tabs.push(FileTab {
                path: path.clone(),
                content: FileContent::Loading,
                _load: load,
            });
        }
        self.active_file = Some(path);
        cx.notify();
    }

    pub fn close_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.iter().position(|tab| tab.path == path) else {
            return;
        };
        self.tabs.remove(index);
        if self.active_file.as_deref() == Some(path) {
            // The tab that slides into the closed one's place, as browsers do.
            self.active_file = self
                .tabs
                .get(index)
                .or_else(|| index.checked_sub(1).and_then(|index| self.tabs.get(index)))
                .map(|tab| tab.path.clone());
        }
        cx.notify();
    }

    pub fn show_changes(&mut self, cx: &mut Context<Self>) {
        self.active_file = None;
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn active_file(&self) -> Option<&Path> {
        self.active_file.as_deref()
    }

    /// Opens a terminal in the session's folder: Ghostty when it is
    /// installed, otherwise the system's terminal.
    pub fn open_terminal(&self, cx: &App) {
        let fs = self.fs.clone();
        let directory = self.directory.clone();
        cx.background_spawn(async move {
            let is_macos = cfg!(target_os = "macos");
            let mut ghostty_app = None;
            if is_macos {
                let candidates = [
                    PathBuf::from("/Applications/Ghostty.app"),
                    util::paths::home_dir().join("Applications/Ghostty.app"),
                ];
                for candidate in candidates {
                    if fs.is_dir(&candidate).await {
                        ghostty_app = Some(candidate);
                        break;
                    }
                }
            }
            let ghostty_on_path = if is_macos {
                None
            } else {
                // Not finding Ghostty only means another terminal opens.
                which::which("ghostty").ok()
            };
            let (program, arguments) =
                terminal_command(ghostty_app, ghostty_on_path, &directory, is_macos);
            let status = util::command::new_command(&program)
                .args(&arguments)
                .current_dir(&directory)
                .status()
                .await
                .with_context(|| format!("starting {program}"))?;
            if !status.success() {
                return Err(anyhow!("{program} exited with {status}"));
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    /// The thread notifies for every streamed chunk, so a file whose texts did not change keeps
    /// the line counts diffed before instead of being diffed again.
    fn read_changes(&self, cx: &App) -> Vec<ChangedFile> {
        self.thread
            .read(cx)
            .changed_diffs()
            .iter()
            .map(|computed| {
                let previous = self.changes.iter().find(|previous| {
                    Arc::ptr_eq(&previous.diff, &computed.file) || previous.diff == computed.file
                });
                changed_file_from(computed, previous)
            })
            .collect()
    }

    fn total_line_counts(&self) -> (usize, usize) {
        total_line_counts(&self.changes)
    }

    fn counts_ready(&self) -> bool {
        self.changes
            .iter()
            .all(|change| change.state == DiffState::Ready)
    }

    fn refresh_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changes = self.read_changes(cx);
        let mut new_files = Vec::new();
        let mut edited_files = Vec::new();
        for change in &changes {
            let previous = self
                .changes
                .iter()
                .find(|previous| previous.diff.path == change.diff.path);
            match previous {
                Some(previous)
                    if Arc::ptr_eq(&previous.diff, &change.diff)
                        || previous.diff.new_text == change.diff.new_text => {}
                Some(_) => edited_files.push(change.diff.path.clone()),
                None => {
                    new_files.push(change.diff.path.clone());
                    edited_files.push(change.diff.path.clone());
                }
            }
        }
        self.changes = changes;
        self.ensure_diff_scrolls();

        // A new file can come with new folders, so the nearest listed one is read again.
        let new_parents = new_files
            .iter()
            .filter_map(|path| {
                path.ancestors()
                    .skip(1)
                    .find(|ancestor| self.listings.contains_key(*ancestor))
            })
            .map(Path::to_path_buf)
            .collect::<HashSet<_>>();
        for parent in new_parents {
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
        cx.notify();
    }

    fn load_file(&self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let fs = self.fs.clone();
        let language_registry = self.language_registry.clone();
        cx.spawn_in(window, async move |this, cx| {
            let text = load_text(fs.as_ref(), &path).await;
            let buffer = this.update_in(cx, |this, window, cx| {
                let tab = this.tabs.iter_mut().find(|tab| tab.path == path)?;
                let text = match text {
                    Ok(text) => text,
                    Err(error) => {
                        tab.content = FileContent::Failed(format!("{error:#}").into());
                        cx.notify();
                        return None;
                    }
                };
                if let FileContent::Loaded { buffer, .. } = &tab.content {
                    buffer.update(cx, |buffer, cx| {
                        buffer.set_text(text, cx);
                    });
                    cx.notify();
                    return None;
                }
                let buffer = cx.new(|cx| Buffer::local(text, cx));
                let editor = cx.new(|cx| read_only_editor(buffer.clone(), window, cx));
                tab.content = FileContent::Loaded {
                    buffer: buffer.clone(),
                    editor,
                };
                cx.notify();
                Some(buffer)
            });
            let (Ok(Some(buffer)), Some(language_registry)) = (buffer, language_registry) else {
                return;
            };
            // Files of no known language stay plain text.
            if language_registry.language_for_file_path(&path).is_none() {
                return;
            }
            let Some(language) = language_registry
                .load_language_for_file_path(&path)
                .await
                .log_err()
            else {
                return;
            };
            buffer.update(cx, |buffer, cx| {
                buffer.set_language_registry(language_registry);
                buffer.set_language(Some(language), cx);
            });
        })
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
                    this.listings.insert(directory.clone(), listing);
                    this.listing_tasks.remove(&directory);
                    cx.notify();
                })
                .log_err();
            }
        });
        self.listing_tasks.insert(directory, task);
    }

    fn toggle_directory(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        if !self.expanded.remove(&directory) {
            if !self.listings.contains_key(&directory) {
                self.load_directory(directory.clone(), cx);
            }
            self.expanded.insert(directory);
        }
        cx.notify();
    }

    fn set_filter(&mut self, query: String, cx: &mut Context<Self>) {
        self.filter_query = query;
        let query = self.filter_query.trim().to_lowercase();
        if query.is_empty() {
            self.filter_results.clear();
            self.filter_searching = false;
            self.filter_walk = Task::ready(());
            cx.notify();
            return;
        }
        self.filter_searching = true;
        let fs = self.fs.clone();
        let root = self.directory.clone();
        let search = cx.background_spawn(async move { find_files(fs, root, query).await });
        // Replacing the task drops the walk of the previous query.
        self.filter_walk = cx.spawn(async move |this, cx| {
            let results = search.await;
            this.update(cx, |this, cx| {
                this.filter_results = results;
                this.filter_searching = false;
                cx.notify();
            })
            .log_err();
        });
        cx.notify();
    }

    fn change_status(&self, path: &Path) -> Option<Color> {
        change_status(&self.changes, path)
    }

    fn contains_changes(&self, directory: &Path) -> bool {
        contains_changes(&self.changes, directory)
    }

    fn render_tab_strip(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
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
                .child(
                    CloseButton::new(("inspector-close-tab", index), CloseButtonSize::Inline)
                        .aria_label("Close tab")
                        .tooltip(Tooltip::text("Close Tab"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.close_file(&close_path, cx);
                        })),
                )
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
            .border_color(colors.border_variant.opacity(0.6))
            .child(
                h_flex()
                    .id("inspector-tabs")
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .overflow_x_scroll()
                    .child(changes_tab)
                    .children(file_tabs)
                    .child(
                        IconButton::new("inspector-find-file", IconName::Plus)
                            .shape(IconButtonShape::Square)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text("Find a File"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.filter_editor.focus_handle(cx).focus(window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_changes(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let (added, removed) = self.total_line_counts();
        let counts_ready = self.counts_ready();
        let diff_scrolls = self
            .changes
            .iter()
            .map(|change| {
                self.diff_scrolls
                    .get(&change.diff.path)
                    .cloned()
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>();
        let header = h_flex()
            .debug_selector(|| "inspector-changes-header".into())
            .w_full()
            .min_w_0()
            .flex_none()
            .px_3()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(colors.border_variant.opacity(0.6))
            .child(
                Icon::new(IconName::FileDiff)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(Label::new(files_changed_label(self.changes.len())).size(LabelSize::Default))
            .when(counts_ready, |this| this.child(line_counts(added, removed)));

        let files = self.changes.iter().enumerate().zip(diff_scrolls).map(
            |((index, change), diff_scroll)| {
                let collapsed = self.collapsed_changes.contains(&change.diff.path);
                let toggle_path = change.diff.path.clone();
                let open_path = change.diff.path.clone();
                let card_selector = format!("inspector-change-card-{index}");
                let header_selector = format!("inspector-change-{index}");
                let diff_selector = format!("inspector-change-diff-{index}");
                v_flex()
                    .debug_selector(move || card_selector)
                    .w_full()
                    .min_w_0()
                    .flex_none()
                    .rounded_lg()
                    .overflow_hidden()
                    .border_1()
                    .border_color(colors.border_variant.opacity(0.6))
                    .bg(colors.editor_background.opacity(0.35))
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
                            .child(
                                div()
                                    .id(("inspector-change-name", index))
                                    .flex_1()
                                    .min_w_0()
                                    .cursor_pointer()
                                    .hover(|style| style.underline())
                                    .child(
                                        Label::new(relative_path(
                                            &change.diff.path,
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
                            )
                            .when(change.state == DiffState::Ready, |header| {
                                header.child(line_counts(change.added, change.removed))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.collapsed_changes.remove(&toggle_path) {
                                    this.collapsed_changes.insert(toggle_path.clone());
                                }
                                cx.notify();
                            })),
                    )
                    .when(!collapsed, |this| {
                        this.child(
                            div()
                                .debug_selector(move || diff_selector)
                                .w_full()
                                .min_w_0()
                                .border_t_1()
                                .border_color(colors.border_variant.opacity(0.4))
                                .child(render_diff_tracked(
                                    format!("inspector-diff-{index}"),
                                    &change.lines,
                                    &diff_scroll,
                                    Some(&self.changes_scroll),
                                    cx,
                                )),
                        )
                    })
            },
        );

        v_flex()
            .w_full()
            .min_w_0()
            .min_h_0()
            .size_full()
            .overflow_hidden()
            .child(header)
            .child(
                v_flex()
                    .id("inspector-changes")
                    .debug_selector(|| "inspector-changes".into())
                    .w_full()
                    .min_w_0()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.changes_scroll)
                    .p_3()
                    .gap_3()
                    .when(self.changes.is_empty(), |this| {
                        this.child(
                            v_flex()
                                .debug_selector(|| "inspector-changes-empty".into())
                                .w_full()
                                .p_4()
                                .gap_1()
                                .child(
                                    Label::new("No changes yet")
                                        .size(LabelSize::Default)
                                        .color(Color::Default),
                                )
                                .child(
                                    Label::new("The agent has not changed any files yet.")
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                ),
                        )
                    })
                    .children(files),
            )
            .into_any_element()
    }

    fn render_file(&self, tab: &FileTab, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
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
            .border_color(colors.border_variant.opacity(0.6))
            .child(file_icon(&tab.path, cx))
            .child(
                Label::new(relative_path(&tab.path, &self.directory))
                    .flex_1()
                    .size(LabelSize::Default)
                    .truncate(),
            )
            .child(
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
            )
            .child(
                IconButton::new("inspector-open-in-flint", IconName::ArrowUpRight)
                    .shape(IconButtonShape::Square)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .tooltip(Tooltip::text("Open in Flint"))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(InspectorEvent::OpenInFlint(flint_path.clone()));
                    })),
            );
        let body = match &tab.content {
            FileContent::Loading => message("Loading…").into_any_element(),
            FileContent::Failed(error) => message(error.clone()).into_any_element(),
            FileContent::Loaded { editor, .. } => div()
                .size_full()
                .child(file_editor(editor, cx))
                .into_any_element(),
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

    fn render_tree(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = Vec::new();
        if self.filter_query.trim().is_empty() {
            self.tree_rows(&self.directory, 0, &mut rows, cx);
        } else {
            self.filter_rows(&mut rows, cx);
        }

        let colors = cx.theme().colors();
        let filter = h_flex()
            .m_1p5()
            .px_2()
            .py_1()
            .gap_1p5()
            .rounded_lg()
            .border_1()
            .border_color(colors.border_variant.opacity(0.6))
            .bg(colors.element_background.opacity(0.35))
            .child(
                Icon::new(IconName::MagnifyingGlass)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(filter_editor_element(&self.filter_editor, cx)),
            );

        v_flex()
            .w(px(TREE_WIDTH))
            .min_w_0()
            .h_full()
            .min_h_0()
            .flex_none()
            .overflow_hidden()
            .border_l_1()
            .border_color(colors.border_variant.opacity(0.6))
            .child(
                div()
                    .flex_none()
                    .debug_selector(|| "inspector-filter".into())
                    .child(filter),
            )
            .child(
                v_flex()
                    .id("inspector-tree")
                    .debug_selector(|| "inspector-tree".into())
                    .w_full()
                    .min_w_0()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.tree_scroll)
                    .px_1()
                    .pb_2()
                    .children(rows),
            )
            .into_any_element()
    }

    fn tree_rows(
        &self,
        directory: &Path,
        depth: usize,
        rows: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) {
        let entries = match self.listings.get(directory) {
            Some(Listing::Loaded(entries)) => entries,
            Some(Listing::Failed(error)) => {
                rows.push(tree_message(error.clone(), depth).into_any_element());
                return;
            }
            Some(Listing::Loading) | None => {
                rows.push(tree_message("Loading…", depth).into_any_element());
                return;
            }
        };
        for entry in entries {
            let name = entry
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let row_id = SharedString::from(format!("tree:{}", entry.path.to_string_lossy()));
            let path = entry.path.clone();
            if entry.is_dir {
                let expanded = self.expanded.contains(&entry.path);
                let color = if self.contains_changes(&entry.path) {
                    Color::Modified
                } else {
                    Color::Default
                };
                rows.push(
                    tree_row(row_id, depth, cx)
                        .child(
                            Icon::new(if expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                        )
                        .child(folder_icon(&entry.path, expanded, cx))
                        .child(
                            Label::new(name)
                                .flex_1()
                                .size(LabelSize::Default)
                                .color(color)
                                .truncate(),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_directory(path.clone(), cx)
                        }))
                        .into_any_element(),
                );
                if expanded {
                    self.tree_rows(&entry.path, depth + 1, rows, cx);
                }
            } else {
                let status = self.change_status(&entry.path);
                let is_active = self.active_file.as_ref() == Some(&entry.path);
                rows.push(
                    tree_row(row_id, depth, cx)
                        .when(is_active, |this| {
                            this.bg(cx.theme().colors().element_selected.opacity(0.5))
                        })
                        // Lines file names up with the folder names beside
                        // their chevrons.
                        .child(div().w(IconSize::XSmall.rems()).flex_none())
                        .child(file_icon(&entry.path, cx))
                        .child(
                            Label::new(name)
                                .flex_1()
                                .size(LabelSize::Default)
                                .when_some(status, |this, color| this.color(color))
                                .truncate(),
                        )
                        .when_some(status, |this, color| this.child(status_letter(color)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_file(path.clone(), window, cx)
                        }))
                        .into_any_element(),
                );
            }
        }
    }

    fn filter_rows(&self, rows: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        if self.filter_results.is_empty() {
            let text = if self.filter_searching {
                "Searching…"
            } else {
                "No matching files"
            };
            rows.push(tree_message(text, 0).into_any_element());
            return;
        }
        for path in &self.filter_results {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let parent = path
                .parent()
                .map(|parent| relative_path(parent, &self.directory))
                .unwrap_or_default();
            let status = self.change_status(path);
            let open_path = path.clone();
            rows.push(
                tree_row(
                    SharedString::from(format!("match:{}", path.to_string_lossy())),
                    0,
                    cx,
                )
                .child(file_icon(path, cx))
                .child(
                    Label::new(name)
                        .size(LabelSize::Default)
                        .when_some(status, |this, color| this.color(color)),
                )
                .child(
                    Label::new(parent)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                )
                .tooltip(Tooltip::text(relative_path(path, &self.directory)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_file(open_path.clone(), window, cx)
                }))
                .into_any_element(),
            );
        }
    }
}

impl Focusable for Inspector {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Inspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = panel_width(window.viewport_size().width);
        let show_tree = width >= px(TREE_VISIBLE_MIN_WIDTH);
        let content = match self
            .active_file
            .as_ref()
            .and_then(|path| self.tabs.iter().find(|tab| &tab.path == path))
        {
            Some(tab) => self.render_file(tab, cx),
            None => self.render_changes(cx),
        };
        let tab_strip = self.render_tab_strip(cx);
        let tree = show_tree.then(|| self.render_tree(cx));
        let panel = v_flex()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .uncovered_surface(cx)
            .child(
                div()
                    .flex_none()
                    .h(px(SESSION_HEADER_HEIGHT))
                    .border_b_1()
                    .border_color(ToolbarWidgetColors::on_frame(cx).hairline),
            )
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
            .debug_selector(|| "agents-inspector".into())
            .w(width)
            .min_w_0()
            .h_full()
            .min_h_0()
            .flex_none()
            .child(ui::island(panel, cx))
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
    let settings = theme_settings::ThemeSettings::get_global(cx);
    let text_style = TextStyle {
        color: colors.editor_foreground,
        font_family: settings.buffer_font.family.clone(),
        font_features: settings.buffer_font.features.clone(),
        font_fallbacks: settings.buffer_font.fallbacks.clone(),
        font_size: px(13.).into(),
        font_weight: settings.buffer_font.weight,
        line_height: relative(settings.buffer_line_height.value()),
        ..Default::default()
    };
    EditorElement::new(
        editor,
        EditorStyle {
            background: colors.editor_background.opacity(0.35),
            border: colors.border_variant,
            local_player: cx.theme().players().local(),
            text: text_style,
            scrollbar_width: ui::EDITOR_SCROLLBAR_WIDTH,
            syntax: cx.theme().syntax().clone(),
            status: cx.theme().status().clone(),
            ..Default::default()
        },
    )
}

fn filter_editor_element(editor: &Entity<Editor>, cx: &App) -> EditorElement {
    let colors = cx.theme().colors();
    let settings = theme_settings::ThemeSettings::get_global(cx);
    let text_style = TextStyle {
        color: colors.text,
        font_family: settings.ui_font.family.clone(),
        font_features: settings.ui_font.features.clone(),
        font_fallbacks: settings.ui_font.fallbacks.clone(),
        font_size: px(13.).into(),
        font_weight: settings.ui_font.weight,
        line_height: relative(1.4),
        ..Default::default()
    };
    EditorElement::new(
        editor,
        EditorStyle {
            background: gpui::transparent_black(),
            local_player: cx.theme().players().local(),
            text: text_style,
            ..Default::default()
        },
    )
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
        .border_1()
        .cursor_pointer()
        .map(|this| {
            if is_active {
                this.bg(fills.open).border_color(fills.hairline)
            } else {
                this.border_color(gpui::transparent_black())
                    .hover(move |style| style.bg(fills.hover))
            }
        })
}

fn tree_row(id: SharedString, depth: usize, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors();
    h_flex()
        .id(ElementId::Name(id))
        .debug_selector(|| "inspector-tree-row".into())
        .flex_none()
        .w_full()
        .min_w_0()
        .h_7()
        .pl(px(6. + depth as f32 * 12.))
        .pr_1p5()
        .gap_1()
        .rounded_md()
        .cursor_pointer()
        .hover(|style| style.bg(colors.element_hover.opacity(0.5)))
}

fn tree_message(text: impl Into<SharedString>, depth: usize) -> impl IntoElement {
    div()
        .flex_none()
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

fn status_letter(color: Color) -> impl IntoElement {
    let letter = if color == Color::Created { "A" } else { "M" };
    Label::new(letter).size(LabelSize::Small).color(color)
}

fn file_icon(path: &Path, cx: &App) -> Icon {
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

fn changed_file_from(computed: &ComputedDiff, previous: Option<&ChangedFile>) -> ChangedFile {
    let (added, removed) = if computed.state == DiffState::Ready {
        previous
            .filter(|previous| previous.state == DiffState::Ready)
            .map(|previous| (previous.added, previous.removed))
            .unwrap_or((computed.added, computed.removed))
    } else {
        (computed.added, computed.removed)
    };
    ChangedFile {
        diff: computed.file.clone(),
        lines: computed.lines.clone(),
        added,
        removed,
        state: computed.state,
    }
}

fn total_line_counts(changes: &[ChangedFile]) -> (usize, usize) {
    changes.iter().fold((0, 0), |(added, removed), change| {
        (added + change.added, removed + change.removed)
    })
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

/// The program and arguments that open a terminal in `directory`.
fn terminal_command(
    ghostty_app: Option<PathBuf>,
    ghostty_on_path: Option<PathBuf>,
    directory: &Path,
    is_macos: bool,
) -> (String, Vec<String>) {
    let working_directory = format!("--working-directory={}", directory.to_string_lossy());
    if is_macos {
        match ghostty_app {
            // `-n` opens a new Ghostty window even when Ghostty runs already,
            // since `open` would otherwise drop the arguments.
            Some(app) => (
                "open".to_string(),
                vec![
                    "-na".to_string(),
                    app.to_string_lossy().into_owned(),
                    "--args".to_string(),
                    working_directory,
                ],
            ),
            None => (
                "open".to_string(),
                vec![
                    "-a".to_string(),
                    "Terminal".to_string(),
                    directory.to_string_lossy().into_owned(),
                ],
            ),
        }
    } else {
        match ghostty_on_path {
            Some(ghostty) => (
                ghostty.to_string_lossy().into_owned(),
                vec![working_directory],
            ),
            None => ("x-terminal-emulator".to_string(), Vec::new()),
        }
    }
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

/// Files under `root` whose path matches `query`, best matches first.
async fn find_files(fs: Arc<dyn Fs>, root: PathBuf, query: String) -> Vec<PathBuf> {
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
    matches
        .into_iter()
        .take(MAX_FILTER_RESULTS)
        .map(|(_, _, path)| path)
        .collect()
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
