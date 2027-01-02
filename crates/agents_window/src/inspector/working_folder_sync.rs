use std::sync::Arc;

use fs::Fs;
use gpui::AppContext;

use super::*;

impl FileTree {
    pub(super) fn reset_to_folder(
        &mut self,
        directory: PathBuf,
        fs: Arc<dyn Fs>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        self.listings.reset(directory.clone());
        self.ignored.clear();
        self.display.invalidate_rows();
        self.selection.clear();
        self.deleted.reset();
        self.filter.invalidate_index();
        self.display.clear_pending_reveal();
        self.filter.editor.update(cx, |editor, cx| {
            editor.set_text("", window, cx);
        });
        let context = self.search_context_for(fs.clone(), directory.clone());
        self.set_filter(String::new(), context, cx);
        self.listings.load(fs.clone(), directory.clone(), cx);
        self.ignored.refresh(fs, directory, cx);
    }
}

impl DiskSync {
    pub(crate) fn sync_working_folder(
        inspector: &Entity<Inspector>,
        window: &mut Window,
        cx: &mut impl AppContext,
    ) {
        inspector.update(cx, |inspector, cx| {
            let directory = inspector.thread.read(cx).working_directory().to_path_buf();
            let (disk_sync, _disk_refresh, mut parts) = disk_parts!(inspector);
            disk_sync.sync_to_working_folder(&mut parts, directory, window, cx);
        });
    }

    fn sync_to_working_folder(
        &mut self,
        parts: &mut DiskParts<'_>,
        directory: PathBuf,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        if directory == *parts.directory {
            return;
        }
        *parts.directory = directory.clone();
        let changes = parts.changed_files;
        let deleted_files = parts.file_tree.deleted.snapshot();
        parts.changes_view.update(cx, |view, cx| {
            view.set_directory(directory.clone(), changes, &deleted_files, window, cx);
        });
        parts
            .file_tree
            .reset_to_folder(directory, parts.fs.clone(), window, cx);
        if self.is_watching() {
            self.apply_on_screen(parts, false, cx);
            self.apply_on_screen(parts, true, cx);
        }
        parts.file_tree.check_deleted_files(
            changes,
            parts.fs.clone(),
            parts.changes_view.clone(),
            window,
            cx,
        );
        cx.notify();
    }
}
