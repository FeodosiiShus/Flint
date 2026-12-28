use gpui::{Action as _, AnyElement, Context, MouseButton, Window};
use picker::Picker;
use picker::highlighted_match_with_paths::search_match_style;
use ui::{
    CloseButton, CloseButtonSize, Divider, HighlightedLabel, KeyBinding, ListItem, ListItemSpacing,
    PopupRowStyle, Tooltip, prelude::*,
};

use crate::{CommandPaletteDelegate, RemoveSelected};

pub(super) fn render_match(
    delegate: &CommandPaletteDelegate,
    ix: usize,
    selected: bool,
    cx: &mut Context<Picker<CommandPaletteDelegate>>,
) -> Option<ListItem> {
    let matching_command = delegate.matches.get(ix)?;
    let command = delegate.commands.get(matching_command.candidate_id)?;

    let has_history = command.usage.is_some();
    Some(
        ListItem::new(ix)
            .inset(true)
            .popup_row_style(PopupRowStyle::Picker)
            .spacing(ListItemSpacing::Dense)
            .toggle_state(selected)
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        HighlightedLabel::new(
                            command.name.clone(),
                            matching_command.positions.clone(),
                        )
                        .color(if selected {
                            Color::Custom(ui::strong_text(cx))
                        } else {
                            Color::Default
                        })
                        .highlight_style(search_match_style(cx))
                        .truncate(),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(8.))
                            .child(KeyBinding::for_action_in(
                                &*command.action,
                                &delegate.previous_focus_handle,
                                cx,
                            ))
                            .when(has_history, |this| {
                                this.child(render_history_button(ix, command.name.clone(), cx))
                            })
                            .when(!has_history, |this| {
                                this.child(div().flex_none().size(px(16.)))
                            }),
                    ),
            ),
    )
}

pub(super) fn render_footer(
    delegate: &CommandPaletteDelegate,
    window: &mut Window,
    cx: &mut Context<Picker<CommandPaletteDelegate>>,
) -> Option<AnyElement> {
    let selected_command = delegate.selected_command()?;
    let keybind = KeyBinding::for_action_in(
        &*selected_command.action,
        &delegate.previous_focus_handle,
        cx,
    );

    let focus_handle = &delegate.previous_focus_handle;
    let keybinding_buttons = if keybind.has_binding(window) {
        Button::new("change", "Change Keybinding…")
            .style(ButtonStyle::Ghost)
            .color(Color::Muted)
            .key_binding(KeyBinding::for_action_in(
                &menu::SecondaryConfirm,
                focus_handle,
                cx,
            ))
            .on_click(move |_, window, cx| {
                window.dispatch_action(menu::SecondaryConfirm.boxed_clone(), cx);
            })
    } else {
        Button::new("add", "Add Keybinding…")
            .style(ButtonStyle::Ghost)
            .color(Color::Muted)
            .key_binding(KeyBinding::for_action_in(
                &menu::SecondaryConfirm,
                focus_handle,
                cx,
            ))
            .on_click(move |_, window, cx| {
                window.dispatch_action(menu::SecondaryConfirm.boxed_clone(), cx);
            })
    };

    Some(
        v_flex()
            .w_full()
            .flex_none()
            .child(Divider::horizontal())
            .child(
                h_flex()
                    .w_full()
                    .h(px(36.))
                    .px(px(8.))
                    .gap(px(2.))
                    .items_center()
                    .child(div().flex_1())
                    .child(keybinding_buttons)
                    .child(
                        Button::new("run-action", "Run")
                            .style(ButtonStyle::Ghost)
                            .color(Color::Muted)
                            .key_binding(KeyBinding::for_action_in(
                                &menu::Confirm,
                                &focus_handle,
                                cx,
                            ))
                            .on_click(|_, window, cx| {
                                window.dispatch_action(menu::Confirm.boxed_clone(), cx)
                            }),
                    ),
            )
            .into_any(),
    )
}

fn render_history_button(
    ix: usize,
    command_name: SharedString,
    cx: &mut Context<Picker<CommandPaletteDelegate>>,
) -> impl IntoElement {
    h_flex()
        .id(("command-history", ix))
        .debug_selector(move || format!("command-history-{ix}"))
        .group("command-history-button")
        .flex_none()
        .w(px(16.))
        .h(px(16.))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            cx.stop_propagation();
            window.prevent_default();
        })
        .on_mouse_up(MouseButton::Right, |_, window, cx| {
            cx.stop_propagation();
            window.prevent_default();
        })
        .relative()
        .child(
            h_flex()
                .size_full()
                .justify_center()
                .group_hover("command-history-button", |this| this.invisible())
                .child(
                    Icon::new(IconName::HistoryRerun)
                        .color(Color::Placeholder)
                        .size(IconSize::Medium),
                ),
        )
        .child(
            h_flex().absolute().inset_0().justify_center().child(
                CloseButton::new(("remove-command-history", ix), CloseButtonSize::Inline)
                    .aria_label("Remove from Command History")
                    .tooltip(Tooltip::for_action_title(
                        "Remove from Command History",
                        &RemoveSelected,
                    ))
                    .visible_on_hover("command-history-button")
                    .on_click(cx.listener(move |picker, _, window, cx| {
                        window.prevent_default();
                        picker
                            .delegate
                            .remove_command_history(command_name.clone(), window, cx)
                            .detach();
                    })),
            ),
        )
}
