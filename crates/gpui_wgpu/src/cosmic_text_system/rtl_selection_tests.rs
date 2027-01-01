use super::tests::{layout_text, text_system};
use super::*;

/// The selection edges the editor asks for in `RTL: שלום עולם` must enclose
/// the Hebrew letters at the right end of their run: the boundary after the
/// final logical character is the left edge of the trailing right-to-left
/// run, not the right side of the line, and the first Hebrew letter `ש`
/// sits at the right end of the run rather than at its left edge.
#[test]
fn selection_of_hebrew_run_encloses_its_letters() -> Result<()> {
    let text_system = text_system()?;
    let text = "RTL: \u{05e9}\u{05dc}\u{05d5}\u{05dd} \u{05e2}\u{05d5}\u{05dc}\u{05dd}";
    let layout = layout_text(&text_system, text)?;

    // Byte offset of the first Hebrew letter (`ש`) in logical order.
    let start = "RTL: ".len();

    let glyphs: Vec<&gpui::ShapedGlyph> = layout.runs.iter().flat_map(|run| &run.glyphs).collect();

    // The glyph for `ש`: first letter logically, hence visually the last
    // glyph of the line (there is no trailing LTR text), at the right end.
    let shin_pos = glyphs
        .iter()
        .find(|glyph| glyph.index == start)
        .map(|glyph| glyph.position.x)
        .expect("first Hebrew letter is shaped");

    // Left edge of the Hebrew run: the visually leftmost Hebrew glyph.
    let run_left = glyphs
        .iter()
        .filter(|glyph| glyph.index >= start)
        .map(|glyph| glyph.position.x)
        .min()
        .expect("Hebrew run is shaped");

    // `ש` is at the right end of the run, not its left edge.
    assert!(
        shin_pos > run_left,
        "first Hebrew letter is not at the run's left edge"
    );

    // The boundary after the final logical character: on `main` the editor
    // asked `x_for_index` for the selection edges and this boundary was the
    // line width, so a selection touching the trailing RTL run was drawn at
    // the wrong side of the line (for the first letter alone, both edges
    // collapsed to the run's left edge above). It must be the left edge of
    // the trailing right-to-left run.
    let after_last = layout.x_for_index(text.len());
    assert_eq!(
        after_last, run_left,
        "boundary after the final character is the left edge of the trailing RTL run, \
         so the selection edges do not collapse to the right side of the line"
    );
    // The first Hebrew letter's slot ends at the line width (it is the last
    // visual glyph), well right of that boundary.
    assert!(shin_pos < layout.width);
    Ok(())
}
