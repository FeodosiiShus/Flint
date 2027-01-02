//! How far reading an open file has got.

use super::*;

pub(super) struct FileLoading {
    is_loading: bool,
    is_outdated: bool,
    _load: Task<()>,
}

/// What the panel does after a load has looked at the file on disk.
pub(super) enum LoadNext {
    /// The tab is at another path now; this path starts again when the old load is outdated.
    Restart(Option<PathBuf>),
    /// The file went missing with this identity; the panel looks for it under another name.
    FindMoved(FileIdentity),
    /// The file is read now.
    Read,
}

impl FileLoading {
    pub(super) fn new() -> Self {
        Self {
            is_loading: false,
            is_outdated: false,
            _load: Task::ready(()),
        }
    }

    pub(super) fn is_loading(&self) -> bool {
        self.is_loading
    }

    pub(super) fn begin(&mut self) {
        self.is_loading = true;
        self.is_outdated = false;
    }

    /// Asks for the file to be read again: queues it behind a load under way, or says that one
    /// has to start now.
    pub(super) fn request_again(&mut self) -> bool {
        if self.is_loading {
            self.is_outdated = true;
            false
        } else {
            true
        }
    }

    /// The load ended; says whether it was asked to run again meanwhile.
    pub(super) fn finish(&mut self) -> bool {
        let outdated = self.is_outdated;
        self.is_loading = false;
        self.is_outdated = false;
        outdated
    }

    pub(super) fn keep_load(&mut self, task: Task<()>) {
        self._load = task;
    }
}

impl FileTab {
    pub(super) fn after_metadata(
        &mut self,
        requested: &Path,
        is_missing: bool,
        cx: &mut Context<Inspector>,
    ) -> LoadNext {
        if self.path != requested {
            let outdated = self.loading.finish();
            return LoadNext::Restart(outdated.then(|| self.path.clone()));
        }
        if is_missing && let Some(identity) = self.disk.take_identity() {
            return LoadNext::FindMoved(identity);
        }
        if self.disk.set_deleted(is_missing) {
            cx.notify();
        }
        LoadNext::Read
    }

    pub(super) fn finish_load(&mut self, identity: Option<FileIdentity>) -> Option<PathBuf> {
        self.disk.set_identity(identity);
        let outdated = self.loading.finish();
        outdated.then(|| self.path.clone())
    }
}
