use std::ops::Range;

use gpui::{
    AppContext as _, Context, HighlightStyle, IntoElement, Render, TestAppContext, Window, div, px,
    size,
};

use crate::{Markdown, MarkdownElement, MarkdownStyle};

struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// What a finished or still growing message draws, and what selecting all of it copies, with
/// `highlighted` marked as a search marks it.
fn drawn(
    source: &str,
    is_answer: bool,
    highlighted: Option<Range<usize>>,
    cx: &mut TestAppContext,
) -> (String, String) {
    cx.update(|cx| {
        if !cx.has_global::<settings::SettingsStore>() {
            let settings = settings::SettingsStore::test(cx);
            cx.set_global(settings);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        }
    });
    let (_, cx) = cx.add_window_view(|_, _| Nothing);
    let text = source.to_string().into();
    let markdown = cx.new(|cx| {
        if is_answer {
            Markdown::new_answer(text, None, cx)
        } else {
            Markdown::new_sent(text, None, cx)
        }
    });
    cx.run_until_parked();
    let length = source.len();
    let (rendered, _) = cx.draw(Default::default(), size(px(600.), px(600.)), |_, _| {
        let element = MarkdownElement::new(markdown, MarkdownStyle::default());
        element.text_highlights(highlighted.map(|range| (range, HighlightStyle::default())))
    });
    let shown = rendered
        .text
        .lines
        .iter()
        .map(|line| line.layout.wrapped_text())
        .collect::<Vec<_>>()
        .join("\n");
    (shown, rendered.text.text_for_range(0..length))
}

#[gpui::test]
fn raised_and_lowered_text_never_reads_as_plain_text(cx: &mut TestAppContext) {
    for (source, expected) in [
        ("H<sub>2</sub>O, x<sup>2</sup>", "H₂O, x²"),
        ("H~2~O, x^2^ and more", "H₂O, x² and more"),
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
    let source = "x<sup>2n</sup> and x^2^ then é";
    for (start, _) in source.match_indices(['2', 'n']) {
        let (shown, _) = drawn(source, true, Some(start..start + 1), cx);
        assert_eq!(shown.trim(), "x²ⁿ and x² then é", "{start}");
    }
}
