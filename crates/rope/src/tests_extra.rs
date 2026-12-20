use sum_tree::Bias;

use crate::{OffsetUtf16, Point, PointUtf16, Rope, TextSummary, Unclipped};

macro_rules! rope_plain_case {
    ($name:ident, $text:expr) => {
        #[test]
        fn $name() {
            let text: &str = $text;
            let rope = Rope::from(text);
            assert_eq!(rope.to_string(), text);
            assert_eq!(rope.len(), text.len());
            assert_eq!(rope.is_empty(), text.is_empty());
            assert_eq!(rope.summary(), TextSummary::from(text));
            assert_eq!(rope.max_point(), Point::parse_str(text));
            assert_eq!(rope.max_point_utf16(), rope.summary().lines_utf16());
            assert_eq!(rope.chars().collect::<String>(), text);
            assert_eq!(
                rope.reversed_chars_at(text.len()).collect::<String>(),
                text.chars().rev().collect::<String>()
            );
            assert_eq!(rope.slice(0..text.len()).to_string(), text);
            assert!(rope.starts_with(text));
            assert!(rope.ends_with(text));
            assert!(rope.starts_with(""));
            assert!(rope.ends_with(""));
            let chunks: String = rope.chunks().collect();
            assert_eq!(chunks, text);
            let bytes: Vec<u8> = rope
                .bytes_in_range(0..text.len())
                .flat_map(|chunk| chunk.iter().copied())
                .collect();
            assert_eq!(bytes, text.as_bytes());
            assert!(rope.chunks_in_range(0..text.len()).equals_str(text));
        }
    };
}

macro_rules! point_case {
    ($name:ident, $text:expr, $offset:expr, $row:expr, $col:expr) => {
        #[test]
        fn $name() {
            let rope = Rope::from($text);
            let point = Point::new($row, $col);
            assert_eq!(rope.offset_to_point($offset), point);
            assert_eq!(
                rope.offset_to_point_utf16($offset),
                PointUtf16::new($row, $col)
            );
        }
    };
}

macro_rules! point_to_offset_case {
    ($name:ident, $text:expr, $row:expr, $col:expr, $offset:expr) => {
        #[test]
        fn $name() {
            let rope = Rope::from($text);
            assert_eq!(rope.point_to_offset(Point::new($row, $col)), $offset);
            assert_eq!(
                rope.point_to_offset_utf16(Point::new($row, $col)),
                OffsetUtf16($offset)
            );
        }
    };
}

macro_rules! clip_case {
    ($name:ident, $text:expr, $offset:expr, $bias:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let rope = Rope::from($text);
            assert_eq!(rope.clip_offset($offset, $bias), $expected);
        }
    };
}

macro_rules! boundary_case {
    ($name:ident, $text:expr, $offset:expr, $is_boundary:expr, $floor:expr, $ceil:expr) => {
        #[test]
        fn $name() {
            let rope = Rope::from($text);
            assert_eq!(rope.is_char_boundary($offset), $is_boundary);
            assert_eq!(rope.floor_char_boundary($offset), $floor);
            assert_eq!(rope.ceil_char_boundary($offset), $ceil);
        }
    };
}

macro_rules! utf16_offset_case {
    ($name:ident, $text:expr, $offset:expr, $utf16:expr) => {
        #[test]
        fn $name() {
            let rope = Rope::from($text);
            assert_eq!(rope.offset_to_offset_utf16($offset), OffsetUtf16($utf16));
            let offset = rope.offset_to_offset_utf16($offset);
            assert_eq!(
                rope.offset_utf16_to_offset(offset),
                $offset.min($text.len())
            );
        }
    };
}

macro_rules! summary_add_case {
    ($name:ident, $left:expr, $right:expr, $combined:expr) => {
        #[test]
        fn $name() {
            let left = TextSummary::from($left);
            let right = TextSummary::from($right);
            let combined = TextSummary::from($combined);
            assert_eq!(left + right, combined);
            let mut total = left;
            total += right;
            assert_eq!(total, combined);
        }
    };
}

