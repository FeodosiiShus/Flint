//! What stands where the icon bars at the window edges were: the tool windows of a side as text
//! tabs, and at the two ends of the left sidebar the search field and the button for the bottom
//! side.

use crate::dock::{Dock, PanelHandle};
use crate::tool_window_header::tool_window_title;
use gpui::{
    Action, AnyElement, App, Bounds, Element, ElementId, Entity, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, LayoutId, MouseButton, ParentElement, Role, ScrollHandle,
    SharedString, Styled, Window, div, hsla,
};
use ui::{ContextMenu, KeyBinding, PopoverMenu, SideTab, Tooltip, prelude::*, window_fills};

/// `ToolWindow.Stripe.separatorColor` (`toolbar-border`): `transparent-white-30`, `#FFFFFF21`,
/// in Islands Dark and `transparent-black-30`, `#00000020`, in Islands Light.
pub fn stripe_separator_color(is_light: bool) -> Hsla {
    if is_light {
        hsla(0., 0., 0., 32. / 255.)
    } else {
        hsla(0., 0., 1., 33. / 255.)
    }
}

const PROBLEMS_TITLE: &str = "Project Diagnostics";
const SERVICES_TITLE: &str = "Language Services";
const CHANGES_TITLE: &str = "Changes";
const SEARCH_FIELD_PLACEHOLDER: &str = "Search everywhere";
const MORE_TOOL_WINDOWS_TOOLTIP: &str = "More tool windows";
/// Puts the icon and the placeholder where the design has them.
const SEARCH_FIELD_PADDING: Pixels = px(9.);
const BUTTON_TITLE: &str = "Tool windows";
const BUTTON_ICON_SIZE: Pixels = px(16.);

fn full_title(panel: &dyn PanelHandle, window: &Window, cx: &App) -> &'static str {
    tool_window_title(
        panel
            .icon_tooltip(window, cx)
            .unwrap_or_else(|| panel.persistent_name()),
    )
}

/// The short name a tool window has on its tab.
fn tab_name(title: &'static str) -> &'static str {
    match title {
        PROBLEMS_TITLE => "Problems",
        SERVICES_TITLE => "Services",
        _ => title,
    }
}

/// The place of a tool window among the tabs of its side. Panels this list doesn't name follow in
/// the order of their activation priority.
pub(crate) fn tab_rank(panel: &dyn PanelHandle, window: &Window, cx: &App) -> usize {
    const ORDER: [&str; 7] = [
        "Project",
        CHANGES_TITLE,
        "Terminal",
        "Search",
        PROBLEMS_TITLE,
        "Git",
        SERVICES_TITLE,
    ];
    let title = full_title(panel, window, cx);
    ORDER
        .iter()
        .position(|name| *name == title)
        .unwrap_or(ORDER.len())
}

/// The errors in the project, as the Problems tool window counts them.
pub(crate) fn error_count<'a>(
    panels: impl Iterator<Item = &'a std::sync::Arc<dyn PanelHandle>>,
    window: &Window,
    cx: &App,
) -> usize {
    panels
        .filter(|panel| full_title(panel.as_ref(), window, cx) == PROBLEMS_TITLE)
        .find_map(|panel| panel.icon_label(window, cx)?.parse().ok())
        .unwrap_or(0)
}

fn tool_window_tab(
    dock: &Dock,
    index: usize,
    panel: std::sync::Arc<dyn PanelHandle>,
    dock_entity: Entity<Dock>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let position_key = dock.position().key();
    let title = full_title(panel.as_ref(), window, cx);
    let name = tab_name(title);
    let visible = dock.is_open() && dock.active_panel_index() == Some(index);
    let counts_while_shown = title == CHANGES_TITLE || title == PROBLEMS_TITLE;
    let count = panel
        .icon_label(window, cx)
        .filter(|_| counts_while_shown || !visible)
        .and_then(|label| label.parse::<usize>().ok())
        .unwrap_or(0);
    let dock_focus_handle = dock.dock_focus_handle();
    let panel_id = panel.panel_id().as_u64();
    let click_panel = panel.clone();
    let tooltip_panel = panel.clone();

    let tab = SideTab::new(("tool-window-tab", panel_id), name)
        .toggle_state(visible)
        .count(count)
        .when(title == PROBLEMS_TITLE, |tab| {
            tab.count_color(Color::VersionControlDeleted)
        })
        .debug_selector(move || format!("tool_window_tab_{position_key}_{index}"))
        .on_click(move |_, window, cx| {
            if visible {
                let focus_handle = click_panel.activation_focus_handle(cx);
                window.focus(&focus_handle, cx);
            } else {
                window.focus(&dock_focus_handle, cx);
                let action = click_panel.toggle_action(window, cx);
                window.dispatch_action(action, cx);
            }
        })
        .tooltip(move |window, cx| {
            let action = tooltip_panel.toggle_action(window, cx);
            Tooltip::for_action(name, &*action, cx)
        });

    ui::right_click_menu(("tool-window-menu", panel_id))
        .menu(move |window, cx| {
            crate::dock::panel_context_menu(panel.clone(), dock_entity.clone(), window, cx)
        })
        .trigger(move |_is_menu_open, _window, _cx| tab)
        .into_any_element()
}

