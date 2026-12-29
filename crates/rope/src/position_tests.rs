use sum_tree::Bias::{self, Left, Right};

use crate::{OffsetUtf16, Point, PointUtf16, Rope, TextSummary, Unclipped};

#[test]
fn positions_inside_a_character_or_past_the_end_are_clipped() {
    let cases: [(&str, usize, Bias, usize); 4] = [
        ("aéb", 2, Left, 1),
        ("aéb", 2, Right, 3),
        ("abc", 10, Left, 3),
        ("", 0, Left, 0),
    ];
    for (text, offset, bias, expected) in cases {
        let clipped = Rope::from(text).clip_offset(offset, bias);
        assert_eq!(clipped, expected, "{text:?} {offset} {bias:?}");
    }

    let rope = Rope::from("🧘");
    let points = [(1, Left, 0, 0), (1, Right, 4, 2), (9, Right, 4, 2)];
    for (column, bias, expected, expected_utf16) in points {
        let case = format!("column {column} {bias:?}");
        assert_eq!(
            rope.clip_point(Point::new(0, column), bias),
            Point::new(0, expected),
            "{case}"
        );
        assert_eq!(
            rope.clip_point_utf16(Unclipped(PointUtf16::new(0, column)), bias),
            PointUtf16::new(0, expected_utf16),
            "{case}"
        );
    }
    assert_eq!(
        rope.clip_offset_utf16(OffsetUtf16(5), Right),
        OffsetUtf16(2)
    );
}

#[test]
fn conversions_past_the_end_stop_at_the_end() {
    let rope = Rope::from("abc\ndef");
    assert_eq!(rope.offset_to_point(100), Point::new(1, 3));
    assert_eq!(rope.offset_to_point_utf16(100), PointUtf16::new(1, 3));
    assert_eq!(rope.point_to_offset(Point::new(5, 0)), 7);
    assert_eq!(rope.offset_to_offset_utf16(100), OffsetUtf16(7));
}

#[test]
fn rows_and_characters_can_be_read_from_any_position() {
    let rope = Rope::from("a\nbb\nccc");
    assert_eq!(rope.slice_rows(1..2).to_string(), "bb\n");
    assert_eq!(rope.slice_rows(1..3).to_string(), "bb\nccc");
    assert_eq!(rope.chars_at(3).collect::<String>(), "b\nccc");
    assert_eq!(rope.reversed_chars_at(4).collect::<String>(), "bb\na");

    let mut chunks = rope.chunks();
    chunks.set_range(1..4);
    assert_eq!(chunks.offset(), 1);
    assert_eq!(chunks.peek(), Some("\nbb"));
}

#[test]
fn points_add_and_subtract_by_rows_first() {
    assert_eq!(Point::new(1, 2) + Point::new(0, 5), Point::new(1, 7));
    assert_eq!(Point::new(1, 2) + Point::new(2, 5), Point::new(3, 5));
    assert_eq!(Point::new(3, 7) - Point::new(3, 2), Point::new(0, 5));
    assert_eq!(Point::new(3, 2) - Point::new(2, 5), Point::new(1, 2));
    assert_eq!(
        Point::new(1, 2).saturating_sub(Point::new(2, 0)),
        Point::zero()
    );
    assert_eq!(
        PointUtf16::new(1, 2) + PointUtf16::new(2, 5),
        PointUtf16::new(3, 5)
    );
    assert_eq!(
        PointUtf16::new(3, 7) - PointUtf16::new(3, 2),
        PointUtf16::new(0, 5)
    );
}

#[test]
fn a_summary_counts_bytes_characters_and_utf16_units_per_line() {
    let summary = TextSummary::from("a😀b\ncdef\ngh");
    assert_eq!(summary.len, 14);
    assert_eq!(summary.chars, 11);
    assert_eq!(summary.len_utf16, OffsetUtf16(12));
    assert_eq!(summary.lines, Point::new(2, 2));
    assert_eq!(summary.lines_utf16(), PointUtf16::new(2, 2));
    assert_eq!(summary.first_line_chars, 3);
    assert_eq!(summary.last_line_chars, 2);
    assert_eq!(summary.longest_row, 1);
    assert_eq!(summary.longest_row_chars, 4);
}
