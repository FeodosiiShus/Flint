use gpui::{Action as _, AnyElement, Context, DismissEvent, FocusHandle, Window};
use picker::highlighted_match_with_paths::{
    HighlightedMatch, HighlightedMatchWithPaths, search_match_style,
};
use picker::{Picker, PickerDelegate};
use ui::{
    CloseButton, CloseButtonSize, ContextMenu, Divider, HighlightedLabel, KeyBinding, ListItem,
    ListItemSpacing, PopoverMenu, PopupRowStyle, Tooltip, prelude::*,
};
use util::paths::PathExt;
use workspace::PathList;

use crate::{
    AddToWorkspace, ProjectPickerEntry, RecentProjectsDelegate, RemoveSelected, ToggleActionsMenu,
    highlights_for_path, move_open_project_to_new_window, open_local_project,
};

pub(super) fn render_match(
    delegate: &RecentProjectsDelegate,
    ix: usize,
    selected: bool,
    window: &mut Window,
    cx: &mut Context<Picker<RecentProjectsDelegate>>,
) -> Option<AnyElement> {
    match delegate.filtered_entries.get(ix)? {
        ProjectPickerEntry::Header(title) => Some(render_header(ix, title)),
        ProjectPickerEntry::OpenFolder { index, positions } => {
            render_open_folder(delegate, ix, selected, *index, positions, cx)
        }
        ProjectPickerEntry::OpenProject(hit) => render_open_project(
            delegate,
            ix,
            selected,
            hit.candidate_id,
            &hit.positions,
            window,
            cx,
        ),
        ProjectPickerEntry::RecentProject(hit) => render_recent_project(
            delegate,
            ix,
            selected,
            hit.candidate_id,
            &hit.positions,
            window,
            cx,
        ),
    }
}

fn render_header(ix: usize, title: &SharedString) -> AnyElement {
    let mut header = v_flex().w_full();
    if ix > 0 {
        header = header.child(
            h_flex()
                .w_full()
                .h(px(13.))
                .px(px(13.))
                .items_center()
                .child(Divider::horizontal()),
        );
    }
    header
        .child(
            h_flex()
                .w_full()
                .h(px(24.))
                .px(px(13.))
                .items_center()
                .child(
                    Label::new(title.clone())
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ),
        )
        .into_any_element()
}

fn render_open_folder(
    delegate: &RecentProjectsDelegate,
    ix: usize,
    selected: bool,
    index: usize,
    positions: &[usize],
    cx: &mut Context<Picker<RecentProjectsDelegate>>,
) -> Option<AnyElement> {
    let folder = delegate.open_folders.get(index)?;
    let name = folder.name.clone();
    let path = folder.path.compact();
    let branch = folder.branch.clone();
    let is_active = folder.is_active;
    let worktree_id = folder.worktree_id;
    let positions = positions.to_vec();

    let secondary_actions = h_flex()
        .gap(px(2.))
        .items_center()
        .child(
            CloseButton::new(
                ("remove-folder", worktree_id.to_usize()),
                CloseButtonSize::Inline,
            )
            .tooltip({
                let focus_handle = delegate.focus_handle.clone();
                move |_, cx| {
                    Tooltip::for_action_in(
                        "Remove Folder from Project",
                        &RemoveSelected,
                        &focus_handle,
                        cx,
                    )
                }
            })
            .on_click(cx.listener(move |picker, _, window, cx| {
                RecentProjectsDelegate::remove_open_folder(picker, worktree_id, window, cx);
            })),
        )
        .into_any_element();

    let full_path: SharedString = path.to_string_lossy().into_owned().into();
    let full_path_label = full_path.clone();

    let item = ListItem::new(ix)
        .toggle_state(selected)
        .inset(true)
        .popup_row_style(PopupRowStyle::Picker)
        .spacing(ListItemSpacing::Dense)
        .height(px(44.))
        .child(
            h_flex()
                .id("open_folder_item")
                .w_full()
                .min_w_0()
                .gap(px(8.))
                .items_center()
                .tooltip(Tooltip::text(full_path))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            h_flex()
                                .min_w_0()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .min_w_0()
                                        .debug_selector(move || format!("open_folder_name_{index}"))
                                        .child(
                                            HighlightedLabel::new(name, positions)
                                                .single_line()
                                                .truncate()
                                                .color(if selected {
                                                    Color::Custom(ui::strong_text(cx))
                                                } else {
                                                    Color::Default
                                                })
                                                .highlight_style(search_match_style(cx)),
                                        ),
                                )
                                .when_some(branch, |this, branch| {
                                    this.child(
                                        Label::new(branch)
                                            .size(LabelSize::Small)
                                            .color(Color::Placeholder)
                                            .truncate(),
                                    )
                                })
                                .when(is_active, |this| {
                                    this.child(
                                        h_flex().pl(px(2.)).child(
                                            Icon::new(IconName::Check)
                                                .size(IconSize::Medium)
                                                .color(Color::Muted),
                                        ),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .debug_selector(move || format!("open_folder_path_{index}"))
                                .child(
                                    Label::new(full_path_label)
                                        .single_line()
                                        .truncate()
                                        .size(LabelSize::Small)
                                        .color(Color::Placeholder),
                                ),
                        ),
                ),
        );
    Some(if selected {
        item.end_slot(secondary_actions).into_any_element()
    } else {
        item.end_slot(secondary_actions)
            .show_end_slot_on_hover()
            .into_any_element()
    })
}

