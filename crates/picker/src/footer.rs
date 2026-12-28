use std::rc::Rc;

use gpui::{Action, FocusHandle, Focusable};
use ui::{ContextMenu, Divider, FluentBuilder, KeyBinding, PopoverMenu, Tooltip, prelude::*};

use crate::Picker;
use crate::PickerDelegate;
use crate::SetPreviewBelow;
use crate::SetPreviewRight;
use crate::ToggleActionsMenu;
use crate::TogglePreview;
use crate::preview;
use crate::{PICKER_CONTROL_GAP, PICKER_FOOT_HEIGHT, PICKER_FOOT_INSET};

/// Line in the Actions menu on the default footer.
pub enum PickerAction {
    Header(SharedString),
    Separator,
    Entry {
        label: SharedString,
        action: Box<dyn Action>,
        toggled: Option<bool>,
    },
}

impl PickerAction {
    pub fn button(label: impl Into<SharedString>, action: Box<dyn Action>) -> Self {
        Self::Entry {
            label: label.into(),
            action,
            toggled: None,
        }
    }

    /// A non-clickable section title.
    pub fn header(label: impl Into<SharedString>) -> Self {
        Self::Header(label.into())
    }

    /// A divider between groups of entries.
    pub fn separator() -> Self {
        Self::Separator
    }

    /// Make it possible to turn the previous item on and off
    pub fn toggled(mut self, toggled: bool) -> Self {
        if let Self::Entry { toggled: t, .. } = &mut self {
            *t = Some(toggled);
        }
        self
    }

    pub(crate) fn add_to_menu(&self, menu: ContextMenu, focus_handle: &FocusHandle) -> ContextMenu {
        match self {
            Self::Header(label) => menu.header(label),
            Self::Separator => menu.separator(),
            Self::Entry {
                label,
                action,
                toggled: Some(toggled),
            } => {
                let dispatched = action.boxed_clone();
                let handler_focus = focus_handle.clone();
                menu.toggleable_entry(
                    label,
                    *toggled,
                    ui::IconPosition::End,
                    Some(action.boxed_clone()),
                    move |window, cx| {
                        window.focus(&handler_focus, cx);
                        window.dispatch_action(dispatched.boxed_clone(), cx);
                    },
                )
            }
            Self::Entry {
                label,
                action,
                toggled: None,
            } => menu.action(label, action.boxed_clone()),
        }
    }
}

impl<D: PickerDelegate> Picker<D> {
    pub(crate) fn render_footer(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some(footer) = self.delegate.render_footer(window, cx) {
            return Some(footer);
        }
        self.render_default_footer(window, cx)
    }

    fn render_default_footer(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let actions = self.delegate.actions_menu(window, cx);

        if self.preview.is_none() && actions.is_empty() {
            return None;
        }

        let focus_handle = self.focus_handle(cx);
        if self.shell_style && actions.is_empty() {
            let has_rows = self.delegate.match_count() > 0
                || self.delegate.no_matches_text(window, cx).is_some();
            return Some(self.render_shell_footer(has_rows, cx).into_any_element());
        }

        let preview_visible =
            self.preview_layout().unwrap_or(preview::Layout::Hidden) != preview::Layout::Hidden;
        if actions.is_empty()
            && !preview_visible
            && !self.delegate.shows_footer_when_preview_hidden()
        {
            return None;
        }

        let border = self.surface_border();
        let height = if self.delegate.editor_position() == crate::PickerEditorPosition::End {
            PICKER_FOOT_HEIGHT
        } else {
            PICKER_FOOT_HEIGHT - border
        };
        let selected_count = self.delegate.selected_item_count();
        let footer = h_flex()
            .w_full()
            .h(height)
            .flex_none()
            .px(PICKER_FOOT_INSET - border)
            .gap(PICKER_CONTROL_GAP)
            .items_center()
            .when(self.preview.is_some(), |this| {
                this.child(self.render_preview_controls(window, cx))
            })
            .when(
                self.delegate.supports_multi_select() && selected_count > 0,
                |this| {
                    this.child(
                        h_flex().flex_none().px(crate::PICKER_LIST_PADDING).child(
                            Label::new(format!("{selected_count} selected"))
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        ),
                    )
                },
            )
            .child(div().flex_1())
            .when(!actions.is_empty(), |this| {
                this.child(self.render_actions_button(actions.into(), focus_handle, window, cx))
            });

        Some(
            v_flex()
                .w_full()
                .flex_none()
                .child(Divider::horizontal())
                .child(footer)
                .into_any_element(),
        )
    }