rope_plain_case!(rope_empty, "");
rope_plain_case!(rope_single_char, "a");
rope_plain_case!(rope_ascii_word, "abc");
rope_plain_case!(rope_sentence, "hello world");
rope_plain_case!(rope_two_lines, "a\nb");
rope_plain_case!(rope_trailing_newline, "a\nb\n");
rope_plain_case!(rope_only_newline, "\n");
rope_plain_case!(rope_two_newlines, "\n\n");
rope_plain_case!(rope_three_lines, "line1\nline2\nline3");
rope_plain_case!(rope_tabs, "a\tb\tc");
rope_plain_case!(rope_unicode_two_byte, "héllo");
rope_plain_case!(rope_unicode_mixed, "aéb");
rope_plain_case!(rope_emoji, "🦀");
rope_plain_case!(rope_emoji_mixed, "a😀b");
rope_plain_case!(rope_cjk, "日本語");
rope_plain_case!(rope_multiline_unicode, "über\ncafé");
rope_plain_case!(rope_punctuation, "!@#$%^&*()[]{}");
rope_plain_case!(rope_spaces, "   leading and trailing   ");
rope_plain_case!(rope_forty_chars, "0123456789abcdefghijklmnopqrstuvwxyzABCD");
rope_plain_case!(
    rope_long_chunked,
    "abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstuvwxyz0123456789"
);
rope_plain_case!(
    rope_long_multibyte,
    "é😀日本語🦀é😀日本語🦀é😀日本語🦀é😀日本語🦀é😀日本語🦀é😀日本語🦀"
);

point_case!(point_offset_zero, "abc\ndef\nghi", 0, 0, 0);
point_case!(point_offset_one, "abc\ndef\nghi", 1, 0, 1);
point_case!(point_offset_line_end, "abc\ndef\nghi", 3, 0, 3);
point_case!(point_offset_next_line, "abc\ndef\nghi", 4, 1, 0);
point_case!(point_offset_second_line, "abc\ndef\nghi", 5, 1, 1);
point_case!(point_offset_second_end, "abc\ndef\nghi", 7, 1, 3);
point_case!(point_offset_third_line, "abc\ndef\nghi", 8, 2, 0);
point_case!(point_offset_third_mid, "abc\ndef\nghi", 10, 2, 2);
point_case!(point_offset_end, "abc\ndef\nghi", 11, 2, 3);
point_case!(point_offset_past_end, "abc\ndef\nghi", 100, 2, 3);
point_case!(point_blank_line, "a\n\nb", 2, 1, 0);
point_case!(point_blank_line_next, "a\n\nb", 3, 2, 0);
point_case!(point_blank_line_end, "a\n\nb", 4, 2, 1);
point_case!(point_trailing_newline, "one\n", 3, 0, 3);
point_case!(point_trailing_newline_end, "one\n", 4, 1, 0);
point_case!(point_empty_rope, "", 0, 0, 0);

point_to_offset_case!(point_to_offset_zero, "abc\ndef\nghi", 0, 0, 0);
point_to_offset_case!(point_to_offset_line_end, "abc\ndef\nghi", 0, 3, 3);
point_to_offset_case!(point_to_offset_second, "abc\ndef\nghi", 1, 0, 4);
point_to_offset_case!(point_to_offset_second_mid, "abc\ndef\nghi", 1, 2, 6);
point_to_offset_case!(point_to_offset_third, "abc\ndef\nghi", 2, 0, 8);
point_to_offset_case!(point_to_offset_end, "abc\ndef\nghi", 2, 3, 11);
point_to_offset_case!(point_to_offset_past_rows, "abc\ndef\nghi", 5, 0, 11);
point_to_offset_case!(point_to_offset_empty, "", 0, 0, 0);

boundary_case!(boundary_empty_zero, "", 0, true, 0, 0);
boundary_case!(boundary_empty_one, "", 1, false, 0, 0);
boundary_case!(boundary_ascii_zero, "abc", 0, true, 0, 0);
boundary_case!(boundary_ascii_mid, "abc", 1, true, 1, 1);
boundary_case!(boundary_ascii_end, "abc", 3, true, 3, 3);
boundary_case!(boundary_ascii_past, "abc", 4, false, 3, 3);
boundary_case!(boundary_unicode_start, "aéb", 0, true, 0, 0);
boundary_case!(boundary_unicode_before, "aéb", 1, true, 1, 1);
boundary_case!(boundary_unicode_inside, "aéb", 2, false, 1, 3);
boundary_case!(boundary_unicode_after, "aéb", 3, true, 3, 3);
boundary_case!(boundary_unicode_end, "aéb", 4, true, 4, 4);
boundary_case!(boundary_emoji_inside, "🦀", 2, false, 0, 4);
boundary_case!(boundary_emoji_end, "🦀", 4, true, 4, 4);

