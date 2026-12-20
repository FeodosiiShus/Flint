use crate::element::inlay_hint_pill::{InlayHintPill, inlay_hint_font_size};
use crate::inlays::{Inlay, InlayContent, InlaySplice};
use crate::{Anchor, HighlightKey};
use gpui::{Hsla, Pixels, Rgba, px};
use project::InlayId;

fn rgba(r: f32, g: f32, b: f32) -> Rgba {
    Rgba { r, g, b, a: 1.0 }
}

#[test]
fn empty_splice_is_empty() {
    assert!(InlaySplice::default().is_empty());
}

#[test]
fn splice_with_removals_is_not_empty() {
    let splice = InlaySplice {
        to_remove: vec![InlayId::Hint(1)],
        to_insert: Vec::new(),
    };
    assert!(!splice.is_empty());
}

#[test]
fn splice_with_insertions_is_not_empty() {
    let splice = InlaySplice {
        to_remove: Vec::new(),
        to_insert: vec![Inlay::mock_hint(1, Anchor::Min, "x")],
    };
    assert!(!splice.is_empty());
}

#[test]
fn splice_with_both_removals_and_insertions_is_not_empty() {
    let splice = InlaySplice {
        to_remove: vec![InlayId::Color(2)],
        to_insert: vec![Inlay::color(1, Anchor::Min, rgba(0.0, 0.0, 0.0))],
    };
    assert!(!splice.is_empty());
}

#[test]
fn inlay_color_uses_color_id_and_position() {
    let inlay = Inlay::color(7, Anchor::Min, rgba(0.25, 0.5, 0.75));
    assert_eq!(inlay.id, InlayId::Color(7));
    assert_eq!(inlay.position, Anchor::Min);
    assert!(matches!(inlay.content, InlayContent::Color(_)));
}

#[test]
fn inlay_color_text_is_colored_square() {
    let inlay = Inlay::color(1, Anchor::Min, rgba(1.0, 0.0, 0.0));
    assert_eq!(inlay.text().to_string(), "◼");
}

#[test]
fn inlay_color_exposes_its_color() {
    let color = rgba(0.1, 0.2, 0.3);
    let inlay = Inlay::color(1, Anchor::Min, color);
    assert_eq!(inlay.get_color(), Some(Hsla::from(color)));
}

#[test]
fn inlay_debugger_uses_debugger_value_id() {
    let inlay = Inlay::debugger(4, Anchor::Min, "value");
    assert_eq!(inlay.id, InlayId::DebuggerValue(4));
    assert_eq!(inlay.position, Anchor::Min);
}

#[test]
fn inlay_debugger_exposes_text_and_no_color() {
    let inlay = Inlay::debugger(4, Anchor::Max, "42");
    assert_eq!(inlay.text().to_string(), "42");
    assert_eq!(inlay.get_color(), None);
}

#[test]
fn inlay_mock_hint_uses_hint_id_and_text() {
    let inlay = Inlay::mock_hint(9, Anchor::Min, "hint");
    assert_eq!(inlay.id, InlayId::Hint(9));
    assert_eq!(inlay.position, Anchor::Min);
    assert_eq!(inlay.text().to_string(), "hint");
    assert_eq!(inlay.get_color(), None);
}

#[test]
fn inlay_mock_hint_supports_multiline_text() {
    let inlay = Inlay::mock_hint(1, Anchor::Max, "first\nsecond");
    assert_eq!(inlay.text().to_string(), "first\nsecond");
}

#[test]
fn inlay_mock_hint_supports_empty_text() {
    let inlay = Inlay::mock_hint(1, Anchor::Min, "");
    assert_eq!(inlay.text().to_string(), "");
}

#[test]
fn inlay_mock_hint_id_reports_numeric_id() {
    let inlay = Inlay::mock_hint(12, Anchor::Min, "x");
    assert_eq!(inlay.id.id(), 12);
}

#[test]
fn inlay_color_id_reports_numeric_id() {
    let inlay = Inlay::color(15, Anchor::Min, rgba(0.0, 0.0, 0.0));
    assert_eq!(inlay.id.id(), 15);
}

#[test]
fn inlay_hint_pill_content_range_for_plain_text() {
    assert_eq!(InlayHintPill::content_range("abc"), 0..3);
}

#[test]
fn inlay_hint_pill_content_range_for_empty_text() {
    assert_eq!(InlayHintPill::content_range(""), 0..0);
}