/// The tabs of one side, in the order of the design. A tool window whose button the user hid has
/// a tab only while it is shown.
pub(crate) fn tool_window_tabs(
    dock: &Dock,
    dock_entity: &Entity<Dock>,
    window: &mut Window,
    cx: &mut App,
) -> (Vec<AnyElement>, bool) {
    let mut panels = dock
        .panel_handles()
        .cloned()
        .enumerate()
        .collect::<Vec<_>>();
    panels.sort_by_key(|(_, panel)| tab_rank(panel.as_ref(), window, cx));
    let mut tabs = Vec::new();
    let mut has_hidden = false;
    for (index, panel) in panels {
        let shown = dock.is_open() && dock.active_panel_index() == Some(index);
        if panel.icon(window, cx).is_none() && !shown {
            has_hidden |= panel.enabled(cx);
            continue;
        }
        tabs.push(tool_window_tab(
            dock,
            index,
            panel,
            dock_entity.clone(),
            window,
            cx,
        ));
    }
    (tabs, has_hidden)
}

pub(crate) fn more_tool_windows_menu(
    mut menu: ContextMenu,
    dock: &Entity<Dock>,
    window: &mut Window,
    cx: &mut App,
) -> ContextMenu {
    let dock_state = dock.read(cx);
    let dock_open = dock_state.is_open();
    let active_index = dock_state.active_panel_index();
    let dock_focus_handle = dock_state.dock_focus_handle();
    let mut panels = dock_state
        .panel_handles()
        .cloned()
        .enumerate()
        .collect::<Vec<_>>();
    panels.sort_by_key(|(_, panel)| tab_rank(panel.as_ref(), window, cx));
    for (index, panel) in panels {
        let label: SharedString = tab_name(full_title(panel.as_ref(), window, cx)).into();
        let visible = dock_open && active_index == Some(index);
        let dock_focus_handle = dock_focus_handle.clone();
        menu = menu.toggleable_entry(
            label,
            visible,
            IconPosition::Start,
            None,
            move |window, cx| {
                window.focus(&dock_focus_handle, cx);
                if !visible {
                    let action = panel.toggle_action(window, cx);
                    window.dispatch_action(action, cx);
                }
            },
        );
    }
    menu
}

/// `⋯` after the tabs. It stands there while a tool window of the side is hidden. While the
/// tabs only don't fit, it lies over their end, so that nothing moves to make room for it.
pub(crate) fn more_tool_windows_button(
    dock: Entity<Dock>,
    position_key: &'static str,
    has_hidden: bool,
    tabs_scroll_handle: ScrollHandle,
    cx: &App,
) -> impl IntoElement {
    let menu_dock = dock;
    let button = PopoverMenu::new(("tool-window-more", menu_dock.entity_id()))
        .menu(move |window, cx| {
            let dock = menu_dock.clone();
            Some(ContextMenu::build(window, cx, move |menu, window, cx| {
                more_tool_windows_menu(menu, &dock, window, cx)
            }))
        })
        .trigger_with_tooltip(
            IconButton::new("tool-window-more-button", IconName::Ellipsis)
                .icon_size(IconSize::Small)
                .icon_color(Color::Muted)
                .aria_label("More Tool Windows"),
            Tooltip::text(MORE_TOOL_WINDOWS_TOOLTIP),
        );
    let background = cx.theme().colors().background;
    let slot = div()
        .flex_none()
        .debug_selector(move || format!("tool_window_more_{position_key}"))
        .when(!has_hidden, |this| {
            this.absolute().right_0().occlude().bg(background)
        })
        .child(button);
    ShownIf {
        shown: Box::new(move || has_hidden || tabs_scroll_handle.max_offset().x > px(0.5)),
        child: slot.into_any_element(),
    }
}

/// Lays `child` out always and draws it only if `shown` says so once everything before it has
/// been laid out, so that it can depend on what didn't fit without moving anything.
struct ShownIf {
    shown: Box<dyn Fn() -> bool>,
    child: AnyElement,
}

