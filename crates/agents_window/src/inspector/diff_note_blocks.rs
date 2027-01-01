use gpui::{
    AnyElement, Entity, FocusHandle, Focusable as _, InteractiveElement as _, MouseButton,
    ParentElement as _, WeakEntity, div,
};
use menu::{Cancel, Confirm};
use ui::prelude::*;
use util::ResultExt as _;

use super::changes_view::ChangesView;
use crate::{text_style::AgentText, typing::field_for_editor};

/// The saved note shown below its line: the text, and Edit and Delete that
/// appear when the mouse is over the note or the keyboard is on one of them.
/// A double-click edits it too.
pub(super) fn saved_note_block(
    bcx: &mut editor::display_map::BlockContext,
    text: &str,
    view: &WeakEntity<ChangesView>,
    edit_handle: &FocusHandle,
    delete_handle: &FocusHandle,
) -> AnyElement {
    let block_index = match bcx.block_id {
        editor::display_map::BlockId::Custom(block_id) => {
            let view_for_index = view.clone();
            view_for_index
                .read_with(bcx.app, |changes, _| {
                    changes
                        .diff_notes
                        .notes
                        .iter()
                        .position(|note| note.block_id == Some(block_id))
                })
                .ok()
                .flatten()
        }
        _ => None,
    };
    let Some(index) = block_index else {
        return div()
            .id(bcx.block_id)
            .debug_selector(|| "inspector-diff-note".into())
            .flex_none()
            .w_full()
            .min_w_0()
            .pl(bcx.anchor_x)
            .child(Label::new(text.to_string()).size(LabelSize::Default))
            .into_any_element();
    };
    let group = SharedString::from(format!("diff-note-{index}"));
    let keyboard_visible =
        edit_handle.is_focused(bcx.window) || delete_handle.is_focused(bcx.window);
    let edit_view = view.clone();
    let delete_view = view.clone();
    let double_view = view.clone();
    let double_index = index;
    let edit_button = Button::new(("inspector-diff-note-edit", index), "Edit")
        .track_focus(edit_handle)
        .tab_index(-1isize)
        .style(ButtonStyle::Ghost)
        .size(ButtonSize::Compact)
        .on_click(move |_, window, cx| {
            edit_view
                .update(cx, |view, cx| view.edit_diff_note(index, window, cx))
                .log_err();
        });
    let delete_button = Button::new(("inspector-diff-note-delete", index), "Delete")
        .track_focus(delete_handle)
        .tab_index(-1isize)
        .style(ButtonStyle::Ghost)
        .size(ButtonSize::Compact)
        .on_click(move |_, window, cx| {
            delete_view
                .update(cx, |view, cx| view.delete_diff_note(index, window, cx))
                .log_err();
        });
    h_flex()
        .id(bcx.block_id)
        .group(group.clone())
        .debug_selector(|| "inspector-diff-note".into())
        .flex_none()
        .w_full()
        .min_w_0()
        .pl(bcx.anchor_x)
        .gap(px(8.))
        .items_center()
        .on_mouse_up(
            MouseButton::Left,
            move |event: &gpui::MouseUpEvent, _window, cx| {
                if event.click_count == 2 {
                    double_view
                        .update(cx, |view, cx| {
                            let root = view.directory.clone();
                            let view_entity = cx.weak_entity();
                            if view.diff_notes.begin_editing(
                                double_index,
                                &view_entity,
                                &root,
                                _window,
                                cx,
                            ) {
                                cx.notify();
                            }
                        })
                        .log_err();
                }
            },
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Label::new(text.to_string()).size(LabelSize::Default)),
        )
        .child(
            div()
                .flex_none()
                .when(!keyboard_visible, |this| {
                    this.opacity(0.)
                        .group_hover(group.clone(), |style| style.opacity(1.))
                })
                .child(crate::thread_view::named(
                    format!("inspector-diff-note-edit-{index}"),
                    edit_button,
                )),
        )
        .child(
            div()
                .flex_none()
                .when(!keyboard_visible, |this| {
                    this.opacity(0.)
                        .group_hover(group.clone(), |style| style.opacity(1.))
                })
                .child(crate::thread_view::named(
                    format!("inspector-diff-note-delete-{index}"),
                    delete_button,
                )),
        )
        .into_any_element()
}

pub(super) fn note_input_block(
    bcx: &mut editor::display_map::BlockContext,
    input: &Entity<editor::Editor>,
    view: &WeakEntity<ChangesView>,
    root: &std::path::Path,
) -> AnyElement {
    let confirm_view = view.clone();
    let cancel_view = view.clone();
    let cancel_editor_view = view.clone();
    let field = ui::field(bcx.app)
        .flex_1()
        .min_w_0()
        .track_focus(&input.focus_handle(bcx.app))
        .child(div().flex_1().min_w_0().child(field_for_editor(
            input,
            Some(root.to_path_buf()),
            AgentText::Body,
            bcx.app,
        )));
    div()
        .id(bcx.block_id)
        .key_context("DiffNoteInput")
        .debug_selector(|| "inspector-diff-note-input".into())
        .flex_none()
        .w_full()
        .min_w_0()
        .pl(bcx.anchor_x)
        .on_action(move |_: &Confirm, window, cx| {
            confirm_view
                .update(cx, |view, cx| view.finish_diff_note_input(window, cx))
                .log_err();
        })
        .on_action(move |_: &Cancel, window, cx| {
            cancel_view
                .update(cx, |view, cx| view.cancel_diff_note_input(window, cx))
                .log_err();
        })
        .on_action(move |_: &editor::actions::Cancel, window, cx| {
            cancel_editor_view
                .update(cx, |view, cx| view.cancel_diff_note_input(window, cx))
                .log_err();
        })
        .on_action(|_: &menu::SelectNext, window, cx| window.focus_next(cx))
        .on_action(|_: &menu::SelectPrevious, window, cx| window.focus_prev(cx))
        .child(field)
        .into_any_element()
}