fn render_open_project(
    delegate: &RecentProjectsDelegate,
    ix: usize,
    selected: bool,
    candidate_id: usize,
    positions: &[usize],
    window: &mut Window,
    cx: &mut Context<Picker<RecentProjectsDelegate>>,
) -> Option<AnyElement> {
    let open_project = delegate.open_projects.get(candidate_id)?;
    let is_active = delegate.is_active_open_project(open_project);
    let (mut highlighted_match, tooltip_path) =
        highlighted_match_and_tooltip(&open_project.paths, positions, is_active);
    if selected {
        highlighted_match.match_label = highlighted_match
            .match_label
            .color(Color::Custom(ui::strong_text(cx)));
    }

    let project_workspace = open_project.workspace.clone();
    let has_several_projects = delegate.open_projects.len() >= 2;
    let secondary_actions = h_flex()
        .gap(px(2.))
        .items_center()
        .when(has_several_projects, |this| {
            this.child(
                IconButton::new("move_to_new_window", IconName::ArrowUpRight)
                    .icon_size(IconSize::Small)
                    .tooltip({
                        let focus_handle = delegate.focus_handle.clone();
                        move |_, cx| {
                            Tooltip::for_action_in(
                                "Open in New Window",
                                &menu::SecondaryConfirm,
                                &focus_handle,
                                cx,
                            )
                        }
                    })
                    .on_click(cx.listener(move |_picker, _, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        move_open_project_to_new_window(project_workspace.clone(), window, cx);
                        cx.emit(DismissEvent);
                    })),
            )
        })
        .child(
            CloseButton::new("remove_open_project", CloseButtonSize::Inline)
                .tooltip({
                    let focus_handle = delegate.focus_handle.clone();
                    move |_, cx| {
                        // `action.CloseProject.text`
                        Tooltip::for_action_in("Close Project", &RemoveSelected, &focus_handle, cx)
                    }
                })
                .on_click(cx.listener(move |picker, _, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    picker.delegate.close_open_project(candidate_id, window, cx);
                    let query = picker.query(cx);
                    picker.update_matches(query, window, cx);
                })),
        )
        .into_any_element();

    let item = ListItem::new(ix)
        .inset(true)
        .popup_row_style(PopupRowStyle::Picker)
        .toggle_state(selected)
        .spacing(ListItemSpacing::Dense)
        .height(px(44.))
        .child(
            h_flex()
                .id("open_project_info_container")
                .w_full()
                .min_w_0()
                .gap(px(8.))
                .items_center()
                .child(highlighted_match.render(window, cx))
                .tooltip(Tooltip::text(tooltip_path)),
        );
    Some(if selected {
        item.end_slot(secondary_actions).into_any_element()
    } else {
        item.end_slot(secondary_actions)
            .show_end_slot_on_hover()
            .into_any_element()
    })
}

