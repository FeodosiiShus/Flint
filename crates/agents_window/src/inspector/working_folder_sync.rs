use super::*;

impl Inspector {
    pub(super) fn sync_working_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(composer) = self
            .file_tree
            .composer
            .as_ref()
            .and_then(|composer| composer.upgrade())
        else {
            return;
        };
        let working = composer
            .read(cx)
            .working_folder()
            .map(|working| working.folder.clone());
        let directory = working.unwrap_or_else(|| self.thread.read(cx).directory.clone());
        if directory == self.directory {
            return;
        }
        self.directory = directory.clone();
        let changes = self.changes.clone();
        let deleted_files = self.file_tree.deleted_files.clone();
        self.changes_view.update(cx, |view, cx| {
            view.set_directory(directory.clone(), &changes, &deleted_files, window, cx);
        });
        self.reset_file_tree(directory, window, cx);
        self.check_deleted_files(window, cx);
        cx.notify();
    }

    fn reset_file_tree(&mut self, directory: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.file_tree.listings.clear();
        self.file_tree.listing_tasks.clear();
        self.file_tree.outdated_listings.clear();
        self.file_tree.expanded.clear();
        self.file_tree.tree_rows = None;
        self.file_tree.selection.focused = None;
        self.file_tree.selection.marked.clear();
        self.file_tree.deleted_files.clear();
        self.file_tree.unchecked_files.clear();
        self.file_tree.checked_files.clear();
        self.file_tree.deleted_files_check = Task::ready(());
        self.file_tree.ignored.clear();
        self.file_tree.ignored_task = None;
        self.file_tree.file_index = None;
        self.file_tree.filter_candidates = None;
        self.file_tree.pending_reveal = None;
        self.file_tree.filter_editor.update(cx, |editor, cx| {
            editor.set_text("", window, cx);
        });
        self.set_filter(String::new(), cx);
        self.load_directory(directory, cx);
        self.refresh_ignored(cx);
        if self.disk_sync.is_watching() {
            self.set_on_screen(false, cx);
            self.set_on_screen(true, cx);
        }
    }
}
