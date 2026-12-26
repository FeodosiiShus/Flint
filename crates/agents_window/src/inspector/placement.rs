//! How wide the panel is drawn and what it has room for.

use super::*;

const UNPLACED_WIDTH_FRACTION: f32 = 0.44;

impl Inspector {
    pub(crate) fn request_tree(&mut self, cx: &mut Context<Self>) {
        self.tree_requested = true;
        cx.notify();
    }

    pub(crate) fn forget_tree_request(&mut self) {
        self.tree_requested = false;
    }

    /// Whether a panel of `width` shows the tree.
    pub(crate) fn shows_tree(&self, width: Pixels) -> bool {
        self.tree_requested || width >= px(TREE_VISIBLE_MIN_WIDTH)
    }

    pub(crate) fn place(
        &mut self,
        width: Pixels,
        covers_conversation: bool,
        expand_button: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let placed = (
            self.placed_width,
            self.covers_conversation,
            self.expand_button,
        );
        if placed == (Some(width), covers_conversation, expand_button) {
            return;
        }
        self.expand_button = expand_button;
        self.placed_width = Some(width);
        self.covers_conversation = covers_conversation;
        cx.notify();
    }

    pub(super) fn width(&self, window: &Window) -> Pixels {
        // A panel outside a session, which nothing places.
        self.placed_width.unwrap_or_else(|| {
            px(
                (window.viewport_size().width.as_f32() * UNPLACED_WIDTH_FRACTION)
                    .max(INSPECTOR_MIN_WIDTH),
            )
        })
    }
}
