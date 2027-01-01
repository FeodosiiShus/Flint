use editor::actions::{MoveLeft, MoveRight};
use gpui::{ClickEvent, KeyContext, ScrollStrategy, actions};
use menu::{Confirm, SelectFirst, SelectLast, SelectNext, SelectPrevious};
use zed_actions::editor::{MoveDown, MoveUp};

use super::*;

actions!(
    agents_window,
    [
        CollapseAllEntries,
        CollapseSelectedEntry,
        CopyTreeEntries,
        CopyTreePath,
        CopyTreeRelativePath,
        DuplicateTreeEntries,
        ExpandSelectedEntry,
        OpenTreeEntry,
        RenameTreeEntries,
        TrashTreeEntries,
    ]
);

impl Inspector {
    pub(crate) fn request_tree(&mut self, cx: &mut Context<Self>) {
        self.files.tree.tree_requested = true;
        cx.notify();
    }

    pub(crate) fn request_tree_from_browse_files(&mut self, cx: &mut Context<Self>) {
        self.files.tree.tree_requested = true;
        self.files.tree.opened_by_browse_files = true;
        cx.notify();
    }

    pub(crate) fn forget_browse_open(&mut self) {
        self.files.tree.opened_by_browse_files = false;
    }

    pub(crate) fn opened_by_browse_files(&self) -> bool {
        self.files.tree.opened_by_browse_files
    }

    pub(crate) fn shows_tree(&self) -> bool {
        self.files.tree.tree_requested
    }

