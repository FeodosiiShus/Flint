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
        // Removing every old excerpt below orphans every shown note block:
        // forget their ids (an empty present set forgets all), so a note
        // whose path appears again goes through the row-and-text guard in
        // `sync_blocks` instead of looking already shown.
        self.forget_blocks_for_missing_paths(&HashSet::default(), window, cx);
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
