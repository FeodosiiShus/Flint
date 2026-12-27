//! The page a Markdown preview is read on: a column of limited width with a surface of its own,
//! and the sizes of text and the distances that go with it.

use gpui::{
    AbsoluteLength, App, ClipboardItem, ContainerQuery, DefiniteLength, EdgesRefinement, Entity,
    Hsla, InteractiveElement as _, IntoElement, Length, ParentElement as _, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, UnderlineStyle, container_query, div, point, px,
    relative,
};
use markdown::{
    BlockQuoteKindColors, Markdown, MarkdownElement, MarkdownStyle, ReadingBlockQuote,
    ReadingStyle, ReadingTable,
};
use ui::{
    ActiveTheme as _, Color, ContextMenu, FluentBuilder as _, GLASS_RADIUS_LARGE,
    GLASS_RADIUS_MEDIUM, Label, LabelCommon as _, LabelSize, READING_BLOCK_GAP,
    READING_CELL_PADDING_X, READING_CELL_PADDING_Y, READING_COLUMN_WIDTH, READING_HEADING_GAPS,
    READING_HEADING_SCALE, READING_INLINE_CODE_HEIGHT, READING_INLINE_CODE_RESERVE,
    READING_LARGE_HEADING_GAP, READING_LINE_HEIGHT, READING_LIST_GAP, READING_MARGIN,
    READING_NARROW_MARGIN, READING_NARROW_TAB_WIDTH, READING_SURFACE_OPACITY, danger_color,
    flat_card_fill, light_fill, raised_fill, rems, right_click_menu, separator_color, strong_text,
    waiting_color,
};

const READING_CELL_MAX_WIDTH: gpui::Pixels = px(320.);
const READING_LIST_MARKER_WIDTH: gpui::Pixels = px(24.);
const READING_WIDE_LIST_MARKER_WIDTH: gpui::Pixels = px(32.);
const READING_INLINE_CODE_PADDING: gpui::Pixels = px(5.);
const READING_INLINE_CODE_SCALE: f32 = 13. / 15.;
const READING_INLINE_CODE_FILL: f32 = 0.09;
const READING_BOX_PADDING: gpui::Pixels = px(12.);
const READING_BOX_MARGIN: gpui::Pixels = px(16.);
const READING_CALLOUT_GAP: gpui::Pixels = px(6.);
const READING_QUOTE_GAP: gpui::Pixels = px(8.);
const READING_IMAGE_SPACING: gpui::Pixels = px(16.);
const READING_RULE_SPACING: gpui::Pixels = px(24.);
const READING_CALLOUT_FILL_OPACITY: f32 = 0.10;

/// `style` with the measures of a page that is read. The conversation of an agent and the hints of
/// the editor are drawn by the same element, and keep theirs.
pub(crate) fn style(mut style: MarkdownStyle, cx: &App) -> MarkdownStyle {
    let line_height = relative(READING_LINE_HEIGHT);
    let link = link_color(cx);
    let separator = separator_color(cx);
    style.base_text_style.line_height = line_height;
    style.paragraph_line_height = line_height;
    style.paragraph_spacing = READING_BLOCK_GAP;
    style.list_spacing = READING_BLOCK_GAP;
    style.table_cell_padding = point(READING_CELL_PADDING_X, READING_CELL_PADDING_Y);
    style.rule_color = separator;
    style.heading.text.color = Some(strong_text(cx));
    let (above, below) = READING_HEADING_GAPS;
    style.heading.margin.top = Some(Length::Definite(above.into()));
    style.heading.margin.bottom = Some(Length::Definite(below.into()));
    style.heading_border_color = None;
    style.inline_code.color = Some(cx.theme().colors().text);
    style.inline_code.background_color = Some(light_fill(READING_INLINE_CODE_FILL, cx));
    style.inline_code.font_size = Some(rems(READING_INLINE_CODE_SCALE).into());
    style.inline_code_outset = READING_INLINE_CODE_PADDING;
    style.link.color = Some(link);
    style.link.background_color = None;
    style.link.underline = Some(UnderlineStyle {
        color: Some(link.opacity(0.5)),
        thickness: px(1.),
        wavy: false,
    });
    style.block_quote.color = Some(cx.theme().colors().text_muted);
    style.block_quote_kind_colors = BlockQuoteKindColors {
        note: link,
        tip: cx.theme().status().created,
        important: cx.theme().status().modified,
        warning: waiting_color(cx).color(cx),
        caution: danger_color(cx),
    };
    style.code_block.background = Some(flat_card_fill(cx).into());
    style.code_block.border_color = Some(gpui::transparent_black());
    style.code_block.border_widths = EdgesRefinement {
        top: Some(AbsoluteLength::Pixels(px(0.))),
        left: Some(AbsoluteLength::Pixels(px(0.))),
        right: Some(AbsoluteLength::Pixels(px(0.))),
        bottom: Some(AbsoluteLength::Pixels(px(0.))),
    };
    style.code_block.padding = EdgesRefinement {
        top: Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(px(8.)))),
        left: Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(
            READING_BOX_PADDING,
        ))),
        right: Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(
            READING_BOX_PADDING,
        ))),
        bottom: Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(px(8.)))),
    };
    let code_radius = AbsoluteLength::Pixels(GLASS_RADIUS_MEDIUM);
    style.code_block.corner_radii.top_left = Some(code_radius);
    style.code_block.corner_radii.top_right = Some(code_radius);
    style.code_block.corner_radii.bottom_left = Some(code_radius);
    style.code_block.corner_radii.bottom_right = Some(code_radius);
    style.code_block.margin.top = Some(Length::Definite(READING_BOX_MARGIN.into()));
    style.code_block.margin.bottom = Some(Length::Definite(px(0.).into()));
    style.code_block.text.font_size = Some(rems(13. / 15.).into());
    style.code_block.text.line_height = Some(relative(22. / 13.));
    if let Some(levels) = &mut style.heading_level_styles {
        let headings = [
            &mut levels.h1,
            &mut levels.h2,
            &mut levels.h3,
            &mut levels.h4,
            &mut levels.h5,
            &mut levels.h6,
        ];
        for (heading, scale) in headings.into_iter().zip(READING_HEADING_SCALE) {
            if let Some(heading) = heading {
                heading.font_size = Some(rems(scale).into());
            }
        }
    }
    style.reading = Some(ReadingStyle {
        list_indent: px(0.),
        list_item_spacing: READING_LIST_GAP,
        list_marker_width: READING_LIST_MARKER_WIDTH,
        list_wide_marker_width: READING_WIDE_LIST_MARKER_WIDTH,
        table: ReadingTable {
            separator_color: separator,
            header_fill: raised_fill(cx),
            header_text_color: Some(strong_text(cx)),
            corner_radius: GLASS_RADIUS_MEDIUM,
            max_cell_width: Some(READING_CELL_MAX_WIDTH),
        },
        block_quote: ReadingBlockQuote {
            quote_fill: raised_fill(cx),
            fill_opacity: READING_CALLOUT_FILL_OPACITY,
            corner_radius: GLASS_RADIUS_MEDIUM,
            padding: READING_BOX_PADDING,
            margin: READING_BOX_MARGIN,
            callout_gap: READING_CALLOUT_GAP,
            quote_gap: READING_QUOTE_GAP,
        },
        image_spacing: READING_IMAGE_SPACING,
        rule_spacing: READING_RULE_SPACING,
        heading_spacing: above,
        large_heading_spacing: READING_LARGE_HEADING_GAP,
        after_heading_spacing: below,
        code_spacing: READING_BOX_MARGIN,
        inline_code_padding: READING_INLINE_CODE_RESERVE,
        inline_code_height: READING_INLINE_CODE_HEIGHT,
    });
    style
}

