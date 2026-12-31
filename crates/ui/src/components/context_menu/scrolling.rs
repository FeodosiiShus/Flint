use gpui::{
    Context, DefiniteLength, Div, Focusable, InteractiveElement, MouseDownEvent, Role, Size,
    Stateful, Window, canvas, div, prelude::*, px,
};

use super::{
    ContextMenu, ContextMenuEntry, ContextMenuItem, HoverTarget, MENU_WINDOW_MARGIN, SubmenuState,
    parts::empty_menu_row, reserves_icon_column,
};
use crate::{POPUP_MENU_METRICS, prelude::*, utils::WithRemSize};

impl ContextMenu {
    /// Hover tracking and dismissal on a click outside, with the open submenu
    /// (and its parent trigger) kept from cancelling the menu.
    fn hover_and_outside(&self, el: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        el.on_hover(cx.listener(|this, hovered: &bool, _, cx| {
            if *hovered {
                this.hover_target = HoverTarget::MainMenu;
                if let Some(parent) = &this.main_menu {
                    parent.update(cx, |parent, _| {
                        parent.hover_target = HoverTarget::Submenu;
                    });
                }
            }
        }))
        .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, window, cx| {
            if matches!(&this.submenu_state, SubmenuState::Open(_)) {
                if let Some(padded_bounds) = this.padded_submenu_bounds() {
                    if padded_bounds.contains(&event.position) {
                        return;
                    }
                }
            }

            if let Some(parent) = &this.main_menu {
                let overridden_by_parent_trigger = parent
                    .read(cx)
                    .submenu_trigger_bounds
                    .get()
                    .is_some_and(|bounds| bounds.contains(&event.position));
                if overridden_by_parent_trigger {
                    return;
                }
            }

            this.cancel(&menu::Cancel, window, cx)
        }))
    }

    /// The menu surface: capped below the title bar in a popover hosted under
    /// it (or by the window margin otherwise), with its rows scrolling inside.
    pub(super) fn render_menu_surface(
        &self,
        ui_font_size: Pixels,
        ui_font_family: SharedString,
        line_height: DefiniteLength,
        window_size: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let bounds_cell = self.main_menu_observed_bounds.clone();
        let menu_bounds_measure = canvas(
            {
                move |bounds, _window, _cx| {
                    bounds_cell.set(Some(bounds));
                }
            },
            |_bounds, _state, _window, _cx| {},
        )
        .size_full()
        .absolute()
        .top_0()
        .left_0();

        WithRemSize::new(ui_font_size)
            .occlude()
            .font_family(ui_font_family.clone())
            .line_height(line_height)
            .popup_surface(cx)
            .flex()
            .flex_row()
            .flex_shrink_0()
            .child(
                v_flex()
                    .id("context-menu")
                    .role(Role::Menu)
                    .max_h({
                        let top = if self.below_title_bar {
                            crate::utils::title_bar_extent(window, cx)
                        } else {
                            MENU_WINDOW_MARGIN
                        };
                        (window_size.height - top - MENU_WINDOW_MARGIN).max(px(0.))
                    })
                    .max_w(px(560.).min(window_size.width - MENU_WINDOW_MARGIN * 2.))
                    .overflow_x_hidden()
                    .flex_shrink_0()
                    .child(menu_bounds_measure)
                    .when_some(self.fixed_width, |this, width| {
                        this.w(width).overflow_x_hidden()
                    })
                    .when(self.fixed_width.is_none(), |this| {
                        this.min_w(px(180.)).flex_1()
                    })
                    .overflow_y_scroll()
                    .track_focus(&self.focus_handle(cx))
                    .key_context(self.key_context.as_ref())
                    .on_action(cx.listener(ContextMenu::select_first))
                    .on_action(cx.listener(ContextMenu::handle_select_last))
                    .on_action(cx.listener(ContextMenu::select_next))
                    .on_action(cx.listener(ContextMenu::select_previous))
                    .on_action(cx.listener(ContextMenu::select_submenu_child))
                    .on_action(cx.listener(ContextMenu::select_submenu_parent))
                    .on_action(cx.listener(ContextMenu::confirm))
                    .on_action(cx.listener(ContextMenu::secondary_confirm))
                    .on_action(cx.listener(ContextMenu::cancel))
                    .map(|this| self.hover_and_outside(this, cx))
                    .when_some(self.end_slot_action.as_ref(), |el, action| {
                        el.on_boxed_action(&**action, cx.listener(ContextMenu::end_slot))
                    })
                    .when(!self.delayed, |mut el| {
                        for item in self.items.iter() {
                            if let ContextMenuItem::Entry(ContextMenuEntry {
                                action: Some(action),
                                disabled: false,
                                ..
                            }) = item
                            {
                                el = el.on_boxed_action(
                                    &**action,
                                    cx.listener(ContextMenu::on_action_dispatch),
                                );
                            }
                        }
                        el
                    })
                    .child(self.render_rows(window, cx)),
            )
    }

    /// Rows in a tracked scroll container: one wrapper per row, so the scroll
    /// handle indexes the container's children and keyboard selection can be
    /// scrolled into view. A short menu keeps its height: `max_h_full` only
    /// caps it at the surface above.
    fn render_rows(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reserve_icon_column = reserves_icon_column(&self.items);
        v_flex()
            .id("context-menu-rows")
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll_handle)
            .max_h_full()
            .py(POPUP_MENU_METRICS.vertical_padding)
            .children(self.items.iter().enumerate().map(|(ix, item)| {
                // One wrapper per row: the tracked scroll
                // handle indexes the container's children.
                div().child(self.render_menu_item(ix, item, reserve_icon_column, window, cx))
            }))
            .when(self.items.is_empty(), |this| this.child(empty_menu_row()))
    }
}