fn render_recent_project(
    delegate: &RecentProjectsDelegate,
    ix: usize,
    selected: bool,
    candidate_id: usize,
    positions: &[usize],
    window: &mut Window,
    cx: &mut Context<Picker<RecentProjectsDelegate>>,
) -> Option<AnyElement> {
    let workspace = delegate.workspaces.get(candidate_id)?;
    let (mut highlighted_match, tooltip_path, paths_len) =
        highlighted_match_and_tooltip_with_length(&workspace.identity_paths, positions);
    if selected {
        highlighted_match.match_label = highlighted_match
            .match_label
            .color(Color::Custom(ui::strong_text(cx)));
    }
    let primary_confirm_tooltip = if delegate.create_new_window {
        "Open Project in New Window"
    } else {
        "Open Project in This Window"
    };
    let secondary_actions = render_recent_project_actions(
        delegate,
        ix,
        candidate_id,
        paths_len,
        &delegate.focus_handle,
        cx,
    );

    let item = ListItem::new(ix)
        .toggle_state(selected)
        .inset(true)
        .popup_row_style(PopupRowStyle::Picker)
        .spacing(ListItemSpacing::Dense)
        .height(px(44.))
        .child(
            h_flex()
                .id("project_info_container")
                .w_full()
                .min_w_0()
                .gap(px(8.))
                .items_center()
                .flex_grow_1()
                .child(highlighted_match.render(window, cx))
                .tooltip(move |_, cx| {
                    Tooltip::with_meta(primary_confirm_tooltip, None, tooltip_path.clone(), cx)
                }),
        );
    Some(if selected {
        item.end_slot(secondary_actions).into_any_element()
    } else {
        item.end_slot(secondary_actions)
            .show_end_slot_on_hover()
            .into_any_element()
    })
}

fn render_recent_project_actions(
    delegate: &RecentProjectsDelegate,
    ix: usize,
    candidate_id: usize,
    paths_len: usize,
    focus_handle: &FocusHandle,
    cx: &mut Context<Picker<RecentProjectsDelegate>>,
) -> AnyElement {
    let tooltip_title = if paths_len > 1 {
        "Add Folders to this Project"
    } else {
        "Add Folder to this Project"
    };
    let secondary_confirm_tooltip = if delegate.create_new_window {
        "Open Project in This Window"
    } else {
        "Open Project in New Window"
    };
    let secondary_confirm_icon = if delegate.create_new_window {
        IconName::ThisWindow
    } else {
        IconName::ArrowUpRight
    };
    let alternate_focus_handle = focus_handle.clone();
    let delete_focus_handle = focus_handle.clone();

    h_flex()
        .gap(px(2.))
        .items_center()
        .child(
            IconButton::new("add_to_workspace", IconName::FolderInclude)
                .icon_size(IconSize::Small)
                .tooltip({
                    let focus_handle = focus_handle.clone();
                    move |_, cx| {
                        Tooltip::with_meta_in(
                            tooltip_title,
                            Some(&AddToWorkspace),
                            "As a multi-root folder",
                            &focus_handle,
                            cx,
                        )
                    }
                })
                .on_click(cx.listener(move |picker, _event, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    let Some(paths_to_add) = picker
                        .delegate
                        .workspaces
                        .get(candidate_id)
                        .map(|workspace| workspace.paths.paths().to_vec())
                    else {
                        return;
                    };
                    picker
                        .delegate
                        .add_paths_to_project(paths_to_add, window, cx);
                })),
        )
        .child(
            IconButton::new("alternate_open", secondary_confirm_icon)
                .icon_size(IconSize::Small)
                .tooltip({
                    move |_, cx| {
                        Tooltip::for_action_in(
                            secondary_confirm_tooltip,
                            &menu::SecondaryConfirm,
                            &alternate_focus_handle,
                            cx,
                        )
                    }
                })
                .on_click(cx.listener(move |this, _event, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.delegate.set_selected_index(ix, window, cx);
                    this.delegate.confirm(true, window, cx);
                })),
        )
        .child(
            CloseButton::new("delete", CloseButtonSize::Inline)
                .tooltip({
                    move |_, cx| {
                        Tooltip::for_action_in(
                            "Remove from Recent Projects",
                            &RemoveSelected,
                            &delete_focus_handle,
                            cx,
                        )
                    }
                })
                .on_click(cx.listener(move |this, _event, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.delegate.delete_recent_project(ix, window, cx)
                })),
        )
        .into_any_element()
}