clip_case!(clip_ascii_inside, "abc", 1, Bias::Left, 1);
clip_case!(clip_ascii_inside_right, "abc", 1, Bias::Right, 1);
clip_case!(clip_unicode_inside_left, "aéb", 2, Bias::Left, 1);
clip_case!(clip_unicode_inside_right, "aéb", 2, Bias::Right, 3);
clip_case!(clip_emoji_inside_left, "🦀", 1, Bias::Left, 0);
clip_case!(clip_emoji_inside_right, "🦀", 1, Bias::Right, 4);
clip_case!(clip_offset_past_end, "abc", 10, Bias::Left, 3);
clip_case!(clip_offset_empty, "", 0, Bias::Left, 0);

#[test]
fn clip_offset_utf16_cases() {
    let rope = Rope::from("🦀");
    assert_eq!(
        rope.clip_offset_utf16(OffsetUtf16(1), Bias::Left),
        OffsetUtf16(0)
    );
    assert_eq!(
        rope.clip_offset_utf16(OffsetUtf16(1), Bias::Right),
        OffsetUtf16(2)
    );
    assert_eq!(
        rope.clip_offset_utf16(OffsetUtf16(5), Bias::Right),
        OffsetUtf16(2)
    );
}

#[test]
fn clip_point_cases() {
    let rope = Rope::from("🧘");
    assert_eq!(
        rope.clip_point(Point::new(0, 1), Bias::Left),
        Point::new(0, 0)
    );
    assert_eq!(
        rope.clip_point(Point::new(0, 1), Bias::Right),
        Point::new(0, 4)
    );
    assert_eq!(
        rope.clip_point(Point::new(0, 9), Bias::Right),
        Point::new(0, 4)
    );
    assert_eq!(
        rope.clip_point_utf16(Unclipped(PointUtf16::new(0, 1)), Bias::Left),
        PointUtf16::new(0, 0)
    );
    assert_eq!(
        rope.clip_point_utf16(Unclipped(PointUtf16::new(0, 1)), Bias::Right),
        PointUtf16::new(0, 2)
    );
}

utf16_offset_case!(utf16_offset_zero, "a😀b", 0, 0);
utf16_offset_case!(utf16_offset_before_emoji, "a😀b", 1, 1);
utf16_offset_case!(utf16_offset_after_emoji, "a😀b", 5, 3);
utf16_offset_case!(utf16_offset_end, "a😀b", 6, 4);
utf16_offset_case!(utf16_offset_past_end, "a😀b", 100, 4);
utf16_offset_case!(utf16_offset_ascii, "abcdef", 3, 3);
utf16_offset_case!(utf16_offset_two_emoji, "😀🦀x", 4, 2);
utf16_offset_case!(utf16_offset_two_emoji_mid, "😀🦀x", 8, 4);
utf16_offset_case!(utf16_offset_two_emoji_end, "😀🦀x", 9, 5);

#[test]
fn text_summary_unicode_fields() {
    let summary = TextSummary::from("a😀b\nc");
    assert_eq!(summary.len, 8);
    assert_eq!(summary.chars, 5);
    assert_eq!(summary.len_utf16, OffsetUtf16(6));
    assert_eq!(summary.lines, Point::new(1, 1));
    assert_eq!(summary.lines_utf16(), PointUtf16::new(1, 1));
    assert_eq!(summary.first_line_chars, 3);
    assert_eq!(summary.last_line_chars, 1);
    assert_eq!(summary.last_line_len_utf16, 1);
    assert_eq!(summary.longest_row, 0);
    assert_eq!(summary.longest_row_chars, 3);
}

#[test]
fn text_summary_empty_fields() {
    let summary = TextSummary::from("");
    assert_eq!(summary, TextSummary::default());
    assert_eq!(summary.len, 0);
    assert_eq!(summary.chars, 0);
    assert_eq!(summary.len_utf16, OffsetUtf16(0));
    assert_eq!(summary.lines, Point::zero());
    assert_eq!(summary.longest_row, 0);
    assert_eq!(summary.longest_row_chars, 0);
}

#[test]
fn text_summary_newline_constructor() {
    let summary = TextSummary::newline();
    assert_eq!(summary.len, 1);
    assert_eq!(summary.chars, 1);
    assert_eq!(summary.len_utf16, OffsetUtf16(1));
    assert_eq!(summary.lines, Point::new(1, 0));
    assert_eq!(summary.first_line_chars, 0);
    assert_eq!(summary.last_line_chars, 0);
    assert_eq!(summary.longest_row_chars, 0);
}