#[test]
fn inlay_hint_pill_content_range_for_leading_spaces() {
    assert_eq!(InlayHintPill::content_range("  abc"), 2..5);
}

#[test]
fn inlay_hint_pill_content_range_for_trailing_spaces() {
    assert_eq!(InlayHintPill::content_range("abc  "), 0..3);
}

#[test]
fn inlay_hint_pill_content_range_for_surrounding_spaces() {
    assert_eq!(InlayHintPill::content_range("  abc  "), 2..5);
}

#[test]
fn inlay_hint_pill_content_range_for_only_spaces() {
    assert_eq!(InlayHintPill::content_range("   "), 3..3);
}

#[test]
fn inlay_hint_pill_content_range_keeps_internal_spaces() {
    assert_eq!(InlayHintPill::content_range("a  b"), 0..4);
}

#[test]
fn inlay_hint_pill_content_range_for_tabs_and_newlines() {
    assert_eq!(InlayHintPill::content_range("\n\t foo \n"), 3..6);
}

#[test]
fn inlay_hint_pill_content_range_for_unicode_text() {
    assert_eq!(InlayHintPill::content_range(" é "), 1..3);
}

#[test]
fn inlay_hint_pill_len_is_byte_length() {
    assert_eq!(InlayHintPill::new("abc", px(10.0)).len(), 3);
    assert_eq!(InlayHintPill::new("é", px(10.0)).len(), 2);
    assert_eq!(InlayHintPill::new("  x  ", px(10.0)).len(), 5);
    assert_eq!(InlayHintPill::new("", px(10.0)).len(), 0);
}

#[test]
fn inlay_hint_pill_width_adds_padding_and_margins() {
    assert_eq!(InlayHintPill::new("abc", px(0.0)).width(), px(16.0));
    assert_eq!(InlayHintPill::new("abc", px(10.0)).width(), px(26.0));
    assert_eq!(InlayHintPill::new("abc", px(24.0)).width(), px(40.0));
}

#[test]
fn inlay_hint_pill_width_ignores_leading_and_trailing_spaces() {
    assert_eq!(InlayHintPill::new(" title: ", px(24.0)).width(), px(40.0));
}

#[test]
fn inlay_hint_pill_width_is_zero_for_whitespace_only_text() {
    assert_eq!(InlayHintPill::new(" ", px(0.0)).width(), Pixels::ZERO);
    assert_eq!(InlayHintPill::new("   ", px(20.0)).width(), Pixels::ZERO);
    assert_eq!(InlayHintPill::new("", px(20.0)).width(), Pixels::ZERO);
}

#[test]
fn inlay_hint_pill_x_for_index_maps_plain_text() {
    let pill = InlayHintPill::new("ab", px(8.0));
    let advance: fn(usize) -> Pixels = |index| px(4.0) * index;
    assert_eq!(pill.x_for_index(0, advance), Pixels::ZERO);
    assert_eq!(pill.x_for_index(1, advance), px(10.0));
    assert_eq!(pill.x_for_index(2, advance), px(14.0));
    assert_eq!(pill.x_for_index(3, advance), px(14.0));
}

#[test]
fn inlay_hint_pill_x_for_index_maps_padded_text() {
    let pill = InlayHintPill::new(" ab ", px(8.0));
    let advance: fn(usize) -> Pixels = |index| px(4.0) * index;
    assert_eq!(pill.x_for_index(0, advance), Pixels::ZERO);
    assert_eq!(pill.x_for_index(1, advance), px(6.0));
    assert_eq!(pill.x_for_index(2, advance), px(10.0));
    assert_eq!(pill.x_for_index(3, advance), px(14.0));
    assert_eq!(pill.x_for_index(4, advance), px(14.0));
}

#[test]
fn inlay_hint_pill_x_for_index_is_zero_for_whitespace_only() {
    let pill = InlayHintPill::new("   ", px(20.0));
    let advance: fn(usize) -> Pixels = |index| px(4.0) * index;
    assert_eq!(pill.x_for_index(0, advance), Pixels::ZERO);
    assert_eq!(pill.x_for_index(1, advance), Pixels::ZERO);
    assert_eq!(pill.x_for_index(3, advance), Pixels::ZERO);
}

