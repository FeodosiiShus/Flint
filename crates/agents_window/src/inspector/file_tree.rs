use std::collections::BTreeSet;

use gpui::{FocusHandle, WeakEntity};
use ui::Color;

use crate::thread::mentions;
use crate::thread_view::ComposerArea;

use super::*;

mod deleted_files;
pub(super) mod folder_listings;
mod ignore;
mod interactions;
mod keys;
mod render;
mod rows;
mod search;
mod selection;
mod size;
mod tree_display;
mod tree_filter;
mod tree_settings;

use deleted_files::DeletedFiles;
pub(super) use folder_listings::{FolderListings, VisibleArgs, VisibleChildren, expanded_folders};
use tree_display::TreeDisplay;
use tree_filter::{FinishedSearch, TreeFilter};
use tree_settings::TreeSettings;

use search::FilterMatch;

#[cfg(test)]
pub(crate) use ignore::ignored_paths;
pub(crate) use rows::{
    Folder, Listing, MAX_WALK_ENTRIES, TreeRow, is_skipped_directory, read_metadata,
};
#[cfg(test)]
pub(crate) use rows::{TreeEntry, sort_entries, total_line_counts};
pub(crate) use size::load_tree_width;
#[cfg(test)]
pub(crate) use size::{TREE_WIDTH, TREE_WIDTH_KEY, TREE_WIDTH_SAVE_DELAY};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ChangeEntry {
    pub(super) status: Color,
    pub(super) added: Option<usize>,
    pub(super) removed: Option<usize>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct ChangeFolder {
    pub(super) count: usize,
    pub(super) totals: Option<(usize, usize)>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct ChangeStats {
    pub(super) paths: HashMap<PathBuf, ChangeEntry>,
    pub(super) folders: HashMap<PathBuf, ChangeFolder>,
}

impl ChangeStats {
    pub(super) fn build(changes: &[ChangedFile]) -> Self {
        let mut stats = Self::default();
        for change in changes {
            let path = &change.diff.path;
            let lines = change.counts().lines();
            let status = if change.diff.old_text.is_none() {
                Color::Created
            } else {
                Color::Modified
            };
            stats.paths.entry(path.clone()).or_insert(ChangeEntry {
                status,
                added: lines.map(|(added, _)| added),
                removed: lines.map(|(_, removed)| removed),
            });
            for directory in path.ancestors().skip(1) {
                let folder = stats.folders.entry(directory.to_path_buf()).or_default();
                folder.count += 1;
                if let Some((added, removed)) = lines {
                    let totals = folder.totals.get_or_insert((0, 0));
                    totals.0 += added;
                    totals.1 += removed;
                }
            }
        }
        stats
    }

    pub(super) fn status(&self, path: &Path) -> Option<Color> {
        self.paths.get(path).map(|entry| entry.status)
    }

    pub(super) fn counts(&self, path: &Path) -> (Option<usize>, Option<usize>) {
        self.paths
            .get(path)
            .map_or((None, None), |entry| (entry.added, entry.removed))
    }

    pub(super) fn folder_count(&self, directory: &Path) -> usize {
        self.folders.get(directory).map_or(0, |folder| folder.count)
    }

    pub(super) fn folder_totals(&self, directory: &Path) -> Option<(usize, usize)> {
        self.folders.get(directory).and_then(|folder| folder.totals)
    }
}

#[derive(Default)]
pub(crate) struct TreeSelection {
    pub(super) focused: Option<PathBuf>,
    pub(super) marked: BTreeSet<PathBuf>,
}

impl TreeSelection {
    pub(super) fn clear(&mut self) {
        self.focused = None;
        self.marked.clear();
    }

    pub(super) fn clear_focused(&mut self) {
        self.focused = None;
    }

    pub(super) fn clear_marks(&mut self) {
        self.marked.clear();
    }

    pub(super) fn forget_under(&mut self, roots: &[PathBuf]) {
        let under = |path: &Path| {
            roots
                .iter()
                .any(|root| path == root || path.starts_with(root))
        };
        if self.focused.as_deref().is_some_and(|path| under(path)) {
            self.focused = None;
        }
        self.marked.retain(|path| !under(path.as_path()));
    }

    pub(super) fn drop_stale(&mut self, present: &dyn Fn(&Path) -> bool) {
        if self.focused.as_deref().is_some_and(|path| !present(path)) {
            self.focused = None;
        }
        self.marked.retain(|path| present(path.as_path()));
    }

    pub(super) fn focused(&self) -> Option<&Path> {
        self.focused.as_deref()
    }

    pub(super) fn focus(&mut self, path: &Path) {
        self.focused = Some(path.to_path_buf());
    }

    pub(super) fn is_focused(&self, path: &Path) -> bool {
        self.focused.as_deref() == Some(path)
    }

    pub(super) fn is_marked(&self, path: &Path) -> bool {
        self.marked.contains(path)
    }

    pub(super) fn next_plain_row(&self, rows: &[TreeRow], index: usize) -> Option<usize> {
        rows.get(index + 1)
            .filter(|row| !row.is_name_edit())
            .map(|_| index + 1)
    }

    pub(super) fn rename_focused(&mut self, from: &Path, to: &Path) {
        if self.focused.as_deref() == Some(from) {
            self.focused = Some(to.to_path_buf());
        }
    }

    pub(super) fn select_only(&mut self, path: &Path) {
        self.focused = Some(path.to_path_buf());
        self.marked.clear();
    }

    /// Marks `target` with `path`, as a shift click does: the previously focused
    /// entry anchors the range when it is still shown.
    pub(super) fn focus_marking_range(&mut self, rows: &[TreeRow], target: &Path) {
        let paths = rows
            .iter()
            .filter(|row| !row.is_name_edit())
            .filter_map(|row| row.path().map(Path::to_path_buf))
            .collect::<Vec<_>>();
        let Some(target_index) = paths.iter().position(|candidate| candidate == target) else {
            return;
        };
        let anchor = self
            .focused
            .as_deref()
            .and_then(|focused| paths.iter().position(|candidate| candidate == focused))
            .unwrap_or(target_index);
        let range = paths.get(anchor.min(target_index)..=anchor.max(target_index));
        for candidate in range.into_iter().flatten() {
            self.marked.insert(candidate.clone());
        }
        self.focused = Some(target.to_path_buf());
    }

    /// Toggles the mark on `path`, then focuses it when it ends up marked and
    /// drops the focus when it does not, as a ctrl/cmd click does.
    pub(super) fn toggle_mark_focus(&mut self, path: &Path) {
        if self.toggle_marked(path) {
            self.focused = Some(path.to_path_buf());
        } else {
            self.focused = None;
        }
    }

    fn toggle_marked(&mut self, path: &Path) -> bool {
        if self.marked.is_empty() {
            self.marked.extend(self.focused.clone());
        }
        if self.marked.remove(path) {
            false
        } else {
            self.marked.insert(path.to_path_buf());
            true
        }
    }

    /// The paths a command on the selection acts on: the marked ones when
    /// any of them still exists (`present` says so), else the focused one.
    pub(super) fn selected_present(&self, present: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
        let marked = self
            .marked
            .iter()
            .filter(|path| present(path.as_path()))
            .cloned()
            .collect::<Vec<_>>();
        if !marked.is_empty() {
            return marked;
        }
        self.focused
            .iter()
            .filter(|path| present(path.as_path()))
            .cloned()
            .collect()
    }
}

pub(crate) struct FileTree {
    pub(crate) change_stats: ChangeStats,
    pub(crate) listings: FolderListings,
    pub(crate) filter: TreeFilter,
    pub(crate) composer: Option<WeakEntity<ComposerArea>>,
    pub(crate) selection: TreeSelection,
    pub(crate) deleted: DeletedFiles,
    pub(crate) display: TreeDisplay,
    pub(crate) settings: TreeSettings,
    pub(crate) focus_handle: FocusHandle,
}

impl FileTree {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Inspector>) -> Self {
        load_tree_width(cx);
        let filter_editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Filter files…", window, cx);
            editor
        });
        let subscription = cx.observe(&filter_editor, |this, editor, cx| {
            let query = editor.read(cx).text(cx);
            if query != this.file_tree.filter.query() {
                this.set_filter(query, cx);
            }
        });
        let mut file_tree = Self {
            change_stats: ChangeStats::default(),
            listings: FolderListings::new(),
            filter: TreeFilter::new(filter_editor, subscription),
            composer: None,
            selection: TreeSelection::default(),
            deleted: DeletedFiles::new(),
            display: TreeDisplay::new(),
            settings: TreeSettings::new(),
            focus_handle: cx.focus_handle(),
        };
        file_tree.settings.sync_settings(cx);
        file_tree
    }

    pub(super) fn change_status(&self, path: &Path) -> Option<Color> {
        if self.deleted.contains(path) {
            return Some(Color::Deleted);
        }
        self.change_stats.status(path)
    }

    pub(super) fn changed_count(&self, directory: &Path) -> usize {
        self.change_stats.folder_count(directory)
    }

    pub(super) fn change_counts(&self, path: &Path) -> (Option<usize>, Option<usize>) {
        self.change_stats.counts(path)
    }

    pub(super) fn folder_totals(&self, directory: &Path) -> Option<(usize, usize)> {
        self.change_stats.folder_totals(directory)
    }
}

