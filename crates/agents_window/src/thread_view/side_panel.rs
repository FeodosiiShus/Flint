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
            IslandMetrics::current(cx).gap,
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
    pub(crate) fn shows_files_now(&self, cx: &App) -> bool {
        self.shows_files(cx)
    }

    pub(crate) fn shows_files(&self, cx: &App) -> bool {
        self.review_panel()
            .is_some_and(|inspector| crate::inspector::file_tree::tree_shown(inspector.read(cx)))
    }

    pub fn browse_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(inspector) = self.inspector(window, cx) else {
            return;
        };
        if !self.review_open {
            self.open_review(window, cx);
            inspector.update(cx, |inspector, cx| {
                crate::inspector::file_tree::request_tree_from_browse_files(inspector, cx)
            });
        } else {
            let (shows_tree, opened_by_browse_files) = {
                let inspector = inspector.read(cx);
                (
                    crate::inspector::file_tree::tree_shown(inspector),
                    crate::inspector::file_tree::tree_opened_by_browse_files(inspector),
                )
            };
            if shows_tree {
                if opened_by_browse_files {
                    self.toggle_review(&ToggleReview, window, cx);
                } else {
                    inspector.update(cx, |inspector, cx| {
                        crate::inspector::file_tree::hide_tree(inspector, window, cx)
                    });
                }
            } else {
                inspector.update(cx, |inspector, cx| {
                    crate::inspector::file_tree::request_tree(inspector, cx)
                });
            }
        }
        cx.notify();
    }

    pub(super) fn open_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.review_open, true) {
            // Here and not on closing, so that the panel does not change while it goes.
            if let Some(inspector) = &self.inspector {
                inspector.update(cx, |inspector, cx| {
                    if crate::inspector::file_tree::tree_opened_by_browse_files(inspector) {
                        crate::inspector::file_tree::hide_tree(inspector, window, cx);
                        crate::inspector::file_tree::forget_browse_open(inspector);
                    }
                });
            }
            self.sync_panel_on_screen(cx);
            self.read_review_again(window, cx);
        } else if let Some(inspector) = &self.inspector {
            inspector.update(cx, |inspector, _| {
                crate::inspector::file_tree::forget_browse_open(inspector)
            });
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
            inspector.update(cx, |inspector, cx| {
                if !on_screen {
                    crate::inspector::file_tab::inspector_pause_all(inspector, cx);
                }
                crate::inspector::disk_sync::set_on_screen_of(inspector, on_screen, cx);
            });
        }
    }
}

#[cfg(test)]
mod tests;
