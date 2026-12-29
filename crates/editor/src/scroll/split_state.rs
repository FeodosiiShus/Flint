use crate::{Editor, display_map::DisplaySnapshot};
use gpui::Context;

pub(crate) fn finish_clone(
    mut editor: Editor,
    display_snapshot: &DisplaySnapshot,
    cx: &mut Context<Editor>,
) -> Editor {
    editor.refresh_sticky_headers(display_snapshot, cx);
    editor.refresh_matching_bracket_highlights(display_snapshot, cx);
    editor.refresh_outline_symbols_at_cursor(cx);
    editor
}
