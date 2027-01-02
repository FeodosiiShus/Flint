use std::path::PathBuf;

use editor::Editor;
use gpui::{Context, Entity, Focusable as _, SharedString};
use message_code_blocks as code_blocks;
use theme::ActiveTheme as _;
use ui::{
    CloseButton, CloseButtonSize, ContextMenu, FIELD_HEIGHT, FIELD_PADDING_Y, Tooltip,
    keyboard_focus_ring, prelude::*, right_click_menu,
};
use util::ResultExt as _;

use super::super::composer::ComposerArea;
use super::super::named;
use super::{HELD_LABEL, QUEUED_TEXT_MIN_WIDTH, QueuedRow};
use crate::{
    SendMessage, StopTurn,
    text_style::AgentText,
    thread::message_queue::QueuedMessageId,
    thread_view::attachments::{PastedImage, attached_images_strip},
    typing::field_for_editor,
};

/// The parts of the message being changed in the queue, as its box draws them.
pub(super) struct QueuedEdit<'a> {
    pub(super) index: usize,
    pub(super) editor: &'a Entity<Editor>,
    pub(super) images: &'a [PastedImage],
    pub(super) note: Option<Div>,
    pub(super) root: PathBuf,
}

/// The box in place of a message that is being changed, with the keys of the composer.
pub(super) fn render_queued_edit(
    edit: QueuedEdit<'_>,
    cx: &Context<ComposerArea>,
) -> impl IntoElement {
    let QueuedEdit {
        index,
        editor,
        images,
        note,
        root,
    } = edit;
    let ring = keyboard_focus_ring(cx.theme().colors().border_focused);
    h_flex()
        .key_context("AgentComposer")
        .debug_selector(move || format!("thread-queue-edit-{index}"))
        .flex_none()
        .w_full()
        .min_w_0()
        .pl(px(15.))
        .pr(px(7.))
        .py(px(4.))
        .gap(px(8.))
        .on_action(cx.listener(|this, _: &SendMessage, window, cx| {
            this.save_queued_edit(window, cx);
        }))
        .on_action(cx.listener(|this, _: &StopTurn, window, cx| {
            this.cancel_queued_edit(window, cx);
        }))
        .capture_action(cx.listener(|this, _: &editor::actions::Paste, window, cx| {
            if this.paste_into_queued_edit(window, cx) {
                cx.stop_propagation();
            }
        }))
        .capture_action(cx.listener(|this, _: &editor::actions::Tab, _, cx| {
            let indents = this
                .queued_edit
                .as_ref()
                .is_some_and(|(editor, _)| code_blocks::cursor_in_code(editor, cx));
            if !indents {
                cx.stop_propagation();
            }
        }))
        .child(
            Icon::new(IconName::QueueMessage)
                .size(IconSize::Medium)
                .color(Color::Muted),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .children(attached_images_strip(images, editor, cx))
                .children(note)
                .child(
                    ui::field(cx)
                        .flex_1()
                        .min_w_0()
                        .h_auto()
                        .min_h(FIELD_HEIGHT)
                        .py(FIELD_PADDING_Y)
                        .track_focus(&editor.focus_handle(cx))
                        .focus_visible(move |style| style.shadow(vec![ring]))
                        .child(div().flex_1().min_w_0().child(field_for_editor(
                            editor,
                            Some(root),
                            AgentText::Body,
                            cx,
                        ))),
                ),
        )
        .child(named(
            "thread-queue-edit-cancel",
            IconButton::new("queued-edit-cancel", IconName::Undo)
                .icon_color(Color::Muted)
                .aria_label("Discard Changes")
                .tooltip(Tooltip::text("Discard Changes"))
                .on_click(cx.listener(|this, _, window, cx| this.cancel_queued_edit(window, cx))),
        ))
        .child(
            h_flex()
                .w(px(28.))
                .h(px(28.))
                .flex_none()
                .justify_center()
                .child(named(
                    "thread-queue-edit-save",
                    IconButton::new("queued-edit-save", IconName::Check)
                        .icon_color(Color::Muted)
                        .aria_label("Save")
                        .tooltip(Tooltip::text("Save"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.save_queued_edit(window, cx)),
                        ),
                )),
        )
}

