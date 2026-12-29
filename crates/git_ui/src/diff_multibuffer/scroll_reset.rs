use editor::{Editor, SelectionEffects, SplittableEditor, scroll::Autoscroll};
use gpui::{App, Context, Entity, Window};
use multi_buffer::Anchor;

use super::DiffMultibuffer;

pub(super) fn reset_if_automatic(
    diff: &mut DiffMultibuffer,
    was_empty: bool,
    window: &mut Window,
    cx: &mut Context<DiffMultibuffer>,
) {
    let automatic = diff.auto_anchor.is_some();
    let anchor = diff.editor.update(cx, |editor, cx| {
        editor.rhs_editor().update(cx, |editor, cx| {
            reset(editor, was_empty, automatic, window, cx)
        })
    });
    if anchor.is_some() {
        diff.auto_anchor = anchor;
    }
}

fn reset(
    editor: &mut Editor,
    was_empty: bool,
    allow_stale: bool,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<Anchor> {
    if !was_empty && !allow_stale {
        return None;
    }
    let anchor = editor.selections.newest_anchor().head();
    let stale = !editor.buffer().read(cx).snapshot(cx).can_resolve(&anchor);
    if !was_empty && !stale {
        return None;
    }
    Some(select_start(editor, window, cx))
}

pub(super) fn finish_refresh(
    diff: &mut DiffMultibuffer,
    window: &mut Window,
    cx: &mut Context<DiffMultibuffer>,
) {
    if diff.auto_anchor.is_none() || diff.multibuffer.read(cx).is_empty() {
        return;
    }
    let anchor = diff.editor.update(cx, |editor, cx| {
        editor
            .rhs_editor()
            .update(cx, |editor, cx| select_start(editor, window, cx))
    });
    diff.auto_anchor = Some(anchor);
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
