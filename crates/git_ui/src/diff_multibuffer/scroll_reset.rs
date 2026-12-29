use editor::{Editor, SelectionEffects, scroll::Autoscroll};
use gpui::{Context, Window};
use multi_buffer::Anchor;

pub(super) fn reset_selection_if_stale(
    editor: &mut Editor,
    was_empty: bool,
    window: &mut Window,
    cx: &mut Context<Editor>,
) {
    let anchor = editor.selections.newest_anchor().head();
    let stale = !editor.buffer().read(cx).snapshot(cx).can_resolve(&anchor);
    if was_empty || stale {
        editor.change_selections(
            SelectionEffects::scroll(Autoscroll::focused()),
            window,
            cx,
            |selections| selections.select_ranges([Anchor::Min..Anchor::Min]),
        );
    }
}
