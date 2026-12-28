use gpui::{
    ClickEvent, Context, Focusable as _, ListSizingBehavior, MouseButton, MouseUpEvent, Window,
    canvas, div, list, prelude::*, uniform_list,
};
use std::ops::Range;
use ui::{Checkbox, Divider, KeyBinding, Tooltip, prelude::*};

use crate::{
    ElementContainer, MultiSelectNext, PICKER_LIST_PADDING, Picker, PickerDelegate,
    SHELL_LIST_PADDING,
};

impl<D: PickerDelegate> Picker<D> {
    fn render_element(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        ix: usize,
    ) -> impl IntoElement + use<D> {
        let item_bounds = self.item_bounds.clone();
        let selectable =
            ix < self.delegate.match_count() && self.delegate.can_select(ix, window, cx);

        let supports_multi_select = self.delegate.supports_multi_select();
        let is_multi_selected = supports_multi_select && self.delegate.is_item_selected(ix);
        let multi_select_active = supports_multi_select && self.select_instead_of_open;

        let item_with_checkbox = if multi_select_active && selectable {
            let checkbox = self
                .render_multi_select_indicator(ix, is_multi_selected, cx)
                .into_any_element();
            self.delegate.render_match_with_checkbox(
                ix,
                ix == self.delegate.selected_index(),
                checkbox,
                window,
                cx,
            )
        } else {
            None
        };

        let use_fallback_indicator =
            multi_select_active && selectable && item_with_checkbox.is_none();
        let focus_handle = self.focus_handle(cx);

        div()
            .id(("item", ix))
            .when(selectable, |this| this.cursor_pointer())
            .when(use_fallback_indicator, |this| {
                this.hover(|s| s.bg(cx.theme().colors().ghost_element_hover))
            })
            .when(multi_select_active && selectable, |this| {
                this.tooltip(Tooltip::element(move |_window, cx| {
                    h_flex()
                        .gap(px(8.))
                        .child(
                            h_flex()
                                .gap(px(6.))
                                .child(KeyBinding::for_action_in(
                                    &MultiSelectNext,
                                    &focus_handle,
                                    cx,
                                ))
                                .child(Label::new("Select")),
                        )
                        .child(Divider::vertical())
                        .child(
                            h_flex()
                                .gap(px(6.))
                                .child(KeyBinding::for_action_in(&menu::Confirm, &focus_handle, cx))
                                .child(Label::new("Open")),
                        )
                        .into_any_element()
                }))
            })
            .child(
                canvas(
                    move |bounds, _window, _cx| {
                        item_bounds.borrow_mut().insert(ix, bounds);
                    },
                    |_bounds, _state, _window, _cx| {},
                )
                .size_full()
                .absolute()
                .top_0()
                .left_0(),
            )
            .when(!self.delegate.select_on_hover(), |this| {
                this.on_mouse_down(MouseButton::Left, |_, window, _cx| {
                    window.prevent_default();
                })
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.handle_click(ix, event.modifiers().secondary(), window, cx)
            }))
            // As of this writing, GPUI intercepts `ctrl-[mouse-event]`s on macOS
            // and produces right mouse button events. This matches platforms norms
            // but means that UIs which depend on holding ctrl down (such as the tab
            // switcher) can't be clicked on. Hence, this handler.
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                    // We specifically want to use the platform key here, as
                    // ctrl will already be held down for the tab switcher.
                    this.handle_click(ix, event.modifiers.platform, window, cx)
                }),
            )
            .when(self.delegate.select_on_hover(), |this| {
                this.on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                    if *hovered {
                        this.set_hovered_index(ix, window, cx);
                        cx.notify();
                    }
                }))
            })
            .map(|row| {
                if let Some(item) = item_with_checkbox {
                    row.child(item)
                } else if supports_multi_select {
                    row.child(
                        h_flex()
                            // Headers and separators cannot be part of the
                            // selection, so they get no indicator.
                            .when(use_fallback_indicator, |this| {
                                this.child(self.render_multi_select_indicator(
                                    ix,
                                    is_multi_selected,
                                    cx,
                                ))
                            })
                            .children(self.delegate.render_match(
                                ix,
                                ix == self.delegate.selected_index(),
                                window,
                                cx,
                            )),
                    )
                } else {
                    row.children(self.delegate.render_match(
                        ix,
                        ix == self.delegate.selected_index(),
                        window,
                        cx,
                    ))
                }
            })
            .when(
                self.delegate.separators_after_indices().contains(&ix),
                |picker| {
                    picker
                        .border_color(ui::separator_color(cx))
                        .border_b_1()
                        .py(px(-1.0))
                },
            )
    }

    fn render_multi_select_indicator(
        &self,
        ix: usize,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        Checkbox::new(("picker-multi-select-checkbox", ix), is_selected.into()).on_click(
            cx.listener(move |this, _: &ui::ToggleState, window, cx| {
                // Don't let the row's click handler also toggle the item.
                cx.stop_propagation();
                this.delegate.toggle_item_selected(ix, window, cx);
                cx.notify();
            }),
        )
    }

    pub(super) fn render_element_container(
        &self,
        cx: &mut Context<Self>,
        rows_touch_border: bool,
    ) -> impl IntoElement {
        // When the picker shrinks to fit its content, the list infers its size
        // from its items. When it fills its full height (preview visible), the
        // list fills the available space.
        let sizing_behavior = if self.fill_height() {
            ListSizingBehavior::Auto
        } else {
            ListSizingBehavior::Infer
        };
        let border = self.surface_border();
        let padding_top = if self.without_list_padding {
            gpui::px(0.)
        } else if self.shell_style {
            SHELL_LIST_PADDING
        } else {
            PICKER_LIST_PADDING
        };
        let padding_bottom = if self.without_list_padding {
            gpui::px(0.)
        } else if self.shell_style {
            SHELL_LIST_PADDING
        } else if rows_touch_border {
            PICKER_LIST_PADDING - border
        } else {
            PICKER_LIST_PADDING
        };

        match &self.element_container {
            ElementContainer::UniformList(scroll_handle) => uniform_list(
                "candidates",
                self.delegate.match_count(),
                cx.processor(move |picker, visible_range: Range<usize>, window, cx| {
                    visible_range
                        .map(|ix| picker.render_element(window, cx, ix))
                        .collect()
                }),
            )
            .with_sizing_behavior(sizing_behavior)
            .flex_grow_1()
            .pt(padding_top)
            .pb(padding_bottom)
            .track_scroll(&scroll_handle)
            .into_any_element(),
            ElementContainer::List(state) => list(
                state.clone(),
                cx.processor(|this, ix, window, cx| {
                    this.render_element(window, cx, ix).into_any_element()
                }),
            )
            .with_sizing_behavior(sizing_behavior)
            .flex_grow_1()
            .pt(padding_top)
            .pb(padding_bottom)
            .into_any_element(),
        }
    }
}
