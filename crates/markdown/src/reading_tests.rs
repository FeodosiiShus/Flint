use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Bounds, Element, ElementId, GlobalElementId, Hitbox, IntoElement, Modifiers, MouseButton,
    MouseDownEvent, Pixels, Point, Render, SharedString, TestAppContext, VisualTestContext,
    WhiteSpace, Window, point, px, size,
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

fn render_conversation<'a>(
    source: &str,
    padding: &str,
    width: Pixels,
    sent: bool,
    cx: &'a mut TestAppContext,
) -> (Entity<Markdown>, RenderedText, &'a mut VisualTestContext) {
    ensure_theme_initialized(cx);
    let markdown = cx.new(|cx| {
        if sent {
            Markdown::new_sent(source.to_string().into(), None, cx)
        } else {
            Markdown::new_answer(source.to_string().into(), None, cx)
        }
    });
    cx.run_until_parked();
    let rendered = Rc::new(RefCell::new(None));
    let mut style = reading_style();
    style.inline_code.background_color = Some(gpui::red());
    style.inline_code_outset = px(5.);
    style.container_style.text.white_space = Some(WhiteSpace::KeepTokens);
    let padding: SharedString = padding.to_string().into();
    let (_, cx) = cx.add_window_view({
        let rendered = rendered.clone();
        let markdown = markdown.clone();
        move |_, _| ReadingTestView {
            markdown,
            style,
            padding,
            rendered,
        }
    });
    cx.simulate_resize(size(width, px(600.)));
    cx.run_until_parked();
    let rendered_text = rendered
        .borrow_mut()
        .take()
        .expect("markdown should be rendered");
    (markdown, rendered_text, cx)
}

fn all_chip_bounds(rendered: &RenderedText) -> Vec<Bounds<Pixels>> {
    rendered
        .lines
        .iter()
        .flat_map(|line| {
            line.code_chip_bounds()
                .into_iter()
                .map(|(bounds, _)| bounds)
                .collect::<Vec<_>>()
        })
        .collect()
}