#[test]
fn text_summary_longest_line_tracking() {
    let summary = TextSummary::from("ab\ncdef\ngh");
    assert_eq!(summary.lines, Point::new(2, 2));
    assert_eq!(summary.first_line_chars, 2);
    assert_eq!(summary.last_line_chars, 2);
    assert_eq!(summary.longest_row, 1);
    assert_eq!(summary.longest_row_chars, 4);
    let tie = TextSummary::from("abc\ndef");
    assert_eq!(tie.longest_row, 0);
    assert_eq!(tie.longest_row_chars, 3);
}

summary_add_case!(summary_add_no_newline, "a", "b", "ab");
summary_add_case!(summary_add_empty_left, "", "abc", "abc");
summary_add_case!(summary_add_empty_right, "abc", "", "abc");
summary_add_case!(summary_add_after_newline, "a\n", "bc", "a\nbc");
summary_add_case!(summary_add_before_newline, "a", "\nb", "a\nb");
summary_add_case!(summary_add_two_multiline, "a\nb", "c\nd", "a\nbc\nd");
summary_add_case!(summary_add_unicode, "a😀", "b", "a😀b");
summary_add_case!(summary_add_longer_right, "x", "abcdef", "xabcdef");
summary_add_case!(summary_add_longer_left, "abcdef", "x", "abcdefx");
summary_add_case!(summary_add_multiple_newlines, "a\n", "\nb\nc", "a\n\nb\nc");

#[test]
fn point_arithmetic_cases() {
    assert_eq!(Point::zero(), Point::new(0, 0));
    assert!(Point::zero().is_zero());
    assert!(!Point::new(0, 1).is_zero());
    assert_eq!(Point::new(1, 2) + Point::new(0, 5), Point::new(1, 7));
    assert_eq!(Point::new(1, 2) + Point::new(2, 5), Point::new(3, 5));
    assert_eq!(Point::new(3, 2) + &Point::new(0, 3), Point::new(3, 5));
    assert_eq!(Point::new(3, 2) - Point::new(0, 2), Point::new(3, 2));
    assert_eq!(Point::new(3, 2) - Point::new(2, 5), Point::new(1, 2));
    assert_eq!(Point::new(3, 2) - &Point::new(0, 1), Point::new(3, 2));
    let mut point = Point::new(1, 4);
    point += Point::new(0, 2);
    assert_eq!(point, Point::new(1, 6));
    point += &Point::new(2, 7);
    assert_eq!(point, Point::new(3, 7));
    assert_eq!(
        Point::new(2, 5).saturating_sub(Point::new(0, 1)),
        Point::new(2, 5)
    );
    assert_eq!(
        Point::new(1, 2).saturating_sub(Point::new(2, 0)),
        Point::zero()
    );
    assert!(Point::new(1, 0) < Point::new(1, 1));
    assert!(Point::new(1, 9) < Point::new(2, 0));
}

#[test]
fn point_row_range_and_parse() {
    assert_eq!(Point::row_range(2..5), Point::new(2, 0)..Point::new(5, 0));
    assert_eq!(Point::parse_str(""), Point::new(0, 0));
    assert_eq!(Point::parse_str("abc"), Point::new(0, 3));
    assert_eq!(Point::parse_str("abc\ndef"), Point::new(1, 3));
    assert_eq!(Point::parse_str("a\n\nbc"), Point::new(2, 2));
    assert_eq!(Point::MAX, Point::new(u32::MAX, u32::MAX));
}