#[test]
fn inlay_hint_pill_closest_index_prefers_glyph_positions() {
    let pill = InlayHintPill::new("ab", px(8.0));
    let glyphs = [(0, px(0.0)), (1, px(4.0))];
    assert_eq!(pill.closest_index_for_x(px(5.0), glyphs), 0);
    assert_eq!(pill.closest_index_for_x(px(6.0), glyphs), 1);
}

#[test]
fn inlay_hint_pill_closest_index_falls_back_to_end() {
    let pill = InlayHintPill::new("ab", px(8.0));
    let glyphs = [(0, px(0.0)), (1, px(4.0))];
    assert_eq!(pill.closest_index_for_x(px(20.0), glyphs), 2);
}

#[test]
fn inlay_hint_pill_closest_index_handles_padding() {
    let pill = InlayHintPill::new(" ab ", px(8.0));
    let glyphs = [(0, px(0.0)), (1, px(4.0)), (2, px(8.0))];
    assert_eq!(pill.closest_index_for_x(px(5.0), glyphs), 1);
    assert_eq!(pill.closest_index_for_x(px(9.0), glyphs), 2);
    assert_eq!(pill.closest_index_for_x(px(13.0), glyphs), 3);
    assert_eq!(pill.closest_index_for_x(px(100.0), glyphs), 4);
}

#[test]
fn inlay_hint_pill_closest_index_for_whitespace_only_is_zero() {
    let pill = InlayHintPill::new("   ", px(0.0));
    let glyphs = [(0, px(0.0)), (1, px(4.0))];
    assert_eq!(pill.closest_index_for_x(px(10.0), glyphs), 0);
    assert_eq!(pill.closest_index_for_x(px(0.0), glyphs), 0);
}

#[test]
fn inlay_hint_pill_closest_index_with_zero_text_width_finds_end() {
    let pill = InlayHintPill::new("a", px(0.0));
    let glyphs = [(0, px(0.0))];
    assert_eq!(pill.closest_index_for_x(px(10.0), glyphs), 1);
}

#[test]
fn inlay_hint_font_size_is_one_pixel_smaller() {
    assert_eq!(inlay_hint_font_size(px(14.0)), px(13.0));
    assert_eq!(inlay_hint_font_size(px(24.0)), px(23.0));
    assert_eq!(inlay_hint_font_size(px(13.0)), px(12.0));
    assert_eq!(inlay_hint_font_size(px(100.0)), px(99.0));
}

#[test]
fn inlay_hint_font_size_has_one_pixel_minimum() {
    assert_eq!(inlay_hint_font_size(px(2.0)), px(1.0));
    assert_eq!(inlay_hint_font_size(px(1.0)), px(1.0));
    assert_eq!(inlay_hint_font_size(px(0.0)), px(1.0));
}

#[test]
fn inlay_hint_pill_equality_includes_text_configuration() {
    let left = InlayHintPill::new("abc", px(10.0));
    let same = InlayHintPill::new("abc", px(10.0));
    let other_text = InlayHintPill::new("ab", px(10.0));
    let other_width = InlayHintPill::new("abc", px(12.0));
    assert_eq!(left, same);
    assert_ne!(left, other_text);
    assert_ne!(left, other_width);
}

#[test]
fn inlay_content_color_and_text_are_distinct() {
    let color = Inlay::color(1, Anchor::Min, rgba(1.0, 1.0, 1.0));
    let text = Inlay::debugger(1, Anchor::Min, "◼");
    assert!(matches!(&color.content, InlayContent::Color(_)));
    assert!(matches!(&text.content, InlayContent::Text(_)));
    assert_ne!(color.get_color(), text.get_color());
}

#[test]
fn inlay_ids_from_different_sources_are_distinct() {
    let hint = Inlay::mock_hint(1, Anchor::Min, "x");
    let color = Inlay::color(1, Anchor::Min, rgba(0.0, 0.0, 0.0));
    let debugger = Inlay::debugger(1, Anchor::Min, "x");
    assert_ne!(hint.id, color.id);
    assert_ne!(hint.id, debugger.id);
    assert_ne!(color.id, debugger.id);
}

#[test]
fn inlay_highlight_key_tags_are_distinct() {
    assert_ne!(HighlightKey::Editor, HighlightKey::MatchingBracket);
    assert_ne!(
        HighlightKey::SemanticToken(1),
        HighlightKey::ColorizeBracket(1)
    );
}
