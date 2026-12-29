use super::*;

impl ChangesView {
    pub(crate) fn set_directory(
        &mut self,
        directory: PathBuf,
        changes: &[ChangedFile],
        deleted_files: &HashSet<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.directory == directory {
            return;
        }
        self.directory = directory;
        let old_files = std::mem::take(&mut self.files);
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| {
            for entry in &old_files {
                editor.remove_excerpts_for_path(entry.key.clone(), cx);
            }
        });
        self.wanted.clear();
        self.working = false;
        self._load_task = None;
        self.pending_reveal = None;
        self.is_cursor_placed = false;
        self.set_changes(changes, deleted_files, window, cx);
    }
}