fn highlighted_match_and_tooltip(
    paths: &PathList,
    positions: &[usize],
    active: bool,
) -> (HighlightedMatchWithPaths, SharedString) {
    let (highlighted_match, tooltip_path, _) =
        highlighted_match_and_tooltip_with_length(paths, positions);
    (
        HighlightedMatchWithPaths {
            active,
            ..highlighted_match
        },
        tooltip_path,
    )
}

fn highlighted_match_and_tooltip_with_length(
    paths: &PathList,
    positions: &[usize],
) -> (HighlightedMatchWithPaths, SharedString, usize) {
    let mut tooltip_path = String::new();
    let mut match_labels = Vec::new();
    let mut path_highlights = Vec::new();
    let mut path_start_offset = 0;
    let mut first_path = true;

    for path in paths.ordered_paths() {
        let compact_path = path.compact();
        let display_path = compact_path.to_string_lossy();
        if !first_path {
            tooltip_path.push('\n');
        }
        first_path = false;
        tooltip_path.push_str(&display_path);
        let (file_name_match, path_match) =
            highlights_for_path(compact_path.as_ref(), positions, path_start_offset);
        path_start_offset += path_match.text.len();
        if let Some(file_name_match) = file_name_match {
            match_labels.push(file_name_match);
        }
        path_highlights.push(path_match);
    }

    let paths_len = path_highlights.len();

    (
        HighlightedMatchWithPaths {
            prefix: None,
            match_label: HighlightedMatch::join(match_labels.into_iter(), ", "),
            paths: path_highlights,
            active: false,
        },
        tooltip_path.into(),
        paths_len,
    )
}

pub(super) fn render_footer(
    delegate: &RecentProjectsDelegate,
    cx: &mut Context<Picker<RecentProjectsDelegate>>,
) -> Option<AnyElement> {
    let focus_handle = delegate.focus_handle.clone();
    let selected_entry = delegate.filtered_entries.get(delegate.selected_index);

    let is_already_open_entry = matches!(
        selected_entry,
        Some(ProjectPickerEntry::OpenFolder { .. } | ProjectPickerEntry::OpenProject(_))
    );

    let show_move_to_new_window = match selected_entry {
        Some(ProjectPickerEntry::OpenProject(hit)) => {
            delegate.open_projects.len() >= 2
                && delegate.open_projects.get(hit.candidate_id).is_some()
        }
        _ => false,
    };

    let is_current_workspace_entry =
        if let Some(ProjectPickerEntry::OpenProject(hit)) = selected_entry {
            delegate
                .open_projects
                .get(hit.candidate_id)
                .is_some_and(|open_project| delegate.is_active_open_project(open_project))
        } else {
            false
        };

    let secondary_footer_actions = render_secondary_footer_action(
        selected_entry,
        is_current_workspace_entry,
        &focus_handle,
        cx,
    );

    let row = h_flex()
        .w_full()
        .h(px(36.))
        .px(px(8.))
        .gap(px(2.))
        .items_center()
        .child(div().flex_1())
        .when_some(secondary_footer_actions, |this, actions| {
            this.child(actions)
        });
    let row = render_footer_open_buttons(
        row,
        delegate,
        is_already_open_entry,
        show_move_to_new_window,
        &focus_handle,
        cx,
    );

    Some(
        v_flex()
            .w_full()
            .flex_none()
            .child(Divider::horizontal())
            .child(
                row.child(h_flex().flex_none().px(px(6.)).child(Divider::vertical()))
                    .child(render_actions_menu(
                        delegate,
                        selected_entry,
                        &focus_handle,
                        cx,
                    )),
            )
            .into_any(),
    )
}

