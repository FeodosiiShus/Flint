use super::*;

impl ComposerArea {
    pub(crate) fn set_working_folder(
        &mut self,
        working: Option<WorkingFolder>,
        cx: &mut Context<Self>,
    ) {
        self.working = working;
        cx.notify();
    }

    pub(crate) fn set_checkout(
        &mut self,
        branch: Option<SharedString>,
        is_linked_worktree: bool,
        cx: &mut Context<Self>,
    ) {
        self.branch = branch;
        self.is_linked_worktree = is_linked_worktree;
        cx.notify();
    }
}
