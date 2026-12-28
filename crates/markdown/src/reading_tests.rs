use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Bounds, Element, ElementId, GlobalElementId, Hitbox, IntoElement, Modifiers, Pixels,
    Point, Render, SharedString, TestAppContext, VisualTestContext, Window, point, px, size,
};

use super::*;

struct ReadingTestView {
    markdown: Entity<Markdown>,
    style: MarkdownStyle,
    padding: SharedString,
    rendered: Rc<RefCell<Option<RenderedText>>>,
}

impl Render for ReadingTestView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut element = MarkdownElement::new(self.markdown.clone(), self.style.clone())
            .code_block_renderer(CodeBlockRenderer::Default {
                copy_button_visibility: CopyButtonVisibility::Hidden,
                wrap_button_visibility: WrapButtonVisibility::Hidden,
                border: false,
            });
        element.reading_inline_code_padding_override = Some(self.padding.clone());
        CapturingMarkdownElement {
            markdown_element: element,
            rendered: self.rendered.clone(),
        }
    }
}

struct CapturingMarkdownElement {
    markdown_element: MarkdownElement,
    rendered: Rc<RefCell<Option<RenderedText>>>,
}

impl IntoElement for CapturingMarkdownElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for CapturingMarkdownElement {
    type RequestLayoutState = RenderedMarkdown;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        self.markdown_element.id()
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        self.markdown_element.source_location()
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, Self::RequestLayoutState) {
        self.markdown_element
            .request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        rendered: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.markdown_element
            .prepaint(id, inspector_id, bounds, rendered, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        rendered: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.markdown_element
            .paint(id, inspector_id, bounds, rendered, hitbox, window, cx);
        *self.rendered.borrow_mut() = Some(rendered.text.clone());
    }
}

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

fn reading_style() -> MarkdownStyle {
    let color = gpui::black();
    MarkdownStyle {
        reading: Some(ReadingStyle {
            list_indent: px(0.),
            list_item_spacing: px(6.),
            list_marker_width: px(24.),
            list_wide_marker_width: px(32.),
            table: ReadingTable {
                separator_color: color,
                header_fill: color,
                header_text_color: None,
                corner_radius: px(8.),
                min_wrap_width: Some(px(120.)),
            },
            block_quote: ReadingBlockQuote {
                quote_fill: color,
                fill_opacity: 0.1,
                important_fill_opacity: 0.13,
                corner_radius: px(8.),
                padding: px(12.),
                margin: px(16.),
                callout_gap: px(6.),
                quote_gap: px(8.),
            },
            image_spacing: px(16.),
            rule_spacing: px(24.),
            heading_spacing: px(24.),
            large_heading_spacing: px(28.),
            after_heading_spacing: px(8.),
            code_spacing: px(16.),
            inline_code_padding: px(6.),
            inline_code_height: px(20.),
        }),
        ..MarkdownStyle::default()
    }
}

fn render_with_padding<'a>(
    source: &str,
    padding: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Markdown>, RenderedText, &'a mut VisualTestContext) {
    ensure_theme_initialized(cx);
    let markdown = cx.new(|cx| Markdown::new(source.to_string().into(), None, None, cx));
    cx.run_until_parked();
    let rendered = Rc::new(RefCell::new(None));
    let style = reading_style();
    let padding: SharedString = padding.to_string().into();
    let (_, window_cx) = cx.add_window_view({
        let rendered = rendered.clone();
        let markdown = markdown.clone();
        move |_, _| ReadingTestView {
            markdown,
            style,
            padding,
            rendered,
        }
    });
    window_cx.run_until_parked();
    let rendered_text = rendered
        .borrow_mut()
        .take()
        .expect("markdown should be rendered");
    (markdown, rendered_text, window_cx)
}

fn render_in_window<'a>(
    source: &str,
    style: MarkdownStyle,
    width: Pixels,
    cx: &'a mut TestAppContext,
) -> (
    Entity<Markdown>,
    Rc<RefCell<Option<RenderedText>>>,
    &'a mut VisualTestContext,
) {
    ensure_theme_initialized(cx);
    let markdown = cx.new(|cx| Markdown::new(source.to_string().into(), None, None, cx));
    cx.run_until_parked();
    let rendered = Rc::new(RefCell::new(None));
    let (_, cx) = cx.add_window_view({
        let rendered = rendered.clone();
        let markdown = markdown.clone();
        move |_, _| ReadingTestView {
            markdown,
            style,
            padding: "".into(),
            rendered,
        }
    });
    cx.simulate_resize(size(width, px(600.)));
    cx.run_until_parked();
    (markdown, rendered, cx)
}

fn rendered_text_string(rendered: &Rc<RefCell<Option<RenderedText>>>) -> String {
    rendered
        .borrow()
        .as_ref()
        .expect("markdown should be rendered")
        .lines
        .iter()
        .map(|line| line.layout.text())
        .collect::<Vec<_>>()
        .join("\n")
}