impl FileTree {
    pub(super) fn selected_paths(&self, fs: &dyn fs::Fs) -> Vec<PathBuf> {
        self.selection
            .selected_present(&|path: &Path| self.deleted.still_present(fs, path))
    }

    pub(super) fn forget_selection_under(&mut self, roots: &[PathBuf]) {
        self.selection.forget_under(roots);
    }

    pub(super) fn drop_stale_selection(&mut self, fs: &dyn fs::Fs) {
        self.selection
            .drop_stale(&|path: &Path| self.deleted.still_present(fs, path));
    }

    pub(super) fn remove_paths_from_filter(&mut self, paths: &[PathBuf]) {
        if self.filter.remove_paths(paths) {
            self.display.invalidate_rows();
        }
    }

    /// Selects `path` as the only focused entry and scrolls to its row.
    pub(super) fn select_path(&mut self, path: &Path, rows: &[TreeRow]) {
        self.selection.select_only(path);
        self.display.scroll_to_path(rows, path);
    }

    pub(super) fn key_context(&self, window: &Window, cx: &App, editing: bool) -> KeyContext {
        let mut context = KeyContext::new_with_defaults();
        context.add("InspectorTree");
        let (filter_focused, searching) = self.filter.focus_state(window, cx);
        if searching {
            context.add("InspectorTreeSearching");
        }
        if filter_focused {
            context.add("InspectorTreeFilterFocused");
        }
        if editing {
            context.add("InspectorTreeEditing");
        }
        context
    }

