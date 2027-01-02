//! Following the session when its working folder moves.

use collections::HashSet;
use std::path::PathBuf;

use gpui::{Context, Window};

use super::Inspector;
use super::disk_sync::DiskSync;
use super::file_actions::NameEdit;
use super::file_tab::FileTab;
use super::{ChangedFile, FileTree};

pub(super) struct WorkingFolderArgs<'a> {
    pub(super) directory: &'a mut PathBuf,
    pub(super) tree: &'a mut FileTree,
    pub(super) changes: &'a [ChangedFile],
    pub(super) edits: Option<&'a NameEdit>,
    pub(super) tabs: &'a [FileTab],
    pub(super) deleted_files: HashSet<PathBuf>,
}

pub(super) fn sync_working_folder(
    sync: &mut DiskSync,
    args: WorkingFolderArgs<'_>,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) -> bool {
    let WorkingFolderArgs {
        directory,
        tree,
        changes,
        edits,
        tabs,
        deleted_files,
    } = args;
    let new_directory = sync.directory.clone();
    if *directory == new_directory {
        return false;
    }
    let watching = sync.is_watching();
    *directory = new_directory.clone();
    let changes_view = sync.changes_view.clone();
    changes_view.update(cx, |view, cx| {
        view.set_directory(new_directory.clone(), changes, &deleted_files, window, cx);
    });
    crate::inspector::file_tree::reset_directory(
        tree,
        sync.fs.clone(),
        new_directory.clone(),
        window,
        cx,
    );
    if watching {
        let folders = crate::inspector::file_tree::folders_to_watch(
            tree,
            crate::inspector::file_tree::WatchArgs {
                changes,
                edit: edits,
                tab_parents: crate::inspector::file_tree::tab_parents(tabs),
            },
        );
        sync.set_on_screen(folders, tabs, false, cx);
        let folders = crate::inspector::file_tree::folders_to_watch(
            tree,
            crate::inspector::file_tree::WatchArgs {
                changes,
                edit: edits,
                tab_parents: crate::inspector::file_tree::tab_parents(tabs),
            },
        );
        sync.set_on_screen(folders, tabs, true, cx);
    }
    tree.check_deleted_files(
        changes,
        sync.fs.clone(),
        sync.changes_view.clone(),
        window,
        cx,
    );
    cx.notify();
    true
}

pub(crate) fn sync_working_folder_of(
    this: &mut Inspector,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let directory = this.thread.read(cx).working_directory().to_path_buf();
    if directory == this.directory {
        return;
    }
    this.disk_sync.set_directory(directory.clone());
    let changes = this.changes.clone();
    let deleted_files = this.file_tree.deleted.snapshot();
    let args = WorkingFolderArgs {
        directory: &mut this.directory,
        tree: &mut this.file_tree,
        changes: &changes,
        edits: this.file_actions.edit(),
        tabs: &this.tabs,
        deleted_files,
    };
    let _ = sync_working_folder(&mut this.disk_sync, args, window, cx);
}

pub(crate) fn read_disk_again_of(
    this: &mut Inspector,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    this.disk_sync.read_disk_again(
        &mut this.tabs,
        &mut this.file_tree,
        &this.changes,
        window,
        cx,
    );
}

pub(crate) fn sync_panel_of(this: &mut Inspector, on_screen: bool, cx: &mut Context<Inspector>) {
    if !on_screen {
        crate::inspector::file_tab::pause_all_videos(&this.tabs, cx);
    }
    let folders = crate::inspector::file_tree::folders_to_watch(
        &mut this.file_tree,
        crate::inspector::file_tree::WatchArgs {
            changes: &this.changes,
            edit: this.file_actions.edit(),
            tab_parents: crate::inspector::file_tree::tab_parents(&this.tabs),
        },
    );
    this.disk_sync
        .set_on_screen(folders, &this.tabs, on_screen, cx);
}

pub(crate) fn pause_videos_of(this: &Inspector, cx: &mut gpui::App) {
    crate::inspector::file_tab::pause_all_videos(&this.tabs, cx);
}

pub(crate) fn tabs_of(this: &Inspector) -> &[FileTab] {
    &this.tabs
}
