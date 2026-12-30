use std::ops::Range;

use gpui::{AbsoluteLength, App, FontWeight, TextStyleRefinement, Window, px};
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

/// A cell with no more source characters than this is about 120 px wide at most.
const SHORT_CELL_CHARS: usize = 18;

/// The same in a table that has to fit its width, where four short cells stand side by side.
const FITTED_SHORT_CELL_CHARS: usize = 12;

fn can_break_at(character: char) -> bool {
    matches!(
        character,
        '\u{2E80}'..='\u{9FFF}'
            | '\u{A960}'..='\u{A97F}'
            | '\u{AC00}'..='\u{D7A3}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FF00}'..='\u{FF60}'
            | '\u{20000}'..='\u{2FA1F}'
    )
}

/// `break_code` counts paths and names in code as places where a cell may wrap.
/// How many characters of a cell are read, and whether they have a place to wrap.
fn cell_text(cell: &str, break_code: bool) -> (usize, bool) {
    let mut visible_characters = 0usize;
    let mut wrappable = false;
    let mut characters = cell.chars();
    while let Some(character) = characters.next() {
        if character == ']' && characters.clone().next() == Some('(') {
            characters.next();
            for skipped in characters.by_ref() {
                if skipped == ')' {
                    break;
                }
            }
            continue;
        }
        visible_characters += 1;
        wrappable |= character.is_whitespace()
            || can_break_at(character)
            || break_code && matches!(character, '/' | '\\' | '_' | '.' | ':');
    }
    (visible_characters, wrappable)
}

/// The width a long column starts from. The table adds the same to every column after that, so
/// a path or a name, which reads badly in pieces, starts wider than text that wraps at its
/// spaces. The starts of all columns together stay inside the narrowest window.
fn fitted_start(cell: &str, column_count: usize, min_width: Pixels) -> Pixels {
    if cell.trim().contains(char::is_whitespace) {
        return px(0.);
    }
    let others = column_count.saturating_sub(1).max(1) as f32;
    min_width / (others * others)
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
                .grid()
                .grid_cols_min_content_auto(column_count as u16)
                // Fills the pane, and shrinks no further than its columns do. A clip would
                // take that lower limit away, so the head rounds its own corners.
                .flex_auto()
                .relative(),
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
                this.w_full()
                    .grid_cols_min_content_auto(column_count as u16)
            })
            .when(!element.style.table_columns_min_size, |this| {
                this.grid_cols_max_content(column_count as u16)
            })
            .mb(element.style.paragraph_spacing)
            .when(element.style.table_outline_width > px(0.), |this| {
                this.border(element.style.table_outline_width)
                    .border_color(cx.theme().colors().border)
            })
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
    let style = if let Some(reading) = element.style.reading.as_ref() {
        TextStyleRefinement {
            font_weight: Some(FontWeight::SEMIBOLD),
            color: reading.table.header_text_color,
            ..Default::default()
        }
    } else {
        TextStyleRefinement {
            font_weight: Some(element.style.table_header_font_weight),
            font_size: element
                .style
                .table_header_font_size
                .map(AbsoluteLength::Pixels),
            line_height: element
                .style
                .table_header_line_height
                .map(|line_height| line_height.into()),
            color: element.style.table_header_text_color,
            ..Default::default()
        }
    };
    builder.push_text_style(style);
}

/// A short cell stays on one line, a long one may wrap.
fn set_cell_width(style: &MarkdownStyle, content_div: Div, cell: &str, column_count: usize) -> Div {
    let Some(min_width) = style
        .reading
        .as_ref()
        .and_then(|reading| reading.table.min_wrap_width)
        .or(style.table_min_wrap_width)
    else {
        return content_div;
    };
    let in_conversation = style.table_fit_columns > 0;
    let fitted = in_conversation && column_count <= style.table_fit_columns;
    // A short cell stays on one line; a long one may wrap down to the minimum.
    // Characters, not bytes, of which a Cyrillic letter takes two. Stops at the limit.
    let is_long = if style.reading.is_some() {
        cell.chars().nth(SHORT_CELL_CHARS).is_some()
    } else {
        let (characters, wrappable) = cell_text(cell.trim(), in_conversation);
        let short_chars = if fitted {
            FITTED_SHORT_CELL_CHARS
        } else {
            SHORT_CELL_CHARS
        };
        characters > short_chars && wrappable
    };
    if !is_long {
        content_div.whitespace_nowrap()
    } else if fitted {
        // Taffy takes an explicit minimum for the column's instead of the unwrapped
        // text, so that the long columns shrink as far as the width needs.
        content_div.min_w(fitted_start(cell, column_count, min_width))
    } else {
        content_div.min_w(min_width)
    }
}

