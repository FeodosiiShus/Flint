use super::*;
use gpui::{
    AppContext as _, Background, Bounds, Context, Empty, InteractiveElement as _, IntoElement,
    Modifiers, ParentElement as _, Render, Subscription, TestAppContext, UpdateGlobal as _,
    VisualTestContext, div, point, size,
};
use markdown::{Markdown, MarkdownElement};
use settings::SettingsStore;
use std::path::{Path, PathBuf};

mod fitted_tables;
mod inline_code;
mod numbered_list_markers;
mod task_markers;
mod wide_tables;

struct EmptyWindow;

impl Render for EmptyWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

fn set_fonts(cx: &mut App, ui: (&str, f32), buffer: (&str, f32)) {
    SettingsStore::update_global(cx, |store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.theme.ui_font_family = Some(settings::FontFamilyName(ui.0.into()));
            settings.theme.ui_font_size = Some(ui.1.into());
            settings.theme.buffer_font_family = Some(settings::FontFamilyName(buffer.0.into()));
            settings.theme.buffer_font_size = Some(buffer.1.into());
        });
    });
}

#[gpui::test]
fn the_font_settings_reach_every_text_style(cx: &mut TestAppContext) {
    cx.update(|cx| {
        workspace::AppState::test(cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| EmptyWindow);
    cx.update(|window, cx| {
        let measure = |ui: (&str, f32), buffer: (&str, f32), cx: &mut App| {
            set_fonts(cx, ui, buffer);
            let ui_font = ui.0;
            let buffer_font = buffer.0;
            for text in [AgentText::Body, AgentText::Caption] {
                assert_eq!(text.font(cx).family.as_ref(), ui_font, "{text:?}");
            }
            assert_eq!(AgentText::Code.font(cx).family.as_ref(), buffer_font);
            let body = AgentText::Body.size(cx);
            assert_eq!(body, TextSize::Default.pixels(cx), "as every label");
            assert_eq!(AgentText::Code.size(cx), px(buffer.1));

            let markdown = markdown_style(AgentText::Body, window, cx);
            assert_eq!(markdown.base_text_style.font_family.as_ref(), ui_font);
            assert_eq!(markdown.base_text_style.font_size, body.into());
            assert_eq!(
                markdown.code_block.text.font_family.as_deref(),
                Some(buffer_font)
            );
            assert_eq!(
                markdown.code_block.text.font_size,
                Some(px(buffer.1).into())
            );
            assert_eq!(
                markdown.inline_code.font_family.as_deref(),
                Some(buffer_font)
            );
            assert_eq!(markdown.inline_code.font_size, Some(px(buffer.1).into()));
            let scale = body / HEADING_REFERENCE_FONT_SIZE;
            let metrics = markdown.heading_level_metrics.expect("heading metrics");
            let reference_metrics = [
                (px(22.), px(30.)),
                (px(18.), px(26.)),
                (px(16.), px(24.)),
                (px(15.), px(23.)),
                (px(15.), px(23.)),
                (px(15.), px(23.)),
            ];
            for (metric, (font_size, line_height)) in metrics.iter().zip(reference_metrics) {
                assert_eq!(metric.font_size, font_size * scale);
                assert_eq!(metric.line_height, line_height * scale);
            }
            assert!(
                metrics[5].font_size >= body,
                "headings are not smaller than the body"
            );
            let table_header_size = markdown
                .table_header_font_size
                .expect("a table header size");
            let table_header_line_height = markdown
                .table_header_line_height
                .expect("a table header line height");
            assert_eq!(table_header_size, px(13.) * scale);
            assert_eq!(table_header_line_height, px(20.) * scale);
            let inline_code_height = markdown.inline_code_height.expect("an inline code height");
            assert_eq!(
                inline_code_height,
                px(20.) * (AgentText::Code.size(cx) / INLINE_CODE_REFERENCE_FONT_SIZE)
            );
            let heading = markdown
                .heading_level_styles
                .as_ref()
                .and_then(|levels| levels.h1.as_ref())
                .and_then(|level| level.font_size)
                .expect("a heading size");
            let AbsoluteLength::Pixels(heading) = heading else {
                panic!("headings follow the body size, not the window's rem: {heading:?}");
            };
            assert!(heading > body);
            [
                body,
                AgentText::Caption.size(cx),
                heading,
                metrics[5].font_size,
                table_header_size,
                inline_code_height,
                AgentText::Code.size(cx),
                AgentText::Code.row_height(cx),
            ]
        };
        let small = measure(("Zed Sans", 14.), ("Zed Mono", 12.), cx);
        let large = measure(("Lilex", 20.), ("IBM Plex Sans", 18.), cx);
        for (small, large) in small.into_iter().zip(large) {
            assert!(large > small, "{small:?} did not grow: {large:?}");
        }
    });
}

const ANSWER_INSET: Pixels = px(16.);
const ANSWER_WIDTH: Pixels = px(768.);

struct AnswerView {
    markdown: Entity<Markdown>,
    _subscription: Subscription,
}

impl AnswerView {
    fn new(markdown: Entity<Markdown>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&markdown, |_, _, cx| cx.notify());
        Self {
            markdown,
            _subscription: subscription,
        }
    }
}

impl Render for AnswerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(15.));
        let style = markdown_style(AgentText::Message, window, cx);
        div().w(ANSWER_WIDTH).flex_none().px(ANSWER_INSET).child(
            div()
                .debug_selector(|| "answer-column".into())
                .w_full()
                .min_w_0()
                .child(MarkdownElement::new(self.markdown.clone(), style)),
        )
    }
}

