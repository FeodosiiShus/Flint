use std::collections::BTreeSet;
use std::sync::{Arc, atomic::AtomicBool};

use gpui::{FocusHandle, Subscription, Task, UniformListScrollHandle, WeakEntity};
use settings::{SettingsStore, ShowIndentGuides};
use ui::Color;

use crate::thread_view::ComposerArea;

use crate::thread::mentions;

use super::*;

mod ignore;
mod keys;
mod render;
mod rows;
mod search;
mod size;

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
}

#[derive(Default)]
pub(super) struct TreeSelection {
    pub(super) focused: Option<PathBuf>,
    pub(super) marked: BTreeSet<PathBuf>,
}

pub(super) struct FileTree {
    pub(super) change_stats: ChangeStats,
    pub(super) listings: HashMap<PathBuf, Listing>,
    pub(super) listing_tasks: HashMap<PathBuf, Task<()>>,
    pub(super) outdated_listings: HashSet<PathBuf>,
    pub(super) expanded: HashSet<PathBuf>,
    pub(super) filter_editor: Entity<Editor>,
    pub(super) filter_query: String,
    pub(super) filter_results: Vec<FilterMatch>,
    pub(super) filter_candidates: Option<(
        Arc<mentions::FileIndex>,
        Arc<[fuzzy_nucleo::StringMatchCandidate]>,
    )>,
    pub(super) filter_searching: bool,
    pub(super) filter_task: Option<Task<()>>,
    pub(super) filter_outdated: bool,
    pub(super) filter_cancel: Arc<AtomicBool>,
    pub(super) file_index: Option<Arc<mentions::FileIndex>>,
    pub(super) composer: Option<WeakEntity<ComposerArea>>,
    pub(super) selection: TreeSelection,
    pub(super) deleted_files: HashSet<PathBuf>,
    pub(super) unchecked_files: HashSet<PathBuf>,
    pub(super) checked_files: HashSet<PathBuf>,
    pub(super) deleted_files_check: Task<()>,
    pub(super) tree_scroll: UniformListScrollHandle,
    pub(super) tree_requested: bool,
    pub(super) opened_by_browse_files: bool,
    pub(super) tree_rows: Option<Rc<[TreeRow]>>,
    pub(super) changed_only: bool,
    pub(super) auto_fold_dirs: bool,
    pub(super) auto_reveal_entries: bool,
    pub(super) show_indent_guides: bool,
    pub(super) ignored: HashSet<PathBuf>,
    pub(super) ignored_task: Option<Task<()>>,
    pub(super) pending_reveal: Option<PathBuf>,
    pub(super) focus_handle: FocusHandle,
    pub(super) _filter_subscription: Subscription,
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
            if query != this.files.tree.filter_query {
                this.set_filter(query, cx);
            }
        });
        let mut file_tree = Self {
            change_stats: ChangeStats::default(),
            listings: HashMap::default(),
            listing_tasks: HashMap::default(),
            outdated_listings: HashSet::default(),
            expanded: HashSet::default(),
            filter_editor,
            filter_query: String::new(),
            filter_results: Vec::new(),
            filter_candidates: None,
            filter_searching: false,
            filter_task: None,
            filter_outdated: false,
            filter_cancel: Arc::new(AtomicBool::new(false)),
            file_index: None,
            composer: None,
            selection: TreeSelection::default(),
            deleted_files: HashSet::default(),
            unchecked_files: HashSet::default(),
            checked_files: HashSet::default(),
            deleted_files_check: Task::ready(()),
            tree_scroll: UniformListScrollHandle::new(),
            tree_requested: false,
            opened_by_browse_files: false,
            tree_rows: None,
            changed_only: false,
            auto_fold_dirs: true,
            auto_reveal_entries: false,
            show_indent_guides: false,
            ignored: HashSet::default(),
            ignored_task: None,
            pending_reveal: None,
            focus_handle: cx.focus_handle(),
            _filter_subscription: subscription,
        };
        file_tree.sync_settings(cx);
        file_tree
    }

    pub(crate) fn sync_settings(&mut self, cx: &App) -> bool {
        let Some(store) = cx.try_global::<SettingsStore>() else {
            return false;
        };
        let project_panel = store.merged_settings().project_panel.as_ref();
        let auto_fold_dirs = project_panel
            .and_then(|panel| panel.auto_fold_dirs)
            .unwrap_or(true);
        let auto_reveal_entries = project_panel
            .and_then(|panel| panel.auto_reveal_entries)
            .unwrap_or(false);
        let show_indent_guides = project_panel
            .and_then(|panel| panel.indent_guides.as_ref())
            .and_then(|guides| guides.show)
            .is_some_and(|show| show == ShowIndentGuides::Always);
        let changed = self.auto_fold_dirs != auto_fold_dirs
            || self.auto_reveal_entries != auto_reveal_entries
            || self.show_indent_guides != show_indent_guides;
        self.auto_fold_dirs = auto_fold_dirs;
        self.auto_reveal_entries = auto_reveal_entries;
        self.show_indent_guides = show_indent_guides;
        changed
    }
}
