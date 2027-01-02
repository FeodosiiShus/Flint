//! What was last read of an open file from disk.

use super::file_view::deleted_note;
use super::media::media_kind;
use super::*;

/// What was read last from disk: which file it was, and whether it is gone.
pub(super) struct DiskFile {
    identity: Option<FileIdentity>,
    is_deleted: bool,
}

/// What reading an open file has to do, from its state on disk and the file's change.
pub(super) enum FileLoadPlan {
    Media(FileKind),
    DeletedNote(String),
    Text { deleted: bool },
}

impl DiskFile {
    pub(super) fn new() -> Self {
        Self {
            identity: None,
            is_deleted: false,
        }
    }

    pub(super) fn identity(&self) -> Option<FileIdentity> {
        self.identity
    }

    pub(super) fn is_deleted(&self) -> bool {
        self.is_deleted
    }

    pub(super) fn is_same_file(&self, metadata: &fs::Metadata) -> bool {
        self.identity == Some(FileIdentity::of(metadata))
    }

    pub(super) fn set_identity(&mut self, identity: Option<FileIdentity>) {
        self.identity = identity;
    }

    pub(super) fn take_identity(&mut self) -> Option<FileIdentity> {
        self.identity.take()
    }

    /// Returns whether the state changed.
    pub(super) fn set_deleted(&mut self, is_deleted: bool) -> bool {
        if self.is_deleted == is_deleted {
            false
        } else {
            self.is_deleted = is_deleted;
            true
        }
    }

    pub(super) fn load_plan(&self, path: &Path, change: Option<&ChangedFile>) -> FileLoadPlan {
        let deleted_change = self.is_deleted && change.is_some();
        if deleted_change && let Some(note) = change.and_then(deleted_note) {
            return FileLoadPlan::DeletedNote(note);
        }
        if !deleted_change && let Some(kind) = media_kind(path) {
            return FileLoadPlan::Media(kind);
        }
        FileLoadPlan::Text {
            deleted: deleted_change,
        }
    }
}
