use std::ops::Range;

use gpui::{
    App, FontStyle, FontWeight, Hsla, Pixels, Stateful, StrikethroughStyle, TextAlign,
    TextStyleRefinement, UnderlineStyle,
};
use pulldown_cmark::Alignment;
use ui::prelude::*;

use crate::html::html_parser::{
    HtmlHighlightStyle, HtmlImage, HtmlParagraph, HtmlParagraphChunk, ParsedHtmlBlock,
    ParsedHtmlElement, ParsedHtmlList, ParsedHtmlListItemType, ParsedHtmlTable,
    ParsedHtmlTableColumn, ParsedHtmlTableRow, ParsedHtmlText,
};
use crate::{
    LinkUnderline, MarkdownElement, MarkdownElementBuilder, ReadingBlockKind, ReadingTable,
};

pub(crate) struct HtmlSourceAllocator {
    source_range: Range<usize>,
    next_source_index: usize,
}

impl HtmlSourceAllocator {
    pub(crate) fn new(source_range: Range<usize>) -> Self {
        Self {
            next_source_index: source_range.start,
            source_range,
        }
    }

    pub(crate) fn allocate(&mut self, requested_len: usize) -> Range<usize> {
        let remaining = self.source_range.end.saturating_sub(self.next_source_index);
        let len = requested_len.min(remaining);
        let start = self.next_source_index;
        let end = start + len;
        self.next_source_index = end;
        start..end
    }
}

impl MarkdownElement {
    pub(crate) fn render_html_block(
        &self,
        block: &ParsedHtmlBlock,
        builder: &mut MarkdownElementBuilder,
        markdown_end: usize,
        cx: &mut App,
    ) {
        let mut source_allocator = HtmlSourceAllocator::new(block.source_range.clone());
        self.render_html_elements(
            &block.children,
            &mut source_allocator,
            builder,
            markdown_end,
            cx,
        );
    }

    fn render_html_elements(
        &self,
        elements: &[ParsedHtmlElement],
        source_allocator: &mut HtmlSourceAllocator,
        builder: &mut MarkdownElementBuilder,
        markdown_end: usize,
        cx: &mut App,
    ) {
        for element in elements {
            self.render_html_element(element, source_allocator, builder, markdown_end, cx);
        }
    }

    fn render_html_element(
        &self,
        element: &ParsedHtmlElement,
        source_allocator: &mut HtmlSourceAllocator,
        builder: &mut MarkdownElementBuilder,
        markdown_end: usize,
        cx: &mut App,
    ) {
        let Some(source_range) = element.source_range() else {
            return;
        };

        match element {
            ParsedHtmlElement::Paragraph(paragraph) => {
                self.push_markdown_paragraph(
                    builder,
                    &source_range,
                    markdown_end,
                    paragraph.text_align,
                );
                self.render_html_paragraph(
                    &paragraph.contents,
                    source_allocator,
                    builder,
                    cx,
                    markdown_end,
                );
                self.pop_markdown_paragraph(builder);
            }
            ParsedHtmlElement::Heading(heading) => {
                self.push_markdown_heading(
                    builder,
                    heading.level,
                    &heading.source_range,
                    markdown_end,
                    heading.text_align,
                );
                self.render_html_paragraph(
                    &heading.contents,
                    source_allocator,
                    builder,
                    cx,
                    markdown_end,
                );
                self.pop_markdown_heading(builder);
            }
            ParsedHtmlElement::List(list) => {
                self.render_html_list(list, source_allocator, builder, markdown_end, cx);
            }
            ParsedHtmlElement::BlockQuote(block_quote) => {
                self.push_markdown_block_quote(
                    builder,
                    None,
                    &block_quote.source_range,
                    markdown_end,
                );
                self.render_html_elements(
                    &block_quote.children,
                    source_allocator,
                    builder,
                    markdown_end,
                    cx,
                );
                self.pop_markdown_block_quote(builder);
            }
            ParsedHtmlElement::Table(table) => {
                self.render_html_table(table, source_allocator, builder, markdown_end, cx);
            }
            ParsedHtmlElement::Image(image) => {
                if let Some(reading) = self.style.reading.as_ref() {
                    builder.pending_image_top_margin = builder.reading_gap_before(
                        ReadingBlockKind::Image,
                        reading,
                        self.style.paragraph_spacing,
                    );
                }
                self.render_html_image(image, builder, cx);
                builder.pending_image_top_margin = None;
            }
        }
    }

