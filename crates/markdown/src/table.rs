use std::ops::Range;

use gpui::{App, FontWeight, TextStyleRefinement, Window, px};
use pulldown_cmark::Alignment;
use ui::{GLASS_RADIUS_XSMALL, ScrollAxes, Scrollbars, WithScrollbar, prelude::*};

use crate::{
    MarkdownElement, MarkdownElementBuilder, MarkdownStyle, ReadingBlockKind,
    alignment_to_text_align,
};

#[derive(Default)]
pub(crate) struct TableState {
    pub(crate) alignments: Vec<Alignment>,
    pub(crate) in_head: bool,
    pub(crate) in_cell: bool,
    pub(crate) row_index: usize,
    pub(crate) col_index: usize,
}

impl TableState {
    pub(crate) fn start(&mut self, alignments: Vec<Alignment>) {
        self.alignments = alignments;
        self.in_head = false;
        self.in_cell = false;
        self.row_index = 0;
        self.col_index = 0;
    }

    pub(crate) fn end(&mut self) {
        self.alignments.clear();
        self.in_head = false;
        self.in_cell = false;
        self.row_index = 0;
        self.col_index = 0;
    }

    pub(crate) fn start_head(&mut self) {
        self.in_head = true;
    }

    pub(crate) fn end_head(&mut self) {
        self.in_head = false;
    }

    pub(crate) fn start_row(&mut self) {
        self.col_index = 0;
    }

    pub(crate) fn end_row(&mut self) {
        self.row_index += 1;
    }

    pub(crate) fn start_cell(&mut self) {
        self.in_cell = true;
    }

    pub(crate) fn end_cell(&mut self) {
        self.in_cell = false;
        self.col_index += 1;
    }

    pub(crate) fn current_cell_alignment(&self) -> Option<Alignment> {
        if self.alignments.is_empty() {
            return None;
        }
        self.alignments.get(self.col_index).copied()
    }
}

pub(crate) fn push_table(
    element: &MarkdownElement,
    builder: &mut MarkdownElementBuilder,
    range: &Range<usize>,
    markdown_end: usize,
    alignments: &[Alignment],
    window: &mut Window,
    cx: &mut App,
) {
    builder.table.start(alignments.to_vec());
    let column_count = alignments.len();
    if let Some(reading) = element.style.reading.as_ref() {
        let table_style = &reading.table;
        let gap = builder
            .reading_gap_before(
                ReadingBlockKind::Table,
                reading,
                element.style.paragraph_spacing,
            )
            .unwrap_or(px(0.));
        let scroll = div()
            .id(("table-scroll", range.start))
            .flex()
            .w_full()
            .min_w_0()
            .mt(gap)
            .mb(px(0.))
            .rounded(table_style.corner_radius)
            .restrict_scroll_to_axis()
            .custom_scrollbars(
                Scrollbars::new(ScrollAxes::Horizontal)
                    .id(("markdown-table-scrollbar", range.start))
                    .notify_content(),
                window,
                cx,
            );
        builder.push_div(scroll, range, markdown_end);
        builder.push_div(
            div()
                .id(("table", range.start))
                .debug_selector(|| "markdown_table".into())
                .min_w_0()
                .grid()
                .grid_cols_max_content(column_count as u16)
                .flex_none()
                .relative()
                .rounded(table_style.corner_radius)
                .overflow_hidden(),
            range,
            markdown_end,
        );
        return;
    }

    builder.push_div(div().flex(), range, markdown_end);
    builder.push_div(
        div()
            .id(("table", range.start))
            .debug_selector(|| "markdown_table".into())
            .min_w_0()
            .grid()
            .when(element.style.table_columns_min_size, |this| {
                this.w_full().grid_cols_min_content(column_count as u16)
            })
            .when(!element.style.table_columns_min_size, |this| {
                this.grid_cols_max_content(column_count as u16)
            })
            .mb(px(8.))
            .border(px(1.5))
            .border_color(cx.theme().colors().border)
            .rounded(GLASS_RADIUS_XSMALL)
            .restrict_scroll_to_axis()
            .custom_scrollbars(
                Scrollbars::new(ScrollAxes::Horizontal)
                    .id(("markdown-table-scrollbar", range.start))
                    .notify_content(),
                window,
                cx,
            ),
        range,
        markdown_end,
    );
}