#[gpui::test]
fn reading_table_cells_of_few_columns_leave_no_gaps(cx: &mut TestAppContext) {
    let source = "| Agent | You need |\n|---|---:|\n| Claude Code | claude |\n";
    let (_, _, cx) = render_in_window(source, reading_style(), px(720.), cx);
    let bounds = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        cx.debug_bounds(selector)
            .expect("the table part is rendered")
    };
    let table = bounds("markdown_table", cx);
    for (first, second) in [
        (
            "markdown_table_header_cell_0",
            "markdown_table_header_cell_1",
        ),
        ("markdown_table_cell_0_0", "markdown_table_cell_0_1"),
    ] {
        let first = bounds(first, cx);
        let second = bounds(second, cx);
        assert_eq!(first.left(), table.left());
        assert_eq!(first.right(), second.left(), "the columns touch");
        assert_eq!(second.right(), table.right());
    }
}

#[gpui::test]
fn reading_table_spans_the_page_and_keeps_wrapped_columns_120_px_wide(cx: &mut TestAppContext) {
    let short_source = "| first column | b | c | d | e | f | g | h |\n| --- | --- | --- | --- | --- | --- | --- | --- |\n| 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 |\n";
    {
        let (_, _, cx) = render_in_window(short_source, reading_style(), px(720.), cx);
        let table = cx
            .debug_bounds("markdown_table")
            .expect("the table is rendered");
        assert_eq!(
            table.size.width,
            px(720.),
            "eight short columns fill the page"
        );
        let first = cx
            .debug_bounds("markdown_table_header_cell_0")
            .expect("the first header cell is rendered");
        let last = cx
            .debug_bounds("markdown_table_header_cell_7")
            .expect("the last header cell is rendered");
        let last_row_cell = cx
            .debug_bounds("markdown_table_cell_0_7")
            .expect("the last row cell is rendered");
        assert_eq!(last.right(), table.right(), "the head reaches the outline");
        assert_eq!(
            last_row_cell.right(),
            table.right(),
            "the row line reaches the outline"
        );
        assert!(
            first.size.width > last.size.width,
            "columns keep the widths of their contents"
        );
    }

    let long_source = format!(
        "| a | b | c |\n| --- | --- | --- |\n| {} | {} | {} |\n",
        "long word ".repeat(40),
        "long word ".repeat(40),
        "long word ".repeat(40)
    );
    let (_, _, cx) = render_in_window(&long_source, reading_style(), px(300.), cx);
    let table = cx
        .debug_bounds("markdown_table")
        .expect("the table is rendered");
    assert!(
        table.size.width > px(300.),
        "long cells push the table past the pane"
    );
    let content = cx
        .debug_bounds("markdown_table_content_0_0")
        .expect("the cell content is rendered");
    assert_eq!(
        content.size.width,
        px(120.),
        "a narrow pane wraps long text down to 120 px"
    );
}

#[gpui::test]
fn reading_table_text_uses_the_width_of_its_column(cx: &mut TestAppContext) {
    let source = format!(
        "| a | b | c |\n| --- | --- | --- |\n| {} | {} | yes |\n",
        "long word ".repeat(40),
        "long word ".repeat(40),
    );
    for pane in [1512., 560.] {
        let (_, _, cx) = render_in_window(&source, reading_style(), px(pane), cx);
        let bounds = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
            cx.debug_bounds(selector)
                .expect("the table part is rendered")
        };
        let table = bounds("markdown_table", cx);
        assert_eq!(table.size.width, px(pane), "the table fits the pane");
        let cell = bounds("markdown_table_cell_0_0", cx);
        let content = bounds("markdown_table_content_0_0", cx);
        assert!(content.size.width > px(150.), "{content:?} in {pane}");
        assert!(
            cell.size.width - content.size.width <= px(32.),
            "the text fills its cell: {content:?} in {cell:?}"
        );
        assert!(bounds("markdown_table_cell_0_2", cx).right() <= table.right());
    }
}

#[gpui::test]
fn folded_code_block_in_a_list_hides_lines_past_the_visible_count(cx: &mut TestAppContext) {
    let code = (0..12)
        .map(|index| format!("   let line_{index} = {index};"))
        .collect::<Vec<_>>()
        .join("\n");
    let source = format!("1. Run this:\n   ```rust\n{code}\n   ```\n");
    let style = MarkdownStyle {
        code_block_fold: Some(CodeBlockFold {
            fold_above_lines: 5,
            visible_lines: 3,
        }),
        ..MarkdownStyle::default()
    };
    let (_, rendered, cx) = render_in_window(&source, style, px(600.), cx);
    let folds = cx.debug_bounds_with_prefix("markdown-code-block-fold-");
    assert_eq!(folds.len(), 1, "the code block shows its fold row");
    let text = rendered_text_string(&rendered);
    assert!(text.contains("let line_0"), "the first line is visible");
    assert!(text.contains("let line_2"), "the third line is visible");
    assert!(
        !text.contains("let line_3"),
        "lines past the visible lines are hidden"
    );
    assert!(
        !text.contains("let line_11"),
        "the last line is hidden while folded"
    );

    cx.simulate_click(folds[0].1.center(), Modifiers::default());
    cx.run_until_parked();
    let text = rendered_text_string(&rendered);
    assert!(
        text.contains("let line_11"),
        "opening the fold shows the remaining lines"
    );
}

