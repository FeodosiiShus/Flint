use super::wrap_tokens::apply_force_width_to_layout;
use super::*;
use crate::GlyphId;

fn glyph_at(x: f32, index: usize) -> ShapedGlyph {
    ShapedGlyph {
        id: GlyphId(0),
        position: point(px(x), px(0.)),
        index,
        is_emoji: false,
        is_rtl: false,
    }
}

fn make_layout(glyphs: Vec<ShapedGlyph>) -> LineLayout {
    LineLayout {
        font_size: px(16.),
        width: px(100.),
        ascent: px(12.),
        descent: px(4.),
        runs: vec![ShapedRun {
            font_id: FontId(0),
            glyphs,
        }],
        len: 0,
    }
}

fn glyph_at_rtl(x: f32, index: usize) -> ShapedGlyph {
    ShapedGlyph {
        is_rtl: true,
        ..glyph_at(x, index)
    }
}

fn laid_out(glyphs: Vec<ShapedGlyph>, len: usize) -> LineLayout {
    LineLayout {
        width: px(100.),
        runs: vec![ShapedRun {
            font_id: FontId(0),
            glyphs,
        }],
        len,
        ..LineLayout::default()
    }
}

#[test]
fn test_x_for_index_at_end_of_trailing_rtl_run() {
    // `RTL: ` then Hebrew in logical order, stored visually: the last
    // logical character is the first glyph of the trailing segment, so
    // the end boundary is that segment's left edge, not its right side.
    let layout = laid_out(
        vec![
            glyph_at(0., 0),
            glyph_at(10., 1),
            glyph_at(20., 2),
            glyph_at(30., 3),
            glyph_at(40., 4),
            glyph_at_rtl(50., 9),
            glyph_at_rtl(60., 7),
            glyph_at_rtl(70., 5),
        ],
        11,
    );
    assert_eq!(layout.x_for_index(11), px(50.));
    assert_eq!(layout.x_for_index(100), px(50.));
    let (left, right) = layout.split_at(11);
    assert_eq!(left.width, px(50.));
    assert_eq!(right.width, px(50.));
}

#[test]
fn test_x_for_index_at_end_of_single_trailing_rtl_glyph() {
    // One RTL glyph has no descending neighbour; the direction the
    // shaper recorded is the only thing that can place its end boundary.
    let layout = laid_out(
        vec![glyph_at(0., 0), glyph_at(10., 1), glyph_at_rtl(20., 2)],
        4,
    );
    assert_eq!(layout.x_for_index(4), px(20.));
}

#[test]
fn test_x_for_index_at_end_of_ltr_line_is_width() {
    let layout = laid_out(vec![glyph_at(0., 0), glyph_at(10., 1)], 2);
    assert_eq!(layout.x_for_index(2), px(100.));
}

fn glyph_x_positions(layout: &LineLayout) -> Vec<f32> {
    layout.runs[0]
        .glyphs
        .iter()
        .map(|g| f32::from(g.position.x))
        .collect()
}

#[test]
fn test_force_width_latin_unchanged() {
    let cell_width = px(8.);
    let mut layout = make_layout(vec![glyph_at(0., 0), glyph_at(8., 1), glyph_at(16., 2)]);

    apply_force_width_to_layout(&mut layout, cell_width);

    let positions = glyph_x_positions(&layout);
    assert_eq!(positions, vec![0., 8., 16.]);
}

#[test]
fn test_force_width_combining_marks_not_advanced() {
    let cell_width = px(8.);
    // Simulates Thai "กี" — base consonant at x=0, combining vowel also at x=0
    let mut layout = make_layout(vec![
        glyph_at(0., 0), // ก (base)
        glyph_at(0., 3), // ี (combining mark, same x)
    ]);

    apply_force_width_to_layout(&mut layout, cell_width);

    let positions = glyph_x_positions(&layout);
    assert_eq!(positions, vec![0., 0.]);
}

#[test]
fn test_force_width_base_after_combining_mark() {
    let cell_width = px(8.);
    let mut layout = make_layout(vec![glyph_at(0., 0), glyph_at(0., 3), glyph_at(8., 6)]);

    apply_force_width_to_layout(&mut layout, cell_width);

    let positions = glyph_x_positions(&layout);
    assert_eq!(positions, vec![0., 0., 8.]);
}

#[test]
fn test_force_width_multiple_combining_marks() {
    let cell_width = px(8.);
    // Simulates "ก้" — base + vowel + tone mark (two combining marks stacked)
    let mut layout = make_layout(vec![
        glyph_at(0., 0), // ก (base)
        glyph_at(0., 3), // vowel (combining)
        glyph_at(0., 6), // tone mark (combining)
        glyph_at(8., 9), // next base
    ]);

    apply_force_width_to_layout(&mut layout, cell_width);

    let positions = glyph_x_positions(&layout);
    assert_eq!(positions, vec![0., 0., 0., 8.]);
}

#[test]
fn test_force_width_corrects_drifted_base_positions() {
    let cell_width = px(8.);
    // Font metrics don't perfectly match cell grid — glyphs drift >1px from cell boundary
    let mut layout = make_layout(vec![
        glyph_at(0.5, 0),  // within 1px tolerance, kept as-is
        glyph_at(10.2, 1), // >1px off from 8.0, corrected
        glyph_at(19.8, 2), // >1px off from 16.0, corrected
    ]);

    apply_force_width_to_layout(&mut layout, cell_width);

    let positions = glyph_x_positions(&layout);
    assert_eq!(positions, vec![0.5, 8., 16.]);
}

#[test]
fn test_force_width_combining_mark_after_within_tolerance_base() {
    let cell_width = px(8.);
    // Base glyph is within 1px of grid so it keeps its shaped position.
    // The combining mark must align to the base's actual position, not the grid slot.
    let mut layout = make_layout(vec![glyph_at(0.5, 0), glyph_at(0.5, 3)]);

    apply_force_width_to_layout(&mut layout, cell_width);

    let positions = glyph_x_positions(&layout);
    assert_eq!(positions, vec![0.5, 0.5]);
}
