use super::*;

/// Work the panel runs in the background, and the request to open the commit
/// window once a repository's buffer has loaded. Only one remote operation runs
/// at a time, so this also holds that gate.
pub(crate) struct PendingWork {
    remote_operation: Option<RemoteOperationKind>,
    commit_task: Option<Task<()>>,
    /// A commit-and-push sequence launched from the dialog: set when the
    /// sequence starts (before its commit runs) and cleared only when the
    /// whole sequence — commit, then push — has finished or declined to
    /// push. Between the commit finishing and the push starting, neither
    /// `commit_task` nor `remote_operation` describes the work, so anything
    /// waiting for "no work running" must consult this marker too.
    commit_and_push: bool,
    pending_commit_modal: Option<(Entity<Repository>, ForceMode)>,
    serialization_task: Task<()>,
    remote_menu_handle: PopoverMenuHandle<ContextMenu>,
}

impl PendingWork {
    pub(crate) fn new() -> Self {
        Self {
            remote_operation: None,
            commit_task: None,
            commit_and_push: false,
            pending_commit_modal: None,
            serialization_task: Task::ready(()),
            remote_menu_handle: PopoverMenuHandle::default(),
        }
    }

    pub(crate) fn remote_operation(&self) -> Option<RemoteOperationKind> {
        self.remote_operation
    }

    pub(crate) fn start_remote_operation(&mut self, kind: RemoteOperationKind) -> bool {
        if self.remote_operation.is_some() {
            return false;
        }
        self.remote_operation = Some(kind);
        true
    }

    pub(crate) fn clear_remote_operation(&mut self) {
        self.remote_operation = None;
    }

    pub(crate) fn commit_running(&self) -> bool {
        self.commit_task.is_some()
    }

    pub(crate) fn set_commit_task(&mut self, task: Task<()>) {
        self.commit_task = Some(task);
    }

    pub(crate) fn clear_commit_task(&mut self) {
        self.commit_task = None;
    }

    pub(crate) fn start_commit_and_push(&mut self) {
        self.commit_and_push = true;
    }

    pub(crate) fn clear_commit_and_push(&mut self) {
        self.commit_and_push = false;
    }

    pub(crate) fn commit_and_push_running(&self) -> bool {
        self.commit_and_push
    }

    pub(crate) fn set_serialization_task(&mut self, task: Task<()>) {
        self.serialization_task = task;
    }

    pub(crate) fn has_pending_commit_modal(&self) -> bool {
        self.pending_commit_modal.is_some()
    }

    pub(crate) fn set_pending_commit_modal(
        &mut self,
        pending: Option<(Entity<Repository>, ForceMode)>,
    ) {
        self.pending_commit_modal = pending;
    }

    pub(crate) fn take_pending_commit_modal(&mut self) -> Option<(Entity<Repository>, ForceMode)> {
        self.pending_commit_modal.take()
    }

    pub(crate) fn remote_menu_handle(&self) -> PopoverMenuHandle<ContextMenu> {
        self.remote_menu_handle.clone()
    }
}
