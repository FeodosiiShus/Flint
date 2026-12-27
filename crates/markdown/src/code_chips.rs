use gpui::{BorderStyle, Bounds, Edges, Hsla, Pixels, Window, point, px, quad, size};
use ui::GLASS_RADIUS_XSMALL;

use crate::RenderedLine;

impl RenderedLine {
    /// Painted before the glyphs so the text renders on top of the chips
    pub(super) fn paint_code_chips(&self, window: &mut Window) {
        const CHIP_CORNER_RADIUS: Pixels = GLASS_RADIUS_XSMALL;

        if self.code_chips.is_empty() {
            return;
        }
        let wrapped_line_segments = self.wrapped_line_segments();
        if wrapped_line_segments.is_empty() {
            return;
        }

        for (rendered_range, color) in &self.code_chips {
            self.for_each_bounds_in_rendered_range(
                &wrapped_line_segments,
                rendered_range.clone(),
                |bounds| {
                    let horizontal_outset = self.code_chip_outset;
                    // Inset vertically so the chip hugs the glyphs like a badge
                    // instead of filling the whole line box
                    let vertical_inset = match self.code_chip_height {
                        Some(height) => ((bounds.size.height - height) * 0.5).max(px(0.)),
                        None => bounds.size.height * 0.1,
                    };
                    let chip_bounds = Bounds {
                        origin: point(
                            bounds.origin.x - horizontal_outset,
                            bounds.origin.y + vertical_inset,
                        ),
                        size: size(
                            bounds.size.width + horizontal_outset * 2.,
                            bounds.size.height - vertical_inset * 2.,
                        ),
                    };
                    window.paint_quad(quad(
                        chip_bounds,
                        CHIP_CORNER_RADIUS,
                        *color,
                        Edges::default(),
                        Hsla::transparent_black(),
                        BorderStyle::default(),
                    ));
                },
            );
        }
    }
}