fn init_answer(cx: &mut TestAppContext) {
    cx.update(|cx| {
        workspace::AppState::test(cx);
    });
    cx.update(|cx| {
        set_fonts(cx, ("Zed Sans", 15.), ("Zed Mono", 13.));
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.theme.buffer_line_height =
                    Some(settings::BufferLineHeight::Custom(22. / 13.));
            });
        });
    });
    cx.run_until_parked();
}

fn answer(cx: &mut TestAppContext, source: &str) -> Entity<Markdown> {
    init_answer(cx);
    let source = source.to_string();
    cx.new(|cx| Markdown::new(source.into(), None, None, cx))
}

fn answer_view(
    markdown: Entity<Markdown>,
) -> impl FnOnce(&mut Window, &mut Context<AnswerView>) -> AnswerView {
    move |_, cx| AnswerView::new(markdown, cx)
}

fn show_answer(markdown: Entity<Markdown>, cx: &mut TestAppContext) -> &mut VisualTestContext {
    let (_, cx) = cx.add_window_view(answer_view(markdown));
    cx.simulate_resize(size(px(900.), px(1200.)));
    cx.run_until_parked();
    cx
}

fn selector_bounds(cx: &mut VisualTestContext, selector: &str) -> Bounds<Pixels> {
    cx.debug_bounds_with_prefix(selector)
        .into_iter()
        .find(|(name, _)| name == selector)
        .map(|(_, bounds)| bounds)
        .unwrap_or_else(|| panic!("{selector} is painted"))
}

fn unscaled_bounds(bounds: Bounds<gpui::ScaledPixels>, scale_factor: f32) -> Bounds<Pixels> {
    Bounds::new(
        point(
            px(bounds.origin.x.as_f32() / scale_factor),
            px(bounds.origin.y.as_f32() / scale_factor),
        ),
        size(
            px(bounds.size.width.as_f32() / scale_factor),
            px(bounds.size.height.as_f32() / scale_factor),
        ),
    )
}

#[track_caller]
fn assert_close(actual: Pixels, expected: Pixels, what: &str) {
    assert!(
        (actual.as_f32() - expected.as_f32()).abs() <= 0.5,
        "{what}: {actual:?} is not {expected:?}"
    );
}