    fn render_html_list(
        &self,
        list: &ParsedHtmlList,
        source_allocator: &mut HtmlSourceAllocator,
        builder: &mut MarkdownElementBuilder,
        markdown_end: usize,
        cx: &mut App,
    ) {
        let is_nested = !builder.list_stack.is_empty();
        let reading_gap = self.style.reading.as_ref().and_then(|reading| {
            builder.reading_gap_before(
                ReadingBlockKind::List,
                reading,
                self.style.paragraph_spacing,
            )
        });
        let list_div = if let Some(reading) = self.style.reading.as_ref() {
            div()
                .pl(reading.list_indent)
                .when(!is_nested && reading_gap.is_some(), |this| {
                    this.mt(reading_gap.unwrap_or(px(0.))).mb(px(0.))
                })
                .when(is_nested, |this| {
                    this.mt(reading.list_item_spacing).mb(px(0.))
                })
        } else {
            div().pl(self.style.list_indent)
        };
        builder.push_list(None, &[]);
        builder.push_div(list_div, &list.source_range, markdown_end);

        for list_item in &list.items {
            let bullet = match list_item.item_type {
                ParsedHtmlListItemType::Ordered(order) => html_list_item_prefix(
                    order as usize,
                    list.ordered,
                    list.depth.saturating_sub(1) as usize,
                ),
                ParsedHtmlListItemType::Unordered => {
                    html_list_item_prefix(1, false, list.depth.saturating_sub(1) as usize)
                }
            };
            let marker_width = self
                .style
                .reading
                .as_ref()
                .map(|reading| reading.list_marker_width)
                .or(self.style.list_marker_width);
            let marker_color = self
                .style
                .reading
                .as_ref()
                .map(|_| cx.theme().colors().text_muted)
                .or(self.style.list_marker_color);
            let mut bullet_div = div();
            if let Some(width) = marker_width {
                bullet_div = bullet_div.w(width).flex_none();
            }
            if let Some(color) = marker_color {
                bullet_div = bullet_div.text_color(color);
            }
            let bullet = bullet_div.child(bullet).into_any_element();

            self.push_markdown_list_item(builder, bullet, &list_item.source_range, markdown_end);
            self.render_html_elements(
                &list_item.content,
                source_allocator,
                builder,
                markdown_end,
                cx,
            );
            self.pop_markdown_list_item(builder);
        }

        builder.pop_div();
        builder.pop_list();
    }

    fn render_html_table(
        &self,
        table: &ParsedHtmlTable,
        source_allocator: &mut HtmlSourceAllocator,
        builder: &mut MarkdownElementBuilder,
        markdown_end: usize,
        cx: &mut App,
    ) {
        let table_gap = self.style.reading.as_ref().and_then(|reading| {
            builder.reading_gap_before(
                ReadingBlockKind::Table,
                reading,
                self.style.paragraph_spacing,
            )
        });
        let has_caption = table.caption.is_some();
        self.render_html_table_caption(
            table,
            source_allocator,
            builder,
            cx,
            markdown_end,
            table_gap,
        );

        let actual_header_column_count = html_table_columns_count(&table.header);
        let actual_body_column_count = html_table_columns_count(&table.body);
        // Grid column counts go through GPUI's u16 spans, so cap there instead of wrapping.
        let max_column_count = actual_header_column_count
            .max(actual_body_column_count)
            .min(usize::from(u16::MAX));

        if max_column_count == 0 {
            return;
        }

        let total_rows = table.header.len() + table.body.len();
        let mut grid_occupied = vec![vec![false; max_column_count]; total_rows];
        let layout = self.html_table_layout(table, total_rows, max_column_count, cx);

        builder.push_div(
            div()
                .flex()
                .when(!has_caption && table_gap.is_some(), |this| {
                    this.mt(table_gap.unwrap_or(px(0.)))
                }),
            &table.source_range,
            markdown_end,
        );
        let table_div = self.html_table_grid_div(&layout);
        builder.push_div(table_div, &table.source_range, markdown_end);

        for (row_index, row) in table.header.iter().chain(table.body.iter()).enumerate() {
            self.render_html_table_row(
                row,
                row_index,
                &layout,
                &mut grid_occupied,
                source_allocator,
                builder,
                markdown_end,
                cx,
            );
        }

        builder.pop_div();
        builder.pop_div();
    }

