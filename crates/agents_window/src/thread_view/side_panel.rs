//! What opens and closes the side panel, and where it goes.

use ui::{IslandMetrics, Tooltip};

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
    pub(super) fn placement(&self, room: Pixels, window: &Window, cx: &App) -> PanelPlacement {
        panel_placement(
            room,
            inspector::panel_width(window.viewport_size().width),
            IslandMetrics::current(cx).column_gap,
        )
    }

    /// Whether the side panel is open with the folder's files in it, in a view of `room`.
    pub(crate) fn shows_files(&self, room: Pixels, window: &Window, cx: &App) -> bool {
        let width = self.placement(room, window, cx).width(room);
        self.review_panel()
            .is_some_and(|inspector| inspector.read(cx).shows_tree(width))
    }

    /// Shows the side panel with the folder's files, or closes it when they are in it already.
    pub fn browse_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shows_files(self.room.get(), window, cx) {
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
            self.read_review_again(window, cx);
        }
        cx.notify();
    }
}

/// The header's button for [`ThreadView::browse_files`].
pub(crate) fn browse_files_button(
    view: Option<WeakEntity<ThreadView>>,
    files_shown: bool,
) -> impl IntoElement {
    div()
        .debug_selector(|| "browse-session-files".into())
        .child(
            IconButton::new("browse-session-files", IconName::FolderOpen)
                .icon_size(IconSize::Small)
                .toggle_state(files_shown)
                .tooltip(Tooltip::text("Browse Files"))
                .on_click(move |_, window, cx| {
                    let Some(view) = &view else { return };
                    view.update(cx, |view, cx| view.browse_files(window, cx))
                        .ok();
                }),
        )
}

#[cfg(test)]
mod resize_tests;
#[cfg(test)]
mod tests;