pub(crate) fn push_table_cell(
    element: &MarkdownElement,
    builder: &mut MarkdownElementBuilder,
    range: &Range<usize>,
    markdown_end: usize,
    source: &str,
    cx: &mut App,
) {
    builder.table.start_cell();
    let is_header = builder.table.in_head;
    let row_index = builder.table.row_index;
    let col_index = builder.table.col_index;
    let column_count = builder.table.alignments.len();
    let alignment = builder.table.current_cell_alignment();
    let text_align = alignment
        .and_then(alignment_to_text_align)
        .unwrap_or(element.style.base_text_style.text_align);
    let cell_padding_x = element.style.table_cell_padding.x;
    let cell_padding_y = element.style.table_cell_padding.y;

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
        .px(cell_padding_x)
        .py(cell_padding_y)
        .when(
            col_index > 0 && element.style.table_column_gap > px(0.),
            |this| this.pl(cell_padding_x + element.style.table_column_gap),
        )
        .line_height(element.style.paragraph_line_height);
    if is_header {
        cell_div = cell_div
            .when_some(element.style.table_header_font_size, |this, font_size| {
                this.text_size(font_size)
            })
            .when_some(
                element.style.table_header_line_height,
                |this, line_height| this.line_height(line_height),
            );
    }

    if let Some(reading) = element.style.reading.as_ref() {
        let table_style = &reading.table;
        cell_div = cell_div
            .border_color(table_style.separator_color)
            .when(!is_header, |this| {
                this.border_t_1().pt((cell_padding_y - px(1.)).max(px(0.)))
            })
            .when(is_header, |this| this.bg(table_style.header_fill))
            .when(is_header && col_index == 0, |this| {
                this.rounded_tl(table_style.corner_radius)
            })
            .when(is_header && col_index + 1 == column_count, |this| {
                this.rounded_tr(table_style.corner_radius)
            });
    } else {
        cell_div = cell_div
            .border_color(cx.theme().colors().border)
            .when(element.style.table_cell_borders && col_index > 0, |this| {
                this.border_l_1()
            })
            .when(element.style.table_cell_borders && row_index > 0, |this| {
                this.border_t_1()
            });
        if is_header {
            match element.style.table_header_background {
                Some(background) if !background.is_transparent() => {
                    cell_div = cell_div.bg(background);
                }
                None => {
                    cell_div = cell_div.bg(cx.theme().colors().title_bar_background);
                }
                Some(_) => {}
            }
            if let Some(color) = element.style.table_header_bottom_border_color {
                cell_div = cell_div
                    .border_b_1()
                    .border_color(color)
                    .pb((cell_padding_y - px(1.)).max(px(0.)));
            }
        } else if element.style.table_row_stripes && row_index % 2 == 1 {
            cell_div = cell_div.bg(cx.theme().colors().panel_background);
        }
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
    let in_conversation = element.style.table_fit_columns > 0;
    let mut content_div = div()
        .flex()
        .flex_col()
        .w_full()
        .debug_selector(move || {
            if is_header {
                format!("markdown_table_header_content_{col_index}")
            } else {
                format!("markdown_table_content_{row_index}_{col_index}")
            }
        })
        .when(!in_conversation, |this| this.flex_1())
        .when(
            !in_conversation && element.style.reading.is_none(),
            |this| this.justify_center(),
        )
        .text_align(text_align);
    let cell = source.get(range.clone()).unwrap_or_default();
    content_div = set_cell_width(&element.style, content_div, cell, column_count);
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
