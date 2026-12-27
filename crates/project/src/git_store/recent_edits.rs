use super::*;

impl Repository {
    /// The files that Flint's own checkout or stash writes lose nothing the user didn't ask for.
    pub(super) fn forget_recent_edits(&self, cx: &mut Context<Self>) {
        let Some(git_store) = self.git_store() else {
            return;
        };
        let buffers = git_store.read(cx).buffer_store.read(cx).buffers();
        for buffer in buffers.collect::<Vec<_>>() {
            buffer.update(cx, |buffer, _| buffer.forget_recent_edits());
        }
    }
}
