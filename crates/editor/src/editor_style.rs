use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use gpui::{
    Context, Font, HighlightStyle, Hsla, Pixels, Refineable as _, TextRun, TextStyle,
    TextStyleRefinement, Window,
};
use language::Point;
use multi_buffer::{MultiBufferRow, MultiBufferSnapshot, ToPoint as _};
use theme::{PlayerColor, StatusColors, SyntaxTheme};

use crate::{DisplayRow, Editor, MultiBufferOffset, display_map::DisplaySnapshot};

#[derive(Clone)]
pub struct EditorStyle {
    pub background: Hsla,
    pub border: Hsla,
    pub local_player: PlayerColor,
    pub text: TextStyle,
    pub scrollbar_width: Pixels,
    pub syntax: Arc<SyntaxTheme>,
    pub status: StatusColors,
    pub inlay_hints_style: HighlightStyle,
    pub unnecessary_code_fade: f32,
    pub show_underlines: bool,
    /// How far right of the caret an empty editor's placeholder starts, so that the caret doesn't
    /// cover its first letter.
    pub placeholder_inset: Pixels,
    pub row_text_styles: (usize, Vec<Option<TextStyleRefinement>>),
}

impl Default for EditorStyle {
    fn default() -> Self {
        static NONE_SYNTAX: std::sync::LazyLock<Arc<SyntaxTheme>> =
            std::sync::LazyLock::new(|| Arc::new(SyntaxTheme::default()));
        // Views build a style on every render, and these colors are parsed from their hex codes.
        static DARK_STATUS: std::sync::LazyLock<StatusColors> =
            std::sync::LazyLock::new(StatusColors::dark);
        Self {
            background: Hsla::default(),
            border: Hsla::default(),
            local_player: PlayerColor::default(),
            text: TextStyle::default(),
            scrollbar_width: Pixels::default(),
            syntax: NONE_SYNTAX.clone(),
            // HACK: Status colors don't have a real default.
            // We should look into removing the status colors from the editor
            // style and retrieve them directly from the theme.
            status: DARK_STATUS.clone(),
            inlay_hints_style: HighlightStyle::default(),
            unnecessary_code_fade: Default::default(),
            show_underlines: true,
            placeholder_inset: Pixels::ZERO,
            row_text_styles: (0, Vec::new()),
        }
    }
}

impl EditorStyle {
    pub(crate) fn display_row_text_styles(
        &self,
        snapshot: &DisplaySnapshot,
        rows: Range<DisplayRow>,
    ) -> Vec<Option<TextStyleRefinement>> {
        if self.row_text_styles.1.is_empty() {
            return Vec::new();
        }
        snapshot
            .row_infos(rows.start)
            .take((rows.end.0 - rows.start.0) as usize)
            .map(|info| {
                let row = info.buffer_row.or(info.wrapped_buffer_row)? as usize;
                self.row_text_styles.1.get(row).cloned().flatten()
            })
            .collect()
    }

    pub(crate) fn row_styles_at(
        &self,
        snapshot: &DisplaySnapshot,
        row: DisplayRow,
    ) -> Vec<Option<TextStyleRefinement>> {
        self.display_row_text_styles(snapshot, row..row + DisplayRow(1))
    }

    pub(crate) fn row_run(
        &self,
        style: &TextStyle,
        len: usize,
        row_styles: &[Option<TextStyleRefinement>],
    ) -> TextRun {
        let mut run = style.to_run(len);
        run.font = self.row_font(run.font, row_styles, 0);
        run
    }

    pub(crate) fn row_font(
        &self,
        base: Font,
        row_styles: &[Option<TextStyleRefinement>],
        row: usize,
    ) -> Font {
        let Some(refinement) = row_styles.get(row).and_then(Option::as_ref) else {
            return base;
        };
        let mut style = TextStyle {
            font_family: base.family,
            font_features: base.features,
            font_fallbacks: base.fallbacks,
            font_weight: base.weight,
            font_style: base.style,
            ..Default::default()
        };
        style.refine(refinement);
        style.font()
    }

    pub(crate) fn chunk_style<'a>(
        &self,
        base: &'a TextStyle,
        highlight: Option<HighlightStyle>,
    ) -> Cow<'a, TextStyle> {
        match highlight {
            Some(highlight) => Cow::Owned(base.clone().highlight(highlight)),
            None => Cow::Borrowed(base),
        }
    }
}

fn row_text(buffer: &MultiBufferSnapshot, row: u32) -> String {
    let end = Point::new(row, buffer.line_len(MultiBufferRow(row)));
    buffer.text_for_range(Point::new(row, 0)..end).collect()
}

fn fence_of_line(line: &str) -> Option<(u8, usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let line = &line[indent..];
    let bytes = line.as_bytes();
    let marker = *bytes.first()?;
    if marker != b'`' && marker != b'~' {
        return None;
    }
    let run = bytes.iter().take_while(|&&byte| byte == marker).count();
    (run >= 3).then_some((marker, run, &line[run..]))
}

