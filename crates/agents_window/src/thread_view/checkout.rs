use std::path::PathBuf;

use gpui::{App, Context, SharedString};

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
        self.composer_area.update(cx, |composer_area, cx| {
            composer_area.set_working_folder(working, cx);
        });
        if let Some(inspector) = &self.inspector {
            inspector.update(cx, |_, cx| cx.notify());
        }
    }

    pub(crate) fn inspector_folder(&mut self, cx: &App) -> (PathBuf, Option<Folder>) {
        let session_folder = self.thread.read(cx).directory.clone();
        let directory = self
            .composer_area
            .read(cx)
            .working_folder()
            .map_or_else(|| session_folder.clone(), |working| working.folder.clone());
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
