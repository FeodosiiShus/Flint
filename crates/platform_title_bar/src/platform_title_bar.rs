mod system_window_tabs;

use gpui::{
    Action, AnyElement, App, Context, Decorations, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, StatefulInteractiveElement, Styled, WeakEntity, Window,
    WindowButtonLayout, WindowControlArea, div, px,
};
use smallvec::SmallVec;
use std::mem;
use ui::{
    IslandMetrics,
    prelude::*,
    utils::{TRAFFIC_LIGHT_PADDING, platform_title_bar_height, title_bar_widget_height},
};
use workspace::{MultiWorkspace, SidebarRenderState, SidebarSide};

use crate::system_window_tabs::SystemWindowTabs;

pub use system_window_tabs::{
    DraggedWindowTab, MergeAllWindows, MoveTabToNewWindow, ShowNextWindowTab, ShowPreviousWindowTab,
};

#[cfg(target_os = "macos")]
const DEFAULT_TRAFFIC_LIGHT_POSITION: gpui::Point<Pixels> = gpui::point(px(9.), px(9.));

pub const PLATFORM_TITLE_BAR_DEBUG_SELECTOR: &str = "platform_title_bar";
#[cfg(target_os = "macos")]
const DEFAULT_TITLE_BAR_HEIGHT: Pixels = px(34.);

fn title_bar_top_inset(height: Pixels, cx: &App) -> Pixels {
    IslandMetrics::current(cx)
        .half_gap()
        .min(height - title_bar_widget_height(cx))
        .max(Pixels::ZERO)
}

/// How far a window's title bar reaches from its top edge, down to where its islands begin.
pub fn title_bar_extent(window: &Window, cx: &App) -> Pixels {
    let height = platform_title_bar_height(window, cx);
    height + title_bar_top_inset(height, cx)
}

/// Centres the macOS window buttons in a title bar that is `height` tall, unless `placed_y` says
/// they already are.
#[cfg(target_os = "macos")]
pub fn center_traffic_lights(height: Pixels, placed_y: &mut Option<Pixels>, window: &Window) {
    let default_position = DEFAULT_TRAFFIC_LIGHT_POSITION;
    let centered_y = default_position.y + (height - DEFAULT_TITLE_BAR_HEIGHT) / 2.;
    if *placed_y != Some(centered_y) {
        window.set_traffic_light_position(gpui::point(default_position.x, centered_y));
        *placed_y = Some(centered_y);
    }
}

/// Only macOS draws its window buttons over the title bar.
#[cfg(not(target_os = "macos"))]
pub fn center_traffic_lights(_height: Pixels, _placed_y: &mut Option<Pixels>, _window: &Window) {}

pub struct PlatformTitleBar {
    id: ElementId,
    platform_style: PlatformStyle,
    children: SmallVec<[AnyElement; 2]>,
    should_move: bool,
    system_window_tabs: Entity<SystemWindowTabs>,
    button_layout: Option<WindowButtonLayout>,
    multi_workspace: Option<WeakEntity<MultiWorkspace>>,
    #[cfg(target_os = "macos")]
    traffic_light_y: Option<Pixels>,
}

impl PlatformTitleBar {
    pub fn new(id: impl Into<ElementId>, cx: &mut Context<Self>) -> Self {
        let platform_style = PlatformStyle::platform();
        let system_window_tabs = cx.new(|_cx| SystemWindowTabs::new());

        Self {
            id: id.into(),
            platform_style,
            children: SmallVec::new(),
            should_move: false,
            system_window_tabs,
            button_layout: None,
            multi_workspace: None,
            #[cfg(target_os = "macos")]
            traffic_light_y: None,
        }
    }

    pub fn with_multi_workspace(mut self, multi_workspace: WeakEntity<MultiWorkspace>) -> Self {
        self.multi_workspace = Some(multi_workspace);
        self
    }

    pub fn set_multi_workspace(&mut self, multi_workspace: WeakEntity<MultiWorkspace>) {
        self.multi_workspace = Some(multi_workspace);
    }

    pub fn set_children<T>(&mut self, children: T)
    where
        T: IntoIterator<Item = AnyElement>,
    {
        self.children = children.into_iter().collect();
    }

    pub fn set_button_layout(&mut self, button_layout: Option<WindowButtonLayout>) {
        self.button_layout = button_layout;
    }

    fn effective_button_layout(
        &self,
        decorations: &Decorations,
        cx: &App,
    ) -> Option<WindowButtonLayout> {
        if self.platform_style == PlatformStyle::Linux
            && matches!(decorations, Decorations::Client { .. })
        {
            self.button_layout.or_else(|| cx.button_layout())
        } else {
            None
        }
    }

    pub fn init(cx: &mut App) {
        SystemWindowTabs::init(cx);
    }

