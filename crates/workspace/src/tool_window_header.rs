use crate::ToggleZoom;
use crate::dock::{Dock, DockPosition, PanelHandle, PanelHeaderAction, add_panel_context_entries};
use crate::tool_window_bar::{ShownIf, more_tool_windows_button, tool_window_tabs};
use crate::tool_window_words::ToolWindowWords;
use gpui::{Action as _, Anchor, ElementId, Entity, ScrollHandle, canvas};
use std::{cell::Cell, rc::Rc, sync::Arc};
use ui::{
    ChromeRegion, ContextMenu, IconButtonShape, IconPosition, PopoverMenu, Tooltip, prelude::*,
    right_click_menu,
};
use util::ResultExt as _;

pub(crate) const TOOL_WINDOW_GROUP: &str = "tool-window";
const PANEL_NAME_SUFFIX: &str = " Panel";
const ROW_LEFT_INSET: Pixels = px(16.);
const ROW_RIGHT_INSET: Pixels = px(8.);
/// The row of the sidebar's tabs stands between the search field and the tree.
const SIDEBAR_TABS_ROW_HEIGHT: Pixels = px(48.);
/// Room for the focus outline of the first and last tab inside the scrolling row.
const TAB_OUTLINE_ROOM: Pixels = px(4.);
const HEADER_ACTION_BUTTON_SIZE: Pixels = px(22.);
const HEADER_ACTION_BUTTON_GAP: Pixels = px(2.);
const HEADER_ACTION_ICON_SIZE: Pixels = px(16.);
const HEADER_ACTION_ICON_MARGIN: Pixels = px(3.);
/// What the shown window puts into the row keeps at least this, and scrolls beyond it.
const HEADER_CONTENT_MIN_WIDTH: Pixels = px(120.);
/// The room `⋯` takes while it is drawn.
const MORE_SLOT_WIDTH: Pixels = px(22.);
const CONTENT_SEPARATOR_HEIGHT: Pixels = px(16.);
const CONTENT_SEPARATOR_LEFT_GAP: Pixels = px(16.);
const CONTENT_SEPARATOR_RIGHT_GAP: Pixels = px(12.);

pub(crate) fn tool_window_title(name: &str) -> &str {
    name.strip_suffix(PANEL_NAME_SUFFIX).unwrap_or(name)
}

fn header_action_side(icon_size: IconSize, rem_size: Pixels) -> Pixels {
    let icon_pixels = icon_size.rems().to_pixels(rem_size);
    HEADER_ACTION_BUTTON_SIZE.max(icon_pixels + HEADER_ACTION_ICON_MARGIN * 2.)
}

fn header_action_metrics(window: &Window, cx: &App) -> (IconSize, Pixels) {
    let icon_size = match ui::chrome_icon_scale(ChromeRegion::Panel, cx) {
        Some(_) => ui::chrome_icon_size(ChromeRegion::Panel, IconSize::Small, cx),
        None => IconSize::Custom(rems(
            f32::from(HEADER_ACTION_ICON_SIZE) / f32::from(window.rem_size()),
        )),
    };
    (icon_size, header_action_side(icon_size, window.rem_size()))
}