    /// Hides the tree: forgets the request, clears the selection and the
    /// filter text, and hands the focus to `panel_focus` when it was in the
    /// filter editor or the tree.
    pub(crate) fn hide_tree(
        &mut self,
        panel_focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        self.display.forget_request();
        self.selection.clear();
        self.filter.clear_editor(window, cx);
        keep_focus_of(
            panel_focus,
            &self.filter.editor().focus_handle(cx),
            window,
            cx,
        );
        keep_focus_of(panel_focus, &self.focus_handle, window, cx);
        cx.notify();
    }

    /// Expands every ancestor of `path` below `root`, and `path` itself when
    /// it is a listed folder, and marks it as the pending reveal. Returns the
    /// ancestors to load.
    pub(super) fn reveal_in_tree(&mut self, root: &Path, path: &Path) -> Vec<PathBuf> {
        let mut to_load = Vec::new();
        for ancestor in path.ancestors().skip(1) {
            if ancestor == root || !ancestor.starts_with(root) {
                break;
            }
            self.listings.expand(ancestor);
            to_load.push(ancestor.to_path_buf());
        }
        if self.listings.has_folder(path) {
            self.listings.expand(path);
        }
        self.display.set_pending_reveal(path);
        self.display.invalidate_rows();
        to_load
    }