pub(crate) fn push_table_head(element: &MarkdownElement, builder: &mut MarkdownElementBuilder) {
    builder.table.start_head();
    let mut style = TextStyleRefinement {
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    if let Some(reading) = element.style.reading.as_ref() {
        style.color = reading.table.header_text_color;
    }
    builder.push_text_style(style);
}

pub(crate) fn push_table_cell(
    element: &MarkdownElement,
    builder: &mut MarkdownElementBuilder,
    range: &Range<usize>,
    markdown_end: usize,
    cx: &mut App,
) {
    builder.table.start_cell();
    let is_header = builder.table.in_head;
    let row_index = builder.table.row_index;
    let col_index = builder.table.col_index;
    let alignment = builder.table.current_cell_alignment();
    let text_align = alignment
        .and_then(alignment_to_text_align)
        .unwrap_or(element.style.base_text_style.text_align);

    let mut cell_div = div()
        .debug_selector(|| {
            if is_header {
                format!("markdown_table_header_cell_{col_index}")
            } else {
                format!("markdown_table_cell_{row_index}_{col_index}")
            }
        })
        .flex()
        .flex_col()
        .h_full()
        .px(element.style.table_cell_padding.x)
        .py(element.style.table_cell_padding.y);

    let max_cell_width = element
        .style
        .reading
        .as_ref()
        .and_then(|reading| reading.table.max_cell_width);
    if let Some(reading) = element.style.reading.as_ref() {
        let table_style = &reading.table;
        cell_div = cell_div
            .border_color(table_style.separator_color)
            .when(row_index > 0, |this| this.border_t_1())
            .when(is_header, |this| this.bg(table_style.header_fill));
        if let Some(max_width) = max_cell_width {
            cell_div = cell_div.max_w(max_width + element.style.table_cell_padding.x * 2.);
        }
    } else {
        cell_div = cell_div
            .when(col_index > 0, |this| this.border_l_1())
            .when(row_index > 0, |this| this.border_t_1())
            .border_color(cx.theme().colors().border)
            .when(is_header, |this| {
                this.bg(cx.theme().colors().title_bar_background)
            })
            .when(!is_header && row_index % 2 == 1, |this| {
                this.bg(cx.theme().colors().panel_background)
            });
    }

    cell_div = match alignment {
        Some(Alignment::Center) => cell_div.items_center(),
        Some(Alignment::Right) => cell_div.items_end(),
        _ => cell_div,
    };

    builder.push_text_style(TextStyleRefinement {
        text_align: Some(text_align),
        ..Default::default()
    });
    builder.push_div(cell_div, range, markdown_end);
    let mut content_div = div()
        .flex()
        .flex_col()
        .flex_1()
        .w_full()
        .text_align(text_align);
    if let Some(max_width) = max_cell_width {
        content_div = content_div.max_w(max_width);
    }
    builder.push_div(content_div, range, markdown_end);
}

pub(crate) fn finish_table(style: &MarkdownStyle, builder: &mut MarkdownElementBuilder) {
    let Some(reading) = style.reading.as_ref() else {
        return;
    };
    let table_style = &reading.table;
    let overlay = div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .rounded(table_style.corner_radius)
        .border_1()
        .border_color(table_style.separator_color);
    builder.modify_current_div(|div| div.child(overlay));
}

#[cfg(test)]
mod tests {
    use super::TableState;
    use pulldown_cmark::Alignment;

    #[test]
    fn table_state_current_cell_alignment_follows_columns() {
        let mut table = TableState::default();
        table.start(vec![Alignment::Left, Alignment::Right, Alignment::None]);

        table.start_head();
        assert_eq!(table.current_cell_alignment(), Some(Alignment::Left));
        table.end_cell();
        assert_eq!(table.current_cell_alignment(), Some(Alignment::Right));
        table.end_cell();
        assert_eq!(table.current_cell_alignment(), Some(Alignment::None));
        table.end_cell();
        table.end_head();

        table.start_row();
        assert_eq!(table.current_cell_alignment(), Some(Alignment::Left));
        table.end_cell();
        assert_eq!(table.current_cell_alignment(), Some(Alignment::Right));
        table.end_cell();
        assert_eq!(table.current_cell_alignment(), Some(Alignment::None));
        table.end_cell();
        table.end_row();

        table.end();
        assert_eq!(table.current_cell_alignment(), None);
    }

    #[test]
    fn table_state_current_cell_alignment_outside_table() {
        let table = TableState::default();
        assert_eq!(table.current_cell_alignment(), None);
    }

    #[test]
    fn table_state_tracks_whether_inside_a_cell() {
        let mut table = TableState::default();
        assert!(!table.in_cell);

        table.start(vec![Alignment::Left]);
        assert!(!table.in_cell);
        table.start_head();
        table.start_cell();
        assert!(table.in_cell);
        table.end_cell();
        assert!(!table.in_cell);
        table.end_head();

        table.start_row();
        table.start_cell();
        assert!(table.in_cell);
        table.end();
        assert!(!table.in_cell);
    }
}