fn open_fence_before(buffer: &MultiBufferSnapshot, row: u32) -> Option<(u8, usize)> {
    let mut open_fence = None;
    for line_number in 0..row {
        let line = row_text(buffer, line_number);
        let line = line.trim_end_matches([' ', '\t']);
        let Some((marker, run, rest)) = fence_of_line(&line) else {
            continue;
        };
        match open_fence {
            Some((open_marker, open_len)) => {
                if marker == open_marker && run >= open_len && rest.trim().is_empty() {
                    open_fence = None;
                }
            }
            None => {
                if marker == b'~' || !rest.contains('`') {
                    open_fence = Some((marker, run));
                }
            }
        }
    }
    open_fence
}

fn closes_open_fence(line: &str, (open_marker, open_len): (u8, usize)) -> bool {
    let line = line.trim_end_matches([' ', '\t']);
    let bytes = line.as_bytes();
    let Some(&marker) = bytes.first() else {
        return false;
    };
    if marker != open_marker {
        return false;
    }
    let run = bytes.iter().take_while(|&&byte| byte == marker).count();
    run >= open_len && line[run..].trim().is_empty()
}

fn closing_fence_line(buffer: &MultiBufferSnapshot, row: u32) -> bool {
    let Some(open) = open_fence_before(buffer, row) else {
        return false;
    };
    let line = row_text(buffer, row);
    closes_open_fence(line.trim_start_matches([' ', '\t']), open)
}

impl Editor {
    pub fn clear_indent_after_closing_fence(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (edits, new_selections) = {
            let selections = self
                .selections
                .all::<MultiBufferOffset>(&self.display_snapshot(cx));
            let multi_buffer = self.buffer.read(cx);
            let buffer = multi_buffer.snapshot(cx);
            let mut edits = Vec::new();
            let mut new_selections = Vec::with_capacity(selections.len());
            for selection in selections {
                let cursor = selection.head().to_point(&buffer);
                let mut new_cursor = cursor;
                if cursor.row > 0 && closing_fence_line(&buffer, cursor.row - 1) {
                    let fence_row = cursor.row - 1;
                    let fence_indent = buffer.indent_size_for_line(MultiBufferRow(fence_row)).len;
                    if fence_indent > 0 {
                        let start = buffer.point_to_offset(Point::new(fence_row, 0));
                        let end = buffer.point_to_offset(Point::new(fence_row, fence_indent));
                        edits.push((start..end, ""));
                    }
                    let indent = buffer.indent_size_for_line(MultiBufferRow(cursor.row));
                    if indent.len > 0 && cursor.column == indent.len {
                        let start = buffer.point_to_offset(Point::new(cursor.row, 0));
                        let end = buffer.point_to_offset(Point::new(cursor.row, indent.len));
                        edits.push((start..end, ""));
                        new_cursor = Point::new(cursor.row, 0);
                    }
                }
                new_selections.push(selection.map(|_| new_cursor));
            }
            (edits, new_selections)
        };
        if edits.is_empty() {
            return;
        }
        self.transact(window, cx, |editor, window, cx| {
            editor.edit(edits, cx);
            editor.change_selections(Default::default(), window, cx, |selections| {
                selections.select(new_selections);
            });
        });
    }

    pub fn strip_typed_fence_indent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (edits, new_selections) = {
            let selections = self
                .selections
                .all::<MultiBufferOffset>(&self.display_snapshot(cx));
            let multi_buffer = self.buffer.read(cx);
            let buffer = multi_buffer.snapshot(cx);
            let mut rows = Vec::new();
            for selection in &selections {
                let cursor = selection.head().to_point(&buffer);
                if rows.iter().any(|(row, _)| *row == cursor.row) {
                    continue;
                }
                if !closing_fence_line(&buffer, cursor.row) {
                    continue;
                }
                let indent = buffer.indent_size_for_line(MultiBufferRow(cursor.row)).len;
                if indent == 0 || cursor.column < indent {
                    continue;
                }
                rows.push((cursor.row, indent));
            }
            let mut edits = Vec::new();
            for (row, indent) in &rows {
                let start = buffer.point_to_offset(Point::new(*row, 0));
                let end = buffer.point_to_offset(Point::new(*row, *indent));
                edits.push((start..end, ""));
            }
            let new_selections = selections
                .into_iter()
                .map(|selection| {
                    selection.map(|offset| {
                        let point = offset.to_point(&buffer);
                        let removed = rows
                            .iter()
                            .find(|(row, _)| *row == point.row)
                            .map_or(0, |(_, indent)| *indent);
                        if point.column >= removed {
                            Point::new(point.row, point.column - removed)
                        } else {
                            point
                        }
                    })
                })
                .collect();
            (edits, new_selections)
        };
        if edits.is_empty() {
            return;
        }
        self.transact(window, cx, |editor, window, cx| {
            editor.edit(edits, cx);
            editor.change_selections(Default::default(), window, cx, |selections| {
                selections.select(new_selections);
            });
        });
    }
}