pub(super) fn render_queued_row(
    index: usize,
    row: &QueuedRow,
    has_earlier: bool,
    has_later: bool,
    cx: &Context<ComposerArea>,
) -> impl IntoElement {
    // Named after the message, so that the keyboard stays on the one it moves.
    let move_button = |id: QueuedMessageId,
                       name: &'static str,
                       icon: IconName,
                       label: &'static str,
                       step: isize,
                       is_possible: bool| {
        named(
            format!("thread-queue-{name}-{index}"),
            IconButton::new(SharedString::from(format!("queued-{name}-{}", id.0)), icon)
                .icon_color(Color::Muted)
                .disabled(!is_possible)
                .tab_index(0isize)
                .aria_label(label)
                .tooltip(Tooltip::text(label))
                .on_click(cx.listener(move |this, _, _, cx| this.move_queued(id, step, cx))),
        )
    };
    let buttons = row.id.map(|id| {
        h_flex()
            .flex_none()
            .gap(px(4.))
            .when(row.label == HELD_LABEL, |this| {
                this.child(named(
                    format!("thread-queue-send-{index}"),
                    IconButton::new(("queued-send", index), IconName::Send)
                        .icon_color(Color::Muted)
                        .aria_label("Send Now")
                        .tooltip(Tooltip::text("Send Now"))
                        .on_click(cx.listener(move |this, _, _, cx| this.send_queued_now(id, cx))),
                ))
            })
            .when(has_earlier || has_later, |this| {
                this.child(move_button(
                    id,
                    "up",
                    IconName::ChevronUp,
                    "Move Up",
                    -1,
                    has_earlier,
                ))
                .child(move_button(
                    id,
                    "down",
                    IconName::ChevronDown,
                    "Move Down",
                    1,
                    has_later,
                ))
            })
            .child(named(
                format!("thread-queue-change-{index}"),
                IconButton::new(("queued-change", index), IconName::Pencil)
                    .icon_color(Color::Muted)
                    .aria_label("Edit")
                    .tooltip(Tooltip::text("Edit"))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.edit_queued(id, window, cx)),
                    ),
            ))
            .child(
                h_flex()
                    .w(px(28.))
                    .h(px(28.))
                    .flex_none()
                    .justify_center()
                    .child(named(
                        format!("thread-queue-remove-{index}"),
                        CloseButton::new(("queued-remove", index), CloseButtonSize::Header)
                            .aria_label("Remove")
                            .tooltip(Tooltip::text("Remove"))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.remove_queued(id, cx)),
                            ),
                    )),
            )
    });
    let element = h_flex()
        .debug_selector(move || format!("thread-queue-item-{index}"))
        .flex_none()
        .w_full()
        .min_w_0()
        .h(px(36.))
        .pl(px(15.))
        .pr(px(7.))
        .gap(px(8.))
        .child(
            Icon::new(IconName::QueueMessage)
                .size(IconSize::Medium)
                .color(Color::Muted),
        )
        .child(
            Label::new(row.label)
                .size(LabelSize::Small)
                .color(Color::Placeholder),
        )
        .child(
            div()
                .flex_1()
                .min_w(QUEUED_TEXT_MIN_WIDTH)
                .debug_selector(move || format!("thread-queue-text-{index}"))
                .child(
                    Label::new(if row.text.is_empty() && row.pictures > 0 {
                        match row.pictures {
                            1 => "1 picture".to_string(),
                            count => format!("{count} pictures"),
                        }
                        .into()
                    } else {
                        row.text.clone()
                    })
                    .size(LabelSize::Small)
                    .single_line()
                    .truncate(),
                ),
        )
        .children(buttons);
    let Some(id) = row.id else {
        return element.into_any_element();
    };
    let view = cx.weak_entity();
    right_click_menu(("thread-queue-row-menu", id.0))
        .trigger(move |_, _, _| element)
        .menu(move |window, cx| {
            let view = view.clone();
            ContextMenu::build(window, cx, move |menu, _, _| {
                let send = view.clone();
                let edit = view.clone();
                let remove = view;
                menu.entry("Send Now", None, move |_, cx| {
                    send.update(cx, |this, cx| this.send_queued_now(id, cx))
                        .log_err();
                })
                .entry("Edit", None, move |window, cx| {
                    edit.update(cx, |this, cx| this.edit_queued(id, window, cx))
                        .log_err();
                })
                .entry("Remove", None, move |_, cx| {
                    remove
                        .update(cx, |this, cx| this.remove_queued(id, cx))
                        .log_err();
                })
            })
        })
        .into_any_element()
}