#[test]
fn point_utf16_arithmetic_cases() {
    assert_eq!(PointUtf16::zero(), PointUtf16::new(0, 0));
    assert!(PointUtf16::zero().is_zero());
    assert!(!PointUtf16::new(1, 0).is_zero());
    assert_eq!(
        PointUtf16::new(1, 2) + PointUtf16::new(0, 5),
        PointUtf16::new(1, 7)
    );
    assert_eq!(
        PointUtf16::new(1, 2) + PointUtf16::new(2, 5),
        PointUtf16::new(3, 5)
    );
    assert_eq!(
        PointUtf16::new(3, 2) + &PointUtf16::new(0, 3),
        PointUtf16::new(3, 5)
    );
    assert_eq!(
        PointUtf16::new(3, 2) - PointUtf16::new(0, 2),
        PointUtf16::new(3, 2)
    );
    assert_eq!(
        PointUtf16::new(3, 2) - PointUtf16::new(2, 5),
        PointUtf16::new(1, 2)
    );
    assert_eq!(
        PointUtf16::new(3, 2) - &PointUtf16::new(0, 1),
        PointUtf16::new(3, 2)
    );
    let mut point = PointUtf16::new(1, 4);
    point += PointUtf16::new(0, 2);
    assert_eq!(point, PointUtf16::new(1, 6));
    point += &PointUtf16::new(2, 7);
    assert_eq!(point, PointUtf16::new(3, 7));
    assert_eq!(
        PointUtf16::new(2, 5).saturating_sub(PointUtf16::new(0, 1)),
        PointUtf16::new(2, 5)
    );
    assert_eq!(
        PointUtf16::new(1, 2).saturating_sub(PointUtf16::new(2, 0)),
        PointUtf16::zero()
    );
    assert!(PointUtf16::new(1, 0) < PointUtf16::new(1, 1));
    assert!(PointUtf16::new(1, 9) < PointUtf16::new(2, 0));
    assert_eq!(PointUtf16::MAX, PointUtf16::new(u32::MAX, u32::MAX));
}

#[test]
fn offset_utf16_arithmetic_cases() {
    assert_eq!(OffsetUtf16(2) + OffsetUtf16(3), OffsetUtf16(5));
    assert_eq!(OffsetUtf16(2) + &OffsetUtf16(3), OffsetUtf16(5));
    assert_eq!(OffsetUtf16(5) - OffsetUtf16(2), OffsetUtf16(3));
    assert_eq!(OffsetUtf16(5) - &OffsetUtf16(2), OffsetUtf16(3));
    let mut offset = OffsetUtf16(1);
    offset += OffsetUtf16(4);
    assert_eq!(offset, OffsetUtf16(5));
    offset += &OffsetUtf16(6);
    assert_eq!(offset, OffsetUtf16(11));
    assert!(OffsetUtf16(1) < OffsetUtf16(2));
    assert_eq!(OffsetUtf16::default(), OffsetUtf16(0));
}

#[test]
fn unclipped_wrapper_operations() {
    let wrapped = Unclipped(Point::new(1, 2));
    assert_eq!(wrapped.0, Point::new(1, 2));
    assert_eq!(
        Unclipped::from(PointUtf16::new(3, 4)).0,
        PointUtf16::new(3, 4)
    );
    assert_eq!(
        Unclipped(OffsetUtf16(2)) + Unclipped(OffsetUtf16(3)),
        Unclipped(OffsetUtf16(5))
    );
    assert_eq!(
        Unclipped(PointUtf16::new(3, 2)) - Unclipped(PointUtf16::new(1, 1)),
        Unclipped(PointUtf16::new(2, 2))
    );
    assert_eq!(Unclipped(1).0, 1);
    assert_eq!(Unclipped(1), Unclipped(1));
}

#[test]
fn push_sequential_updates_content() {
    let mut rope = Rope::new();
    assert!(rope.is_empty());
    rope.push("hello");
    assert_eq!(rope.to_string(), "hello");
    rope.push(" ");
    rope.push("world");
    assert_eq!(rope.to_string(), "hello world");
    assert_eq!(rope.len(), 11);
    assert_eq!(rope.summary().chars, 11);
}

#[test]
fn push_empty_string_noop() {
    let mut rope = Rope::new();
    rope.push("");
    assert!(rope.is_empty());
    rope.push("abc");
    rope.push("");
    assert_eq!(rope.to_string(), "abc");
}

#[test]
fn push_large_text_builds_chunks() {
    let text: String = (0..1000)
        .map(|index| char::from(b'a' + (index % 26) as u8))
        .collect();
    let mut rope = Rope::new();
    rope.push(&text);
    assert_eq!(rope.to_string(), text);
    assert_eq!(rope.len(), 1000);
    assert_eq!(rope.summary().len, 1000);
    assert_eq!(rope.max_point(), Point::new(0, 1000));
}

#[test]
fn push_front_variants() {
    let mut rope = Rope::new();
    rope.push_front("");
    assert!(rope.is_empty());
    rope.push_front("world");
    assert_eq!(rope.to_string(), "world");
    rope.push_front("hello ");
    assert_eq!(rope.to_string(), "hello world");
    rope.push_front("");
    assert_eq!(rope.to_string(), "hello world");
}