fn render_secondary_footer_action(
    selected_entry: Option<&ProjectPickerEntry>,
    is_current_workspace_entry: bool,
    focus_handle: &FocusHandle,
    cx: &mut Context<Picker<RecentProjectsDelegate>>,
) -> Option<AnyElement> {
    match selected_entry {
        Some(ProjectPickerEntry::OpenFolder { .. }) => Some(
            Button::new("remove_selected", "Remove Folder")
                .style(ButtonStyle::Ghost)
                .color(Color::Muted)
                .key_binding(KeyBinding::for_action_in(&RemoveSelected, focus_handle, cx))
                .on_click(|_, window, cx| window.dispatch_action(RemoveSelected.boxed_clone(), cx))
                .into_any_element(),
        ),
        Some(ProjectPickerEntry::OpenProject(_)) if !is_current_workspace_entry => Some(
            Button::new("remove_selected", "Close Project")
                .style(ButtonStyle::Ghost)
                .color(Color::Muted)
                .key_binding(KeyBinding::for_action_in(&RemoveSelected, focus_handle, cx))
                .on_click(|_, window, cx| window.dispatch_action(RemoveSelected.boxed_clone(), cx))
                .into_any_element(),
        ),
        Some(ProjectPickerEntry::RecentProject(_)) => Some(
            Button::new("delete_recent", "Remove")
                .style(ButtonStyle::Ghost)
                .color(Color::Muted)
                .key_binding(KeyBinding::for_action_in(&RemoveSelected, focus_handle, cx))
                .on_click(|_, window, cx| window.dispatch_action(RemoveSelected.boxed_clone(), cx))
                .into_any_element(),
        ),
        _ => None,
    }
}

