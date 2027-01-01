//! What the agent changed in the folder, and the view that shows it.

use super::*;

/// The changes of the folder and the view of them.
pub(super) struct FolderChanges {
    pub(super) changes: Vec<ChangedFile>,
    pub(super) revision: u64,
    #[cfg(test)]
    pub(super) reads: usize,
    pub(super) view: Entity<ChangesView>,
}