    pub(crate) fn forget_tree_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.files.tree.tree_requested = false;
        self.files.tree.selection.focused = None;
        self.files.tree.selection.marked.clear();
        self.files.tree.filter_editor.update(cx, |editor, cx| {
            editor.set_text("", window, cx);
        });
        self.keep_focus_of(&self.files.tree.filter_editor.focus_handle(cx), window, cx);
        self.keep_focus_of(&self.files.tree.focus_handle, window, cx);
        cx.notify();
    }

    pub(crate) fn find_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.request_tree(cx);
        self.files
            .tree
            .filter_editor
            .focus_handle(cx)
            .focus(window, cx);
    }

    pub(crate) fn tree_key_context(&self, window: &Window, cx: &App) -> KeyContext {
        let mut context = KeyContext::new_with_defaults();
        context.add("InspectorTree");
        let filter_focused = self
            .files
            .tree
            .filter_editor
            .focus_handle(cx)
            .is_focused(window);
        let searching = filter_focused
            && !self
                .files
                .tree
                .filter_editor
                .read(cx)
                .text(cx)
                .trim()
                .is_empty();
        if searching {
            context.add("InspectorTreeSearching");
        }
        if filter_focused {
            context.add("InspectorTreeFilterFocused");
        }
        if self.name_edit().is_some() {
            context.add("InspectorTreeEditing");
        }
        context
    }

    pub(crate) fn selected_paths(&self) -> Vec<PathBuf> {
        let marked = self
            .files
            .tree
            .selection
            .marked
            .iter()
            .filter(|path| self.selection_path_still_present(path))
            .cloned()
            .collect::<Vec<_>>();
        if !marked.is_empty() {
            marked
        } else {
            self.files
                .tree
                .selection
                .focused
                .iter()
                .filter(|path| self.selection_path_still_present(path))
                .cloned()
                .collect()
        }
    }

    fn selection_path_still_present(&self, path: &Path) -> bool {
        self.session.fs.path_exists(path)
            || self.files.tree.deleted_files.contains(path)
            || self
                .files
                .tree
                .deleted_files
                .iter()
                .any(|deleted| deleted.starts_with(path))
            || self.files.tree.unchecked_files.contains(path)
    }

    pub(crate) fn forget_selection_under(&mut self, roots: &[PathBuf]) {
        let under = |path: &Path| {
            roots
                .iter()
                .any(|root| path == root || path.starts_with(root))
        };
        let focused_gone = self
            .files
            .tree
            .selection
            .focused
            .as_deref()
            .is_some_and(|path| under(path));
        let stale_marked = self
            .files
            .tree
            .selection
            .marked
            .iter()
            .filter(|path| under(path))
            .cloned()
            .collect::<Vec<_>>();
        if focused_gone {
            self.files.tree.selection.focused = None;
        }
        for path in stale_marked {
            self.files.tree.selection.marked.remove(&path);
        }
    }

    pub(crate) fn drop_stale_selection(&mut self) {
        let focused_gone = self
            .files
            .tree
            .selection
            .focused
            .as_deref()
            .is_some_and(|path| !self.selection_path_still_present(path));
        let stale_marked = self
            .files
            .tree
            .selection
            .marked
            .iter()
            .filter(|path| !self.selection_path_still_present(path))
            .cloned()
            .collect::<Vec<_>>();
        if focused_gone {
            self.files.tree.selection.focused = None;
        }
        for path in stale_marked {
            self.files.tree.selection.marked.remove(&path);
        }
    }

    pub(crate) fn remove_paths_from_filter(&mut self, paths: &[PathBuf]) {
        let before = self.files.tree.filter_results.len();
        self.files.tree.filter_results.retain(|found| {
            !paths
                .iter()
                .any(|path| found.path.as_path() == path.as_path() || found.path.starts_with(path))
        });
        if self.files.tree.filter_results.len() != before {
            self.files.tree.tree_rows = None;
        }
    }

    pub(crate) fn select_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.files.tree.selection.focused = Some(path.to_path_buf());
        self.files.tree.selection.marked.clear();
        self.scroll_to_path(path);
        cx.notify();
    }

    fn scroll_to_path(&mut self, path: &Path) {
        let rows = self.tree_rows();
        if let Some(index) = rows
            .iter()
            .position(|row| row.path() == Some(path) && !row.is_name_edit())
        {
            self.files
                .tree
                .tree_scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
        }
    }

    pub(crate) fn reveal_in_tree(&mut self, path: &Path, cx: &mut Context<Self>) {
        for ancestor in path.ancestors().skip(1) {
            if ancestor == self.session.directory {
                break;
            }
            if !ancestor.starts_with(&self.session.directory) {
                break;
            }
            self.files.tree.expanded.insert(ancestor.to_path_buf());
            self.load_directory(ancestor.to_path_buf(), cx);
        }
        if self.files.tree.listings.contains_key(path) {
            self.files.tree.expanded.insert(path.to_path_buf());
        }
        self.files.tree.pending_reveal = Some(path.to_path_buf());
        self.files.tree.tree_rows = None;
        self.finish_pending_reveal(cx);
        cx.notify();
    }

    pub(crate) fn finish_pending_reveal(&mut self, _cx: &mut Context<Self>) {
        let Some(target) = self.files.tree.pending_reveal.clone() else {
            return;
        };
        let rows = self.tree_rows();
        if let Some(index) = rows
            .iter()
            .position(|row| row.path() == Some(target.as_path()))
        {
            self.files
                .tree
                .tree_scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
            self.files.tree.pending_reveal = None;
        }
    }

    pub(crate) fn reload_directory(&mut self, directory: &Path, cx: &mut Context<Self>) {
        self.files.tree.tree_rows = None;
        self.drop_stale_selection();
        self.invalidate_filter_index(cx);
        self.refresh_ignored(cx);
        self.load_directory(directory.to_path_buf(), cx);
        self.rerun_filter(cx);
        cx.notify();
    }

    pub(crate) fn collapse_all_folders(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.files.tree.expanded.clear();
        self.files.tree.tree_rows = None;
        self.sync_disk_watch(cx);
        cx.notify();
    }

    pub(crate) fn toggle_changed_only(&mut self, cx: &mut Context<Self>) {
        self.files.tree.changed_only = !self.files.tree.changed_only;
        self.files.tree.tree_rows = None;
        self.files.tree.selection.focused = None;
        self.files.tree.selection.marked.clear();
        cx.notify();
    }

    pub(crate) fn select_opened_file(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.open_tabs.file().map(Path::to_path_buf) else {
            return;
        };
        self.reveal_in_tree(&path, cx);
        self.select_path(&path, cx);
    }

    fn selectable_paths(&mut self) -> Vec<(usize, PathBuf)> {
        self.tree_rows()
            .iter()
            .enumerate()
            .filter(|(_, row)| !row.is_name_edit())
            .filter_map(|(index, row)| Some((index, row.path()?.to_path_buf())))
            .collect()
    }

    pub(crate) fn select_next_row(&mut self, cx: &mut Context<Self>) {
        self.select_row(
            |selected, count| selected.map_or(0, |selected| (selected + 1) % count),
            cx,
        );
    }

    pub(crate) fn select_previous_row(&mut self, cx: &mut Context<Self>) {
        self.select_row(
            |selected, count| match selected {
                Some(selected) if selected > 0 => selected - 1,
                Some(_) | None => count - 1,
            },
            cx,
        );
    }

    fn select_first_row(&mut self, cx: &mut Context<Self>) {
        self.select_row(|_, _| 0, cx);
    }

    fn select_last_row(&mut self, cx: &mut Context<Self>) {
        self.select_row(|_, count| count - 1, cx);
    }

    fn select_row(
        &mut self,
        choose: impl FnOnce(Option<usize>, usize) -> usize,
        cx: &mut Context<Self>,
    ) {
        let paths = self.selectable_paths();
        if paths.is_empty() {
            return;
        }
        let selected = paths
            .iter()
            .position(|(_, path)| Some(path) == self.files.tree.selection.focused.as_ref());
        if let Some((index, path)) = paths.get(choose(selected, paths.len())) {
            self.files.tree.selection.focused = Some(path.to_path_buf());
            self.files
                .tree
                .tree_scroll
                .scroll_to_item(*index, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    pub(crate) fn open_tree_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.name_edit().is_some() {
            return;
        }
        let Some(focused) = self.files.tree.selection.focused.clone() else {
            return;
        };
        let row = self
            .tree_rows()
            .iter()
            .find(|row| row.path() == Some(focused.as_path()) && !row.is_name_edit())
            .map(TreeRow::is_directory);
        match row {
            Some(true) => self.toggle_directory(focused, cx),
            Some(false) => self.open_file(focused, window, cx),
            None => {}
        }
    }

    fn parent_row_index(rows: &[TreeRow], index: usize, path: &Path) -> Option<usize> {
        rows[..index]
            .iter()
            .enumerate()
            .rev()
            .find_map(|(candidate, row)| match row {
                TreeRow::Directory {
                    path: directory, ..
                } if path.starts_with(directory) && directory.as_path() != path => Some(candidate),
                _ => None,
            })
    }

    fn focus_row(&mut self, rows: &[TreeRow], index: usize, cx: &mut Context<Self>) {
        let Some(path) = rows
            .get(index)
            .and_then(TreeRow::path)
            .map(Path::to_path_buf)
        else {
            return;
        };
        self.files.tree.selection.focused = Some(path);
        self.files
            .tree
            .tree_scroll
            .scroll_to_item(index, ScrollStrategy::Nearest);
        cx.notify();
    }

    pub(crate) fn collapse_selected_entry(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.name_edit().is_some() {
            return;
        }
        let Some(focused) = self.files.tree.selection.focused.clone() else {
            return;
        };
        let rows = self.tree_rows();
        let Some(index) = rows
            .iter()
            .position(|row| row.path() == Some(focused.as_path()) && !row.is_name_edit())
        else {
            return;
        };
        if rows[index].is_expanded_directory() {
            self.collapse_directory(&focused, cx);
        } else if let Some(parent) = Self::parent_row_index(&rows, index, &focused) {
            self.focus_row(&rows, parent, cx);
        }
    }

    fn collapse_directory(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.files.tree.expanded.remove(path);
        self.files.tree.selection.focused = Some(path.to_path_buf());
        self.files.tree.tree_rows = None;
        self.sync_disk_watch(cx);
        cx.notify();
    }

    pub(crate) fn expand_selected_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(focused) = self.focused_unless_editing() else {
            return;
        };
        let rows = self.tree_rows();
        let Some(index) = rows
            .iter()
            .position(|row| row.path() == Some(focused.as_path()) && !row.is_name_edit())
        else {
            return;
        };
        match &rows[index] {
            TreeRow::Directory {
                expanded: false, ..
            } => {
                self.expand_folder(focused, cx);
            }
            TreeRow::Directory { .. } => {
                if rows.get(index + 1).is_some_and(|row| !row.is_name_edit()) {
                    self.focus_row(&rows, index + 1, cx);
                }
            }
            TreeRow::File { .. } | TreeRow::Match { .. } => {
                self.open_file(focused, window, cx);
            }
            TreeRow::NameEdit { .. } | TreeRow::Message { .. } | TreeRow::Loading { .. } => {}
        }
    }

    fn focused_unless_editing(&self) -> Option<PathBuf> {
        if self.name_edit().is_some() {
            return None;
        }
        self.files.tree.selection.focused.clone()
    }

    fn expand_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.files.tree.expanded.insert(folder.clone());
        self.load_directory(folder, cx);
        self.files.tree.tree_rows = None;
        self.sync_disk_watch(cx);
        cx.notify();
    }

    pub(crate) fn rename_tree_entries(
        &mut self,
        _: &RenameTreeEntries,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.files.tree.selection.focused.clone() else {
            return;
        };
        self.rename_paths(vec![path], window, cx);
    }

    pub(crate) fn trash_tree_entries(
        &mut self,
        _: &TrashTreeEntries,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = self.selected_paths();
        if !paths.is_empty() {
            self.trash_paths(paths, window, cx);
        }
    }

    pub(crate) fn copy_tree_entries(
        &mut self,
        _: &CopyTreeEntries,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = self.selected_paths();
        if !paths.is_empty() {
            self.copy_paths(paths, cx);
        }
    }

    pub(crate) fn copy_tree_path(
        &mut self,
        _: &CopyTreePath,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = self.selected_paths();
        if !paths.is_empty() {
            self.copy_paths(paths, cx);
        }
    }

    pub(crate) fn copy_tree_relative_path(
        &mut self,
        _: &CopyTreeRelativePath,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = self.selected_paths();
        if !paths.is_empty() {
            self.copy_relative_paths(paths, cx);
        }
    }

    pub(crate) fn duplicate_tree_entries(
        &mut self,
        _: &DuplicateTreeEntries,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = self.selected_paths();
        if !paths.is_empty() {
            self.duplicate_paths(paths, window, cx);
        }
    }

    pub(crate) fn confirm_tree_entry(
        &mut self,
        _: &Confirm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tree_selection(window, cx);
    }

    pub(crate) fn open_tree_entry(
        &mut self,
        _: &OpenTreeEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tree_selection(window, cx);
    }

    pub(crate) fn select_next_action(
        &mut self,
        _: &SelectNext,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_next_row(cx);
    }

    pub(crate) fn select_previous_action(
        &mut self,
        _: &SelectPrevious,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_previous_row(cx);
    }

    pub(crate) fn select_first_action(
        &mut self,
        _: &SelectFirst,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_first_row(cx);
    }

    pub(crate) fn select_last_action(
        &mut self,
        _: &SelectLast,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_last_row(cx);
    }

    pub(crate) fn move_down_action(
        &mut self,
        _: &MoveDown,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_next_row(cx);
    }

    pub(crate) fn move_up_action(
        &mut self,
        _: &MoveUp,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_previous_row(cx);
    }

    pub(crate) fn collapse_selected_action(
        &mut self,
        _: &CollapseSelectedEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.collapse_selected_entry(window, cx);
    }

    pub(crate) fn expand_selected_action(
        &mut self,
        _: &ExpandSelectedEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.expand_selected_entry(window, cx);
    }

    pub(crate) fn collapse_all_action(
        &mut self,
        _: &CollapseAllEntries,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.collapse_all_folders(window, cx);
    }

    pub(crate) fn capture_move_left(
        &mut self,
        _: &MoveLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.name_edit().is_some() {
            return;
        }
        if self.search_field_has_text(window, cx) {
            return;
        }
        self.collapse_selected_entry(window, cx);
        cx.stop_propagation();
    }

    pub(crate) fn capture_move_right(
        &mut self,
        _: &MoveRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.name_edit().is_some() {
            return;
        }
        if self.search_field_has_text(window, cx) {
            return;
        }
        self.expand_selected_entry(window, cx);
        cx.stop_propagation();
    }

    fn search_field_has_text(&self, window: &Window, cx: &App) -> bool {
        self.files
            .tree
            .filter_editor
            .focus_handle(cx)
            .is_focused(window)
            && !self
                .files
                .tree
                .filter_editor
                .read(cx)
                .text(cx)
                .trim()
                .is_empty()
    }

    pub(crate) fn click_tree_row(
        &mut self,
        path: &Path,
        is_directory: bool,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.name_edit().is_some() {
            return;
        }
        if event.modifiers().shift {
            self.mark_tree_range(path);
            self.files.tree.selection.focused = Some(path.to_path_buf());
            window.focus(&self.files.tree.focus_handle, cx);
            cx.notify();
            return;
        }
        if event.modifiers().secondary() {
            let marked = self.toggle_tree_mark(path);
            self.files.tree.selection.focused = if marked {
                Some(path.to_path_buf())
            } else {
                None
            };
            window.focus(&self.files.tree.focus_handle, cx);
            cx.notify();
            return;
        }
        self.files.tree.selection.focused = Some(path.to_path_buf());
        self.files.tree.selection.marked.clear();
        window.focus(&self.files.tree.focus_handle, cx);
        if is_directory {
            self.toggle_directory(path.to_path_buf(), cx);
        } else {
            self.open_file(path.to_path_buf(), window, cx);
        }
        cx.notify();
    }

    fn toggle_tree_mark(&mut self, path: &Path) -> bool {
        let selection = &mut self.files.tree.selection;
        if selection.marked.is_empty() {
            selection.marked.extend(selection.focused.clone());
        }
        if selection.marked.remove(path) {
            false
        } else {
            selection.marked.insert(path.to_path_buf());
            true
        }
    }

    fn mark_tree_range(&mut self, path: &Path) {
        let rows = self.tree_rows();
        let paths = rows
            .iter()
            .filter(|row| !row.is_name_edit())
            .filter_map(|row| row.path().map(Path::to_path_buf))
            .collect::<Vec<_>>();
        let Some(target) = paths.iter().position(|candidate| candidate == path) else {
            return;
        };
        let anchor = self
            .files
            .tree
            .selection
            .focused
            .as_ref()
            .and_then(|focused| paths.iter().position(|candidate| candidate == focused))
            .unwrap_or(target);
        let start = anchor.min(target);
        let end = anchor.max(target);
        for candidate in &paths[start..=end] {
            self.files.tree.selection.marked.insert(candidate.clone());
        }
    }
}
