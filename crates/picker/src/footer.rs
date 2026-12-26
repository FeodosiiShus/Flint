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

const FOOTER_PADDING_X: Pixels = px(8.);
const FOOTER_PADDING_Y: Pixels = px(5.);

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

        Some(
            h_flex()
                .w_full()
                .px(FOOTER_PADDING_X)
                .py(FOOTER_PADDING_Y)
                .justify_between()
                .border_t_1()
                .border_color(cx.theme().colors().border_variant)
                .when(self.preview.is_some(), |this| {
                    this.child(self.render_preview_controls(window, cx))
                })
                .when(!actions.is_empty(), |this| {
                    this.child(self.render_actions_button(actions.into(), focus_handle, window, cx))
                })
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
            .gap_2()
            .justify_between()
            // With nothing between the header and the footer, the header's line serves both.
            .when(has_rows, |this| {
                this.border_t_1()
                    .border_color(cx.theme().colors().border_variant)
            })
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .id("picker-preview-toggle")
                            .debug_selector(|| "picker_shell_preview_toggle".into())
                            .role(gpui::Role::Button)
                            .aria_label("Preview")
                            .cursor_pointer()
                            .child(Label::new("Preview").size(LabelSize::Small).color(
                                if preview_visible {
                                    Color::Default
                                } else {
                                    Color::Placeholder
                                },
                            ))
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
                    .size(rems_from_px(12_f32))
                    .color(Color::Placeholder)
                    .platform_style(ui::PlatformStyle::Mac),
            )
    }

    fn render_preview_position_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let right_focus_handle = self.focus_handle(cx);
        let below_focus_handle = right_focus_handle.clone();
        let current = self.preview_layout().unwrap_or(preview::Layout::Hidden);
        h_flex()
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
        let focus_handle = self.focus_handle(cx);
        let right_focus_handle = focus_handle.clone();
        let below_focus_handle = focus_handle.clone();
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
            .child(
                Button::new("picker-preview-toggle", "Preview")
                    .label_size(LabelSize::Small)
                    .color(if preview_visible {
                        Color::Accent
                    } else {
                        Color::Placeholder
                    })
                    .key_binding(
                        KeyBinding::for_action_in(&TogglePreview, &focus_handle, cx)
                            .size(rems_from_px(12_f32)),
                    )
                    .on_click(
                        cx.listener(|this, _, window, cx| this.toggle_preview_visible(window, cx)),
                    ),
            )
            .when(preview_visible, |this| {
                this.child(Divider::vertical().mx_1())
                    .when(show_below_button, |this| {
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
                    .label_size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .key_binding(
                        KeyBinding::for_action_in(&ToggleActionsMenu, &focus_handle, cx)
                            .size(rems_from_px(12_f32)),
                    )
                    .selected_style(ui::ButtonStyle::Tinted(ui::TintColor::Accent)),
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
            .offset(gpui::Point {
                x: px(0.0),
                y: px(-2.0),
            })
    }
}
