use super::{LineLayout, ShapedGlyph, ShapedRun};
use crate::Pixels;
use crate::point;

/// The x interval of the glyph slots whose characters lie in `[start, end)`.
///
/// Glyphs are stored in visual order, so each slot ends where the next glyph
/// in visual order starts (or at the line width): one linear pass computes
/// every slot's right edge.
pub(super) fn covered_interval(
    layout: &LineLayout,
    start: usize,
    end: usize,
) -> Option<(Pixels, Pixels)> {
    if start >= end {
        return None;
    }
    let mut left: Option<Pixels> = None;
    let mut right: Option<Pixels> = None;
    let mut glyphs = layout
        .runs
        .iter()
        .flat_map(|run| run.glyphs.iter())
        .peekable();
    while let Some(glyph) = glyphs.next() {
        if glyph.index < start || glyph.index >= end {
            continue;
        }
        let slot_right = glyphs
            .peek()
            .map_or(layout.width, |next: &&ShapedGlyph| next.position.x);
        left = Some(left.map_or(glyph.position.x, |current: Pixels| {
            current.min(glyph.position.x)
        }));
        right = Some(right.map_or(slot_right, |current: Pixels| current.max(slot_right)));
    }
    match (left, right) {
        (Some(left), Some(right)) => Some((left, right)),
        _ => None,
    }
}

/// The x of the boundary at the end of this layout: the left edge of the
/// trailing right-to-left glyphs when the line ends in RTL text, otherwise
/// the line width.
///
/// Glyphs are stored in visual order, so a trailing RTL segment is a suffix
/// whose indices descend towards the left: its first visual glyph (the last
/// logical character) sits at the segment's left edge, and the boundary
/// after the final logical character is that edge. The segment can share a
/// font run with the LTR text before it, and a single RTL glyph has no
/// neighbour to descend from, so the shaper's recorded direction of the
/// trailing glyph decides when indices alone cannot.
pub(super) fn end_boundary_x(layout: &LineLayout) -> Pixels {
    let mut glyphs = layout
        .runs
        .iter()
        .rev()
        .flat_map(|run| run.glyphs.iter().rev());
    let Some(trailing) = glyphs.next() else {
        return layout.width;
    };
    // Walking left from the end, the segment continues while glyphs are RTL
    // or their indices keep descending (each logical predecessor sits further
    // left); the first glyph that is neither ends it. The LTR text before the
    // segment fails both tests: its indices resume ascending towards the left
    // edge, so its last glyph's index drops back below the segment's.
    let segment_rtl = trailing.is_rtl
        || glyphs
            .clone()
            .next()
            .is_some_and(|previous| previous.index > trailing.index);
    if !segment_rtl {
        return layout.width;
    }
    let mut left_edge = trailing.position.x;
    let mut next_index = trailing.index;
    for glyph in glyphs {
        if !glyph.is_rtl && glyph.index <= next_index {
            break;
        }
        left_edge = glyph.position.x;
        next_index = glyph.index;
    }
    left_edge
}

impl super::LineLayout {
    /// Split this layout at a byte index, returning `(prefix, suffix)`.
    ///
    /// - `prefix` contains glyphs for bytes `[0, byte_index)` with original positions.
    ///   Its width equals the x-advance up to the split point.
    /// - `suffix` contains glyphs for bytes `[byte_index, len)` with positions
    ///   shifted left so the first glyph starts at x=0, and byte indices rebased to 0.
    /// - `font_size`, `ascent`, and `descent` are copied to both halves.
    pub fn split_at(&self, byte_index: usize) -> (LineLayout, LineLayout) {
        let x_offset = self.x_for_index(byte_index);

        // Partition glyph runs. A single run may contribute glyphs to both halves.
        let mut left_runs = Vec::new();
        let mut right_runs = Vec::new();

        for run in &self.runs {
            let split_pos = run.glyphs.partition_point(|g| g.index < byte_index);

            if split_pos > 0 {
                left_runs.push(ShapedRun {
                    font_id: run.font_id,
                    glyphs: run.glyphs.get(..split_pos).unwrap_or_default().to_vec(),
                });
            }

            if split_pos < run.glyphs.len() {
                let Some(right_slice) = run.glyphs.get(split_pos..) else {
                    continue;
                };
                let right_glyphs = right_slice
                    .iter()
                    .map(|g| ShapedGlyph {
                        id: g.id,
                        position: point(g.position.x - x_offset, g.position.y),
                        index: g.index - byte_index,
                        is_emoji: g.is_emoji,
                        is_rtl: g.is_rtl,
                    })
                    .collect();
                right_runs.push(ShapedRun {
                    font_id: run.font_id,
                    glyphs: right_glyphs,
                });
            }
        }

        let left = LineLayout {
            font_size: self.font_size,
            width: x_offset,
            ascent: self.ascent,
            descent: self.descent,
            runs: left_runs,
            len: byte_index,
        };

        let right = LineLayout {
            font_size: self.font_size,
            width: self.width - x_offset,
            ascent: self.ascent,
            descent: self.descent,
            runs: right_runs,
            len: self.len - byte_index,
        };

        (left, right)
    }
}
