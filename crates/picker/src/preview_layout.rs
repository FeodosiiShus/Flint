use gpui::{Context, Window};
use util::ResultExt;

use crate::{Picker, PickerDelegate, Preview, persistence, preview, shape};

impl<D: PickerDelegate> Picker<D> {
    pub(crate) fn preview_layout(&self) -> Option<preview::Layout> {
        self.preview.as_ref().map(|p| p.layout)
    }

    pub(crate) fn is_auto_vertical(&self, window: &Window) -> bool {
        let right_default_width = self
            .default_shape_for_layout(preview::Layout::Right)
            .width
            .as_pixels(window)
            + self.surface_border() * 2.;
        !self.is_panel()
            && self.preview_layout() == Some(preview::Layout::Right)
            && self
                .size_bounds
                .would_clamp_width_if_horizontal(right_default_width, window)
    }

    /// To check whether we're rendering vertically instead of
    /// horizontally due to the auto override
    pub(crate) fn preview_layout_rendered(&self, window: &Window) -> Option<preview::Layout> {
        let would_clamp = matches!(
            self.preview,
            Some(Preview {
                layout: preview::Layout::Right,
                ..
            })
        ) && self.is_auto_vertical(window);
        if would_clamp {
            Some(preview::Layout::Below)
        } else {
            self.preview_layout()
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn results_width(&self, window: &Window) -> gpui::Pixels {
        let layout = self.preview_layout_rendered(window);
        self.shape_for_rendered_layout(layout)
            .width(layout, &self.size_bounds, window)
    }

    pub(crate) fn toggle_preview(
        &mut self,
        _: &crate::TogglePreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_preview_visible(window, cx);
    }

    pub(crate) fn toggle_preview_visible(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = match self.preview_layout() {
            Some(preview::Layout::Hidden) | None => preview::Layout::Right,
            Some(_) => preview::Layout::Hidden,
        };
        self.set_preview_layout(next, window, cx);
    }

    pub(crate) fn set_preview_layout(
        &mut self,
        layout: preview::Layout,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_panel() {
            let layout = match layout {
                preview::Layout::Hidden => preview::Layout::Hidden,
                preview::Layout::Below | preview::Layout::Right => {
                    self.panel_preview_position.layout()
                }
            };
            if let Some(preview) = &mut self.preview {
                preview.layout = layout;
            }
            self.delegate
                .preview_layout_changed(matches!(layout, preview::Layout::Right));
            cx.notify();
            return;
        }
        persistence::store_last_layout(D::name(), self.preview.as_ref().map(|_| layout), cx);

        let Some(preview) = &mut self.preview else {
            return;
        };
        preview.layout = layout;
        // Restore the size the user last left this layout at, or fall back to the
        // layout's default (simple when hidden, larger when a preview is shown).
        self.shape = persistence::try_load_shape(D::name(), layout, cx)
            .log_err()
            .flatten()
            .unwrap_or_else(|| {
                shape::Shape::HorizontallyCentered(self.default_shape_for_layout(layout))
            });
        self.delegate
            .preview_layout_changed(matches!(layout, preview::Layout::Right));
        cx.notify();
    }
}
