use super::*;

impl ComposerArea {
    pub(crate) fn set_working_folder(
        &mut self,
        working: Option<WorkingFolder>,
        cx: &mut Context<Self>,
    ) {
        self.working = working;
        self.completion.reset_mentions();
        self.completion.suggestions = None;
        self.update_suggestions(cx);
        cx.notify();
    }

    pub(crate) fn working_folder(&self) -> Option<&WorkingFolder> {
        self.working.as_ref()
    }

    pub(crate) fn working_directory(&self, cx: &App) -> PathBuf {
        self.working_folder().map_or_else(
            || self.thread.read(cx).directory.clone(),
            |working| working.folder.clone(),
        )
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
