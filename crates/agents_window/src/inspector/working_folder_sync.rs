use super::*;

impl Inspector {
    pub(crate) fn sync_working_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let directory = self
            .session
            .thread
            .read(cx)
            .working_directory()
            .to_path_buf();
        if directory == self.session.directory {
            return;
        }
        self.session.directory = directory.clone();
        let changes = self.folder.changes.clone();
        let deleted_files = self.files.tree.deleted_files.clone();
        self.folder.view.update(cx, |view, cx| {
            view.set_directory(directory.clone(), &changes, &deleted_files, window, cx);
        });
        self.reset_file_tree(directory, window, cx);
        self.check_deleted_files(window, cx);
        cx.notify();
    }

    fn reset_file_tree(&mut self, directory: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.files.tree.listings.clear();
        self.files.tree.listing_tasks.clear();
        self.files.tree.outdated_listings.clear();
        self.files.tree.expanded.clear();
        self.files.tree.tree_rows = None;
        self.files.tree.selection.focused = None;
        self.files.tree.selection.marked.clear();
        self.files.tree.deleted_files.clear();
        self.files.tree.unchecked_files.clear();
        self.files.tree.checked_files.clear();
        self.files.tree.deleted_files_check = Task::ready(());
        self.files.tree.ignored.clear();
        self.files.tree.ignored_task = None;
        self.files.tree.file_index = None;
        self.files.tree.filter_candidates = None;
        self.files.tree.pending_reveal = None;
        self.files.tree.filter_editor.update(cx, |editor, cx| {
            editor.set_text("", window, cx);
        });
        self.set_filter(String::new(), cx);
        self.load_directory(directory, cx);
        self.refresh_ignored(cx);
        if self.disk.is_watching() {
            self.set_on_screen(false, cx);
            self.set_on_screen(true, cx);
        }
    }
}
