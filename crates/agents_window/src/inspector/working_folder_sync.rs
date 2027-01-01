//! Following the session when its working folder moves.

use std::path::PathBuf;

use gpui::{Context, Window};

use super::Inspector;
use super::disk_sync::panel_of;

pub(crate) fn sync_working_folder_impl(
    this: &mut Inspector,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let directory = this.thread.read(cx).working_directory().to_path_buf();
    if directory == this.directory {
        return;
    }
    this.directory = directory.clone();
    this.disk_sync.set_directory(directory.clone());
    let changes = this.changes.clone();
    let deleted_files = this.file_tree.deleted.snapshot();
    let changes_view = this.disk_sync.changes_view.clone();
    changes_view.update(cx, |view, cx| {
        view.set_directory(directory.clone(), &changes, &deleted_files, window, cx);
    });
    reset_file_tree(this, directory, window, cx);
    this.file_tree.check_deleted_files(
        &this.changes.clone(),
        this.disk_sync.fs.clone(),
        this.disk_sync.changes_view.clone(),
        window,
        cx,
    );
    cx.notify();
}

fn reset_file_tree(
    this: &mut Inspector,
    directory: PathBuf,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    this.file_tree.listings.reset(directory.clone());
    this.file_tree.ignored.clear();
    this.file_tree.display.invalidate_rows();
    this.file_tree.selection.clear();
    this.file_tree.deleted.reset();
    this.file_tree.filter.invalidate_index();
    this.file_tree.display.clear_pending_reveal();
    this.file_tree.filter.editor.update(cx, |editor, cx| {
        editor.set_text("", window, cx);
    });
    let fs = this.disk_sync.fs.clone();
    let root = this.directory.clone();
    this.file_tree.set_filter(
        String::new(),
        this.file_tree.search_context_for(fs.clone(), root),
        cx,
    );
    this.file_tree.listings.load(fs.clone(), directory, cx);
    this.file_tree
        .ignored
        .refresh(fs, this.directory.clone(), cx);
    if this.disk_sync.is_watching() {
        set_on_screen(this, false, cx);
        set_on_screen(this, true, cx);
    }
}

fn set_on_screen(this: &mut Inspector, on_screen: bool, cx: &mut Context<Inspector>) {
    let mut panel = panel_of!(this);
    this.disk_sync.set_on_screen(&mut panel, on_screen, cx);
}