impl IntoElement for ShownIf {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for ShownIf {
    type RequestLayoutState = ();
    type PrepaintState = bool;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let shown = (self.shown)();
        if shown {
            self.child.prepaint(window, cx);
        }
        shown
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        shown: &mut bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if *shown {
            self.child.paint(window, cx);
        }
    }
}

/// The field at the top of the sidebar, which opens Search Everywhere. It has the place and the
/// look of the search field of the Agents window.
pub(crate) fn sidebar_search_field(cx: &App) -> AnyElement {
    let action: Box<dyn Action> = Box::new(zed_actions::search_everywhere::Toggle { tab: None });
    // Flint is a macOS app, so the key reads as it does there, also where it is only drawn.
    let shortcut = KeyBinding::for_action(action.as_ref(), cx)
        .platform_style(PlatformStyle::Mac)
        // The two Shift of Double Shift read as one key.
        .join_repeated_keys();
    let tooltip = Tooltip::for_action_title(SEARCH_FIELD_PLACEHOLDER, action.as_ref());
    let focus_color = cx.theme().colors().border_focused;
    div()
        .flex_none()
        .px(ui::SIDEBAR_INSET)
        .child(
            ui::field(cx)
                .id("sidebar-search-field")
                .debug_selector(|| "sidebar_search_field".into())
                // Nothing may show through while the user asks for no transparency.
                .when(!ui::bar_is_glass(cx), |this| {
                    let background = cx.theme().colors().background.alpha(1.);
                    this.bg(background.blend(ui::raised_fill(cx)))
                })
                .role(Role::Button)
                .aria_label(SEARCH_FIELD_PLACEHOLDER)
                .tab_index(0)
                .h(ui::SEARCH_FIELD_HEIGHT)
                .px(SEARCH_FIELD_PADDING)
                .gap_2()
                .cursor_text()
                .focus_visible(move |style| style.border_color(focus_color))
                // The keyboard stays where it is, so Search Everywhere opens for the focused
                // editor just like Double Shift does.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
                .tooltip(tooltip)
                .child(
                    Icon::new(IconName::MagnifyingGlass)
                        .size(IconSize::Medium)
                        .color(Color::Placeholder),
                )
                .child(
                    div().flex_1().min_w_0().child(
                        Label::new(SEARCH_FIELD_PLACEHOLDER)
                            .color(Color::Placeholder)
                            .truncate(),
                    ),
                )
                .child(div().flex_none().child(shortcut.color(Color::Placeholder))),
        )
        .into_any_element()
}

/// The button at the foot of the sidebar, which opens the tool window of the bottom side that
/// was open last and closes the side again.
pub(crate) fn bottom_side_button(open: bool, errors: usize, cx: &App) -> AnyElement {
    let fills = window_fills(cx);
    let focus_color = cx.theme().colors().border_focused;
    let tooltip = Tooltip::for_action_title(BUTTON_TITLE, &crate::ToggleBottomDock);
    let color = ui::sidebar_button_color(open, cx);
    div()
        .flex_none()
        .px(ui::SIDEBAR_INSET)
        .child(
            h_flex()
                .id("tool-windows-button")
                .debug_selector(|| "tool_windows_button".into())
                .role(Role::Button)
                .aria_label(BUTTON_TITLE)
                .aria_toggled(if open {
                    gpui::Toggled::True
                } else {
                    gpui::Toggled::False
                })
                .tab_index(0)
                .h(ui::SIDEBAR_BUTTON_HEIGHT)
                .px(ui::SIDEBAR_INSET)
                .gap(ui::SIDEBAR_INSET)
                .border_1()
                .border_color(gpui::transparent_black())
                .rounded(ui::SIDEBAR_BUTTON_RADIUS)
                .cursor_pointer()
                .focus_visible(move |style| style.border_color(focus_color))
                .when(open, |this| this.bg(fills.open))
                .when(!open, |this| this.hover(move |style| style.bg(fills.hover)))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(|_, window, cx| {
                    window.dispatch_action(crate::ToggleBottomDock.boxed_clone(), cx)
                })
                .tooltip(tooltip)
                .child(
                    Icon::new(IconName::ToolWindows)
                        .size(IconSize::Custom(rems(f32::from(BUTTON_ICON_SIZE) / 16.)))
                        .color(color),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Label::new(BUTTON_TITLE).color(color).truncate()),
                )
                .when(errors > 0, |this| {
                    this.child(
                        div()
                            .debug_selector(|| "tool_windows_button_errors".into())
                            .child(
                                Label::new(errors.to_string())
                                    .size(LabelSize::Small)
                                    .color(Color::VersionControlDeleted),
                            ),
                    )
                }),
        )
        .into_any_element()
}

#[cfg(test)]
#[path = "tool_window_bar_tests.rs"]
mod tool_window_bar_tests;