fn answer_style(cx: &mut VisualTestContext) -> MarkdownStyle {
    cx.update(|window, cx| markdown_style(AgentText::Message, window, cx))
}

fn code_block_inner_bounds(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds_with_prefix("markdown-code-block-")
        .into_iter()
        .find(|(name, _)| !name.starts_with("markdown-code-block-fold-"))
        .map(|(_, bounds)| bounds)
        .expect("the code block")
}

fn code_block_bounds(
    cx: &mut VisualTestContext,
    fill: Hsla,
    inner: Bounds<Pixels>,
) -> (Bounds<Pixels>, Pixels, Pixels, Pixels, Pixels) {
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let quad = window
            .painted_quads()
            .into_iter()
            .find(|quad| {
                let bounds = unscaled_bounds(quad.bounds, scale);
                quad.background == Background::from(fill)
                    && bounds.intersects(&inner)
                    && bounds.size.width > px(500.)
            })
            .expect("the code block fill is painted");
        let bounds = unscaled_bounds(quad.bounds, scale);
        let edge = |width: gpui::ScaledPixels| px(width.as_f32() / scale);
        (
            bounds,
            edge(quad.border_widths.left),
            edge(quad.border_widths.top),
            edge(quad.border_widths.right),
            edge(quad.border_widths.bottom),
        )
    })
}

fn long_code_source(lines: usize) -> String {
    let body = (1..=lines)
        .map(|line| format!("let line_{line} = {line};"))
        .collect::<Vec<_>>()
        .join("\n");
    format!("```\n{body}\n```\n")
}

#[gpui::test]
fn an_answer_heading_measures_its_line_and_gaps(cx: &mut TestAppContext) {
    let source = "## Safe updates\n\nThese build on all three systems.\n\n### Checks\n\nThe build and the tests.\n\nAnother paragraph after.";
    let markdown = answer(cx, source);
    let cx = show_answer(markdown, cx);

    let style = answer_style(cx);
    assert_eq!(
        style.heading_level_metrics,
        Some([
            HeadingLevelMetrics {
                font_size: px(22.),
                line_height: px(30.),
            },
            HeadingLevelMetrics {
                font_size: px(18.),
                line_height: px(26.),
            },
            HeadingLevelMetrics {
                font_size: px(16.),
                line_height: px(24.),
            },
            HeadingLevelMetrics {
                font_size: px(15.),
                line_height: px(23.),
            },
            HeadingLevelMetrics {
                font_size: px(15.),
                line_height: px(23.),
            },
            HeadingLevelMetrics {
                font_size: px(15.),
                line_height: px(23.),
            },
        ])
    );
    assert_eq!(style.heading_gap_before, Some(px(20.)));
    assert_eq!(style.heading_gap_after, Some(px(8.)));
    assert_eq!(style.heading_border_color, None);
    assert_eq!(style.paragraph_spacing, px(12.));

    let column = selector_bounds(cx, "answer-column");
    let first = selector_bounds(
        cx,
        &format!(
            "markdown-heading-{}",
            source.find("## ").expect("first heading")
        ),
    );
    let first_body = selector_bounds(
        cx,
        &format!(
            "markdown-paragraph-{}",
            source.find("These build").expect("first paragraph")
        ),
    );
    let second = selector_bounds(
        cx,
        &format!(
            "markdown-heading-{}",
            source.find("### ").expect("second heading")
        ),
    );
    let second_body = selector_bounds(
        cx,
        &format!(
            "markdown-paragraph-{}",
            source.find("The build").expect("second paragraph")
        ),
    );
    let third_body = selector_bounds(
        cx,
        &format!(
            "markdown-paragraph-{}",
            source.find("Another paragraph").expect("third paragraph")
        ),
    );

    assert_close(
        first.top(),
        column.top(),
        "the first heading starts the answer",
    );
    assert_close(first.size.height, px(26.), "the second level line");
    assert_close(first_body.top() - first.bottom(), px(8.), "below a heading");
    assert_close(
        second.top() - first_body.bottom(),
        px(20.),
        "above a heading",
    );
    assert_close(second.size.height, px(24.), "the third level line");
    assert_close(
        second_body.top() - second.bottom(),
        px(8.),
        "below the next heading",
    );
    assert_close(
        third_body.top() - second_body.bottom(),
        px(12.),
        "between paragraphs",
    );
}