fn link_color(cx: &App) -> Hsla {
    let accent = cx.theme().colors().text_accent;
    if cx.theme().appearance().is_light() {
        accent
    } else {
        accent.blend(gpui::white().opacity(0.25))
    }
}

/// The rendered document on its page, which scrolls, with the menu of a right click.
pub(crate) fn scroll_area(
    content: MarkdownElement,
    markdown: Entity<Markdown>,
    scroll_handle: ScrollHandle,
    surface: Hsla,
    is_empty: bool,
) -> ContainerQuery {
    container_query(move |tab, _, _| {
        let is_narrow = tab.width < READING_NARROW_TAB_WIDTH;
        let margin = if is_narrow {
            READING_NARROW_MARGIN
        } else {
            READING_MARGIN
        };
        let text = div()
            .debug_selector(|| "markdown-preview-text".into())
            .when(is_empty, |this| {
                this.child(
                    div()
                        .debug_selector(|| "markdown-preview-empty".into())
                        .line_height(px(23.))
                        .child(
                            Label::new("No text yet")
                                .size(LabelSize::Custom(rems(1.0)))
                                .color(Color::Placeholder),
                        ),
                )
            })
            .child(menu(content, markdown));
        let page = div()
            .debug_selector(|| "markdown-preview-page".into())
            .w_full()
            .when(!is_narrow, |page| {
                page.max_w(READING_COLUMN_WIDTH + READING_MARGIN * 2.)
                    .mx_auto()
            })
            .px(margin)
            .py(margin)
            .bg(surface.opacity(READING_SURFACE_OPACITY))
            .when(is_narrow, |page| page.min_h_full())
            .when(!is_narrow, |page| page.rounded(GLASS_RADIUS_LARGE))
            .child(text);
        div()
            .id("markdown-preview-scroll-container")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll_handle)
            .restrict_scroll_to_axis()
            .when(!is_narrow, |area| area.py(px(16.)))
            .child(page)
    })
}

fn menu(content: MarkdownElement, markdown: Entity<Markdown>) -> impl IntoElement {
    right_click_menu("markdown-preview-context-menu")
        .trigger(move |_, _, _| content)
        .maybe_menu(move |window, cx| {
            let focus = window.focused(cx);
            let markdown = markdown.read(cx);
            let context_menu_link = markdown.context_menu_link().cloned();
            let selected_text = markdown.context_menu_selected_text().cloned();
            let selected_markdown = markdown.context_menu_selected_markdown().cloned();
            if context_menu_link.is_none() && selected_text.is_none() && selected_markdown.is_none()
            {
                return None;
            }
            Some(ContextMenu::build(window, cx, move |menu, _, _cx| {
                menu.when_some(focus, |menu, focus| menu.context(focus))
                    .when_some(selected_text, |menu, text| {
                        menu.entry("Copy", Some(Box::new(markdown::Copy)), move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
                        })
                    })
                    .when_some(selected_markdown, |menu, text| {
                        menu.entry(
                            "Copy as Markdown",
                            Some(Box::new(markdown::CopyAsMarkdown)),
                            move |_, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
                            },
                        )
                    })
                    .when_some(context_menu_link, |menu, url| {
                        menu.entry("Copy Link", None, move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(url.to_string()));
                        })
                    })
            }))
        })
}
