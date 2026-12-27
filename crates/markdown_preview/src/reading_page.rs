//! The page a Markdown preview is read on: a column of limited width with a surface of its own,
//! and the sizes of text and the distances that go with it.

use gpui::{
    ClipboardItem, ContainerQuery, Entity, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, ScrollHandle, StatefulInteractiveElement as _, Styled as _,
    container_query, div, point, relative,
};
use markdown::{Markdown, MarkdownElement, MarkdownStyle};
use ui::{
    ContextMenu, FluentBuilder as _, GLASS_RADIUS_LARGE, READING_BLOCK_GAP, READING_CELL_PADDING_X,
    READING_CELL_PADDING_Y, READING_COLUMN_WIDTH, READING_HEADING_GAPS, READING_HEADING_SCALE,
    READING_LINE_HEIGHT, READING_LIST_GAP, READING_MARGIN, READING_NARROW_MARGIN,
    READING_NARROW_TAB_WIDTH, READING_SURFACE_OPACITY, rems, right_click_menu,
};

/// `style` with the measures of a page that is read. The conversation of an agent and the hints of
/// the editor are drawn by the same element, and keep theirs.
pub(crate) fn style(mut style: MarkdownStyle) -> MarkdownStyle {
    let line_height = relative(READING_LINE_HEIGHT);
    style.base_text_style.line_height = line_height;
    style.paragraph_line_height = line_height;
    style.paragraph_spacing = READING_BLOCK_GAP;
    style.list_spacing = READING_LIST_GAP;
    style.table_cell_padding = point(READING_CELL_PADDING_X, READING_CELL_PADDING_Y);
    let (above, below) = READING_HEADING_GAPS;
    style.heading.margin.top = Some(gpui::Length::Definite(above.into()));
    style.heading.margin.bottom = Some(gpui::Length::Definite(below.into()));
    style.heading_border_color = None;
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
    style
}

/// The rendered document on its page, which scrolls, with the menu of a right click.
pub(crate) fn scroll_area(
    content: MarkdownElement,
    markdown: Entity<Markdown>,
    scroll_handle: ScrollHandle,
    surface: Hsla,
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
            .child(menu(content, markdown));
        let page = div()
            .debug_selector(|| "markdown-preview-page".into())
            .w_full()
            .max_w(READING_COLUMN_WIDTH + READING_MARGIN * 2.)
            .mx_auto()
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
            .when(!is_narrow, |area| area.py_4())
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