#[test]
fn push_front_large_prefix() {
    let prefix = "x".repeat(100);
    let mut rope = Rope::from("suffix");
    rope.push_front(&prefix);
    assert_eq!(rope.to_string(), format!("{prefix}suffix"));
    assert_eq!(rope.len(), 106);
}

#[test]
fn append_ropes_cases() {
    let mut left = Rope::from("hello");
    let right = Rope::from(" world");
    left.append(right);
    assert_eq!(left.to_string(), "hello world");
    assert_eq!(left.len(), 11);
    let mut left = Rope::from("abc");
    left.append(Rope::new());
    assert_eq!(left.to_string(), "abc");
    let mut empty = Rope::new();
    empty.append(Rope::from("xyz"));
    assert_eq!(empty.to_string(), "xyz");
    let mut combined = Rope::from("a");
    for part in ["b", "c", "d", "e"] {
        combined.append(Rope::from(part));
    }
    assert_eq!(combined.to_string(), "abcde");
}

#[test]
fn append_large_ropes() {
    let mut left = Rope::from("a".repeat(200));
    let right = Rope::from("b".repeat(200));
    left.append(right);
    assert_eq!(left.len(), 400);
    assert_eq!(
        left.to_string(),
        format!("{}{}", "a".repeat(200), "b".repeat(200))
    );
}

#[test]
fn replace_middle_range() {
    let mut rope = Rope::from("hello world");
    rope.replace(6..11, "there");
    assert_eq!(rope.to_string(), "hello there");
    assert_eq!(rope.len(), 11);
}

#[test]
fn replace_delete_and_insert() {
    let mut rope = Rope::from("abcdef");
    rope.replace(2..4, "");
    assert_eq!(rope.to_string(), "abef");
    rope.replace(2..2, "CD");
    assert_eq!(rope.to_string(), "abCDef");
    rope.replace(0..0, ">>");
    assert_eq!(rope.to_string(), ">>abCDef");
    rope.replace(4..8, "");
    assert_eq!(rope.to_string(), ">>ab");
}

#[test]
fn replace_full_and_empty() {
    let mut rope = Rope::new();
    rope.replace(0..0, "new");
    assert_eq!(rope.to_string(), "new");
    rope.replace(0..3, "old");
    assert_eq!(rope.to_string(), "old");
    rope.replace(0..3, "");
    assert!(rope.is_empty());
}

#[test]
fn replace_unicode_boundaries() {
    let mut rope = Rope::from("a😀b");
    rope.replace(1..5, "é");
    assert_eq!(rope.to_string(), "aéb");
    assert_eq!(rope.len(), 4);
    let mut rope = Rope::from("日本");
    rope.replace(3..6, "語");
    assert_eq!(rope.to_string(), "日語");
}

#[test]
fn slice_variants() {
    let rope = Rope::from("abc\ndef\nghi");
    assert_eq!(rope.slice(0..3).to_string(), "abc");
    assert_eq!(rope.slice(4..7).to_string(), "def");
    assert_eq!(rope.slice(8..11).to_string(), "ghi");
    assert_eq!(rope.slice(4..8).to_string(), "def\n");
    assert_eq!(rope.slice(0..0).to_string(), "");
    assert_eq!(rope.slice(11..11).to_string(), "");
    assert_eq!(rope.slice(0..11).to_string(), "abc\ndef\nghi");
}

#[test]
fn slice_rows_cases() {
    let rope = Rope::from("a\nbb\nccc\ndddd");
    assert_eq!(rope.slice_rows(0..1).to_string(), "a\n");
    assert_eq!(rope.slice_rows(0..2).to_string(), "a\nbb\n");
    assert_eq!(rope.slice_rows(1..3).to_string(), "bb\nccc\n");
    assert_eq!(rope.slice_rows(2..4).to_string(), "ccc\ndddd");
    assert_eq!(rope.slice_rows(0..4).to_string(), "a\nbb\nccc\ndddd");
}

#[test]
fn slice_long_rope_across_chunks() {
    let text: String = (0..300)
        .map(|index| char::from(b'a' + (index % 26) as u8))
        .collect();
    let rope = Rope::from(text.as_str());
    let expected = &text[50..250];
    assert_eq!(rope.slice(50..250).to_string(), expected);
    assert_eq!(rope.slice(0..150).len(), 150);
    assert_eq!(rope.slice(150..300).len(), 150);
}