fn render_footer_open_buttons(
    row: Div,
    delegate: &RecentProjectsDelegate,
    is_already_open_entry: bool,
    show_move_to_new_window: bool,
    focus_handle: &FocusHandle,
    cx: &mut Context<Picker<RecentProjectsDelegate>>,
) -> Div {
    row.map(|this| {
        if is_already_open_entry {
            this.when(show_move_to_new_window, |this| {
                this.child(
                    Button::new("move_to_new_window", "New Window")
                        .style(ButtonStyle::Ghost)
                        .color(Color::Muted)
                        .key_binding(KeyBinding::for_action_in(
                            &menu::SecondaryConfirm,
                            focus_handle,
                            cx,
                        ))
                        .on_click(cx.listener(|picker, _, window, cx| {
                            let delegate = &picker.delegate;
                            let Some(ProjectPickerEntry::OpenProject(hit)) =
                                delegate.filtered_entries.get(delegate.selected_index)
                            else {
                                return;
                            };
                            let Some(open_project) = delegate.open_projects.get(hit.candidate_id)
                            else {
                                return;
                            };
                            move_open_project_to_new_window(
                                open_project.workspace.clone(),
                                window,
                                cx,
                            );
                        })),
                )
            })
            .child(
                Button::new("activate", "Activate")
                    .style(ButtonStyle::Ghost)
                    .color(Color::Muted)
                    .key_binding(KeyBinding::for_action_in(&menu::Confirm, focus_handle, cx))
                    .on_click(|_, window, cx| {
                        window.dispatch_action(menu::Confirm.boxed_clone(), cx)
                    }),
            )
        } else if delegate.create_new_window {
            this.child(
                Button::new("open_here", "This Window")
                    .style(ButtonStyle::Ghost)
                    .color(Color::Muted)
                    .key_binding(KeyBinding::for_action_in(
                        &menu::SecondaryConfirm,
                        focus_handle,
                        cx,
                    ))
                    .on_click(|_, window, cx| {
                        window.dispatch_action(menu::SecondaryConfirm.boxed_clone(), cx)
                    }),
            )
            .child(
                Button::new("open_new_window", "Open")
                    .style(ButtonStyle::Ghost)
                    .color(Color::Muted)
                    .key_binding(KeyBinding::for_action_in(&menu::Confirm, focus_handle, cx))
                    .on_click(|_, window, cx| {
                        window.dispatch_action(menu::Confirm.boxed_clone(), cx)
                    }),
            )
        } else {
            this.child(
                Button::new("open_new_window", "New Window")
                    .style(ButtonStyle::Ghost)
                    .color(Color::Muted)
                    .key_binding(KeyBinding::for_action_in(
                        &menu::SecondaryConfirm,
                        focus_handle,
                        cx,
                    ))
                    .on_click(|_, window, cx| {
                        window.dispatch_action(menu::SecondaryConfirm.boxed_clone(), cx)
                    }),
            )
            .child(
                Button::new("open_here", "Open")
                    .style(ButtonStyle::Ghost)
                    .color(Color::Muted)
                    .key_binding(KeyBinding::for_action_in(&menu::Confirm, focus_handle, cx))
                    .on_click(|_, window, cx| {
                        window.dispatch_action(menu::Confirm.boxed_clone(), cx)
                    }),
            )
        }
    })
}

fn render_actions_menu(
    delegate: &RecentProjectsDelegate,
    selected_entry: Option<&ProjectPickerEntry>,
    focus_handle: &FocusHandle,
    cx: &mut Context<Picker<RecentProjectsDelegate>>,
) -> PopoverMenu<ContextMenu> {
    PopoverMenu::new("actions-menu-popover")
        .with_handle(delegate.actions_menu_handle.clone())
        .anchor(gpui::Anchor::BottomRight)
        .trigger(
            Button::new("actions-trigger", "Actions")
                .style(ButtonStyle::Ghost)
                .color(Color::Muted)
                .selected_label_color(Color::Default)
                .selected_style(ButtonStyle::Secondary)
                .key_binding(KeyBinding::for_action_in(
                    &ToggleActionsMenu,
                    focus_handle,
                    cx,
                )),
        )
        .menu({
            let focus_handle = focus_handle.clone();
            let workspace_handle = delegate.workspace.clone();
            let create_new_window = delegate.create_new_window;
            let open_action = workspace::Open {
                create_new_window: Some(create_new_window),
            };
            let show_add_to_workspace = match selected_entry {
                Some(ProjectPickerEntry::RecentProject(hit)) => {
                    delegate.workspaces.get(hit.candidate_id).is_some()
                }
                _ => false,
            };

            move |window, cx| {
                Some(ContextMenu::build(window, cx, {
                    let focus_handle = focus_handle.clone();
                    let workspace_handle = workspace_handle.clone();
                    let open_action = open_action.clone();
                    move |menu, _, _| {
                        menu.context(focus_handle)
                            .when(show_add_to_workspace, |menu| {
                                menu.action(
                                    "Add Folder to this Project",
                                    AddToWorkspace.boxed_clone(),
                                )
                                .separator()
                            })
                            .entry("Open Local Folders", Some(open_action.boxed_clone()), {
                                let workspace_handle = workspace_handle.clone();
                                move |window, cx| {
                                    open_local_project(
                                        workspace_handle.clone(),
                                        create_new_window,
                                        window,
                                        cx,
                                    );
                                }
                            })
                    }
                }))
            }
        })
}
