use gpui::{TestAppContext, size};
use ui::prelude::*;

use crate::{
    CodeBlockRenderer, CopyButtonVisibility, Markdown, MarkdownElement, MarkdownOptions,
    MarkdownStyle,
};

fn ensure_theme_initialized(cx: &mut TestAppContext) {
    cx.update(|cx| {
        if !cx.has_global::<settings::SettingsStore>() {
            settings::init(cx);
        }
        if !cx.has_global::<theme::GlobalTheme>() {
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        }
    });
}

use crate::WrapButtonVisibility;

fn render_html_markdown_text(markdown: &str, cx: &mut TestAppContext) -> crate::RenderedText {
    struct TestWindow;

    impl Render for TestWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    ensure_theme_initialized(cx);

    let (_, cx) = cx.add_window_view(|_, _| TestWindow);
    let markdown = cx.new(|cx| {
        Markdown::new_with_options(
            markdown.to_string().into(),
            None,
            None,
            MarkdownOptions {
                parse_html: true,
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
    let (rendered, _) = cx.draw(
        Default::default(),
        size(px(600.0), px(600.0)),
        |_window, _cx| {
            MarkdownElement::new(markdown, MarkdownStyle::default()).code_block_renderer(
                CodeBlockRenderer::Default {
                    copy_button_visibility: CopyButtonVisibility::Hidden,
                    wrap_button_visibility: WrapButtonVisibility::Hidden,
                    border: false,
                },
            )
        },
    );
    rendered.text
}

fn render_markdown_text(markdown: &str, cx: &mut TestAppContext) -> crate::RenderedText {
    struct TestWindow;

    impl Render for TestWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    ensure_theme_initialized(cx);

    let (_, cx) = cx.add_window_view(|_, _| TestWindow);
    let markdown = cx.new(|cx| Markdown::new(markdown.to_string().into(), None, None, cx));
    cx.run_until_parked();
    let (rendered, _) = cx.draw(
        Default::default(),
        size(px(600.0), px(600.0)),
        |_window, _cx| {
            MarkdownElement::new(markdown, MarkdownStyle::default()).code_block_renderer(
                CodeBlockRenderer::Default {
                    copy_button_visibility: CopyButtonVisibility::Hidden,
                    wrap_button_visibility: WrapButtonVisibility::Hidden,
                    border: false,
                },
            )
        },
    );
    rendered.text
}

#[test]
fn list_item_prefixes_at_any_depth() {
    for (order, ordered, depth, expected) in [
        (1, true, 0, "1. "),
        (27, true, 0, "27. "),
        (1, true, 1, "A. "),
        (26, true, 1, "Z. "),
        (27, true, 1, "A. "),
        (1, true, 2, "a. "),
        (53, true, 9, "a. "),
        (1, false, 0, "• "),
        (1, false, 1, "◦ "),
        (1, false, 99, "⁃ "),
    ] {
        assert_eq!(
            super::html_list_item_prefix(order, ordered, depth),
            expected,
            "{order} {ordered} {depth}"
        );
    }
}

#[gpui::test]
fn test_html_block_rendering_smoke(cx: &mut TestAppContext) {
    let rendered = render_markdown_text(
        "<h1>Hello</h1><blockquote><p>world</p></blockquote><ul><li>item</li></ul>",
        cx,
    );

    let rendered_lines = rendered
        .lines
        .iter()
        .map(|line| line.layout.wrapped_text())
        .collect::<Vec<_>>();

    assert_eq!(
        rendered_lines.concat().replace('\n', ""),
        "<h1>Hello</h1><blockquote><p>world</p></blockquote><ul><li>item</li></ul>"
    );
}

#[gpui::test]
fn test_html_block_rendering_can_be_enabled(cx: &mut TestAppContext) {
    struct TestWindow;

    impl Render for TestWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    ensure_theme_initialized(cx);

    let (_, cx) = cx.add_window_view(|_, _| TestWindow);
    let markdown = cx.new(|cx| {
        Markdown::new_with_options(
            "<h1>Hello</h1><blockquote><p>world</p></blockquote><ul><li>item</li></ul>".into(),
            None,
            None,
            MarkdownOptions {
                parse_html: true,
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
    let (rendered, _) = cx.draw(
        Default::default(),
        size(px(600.0), px(600.0)),
        |_window, _cx| {
            MarkdownElement::new(markdown, MarkdownStyle::default()).code_block_renderer(
                CodeBlockRenderer::Default {
                    copy_button_visibility: CopyButtonVisibility::Hidden,
                    wrap_button_visibility: WrapButtonVisibility::Hidden,
                    border: false,
                },
            )
        },
    );

    let rendered_lines = rendered
        .text
        .lines
        .iter()
        .map(|line| line.layout.wrapped_text())
        .collect::<Vec<_>>();

    assert_eq!(rendered_lines[0], "Hello");
    assert_eq!(rendered_lines[1], "world");
    assert!(rendered_lines.iter().any(|line| line.contains("item")));
}

#[gpui::test]
fn test_html_table_with_maximal_spans_still_renders_cell_text(cx: &mut TestAppContext) {
    for html in [
        format!(
            "<table><tr><td colspan=\"{}\">a</td></tr></table>",
            usize::MAX
        ),
        format!(
            "<table><tr><td rowspan=\"{}\">a</td></tr></table>",
            usize::MAX
        ),
        format!(
            "<table><tr><td colspan=\"{0}\">a</td><td colspan=\"{0}\">b</td></tr></table>",
            usize::MAX
        ),
    ] {
        let rendered = render_html_markdown_text(&html, cx);
        let text: String = rendered
            .lines
            .iter()
            .map(|line| line.layout.wrapped_text())
            .collect();
        assert!(
            text.contains('a'),
            "cell text should render for {html:?}; got: {text:?}"
        );
    }
}

#[gpui::test]
fn test_html_table_with_maximal_spans_still_renders_following_cells(cx: &mut TestAppContext) {
    let maximal = usize::MAX.to_string();
    for html in [
        format!("<table><tr><td colspan=\"{maximal}\">a</td><td>b</td></tr></table>"),
        format!(
            "<table><tr><td rowspan=\"{maximal}\">a</td><td>x</td></tr>\
             <tr><td>b</td></tr></table>"
        ),
    ] {
        let rendered = render_html_markdown_text(&html, cx);
        let text: String = rendered
            .lines
            .iter()
            .map(|line| line.layout.wrapped_text())
            .collect();
        assert!(
            text.contains('a') && text.contains('b'),
            "cells around a maximal span should render for {html:?}; got: {text:?}"
        );
    }
}

#[gpui::test]
fn html_table_with_oversized_spans_and_unicode_text_renders(cx: &mut TestAppContext) {
    let source = "<table><tr><th>заголовок 💡</th><th>колонка</th></tr>\
                  <tr><td rowspan=\"99\">ещё</td><td>ячейка</td></tr>\
                  <tr><td>низ</td></tr></table>";
    let rendered = render_html_markdown_text(source, cx);
    let text = rendered
        .lines
        .iter()
        .map(|line| line.layout.wrapped_text())
        .collect::<Vec<_>>()
        .concat();
    assert!(text.contains("заголовок 💡"), "{text:?}");
    assert!(text.contains("ячейка"), "{text:?}");
    assert!(text.contains("ещё"), "{text:?}");
    assert!(text.contains("низ"), "{text:?}");
}