#[test]
fn starts_and_ends_with_patterns() {
    let rope = Rope::from("hello world");
    assert!(rope.starts_with("hello"));
    assert!(rope.starts_with("h"));
    assert!(rope.starts_with("hello world"));
    assert!(!rope.starts_with("world"));
    assert!(!rope.starts_with("hello world!"));
    assert!(rope.ends_with("world"));
    assert!(rope.ends_with("d"));
    assert!(rope.ends_with("hello world"));
    assert!(!rope.ends_with("hello"));
    assert!(!rope.ends_with("!hello world"));
}

#[test]
fn starts_and_ends_with_unicode() {
    let rope = Rope::from("héllo🦀");
    assert!(rope.starts_with("hé"));
    assert!(rope.ends_with("🦀"));
    assert!(rope.starts_with("héllo🦀"));
    assert!(rope.ends_with("llo🦀"));
    assert!(rope.starts_with("h"));
    assert!(!rope.starts_with("e"));
    assert!(!rope.ends_with("🦀!"));
}

#[test]
fn line_len_cases() {
    let rope = Rope::from("abc\ndefgh\nx");
    assert_eq!(rope.line_len(0), 3);
    assert_eq!(rope.line_len(1), 5);
    assert_eq!(rope.line_len(2), 1);
}

#[test]
fn chars_at_and_reversed_chars_at() {
    let rope = Rope::from("abc\ndef");
    assert_eq!(rope.chars_at(0).collect::<String>(), "abc\ndef");
    assert_eq!(rope.chars_at(4).collect::<String>(), "def");
    assert_eq!(rope.chars_at(7).collect::<String>(), "");
    assert_eq!(rope.reversed_chars_at(7).collect::<String>(), "fed\ncba");
    assert_eq!(rope.reversed_chars_at(3).collect::<String>(), "cba");
    assert_eq!(rope.reversed_chars_at(0).collect::<String>(), "");
}

#[test]
fn bytes_in_range_cases() {
    let rope = Rope::from("abc\ndef");
    let bytes: Vec<u8> = rope
        .bytes_in_range(2..5)
        .flat_map(|chunk| chunk.iter().copied())
        .collect();
    assert_eq!(bytes, b"c\nd");
    let empty: Vec<u8> = rope
        .bytes_in_range(3..3)
        .flat_map(|chunk| chunk.iter().copied())
        .collect();
    assert!(empty.is_empty());
}

#[test]
fn cursor_slice_and_offset() {
    let rope = Rope::from("abcdefghij");
    let mut cursor = rope.cursor(2);
    assert_eq!(cursor.offset(), 2);
    assert_eq!(cursor.slice(5).to_string(), "cde");
    assert_eq!(cursor.offset(), 5);
    cursor.seek_forward(8);
    assert_eq!(cursor.slice(8).to_string(), "");
    assert_eq!(cursor.offset(), 8);
    assert_eq!(cursor.slice(10).to_string(), "ij");
    assert_eq!(cursor.offset(), 10);
}

#[test]
fn cursor_suffix_and_summary() {
    let rope = Rope::from("abcdef");
    let cursor = rope.cursor(3);
    assert_eq!(cursor.suffix().to_string(), "def");
    let mut cursor = rope.cursor(1);
    let summary: TextSummary = cursor.summary(4);
    assert_eq!(summary.len, 3);
    assert_eq!(summary.chars, 3);
    assert_eq!(summary.lines, Point::new(0, 3));
    assert_eq!(cursor.offset(), 4);
}

#[test]
fn chunks_seek_peek_and_offset() {
    let rope = Rope::from("abcdef");
    let mut chunks = rope.chunks();
    assert_eq!(chunks.offset(), 0);
    assert_eq!(chunks.peek(), Some("abcdef"));
    chunks.seek(3);
    assert_eq!(chunks.offset(), 3);
    assert_eq!(chunks.peek(), Some("def"));
    chunks.seek(0);
    assert_eq!(chunks.peek(), Some("abcdef"));
    chunks.seek(6);
    assert_eq!(chunks.peek(), None);
    assert_eq!(rope.chunks().collect::<Vec<_>>(), vec!["abcdef"]);
    assert_eq!(rope.chunks_in_range(1..4).collect::<Vec<_>>(), vec!["bcd"]);
}

