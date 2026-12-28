use gpui::{Context, SharedString};

use super::ThreadView;

impl ThreadView {
    pub fn is_linked_worktree(&self) -> bool {
        self.is_linked_worktree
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
