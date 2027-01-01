//! What makes a panel belong to another window's commit dialog.

use super::*;

/// The state a panel carries only while another window's dialog owns it:
/// `None` for a plain editor panel. Its repository is the one it works in for
/// its whole life, instead of the project's active one; its layer and window
/// host its remote work; `work_pending` mirrors while a commit or push it
/// started still runs after the dialog closed.
pub(crate) struct DetachedPanel {
    pub(crate) repository: Entity<Repository>,
    pub(crate) remote_host: Option<(Entity<ModalLayer>, gpui::AnyWindowHandle)>,
    pub(crate) work_pending: bool,
}

impl DetachedPanel {
    pub(crate) fn new(repository: Entity<Repository>) -> Self {
        Self {
            repository,
            remote_host: None,
            work_pending: false,
        }
    }
}

impl GitPanel {
    pub(crate) fn detached_repository(&self) -> Option<&Entity<Repository>> {
        self.detached.as_ref().map(|detached| &detached.repository)
    }

    pub(crate) fn is_detached(&self) -> bool {
        self.detached.is_some()
    }

    pub(crate) fn detached_work_pending(&self) -> bool {
        self.detached
            .as_ref()
            .is_some_and(|detached| detached.work_pending)
    }

    pub(crate) fn set_detached_work_pending(&mut self, pending: bool) {
        if let Some(detached) = self.detached.as_mut() {
            detached.work_pending = pending;
        }
    }

    pub(crate) fn remote_host(&self) -> Option<&(Entity<ModalLayer>, gpui::AnyWindowHandle)> {
        self.detached
            .as_ref()
            .and_then(|detached| detached.remote_host.as_ref())
    }

    pub(crate) fn set_remote_host(
        &mut self,
        host: Option<(Entity<ModalLayer>, gpui::AnyWindowHandle)>,
    ) {
        if let Some(detached) = self.detached.as_mut() {
            detached.remote_host = host;
        }
    }
}