    /// One line, "Preview" at the left and its key at the right. The buttons that move an open
    /// preview stand beside the word.
    fn render_shell_footer(&self, has_rows: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let focus_handle = self.focus_handle(cx);
        let preview_visible =
            self.preview_layout().unwrap_or(preview::Layout::Hidden) != preview::Layout::Hidden;
        h_flex()
            .debug_selector(|| "picker_shell_footer".into())
            .w_full()
            .flex_none()
            .h(crate::SHELL_ROW_HEIGHT)
            .px(crate::SHELL_TEXT_INSET)
            .gap(px(8.))
            .items_center()
            .justify_between()
            .when(has_rows, |this| {
                this.border_t_1().border_color(ui::separator_color(cx))
            })
            .child(
                h_flex()
                    .ml(px(-5.))
                    .gap(px(8.))
                    .items_center()
                    .child(
                        Button::new("picker-preview-toggle", "Preview")
                            .style(ButtonStyle::Ghost)
                            .label_size(LabelSize::Small)
                            .color(if preview_visible {
                                Color::Default
                            } else {
                                Color::Placeholder
                            })
                            .tooltip(Tooltip::for_action_title("Preview", &TogglePreview))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_preview_visible(window, cx)
                            })),
                    )
                    .when(preview_visible, |this| {
                        this.child(self.render_preview_position_buttons(cx))
                    }),
            )
            .child(
                KeyBinding::for_action_in(&TogglePreview, &focus_handle, cx)
                    .color(Color::Placeholder),
            )
    }

    fn render_preview_position_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let right_focus_handle = self.focus_handle(cx);
        let below_focus_handle = right_focus_handle.clone();
        let current = self.preview_layout().unwrap_or(preview::Layout::Hidden);
        h_flex()
            .gap(PICKER_CONTROL_GAP)
            .items_center()
            .when(
                !self.is_panel()
                    || self.panel_preview_position == preview::PanelPreviewPosition::Below,
                |this| {
                    this.child(
                        IconButton::new("picker-preview-below", IconName::DiffUnified)
                            .icon_size(IconSize::Small)
                            .toggle_state(current == preview::Layout::Below)
                            .tooltip(move |_window, cx| {
                                Tooltip::for_action_in(
                                    "Preview Below",
                                    &SetPreviewBelow,
                                    &below_focus_handle,
                                    cx,
                                )
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_preview_layout(preview::Layout::Below, window, cx)
                            })),
                    )
                },
            )
            .when(
                !self.is_panel()
                    || self.panel_preview_position == preview::PanelPreviewPosition::Right,
                |this| {
                    this.child(
                        IconButton::new("picker-preview-right", IconName::DiffSplit)
                            .icon_size(IconSize::Small)
                            .toggle_state(current == preview::Layout::Right)
                            .tooltip(move |_window, cx| {
                                Tooltip::for_action_in(
                                    "Preview to the Right",
                                    &SetPreviewRight,
                                    &right_focus_handle,
                                    cx,
                                )
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_preview_layout(preview::Layout::Right, window, cx)
                            })),
                    )
                },
            )
    }

    fn render_preview_controls(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let right_focus_handle = self.focus_handle(cx);
        let below_focus_handle = right_focus_handle.clone();
        let current = self.preview_layout().unwrap_or(preview::Layout::Hidden);
        let preview_visible = current != preview::Layout::Hidden;
        let show_below_button =
            !self.is_panel() || self.panel_preview_position == preview::PanelPreviewPosition::Below;
        let show_right_button =
            !self.is_panel() || self.panel_preview_position == preview::PanelPreviewPosition::Right;

        let diff_split = if self.is_auto_vertical(window) {
            IconName::DiffSplitAuto
        } else {
            IconName::DiffSplit
        };

        h_flex()
            .flex_none()
            .items_center()
            .gap(PICKER_CONTROL_GAP)
            .child(
                h_flex().px(px(2.)).child(
                    Button::new("picker-preview-toggle", "Preview")
                        .style(ButtonStyle::Ghost)
                        .label_size(LabelSize::Small)
                        .color(if preview_visible {
                            Color::Default
                        } else {
                            Color::Placeholder
                        })
                        .tooltip(Tooltip::for_action_title("Preview", &TogglePreview))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_preview_visible(window, cx)
                        })),
                ),
            )
            .when(preview_visible, |this| {
                this.when(show_below_button, |this| {
                    this.child(
                        IconButton::new("picker-preview-below", IconName::DiffUnified)
                            .icon_size(IconSize::Small)
                            .toggle_state(current == preview::Layout::Below)
                            .tooltip(move |_window, cx| {
                                Tooltip::for_action_in(
                                    "Preview Below",
                                    &SetPreviewBelow,
                                    &below_focus_handle,
                                    cx,
                                )
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_preview_layout(preview::Layout::Below, window, cx)
                            })),
                    )
                })
                .when(show_right_button, |this| {
                    this.child(
                        IconButton::new("picker-preview-right", diff_split)
                            .icon_size(IconSize::Small)
                            .toggle_state(current == preview::Layout::Right)
                            .tooltip(move |_window, cx| {
                                Tooltip::for_action_in(
                                    "Preview to the Right",
                                    &SetPreviewRight,
                                    &right_focus_handle,
                                    cx,
                                )
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_preview_layout(preview::Layout::Right, window, cx)
                            })),
                    )
                })
            })
    }

    fn render_actions_button(
        &self,
        actions: Rc<[crate::footer::PickerAction]>,
        focus_handle: gpui::FocusHandle,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        PopoverMenu::new("picker-actions-menu")
            .with_handle(self.actions_menu_handle.clone())
            .trigger(
                Button::new("picker-actions-trigger", "Actions…")
                    .style(ButtonStyle::Ghost)
                    .color(Color::Muted)
                    .selected_label_color(Color::Default)
                    .key_binding(KeyBinding::for_action_in(
                        &ToggleActionsMenu,
                        &focus_handle,
                        cx,
                    ))
                    .selected_style(ButtonStyle::Secondary),
            )
            .menu(move |window, cx| {
                let actions = Rc::clone(&actions);
                let focus_handle = focus_handle.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    menu = menu.context(focus_handle.clone());
                    for item in actions.iter() {
                        menu = item.add_to_menu(menu, &focus_handle);
                    }
                    menu
                }))
            })
            .attach(gpui::Anchor::TopRight)
            .anchor(gpui::Anchor::BottomRight)
    }
}
