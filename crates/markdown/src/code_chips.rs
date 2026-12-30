use gpui::{BorderStyle, Bounds, Edges, Hsla, Pixels, Window, point, px, quad, size};
use smallvec::SmallVec;
use ui::GLASS_RADIUS_XSMALL;

use crate::RenderedLine;

impl RenderedLine {
    /// Painted before the glyphs so the text renders on top of the chips
    pub(super) fn paint_code_chips(&self, window: &mut Window) {
        const CHIP_CORNER_RADIUS: Pixels = GLASS_RADIUS_XSMALL;

        for (chip_bounds, color) in &self.code_chip_bounds() {
            window.paint_quad(quad(
                *chip_bounds,
                CHIP_CORNER_RADIUS,
                *color,
                Edges::default(),
                Hsla::transparent_black(),
                BorderStyle::default(),
            ));
        }
    }

    pub(super) fn code_chip_bounds(&self) -> SmallVec<[(Bounds<Pixels>, Hsla); 2]> {
        let mut chip_bounds = SmallVec::new();
        if self.code_chips.is_empty() {
            return chip_bounds;
        }
        let wrapped_line_segments = self.wrapped_line_segments();
        if wrapped_line_segments.is_empty() {
            return chip_bounds;
        }

        for (rendered_range, color) in &self.code_chips {
            let horizontal_outset = if self.code_padding.iter().any(|padding| {
                padding.rendered.start == rendered_range.start
                    || padding.rendered.end == rendered_range.end
            }) {
                px(0.)
            } else {
                self.code_chip_outset
            };
            self.for_each_bounds_in_rendered_range(
                &wrapped_line_segments,
                rendered_range.clone(),
                |bounds, segment| {
                    let has_code = segment.clone().any(|index| {
                        !self
                            .code_padding
                            .iter()
                            .any(|padding| padding.rendered.contains(&index))
                    });
                    if !has_code {
                        return;
                    }
                    // Inset vertically so the chip hugs the glyphs like a badge
                    // instead of filling the whole line box
                    let vertical_inset = match self.code_chip_height {
                        Some(height) => ((bounds.size.height - height) * 0.5).max(px(0.)),
                        None => bounds.size.height * 0.1,
                    };
                    chip_bounds.push((
                        Bounds {
                            origin: point(
                                bounds.origin.x - horizontal_outset,
                                bounds.origin.y + vertical_inset,
                            ),
                            size: size(
                                bounds.size.width + horizontal_outset * 2.,
                                bounds.size.height - vertical_inset * 2.,
                            ),
                        },
                        *color,
                    ));
                },
            );
        }
        chip_bounds
    }
}
