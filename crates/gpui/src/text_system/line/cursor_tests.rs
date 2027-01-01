use super::tests::make_shaped_line;
use super::*;
use crate::{DecorationRun, px};
#[test]
fn test_cursor_preserves_existing_visual_order_splitting() {
    let line = make_shaped_line("abc", &[(0, 0.0), (2, 10.0), (1, 20.0)], 30.0, &[]);
    let mut cursor = line.cursor();
    let mut remainder = line.clone();
    let mut previous_boundary = 0;
    for boundary in [0, 1, 2, 3] {
        let (expected, rest) = remainder.split_at(boundary - previous_boundary);
        let actual = cursor.take_until(boundary);
        assert_eq!(actual.text, expected.text);
        assert_eq!(actual.width(), expected.width());
        assert_eq!(actual.runs.len(), expected.runs.len());
        for (actual, expected) in actual.runs.iter().zip(&expected.runs) {
            assert_eq!(actual.font_id, expected.font_id);
            assert_eq!(actual.glyphs.len(), expected.glyphs.len());
            for (actual, expected) in actual.glyphs.iter().zip(&expected.glyphs) {
                assert_eq!(actual.id, expected.id);
                assert_eq!(actual.index, expected.index);
                assert_eq!(actual.position, expected.position);
            }
        }
        assert_eq!(cursor.x_offset(), line.x_for_index(boundary));
        remainder = rest;
        previous_boundary = boundary;
    }
}

#[test]
fn test_cursor_partitions_one_decoration_across_three_chunks() {
    let line = make_shaped_line(
        "abcdef",
        &[
            (0, 0.0),
            (1, 10.0),
            (2, 20.0),
            (3, 30.0),
            (4, 40.0),
            (5, 50.0),
        ],
        60.0,
        &[DecorationRun {
            len: 6,
            color: Hsla {
                h: 0.2,
                s: 0.4,
                l: 0.6,
                a: 1.0,
            },
            background_color: None,
            underline: None,
            strikethrough: None,
        }],
    );
    let mut cursor = line.cursor();
    assert_eq!(cursor.take_until(2).decoration_runs[0].len, 2);
    assert_eq!(cursor.take_until(4).decoration_runs[0].len, 2);
    assert_eq!(cursor.take_until(6).decoration_runs[0].len, 2);
}

#[test]
fn test_cursor_matches_successive_splits_at_ordered_boundaries() {
    let decorations: Vec<_> = [2, 0, 3, 1]
        .into_iter()
        .map(|len| DecorationRun {
            len,
            color: Hsla {
                h: len as f32 / 10.0,
                s: 0.5,
                l: 0.5,
                a: 1.0,
            },
            background_color: Some(black()),
            underline: None,
            strikethrough: None,
        })
        .collect();
    let line = make_shaped_line(
        "abcdef",
        &[(0, 5.0), (0, 5.0), (2, 15.0), (4, 25.0), (5, 35.0)],
        45.0,
        &decorations,
    );
    for first in 0..=line.len() {
        for second in first..=line.len() {
            let mut cursor = line.cursor();
            let mut remainder = line.clone();
            let mut previous_boundary = 0;
            let mut total_width = px(0.0);
            let mut text = String::new();
            for boundary in [first, second, line.len(), line.len()] {
                let (expected, rest) = remainder.split_at(boundary - previous_boundary);
                let actual = cursor.take_until(boundary);
                assert_eq!(actual.text, expected.text);
                assert_eq!(actual.len(), expected.len());
                assert_eq!(actual.width(), expected.width());
                assert_eq!(actual.runs.len(), expected.runs.len());
                for (actual, expected) in actual.runs.iter().zip(&expected.runs) {
                    assert_eq!(actual.font_id, expected.font_id);
                    assert_eq!(actual.glyphs.len(), expected.glyphs.len());
                    for (actual, expected) in actual.glyphs.iter().zip(&expected.glyphs) {
                        assert_eq!(actual.id, expected.id);
                        assert_eq!(actual.index, expected.index);
                        assert_eq!(actual.position, expected.position);
                    }
                }
                assert_eq!(actual.decoration_runs.len(), expected.decoration_runs.len());
                for (actual, expected) in
                    actual.decoration_runs.iter().zip(&expected.decoration_runs)
                {
                    assert_eq!(actual.len, expected.len);
                    assert_eq!(actual.color, expected.color);
                    assert_eq!(actual.background_color, expected.background_color);
                }
                total_width += actual.width();
                text.push_str(&actual.text);
                remainder = rest;
                previous_boundary = boundary;
            }
            assert_eq!(total_width, line.width());
            assert_eq!(text, line.text.as_ref());
        }
    }
}

#[test]
fn test_cursor_empty_chunks_and_repeated_boundaries() {
    let line = make_shaped_line("ab", &[(0, 5.0), (1, 15.0)], 20.0, &[]);
    let mut cursor = line.cursor();
    assert_eq!(cursor.take_until(0).text.as_ref(), "");
    assert_eq!(cursor.take_until(0).text.as_ref(), "");
    assert_eq!(cursor.take_until(1).text.as_ref(), "a");
    assert_eq!(cursor.take_until(2).text.as_ref(), "b");
    assert_eq!(cursor.take_until(2).text.as_ref(), "");
    let empty = make_shaped_line("", &[], 0.0, &[]);
    let piece = empty.cursor().take_until(0);
    assert!(piece.text.is_empty());
    assert!(piece.runs.is_empty());
    assert_eq!(piece.width(), px(0.0));
}

#[test]
fn test_cursor_rejects_invalid_boundaries() {
    let line = make_shaped_line("é", &[(0, 0.0)], 10.0, &[]);
    let mut cursor = line.cursor();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            cursor.take_until(1);
        }))
        .is_err()
    );
    let mut cursor = line.cursor();
    cursor.take_until(2);
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            cursor.take_until(0);
        }))
        .is_err()
    );
    let mut cursor = line.cursor();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            cursor.take_until(3);
        }))
        .is_err()
    );
}
