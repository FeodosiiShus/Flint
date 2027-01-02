use super::LineWithInvisibles;
use crate::CursorShape;
use gpui::{Bounds, Hsla, Pixels, Window, point, px};
use std::cmp::Ordering;

pub(super) fn cursor_shape_supports_cursor_animation(shape: CursorShape) -> bool {
    matches!(shape, CursorShape::Bar | CursorShape::Block)
}

impl LineWithInvisibles {
    /// The painted edges of a same-row selection `[start, end)` on this line:
    /// the minimum and maximum glyph-slot edges of the covered characters.
    ///
    /// Glyphs are stored in visual order, so boundary x positions alone are
    /// ambiguous at run junctions; the covered slots are not.
    pub(crate) fn covered_x_interval(
        &self,
        start: usize,
        end: usize,
    ) -> Option<(gpui::Pixels, gpui::Pixels)> {
        if start >= end {
            return None;
        }
        let mut left: Option<gpui::Pixels> = None;
        let mut right: Option<gpui::Pixels> = None;
        let mut fragment_start_x = Pixels::ZERO;
        let mut fragment_start_index = 0usize;
        for fragment in &self.fragments {
            match fragment {
                super::LineFragment::Text(shaped_line) => {
                    let fragment_end_index = fragment_start_index + shaped_line.len();
                    let range_start = start.max(fragment_start_index);
                    let range_end = end.min(fragment_end_index);
                    if range_start < range_end {
                        let local_start = range_start - fragment_start_index;
                        let local_end = range_end - fragment_start_index;
                        if let Some((local_left, local_right)) =
                            shaped_line.covered_x_interval(local_start, local_end)
                        {
                            let covered_left = fragment_start_x + local_left;
                            let covered_right = fragment_start_x + local_right;
                            left =
                                Some(left.map_or(covered_left, |current: Pixels| {
                                    current.min(covered_left)
                                }));
                            right = Some(right.map_or(covered_right, |current: Pixels| {
                                current.max(covered_right)
                            }));
                        }
                    }
                    fragment_start_x += shaped_line.width();
                    fragment_start_index = fragment_end_index;
                }
                super::LineFragment::Element { len, size, .. } => {
                    let fragment_end_index = fragment_start_index + len;
                    if start < fragment_end_index && end > fragment_start_index {
                        left = Some(left.map_or(fragment_start_x, |current: Pixels| {
                            current.min(fragment_start_x)
                        }));
                        let element_right = fragment_start_x + size.width;
                        right =
                            Some(right.map_or(element_right, |current: Pixels| {
                                current.max(element_right)
                            }));
                    }
                    fragment_start_x += size.width;
                    fragment_start_index = fragment_end_index;
                }
                super::LineFragment::InlayHint(hint) => {
                    let hint_len = hint.pill.len();
                    let fragment_end_index = fragment_start_index + hint_len;
                    if start < fragment_end_index && end > fragment_start_index {
                        left = Some(left.map_or(fragment_start_x, |current: Pixels| {
                            current.min(fragment_start_x)
                        }));
                        let hint_right = fragment_start_x + hint.pill.width();
                        right = Some(
                            right.map_or(hint_right, |current: Pixels| current.max(hint_right)),
                        );
                    }
                    fragment_start_x += hint.pill.width();
                    fragment_start_index = fragment_end_index;
                }
            }
        }
        match (left, right) {
            (Some(left), Some(right)) => Some((left, right)),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub struct HighlightedRange {
    pub start_y: Pixels,
    pub line_height: Pixels,
    pub lines: Vec<HighlightedRangeLine>,
    pub color: Hsla,
    pub corner_radius: Pixels,
}

#[derive(Debug)]
pub struct HighlightedRangeLine {
    pub start_x: Pixels,
    pub end_x: Pixels,
}

impl HighlightedRange {
    pub fn paint(&self, fill: bool, bounds: Bounds<Pixels>, window: &mut Window) {
        let reversed = self
            .lines
            .first()
            .is_some_and(|line| self.lines.len() == 1 && line.start_x > line.end_x);
        if reversed {
            let Some(line) = self.lines.first() else {
                return;
            };
            let flipped = HighlightedRange {
                start_y: self.start_y,
                line_height: self.line_height,
                lines: vec![HighlightedRangeLine {
                    start_x: line.end_x,
                    end_x: line.start_x,
                }],
                color: self.color,
                corner_radius: self.corner_radius,
            };
            flipped.paint_lines(self.start_y, &flipped.lines, fill, bounds, window);
            return;
        }
        if self.lines.len() >= 2
            && self.lines.first().is_some_and(|first| {
                self.lines
                    .get(1)
                    .is_some_and(|second| first.start_x > second.end_x)
            })
        {
            match self.lines.split_at_checked(1) {
                Some((first, rest)) => {
                    self.paint_lines(self.start_y, first, fill, bounds, window);
                    self.paint_lines(self.start_y + self.line_height, rest, fill, bounds, window);
                }
                None => self.paint_lines(self.start_y, &self.lines, fill, bounds, window),
            }
        } else {
            self.paint_lines(self.start_y, &self.lines, fill, bounds, window);
        }
    }

    fn paint_lines(
        &self,
        start_y: Pixels,
        lines: &[HighlightedRangeLine],
        fill: bool,
        _bounds: Bounds<Pixels>,
        window: &mut Window,
    ) {
        if lines.is_empty() {
            return;
        }

        let (Some(first_line), Some(last_line)) = (lines.first(), lines.last()) else {
            return;
        };

        let first_top_left = point(first_line.start_x, start_y);
        let first_top_right = point(first_line.end_x, start_y);

        let curve_height = point(Pixels::ZERO, self.corner_radius);
        let curve_width = |start_x: Pixels, end_x: Pixels| {
            let max = (end_x - start_x) / 2.;
            let width = if max < self.corner_radius {
                max
            } else {
                self.corner_radius
            };

            point(width, Pixels::ZERO)
        };

        let top_curve_width = curve_width(first_line.start_x, first_line.end_x);
        let mut builder = if fill {
            gpui::PathBuilder::fill()
        } else {
            gpui::PathBuilder::stroke(px(1.))
        };
        builder.move_to(first_top_right - top_curve_width);
        builder.curve_to(first_top_right + curve_height, first_top_right);

        let mut iter = lines.iter().enumerate().peekable();
        while let Some((ix, line)) = iter.next() {
            let bottom_right = point(line.end_x, start_y + (ix + 1) as f32 * self.line_height);

            if let Some((_, next_line)) = iter.peek() {
                let next_top_right = point(next_line.end_x, bottom_right.y);

                match next_top_right
                    .x
                    .partial_cmp(&bottom_right.x)
                    .unwrap_or(Ordering::Equal)
                {
                    Ordering::Equal => {
                        builder.line_to(bottom_right);
                    }
                    Ordering::Less => {
                        let curve_width = curve_width(next_top_right.x, bottom_right.x);
                        builder.line_to(bottom_right - curve_height);
                        if self.corner_radius > Pixels::ZERO {
                            builder.curve_to(bottom_right - curve_width, bottom_right);
                        }
                        builder.line_to(next_top_right + curve_width);
                        if self.corner_radius > Pixels::ZERO {
                            builder.curve_to(next_top_right + curve_height, next_top_right);
                        }
                    }
                    Ordering::Greater => {
                        let curve_width = curve_width(bottom_right.x, next_top_right.x);
                        builder.line_to(bottom_right - curve_height);
                        if self.corner_radius > Pixels::ZERO {
                            builder.curve_to(bottom_right + curve_width, bottom_right);
                        }
                        builder.line_to(next_top_right - curve_width);
                        if self.corner_radius > Pixels::ZERO {
                            builder.curve_to(next_top_right + curve_height, next_top_right);
                        }
                    }
                }
            } else {
                let curve_width = curve_width(line.start_x, line.end_x);
                builder.line_to(bottom_right - curve_height);
                if self.corner_radius > Pixels::ZERO {
                    builder.curve_to(bottom_right - curve_width, bottom_right);
                }

                let bottom_left = point(line.start_x, bottom_right.y);
                builder.line_to(bottom_left + curve_width);
                if self.corner_radius > Pixels::ZERO {
                    builder.curve_to(bottom_left - curve_height, bottom_left);
                }
            }
        }

        if first_line.start_x > last_line.start_x {
            let curve_width = curve_width(last_line.start_x, first_line.start_x);
            let second_top_left = point(last_line.start_x, start_y + self.line_height);
            builder.line_to(second_top_left + curve_height);
            if self.corner_radius > Pixels::ZERO {
                builder.curve_to(second_top_left + curve_width, second_top_left);
            }
            let first_bottom_left = point(first_line.start_x, second_top_left.y);
            builder.line_to(first_bottom_left - curve_width);
            if self.corner_radius > Pixels::ZERO {
                builder.curve_to(first_bottom_left - curve_height, first_bottom_left);
            }
        }

        builder.line_to(first_top_left + curve_height);
        if self.corner_radius > Pixels::ZERO {
            builder.curve_to(first_top_left + top_curve_width, first_top_left);
        }
        builder.line_to(first_top_right - top_curve_width);

        if let Ok(path) = builder.build() {
            window.paint_path(path, self.color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_animation_supports_bar_and_block_shapes() {
        assert!(cursor_shape_supports_cursor_animation(CursorShape::Bar));
        assert!(cursor_shape_supports_cursor_animation(CursorShape::Block));
        assert!(!cursor_shape_supports_cursor_animation(
            CursorShape::Underline
        ));
        assert!(!cursor_shape_supports_cursor_animation(CursorShape::Hollow));
    }
}
