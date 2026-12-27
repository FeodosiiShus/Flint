//! What opens and closes the side panel, and where it goes.

use ui::IslandMetrics;

use super::review_panel::{PanelPlacement, chosen_share, panel_placement, preferred_width};
use super::*;

impl PanelPlacement {
    /// How wide the panel is in a view of `room`.
    pub(super) fn width(self, room: Pixels) -> Pixels {
        match self {
            PanelPlacement::Beside(width) => width,
            PanelPlacement::OverConversation => room,
        }
    }
}

impl ThreadView {
    /// Where the panel would go if the user had not expanded it.
    pub(super) fn fitted_placement(
        &self,
        room: Pixels,
        window: &Window,
        cx: &App,
    ) -> PanelPlacement {
        let viewport_width = window.viewport_size().width;
        panel_placement(
            room,
            preferred_width(room, viewport_width, chosen_share(cx)),
            IslandMetrics::current(cx).column_gap,
        )
    }

    pub(super) fn placement(&self, room: Pixels, window: &Window, cx: &App) -> PanelPlacement {
        if self.review_expanded && room > px(0.) {
            PanelPlacement::OverConversation
        } else {
            self.fitted_placement(room, window, cx)
        }
    }

    /// [`Self::shows_files`] in the view as it was drawn last.
    pub(crate) fn shows_files_now(&self, window: &Window, cx: &App) -> bool {
        self.shows_files(self.room.get(), window, cx)
    }

    /// Whether the side panel is open with the folder's files in it, in a view of `room`.
    pub(crate) fn shows_files(&self, room: Pixels, window: &Window, cx: &App) -> bool {
        let width = self.placement(room, window, cx).width(room);
        self.review_panel()
            .is_some_and(|inspector| inspector.read(cx).shows_tree(width))
    }

    /// Shows the side panel with the folder's files, or closes it when they are in it already.
    pub fn browse_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shows_files_now(window, cx) {
            self.toggle_review(&ToggleReview, window, cx);
        } else if let Some(inspector) = self.inspector(window, cx) {
            self.open_review(window, cx);
            inspector.update(cx, |inspector, cx| inspector.request_tree(cx));
        }
    }

    pub(super) fn open_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.review_open, true) {
            // Here and not on closing, so that the panel does not change while it goes.
            if let Some(inspector) = &self.inspector {
                inspector.update(cx, |inspector, _| inspector.forget_tree_request());
            }
            self.sync_panel_on_screen(cx);
            self.read_review_again(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn set_on_screen(&mut self, on_screen: bool, cx: &mut Context<Self>) {
        self.thread
            .update(cx, |thread, cx| thread.set_on_screen(on_screen, cx));
        self.sync_panel_on_screen(cx);
    }

    /// The panel follows the disk only while someone can see it.
    pub(super) fn sync_panel_on_screen(&self, cx: &mut Context<Self>) {
        if let Some(inspector) = &self.inspector {
            let on_screen = self.review_open && self.thread.read(cx).is_on_screen();
            inspector.update(cx, |inspector, cx| inspector.set_on_screen(on_screen, cx));
        }
    }
}

#[cfg(test)]
mod tests;