    fn render_html_table_caption(
        &self,
        table: &ParsedHtmlTable,
        source_allocator: &mut HtmlSourceAllocator,
        builder: &mut MarkdownElementBuilder,
        cx: &mut App,
        markdown_end: usize,
        gap: Option<Pixels>,
    ) {
        let Some(caption) = &table.caption else {
            return;
        };
        builder.push_div(
            div().when(!self.style.height_is_multiple_of_line_height, |el| {
                el.mb_2()
                    .line_height(rems(1.3))
                    .when_some(gap, |el, gap| el.mt(gap))
            }),
            &table.source_range,
            markdown_end,
        );
        self.render_html_paragraph(caption, source_allocator, builder, cx, markdown_end);
        builder.pop_div();
    }

    fn html_table_layout<'a>(
        &'a self,
        table: &'a ParsedHtmlTable,
        total_rows: usize,
        max_column_count: usize,
        cx: &App,
    ) -> HtmlTableLayout<'a> {
        let reading = self.style.reading.as_ref().map(|reading| &reading.table);
        let (padding_x, padding_y) = if reading.is_some() {
            (
                self.style.table_cell_padding.x,
                self.style.table_cell_padding.y,
            )
        } else {
            (px(8.), px(4.))
        };
        let border = reading.map_or(cx.theme().colors().border, |table| table.separator_color);
        let header_fill = reading.map_or(cx.theme().colors().title_bar_background, |table| {
            table.header_fill
        });
        // In a conversation HTML tables are as open as the Markdown ones beside them.
        let (border, header_fill) = match self.style.table_header_bottom_border_color {
            Some(separator) if self.style.table_fit_columns > 0 => {
                (separator, gpui::transparent_black())
            }
            Some(_) | None => (border, header_fill),
        };
        HtmlTableLayout {
            padding_x,
            padding_y,
            border,
            header_fill,
            reading,
            source_range: &table.source_range,
            total_rows,
            max_column_count,
        }
    }

    fn html_table_grid_div(&self, layout: &HtmlTableLayout<'_>) -> Stateful<Div> {
        let reading_table = layout.reading;
        div()
            .id(("html-table", layout.source_range.start))
            .min_w_0()
            .grid()
            .when(self.style.table_columns_min_size, |this| {
                this.w_full()
                    .grid_cols_min_content(layout.max_column_count as u16)
            })
            .when(!self.style.table_columns_min_size, |this| {
                this.grid_cols_max_content(layout.max_column_count as u16)
            })
            .when(reading_table.is_some(), |this| this.mb(px(0.)))
            .when(reading_table.is_none(), |this| this.mb_2())
            .border(px(if self.style.table_fit_columns > 0 {
                0.
            } else if reading_table.is_some() {
                1.
            } else {
                1.5
            }))
            .border_color(layout.border)
            .when_some(reading_table, |this, table_style| {
                this.rounded(table_style.corner_radius)
            })
            .when(reading_table.is_none(), |this| this.rounded_sm())
            .overflow_hidden()
    }

    fn render_html_table_row(
        &self,
        row: &ParsedHtmlTableRow,
        row_index: usize,
        layout: &HtmlTableLayout<'_>,
        grid_occupied: &mut [Vec<bool>],
        source_allocator: &mut HtmlSourceAllocator,
        builder: &mut MarkdownElementBuilder,
        markdown_end: usize,
        cx: &mut App,
    ) {
        let mut column_index = 0;

        for cell in &row.columns {
            while column_index < layout.max_column_count && grid_occupied[row_index][column_index] {
                column_index += 1;
            }

            if column_index >= layout.max_column_count {
                break;
            }

            self.render_html_table_cell(
                cell,
                row_index,
                column_index,
                layout,
                grid_occupied,
                source_allocator,
                builder,
                markdown_end,
                cx,
            );

            column_index = column_index.saturating_add(cell.col_span);
        }

        self.render_html_table_row_gaps(
            row_index,
            column_index,
            layout,
            grid_occupied,
            builder,
            markdown_end,
            cx,
        );
    }

    fn render_html_table_cell(
        &self,
        cell: &ParsedHtmlTableColumn,
        row_index: usize,
        column_index: usize,
        layout: &HtmlTableLayout<'_>,
        grid_occupied: &mut [Vec<bool>],
        source_allocator: &mut HtmlSourceAllocator,
        builder: &mut MarkdownElementBuilder,
        markdown_end: usize,
        cx: &mut App,
    ) {
        let max_span = layout.max_column_count.saturating_sub(column_index);
        let text_align = match cell.alignment {
            Alignment::Left => TextAlign::Left,
            Alignment::Center => TextAlign::Center,
            Alignment::Right => TextAlign::Right,
            _ => self.style.base_text_style.text_align,
        };

        let effective_col_span = cell.col_span.min(max_span);
        let effective_row_span = cell
            .row_span
            .min(layout.total_rows.saturating_sub(row_index));
        let mut cell_div = div()
            .col_span(effective_col_span.min(usize::from(u16::MAX)) as u16)
            .row_span(effective_row_span.min(usize::from(u16::MAX)) as u16)
            .flex()
            .flex_col()
            .when(column_index > 0, |this| this.border_l_1())
            .when(row_index > 0, |this| this.border_t_1())
            .border_color(layout.border)
            .px(layout.padding_x)
            .py(layout.padding_y)
            .h_full()
            .when(cell.is_header, |this| this.bg(layout.header_fill))
            .when(
                !cell.is_header && row_index % 2 == 1 && layout.reading.is_none(),
                |this| this.bg(cx.theme().colors().panel_background),
            );

        cell_div = match cell.alignment {
            Alignment::Center => cell_div.items_center(),
            Alignment::Right => cell_div.items_end(),
            _ => cell_div,
        };

        let mut cell_text_style = TextStyleRefinement {
            text_align: Some(text_align),
            ..Default::default()
        };
        if cell.is_header
            && let Some(table_style) = layout.reading
        {
            cell_text_style.font_weight = Some(FontWeight::SEMIBOLD);
            cell_text_style.color = table_style.header_text_color;
        }
        builder.push_text_style(cell_text_style);
        builder.push_div(cell_div, layout.source_range, markdown_end);
        builder.push_div(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .w_full()
                .when(layout.reading.is_none(), |this| this.justify_center())
                .text_align(text_align),
            layout.source_range,
            markdown_end,
        );
        self.render_html_paragraph(&cell.children, source_allocator, builder, cx, markdown_end);
        builder.pop_div();
        builder.pop_div();
        builder.pop_text_style();

        // Mark only the cells inside the grid: a span left over from an unbounded
        // attribute must not become an unbounded loop.
        for row_offset in 0..effective_row_span {
            if let Some(occupied_row) = grid_occupied.get_mut(row_index.saturating_add(row_offset))
            {
                for column_offset in 0..effective_col_span {
                    if let Some(occupied) =
                        occupied_row.get_mut(column_index.saturating_add(column_offset))
                    {
                        *occupied = true;
                    }
                }
            }
        }
    }

    fn render_html_table_row_gaps(
        &self,
        row_index: usize,
        mut column_index: usize,
        layout: &HtmlTableLayout<'_>,
        grid_occupied: &[Vec<bool>],
        builder: &mut MarkdownElementBuilder,
        markdown_end: usize,
        cx: &App,
    ) {
        while column_index < layout.max_column_count {
            if grid_occupied[row_index][column_index] {
                column_index += 1;
                continue;
            }

            builder.push_div(
                div()
                    .when(column_index > 0, |this| this.border_l_1())
                    .when(row_index > 0, |this| this.border_t_1())
                    .border_color(layout.border)
                    .when(layout.reading.is_none() && row_index % 2 == 1, |this| {
                        this.bg(cx.theme().colors().panel_background)
                    }),
                layout.source_range,
                markdown_end,
            );
            builder.pop_div();
            column_index += 1;
        }
    }

    fn render_html_paragraph(
        &self,
        paragraph: &HtmlParagraph,
        source_allocator: &mut HtmlSourceAllocator,
        builder: &mut MarkdownElementBuilder,
        cx: &mut App,
        _markdown_end: usize,
    ) {
        for chunk in paragraph {
            match chunk {
                HtmlParagraphChunk::Text(text) => {
                    self.render_html_text(text, source_allocator, builder, cx);
                }
                HtmlParagraphChunk::Image(image) => {
                    self.render_html_image(image, builder, cx);
                }
            }
        }
    }

    fn render_html_text(
        &self,
        text: &ParsedHtmlText,
        source_allocator: &mut HtmlSourceAllocator,
        builder: &mut MarkdownElementBuilder,
        cx: &mut App,
    ) {
        let text_contents = text.contents.as_ref();
        if text_contents.is_empty() {
            return;
        }

        let allocated_range = source_allocator.allocate(text_contents.len());
        let allocated_len = allocated_range.end.saturating_sub(allocated_range.start);

        let mut boundaries = vec![0, text_contents.len()];
        for (range, _) in &text.highlights {
            boundaries.push(range.start);
            boundaries.push(range.end);
        }
        for (range, _) in &text.links {
            boundaries.push(range.start);
            boundaries.push(range.end);
        }
        boundaries.sort_unstable();
        boundaries.dedup();

        for &[start, end] in boundaries.array_windows::<2>() {
            if start >= end {
                continue;
            }

            let source_start = allocated_range.start + start.min(allocated_len);
            let source_end = allocated_range.start + end.min(allocated_len);
            if source_start >= source_end {
                continue;
            }

            let mut refinement = TextStyleRefinement::default();
            let mut has_refinement = false;

            for (highlight_range, style) in &text.highlights {
                if highlight_range.start < end && highlight_range.end > start {
                    apply_html_highlight_style(&mut refinement, style);
                    has_refinement = true;
                }
            }

            let link = text.links.iter().find_map(|(link_range, link)| {
                if link_range.start < end && link_range.end > start {
                    Some(link.clone())
                } else {
                    None
                }
            });

            if let Some(link) = link.as_ref() {
                let link_range = source_start..source_end;
                builder.push_link(link.clone(), link_range.clone());
                let mut link_style = self
                    .style
                    .link_callback
                    .as_ref()
                    .and_then(|callback| callback(link.as_ref(), cx))
                    .unwrap_or_else(|| self.style.link.clone());
                if self.style.link_underline == LinkUnderline::OnHover
                    && builder.hovered_link_range.as_ref() != Some(&link_range)
                {
                    link_style.underline = None;
                }
                builder.push_text_style(link_style);
            }

            if has_refinement {
                builder.push_text_style(refinement);
            }

            builder.push_text(&text_contents[start..end], source_start..source_end);

            if has_refinement {
                builder.pop_text_style();
            }

            if link.is_some() {
                builder.pop_text_style();
            }
        }
    }

    fn render_html_image(&self, image: &HtmlImage, builder: &mut MarkdownElementBuilder, cx: &App) {
        let Some(source) = self
            .image_resolver
            .as_ref()
            .and_then(|resolve| resolve(image.dest_url.as_ref(), cx))
        else {
            return;
        };

        self.push_markdown_image(
            builder,
            &image.source_range,
            source,
            image.dest_url.clone(),
            image.alt_text.clone(),
            image.width,
            image.height,
            cx,
        );
    }
}

