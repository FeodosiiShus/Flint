use std::collections::BTreeSet;
use std::sync::Arc;

use fs::Fs;

use gpui::{FocusHandle, WeakEntity};
use ui::Color;

use crate::thread::mentions;
use crate::thread_view::Completes as _;
use crate::thread_view::ComposerArea;

use super::*;
use crate::inspector::file_actions::NameEdit;
use std::rc::Rc;

mod deleted_files;
pub(super) mod folder_listings;
mod ignore;
mod interactions;
mod keys;
mod render;
mod rows;
mod search;
pub(super) mod selection;
mod tree_display;
mod tree_filter;
mod tree_settings;
mod tree_width;

use deleted_files::DeletedFiles;
pub(super) use folder_listings::{
    FolderListings, LoadContext, VisibleArgs, VisibleChildren, expanded_folders,
};
use tree_display::TreeDisplay;
use tree_filter::TreeFilter;
use tree_settings::TreeSettings;

use ignore::IgnoredFiles;
use search::{FilterMatch, SearchContext};

#[cfg(test)]
pub(crate) use ignore::ignored_paths;
pub(crate) use rows::{
    Folder, Listing, MAX_WALK_ENTRIES, TreeRow, is_skipped_directory, read_metadata,
};
#[cfg(test)]
pub(crate) use rows::{TreeEntry, sort_entries, total_line_counts};
pub(crate) use tree_width::load_tree_width;
#[cfg(test)]
pub(crate) use tree_width::{TREE_WIDTH, TREE_WIDTH_KEY, TREE_WIDTH_SAVE_DELAY};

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
    pub(crate) ignored: IgnoredFiles,
}

