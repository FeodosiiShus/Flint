use super::HighlightedText;

#[test]
fn test_first_line_preview_with_out_of_bounds_highlight() {
    // A highlight starting inside a multi-byte character (or past the first
    // line) must not panic when slicing the preview text.
    let highlighted = HighlightedText {
        text: "\u{a0}\u{a0}\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{1f600} word\nsecond line"
            .into(),
        highlights: vec![(3..5, gpui::HighlightStyle::default())],
    };
    let (preview, has_more) = highlighted.first_line_preview();
    assert!(has_more);
    assert!(preview.text.starts_with("\u{43f}"));

    let highlighted = HighlightedText {
        text: "word \u{1f600} more\nnext".into(),
        highlights: vec![(100..120, gpui::HighlightStyle::default())],
    };
    let (preview, has_more) = highlighted.first_line_preview();
    assert!(has_more);
    assert_eq!(preview.text.as_ref(), "word \u{1f600} more");
}