#[gpui::test]
fn an_answer_table_has_an_open_head_and_rows(cx: &mut TestAppContext) {
    let source = "| Crate | Files |\n| --- | ---: |\n| cocoa | 1 |\n\nAfter the table.";
    let markdown = answer(cx, source);
    let cx = show_answer(markdown, cx);

    let style = answer_style(cx);
    assert_eq!(style.table_outline_width, px(0.));
    assert!(!style.table_cell_borders);
    assert!(!style.table_row_stripes);
    assert_eq!(
        style.table_header_background,
        Some(gpui::transparent_black())
    );
    assert_eq!(style.table_column_gap, px(24.));
    assert_eq!(style.table_header_font_size, Some(px(13.)));
    assert_eq!(style.table_header_line_height, Some(px(20.)));
    assert_eq!(style.table_header_font_weight, FontWeight::NORMAL);
    assert_eq!(style.table_cell_padding, point(px(0.), px(6.)));

    let table = selector_bounds(cx, "markdown_table");
    let head = selector_bounds(cx, "markdown_table_header_cell_0");
    let head_0 = selector_bounds(cx, "markdown_table_header_content_0");
    let head_1 = selector_bounds(cx, "markdown_table_header_content_1");
    let row = selector_bounds(cx, "markdown_table_cell_0_0");
    let after = selector_bounds(
        cx,
        &format!(
            "markdown-paragraph-{}",
            source
                .find("After the table")
                .expect("paragraph after the table")
        ),
    );

    assert_close(
        head_0.left(),
        table.left(),
        "the first letter at the answer edge",
    );
    assert_close(head_1.left() - head_0.right(), px(24.), "between columns");
    assert_close(head.size.height, px(32.), "the head height");
    assert_close(row.size.height, px(35.), "the row height");
    assert_close(row.top(), head.bottom(), "the row under the head");
    assert_close(after.top() - table.bottom(), px(12.), "below the table");

    cx.update(|window, cx| {
        let scale = window.scale_factor();
        let quads = window.painted_quads();
        let separator = ui::separator_color(cx);
        let title_bar = cx.theme().colors().title_bar_background;
        let panel = cx.theme().colors().panel_background;
        let border = cx.theme().colors().border;
        for quad in quads {
            let bounds = unscaled_bounds(quad.bounds, scale);
            if !bounds.intersects(&table) {
                continue;
            }
            assert!(
                quad.background != Background::from(title_bar),
                "no fill in the head"
            );
            assert!(
                quad.background != Background::from(panel),
                "no stripe in the rows"
            );
            assert!(
                !(quad.border_color == border
                    && (quad.border_widths.left.as_f32() > 0.
                        || quad.border_widths.top.as_f32() > 0.
                        || quad.border_widths.right.as_f32() > 0.
                        || quad.border_widths.bottom.as_f32() > 0.)),
                "no cell borders"
            );
        }
        assert!(
            window.painted_quads().iter().any(|quad| {
                let bounds = unscaled_bounds(quad.bounds, scale);
                quad.border_color == separator
                    && bounds.intersects(&head)
                    && (quad.border_widths.bottom.as_f32() / scale - 1.).abs() <= 0.1
            }),
            "a line under the heading"
        );
    });
}

