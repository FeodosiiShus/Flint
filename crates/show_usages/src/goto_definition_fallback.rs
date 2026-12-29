use editor::{Editor, actions::ShowUsages};
use gpui::{App, SharedString, WeakEntity, Window};

use super::{UsagesSession, UsagesTarget, caret_session, continue_in_maximal_scope, run, symbol};
use crate::hint::{HintContent, UsagesHint};

pub(crate) fn show_usages_at_caret(
    editor: &WeakEntity<Editor>,
    action: &ShowUsages,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(editor) = editor.upgrade() else {
        return;
    };
    let Some(workspace) = editor.read(cx).workspace() else {
        cx.propagate();
        return;
    };
    if !action.from_go_to_definition && continue_in_maximal_scope(&workspace, window, cx) {
        return;
    }
    let Some(session) = caret_session(&editor, &workspace, action.at_mouse_position, window, cx)
    else {
        cx.propagate();
        return;
    };
    if action.from_go_to_definition && !session_has_symbol(&session, cx) {
        show_missing_declaration_hint(&session, window, cx);
        return;
    }
    if continue_in_maximal_scope(&workspace, window, cx) {
        return;
    }
    run(session, window, cx);
}

fn session_has_symbol(session: &UsagesSession, cx: &App) -> bool {
    let UsagesTarget::Symbol { buffer, position } = &session.target else {
        return true;
    };
    let snapshot = buffer.read(cx).snapshot();
    let offset = snapshot.summary_for_anchor::<usize>(position);
    symbol::has_symbol_at(&snapshot, offset)
}

fn show_missing_declaration_hint(session: &UsagesSession, window: &mut Window, cx: &mut App) {
    let Some(workspace) = session.workspace.upgrade() else {
        return;
    };
    let Some(editor) = workspace
        .read(cx)
        .active_item_as::<Editor>(cx)
        .or_else(|| session.origin_editor.upgrade())
    else {
        return;
    };
    let position = session.popup_position;
    let content = HintContent {
        message: SharedString::new_static("Cannot find declaration to go to"),
        warning: false,
        second_invocation: None,
        find_options_binding: None,
        session: session.clone(),
    };
    workspace.update(cx, |workspace, cx| {
        if workspace.active_modal::<UsagesHint>(cx).is_some() {
            workspace.hide_modal(window, cx);
        }
        workspace.toggle_modal(window, cx, |window, cx| {
            UsagesHint::new(content, position, editor, window, cx)
        });
    });
}
