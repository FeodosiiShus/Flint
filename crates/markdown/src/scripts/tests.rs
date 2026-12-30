use std::ops::Range;

use gpui::{AppContext as _, TestAppContext};

use crate::{
    Markdown, MarkdownStyle,
    tests::{ensure_theme_initialized, render_markdown_entity_in_view},
};

/// What a finished or still growing message draws, and what selecting all of it copies, with
/// `highlighted` marked as a search marks it.
fn drawn(
    source: &str,
    is_answer: bool,
    highlighted: Option<Range<usize>>,
    cx: &mut TestAppContext,
) -> (String, String) {
    ensure_theme_initialized(cx);
    let text = source.to_string().into();
    let markdown = cx.new(|cx| {
        if is_answer {
            Markdown::new_answer(text, None, cx)
        } else {
            Markdown::new_sent(text, None, cx)
        }
    });
    cx.run_until_parked();
    if let Some(range) = highlighted {
        markdown.update(cx, |markdown, cx| {
            markdown.set_search_highlights(vec![range], Some(0), cx);
        });
    }
    let rendered =
        render_markdown_entity_in_view(markdown, MarkdownStyle::default(), None, None, cx);
    let shown = rendered
        .lines
        .iter()
        .map(|line| line.layout.wrapped_text())
        .collect::<Vec<_>>()
        .join("\n");
    (shown, rendered.text_for_range(0..source.len()))
}

#[gpui::test]
fn raised_and_lowered_text_never_reads_as_plain_text(cx: &mut TestAppContext) {
    for (source, expected) in [
        ("H<sub>2</sub>O, x<sup>2</sup>", "H₂O, x²"),
        (
            "e<sup>-(n+1)</sup> a<sub>i</sub> é<sup>10</sup>é",
            "e⁻⁽ⁿ⁺¹⁾ aᵢ é¹⁰é",
        ),
        ("x<sup>q</sup> a<sub>bc</sub> é", "x^(q) a_(bc) é"),
        ("x<sup>**2**</sup>", "x^(2)"),
        ("- x<sup>2</sup>", "x²"),
        ("## m<sup>3</sup>", "m³"),
        ("| a |\n|---|\n| m<sup>2</sup> |", "a\nm²"),
        ("<p>H<sub>2</sub>O and x<sup>q</sup></p>", "H₂O and x^(q)"),
    ] {
        let (shown, copied) = drawn(source, true, None, cx);
        assert_eq!(shown.trim(), expected, "{source:?}");
        assert_eq!(copied.trim(), expected, "{source:?}");
    }
    assert_eq!(drawn("x<sup>2", true, None, cx).0.trim(), "x<sup>2");
    assert_eq!(
        drawn("x<sup>2</sup>", false, None, cx).0.trim(),
        "x<sup>2</sup>"
    );
}

#[gpui::test]
fn a_match_inside_raised_text_is_marked_where_it_stands(cx: &mut TestAppContext) {
    let source = "x<sup>2n</sup> then é";
    for (start, _) in source.match_indices(['2', 'n']) {
        let (shown, _) = drawn(source, true, Some(start..start + 1), cx);
        assert_eq!(shown.trim(), "x²ⁿ then é", "{start}");
    }
}
