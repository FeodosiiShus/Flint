use ui::prelude::*;

use super::BranchesPane;

impl BranchesPane {
    pub(crate) fn is_expanded(&self) -> bool {
        if self.squeezed {
            self.shown_while_squeezed
        } else {
            self.expanded
        }
    }

    /// Whether the narrow log keeps the tree closed.
    pub(crate) fn is_squeezed(&self) -> bool {
        self.squeezed && !self.shown_while_squeezed
    }

    /// Whether the user has the tree open over a narrow log.
    pub(crate) fn is_shown_while_squeezed(&self) -> bool {
        self.squeezed && self.shown_while_squeezed
    }

    pub(crate) fn set_squeezed(&mut self, squeezed: bool, cx: &mut Context<Self>) {
        if self.squeezed != squeezed {
            self.squeezed = squeezed;
            self.shown_while_squeezed = false;
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(in crate::git_log) fn hide_for_test(&mut self, cx: &mut Context<Self>) {
        self.hide_branches(cx);
    }
}