    pub(super) fn toggle_changed_only(&mut self, cx: &mut Context<Inspector>) {
        self.settings.toggle_changed_only();
        self.display.invalidate_rows();
        self.selection.clear();
        cx.notify();
    }

    /// What opening the focused entry should do.
    pub(super) fn open_selection(&self, rows: &[TreeRow]) -> selection::EntryActivation {
        match self.selection.focused() {
            Some(focused) => selection::selected_entry_kind(rows, focused),
            None => selection::EntryActivation::Nothing,
        }
    }

    /// Collapses the focused folder, or focuses its parent directory row.
    pub(super) fn collapse_selection(&mut self, rows: &[TreeRow]) -> selection::CollapseOutcome {
        let Some(focused) = self.selection.focused().map(Path::to_path_buf) else {
            return selection::CollapseOutcome::Nothing;
        };
        let outcome = selection::collapse_outcome(rows, &focused);
        match outcome {
            selection::CollapseOutcome::Collapse => {
                self.listings.collapse(&focused);
                self.selection.focus(&focused);
                self.display.invalidate_rows();
            }
            selection::CollapseOutcome::FocusParent(index) => {
                if let Some(path) = selection::focus_at(rows, index) {
                    self.selection.focus(&path);
                    self.display
                        .scroll_to_item(index, gpui::ScrollStrategy::Nearest);
                }
            }
            selection::CollapseOutcome::Nothing => {}
        }
        outcome
    }

    /// Expands the focused folder; on an expanded folder focuses the next
    /// row; on a file asks for it to be opened.
    pub(super) fn expand_selection(&mut self, rows: &[TreeRow]) -> selection::ExpandOutcome {
        let Some(focused) = self.selection.focused().map(Path::to_path_buf) else {
            return selection::ExpandOutcome::Nothing;
        };
        let outcome = selection::expand_outcome(rows, &focused);
        match outcome {
            selection::ExpandOutcome::Expand => {
                self.listings.expand(&focused);
                self.display.invalidate_rows();
            }
            selection::ExpandOutcome::FocusNext => {
                if let Some(index) = selection::row_index_of(rows, &focused)
                    && let Some(next) = self.selection.next_plain_row(rows, index)
                {
                    if let Some(path) = selection::focus_at(rows, next) {
                        self.selection.focus(&path);
                        self.display
                            .scroll_to_item(next, gpui::ScrollStrategy::Nearest);
                    }
                }
            }
            selection::ExpandOutcome::OpenFile | selection::ExpandOutcome::Nothing => {}
        }
        outcome
    }

    /// Marks the range to `path` (shift), toggles its mark (secondary), or
    /// selects it alone (plain). Returns what should then happen: the panel
    /// focuses the tree, and for a plain click it toggles a folder or opens
    /// the file.
    pub(super) fn click_row(&mut self, click: selection::ClickRow) -> selection::ClickOutcome {
        let selection::ClickRow {
            rows,
            path,
            modifiers,
        } = click;
        let rows = &rows;
        let path = path.as_path();
        if modifiers.shift {
            self.selection.focus_marking_range(rows, path);
            return selection::ClickOutcome::Marked;
        }
        if modifiers.secondary() {
            self.selection.toggle_mark_focus(path);
            return selection::ClickOutcome::Marked;
        }
        self.selection.select_only(path);
        if selection::selected_entry_kind(rows, path) == selection::EntryActivation::ToggleDirectory
        {
            selection::ClickOutcome::ToggleDirectory
        } else {
            selection::ClickOutcome::OpenFile
        }
    }

