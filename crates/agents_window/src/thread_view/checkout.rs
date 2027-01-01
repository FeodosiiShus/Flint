use std::path::PathBuf;

use gpui::{App, AppContext as _, Context, SharedString};

use super::ThreadView;
use crate::{inspector::Folder, thread::working_folder::WorkingFolder};

impl ThreadView {
    pub fn is_linked_worktree(&self) -> bool {
        self.is_linked_worktree
    }

    pub(crate) fn set_working_folder(
        &mut self,
        working: Option<WorkingFolder>,
        cx: &mut Context<Self>,
    ) {
        let folder = working.as_ref().map(|working| working.folder.clone());
        self.thread
            .update(cx, |thread, cx| thread.set_working_folder(folder, cx));
        self.composer_area.update(cx, |composer_area, cx| {
            composer_area.set_working_folder(working, cx);
        });
        self.timeline.update(cx, |_, cx| cx.notify());
        self.sync_inspector(cx);
    }

    fn sync_inspector(&self, cx: &mut Context<Self>) {
        let Some(inspector) = self.inspector.clone() else {
            return;
        };
        let synced = cx
            .with_window(cx.entity_id(), |window, cx| {
                inspector.update(cx, |inspector, cx| {
                    crate::inspector::working_folder_sync::sync_working_folder_impl(
                        inspector, window, cx,
                    );
                });
            })
            .is_some();
        if synced {
            return;
        }
        let view = cx.weak_entity();
        cx.defer(move |cx| {
            view.update(cx, |view, cx| {
                let Some(inspector) = view.inspector.clone() else {
                    return;
                };
                cx.with_window(cx.entity_id(), |window, cx| {
                    inspector.update(cx, |inspector, cx| {
                        crate::inspector::working_folder_sync::sync_working_folder_impl(
                            inspector, window, cx,
                        );
                    });
                });
            })
            .ok();
        });
    }

    pub(crate) fn open_project(&self, cx: &App) -> PathBuf {
        let session_folder = self.thread.read(cx).directory.clone();
        self.composer_area
            .read(cx)
            .working_folder()
            .map_or_else(|| session_folder, |working| working.folder.clone())
    }

    pub(crate) fn inspector_folder(&mut self, cx: &App) -> (PathBuf, Option<Folder>) {
        let thread = self.thread.read(cx);
        let session_folder = thread.directory.clone();
        let directory = thread.working_directory().to_path_buf();
        let folder = if directory == session_folder {
            self.folder.take()
        } else {
            None
        };
        (directory, folder)
    }

    pub(crate) fn set_checkout(
        &mut self,
        branch: Option<SharedString>,
        is_linked_worktree: bool,
        cx: &mut Context<Self>,
    ) {
        self.is_linked_worktree = is_linked_worktree;
        self.composer_area.update(cx, |composer_area, cx| {
            composer_area.set_checkout(branch, is_linked_worktree, cx);
        });
    }
}
