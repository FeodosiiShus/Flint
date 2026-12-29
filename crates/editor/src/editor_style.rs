use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use gpui::{
    Context, Font, HighlightStyle, Hsla, Pixels, Refineable as _, TextStyle, TextStyleRefinement,
    Window,
};
use language::Point;
use multi_buffer::{MultiBufferRow, MultiBufferSnapshot, ToPoint as _};
use theme::{PlayerColor, StatusColors, SyntaxTheme};

use crate::{DisplayRow, Editor, EditorSnapshot, MultiBufferOffset};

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
    pub row_text_styles: Vec<Option<TextStyleRefinement>>,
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
            row_text_styles: Vec::new(),
        }
    }
}

impl EditorStyle {
    pub(crate) fn display_row_text_styles(
        &self,
        snapshot: &EditorSnapshot,
        rows: Range<DisplayRow>,
    ) -> Vec<Option<TextStyleRefinement>> {
        if self.row_text_styles.is_empty() {
            return Vec::new();
        }
        snapshot
            .display_snapshot
            .row_infos(rows.start)
            .take((rows.end.0 - rows.start.0) as usize)
            .map(|info| {
                let row = info.buffer_row.or(info.wrapped_buffer_row)? as usize;
                self.row_text_styles.get(row).cloned().flatten()
            })
            .collect()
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

fn is_closing_fence_line(buffer: &MultiBufferSnapshot, row: u32) -> bool {
    let mut open_fence: Option<(u8, usize)> = None;
    for line_number in 0..=row {
        let line = row_text(buffer, line_number);
        let line = line.trim_end_matches([' ', '\t']);
        let indent = line.len() - line.trim_start_matches(' ').len();
        if indent > 3 {
            continue;
        }
        let line = &line[indent..];
        let bytes = line.as_bytes();
        let Some(&marker) = bytes.first() else {
            continue;
        };
        if marker != b'`' && marker != b'~' {
            continue;
        }
        let fence_len = bytes.iter().take_while(|&&byte| byte == marker).count();
        if fence_len < 3 {
            continue;
        }
        let rest = &line[fence_len..];
        match open_fence {
            Some((open_marker, open_len)) => {
                if marker == open_marker && fence_len >= open_len && rest.trim().is_empty() {
                    open_fence = None;
                    if line_number == row {
                        return true;
                    }
                }
            }
            None => {
                if marker == b'~' || !rest.contains('`') {
                    open_fence = Some((marker, fence_len));
                }
            }
        }
    }
    false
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
                if cursor.row > 0 && is_closing_fence_line(&buffer, cursor.row - 1) {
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
}