fn rendered_lines_text(rendered: &RenderedText) -> String {
    rendered
        .lines
        .iter()
        .map(|line| line.layout.text())
        .collect::<Vec<_>>()
        .join("\n")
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

fn bounds_for_text(rendered: &RenderedText, source: &str, needle: &str) -> Bounds<Pixels> {
    let start = source.find(needle).expect("the text is in the source");
    let bounds = rendered.bounds_for_source_range(start..start + needle.len());
    assert!(!bounds.is_empty(), "{needle:?} should be painted");
    let top = bounds
        .iter()
        .map(|bound| bound.top())
        .min()
        .expect("a painted bound exists");
    let bottom = bounds
        .iter()
        .map(|bound| bound.bottom())
        .max()
        .expect("a painted bound exists");
    let left = bounds
        .iter()
        .map(|bound| bound.left())
        .min()
        .expect("a painted bound exists");
    let right = bounds
        .iter()
        .map(|bound| bound.right())
        .max()
        .expect("a painted bound exists");
    Bounds::from_corners(point(left, top), point(right, bottom))
}

fn painted_quote_boxes(cx: &mut VisualTestContext) -> Vec<Bounds<Pixels>> {
    cx.update(|window, _| {
        let scale_factor = window.scale_factor();
        window
            .painted_quads()
            .into_iter()
            .filter(|quad| quad.background.as_solid() == Some(gpui::black()))
            .map(|quad| {
                let bounds = quad.bounds;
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
            })
            .collect()
    })
}

fn quote_box_containing(
    cx: &mut VisualTestContext,
    top: Pixels,
    bottom: Pixels,
) -> Option<Bounds<Pixels>> {
    let mut quote_box: Option<Bounds<Pixels>> = None;
    for candidate in painted_quote_boxes(cx) {
        if candidate.top() <= top
            && candidate.bottom() >= bottom
            && quote_box.is_none_or(|found| candidate.size.height < found.size.height)
        {
            quote_box = Some(candidate);
        }
    }
    quote_box
}

enum QuoteCaseKind {
    Quote { between_paragraphs: bool },
    ListItems { inside_quote: bool },
    AfterQuoteParagraph,
    ListBefore { anchor_text: &'static str },
}

fn assert_list_items_gap(name: &str, first: Bounds<Pixels>, last: Bounds<Pixels>) {
    let gap = last.top() - first.bottom();
    assert!(
        (gap - px(6.)).abs() <= px(0.5),
        "{name}: the gap between the items is {gap:?}, list item spacing is 6"
    );
}

fn assert_list_after_quote(
    name: &str,
    rendered: &RenderedText,
    source: &str,
    anchor_text: &str,
    first: Bounds<Pixels>,
    last: Bounds<Pixels>,
    cx: &mut VisualTestContext,
) {
    assert_list_items_gap(name, first, last);
    let anchor = bounds_for_text(rendered, source, anchor_text);
    let before = first.top() - anchor.top();
    if anchor_text == "quoted words here" {
        let quote_box = quote_box_containing(cx, anchor.top(), anchor.bottom())
            .expect("the quote box is painted");
        let expected = (quote_box.bottom() - anchor.top()) + px(6.);
        assert!(
            (before - expected).abs() <= px(0.5),
            "{name}: the first item starts {before:?} below the top of the quoted text, expected {expected:?} (quote box {quote_box:?}, first item {first:?})"
        );
    } else {
        let quote_box =
            quote_box_containing(cx, first.top(), last.bottom()).expect("the quote box is painted");
        let after_box = first.top() - quote_box.top();
        assert!(
            (after_box - px(12.)).abs() <= px(0.5),
            "{name}: the first item starts {after_box:?} below the top of the quote box, expected the quote padding 12 (quote box {quote_box:?}, first item {first:?})"
        );
    }
}

fn assert_paragraph_after_quote(
    name: &str,
    first: Bounds<Pixels>,
    last: Bounds<Pixels>,
    baseline: &mut Option<(Pixels, Pixels, Pixels)>,
    cx: &mut VisualTestContext,
) {
    let quote_box =
        quote_box_containing(cx, first.top(), first.bottom()).expect("the quote box is painted");
    let above = first.top() - quote_box.top();
    let below = quote_box.bottom() - first.bottom();
    let gap = last.top() - quote_box.bottom();
    let (base_above, base_below, _) = *baseline.get_or_insert((above, below, px(0.)));
    assert!(
        (above - base_above).abs() <= px(0.5),
        "{name}: the space above the quoted text is {above:?}, at the top level it is {base_above:?}"
    );
    assert!(
        (below - base_below).abs() <= px(0.5),
        "{name}: the space below the quoted text is {below:?}, at the top level it is {base_below:?}"
    );
    assert!(
        (gap - px(8.)).abs() <= px(0.5),
        "{name}: the gap after the quote box is {gap:?}, paragraph spacing in the item is 8 (quote box {quote_box:?}, paragraph {last:?})"
    );
}

fn assert_quote_case(
    name: &str,
    first: Bounds<Pixels>,
    last: Bounds<Pixels>,
    between_paragraphs: bool,
    baseline: &mut Option<(Pixels, Pixels, Pixels)>,
    cx: &mut VisualTestContext,
) {
    let quote_box =
        quote_box_containing(cx, first.top(), first.bottom()).expect("the quote box is painted");
    let above = first.top() - quote_box.top();
    let below = quote_box.bottom() - last.bottom();
    let between = last.top() - first.bottom();
    let (base_above, base_below, base_between) = *baseline.get_or_insert((above, below, between));
    assert!(
        (above - base_above).abs() <= px(0.5),
        "{name}: the space above the first text is {above:?}, at the top level it is {base_above:?} (quote box {quote_box:?}, first text {first:?})"
    );
    assert!(
        (below - base_below).abs() <= px(0.5),
        "{name}: the space below the last text is {below:?}, at the top level it is {base_below:?} (quote box {quote_box:?}, last text {last:?})"
    );
    if between_paragraphs {
        assert!(
            (between - base_between).abs() <= px(0.5),
            "{name}: the space between the paragraphs is {between:?}, at the top level it is {base_between:?}"
        );
    }
}

fn quote_cases() -> [(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    QuoteCaseKind,
); 11] {
    [
        (
            "at the top level",
            "> first quoted paragraph\n>\n> second quoted paragraph\n",
            "first quoted paragraph",
            "second quoted paragraph",
            QuoteCaseKind::Quote {
                between_paragraphs: true,
            },
        ),
        (
            "in a bullet",
            "- item text\n  > quote in a bullet\n",
            "quote in a bullet",
            "quote in a bullet",
            QuoteCaseKind::Quote {
                between_paragraphs: false,
            },
        ),
        (
            "after a paragraph in a numbered item",
            "1. first paragraph\n\n   second paragraph\n\n   > quote after a paragraph\n",
            "quote after a paragraph",
            "quote after a paragraph",
            QuoteCaseKind::Quote {
                between_paragraphs: false,
            },
        ),
        (
            "in a bullet with two paragraphs",
            "- item text\n  > first quoted paragraph\n  >\n  > second quoted paragraph\n",
            "first quoted paragraph",
            "second quoted paragraph",
            QuoteCaseKind::Quote {
                between_paragraphs: true,
            },
        ),
        (
            "in a bullet starting with a code block",
            "- item text\n  > ```\n  > let answer = 1;\n  > ```\n",
            "let answer = 1;",
            "let answer = 1;",
            QuoteCaseKind::Quote {
                between_paragraphs: false,
            },
        ),
        (
            "nested in another quote in a bullet",
            "- item text\n  > outer quote words\n  >\n  > > inner quote words\n",
            "inner quote words",
            "inner quote words",
            QuoteCaseKind::Quote {
                between_paragraphs: false,
            },
        ),
        (
            "a quote in a list in a quote",
            "> - item text\n>   > deep quote words\n",
            "deep quote words",
            "deep quote words",
            QuoteCaseKind::Quote {
                between_paragraphs: false,
            },
        ),
        (
            "a list in a quote",
            "> - first item words\n> - second item words\n",
            "first item words",
            "second item words",
            QuoteCaseKind::ListItems { inside_quote: true },
        ),
        (
            "a paragraph after a quote in a bullet",
            "- item text\n  > quoted words here\n\n  after quote words\n",
            "quoted words here",
            "after quote words",
            QuoteCaseKind::AfterQuoteParagraph,
        ),
        (
            "a list after a quote in a bullet",
            "- item text\n  > quoted words here\n\n  - nested first item\n  - nested second item\n",
            "nested first item",
            "nested second item",
            QuoteCaseKind::ListBefore {
                anchor_text: "quoted words here",
            },
        ),
        (
            "a list in a quote in a bullet",
            "- item text\n  > - quoted first item\n  > - quoted second item\n",
            "quoted first item",
            "quoted second item",
            QuoteCaseKind::ListBefore {
                anchor_text: "item text",
            },
        ),
    ]
}

#[gpui::test]
fn reading_quote_in_a_list_has_the_same_space_around_its_text_as_at_the_top_level(
    cx: &mut TestAppContext,
) {
    let cases = quote_cases();
    let mut baseline: Option<(Pixels, Pixels, Pixels)> = None;
    for (name, source, first_text, last_text, kind) in cases {
        let (_, rendered, cx) = render_in_window(source, reading_style(), px(600.), cx);
        let rendered_guard = rendered.borrow();
        let rendered = rendered_guard
            .as_ref()
            .expect("markdown should be rendered");
        let first = bounds_for_text(rendered, source, first_text);
        let last = bounds_for_text(rendered, source, last_text);
        match kind {
            QuoteCaseKind::ListItems { inside_quote } => {
                assert_list_items_gap(name, first, last);
                assert!(inside_quote, "{name}: only a list in a quote uses this");
            }
            QuoteCaseKind::ListBefore { anchor_text } => {
                assert_list_after_quote(name, rendered, source, anchor_text, first, last, cx);
            }
            QuoteCaseKind::AfterQuoteParagraph => {
                assert_paragraph_after_quote(name, first, last, &mut baseline, cx);
            }
            QuoteCaseKind::Quote { between_paragraphs } => {
                assert_quote_case(name, first, last, between_paragraphs, &mut baseline, cx);
            }
        }
    }
}

#[gpui::test]
fn folded_code_block_with_cyrillic_and_emoji_hides_lines_past_the_visible_count(
    cx: &mut TestAppContext,
) {
    let code = (0..8)
        .map(|index| format!("   строка_{index} = 💡 {index};"))
        .collect::<Vec<_>>()
        .join("\n");
    let source = format!("1. Запусти:\n   ```\n{code}\n   ```\n");
    let style = MarkdownStyle {
        code_block_fold: Some(CodeBlockFold {
            fold_above_lines: 5,
            visible_lines: 2,
        }),
        ..MarkdownStyle::default()
    };
    let (_, rendered, _cx) = render_in_window(&source, style, px(600.), cx);
    let text = rendered_text_string(&rendered);
    assert!(
        text.contains("строка_0 = 💡 0"),
        "the first line is visible: {text:?}"
    );
    assert!(
        text.contains("строка_1"),
        "the second line is visible: {text:?}"
    );
    assert!(
        !text.contains("строка_2"),
        "later lines are hidden: {text:?}"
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

#[gpui::test]
fn punctuation_after_inline_code_touches_the_chip(cx: &mut TestAppContext) {
    for suffix in [",", "."] {
        let source = format!("Run `git diff`{suffix} now");
        let (markdown, rendered, cx) = render_conversation(&source, "\u{2009}", px(600.), true, cx);
        let line = &rendered.lines[0];
        let text = line.layout.text();
        let punctuation = text.find(suffix).expect("the punctuation is rendered");
        let punctuation_x = line
            .layout
            .position_for_index(punctuation)
            .expect("the punctuation has a position")
            .x;
        let bounds = line
            .code_chip_bounds()
            .into_iter()
            .map(|(bounds, _)| bounds)
            .collect::<Vec<_>>();
        assert_eq!(bounds.len(), 1, "source {source:?}");
        let gap = f32::from(punctuation_x - bounds[0].right());
        assert!(
            gap.abs() < 0.5,
            "gap before {suffix:?} in {source:?} is {gap}: {bounds:?}"
        );

        let copied_source = source.replace('`', "");
        cx.update(|window, cx| {
            markdown.update(cx, |markdown, cx| {
                markdown.selection.start = 0;
                markdown.selection.end = source.len();
                markdown.copy(&rendered, window, cx);
            });
        });
        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .expect("the selection is copied to the clipboard");
        assert_eq!(copied, copied_source, "copy for {source:?}");
    }
}

#[gpui::test]
fn wrapped_inline_code_in_a_paragraph_starts_every_line_at_the_same_edge(cx: &mut TestAppContext) {
    let source = "`sum += item.price * quantity` done with the rest of the sentence";
    let (_, rendered, _) = render_conversation(source, "\u{2009}", px(160.), false, cx);
    let bounds = all_chip_bounds(&rendered);
    assert!(bounds.len() >= 2, "the chip did not wrap: {bounds:?}");
    let first_left = bounds[0].left();
    for bounds in &bounds {
        let drift = f32::from(bounds.left() - first_left);
        assert!(
            drift.abs() < 0.5,
            "wrapped chip lines do not line up: {bounds:?}"
        );
    }
}

#[gpui::test]
fn wrapped_inline_code_in_a_table_cell_starts_every_line_at_the_same_edge(cx: &mut TestAppContext) {
    let source = "| A | B |\n| --- | --- |\n| `sum += item.price * quantity` | x |\n";
    let (_, rendered, _) = render_conversation(source, "\u{2009}", px(280.), false, cx);
    let bounds = all_chip_bounds(&rendered);
    assert!(bounds.len() >= 2, "the chip did not wrap: {bounds:?}");
    let first_left = bounds[0].left();
    for bounds in &bounds {
        let drift = f32::from(bounds.left() - first_left);
        assert!(
            drift.abs() < 0.5,
            "wrapped chip lines do not line up: {bounds:?}"
        );
    }
}

#[gpui::test]
fn short_inline_code_that_fits_a_line_is_not_broken_in_two(cx: &mut TestAppContext) {
    let source = (0..40)
        .map(|count| format!("{} `git diff` tail", "a ".repeat(count)))
        .collect::<Vec<_>>()
        .join("\n\n");
    let (_, rendered, _) = render_conversation(&source, "\u{2009}", px(200.), false, cx);
    let bounds = all_chip_bounds(&rendered);
    assert_eq!(
        bounds.len(),
        40,
        "a short chip was broken in two or left a stub: {bounds:?}"
    );
}

#[gpui::test]
fn long_inline_code_breaks_at_its_spaces_not_in_words(cx: &mut TestAppContext) {
    let words = ["cargo", "build", "release", "candidate", "quietly"];
    let source = format!("`{}` done", words.join(" "));
    let (_, rendered, _) = render_conversation(&source, "\u{2009}", px(170.), false, cx);
    let wrapped = rendered
        .lines
        .iter()
        .map(|line| line.layout.wrapped_text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(wrapped.contains('\n'), "the code did not wrap: {wrapped:?}");
    for token in wrapped.split_whitespace() {
        assert!(
            words.contains(&token) || token == "done",
            "the code broke inside a word: {token:?} in {wrapped:?}"
        );
    }
}

#[gpui::test]
fn sent_message_is_shown_and_copied_as_typed(cx: &mut TestAppContext) {
    for source in [
        "npm run build -- --watch --port 80 and echo 'a'...",
        "node -e \"console.log(1+1)\" > out.txt",
    ] {
        let (markdown, rendered, cx) = render_conversation(source, "\u{2009}", px(600.), true, cx);
        assert_eq!(rendered_lines_text(&rendered), source, "shown: {source:?}");
        assert_eq!(
            rendered.text_for_range(0..source.len()),
            source,
            "selected text: {source:?}"
        );

        cx.update(|window, cx| {
            markdown.update(cx, |markdown, cx| {
                markdown.selection.start = 0;
                markdown.selection.end = source.len();
                markdown.copy(&rendered, window, cx);
            });
        });
        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .expect("the selection is copied to the clipboard");
        assert_eq!(copied, source, "copied: {source:?}");
    }
}

fn chip_left_room(line: &RenderedLine, chip_ix: usize) -> Pixels {
    let chip = &line.code_chips[chip_ix].0;
    let bounds = line
        .code_chip_bounds()
        .into_iter()
        .map(|(bounds, _)| bounds)
        .collect::<Vec<_>>();
    let first_code = (chip.start..chip.end)
        .find(|index| {
            !line
                .code_padding
                .iter()
                .any(|padding| padding.rendered.contains(index))
        })
        .expect("the chip has code");
    let first_code_x = line
        .layout
        .position_for_index(first_code)
        .expect("the code has a position")
        .x;
    first_code_x - bounds[chip_ix].left()
}

#[gpui::test]
fn narrow_no_break_space_in_prose_before_code_stays_together(cx: &mut TestAppContext) {
    for count in 0..16 {
        let source = format!(
            "{}Le prix est de 10\u{202f}000 euros et `git diff` sort proprement",
            "a ".repeat(count)
        );
        let (_, rendered, _) = render_conversation(&source, "\u{2009}", px(170.), false, cx);
        let wrapped = rendered
            .lines
            .iter()
            .map(|line| line.layout.wrapped_text())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            wrapped.contains("10\u{202f}000"),
            "the number was broken: {wrapped:?}"
        );
        assert_eq!(
            all_chip_bounds(&rendered).len(),
            1,
            "the chip after the number was broken or left a stub: {wrapped:?}"
        );
    }
    let source = "Bonjour\u{202f}! Voici `git status` ici";
    let (_, rendered, _) = render_conversation(source, "\u{2009}", px(170.), false, cx);
    let wrapped = rendered
        .lines
        .iter()
        .map(|line| line.layout.wrapped_text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        wrapped.contains("Bonjour\u{202f}!"),
        "the greeting was broken: {wrapped:?}"
    );
    assert_eq!(all_chip_bounds(&rendered).len(), 1, "wrapped: {wrapped:?}");
}

#[gpui::test]
fn code_with_spaces_has_the_same_inner_room_as_code_without(cx: &mut TestAppContext) {
    let source = "x `a b` y `ab` z";
    let (_, rendered, _) = render_conversation(source, "\u{2009}", px(600.), false, cx);
    let line = &rendered.lines[0];
    assert_eq!(line.code_chips.len(), 2, "text: {}", line.layout.text());
    let spaced = chip_left_room(line, 0);
    let plain = chip_left_room(line, 1);
    assert!(
        (f32::from(spaced - plain)).abs() < 0.5,
        "inner room differs: spaced {spaced:?}, plain {plain:?}"
    );
}

#[gpui::test]
fn long_code_keeps_fitting_flags_and_paths_whole(cx: &mut TestAppContext) {
    let source = "`cargo build --release` done";
    let (_, rendered, _) = render_conversation(source, "\u{2009}", px(170.), false, cx);
    let wrapped = rendered
        .lines
        .iter()
        .map(|line| line.layout.wrapped_text())
        .collect::<Vec<_>>()
        .join("\n");
    for token in wrapped.split_whitespace() {
        assert!(
            ["cargo", "build", "--release", "done"].contains(&token),
            "the flag was broken: {token:?} in {wrapped:?}"
        );
    }
    assert!(
        wrapped.split_whitespace().any(|token| token == "--release"),
        "the flag is not whole anywhere: {wrapped:?}"
    );

    let path = "crates/agents_window/src/thread_view/timeline.rs";
    let source = format!("word word word `{path}` done");
    let (_, rendered, _) = render_conversation(&source, "\u{2009}", px(520.), false, cx);
    let wrapped = rendered
        .lines
        .iter()
        .map(|line| line.layout.wrapped_text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        wrapped.contains(path),
        "the path that fits a line was broken: {wrapped:?}"
    );
}

#[gpui::test]
fn wrapped_one_word_code_keeps_its_left_room(cx: &mut TestAppContext) {
    let control_source = "x `Usage`, y";
    let (_, control, _) = render_conversation(control_source, "\u{2009}", px(600.), false, cx);
    let control_room = chip_left_room(&control.lines[0], 0);

    let source = "| A | B |\n| --- | --- |\n| word word word word `Usage`, next | x |\n";
    let (_, rendered, _) = render_conversation(source, "\u{2009}", px(280.), false, cx);
    let bounds = all_chip_bounds(&rendered);
    assert_eq!(
        bounds.len(),
        1,
        "the chip was broken or left a stub: {bounds:?}"
    );
    let line = rendered
        .lines
        .iter()
        .find(|line| line.layout.text().contains("Usage"))
        .expect("the Usage line is rendered");
    let room = chip_left_room(line, 0);
    assert!(
        (f32::from(room - control_room)).abs() < 0.5,
        "left room after wrapping differs: wrapped {room:?}, unwrapped {control_room:?}"
    );
}

#[gpui::test]
fn copying_a_selection_made_before_the_dots_become_an_ellipsis(cx: &mut TestAppContext) {
    ensure_theme_initialized(cx);
    let markdown = cx.new(|cx| Markdown::new_answer("wait.".into(), None, cx));
    cx.run_until_parked();
    let rendered_text = Rc::new(RefCell::new(None));
    let (_, window_cx) = cx.add_window_view({
        let rendered_text = rendered_text.clone();
        let markdown = markdown.clone();
        move |_, _| ReadingTestView {
            markdown,
            style: reading_style(),
            padding: "".into(),
            rendered: rendered_text,
        }
    });
    window_cx.run_until_parked();

    markdown.update(window_cx, |markdown, cx| {
        markdown.selection.start = 0;
        markdown.selection.end = 5;
        markdown.append(".. done", cx);
    });
    window_cx.run_until_parked();
    let rendered = rendered_text
        .borrow()
        .clone()
        .expect("markdown should be rendered after appending");
    assert_eq!(
        rendered
            .lines
            .iter()
            .map(|line| line.layout.text())
            .collect::<Vec<_>>()
            .join("\n"),
        "wait\u{2026} done",
        "the appended dots are shown as one ellipsis"
    );

    window_cx.update(|window, cx| {
        markdown.update(cx, |markdown, cx| markdown.copy(&rendered, window, cx));
    });
    let copied = window_cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("the selection is copied to the clipboard");
    assert_eq!(copied, "wait.");
}

#[gpui::test]
fn copying_part_of_an_en_dash_copies_the_written_dashes(cx: &mut TestAppContext) {
    let (_, rendered, _) = render_conversation("wait -- do", "", px(600.), false, cx);
    assert_eq!(rendered_lines_text(&rendered), "wait \u{2013} do");

    // "wait -- do": the en dash is source 5..7, shown as one glyph.
    assert_eq!(rendered.text_for_range(0..6), "wait -");
    assert_eq!(rendered.text_for_range(6..10), "- do");
    assert_eq!(rendered.text_for_range(0..7), "wait \u{2013}");
    assert_eq!(rendered.text_for_range(5..10), "\u{2013} do");
}

#[gpui::test]
fn copying_a_selection_made_before_the_dots_become_an_ellipsis_in_the_context_menu(
    cx: &mut TestAppContext,
) {
    let (markdown, rendered, cx) = render_conversation("wait... done", "", px(600.), false, cx);
    cx.update(|_, cx| {
        markdown.update(cx, |markdown, _| {
            markdown.selection.start = 0;
            markdown.selection.end = 5;
            markdown.capture_for_context_menu(None, Some(&rendered));
        });
    });
    assert_eq!(
        cx.read(|cx| markdown
            .read(cx)
            .context_menu_selected_text()
            .map(|t| t.to_string())),
        Some("wait.".to_string())
    );
}

#[gpui::test]
fn utf16_index_inside_an_ellipsis_does_not_panic(cx: &mut TestAppContext) {
    let (_, rendered, _) = render_conversation("wait... done", "", px(600.), false, cx);
    assert_eq!(rendered.utf16_index_for_source_index(5), 5);
    // The whole answer shown: "wait… done" is 10 UTF-16 units.
    assert_eq!(rendered.utf16_index_for_source_index(12), 10);

    // The dots are source 4..7, shown as one glyph: every index inside
    // them is the glyph's end (5 units), so the indices never go backwards
    // and a range inside the dots is not reversed.
    assert_eq!(rendered.utf16_index_for_source_index(4), 4);
    assert_eq!(rendered.utf16_index_for_source_index(6), 5);
    assert_eq!(rendered.utf16_index_for_source_index(7), 5);
    assert!(rendered.utf16_index_for_source_index(5) <= rendered.utf16_index_for_source_index(6));
    assert!(rendered.utf16_index_for_source_index(6) <= rendered.utf16_index_for_source_index(7));
    assert_eq!(rendered.utf16_range_for_source_range(5..7), 5..5);
    assert_eq!(rendered.utf16_range_for_source_range(6..7), 5..5);
    assert_eq!(rendered.utf16_range_for_source_range(4..7), 4..5);
    assert_eq!(rendered.utf16_range_for_source_range(0..12), 0..10);
}

#[gpui::test]
fn copying_part_inside_an_ellipsis_copies_only_the_covered_dots(cx: &mut TestAppContext) {
    let (markdown, rendered, cx) = render_conversation("wait... done", "", px(600.), false, cx);
    assert_eq!(rendered_lines_text(&rendered), "wait\u{2026} done");

    // The dots are source 4..7, shown as one glyph.
    assert_eq!(rendered.text_for_range(5..6), ".");
    assert_eq!(rendered.text_for_range(4..6), "..");
    assert_eq!(rendered.text_for_range(5..7), "..");
    assert_eq!(rendered.text_for_range(6..7), ".");
    assert_eq!(rendered.text_for_range(6..6), "");
    assert_eq!(rendered.text_for_range(4..7), "\u{2026}");

    cx.update(|window, cx| {
        markdown.update(cx, |markdown, cx| {
            markdown.selection.start = 5;
            markdown.selection.end = 6;
            markdown.copy(&rendered, window, cx);
        });
    });
    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("the selection is copied to the clipboard");
    assert_eq!(copied, ".");
}

#[gpui::test]
fn copying_a_partial_ellipsis_on_a_padded_line_copies_the_written_dots(cx: &mut TestAppContext) {
    let source = "\u{1F600} до `код` и...";
    let code_start = source.find("код").expect("code is present");
    let code_end = code_start + "код".len();
    let dots_start = source.find("...").expect("dots are present");
    let dots_end = dots_start + 3;
    let (markdown, rendered, cx) = render_with_padding(source, "\u{2009}", cx);
    assert_eq!(
        rendered_lines_text(&rendered),
        "\u{1F600} до \u{2009}код\u{2009} и\u{2026}"
    );
    assert!(
        !rendered.lines[0].code_padding.is_empty(),
        "the line is rendered with code padding"
    );

    assert_eq!(rendered.text_for_range(code_start..code_end), "код");
    assert_eq!(
        rendered.text_for_range(0..dots_start + 1),
        "\u{1F600} до код и."
    );
    assert_eq!(rendered.text_for_range(dots_start + 1..dots_end), "..");
    assert_eq!(rendered.text_for_range(dots_start + 1..dots_start + 2), ".");
    assert_eq!(
        rendered.text_for_range(0..dots_end),
        "\u{1F600} до код и\u{2026}"
    );

    // UTF-16 indices are offsets into the rendered text (which includes
    // the padding glyphs), the same text the text-input methods use.
    assert_eq!(rendered.utf16_index_for_source_index(code_start), 7);
    assert_eq!(rendered.utf16_index_for_source_index(code_end), 10);
    assert_eq!(rendered.utf16_index_for_source_index(dots_start), 13);
    assert_eq!(rendered.utf16_index_for_source_index(dots_start + 1), 14);
    assert_eq!(rendered.utf16_index_for_source_index(dots_end), 14);

    cx.update(|window, cx| {
        markdown.update(cx, |markdown, cx| {
            markdown.selection.start = 0;
            markdown.selection.end = dots_start + 1;
            markdown.copy(&rendered, window, cx);
        });
    });
    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("the selection is copied to the clipboard");
    assert_eq!(copied, "\u{1F600} до код и.");
}

#[gpui::test]
fn copying_part_of_a_dash_run_copies_the_written_dashes(cx: &mut TestAppContext) {
    let (_, rendered, _) = render_conversation("wait ---------- do", "", px(600.), false, cx);
    assert_eq!(
        rendered_lines_text(&rendered),
        "wait \u{2013}\u{2013}\u{2013}\u{2013}\u{2013} do"
    );

    // The run is source 5..15, shown as five glyphs in one segment. A range
    // starting strictly inside the run copies its dashes as written, with
    // no shown glyphs added; one covering whole glyphs copies the glyphs.
    assert_eq!(
        rendered.text_for_range(5..15),
        "\u{2013}\u{2013}\u{2013}\u{2013}\u{2013}"
    );
    assert_eq!(
        rendered.text_for_range(0..15),
        "wait \u{2013}\u{2013}\u{2013}\u{2013}\u{2013}"
    );
    assert_eq!(rendered.text_for_range(8..15), "-------");
    assert_eq!(rendered.text_for_range(8..11), "---");
    assert_eq!(rendered.text_for_range(11..13), "--");
    assert_eq!(rendered.text_for_range(6..9), "---");
    assert_eq!(rendered.text_for_range(6..6), "");
}

#[gpui::test]
fn copying_part_of_an_entity_copies_what_was_written(cx: &mut TestAppContext) {
    let (_, rendered, _) = render_conversation("wait &eacute; do", "", px(600.), false, cx);
    assert_eq!(rendered_lines_text(&rendered), "wait \u{e9} do");

    // The entity is source 5..13, shown as one glyph.
    assert_eq!(rendered.text_for_range(0..6), "wait &");
    assert_eq!(rendered.text_for_range(6..16), "eacute; do");
    assert_eq!(rendered.text_for_range(6..8), "ea");
    assert_eq!(rendered.text_for_range(0..13), "wait \u{e9}");
    assert_eq!(rendered.text_for_range(5..16), "\u{e9} do");
}

#[gpui::test]
fn double_clicking_an_entity_copies_the_whole_glyph(cx: &mut TestAppContext) {
    let (markdown, rendered, cx) = render_conversation("wait &eacute; do", "", px(600.), false, cx);
    let line = &rendered.lines[0];
    let glyph = line
        .layout
        .position_for_index("wait ".len())
        .expect("the glyph has a position");

    cx.simulate_event(MouseDownEvent {
        position: point(glyph.x + px(1.), glyph.y + line.layout.line_height() / 2.),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 2,
        first_mouse: false,
    });
    cx.update(|window, cx| {
        markdown.update(cx, |markdown, cx| markdown.copy(&rendered, window, cx));
    });

    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("the selection is copied to the clipboard");
    assert_eq!(copied, "\u{e9}");
}

#[gpui::test]
fn utf16_index_past_the_last_line_stops_at_the_rendered_end(cx: &mut TestAppContext) {
    let source = "готово \u{1F600}\n\nждём...";
    let (_, rendered, _) = render_conversation(source, "", px(600.), false, cx);
    assert_eq!(
        rendered_lines_text(&rendered),
        "готово \u{1F600}\nждём\u{2026}"
    );

    // 9 units, the line break and 5 units: a selection kept across a
    // `replace` that shortened the answer reaches past the last line.
    assert_eq!(rendered.utf16_index_for_source_index(source.len()), 15);
    assert_eq!(rendered.utf16_index_for_source_index(source.len() + 20), 15);
}

#[gpui::test]
fn copying_around_a_subscript_tag_copies_the_glyph_or_nothing(cx: &mut TestAppContext) {
    let (_, rendered, _) = render_conversation("wait <sub>2</sub> do", "", px(600.), false, cx);
    assert_eq!(rendered_lines_text(&rendered), "wait \u{2082} do");

    // "<sub>" is source 5..10, "2" is 10..11, "</sub>" is 11..17: the tag
    // syntax is not shown, so covering only it copies nothing.
    assert_eq!(rendered.text_for_range(0..6), "wait ");
    assert_eq!(rendered.text_for_range(5..10), "");
    assert_eq!(rendered.text_for_range(11..17), "");
    assert_eq!(rendered.text_for_range(0..11), "wait \u{2082}");
    assert_eq!(rendered.text_for_range(10..11), "\u{2082}");
    assert_eq!(rendered.text_for_range(0..12), "wait \u{2082}");
}

#[gpui::test]
fn agent_answer_keeps_smart_punctuation(cx: &mut TestAppContext) {
    let source = "Run npm run build -- --watch and echo 'a'...";
    let (_, rendered, _) = render_conversation(source, "", px(600.), false, cx);
    let shown = rendered_lines_text(&rendered);
    assert!(shown.contains('\u{2013}'), "shown: {shown:?}");
    assert!(shown.contains('\u{2018}'), "shown: {shown:?}");
    assert!(shown.contains('\u{2026}'), "shown: {shown:?}");
    assert!(!shown.contains("--"), "shown: {shown:?}");
}

#[test]
fn test_highlights_for_line_tolerates_stale_index_after_highlights_shrink() {
    let mut highlights = MarkdownHighlights {
        search_highlights: vec![0..4, 5..8, 9..12].into(),
        active_search_highlight: None,
        search_match_color: gpui::red(),
        active_search_match_color: gpui::blue(),
        selection: None,
        next_search_highlight_ix: 0,
    };
    let at_last = highlights.highlights_for_line(9..12);
    assert_eq!(at_last.len(), 1);
    assert_eq!(at_last[0].0, 9..12);
    assert_eq!(highlights.next_search_highlight_ix, 2);
    highlights.search_highlights = vec![0..4].into();
    let found = highlights.highlights_for_line(0..4);
    assert!(
        found.is_empty(),
        "stale index must not panic or resurrect old ranges"
    );
}
