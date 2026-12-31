use editor::{Editor, SelectionEffects, SplittableEditor, scroll::Autoscroll};
use gpui::{App, Context, Entity, Window};
use multi_buffer::Anchor;

use super::DiffMultibuffer;

pub(super) fn reset_if_automatic(
    diff: &mut DiffMultibuffer,
    was_empty: bool,
    new_conflict: bool,
    window: &mut Window,
    cx: &mut Context<DiffMultibuffer>,
) {
    // A click that asked for a file wins over the automatic reset to the
    // start: the pending scroll moves the cursor to that file when its
    // excerpt registers, and resetting would put it at the top instead.
    if diff.pending_scroll.is_some() {
        return;
    }
    let auto_anchor = diff.auto_anchor;
    let anchor = diff.editor.update(cx, |editor, cx| {
        editor.rhs_editor().update(cx, |editor, cx| {
            reset(editor, was_empty, auto_anchor, new_conflict, window, cx)
        })
    });
    if anchor.is_some() {
        diff.auto_anchor = anchor;
    }
}

fn reset(
    editor: &mut Editor,
    was_empty: bool,
    auto_anchor: Option<Anchor>,
    new_conflict: bool,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<Anchor> {
    if was_empty {
        return Some(select_start(editor, window, cx));
    }
    let auto_anchor = auto_anchor?;
    let snapshot = editor.buffer().read(cx).snapshot(cx);
    let stale = !snapshot.can_resolve(&auto_anchor);
    let first_buffer = snapshot
        .excerpts()
        .next()
        .map(|excerpt| excerpt.context.start.buffer_id);
    let inserted_above = new_conflict && first_buffer != auto_anchor.buffer_id();
    if stale || inserted_above {
        Some(select_start(editor, window, cx))
    } else {
        None
    }
}

fn select_start(editor: &mut Editor, window: &mut Window, cx: &mut Context<Editor>) -> Anchor {
    editor.change_selections(
        SelectionEffects::scroll(Autoscroll::focused()),
        window,
        cx,
        |selections| selections.select_ranges([Anchor::Min..Anchor::Min]),
    );
    editor.selections.newest_anchor().head()
}

pub(super) fn selection_changed(
    auto_anchor: &mut Option<Anchor>,
    editor: &Entity<SplittableEditor>,
    cx: &App,
) {
    let editor = editor.read(cx).rhs_editor().read(cx);
    let anchor = editor.selections.newest_anchor().head();
    if auto_anchor.is_some_and(|current| current != anchor) {
        *auto_anchor = None;
    }
}