    fn sidebar_render_state(&self, cx: &App) -> SidebarRenderState {
        self.multi_workspace
            .as_ref()
            .and_then(|mw| mw.upgrade())
            .map(|mw| mw.read(cx).sidebar_render_state(cx))
            .unwrap_or_default()
    }

    #[cfg(target_os = "macos")]
    fn update_traffic_light_position(&mut self, height: Pixels, window: &Window) {
        center_traffic_lights(height, &mut self.traffic_light_y, window);
    }
}

pub fn render_left_window_controls(
    _button_layout: Option<WindowButtonLayout>,
    _close_action: Box<dyn Action>,
    _window: &Window,
) -> Option<AnyElement> {
    None
}

pub fn render_right_window_controls(
    _button_layout: Option<WindowButtonLayout>,
    _close_action: Box<dyn Action>,
    _window: &Window,
    _cx: &App,
) -> Option<AnyElement> {
    None
}

impl Render for PlatformTitleBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let supported_controls = window.window_controls();
        let decorations = window.window_decorations();
        let height = platform_title_bar_height(window, cx);
        let top_inset = title_bar_top_inset(height, cx);
        #[cfg(target_os = "macos")]
        self.update_traffic_light_position(height + top_inset, window);
        let close_action = Box::new(workspace::CloseWindow);
        let children = mem::take(&mut self.children);

        let button_layout = self.effective_button_layout(&decorations, cx);
        let sidebar = self.sidebar_render_state(cx);
        let content_opacity = ui::frame_content_opacity(window.is_window_active());

        let title_bar = h_flex()
            .window_control_area(WindowControlArea::Drag)
            .w_full()
            .h(height)
            .pt(top_inset)
            .map(|this| {
                this.on_mouse_down_out(cx.listener(move |this, _ev, _window, _cx| {
                    this.should_move = false;
                }))
                .on_mouse_up(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, _ev, _window, _cx| {
                        this.should_move = false;
                    }),
                )
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, _ev, _window, _cx| {
                        this.should_move = true;
                    }),
                )
                .on_mouse_move(cx.listener(move |this, _ev, window, _| {
                    if this.should_move {
                        this.should_move = false;
                        window.start_window_move();
                    }
                }))
            })
            .map(|this| {
                // Note: On Windows the title bar behavior is handled by the platform implementation.
                this.id(self.id.clone())
                    .when(self.platform_style == PlatformStyle::Mac, |this| {
                        this.on_click(|event, window, _| {
                            if event.click_count() == 2 {
                                window.titlebar_double_click();
                            }
                        })
                    })
                    .when(
                        self.platform_style == PlatformStyle::Linux
                            && supported_controls.maximize
                            && window.is_resizable(),
                        |this| {
                            this.on_click(|event, window, _| {
                                if event.click_count() == 2 {
                                    window.zoom_window();
                                }
                            })
                        },
                    )
            })
            .map(|this| {
                let show_left_controls = !(sidebar.open && sidebar.side == SidebarSide::Left);

                if window.is_fullscreen() || window.is_simple_fullscreen() {
                    this.pl_2()
                } else if self.platform_style == PlatformStyle::Mac && show_left_controls {
                    this.pl(px(TRAFFIC_LIGHT_PADDING))
                } else if let Some(controls) = show_left_controls
                    .then(|| {
                        render_left_window_controls(
                            button_layout,
                            close_action.as_ref().boxed_clone(),
                            window,
                        )
                    })
                    .flatten()
                {
                    this.child(controls)
                } else {
                    this.pl_2()
                }
            })
            .debug_selector(|| PLATFORM_TITLE_BAR_DEBUG_SELECTOR.into())
            .content_stretch()
            .child(
                div()
                    .id(self.id.clone())
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .overflow_x_hidden()
                    .w_full()
                    .opacity(content_opacity)
                    .children(children),
            )
            .when(
                !window.is_fullscreen() && !window.is_simple_fullscreen(),
                |title_bar| {
                    let show_right_controls = !(sidebar.open && sidebar.side == SidebarSide::Right);

                    let title_bar = title_bar.children(
                        show_right_controls
                            .then(|| {
                                render_right_window_controls(
                                    button_layout,
                                    close_action.as_ref().boxed_clone(),
                                    window,
                                    cx,
                                )
                            })
                            .flatten(),
                    );

                    if self.platform_style == PlatformStyle::Linux
                        && matches!(decorations, Decorations::Client { .. })
                    {
                        title_bar.when(supported_controls.window_menu, |titlebar| {
                            titlebar.on_mouse_down(MouseButton::Right, move |ev, window, _| {
                                window.show_window_menu(ev.position)
                            })
                        })
                    } else {
                        title_bar
                    }
                },
            );

        v_flex()
            .w_full()
            .child(title_bar)
            .child(self.system_window_tabs.clone().into_any_element())
    }
}

impl ParentElement for PlatformTitleBar {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

#[cfg(test)]
#[path = "platform_title_bar_deep_tests.rs"]
mod platform_title_bar_deep_tests;
