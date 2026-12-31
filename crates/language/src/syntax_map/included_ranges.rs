use super::query_cursor::ToTreeSitterPoint;
use std::{cmp, ops::Range};
use text::Point;

/// Updates the given list of included `ranges`, removing any ranges that intersect
/// `removed_ranges`, and inserting the given `new_ranges`.
///
/// Returns a new vector of ranges, and the range of the vector that was changed,
/// from the previous `ranges` vector.
pub(crate) fn splice_included_ranges(
    mut ranges: Vec<tree_sitter::Range>,
    removed_ranges: &[Range<usize>],
    new_ranges: &[tree_sitter::Range],
) -> (Vec<tree_sitter::Range>, Range<usize>) {
    let mut removed_ranges = removed_ranges.iter().cloned().peekable();
    let mut new_ranges = new_ranges.iter().cloned().peekable();
    let mut ranges_ix = 0;
    let mut changed_portion: Option<Range<usize>> = None;
    loop {
        let next_new_range = new_ranges.peek().cloned();
        let next_removed_range = removed_ranges.peek().cloned();

        let (remove, insert) = match (next_removed_range, next_new_range) {
            (None, None) => break,
            (Some(remove), None) => {
                removed_ranges.next();
                (remove, None)
            }
            (Some(next_removed_range), Some(next_new_range)) => {
                if next_removed_range.end < next_new_range.start_byte {
                    removed_ranges.next();
                    (next_removed_range, None)
                } else {
                    let mut start = next_new_range.start_byte;
                    let mut end = next_new_range.end_byte;

                    while let Some(next_removed_range) = removed_ranges.peek().cloned() {
                        if next_removed_range.start > next_new_range.end_byte {
                            break;
                        }
                        let Some(next_removed_range) = removed_ranges.next() else {
                            break;
                        };
                        start = cmp::min(start, next_removed_range.start);
                        end = cmp::max(end, next_removed_range.end);
                    }

                    new_ranges.next();
                    (start..end, Some(next_new_range))
                }
            }
            (None, Some(next_new_range)) => {
                new_ranges.next();
                (
                    next_new_range.start_byte..next_new_range.end_byte,
                    Some(next_new_range),
                )
            }
        };

        let Some(ranges_tail) = ranges.get(ranges_ix..) else {
            return (ranges, changed_portion.unwrap_or(0..0));
        };
        let mut start_ix = ranges_ix
            + match ranges_tail.binary_search_by_key(&remove.start, |r| r.end_byte) {
                Ok(ix) => ix,
                Err(ix) => ix,
            };
        let mut end_ix = ranges_ix
            + match ranges_tail.binary_search_by_key(&remove.end, |r| r.start_byte) {
                Ok(ix) => ix + 1,
                Err(ix) => ix,
            };

        // If there are empty ranges, then there may be multiple ranges with the same
        // start or end. Expand the splice to include any adjacent ranges that touch
        // the changed range.
        while start_ix > 0 {
            if ranges
                .get(start_ix - 1)
                .is_some_and(|range| range.end_byte == remove.start)
            {
                start_ix -= 1;
            } else {
                break;
            }
        }
        while let Some(range) = ranges.get(end_ix) {
            if range.start_byte == remove.end {
                end_ix += 1;
            } else {
                break;
            }
        }
        let changed_start = changed_portion
            .as_ref()
            .map_or(usize::MAX, |range| range.start)
            .min(start_ix);
        let changed_end =
            changed_portion
                .as_ref()
                .map_or(0, |range| range.end)
                .max(if insert.is_some() {
                    start_ix + 1
                } else {
                    start_ix
                });
        changed_portion = Some(changed_start..changed_end);

        ranges.splice(start_ix..end_ix, insert);
        ranges_ix = start_ix;
    }

    (ranges, changed_portion.unwrap_or(0..0))
}