/// The menu of the row of tabs: what the buttons of the shown tool window do, hiding the side,
/// and where the tool window can go.
fn row_menu(
    panel: Arc<dyn PanelHandle>,
    dock: Entity<Dock>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ContextMenu> {
    let actions = panel.header_actions(window, cx);
    let focus_handle = panel.activation_focus_handle(cx);
    let dock_focus_handle = dock.read(cx).dock_focus_handle();
    ContextMenu::build(window, cx, move |mut menu, window, cx| {
        if !actions.is_empty() {
            menu = menu.context(focus_handle.clone());
            for PanelHeaderAction {
                tooltip,
                action,
                toggled,
                ..
            } in actions
            {
                if let Some(toggled) = toggled {
                    let click_action = action.boxed_clone();
                    let action_for_menu = action;
                    let focus_handle = focus_handle.clone();
                    menu = menu.toggleable_entry(
                        tooltip,
                        toggled,
                        IconPosition::Start,
                        Some(action_for_menu),
                        move |window, cx| {
                            window.focus(&focus_handle, cx);
                            window.dispatch_action(click_action.boxed_clone(), cx);
                        },
                    );
                } else {
                    menu = menu.action(tooltip, action);
                }
            }
        }
        menu = panel.extend_row_menu(menu, window, cx);
        if !menu.is_empty() {
            menu = menu.separator();
        }
        let hide_dock = dock.clone();
        menu = menu.entry(
            "Hide",
            Some(crate::CloseActiveDock.boxed_clone()),
            move |window, cx| {
                window.focus(&dock_focus_handle, cx);
                let action = hide_dock.read(cx).toggle_action();
                window.dispatch_action(action, cx);
            },
        );
        menu = add_panel_context_entries(menu.separator(), panel, dock.clone(), window, cx);
        add_closed_right_side_entries(menu, &dock, window, cx)
    })
}

/// A closed side at the right has no tabs and no button, so the menu of another side lists its
/// tool windows.
fn add_closed_right_side_entries(
    menu: ContextMenu,
    dock: &Entity<Dock>,
    window: &mut Window,
    cx: &mut App,
) -> ContextMenu {
    let Some(workspace) = dock.read(cx).workspace().upgrade() else {
        return menu;
    };
    let right_dock = workspace.read(cx).right_dock().clone();
    let state = right_dock.read(cx);
    if right_dock == *dock || state.is_open() || state.panels_len() == 0 {
        return menu;
    }
    crate::tool_window_bar::more_tool_windows_menu(
        menu.separator().header("Right Side"),
        &right_dock,
        window,
        cx,
    )
}

fn render_header_actions(
    dock: &Dock,
    panel: Arc<dyn PanelHandle>,
    dock_entity: Entity<Dock>,
    always_show_actions: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let position = dock.position();
    if position == DockPosition::Bottom {
        return None;
    }
    let position_key = position.key();
    let panel_id = panel.panel_id();
    let dock_focus_handle = dock.dock_focus_handle();
    let (icon_size, button_side) = header_action_metrics(window, cx);
    let header_actions = panel.header_actions(window, cx);
    // A window without actions of its own keeps `⋯` in sight, as the only sign of its menu.
    let on_hover = !always_show_actions && !header_actions.is_empty();
    let options = PopoverMenu::new(("tool-window-options", panel_id))
        .menu(move |window, cx| Some(row_menu(panel.clone(), dock_entity.clone(), window, cx)))
        .trigger_with_tooltip(
            IconButton::new(("tool-window-options-button", panel_id), IconName::Ellipsis)
                .shape(IconButtonShape::Square)
                .icon_size(icon_size)
                .icon_color(Color::Muted)
                .box_size(button_side)
                .aria_label("Tool Window Options"),
            Tooltip::text("Options"),
        )
        .anchor(Anchor::TopRight);
    Some(
        h_flex()
            .flex_none()
            .gap(HEADER_ACTION_BUTTON_GAP)
            .when(on_hover, |this| this.visible_on_hover(TOOL_WINDOW_GROUP))
            .children(header_actions.into_iter().map(
                |PanelHeaderAction {
                     id,
                     icon,
                     tooltip,
                     action,
                     ..
                 }| {
                    let tooltip_action = action.boxed_clone();
                    let dock_focus_handle = dock_focus_handle.clone();
                    let button = IconButton::new(
                        (ElementId::from(("tool-window-header-action", panel_id)), id),
                        icon,
                    )
                    .shape(IconButtonShape::Square)
                    .icon_size(icon_size)
                    .icon_color(Color::Muted)
                    .box_size(button_side)
                    .aria_label(tooltip)
                    .tooltip(move |_window, cx| Tooltip::for_action(tooltip, &*tooltip_action, cx))
                    .on_click(move |_, window, cx| {
                        window.focus(&dock_focus_handle, cx);
                        window.dispatch_action(action.boxed_clone(), cx);
                    });
                    div()
                        .debug_selector(move || {
                            format!("tool_window_header_action_{id}_{position_key}")
                        })
                        .child(button)
                },
            ))
            .child(
                div()
                    .debug_selector(move || format!("tool_window_options_{position_key}"))
                    .child(options),
            )
            .into_any_element(),
    )
}

/// The row of a side: its tool windows as tabs, then, after a thin line, the tabs of the shown
/// window itself. A side at the left or right also shows that window's buttons while the mouse is
/// over it; the bottom side has them in the row's menu only.
fn is_cut(scroll_handle: &ScrollHandle, tab: usize) -> bool {
    let row = scroll_handle.bounds();
    scroll_handle.bounds_for_item(tab).is_some_and(|bounds| {
        let shift = scroll_handle.offset().x;
        bounds.left() + shift < row.left() || bounds.right() + shift > row.right()
    })
}

/// Scrolls the row to the open tool window once for each new tab or width, so that the row can
/// still be scrolled away by hand. Only after the layout are the sizes of this frame known.
fn reveal_tab(
    tab: usize,
    scroll_handle: ScrollHandle,
    cx: &Context<Dock>,
) -> impl IntoElement + use<> {
    let dock = cx.entity().downgrade();
    canvas(
        move |_, _, cx| {
            let room = (
                tab,
                scroll_handle.bounds().size.width,
                scroll_handle.max_offset().x,
            );
            dock.update(cx, |dock, cx| {
                let changed = dock.revealed_tab.replace(Some(room)) != Some(room);
                if changed && is_cut(&scroll_handle, tab) {
                    scroll_handle.scroll_to_item(tab);
                    let dock = cx.entity_id();
                    cx.defer(move |cx| cx.notify(dock));
                }
            })
            .log_err();
        },
        |_, _, _, _| {},
    )
    .absolute()
}

/// The last button of the row while its side fills the window.
fn zoom_out_button(
    panel: &Arc<dyn PanelHandle>,
    position: DockPosition,
    window: &Window,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    if !panel.is_zoomed(window, cx) {
        return None;
    }
    let position_key = position.key();
    let panel_id = panel.panel_id();
    let focus_handle = panel.activation_focus_handle(cx);
    let button = IconButton::new(("tool-window-zoom-out", panel_id), IconName::Minimize)
        .shape(IconButtonShape::Square)
        .icon_size(IconSize::Small)
        .icon_color(Color::Muted)
        .box_size(HEADER_ACTION_BUTTON_SIZE)
        .aria_label("Zoom Out")
        .tooltip(Tooltip::text("Zoom Out"))
        .on_click(move |_, window, cx| {
            window.focus(&focus_handle, cx);
            window.dispatch_action(ToggleZoom.boxed_clone(), cx);
        });
    Some(
        div()
            .flex_none()
            .ml(HEADER_ACTION_BUTTON_GAP)
            .debug_selector(move || format!("tool_window_zoom_out_{position_key}"))
            .child(button),
    )
}

pub(crate) fn render_tool_window_header(
    dock: &Dock,
    panel: Arc<dyn PanelHandle>,
    header_content: Option<AnyElement>,
    always_show_actions: bool,
    window: &mut Window,
    cx: &mut Context<Dock>,
) -> AnyElement {
    let position = dock.position();
    let position_key = position.key();
    let panel_id = panel.panel_id();
    let dock_entity = cx.entity();
    let (tabs, has_hidden, shown_tab) = tool_window_tabs(dock, &dock_entity, window, cx);
    let scroll_handle = dock.tabs_scroll_handle();

    let actions = render_header_actions(
        dock,
        panel.clone(),
        dock_entity.clone(),
        always_show_actions,
        window,
        cx,
    );

    let cut = Rc::new(Cell::new(false));
    let lone_options = (position != DockPosition::Bottom
        && panel.header_actions(window, cx).is_empty())
    .then(|| panel.clone());
    let actions = actions.map(|actions| {
        if lone_options.is_none() {
            return actions;
        }
        let cut = cut.clone();
        ShownIf {
            shown: Box::new(move || !cut.get()),
            child: actions,
        }
        .into_any_element()
    });

    // A height the user set for tool window headers is the height of this row.
    let configured_height = ui::chrome_height(ChromeRegion::Panel, cx);
    let row_height = configured_height.unwrap_or(if position == DockPosition::Left {
        SIDEBAR_TABS_ROW_HEIGHT
    } else {
        ui::TAB_ROW_HEIGHT
    });
    // Behind the tabs, so that a right click on a tab, which has a menu of its own, doesn't
    // reach it.
    let menu_area = right_click_menu(("tool-window-header-menu", panel_id))
        .menu({
            let panel = panel.clone();
            let dock_entity = dock_entity.clone();
            move |window, cx| row_menu(panel.clone(), dock_entity.clone(), window, cx)
        })
        .trigger(move |_is_menu_open, _window, _cx| div().w_full().h(row_height));

    ui::fade_hover(h_flex(), cx)
        .debug_selector(move || format!("tool_window_header_{position_key}"))
        .relative()
        // The menu's element has no size of its own, so its place is given to it here.
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .child(menu_area),
        )
        .flex_none()
        .w_full()
        .items_center()
        .pl(ROW_LEFT_INSET - TAB_OUTLINE_ROOM)
        .pr(ROW_RIGHT_INSET)
        .h(row_height)
        .child(ToolWindowWords::new(
            h_flex()
                .id(("tool-window-tabs", position as usize))
                .debug_selector(move || format!("tool_window_words_{position_key}"))
                .min_w_0()
                .h_full()
                .items_center()
                .px(TAB_OUTLINE_ROOM)
                .gap(ui::SIDE_TAB_GAP)
                .overflow_x_scroll()
                .track_scroll(&scroll_handle)
                .children(tabs),
            more_tool_windows_button(dock_entity.clone(), position_key, lone_options, cut.clone()),
            MORE_SLOT_WIDTH,
            has_hidden,
            cut,
        ))
        .children(shown_tab.map(|tab| reveal_tab(tab, scroll_handle.clone(), cx)))
        .map(|this| match header_content {
            Some(content) => this
                .child(
                    div()
                        .flex_none()
                        .ml(CONTENT_SEPARATOR_LEFT_GAP)
                        .mr(CONTENT_SEPARATOR_RIGHT_GAP)
                        .w(px(1.))
                        .h(CONTENT_SEPARATOR_HEIGHT)
                        .bg(ui::separator_color(cx)),
                )
                .child(
                    h_flex()
                        .id(("tool-window-header-content", position as usize))
                        .debug_selector(move || {
                            format!("tool_window_header_content_{position_key}")
                        })
                        .flex_1()
                        .min_w(HEADER_CONTENT_MIN_WIDTH)
                        .h_full()
                        .overflow_x_scroll()
                        .child(content),
                ),
            None => this.child(div().flex_1()),
        })
        .children(actions)
        .children(zoom_out_button(&panel, position, window, cx))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_window_header_action_side_keeps_intellij_minimum_around_the_icon() {
        let rem_size = px(16.);
        assert_eq!(
            header_action_side(IconSize::Custom(rems(1.)), rem_size),
            px(22.),
            "a 16 px icon sits in IntelliJ's 22 px toolbar button"
        );
        assert_eq!(
            header_action_side(IconSize::Custom(rems(1.5)), rem_size),
            px(30.),
            "a larger icon keeps 3 px around it"
        );
    }
}