fn padding_point(line: &RenderedLine, range: &Range<usize>) -> Point<Pixels> {
    let first = line
        .layout
        .position_for_index(range.start)
        .expect("padding start has a position");
    let char_len = line.layout.text()[range.clone()]
        .chars()
        .next()
        .expect("padding is not empty")
        .len_utf8();
    let next = line
        .layout
        .position_for_index(range.start + char_len)
        .expect("padding end has a position");
    point(
        first.x + (next.x - first.x) * 0.25,
        first.y + line.layout.line_height() / 2.,
    )
}

#[gpui::test]
fn inline_code_padding_between_cyrillic_text_maps_to_code_boundaries(cx: &mut TestAppContext) {
    let source = "до `код` и";
    let code_start = source.find("код").expect("code is present");
    let code_end = code_start + "код".len();

    for ch in [' ', '\u{2009}', '\u{200A}'] {
        for count in 1..=4 {
            let padding = ch.to_string().repeat(count);
            let (markdown, rendered, cx) = render_with_padding(source, &padding, cx);
            let line = &rendered.lines[0];
            assert_eq!(line.code_padding.len(), 2, "padding {padding:?}");
            let leading = line.code_padding[0].rendered.clone();
            let trailing = line.code_padding[1].rendered.clone();
            assert_eq!(leading.len(), padding.len(), "padding {padding:?}");
            assert_eq!(trailing.len(), padding.len(), "padding {padding:?}");

            for index in leading.clone() {
                assert_eq!(
                    line.source_index_for_rendered_index(index),
                    code_start,
                    "leading padding index {index} for {padding:?}"
                );
                assert_eq!(
                    line.source_index_for_exclusive_rendered_end(index),
                    code_start,
                    "leading exclusive index {index} for {padding:?}"
                );
            }
            for index in trailing.clone() {
                assert_eq!(
                    line.source_index_for_rendered_index(index),
                    code_end,
                    "trailing padding index {index} for {padding:?}"
                );
                assert_eq!(
                    line.source_index_for_exclusive_rendered_end(index),
                    code_end,
                    "trailing exclusive index {index} for {padding:?}"
                );
            }

            let leading_point = padding_point(line, &leading);
            let trailing_point = padding_point(line, &trailing);
            assert_eq!(
                rendered.source_boundary_for_position(leading_point),
                code_start,
                "leading selection boundary for {padding:?}"
            );
            assert_eq!(
                rendered.source_boundary_for_position(trailing_point),
                code_end,
                "trailing selection boundary for {padding:?}"
            );

            let leading_index = rendered
                .source_index_for_position(leading_point)
                .expect("leading padding is inside the line");
            let leading_word = rendered.surrounding_word_range(leading_index);
            assert_eq!(
                rendered.text_for_range(leading_word),
                "код",
                "double click in leading padding for {padding:?}"
            );
            let trailing_index = rendered
                .source_index_for_position(trailing_point)
                .expect("trailing padding is inside the line");
            let trailing_word = rendered.surrounding_word_range(trailing_index);
            assert_eq!(
                rendered.text_for_range(trailing_word),
                "код",
                "double click in trailing padding for {padding:?}"
            );

            let selection = code_start..code_end;
            let before = rendered.text_for_range(selection.clone());
            assert_eq!(before, "код", "selection for {padding:?}");
            let after = rendered.text_for_range(code_end..source.len());
            assert_eq!(after, " и", "selection after code for {padding:?}");

            cx.update(|window, cx| {
                markdown.update(cx, |markdown, cx| {
                    markdown.selection.start = selection.start;
                    markdown.selection.end = selection.end;
                    markdown.copy(&rendered, window, cx);
                });
            });
            let copied = cx
                .read_from_clipboard()
                .and_then(|item| item.text())
                .expect("selection is copied to the clipboard");
            assert_eq!(copied, "код", "copy for {padding:?}");
        }
    }
}

#[gpui::test]
fn reading_table_columns_do_not_depend_on_the_bytes_of_a_letter(cx: &mut TestAppContext) {
    let widths = |word: &str, cx: &mut TestAppContext| {
        let source = format!(
            "| a | b |\n| --- | --- |\n| {word} | {} |\n",
            "long word ".repeat(40)
        );
        let (_, _, cx) = render_in_window(&source, reading_style(), px(300.), cx);
        cx.debug_bounds("markdown_table_cell_0_0")
            .expect("the cell is rendered")
            .size
            .width
    };
    assert_eq!(widths("abcdefghij", cx), widths("абвгдежзик", cx));
}

#[gpui::test]
fn footnote_with_a_word_as_its_label_stays_on_one_line(cx: &mut TestAppContext) {
    let source = "A note[^long].\n\n[^long]: The note.\n";
    let (_, _, cx) = render_in_window(source, reading_style(), px(400.), cx);
    let label = cx
        .debug_bounds("markdown_footnote_label")
        .expect("the label of the note is rendered");
    assert!(
        label.size.height < px(30.),
        "the label of the note is broken: {label:?}"
    );
}
