#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
use merge_diff::{LineOffsets, LineTexts};

#[test]
fn line_offsets_and_line_texts_tolerate_out_of_range_lines() {
    let offsets = LineOffsets::new("a\nb\n");
    assert_eq!(offsets.line_count(), 3);
    assert_eq!(offsets.text_length(), 4);
    assert_eq!(offsets.line_start(99), 4);
    assert_eq!(offsets.line_end(99, false), 4);
    assert_eq!(offsets.line_end(99, true), 4);
    assert_eq!(offsets.lines_range(99, 99, false), (4, 4));
    assert_eq!(offsets.lines_range(1, 99, false), (2, 4));
    assert_eq!(offsets.lines_range(99, 100, true), (4, 4));

    let texts = LineTexts::new("a\nb\n");
    assert_eq!(texts.lines_content(0, 2), "a\nb");
    assert_eq!(texts.lines_content(99, 100), "");
    assert_eq!(texts.lines_content(2, 99), "");
    assert_eq!(offsets.line_start(3), 4);
    assert_eq!(offsets.lines_range(3, 99, false), (4, 4));
    assert_eq!(texts.lines_content(3, 99), "");
}