#[gpui::test]
fn an_answer_list_marks_two_levels(cx: &mut TestAppContext) {
    let source = "- first\n- second\n  - nested\n\nAfter the list.";
    let markdown = answer(cx, source);
    let cx = show_answer(markdown, cx);

    let style = answer_style(cx);
    assert_eq!(style.list_indent, px(0.));
    assert_eq!(style.list_marker_width, Some(px(24.)));
    assert_eq!(style.list_level_two_marker.as_deref(), Some("\u{25e6}"));
    let muted = cx.update(|_, cx| cx.theme().colors().text_muted);
    assert_eq!(style.list_marker_color, Some(muted));

    let column = selector_bounds(cx, "answer-column");
    let items = cx.debug_bounds_with_prefix("markdown-list-item-");
    let markers = cx.debug_bounds_with_prefix("markdown-list-marker-");
    assert_eq!(items.len(), 3);
    assert_eq!(markers.len(), 3);

    let mut outer = items
        .iter()
        .filter(|(_, bounds)| (bounds.left().as_f32() - column.left().as_f32()).abs() <= 0.5)
        .map(|(_, bounds)| *bounds)
        .collect::<Vec<_>>();
    outer.sort_by(|left, right| left.top().as_f32().total_cmp(&right.top().as_f32()));
    assert_eq!(outer.len(), 2);
    let nested = items
        .iter()
        .map(|(_, bounds)| *bounds)
        .find(|bounds| (bounds.left().as_f32() - column.left().as_f32() - 24.).abs() <= 0.5)
        .expect("a nested item");
    for (_, marker) in &markers {
        assert_close(marker.size.width, px(24.), "the mark place");
        assert_close(marker.size.height, px(23.), "the mark line");
    }
    assert_close(outer[1].top() - outer[0].bottom(), px(4.), "between points");
    assert_close(
        nested.left() - column.left(),
        px(24.),
        "a list inside a list",
    );
    let list_bottom = items
        .iter()
        .map(|(_, bounds)| bounds.bottom().as_f32())
        .fold(f32::MIN, f32::max);
    let after = selector_bounds(
        cx,
        &format!(
            "markdown-paragraph-{}",
            source
                .find("After the list")
                .expect("paragraph after the list")
        ),
    );
    assert_close(after.top() - px(list_bottom), px(12.), "the list's room");
}

#[gpui::test]
fn an_answer_quote_has_a_thin_bar_and_indented_text(cx: &mut TestAppContext) {
    let source = "The notes say:\n\n> The type is no longer copied.\n";
    let markdown = answer(cx, source);
    let cx = show_answer(markdown, cx);

    let style = answer_style(cx);
    assert_eq!(style.block_quote_bar_width, px(2.));
    assert_eq!(style.block_quote_text_gap, px(12.));
    let (muted, bar_color) =
        cx.update(|_, cx| (cx.theme().colors().text_muted, ui::light_fill(0.18, cx)));
    assert_eq!(style.block_quote.color, Some(muted));
    assert_eq!(style.block_quote_border_color, bar_color);

    let quotes = cx.debug_bounds_with_prefix("markdown-quote-");
    assert_eq!(quotes.len(), 1);
    let quote = quotes[0].1;
    let intro = selector_bounds(cx, "markdown-paragraph-0");
    let quoted = selector_bounds(
        cx,
        &format!(
            "markdown-paragraph-{}",
            source.find("The type").expect("quoted paragraph")
        ),
    );
    assert_close(quote.top() - intro.bottom(), px(12.), "above the quote");
    assert_close(
        quoted.left() - quote.left(),
        px(14.),
        "the text beside the bar",
    );
    assert_close(quote.size.height, px(23.), "the quote line");
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let quad = window
            .painted_quads()
            .into_iter()
            .find(|quad| {
                let bounds = unscaled_bounds(quad.bounds, scale);
                (bounds.origin.x.as_f32() - quote.origin.x.as_f32()).abs() <= 0.5
                    && (bounds.origin.y.as_f32() - quote.origin.y.as_f32()).abs() <= 0.5
                    && quad.border_widths.left.as_f32() > 0.
            })
            .expect("the quote bar is painted");
        assert_close(
            px(quad.border_widths.left.as_f32() / scale),
            px(2.),
            "the bar width",
        );
        assert!(quad.border_color == bar_color);
    });
}

