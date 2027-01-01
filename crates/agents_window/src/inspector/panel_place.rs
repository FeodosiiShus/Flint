//! Where the panel stands and how wide it is.

use super::*;

/// The place of the panel in the window.
pub(super) struct PanelPlace {
    pub(super) toolbar: PanelToolbar,
    placed_width: Option<Pixels>,
    pub(super) layout: PanelLayout,
    pub(super) outdated_scroll: ScrollHandle,
}

impl PanelPlace {
    pub(super) fn new(toolbar: PanelToolbar) -> Self {
        Self {
            toolbar,
            placed_width: None,
            layout: PanelLayout::Beside,
            outdated_scroll: ScrollHandle::new(),
        }
    }

    /// Places the panel; whether anything changed, for the caller to redraw.
    pub(super) fn place(&mut self, width: Pixels, layout: PanelLayout) -> bool {
        if self.placed_width == Some(width) && self.layout == layout {
            return false;
        }
        self.placed_width = Some(width);
        self.layout = layout;
        true
    }

    pub(super) fn width(&self, window: &Window) -> Pixels {
        self.placed_width
            .unwrap_or_else(|| panel_width(window.viewport_size().width))
    }

    #[cfg(test)]
    pub(super) fn set_width(&mut self, width: Pixels) {
        self.placed_width = Some(width);
    }
}