struct HtmlTableLayout<'a> {
    padding_x: Pixels,
    padding_y: Pixels,
    border: Hsla,
    header_fill: Hsla,
    reading: Option<&'a ReadingTable>,
    source_range: &'a Range<usize>,
    total_rows: usize,
    max_column_count: usize,
}

fn apply_html_highlight_style(refinement: &mut TextStyleRefinement, style: &HtmlHighlightStyle) {
    if style.weight != FontWeight::default() {
        refinement.font_weight = Some(style.weight);
    }

    if style.oblique {
        refinement.font_style = Some(FontStyle::Oblique);
    } else if style.italic {
        refinement.font_style = Some(FontStyle::Italic);
    }

    if style.underline {
        refinement.underline = Some(UnderlineStyle {
            thickness: px(1.),
            color: None,
            ..Default::default()
        });
    }

    if style.strikethrough {
        refinement.strikethrough = Some(StrikethroughStyle {
            thickness: px(1.),
            color: None,
        });
    }
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn html_list_item_prefix(order: usize, ordered: bool, depth: usize) -> String {
    let index = order.saturating_sub(1);
    const NUMBERED_PREFIXES_1: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    const NUMBERED_PREFIXES_2: &str = "abcdefghijklmnopqrstuvwxyz";
    const BULLETS: [&str; 5] = ["•", "◦", "▪", "‣", "⁃"];

    if ordered {
        match depth {
            0 => format!("{}. ", order),
            1 => format!(
                "{}. ",
                NUMBERED_PREFIXES_1
                    .chars()
                    .nth(index % NUMBERED_PREFIXES_1.len())
                    .unwrap()
            ),
            _ => format!(
                "{}. ",
                NUMBERED_PREFIXES_2
                    .chars()
                    .nth(index % NUMBERED_PREFIXES_2.len())
                    .unwrap()
            ),
        }
    } else {
        let depth = depth.min(BULLETS.len() - 1);
        format!("{} ", BULLETS[depth])
    }
}

fn html_table_columns_count(rows: &[ParsedHtmlTableRow]) -> usize {
    let mut actual_column_count = 0;
    for row in rows {
        let row_column_count = row.columns.iter().fold(0usize, |count, column| {
            count.saturating_add(column.col_span)
        });
        actual_column_count = actual_column_count.max(row_column_count);
    }
    actual_column_count
}

#[cfg(test)]
mod tests {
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
}