#[gpui::test]
fn an_answer_code_block_has_its_padding(cx: &mut TestAppContext) {
    let markdown = answer(cx, "```\nfn main() {}\n```\n");
    let cx = show_answer(markdown, cx);

    let style = answer_style(cx);
    assert_eq!(style.code_block_padding, Some(CODE_BLOCK_PADDING));
    assert_eq!(style.code_block_fold, Some(CODE_BLOCK_FOLD));

    let column = selector_bounds(cx, "answer-column");
    let inner = code_block_inner_bounds(cx);
    let fill = cx.update(|_, cx| ui::flat_card_fill(cx));
    let (outer, left, top, right, bottom) = code_block_bounds(cx, fill, inner);
    assert_close(outer.size.width, column.size.width, "the code block width");
    assert_close(outer.size.height, px(38.), "the code block with one line");
    assert_close(inner.size.height, px(22.), "the code line");
    assert_close(left, px(0.), "no border on the left");
    assert_close(top, px(0.), "no border above");
    assert_close(right, px(0.), "no border on the right");
    assert_close(bottom, px(0.), "no border below");
    assert_close(inner.left() - outer.left(), px(12.), "the left padding");
    assert_close(outer.right() - inner.right(), px(12.), "the right padding");
    assert_close(inner.top() - outer.top(), px(8.), "the top padding");
    assert_close(
        outer.bottom() - inner.bottom(),
        px(8.),
        "the bottom padding",
    );
}

#[gpui::test]
fn an_answer_long_code_block_folds_when_it_was_not_streamed(cx: &mut TestAppContext) {
    let markdown = answer(cx, &long_code_source(43));
    let cx = show_answer(markdown, cx);

    let folds = cx.debug_bounds_with_prefix("markdown-code-block-fold-");
    assert_eq!(folds.len(), 1);
    let fold = folds[0].1;
    assert_close(fold.size.height, px(28.), "the fold row");
    let folded_inner = code_block_inner_bounds(cx);
    assert_close(folded_inner.size.height, px(16. * 22.), "the folded lines");

    cx.simulate_click(fold.center(), Modifiers::default());
    cx.run_until_parked();
    let expanded_inner = code_block_inner_bounds(cx);
    assert_close(
        expanded_inner.size.height,
        px(43. * 22.),
        "the opened lines",
    );
    assert_eq!(
        cx.debug_bounds_with_prefix("markdown-code-block-fold-")
            .len(),
        1
    );
}

#[gpui::test]
fn a_streamed_answer_keeps_its_long_code_block_open(cx: &mut TestAppContext) {
    let markdown = answer(cx, &long_code_source(43));
    cx.update(|cx| markdown.update(cx, |markdown, cx| markdown.set_streaming(true, cx)));
    let cx = show_answer(markdown.clone(), cx);

    assert!(
        cx.debug_bounds_with_prefix("markdown-code-block-fold-")
            .is_empty(),
        "a streaming answer does not fold"
    );
    assert_close(
        code_block_inner_bounds(cx).size.height,
        px(43. * 22.),
        "the streaming lines",
    );

    cx.update(|_, cx| {
        markdown.update(cx, |markdown, cx| {
            markdown.set_streaming(false, cx);
            cx.notify();
        });
    });
    cx.run_until_parked();

    assert_close(
        code_block_inner_bounds(cx).size.height,
        px(43. * 22.),
        "the lines already shown stay open",
    );
    assert_eq!(
        cx.debug_bounds_with_prefix("markdown-code-block-fold-")
            .len(),
        1,
        "the fold row offers to hide the lines"
    );
}

