use std::collections::BTreeSet;

use gpui::{FocusHandle, WeakEntity};
use ui::Color;

use crate::thread::mentions;
use crate::thread_view::ComposerArea;

use super::*;

mod deleted_files;
pub(super) mod folder_listings;
mod ignore;
mod keys;
mod render;
mod rows;
mod search;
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
pub(super) struct ChangeStats {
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
pub(super) struct TreeSelection {
    pub(super) focused: Option<PathBuf>,
    pub(super) marked: BTreeSet<PathBuf>,
}

impl TreeSelection {
    pub(super) fn clear(&mut self) {
        self.focused = None;
        self.marked.clear();
    }

    pub(super) fn next_plain_row(&self, rows: &[TreeRow], index: usize) -> Option<usize> {
        rows.get(index + 1)
            .filter(|row| !row.is_name_edit())
            .map(|_| index + 1)
    }

    pub(super) fn is_focused(&self, path: &Path) -> bool {
        self.focused.as_deref() == Some(path)
    }

    pub(super) fn is_marked(&self, path: &Path) -> bool {
        self.marked.contains(path)
    }

    pub(super) fn rename_focused(&mut self, from: &Path, to: &Path) {
        if self.focused.as_deref() == Some(from) {
            self.focused = Some(to.to_path_buf());
        }
    }

    pub(super) fn toggle_mark(&mut self, path: &Path) -> bool {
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

    pub(super) fn mark_range(&mut self, paths: &[PathBuf], target: &Path) {
        let Some(target_index) = paths.iter().position(|candidate| candidate == target) else {
            return;
        };
        let anchor = self
            .focused
            .as_ref()
            .and_then(|focused| paths.iter().position(|candidate| candidate == focused))
            .unwrap_or(target_index);
        let range = paths.get(anchor.min(target_index)..=anchor.max(target_index));
        for candidate in range.into_iter().flatten() {
            self.marked.insert(candidate.clone());
        }
    }
}

pub(super) struct FileTree {
    pub(super) change_stats: ChangeStats,
    pub(super) listings: FolderListings,
    pub(super) filter: TreeFilter,
    pub(super) composer: Option<WeakEntity<ComposerArea>>,
    pub(super) selection: TreeSelection,
    pub(super) deleted: DeletedFiles,
    pub(super) display: TreeDisplay,
    pub(super) settings: TreeSettings,
    pub(super) focus_handle: FocusHandle,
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
