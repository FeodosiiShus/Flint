//! The folder's tree and the actions on its files.

use super::*;

/// The files of the folder: its tree and what is done with them.
pub(super) struct FolderFiles {
    pub(super) tree: FileTree,
    pub(super) open_menu: Option<WeakEntity<ContextMenu>>,
    pub(super) actions: FileActions,
}

impl FolderFiles {
    pub(super) fn tree_menu(&mut self, menu: WeakEntity<ContextMenu>) {
        self.open_menu = Some(menu);
    }

    pub(super) fn new(tree: FileTree, actions: FileActions) -> Self {
        Self {
            tree,
            open_menu: None,
            actions,
        }
    }
}