#[gpui::test]
fn revealing_text_in_a_folded_code_block_opens_the_block(cx: &mut TestAppContext) {
    let source = long_code_source(43);
    let hidden_line = source.find("line_37").expect("a line below the fold");
    let markdown = answer(cx, &source);
    let cx = show_answer(markdown.clone(), cx);
    assert_close(
        code_block_inner_bounds(cx).size.height,
        px(16. * 22.),
        "the folded lines",
    );

    cx.update(|_, cx| {
        markdown.update(cx, |markdown, cx| {
            markdown.expand_code_block_at(hidden_line, cx);
        });
    });
    cx.run_until_parked();
    assert_close(
        code_block_inner_bounds(cx).size.height,
        px(43. * 22.),
        "the folded lines open for the reveal",
    );
}

#[gpui::test]
fn an_answer_link_underlines_only_under_the_mouse(cx: &mut TestAppContext) {
    let source = "[release notes](https://zed.dev)\n";
    let markdown = answer(cx, source);
    let cx = show_answer(markdown, cx);

    let style = answer_style(cx);
    assert_eq!(style.link_underline, LinkUnderline::OnHover);
    assert!(style.link.background_color.is_none());
    assert!(style.link.underline.is_some());
    let link_color = cx.update(|_, cx| ui::link_color(cx).opacity(0.5));

    cx.update(|window, _| {
        assert!(
            window.painted_underlines().is_empty(),
            "a link has no line at rest"
        );
    });
    let column = selector_bounds(cx, "answer-column");
    cx.simulate_mouse_move(
        point(column.left() + px(8.), px(11.)),
        None,
        Modifiers::default(),
    );
    cx.run_until_parked();
    cx.update(|window, _| {
        let underlines = window.painted_underlines();
        assert_eq!(underlines.len(), 1, "the line under the mouse");
        assert!(underlines[0].color == link_color);
    });
    cx.simulate_mouse_move(point(px(500.), px(500.)), None, Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, _| {
        assert!(
            window.painted_underlines().is_empty(),
            "the line goes away with the mouse"
        );
    });
}

fn rust_sources(directory: &Path, sources: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).expect("the crate's sources") {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            rust_sources(&path, sources);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            sources.push(path);
        }
    }
}

/// The text sizes a line sets by itself, which ignore the font settings.
fn fixed_text_size(line: &str) -> Option<&'static str> {
    let line = line.trim_start();
    if line.starts_with("//") {
        return None;
    }
    [
        ".text_size(px(",
        ".text_size(rems(",
        "font_size: px(",
        "font_size: rems(",
        "font_size: Some(px(",
        "font_size: Some(rems(",
        ".text_xs()",
        ".text_sm()",
        ".text_base()",
        ".text_lg()",
        ".text_xl()",
        ".text_2xl()",
        ".text_3xl()",
        "GLASS_TEXT_SIZE",
        "GLASS_LINE_HEIGHT",
    ]
    .into_iter()
    .find(|fixed| line.contains(fixed))
}

#[test]
fn no_source_sets_a_text_size_of_its_own() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut sources = Vec::new();
    rust_sources(&root, &mut sources);
    assert!(sources.len() > 10, "the sources are found");
    let mut found = Vec::new();
    for path in sources {
        if path.ends_with("text_style.rs") || path.ends_with("text_style/tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("a source file");
        for (index, line) in text.lines().enumerate() {
            if let Some(fixed) = fixed_text_size(line) {
                found.push(format!("{}:{}: {fixed}", path.display(), index + 1));
            }
        }
    }
    assert!(
        found.is_empty(),
        "take text sizes from `text_style::AgentText`:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_scan_finds_fixed_text_sizes() {
    for line in [
        "        .text_size(px(13.))",
        "font_size: px(13.).into(),",
        ".text_xs()",
    ] {
        assert!(fixed_text_size(line).is_some(), "{line}");
    }
    for line in ["// .text_xs()", ".text_size(AgentText::Code.size(cx))"] {
        assert!(fixed_text_size(line).is_none(), "{line}");
    }
}