/// Ensure there are newline ranges in between content range that appear on
/// different lines. For performance, only iterate through the given range of
/// indices. All of the ranges in the array are relative to a given start byte
/// and point.
#[ztracing::instrument(skip_all)]
pub(super) fn insert_newlines_between_ranges(
    indices: Range<usize>,
    ranges: &mut Vec<tree_sitter::Range>,
    text: &text::BufferSnapshot,
    start_byte: usize,
    start_point: Point,
) {
    let mut ix = indices.end + 1;
    while ix > indices.start {
        ix -= 1;
        if 0 == ix || ix == ranges.len() {
            continue;
        }

        let Some(range_b) = ranges.get(ix).copied() else {
            continue;
        };
        let Some(range_a) = ranges.get_mut(ix - 1) else {
            continue;
        };
        if range_a.end_point.column == 0 {
            continue;
        }

        if range_a.end_point.row < range_b.start_point.row {
            let end_point = start_point + Point::from_ts_point(range_a.end_point);
            let line_end = Point::new(end_point.row, text.line_len(end_point.row));
            if end_point.column >= line_end.column {
                range_a.end_byte += 1;
                range_a.end_point.row += 1;
                range_a.end_point.column = 0;
            } else {
                let newline_offset = text.point_to_offset(line_end);
                ranges.insert(
                    ix,
                    tree_sitter::Range {
                        start_byte: newline_offset - start_byte,
                        end_byte: newline_offset - start_byte + 1,
                        start_point: (line_end - start_point).to_ts_point(),
                        end_point: ((line_end - start_point) + Point::new(1, 0)).to_ts_point(),
                    },
                )
            }
        }
    }
}

pub(super) fn join_ranges(
    a: impl Iterator<Item = Range<usize>>,
    b: impl Iterator<Item = Range<usize>>,
) -> Vec<Range<usize>> {
    let mut result = Vec::<Range<usize>>::new();
    let mut a = a.peekable();
    let mut b = b.peekable();
    loop {
        let range = match (a.peek().cloned(), b.peek().cloned()) {
            (Some(range_a), Some(range_b)) => {
                if range_a.start < range_b.start {
                    match a.next() {
                        Some(range) => range,
                        None => break,
                    }
                } else {
                    match b.next() {
                        Some(range) => range,
                        None => break,
                    }
                }
            }
            (None, Some(_)) => match b.next() {
                Some(range) => range,
                None => break,
            },
            (Some(_), None) => match a.next() {
                Some(range) => range,
                None => break,
            },
            (None, None) => break,
        };

        if let Some(last) = result.last_mut()
            && range.start <= last.end
        {
            last.end = last.end.max(range.end);
            continue;
        }
        result.push(range);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts_range(range: Range<usize>) -> tree_sitter::Range {
        tree_sitter::Range {
            start_byte: range.start,
            start_point: tree_sitter::Point {
                row: 0,
                column: range.start,
            },
            end_byte: range.end,
            end_point: tree_sitter::Point {
                row: 0,
                column: range.end,
            },
        }
    }

    #[test]
    fn test_join_ranges() {
        assert_eq!(
            join_ranges(std::iter::empty(), std::iter::empty()),
            Vec::<Range<usize>>::new()
        );
        assert_eq!(
            join_ranges([0..2, 5..7].into_iter(), [1..3, 6..9].into_iter()),
            vec![0..3, 5..9]
        );
        assert_eq!(
            join_ranges([0..10].into_iter(), [2..3].into_iter()),
            vec![0..10]
        );
    }

    #[test]
    fn test_splice_included_ranges_empty_ranges() {
        let ranges = vec![ts_range(0..0), ts_range(10..20)];
        let (new_ranges, change) = splice_included_ranges(ranges, &[5..6], &[ts_range(5..10)]);
        assert_eq!(new_ranges, &[ts_range(0..0), ts_range(5..10)]);
        assert_eq!(change, 1..2);
    }
}