#[test]
fn chunks_set_range_and_next_prev_line() {
    let rope = Rope::from("abc\ndef\nghi");
    let mut chunks = rope.chunks();
    assert!(chunks.next_line());
    assert_eq!(chunks.peek(), Some("def\nghi"));
    assert!(chunks.next_line());
    assert_eq!(chunks.peek(), Some("ghi"));
    assert!(!chunks.next_line());
    assert_eq!(chunks.peek(), None);
    assert!(chunks.prev_line());
    assert_eq!(chunks.peek(), Some("ghi"));
    assert!(chunks.prev_line());
    assert_eq!(chunks.peek(), Some("def\nghi"));
    assert!(chunks.prev_line());
    assert_eq!(chunks.peek(), Some("abc\ndef\nghi"));
    assert!(!chunks.prev_line());
    chunks.set_range(2..8);
    assert_eq!(chunks.offset(), 2);
    assert_eq!(chunks.peek(), Some("c\ndef\n"));
}

#[test]
fn chunks_lines_forward_and_reverse() {
    let rope = Rope::from("abc\ndefg\nhi");
    let mut lines = rope.chunks().lines();
    assert_eq!(lines.next(), Some("abc"));
    assert_eq!(lines.next(), Some("defg"));
    assert_eq!(lines.next(), Some("hi"));
    assert_eq!(lines.next(), None);

    let rope = Rope::from("abc\ndefg\nhi\n");
    let mut lines = rope.reversed_chunks_in_range(0..rope.len()).lines();
    assert_eq!(lines.next(), Some(""));
    assert_eq!(lines.next(), Some("hi"));
    assert_eq!(lines.next(), Some("defg"));
    assert_eq!(lines.next(), Some("abc"));
    assert_eq!(lines.next(), None);
}

#[test]
fn lines_seek_resets_state() {
    let rope = Rope::from("one\ntwo\nthree");
    let mut lines = rope.chunks().lines();
    assert_eq!(lines.next(), Some("one"));
    lines.seek(4);
    assert_eq!(lines.offset(), 4);
    assert_eq!(lines.next(), Some("two"));
    assert_eq!(lines.next(), Some("three"));
    assert_eq!(lines.next(), None);
}

#[test]
fn chunks_peek_bytes_and_bitmaps() {
    let rope = Rope::from("a\tb\nc");
    let chunks = rope.chunks();
    assert_eq!(chunks.peek_bytes(), Some(b"a\tb\nc".as_slice()));
    let bitmaps = chunks.peek_with_bitmaps().unwrap();
    assert_eq!(bitmaps.text, "a\tb\nc");
    assert_ne!(bitmaps.tabs, 0);
    assert_ne!(bitmaps.newlines, 0);
    let empty = Rope::new();
    assert_eq!(empty.chunks().peek(), None);
    assert_eq!(empty.chunks().peek_bytes(), None);
    assert!(empty.chunks().peek_with_bitmaps().is_none());
}

#[test]
fn from_iter_and_string_conversions() {
    let rope: Rope = ["ab", "cd", "ef"].into_iter().collect();
    assert_eq!(rope.to_string(), "abcdef");
    let owned = String::from("owned");
    let from_owned = Rope::from(owned.clone());
    let from_ref = Rope::from(&owned);
    assert_eq!(from_owned.to_string(), "owned");
    assert_eq!(from_ref.to_string(), "owned");
    let clone = rope.clone();
    assert_eq!(clone.to_string(), rope.to_string());
}

#[test]
fn rope_display_and_debug() {
    let rope = Rope::from("a\nb");
    assert_eq!(format!("{rope}"), "a\nb");
    assert_eq!(format!("{rope:?}"), "\"a\\nb\"");
}

#[test]
fn assert_char_boundary_returns_true_for_boundary() {
    let rope = Rope::from("aéb");
    assert!(rope.assert_char_boundary::<true>(0));
    assert!(rope.assert_char_boundary::<true>(1));
    assert!(rope.assert_char_boundary::<true>(3));
    assert!(rope.assert_char_boundary::<true>(4));
    let empty = Rope::new();
    assert!(empty.assert_char_boundary::<true>(0));
}

#[test]
fn text_summary_add_assign_self_and_newline_effect() {
    let mut summary = TextSummary::newline();
    summary.add_newline();
    assert_eq!(summary.len, 2);
    assert_eq!(summary.lines, Point::new(2, 0));
    assert_eq!(summary.len_utf16, OffsetUtf16(3));
    assert_eq!(summary.last_line_chars, 0);
    assert_eq!(summary.last_line_len_utf16, 0);
}
