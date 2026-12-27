use super::*;
use gpui::{AnyElement, Context, Window};
use ui::{Button, ButtonStyle, KeyBinding};

pub(super) fn render_footer(
    picker: &WorktreePickerDelegate,
    _: &mut Window,
    cx: &mut Context<Picker<WorktreePickerDelegate>>,
) -> Option<AnyElement> {
    if !picker.show_footer {
        return None;
    }

    let focus_handle = picker.focus_handle.clone();
    let selected_entry = picker.matches.get(picker.selected_index);

    let is_creating = selected_entry.is_some_and(|e| {
        matches!(
            e,
            WorktreeEntry::CreateFromCurrentBranch
                | WorktreeEntry::CreateFromDefaultBranch { .. }
                | WorktreeEntry::CreateNamed { .. }
        )
    });

    let can_create = picker.selected_entry_can_create(cx);

    let is_existing_worktree =
        selected_entry.is_some_and(|e| matches!(e, WorktreeEntry::Worktree { .. }));

    let can_delete = selected_entry.is_some_and(|e| {
        matches!(e, WorktreeEntry::Worktree { worktree, .. } if picker.can_delete_worktree(worktree))
    });

    let is_current = selected_entry.is_some_and(|e| {
        matches!(e, WorktreeEntry::Worktree { worktree, .. } if picker.project_worktree_paths.contains(&worktree.path))
    });

    let is_deleting = selected_entry.is_some_and(|e| {
        matches!(e, WorktreeEntry::Worktree { worktree, .. } if picker.deleting_worktree_paths.contains(&worktree.path))
    });

    let footer = h_flex()
        .w_full()
        .h(px(36.))
        .px(px(8.))
        .gap(px(2.))
        .items_center()
        .justify_end()
        .border_t_1()
        .border_color(ui::separator_color(cx));

    if is_creating {
        Some(
            footer
                .child(
                    Button::new("create-worktree-now", "Create Now")
                        .style(ButtonStyle::Ghost)
                        .disabled(!can_create)
                        .key_binding(
                            KeyBinding::for_action_in(&menu::SecondaryConfirm, &focus_handle, cx)
                                .map(|kb| kb.size(rems_from_px(12_f32))),
                        )
                        .on_click(|_, window, cx| {
                            window.dispatch_action(menu::SecondaryConfirm.boxed_clone(), cx)
                        }),
                )
                .child(
                    Button::new("create-worktree", "Create…")
                        .style(ButtonStyle::Ghost)
                        .disabled(!can_create)
                        .key_binding(
                            KeyBinding::for_action_in(&menu::Confirm, &focus_handle, cx)
                                .map(|kb| kb.size(rems_from_px(12_f32))),
                        )
                        .on_click(|_, window, cx| {
                            window.dispatch_action(menu::Confirm.boxed_clone(), cx)
                        }),
                )
                .into_any(),
        )
    } else if is_existing_worktree {
        Some(
            footer
                .child(
                    h_flex()
                        .gap(px(2.))
                        .when(is_deleting, |this| {
                            this.child(
                                Button::new("delete-worktree", "Deleting…")
                                    .style(ButtonStyle::Ghost)
                                    .loading(true)
                                    .disabled(true),
                            )
                        })
                        .when(!is_deleting && can_delete, |this| {
                            let focus_handle = focus_handle.clone();
                            this.child(
                                Button::new("delete-worktree", "Delete")
                                    .style(ButtonStyle::Ghost)
                                    .key_binding(
                                        KeyBinding::for_action_in(
                                            &DeleteWorktree,
                                            &focus_handle,
                                            cx,
                                        )
                                        .map(|kb| kb.size(rems_from_px(12_f32))),
                                    )
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(DeleteWorktree.boxed_clone(), cx)
                                    }),
                            )
                        })
                        .when(!is_deleting && !is_current, |this| {
                            let focus_handle = focus_handle.clone();
                            this.child(
                                Button::new("open-in-new-window", "Open in New Window")
                                    .style(ButtonStyle::Ghost)
                                    .key_binding(
                                        KeyBinding::for_action_in(
                                            &menu::SecondaryConfirm,
                                            &focus_handle,
                                            cx,
                                        )
                                        .map(|kb| kb.size(rems_from_px(12_f32))),
                                    )
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(
                                            menu::SecondaryConfirm.boxed_clone(),
                                            cx,
                                        )
                                    }),
                            )
                        })
                        .when(!is_deleting, |this| {
                            this.child(
                                Button::new("open-worktree", "Open")
                                    .style(ButtonStyle::Ghost)
                                    .key_binding(
                                        KeyBinding::for_action_in(
                                            &menu::Confirm,
                                            &focus_handle,
                                            cx,
                                        )
                                        .map(|kb| kb.size(rems_from_px(12_f32))),
                                    )
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(menu::Confirm.boxed_clone(), cx)
                                    }),
                            )
                        }),
                )
                .into_any(),
        )
    } else {
        None
    }
}
