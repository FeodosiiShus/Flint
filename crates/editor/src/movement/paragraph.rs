//! Paragraph and excerpt movement: positions at the start/end of a
//! paragraph, comment paragraph, or excerpt.

use super::{Bias, DisplayPoint, DisplayRow, DisplaySnapshot, ToDisplayPoint};
use language::Point;
use multi_buffer::{MultiBufferRow, MultiBufferSnapshot};
use workspace::searchable::Direction;

/// Returns a position of the start of the current paragraph, where a paragraph
/// is defined as a run of non-blank lines.
pub fn start_of_paragraph(
    map: &DisplaySnapshot,
    display_point: DisplayPoint,
    mut count: usize,
) -> DisplayPoint {
    let point = display_point.to_point(map);
    if point.row == 0 {
        return DisplayPoint::zero();
    }

    let mut found_non_blank_line = false;
    for row in (0..point.row + 1).rev() {
        let blank = map.buffer_snapshot().is_line_blank(MultiBufferRow(row));
        if found_non_blank_line && blank {
            if count <= 1 {
                return Point::new(row, 0).to_display_point(map);
            }
            count -= 1;
            found_non_blank_line = false;
        }

        found_non_blank_line |= !blank;
    }

    DisplayPoint::zero()
}

/// Returns a position of the end of the current paragraph, where a paragraph
/// is defined as a run of non-blank lines.
pub fn end_of_paragraph(
    map: &DisplaySnapshot,
    display_point: DisplayPoint,
    mut count: usize,
) -> DisplayPoint {
    let point = display_point.to_point(map);
    if point.row == map.buffer_snapshot().max_row().0 {
        return map.max_point();
    }

    let mut found_non_blank_line = false;
    for row in point.row..=map.buffer_snapshot().max_row().0 {
        let blank = map.buffer_snapshot().is_line_blank(MultiBufferRow(row));
        if found_non_blank_line && blank {
            if count <= 1 {
                return Point::new(row, 0).to_display_point(map);
            }
            count -= 1;
            found_non_blank_line = false;
        }

        found_non_blank_line |= !blank;
    }

    map.max_point()
}

/// Returns whether `row` is part of a comment paragraph: a line whose first
/// non-whitespace character lies within a comment scope and which contains at
/// least one alphanumeric character.
///
/// This intentionally excludes:
/// - blank lines and code lines,
/// - end-of-line comments preceded by code (the first non-whitespace character
///   is then code, not a comment),
/// - "blank"/divider comment lines such as a bare `//` or `// -----` (no
///   alphanumeric content), which act as paragraph separators.
fn is_comment_paragraph_line(snapshot: &MultiBufferSnapshot, row: u32) -> bool {
    let buffer_row = MultiBufferRow(row);
    if snapshot.is_line_blank(buffer_row) {
        return false;
    }
    let indent_len = snapshot.indent_size_for_line(buffer_row).len;
    let indent_end = Point::new(row, indent_len);
    let in_comment = snapshot.language_scope_at(indent_end).is_some_and(|scope| {
        matches!(
            scope.override_name(),
            Some("comment") | Some("comment.inclusive")
        )
    });
    if !in_comment {
        return false;
    }
    let line_end = Point::new(row, snapshot.line_len(buffer_row));
    snapshot
        .text_for_range(indent_end..line_end)
        .flat_map(|chunk| chunk.chars())
        .any(|c| c.is_alphanumeric())
}

