//! Small public helpers for restoring a saved split tree of the editor area
//! (used by branch workspaces in `git_ui`). The tree itself is rebuilt from
//! live panes; these helpers expose the center group and mint panes without
//! reaching into `Workspace` internals from outside the crate.

use gpui::{App, Context, Entity, Window};
use util::ResultExt as _;

use crate::{Member, Pane, PaneGroup, Workspace};

impl Workspace {
    /// The editor area's split tree, in reading order. Panes that are not in
    /// the center group (tool windows) are not part of it.
    pub fn center_tree(&self) -> &Member {
        &self.center.root
    }

    /// The panes of the editor area, in reading order.
    pub fn center_panes(&self) -> Vec<Entity<Pane>> {
        self.center.panes().into_iter().cloned().collect()
    }

    /// Replaces the editor area's split tree with `root`, as a restore of a
    /// saved workspace does.
    pub fn set_center_tree(&mut self, root: Member, cx: &mut App) {
        self.center = PaneGroup::with_root(root);
        self.center.set_is_center(true);
        self.center.mark_positions(cx);
    }

    /// Mints an empty pane for a restored split tree. It is not part of the
    /// tree until the caller installs it with [`Self::set_center_tree`], and
    /// it keeps its place even when empty until then.
    pub fn add_pane_for_restore(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Pane> {
        let pane = self.add_pane(window, cx);
        pane.update(cx, |pane, cx| pane.set_close_pane_if_empty(false, cx));
        pane
    }

    /// Lets a pane created for a restore close itself again when it empties,
    /// as a normal pane does.
    pub fn finish_restored_pane(&mut self, pane: &Entity<Pane>, cx: &mut Context<Self>) {
        pane.update(cx, |pane, cx| pane.set_close_pane_if_empty(true, cx));
    }

    /// Drops `pane` from the workspace's pane list. Used for panes of a
    /// replaced center tree that the new tree does not contain: their items
    /// have been moved out already.
    pub fn forget_restored_pane(&mut self, pane: &Entity<Pane>) {
        self.panes.retain(|candidate| candidate != pane);
        if self.active_pane == *pane
            && let Some(fallback) = self.panes.last().cloned()
        {
            self.active_pane = fallback;
        }
        if self.last_active_center_pane == Some(pane.downgrade()) {
            self.last_active_center_pane = None;
        }
    }

    /// Takes an empty side out of the editor area's split tree.
    pub fn remove_restored_pane(&mut self, pane: &Entity<Pane>, cx: &mut Context<Self>) {
        self.center.remove(pane, cx).log_err();
        self.forget_restored_pane(pane);
        cx.notify();
    }

    /// Makes `pane` the active pane and focuses the workspace, as a restore
    /// does.
    pub fn activate_restored_pane(
        &mut self,
        pane: &Entity<Pane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_active_pane(pane, window, cx);
        cx.focus_self(window);
    }
}
