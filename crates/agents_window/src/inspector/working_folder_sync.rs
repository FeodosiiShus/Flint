use super::*;

impl Inspector {
    pub(crate) fn sync_working_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let directory = self.thread.read(cx).working_directory().to_path_buf();
        if directory == self.directory {
            return;
        }
        self.directory = directory.clone();
        let changes = self.changes.clone();
        let deleted_files = self.file_tree.deleted.snapshot();
        self.changes_view.update(cx, |view, cx| {
            view.set_directory(directory.clone(), &changes, &deleted_files, window, cx);
        });
        self.reset_file_tree(directory, window, cx);
        self.check_deleted_files(window, cx);
        cx.notify();
    }

    fn reset_file_tree(&mut self, directory: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.file_tree.listings.reset();
        self.file_tree.display.invalidate_rows();
        self.file_tree.selection.clear();
        self.file_tree.deleted.reset();
        self.file_tree.filter.invalidate_index();
        self.file_tree.display.clear_pending_reveal();
        self.file_tree.filter.editor().update(cx, |editor, cx| {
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