impl FileTree {
    pub(super) fn new(
        directory: PathBuf,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> Self {
        load_tree_width(cx);
        let filter_editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Filter files\u{2026}", window, cx);
            editor
        });
        let subscription = cx.observe(&filter_editor, |this, editor, cx| {
            let query = editor.read(cx).text(cx);
            if query != this.file_tree.filter.query.as_str() {
                let context = this
                    .file_tree
                    .search_context_for(this.fs.clone(), this.directory.clone());
                this.file_tree.set_filter(query, context, cx);
            }
        });
        let mut file_tree = Self {
            change_stats: ChangeStats::default(),
            listings: FolderListings::new(directory),
            filter: TreeFilter::new(filter_editor, subscription),
            composer: None,
            selection: TreeSelection::default(),
            deleted: DeletedFiles::new(),
            display: TreeDisplay::new(),
            settings: TreeSettings::new(),
            focus_handle: cx.focus_handle(),
            ignored: IgnoredFiles::new(),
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

    pub(super) fn set_filter(
        &mut self,
        query: String,
        context: SearchContext,
        cx: &mut Context<Inspector>,
    ) {
        let empty = query.trim().is_empty();
        if empty {
            self.selection.clear();
        }
        self.display.invalidate_rows();
        self.filter.set_query(query, context, cx);
    }

    pub(super) fn invalidate_filter_index(&mut self, cx: &mut Context<Inspector>) {
        self.filter.invalidate_index();
        if let Some(composer) = self.composer.as_ref().and_then(|c| c.upgrade()) {
            composer.update(cx, |composer, _| {
                composer.completion_mut().clear_mention_index()
            });
        }
    }

    pub(super) fn rerun_filter(&mut self, context: SearchContext, cx: &mut Context<Inspector>) {
        if self.filter.rerun(context, cx) {
            self.display.invalidate_rows();
        }
    }

    pub(super) fn search_context_for(&self, fs: Arc<dyn Fs>, root: PathBuf) -> SearchContext {
        SearchContext {
            fs,
            root,
            composer: self.composer.clone(),
        }
    }

    pub(super) fn tree_width_now(&self, panel_width: Pixels, cx: &App) -> Pixels {
        tree_width::TreeWidth::at(panel_width, cx)
    }

    pub(super) fn set_tree_width(&mut self, width: Option<Pixels>, cx: &mut Context<Inspector>) {
        tree_width::TreeWidth::choose(width, cx);
    }

    pub(super) fn load_visible_children(
        &mut self,
        context: &LoadContext,
        directory: &Path,
        cx: &mut Context<Inspector>,
    ) {
        if !self.settings.auto_fold_dirs() {
            return;
        }
        let entries = match self.listings.listing(directory) {
            Some(Listing::Loaded(entries)) => entries.clone(),
            _ => return,
        };
        let root = self.listings.root.clone();
        for child in folder_listings::visible_children_to_load(
            &self.listings,
            VisibleChildren {
                directory,
                entries: &entries,
                args: VisibleArgs {
                    root: &root,
                    edit_directory: context.edit_directory.as_deref(),
                },
            },
        ) {
            self.listings.load(context.fs.clone(), child, cx);
        }
    }

    pub(super) fn check_deleted_files(
        &mut self,
        changes: &[ChangedFile],
        fs: Arc<dyn Fs>,
        changes_view: Entity<ChangesView>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let (had_deleted, tree_changed) =
            self.deleted
                .check_deleted(changes, fs, changes_view.clone(), window, cx);
        if tree_changed {
            self.display.invalidate_rows();
        }
        if had_deleted {
            let changes = changes.to_vec();
            let deleted_files = self.deleted.snapshot();
            changes_view.update(cx, |view, cx| {
                view.set_changes(&changes, &deleted_files, window, cx)
            });
        }
    }

    pub(super) fn tree_rows(
        &mut self,
        changes: &[ChangedFile],
        edit: Option<&NameEdit>,
    ) -> Rc<[TreeRow]> {
        if let Some(rows) = self.display.cached_rows() {
            return rows;
        }
        let mut rows = Vec::new();
        if self.filter.has_query() {
            self.filter.collect_rows(self, &mut rows);
        } else if self.settings.is_changed_only() {
            rows::collect_changed_only_rows(
                rows::ChangedOnlyArgs {
                    tree: self,
                    changes,
                    edit,
                },
                &mut rows,
            );
        } else {
            let context = rows::CollectContext {
                auto_fold: self.settings.auto_fold_dirs(),
                edit_directory: edit.map(|e| e.directory.clone()),
                edit_replaces: edit.and_then(|e| e.replaces.clone()),
            };
            let root = self.listings.root.clone();
            rows::collect_tree_rows(
                rows::CollectArgs {
                    tree: self,
                    directory: &root,
                    depth: 0,
                    context: Rc::new(context),
                },
                &mut rows,
            );
        }
        let rows = Rc::<[TreeRow]>::from(rows);
        self.display.store_rows(rows.clone());
        rows
    }

    pub(super) fn visible_chain_folders(
        &mut self,
        changes: &[ChangedFile],
        edit: Option<&NameEdit>,
    ) -> HashSet<PathBuf> {
        let rows = self.tree_rows(changes, edit);
        let root = self.listings.root.clone();
        let mut folders = HashSet::default();
        for row in rows.iter() {
            let TreeRow::Directory {
                path, display_name, ..
            } = row
            else {
                continue;
            };
            if !display_name.contains('/') {
                continue;
            }
            folders.insert(path.clone());
            for ancestor in path.ancestors().skip(1) {
                if ancestor == root.as_path() || !ancestor.starts_with(&root) {
                    break;
                }
                if self.listings.has_folder(ancestor) {
                    folders.insert(ancestor.to_path_buf());
                }
            }
        }
        folders
    }

    pub(super) fn show_folder(
        &mut self,
        folder: Folder,
        fs: Arc<dyn Fs>,
        cx: &mut Context<Inspector>,
    ) {
        let root = self.listings.root.clone();
        self.listings
            .insert_folder(root.clone(), Listing::Loaded(folder.0));
        self.display.invalidate_rows();
        let context = LoadContext {
            fs,
            edit_directory: None,
        };
        self.load_visible_children(&context, &root, cx);
    }

    pub(super) fn total_line_counts(&self, changes: &[ChangedFile]) -> Option<(usize, usize)> {
        rows::total_line_counts(changes)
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
            &self.filter.editor.focus_handle(cx),
            window,
            cx,
        );
        keep_focus_of(panel_focus, &self.focus_handle, window, cx);
        cx.notify();
    }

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
    inspector.file_tree.selection.drop_stale(&|path: &Path| {
        inspector
            .file_tree
            .deleted
            .still_present(inspector.fs.as_ref(), path)
    });
    inspector.file_tree.invalidate_filter_index(cx);
    inspector
        .file_tree
        .ignored
        .refresh(inspector.fs.clone(), inspector.directory.clone(), cx);
    inspector
        .file_tree
        .listings
        .load(inspector.fs.clone(), directory.to_path_buf(), cx);
    let context = inspector
        .file_tree
        .search_context_for(inspector.fs.clone(), inspector.directory.clone());
    inspector.file_tree.rerun_filter(context, cx);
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
        inspector
            .file_tree
            .listings
            .load(inspector.fs.clone(), directory, cx);
    }
    let reveal_rows = inspector.file_tree.tree_rows(
        &inspector.changes.clone(),
        inspector.name_edit().cloned().as_ref(),
    );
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
    let selected_rows = inspector.file_tree.tree_rows(
        &inspector.changes.clone(),
        inspector.name_edit().cloned().as_ref(),
    );
    inspector.file_tree.selection.select_only(path);
    inspector
        .file_tree
        .display
        .scroll_to_path(&selected_rows, path);
    cx.notify();
}

/// Gives the tree the composer's mention index.
pub(crate) fn share_composer(inspector: &mut Inspector, composer: WeakEntity<ComposerArea>) {
    inspector.file_tree.composer = Some(composer);
}

/// Shows a folder read elsewhere as the tree's root listing.
pub(crate) fn show_folder_for(
    inspector: &mut Inspector,
    folder: Folder,
    cx: &mut Context<Inspector>,
) {
    let fs = inspector.fs.clone();
    inspector.file_tree.show_folder(folder, fs, cx);
}
