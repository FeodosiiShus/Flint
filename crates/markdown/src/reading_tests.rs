use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Bounds, Element, ElementId, GlobalElementId, Hitbox, IntoElement, Pixels, Point, Render,
    SharedString, TestAppContext, VisualTestContext, Window, point, px,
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
                max_cell_width: None,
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