/// Returns the position of the first non-whitespace character of the next or
/// previous comment paragraph, relative to `from`.
///
/// A comment paragraph is a run of consecutive comment lines (see
/// [`is_comment_paragraph_line`]); paragraphs are separated by blank lines, code
/// lines, and blank/divider comment lines. If no such paragraph exists in the
/// requested direction, `from` is returned unchanged.
///
/// Both directions always move to a *different* paragraph than the one the
/// caret is in: when the caret is inside a comment paragraph, the entire
/// current paragraph is skipped, so `Prev` lands on the previous paragraph's
/// start rather than the current paragraph's own start.
pub fn comment_paragraph(
    map: &DisplaySnapshot,
    from: DisplayPoint,
    direction: Direction,
) -> DisplayPoint {
    let snapshot = map.buffer_snapshot();
    let from_point = from.to_point(map);
    let max_row = snapshot.max_row().0;

    let is_paragraph_start = |row: u32| {
        is_comment_paragraph_line(snapshot, row)
            && (row == 0 || !is_comment_paragraph_line(snapshot, row - 1))
    };
    let paragraph_start_point =
        |row: u32| Point::new(row, snapshot.indent_size_for_line(MultiBufferRow(row)).len);

    let target = match direction {
        Direction::Next => (from_point.row..=max_row).find_map(|row| {
            let point = paragraph_start_point(row);
            (point > from_point && is_paragraph_start(row)).then_some(point)
        }),
        Direction::Prev => {
            // If the caret is within a comment paragraph, skip over the whole
            // current paragraph so we land on the *previous* paragraph rather
            // than stopping at the current paragraph's own start.
            let mut boundary_row = from_point.row;
            if is_comment_paragraph_line(snapshot, boundary_row) {
                while boundary_row > 0 && is_comment_paragraph_line(snapshot, boundary_row - 1) {
                    boundary_row -= 1;
                }
                (0..boundary_row)
                    .rev()
                    .find_map(|row| is_paragraph_start(row).then(|| paragraph_start_point(row)))
            } else {
                (0..=from_point.row).rev().find_map(|row| {
                    let point = paragraph_start_point(row);
                    (point < from_point && is_paragraph_start(row)).then_some(point)
                })
            }
        }
    };

    match target {
        Some(point) => map.clip_point(point.to_display_point(map), Bias::Right),
        None => from,
    }
}

pub fn start_of_excerpt(
    map: &DisplaySnapshot,
    display_point: DisplayPoint,
    direction: Direction,
) -> DisplayPoint {
    let point = map.display_point_to_point(display_point, Bias::Left);
    let Some((_, excerpt_range)) = map.buffer_snapshot().excerpt_containing(point..point) else {
        return display_point;
    };
    match direction {
        Direction::Prev => {
            let Some(start_anchor) = map.anchor_in_excerpt(excerpt_range.context.start) else {
                return display_point;
            };
            let mut start = start_anchor.to_display_point(map);
            if start >= display_point && start.row() > DisplayRow(0) {
                let Some(excerpt) = map.buffer_snapshot().excerpt_before(start_anchor) else {
                    return display_point;
                };
                if let Some(start_anchor) = map.anchor_in_excerpt(excerpt.context.start) {
                    start = start_anchor.to_display_point(map);
                }
            }
            start
        }
        Direction::Next => {
            let Some(end_anchor) = map.anchor_in_excerpt(excerpt_range.context.end) else {
                return display_point;
            };
            let mut end = end_anchor.to_display_point(map);
            *end.row_mut() += 1;
            map.clip_point(end, Bias::Right)
        }
    }
}

pub fn end_of_excerpt(
    map: &DisplaySnapshot,
    display_point: DisplayPoint,
    direction: Direction,
) -> DisplayPoint {
    let point = map.display_point_to_point(display_point, Bias::Left);
    let Some((_, excerpt_range)) = map.buffer_snapshot().excerpt_containing(point..point) else {
        return display_point;
    };
    match direction {
        Direction::Prev => {
            let Some(start_anchor) = map.anchor_in_excerpt(excerpt_range.context.start) else {
                return display_point;
            };
            let mut start = start_anchor.to_display_point(map);
            if start.row() > DisplayRow(0) {
                *start.row_mut() -= 1;
            }
            start = map.clip_point(start, Bias::Left);
            *start.column_mut() = 0;
            start
        }
        Direction::Next => {
            let Some(end_anchor) = map.anchor_in_excerpt(excerpt_range.context.end) else {
                return display_point;
            };
            let mut end = end_anchor.to_display_point(map);
            *end.column_mut() = 0;
            if end <= display_point {
                *end.row_mut() += 1;
                let point_end = map.display_point_to_point(end, Bias::Right);
                let Some((_, excerpt_range)) = map
                    .buffer_snapshot()
                    .excerpt_containing(point_end..point_end)
                else {
                    return display_point;
                };
                if let Some(end_anchor) = map.anchor_in_excerpt(excerpt_range.context.end) {
                    end = end_anchor.to_display_point(map);
                }
                *end.column_mut() = 0;
            }
            end
        }
    }
}