    /// The folders to load for toggling `directory`, or nothing when it
    /// collapsed. The toggle itself is applied here.
    pub(super) fn toggle_directory(&mut self, directory: &Path) -> Option<Vec<PathBuf>> {
        if self.listings.collapse(directory) {
            self.display.invalidate_rows();
            return None;
        }
        let mut shown = self.listings.expanded_under(directory);
        shown.push(directory.to_path_buf());
        self.listings.expand(directory);
        self.display.invalidate_rows();
        Some(shown)
    }
}

fn keep_focus_of(panel_focus: &FocusHandle, part: &FocusHandle, window: &mut Window, cx: &mut App) {
    if part.contains_focused(window, cx) {
        window.focus(panel_focus, cx);
    }
}

/// Reloads `directory` in the tree after the panel's filter index and
/// ignored list are refreshed, and notifies. The tree-side steps (invalidating
/// the shown rows and dropping a selection that no longer exists) run here;
/// the panel steps go through `inspector`.
pub(super) fn reload_directory(
    inspector: &mut Inspector,
    directory: &Path,
    cx: &mut Context<Inspector>,
) {
    inspector.file_tree.display.invalidate_rows();
    let fs = inspector.fs.clone();
    inspector.file_tree.drop_stale_selection(fs.as_ref());
    inspector.invalidate_filter_index(cx);
    inspector.refresh_ignored(cx);
    inspector.load_directory(directory.to_path_buf(), cx);
    inspector.rerun_filter(cx);
    cx.notify();
}

/// Whether the tree is shown in the panel, for the thread view that owns just
/// the panel entity.
pub(crate) fn tree_shown(inspector: &Inspector) -> bool {
    inspector.file_tree.display.shows_tree()
}

pub(crate) fn tree_opened_by_browse_files(inspector: &Inspector) -> bool {
    inspector.file_tree.display.opened_by_browse_files()
}

pub(crate) fn request_tree(inspector: &mut Inspector, cx: &mut Context<Inspector>) {
    inspector.file_tree.display.request(cx);
}

pub(crate) fn request_tree_from_browse_files(
    inspector: &mut Inspector,
    cx: &mut Context<Inspector>,
) {
    inspector.file_tree.display.request_from_browse_files(cx);
}

pub(crate) fn forget_browse_open(inspector: &mut Inspector) {
    inspector.file_tree.display.forget_browse_open();
}

pub(crate) fn hide_tree(
    inspector: &mut Inspector,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let panel_focus = inspector.focus_handle.clone();
    inspector.file_tree.hide_tree(&panel_focus, window, cx);
}

/// Reveals `path` in the tree (expanding its ancestors and loading them),
/// scrolls to it, and selects it as the only focused entry.
/// Reveals `path` in the tree: expands its ancestors, loads them, scrolls
/// to it when it is shown, and notifies. The selection is left alone.
pub(super) fn reveal_path(inspector: &mut Inspector, path: &Path, cx: &mut Context<Inspector>) {
    let root = inspector.directory.clone();
    for directory in inspector.file_tree.reveal_in_tree(&root, path) {
        inspector.load_directory(directory, cx);
    }
    let reveal_rows = inspector.tree_rows();
    inspector
        .file_tree
        .display
        .finish_pending_reveal(&reveal_rows);
    cx.notify();
}

/// Reveals `path` in the tree and selects it as the only focused entry.
pub(super) fn reveal_and_select(
    inspector: &mut Inspector,
    path: &Path,
    cx: &mut Context<Inspector>,
) {
    reveal_path(inspector, path, cx);
    let selected_rows = inspector.tree_rows();
    inspector.file_tree.select_path(path, &selected_rows);
    cx.notify();
}
