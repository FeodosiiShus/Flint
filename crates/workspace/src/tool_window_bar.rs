use crate::WorkspaceSettings;
use crate::dock::{
    Dock, PanelHandle, add_show_tool_window_names_entry, panel_context_menu, panel_has_focus,
};
use crate::tool_window_header::tool_window_title;
use crate::workspace_settings::ToolWindowBarsSettings;
use gpui::{
    Action, Anchor, AnyElement, App, ClickEvent, Context, CursorStyle, DismissEvent, Edges, Entity,
    FocusHandle, Focusable, Hsla, IntoElement, MouseButton, MouseDownEvent, ParentElement, Point,
    Render, Role, SharedString, Stateful, Styled, Subscription, Toggled, Window, anchored,
    deferred, div, hsla, px, rems, transparent_black,
};
use settings::{Settings, SettingsStore};
use std::sync::Arc;
use std::time::Duration;
use theme::ThemeColors;
use ui::{
    ActivityIndicator, ActivityIndicatorKind, ContextMenu, CountBadge, IslandMetrics, PopoverMenu,
    ToolbarWidgetColors, Tooltip, bar_is_glass, prelude::*, right_click_menu,
};

const BUTTON_GAP: Pixels = px(0.);
const BADGE_INSET: Pixels = px(2.);
const LIGHT_BACKGROUND_LUMINANCE: f32 = 0.55;

const FILL_INSET: Pixels = px(4.);
const FOCUSED_FILL_OPACITY: f32 = 0.22;
const BUTTON_RADIUS: Pixels = px(6.);
const BUTTON_RADIUS_COMPACT: Pixels = px(4.);
// `StripeButtonSeparator`: a 11 px slot holding a 24x1 line.
const SEPARATOR_HEIGHT: Pixels = px(11.);
const SEPARATOR_LINE_WIDTH: Pixels = px(24.);
const NAMES_BAR_WIDTH: Pixels = px(60.);
const NAMES_ICON_LABEL_GAP: Pixels = px(3.);
const NAMES_LABEL_HEIGHT: Pixels = px(13.);
const NAMES_LABEL_FONT_SIZE: Pixels = px(11.);
// UIBundle `tool.window.new.stripe.more.title`.
const MORE_TOOL_WINDOWS_TOOLTIP: &str = "More tool windows";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolWindowBarSide {
    Left,
    Right,
}

impl ToolWindowBarSide {
    fn key(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    fn menu_placement(self) -> (Anchor, Anchor) {
        match self {
            Self::Left => (Anchor::TopLeft, Anchor::TopRight),
            Self::Right => (Anchor::TopRight, Anchor::TopLeft),
        }
    }
}

/// The IntelliJ New UI geometry of one stripe button: the clickable box, the fill pill inside
/// it and the pill's corner radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolWindowButtonMetrics {
    pub box_width: Pixels,
    pub box_height: Pixels,
    pub fill_width: Pixels,
    pub fill_height: Pixels,
    pub fill_insets: Edges<Pixels>,
    pub radius: Pixels,
}

impl ToolWindowButtonMetrics {
    pub fn new(settings: &ToolWindowBarsSettings) -> Self {
        let icon_box_side = settings.bar_width();
        let (box_width, box_height) = if settings.show_names {
            (
                NAMES_BAR_WIDTH,
                icon_box_side + NAMES_ICON_LABEL_GAP + NAMES_LABEL_HEIGHT,
            )
        } else {
            (icon_box_side, icon_box_side)
        };

        Self {
            box_width,
            box_height,
            fill_width: box_width - FILL_INSET * 2.,
            fill_height: box_height - FILL_INSET * 2.,
            fill_insets: Edges::all(FILL_INSET),
            radius: if settings.uses_compact_icons() {
                BUTTON_RADIUS_COMPACT
            } else {
                BUTTON_RADIUS
            },
        }
    }

    /// `SquareStripeButtonLookHorizontalText` grows the named button by one font height per
    /// line of its split stripe title.
    pub fn with_label_lines(mut self, lines: usize) -> Self {
        let extra_height = NAMES_LABEL_HEIGHT * lines.saturating_sub(1) as f32;
        self.box_height += extra_height;
        self.fill_height += extra_height;
        self
    }
}

/// IntelliJ splits the stripe title at its first space into at most two lines
/// (`SquareStripeButtonLookHorizontalText.getStripeSplitText`).
fn stripe_label_lines(name: &str) -> Vec<&str> {
    name.trim().splitn(2, ' ').collect()
}

/// `ToolWindow.Stripe.separatorColor` (`toolbar-border`): `transparent-white-30`, `#FFFFFF21`,
/// in Islands Dark and `transparent-black-30`, `#00000020`, in Islands Light.
pub fn stripe_separator_color(is_light: bool) -> Hsla {
    if is_light {
        hsla(0., 0., 0., 32. / 255.)
    } else {
        hsla(0., 0., 1., 33. / 255.)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolWindowButtonState {
    Closed,
    Open,
    Focused,
}

impl ToolWindowButtonState {
    pub fn new(panel_visible: bool, panel_focused: bool) -> Self {
        match (panel_visible, panel_focused) {
            (false, _) => Self::Closed,
            (true, false) => Self::Open,
            (true, true) => Self::Focused,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolWindowButtonColors {
    pub background: Option<Hsla>,
    pub icon: Hsla,
}

pub fn tool_window_button_colors(
    state: ToolWindowButtonState,
    glass: Option<ToolbarWidgetColors>,
    colors: &ThemeColors,
) -> ToolWindowButtonColors {
    match state {
        ToolWindowButtonState::Closed => ToolWindowButtonColors {
            background: None,
            icon: colors.icon,
        },
        ToolWindowButtonState::Open => ToolWindowButtonColors {
            background: Some(glass.map_or(colors.ghost_element_active, |glass| glass.open)),
            icon: colors.icon,
        },
        ToolWindowButtonState::Focused if glass.is_some() => ToolWindowButtonColors {
            background: Some(colors.text_accent.opacity(FOCUSED_FILL_OPACITY)),
            icon: colors.text_accent,
        },
        ToolWindowButtonState::Focused => ToolWindowButtonColors {
            background: Some(colors.text_accent),
            icon: contrasting_foreground(colors.text_accent),
        },
    }
}

fn contrasting_foreground(background: Hsla) -> Hsla {
    let rgb = background.to_rgb();
    let luminance = 0.2126 * rgb.r + 0.7152 * rgb.g + 0.0722 * rgb.b;
    if luminance > LIGHT_BACKGROUND_LUMINANCE {
        gpui::black()
    } else {
        gpui::white()
    }
}

struct ToolWindowButton {
    panel: Arc<dyn PanelHandle>,
    dock: Entity<Dock>,
    dock_focus_handle: FocusHandle,
    position_key: &'static str,
    index: usize,
    icon: IconName,
    name: &'static str,
    state: ToolWindowButtonState,
    badge: Option<usize>,
    activity: Option<SharedString>,
}

fn stripe_click_action(
    panel: &dyn PanelHandle,
    dock: &Entity<Dock>,
    state: ToolWindowButtonState,
    window: &Window,
    cx: &App,
) -> Box<dyn Action> {
    match state {
        ToolWindowButtonState::Closed => panel.toggle_action(window, cx),
        ToolWindowButtonState::Open | ToolWindowButtonState::Focused => {
            dock.read(cx).toggle_action()
        }
    }
}

pub struct ToolWindowBar {
    side: ToolWindowBarSide,
    left_dock: Entity<Dock>,
    bottom_dock: Entity<Dock>,
    right_dock: Entity<Dock>,
    context_menu: Option<(Entity<ContextMenu>, Point<Pixels>, Subscription)>,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct StripeFills {
    hover: Hsla,
    pressed: Hsla,
}

impl StripeFills {
    fn current(cx: &App) -> Self {
        if bar_is_glass(cx) {
            let glass = ToolbarWidgetColors::on_frame(cx);
            Self {
                hover: glass.hover,
                pressed: glass.open,
            }
        } else {
            let colors = cx.theme().colors();
            Self {
                hover: colors.ghost_element_hover,
                pressed: colors.ghost_element_active,
            }
        }
    }
}

fn stripe_fill(
    id: impl Into<ElementId>,
    metrics: &ToolWindowButtonMetrics,
    group: &SharedString,
    fixed_background: Option<Hsla>,
    hover_background: Hsla,
    pressed_background: Hsla,
) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .top(metrics.fill_insets.top)
        .bottom(metrics.fill_insets.bottom)
        .left(metrics.fill_insets.left)
        .right(metrics.fill_insets.right)
        .rounded(metrics.radius)
        .map(|this| match fixed_background {
            Some(background) => this.bg(background),
            None => this
                .group_hover(group.clone(), move |style| style.bg(hover_background))
                .group_active(group.clone(), move |style| style.bg(pressed_background)),
        })
}

#[derive(IntoElement)]
struct MoreToolWindowsTrigger {
    metrics: ToolWindowButtonMetrics,
    icon: IconName,
    icon_size: IconSize,
    icon_color: Hsla,
    disabled_icon_color: Hsla,
    hover_background: Hsla,
    pressed_background: Hsla,
    disabled: bool,
    toggled: bool,
    cursor_style: CursorStyle,
    on_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
}

impl MoreToolWindowsTrigger {
    fn new(
        metrics: ToolWindowButtonMetrics,
        icon: IconName,
        icon_size: IconSize,
        fills: StripeFills,
        colors: &ThemeColors,
    ) -> Self {
        Self {
            metrics,
            icon,
            icon_size,
            icon_color: colors.icon,
            disabled_icon_color: colors.icon_disabled,
            hover_background: fills.hover,
            pressed_background: fills.pressed,
            disabled: false,
            toggled: false,
            cursor_style: CursorStyle::PointingHand,
            on_click: None,
        }
    }
}

impl Clickable for MoreToolWindowsTrigger {
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    fn cursor_style(mut self, cursor_style: CursorStyle) -> Self {
        self.cursor_style = cursor_style;
        self
    }
}

impl Toggleable for MoreToolWindowsTrigger {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.toggled = selected;
        self
    }
}

impl Disableable for MoreToolWindowsTrigger {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for MoreToolWindowsTrigger {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let metrics = self.metrics;
        let interactive = !self.disabled;
        let group = SharedString::new_static("tool-window-more-fill");
        let (hover_background, pressed_background) = if interactive {
            (self.hover_background, self.pressed_background)
        } else {
            (transparent_black(), transparent_black())
        };
        let fixed_background = (interactive && self.toggled).then_some(self.pressed_background);
        let fill = stripe_fill(
            "tool-window-more-fill",
            &metrics,
            &group,
            fixed_background,
            hover_background,
            pressed_background,
        );
        let icon_color = if interactive {
            self.icon_color
        } else {
            self.disabled_icon_color
        };

        div()
            .id("tool-window-more-button")
            .role(Role::Button)
            .aria_label("More Tool Windows")
            .aria_toggled(if self.toggled {
                Toggled::True
            } else {
                Toggled::False
            })
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .relative()
            .w(metrics.box_width)
            .h(metrics.box_height)
            .pt(metrics.fill_insets.top)
            .pb(metrics.fill_insets.bottom)
            .pl(metrics.fill_insets.left)
            .pr(metrics.fill_insets.right)
            .group(group)
            .map(|this| {
                if interactive {
                    this.cursor(self.cursor_style)
                } else {
                    this.cursor_not_allowed()
                }
            })
            .when_some(self.on_click.filter(|_| interactive), |this, on_click| {
                this.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(move |event, window, cx| {
                        cx.stop_propagation();
                        on_click(event, window, cx)
                    })
            })
            .when(!self.toggled, |this| {
                this.tooltip_show_delay(Duration::ZERO)
                    .tooltip(Tooltip::text(MORE_TOOL_WINDOWS_TOOLTIP))
            })
            .child(fill)
            .child(
                Icon::new(self.icon)
                    .size(self.icon_size)
                    .color(Color::Custom(icon_color)),
            )
    }
}

impl ToolWindowBar {
    pub fn new(
        side: ToolWindowBarSide,
        left_dock: Entity<Dock>,
        bottom_dock: Entity<Dock>,
        right_dock: Entity<Dock>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe(&left_dock, |_, _, cx| cx.notify()),
            cx.observe(&bottom_dock, |_, _, cx| cx.notify()),
            cx.observe(&right_dock, |_, _, cx| cx.notify()),
            cx.observe_global::<SettingsStore>(|_, cx| cx.notify()),
        ];
        Self {
            side,
            left_dock,
            bottom_dock,
            right_dock,
            context_menu: None,
            _subscriptions: subscriptions,
        }
    }

    /// Right-clicking the empty stripe shows a popup with only "Show Tool Window Names", like
    /// IntelliJ's `ResizeStripeManager`.
    fn deploy_bar_context_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let show_names = WorkspaceSettings::get_global(cx)
            .tool_window_bars
            .show_names;
        let menu = ContextMenu::build(window, cx, move |menu, _, _| {
            add_show_tool_window_names_entry(menu, show_names)
        });
        let previous_focus = window.focused(cx);
        window.focus(&menu.focus_handle(cx), cx);
        let subscription = cx.subscribe_in(
            &menu,
            window,
            move |this, menu, _: &DismissEvent, window, cx| {
                if menu.focus_handle(cx).contains_focused(window, cx)
                    && let Some(previous_focus) = previous_focus.as_ref()
                {
                    window.focus(previous_focus, cx);
                }
                this.context_menu = None;
                cx.notify();
            },
        );
        self.context_menu = Some((menu, position, subscription));
        cx.notify();
    }

    fn top_dock(&self) -> &Entity<Dock> {
        match self.side {
            ToolWindowBarSide::Left => &self.left_dock,
            ToolWindowBarSide::Right => &self.right_dock,
        }
    }

    fn bottom_group_dock(&self) -> Option<&Entity<Dock>> {
        match self.side {
            ToolWindowBarSide::Left => Some(&self.bottom_dock),
            ToolWindowBarSide::Right => None,
        }
    }

    fn dock_buttons(dock: &Entity<Dock>, window: &Window, cx: &App) -> Vec<ToolWindowButton> {
        let dock_state = dock.read(cx);
        let position_key = dock_state.position().key();
        let active_index = dock_state.active_panel_index();
        let dock_open = dock_state.is_open();
        let dock_focus_handle = dock_state.focus_handle(cx);
        dock_state
            .panel_handles()
            .enumerate()
            .filter_map(|(index, panel)| {
                let icon = panel.icon(window, cx)?;
                let name = tool_window_title(panel.icon_tooltip(window, cx)?);
                let panel_visible = dock_open && active_index == Some(index);
                let panel_focused = panel_visible && panel_has_focus(panel.as_ref(), window, cx);
                let badge = panel
                    .icon_label(window, cx)
                    .filter(|_| !panel_visible)
                    .and_then(|label| label.parse::<usize>().ok());
                Some(ToolWindowButton {
                    panel: panel.clone(),
                    dock: dock.clone(),
                    dock_focus_handle: dock_focus_handle.clone(),
                    position_key,
                    index,
                    icon,
                    name,
                    state: ToolWindowButtonState::new(panel_visible, panel_focused),
                    badge,
                    activity: panel.activity(cx),
                })
            })
            .collect()
    }

    fn render_button(
        &self,
        button: ToolWindowButton,
        settings: &ToolWindowBarsSettings,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let StripeFills {
            hover: hover_background,
            pressed: pressed_background,
        } = StripeFills::current(cx);
        let glass = bar_is_glass(cx).then(|| ToolbarWidgetColors::on_frame(cx));
        let button_colors = tool_window_button_colors(button.state, glass, colors);
        let label_color = if button.state == ToolWindowButtonState::Focused {
            Color::Custom(button_colors.icon)
        } else {
            Color::Muted
        };
        let show_names = settings.show_names;
        let name = button.name;
        let label_lines = if show_names {
            stripe_label_lines(name)
        } else {
            Vec::new()
        };
        let metrics = ToolWindowButtonMetrics::new(settings).with_label_lines(label_lines.len());
        let icon_size = IconSize::Custom(rems(
            f32::from(settings.icon_size) / f32::from(window.rem_size()),
        ));
        let label_size = LabelSize::Custom(rems(
            f32::from(NAMES_LABEL_FONT_SIZE) / f32::from(window.rem_size()),
        ));
        let position_key = button.position_key;
        let index = button.index;
        let state = button.state;
        let panel_id = button.panel.panel_id().as_u64();
        let dock_focus_handle = button.dock_focus_handle;
        let (menu_anchor, menu_attach) = self.side.menu_placement();
        let panel = button.panel;
        let dock = button.dock;
        let activity = button.activity;
        // Both sit in the same corner.
        let badge = button.badge.filter(|_| activity.is_none());
        let shows_activity = activity.is_some();
        let click_panel = panel.clone();
        let click_dock = dock.clone();
        let tooltip_panel = panel.clone();
        let icon = tool_window_icon(button.icon, settings);
        let fill_group = SharedString::new_static("tool-window-button-fill");
        let fill = stripe_fill(
            ("tool-window-button-fill", panel_id),
            &metrics,
            &fill_group,
            button_colors.background,
            hover_background,
            pressed_background,
        );

        let trigger = div()
            .id(("tool-window-button", panel_id))
            .debug_selector(move || format!("tool_window_button_{position_key}_{index}"))
            .role(Role::Button)
            .aria_label(name)
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(NAMES_ICON_LABEL_GAP)
            .relative()
            .cursor_pointer()
            .w(metrics.box_width)
            .h(metrics.box_height)
            .pt(metrics.fill_insets.top)
            .pb(metrics.fill_insets.bottom)
            .pl(metrics.fill_insets.left)
            .pr(metrics.fill_insets.right)
            .group(fill_group)
            .child(fill)
            .child(
                div()
                    .debug_selector(move || {
                        format!("tool_window_button_{position_key}_{index}_icon")
                    })
                    .child(
                        Icon::new(icon)
                            .size(icon_size)
                            .color(Color::Custom(button_colors.icon)),
                    ),
            )
            .when(show_names, |this| {
                this.child(
                    v_flex()
                        .debug_selector(move || {
                            format!("tool_window_button_{position_key}_{index}_label")
                        })
                        .w_full()
                        .h(NAMES_LABEL_HEIGHT * label_lines.len() as f32)
                        .children(label_lines.into_iter().map(|line| {
                            div()
                                .w_full()
                                .h(NAMES_LABEL_HEIGHT)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Label::new(line)
                                        .size(label_size)
                                        .color(label_color)
                                        .truncate(),
                                )
                        })),
                )
            })
            .on_click(move |_, window, cx| {
                window.focus(&dock_focus_handle, cx);
                let action =
                    stripe_click_action(click_panel.as_ref(), &click_dock, state, window, cx);
                window.dispatch_action(action, cx);
            })
            .tooltip_show_delay(Duration::ZERO)
            .tooltip(move |window, cx| {
                let action = tooltip_panel.toggle_action(window, cx);
                match &activity {
                    Some(activity) => {
                        Tooltip::with_meta(name, Some(&*action), activity.clone(), cx)
                    }
                    None => Tooltip::for_action(name, &*action, cx),
                }
            });

        right_click_menu(("tool-window-menu", panel_id))
            .menu(move |window, cx| {
                panel_context_menu(panel.clone(), dock.clone(), true, window, cx)
            })
            .anchor(menu_anchor)
            .attach(menu_attach)
            .trigger(move |_is_menu_open, _window, _cx| {
                div()
                    .relative()
                    .child(trigger)
                    .when(shows_activity, |this| {
                        this.child(
                            div()
                                .debug_selector(|| "tool_window_button_activity".into())
                                .absolute()
                                .top_0()
                                .right(BADGE_INSET)
                                .child(
                                    ActivityIndicator::new(ActivityIndicatorKind::Running)
                                        .size(IconSize::XSmall),
                                ),
                        )
                    })
                    .when_some(badge, |this, count| {
                        this.child(
                            div()
                                .absolute()
                                .top_0()
                                .right(BADGE_INSET)
                                .child(CountBadge::new(count)),
                        )
                    })
            })
            .into_any_element()
    }

    fn render_more_button(
        &self,
        settings: &ToolWindowBarsSettings,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let docks = [
            self.left_dock.clone(),
            self.bottom_dock.clone(),
            self.right_dock.clone(),
        ];
        let icon_size = IconSize::Custom(rems(
            f32::from(settings.icon_size) / f32::from(window.rem_size()),
        ));
        let metrics = ToolWindowButtonMetrics::new(settings);
        let (menu_anchor, menu_attach) = self.side.menu_placement();
        let has_panels = docks.iter().any(|dock| dock.read(cx).panels_len() > 0);
        let more_icon = tool_window_icon(IconName::Ellipsis, settings);
        let trigger = MoreToolWindowsTrigger::new(
            metrics,
            more_icon,
            icon_size,
            StripeFills::current(cx),
            cx.theme().colors(),
        )
        .disabled(!has_panels);

        div()
            .debug_selector(|| "tool_window_more_button".into())
            .child(
                PopoverMenu::new("tool-window-more")
                    .anchor(menu_anchor)
                    .attach(menu_attach)
                    .menu(move |window, cx| {
                        let docks = docks.clone();
                        Some(ContextMenu::build(window, cx, move |menu, window, cx| {
                            more_tool_windows_menu(menu, &docks, window, cx)
                        }))
                    })
                    .trigger(trigger),
            )
            .into_any_element()
    }
}

fn more_tool_windows_menu(
    mut menu: ContextMenu,
    docks: &[Entity<Dock>],
    window: &mut Window,
    cx: &mut App,
) -> ContextMenu {
    for dock in docks {
        let dock_state = dock.read(cx);
        let dock_open = dock_state.is_open();
        let active_index = dock_state.active_panel_index();
        let dock_focus_handle = dock_state.focus_handle(cx);
        let close_action = dock_state.toggle_action();
        let entries = dock_state
            .panel_handles()
            .enumerate()
            .map(|(index, panel)| {
                let label: SharedString = tool_window_title(
                    panel
                        .icon_tooltip(window, cx)
                        .unwrap_or_else(|| panel.persistent_name()),
                )
                .into();
                let panel_visible = dock_open && active_index == Some(index);
                let action = if panel_visible {
                    close_action.boxed_clone()
                } else {
                    panel.toggle_action(window, cx)
                };
                (label, panel_visible, action)
            })
            .collect::<Vec<_>>();
        for (label, panel_visible, action) in entries {
            let dock_focus_handle = dock_focus_handle.clone();
            menu = menu.toggleable_entry(
                label,
                panel_visible,
                IconPosition::Start,
                None,
                move |window, cx| {
                    window.focus(&dock_focus_handle, cx);
                    window.dispatch_action(action.boxed_clone(), cx);
                },
            );
        }
    }
    menu
}

impl Render for ToolWindowBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = WorkspaceSettings::get_global(cx).tool_window_bars;
        let island_metrics = IslandMetrics::current(cx);
        let content_opacity = ui::frame_content_opacity(window.is_window_active());
        let side = self.side;

        let top_buttons = Self::dock_buttons(self.top_dock(), window, cx)
            .into_iter()
            .map(|button| self.render_button(button, &settings, window, cx))
            .collect::<Vec<_>>();
        let bottom_buttons = self
            .bottom_group_dock()
            .map(|dock| Self::dock_buttons(dock, window, cx))
            .unwrap_or_default()
            .into_iter()
            .rev()
            .map(|button| self.render_button(button, &settings, window, cx))
            .collect::<Vec<_>>();
        let more_button = (side == ToolWindowBarSide::Left)
            .then(|| self.render_more_button(&settings, window, cx));
        if top_buttons.is_empty() && bottom_buttons.is_empty() && more_button.is_none() {
            return gpui::Empty.into_any_element();
        }
        let metrics = ToolWindowButtonMetrics::new(&settings);
        let separator_color = stripe_separator_color(cx.theme().appearance().is_light());

        let bar = v_flex()
            .id(("tool-window-bar", side as usize))
            .debug_selector(move || format!("tool_window_bar_{}", side.key()))
            .role(Role::Toolbar)
            .aria_label(match side {
                ToolWindowBarSide::Left => "Left tool window bar",
                ToolWindowBarSide::Right => "Right tool window bar",
            })
            .relative()
            .flex_none()
            .h_full()
            .w(metrics.box_width)
            .child(ui::frame_glass_layer(
                cx.theme().colors().editor_background,
                island_metrics.corner_radius,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .w_full()
                    .gap(BUTTON_GAP)
                    .items_center()
                    .opacity(content_opacity)
                    .children(top_buttons)
                    .when_some(more_button, |this, more_button| {
                        this.child(
                            div()
                                .debug_selector(|| "tool_window_bar_separator".into())
                                .w(metrics.box_width)
                                .h(SEPARATOR_HEIGHT)
                                .pl(metrics.fill_insets.left)
                                .pr(metrics.fill_insets.right)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    div()
                                        .debug_selector(|| "tool_window_bar_separator_line".into())
                                        .w(SEPARATOR_LINE_WIDTH)
                                        .h(px(1.))
                                        .bg(separator_color),
                                ),
                        )
                        .child(more_button)
                    })
                    .child(
                        div()
                            .debug_selector(move || {
                                format!("tool_window_bar_empty_area_{}", side.key())
                            })
                            .flex_1()
                            .w_full()
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    window.prevent_default();
                                    this.deploy_bar_context_menu(event.position, window, cx);
                                }),
                            ),
                    )
                    .children(bottom_buttons),
            )
            .child(ui::island_edge(island_metrics.corner_radius, cx))
            .children(self.context_menu.as_ref().map(|(menu, position, _)| {
                deferred(
                    anchored()
                        .position(*position)
                        .snap_to_window_with_margin(px(8.))
                        .child(menu.clone()),
                )
                .with_priority(1)
            }));
        div()
            .flex_none()
            .h_full()
            .px(island_metrics.half_column_gap())
            .py(island_metrics.half_gap())
            .child(bar)
            .into_any_element()
    }
}

fn tool_window_icon(icon: IconName, settings: &ToolWindowBarsSettings) -> IconName {
    let compact = settings.uses_compact_icons();
    match (icon, compact) {
        (IconName::FileTree, false) => IconName::ToolWindowProject,
        (IconName::FileTree, true) => IconName::ToolWindowProjectCompact,
        (IconName::GitBranch, false) => IconName::ToolWindowVcs,
        (IconName::GitBranch, true) => IconName::ToolWindowVcsCompact,
        (IconName::TerminalAlt, false) => IconName::ToolWindowTerminal,
        (IconName::TerminalAlt, true) => IconName::ToolWindowTerminalCompact,
        (IconName::MagnifyingGlass, false) => IconName::ToolWindowSearch,
        (IconName::MagnifyingGlass, true) => IconName::ToolWindowSearchCompact,
        (IconName::Warning, false) => IconName::ToolWindowProblems,
        (IconName::Warning, true) => IconName::ToolWindowProblemsCompact,
        (IconName::BoltOutlined, false) => IconName::ToolWindowServices,
        (IconName::BoltOutlined, true) => IconName::ToolWindowServicesCompact,
        (IconName::Ellipsis, false) => IconName::ToolWindowMore,
        (IconName::Ellipsis, true) => IconName::ToolWindowMoreCompact,
        _ => icon,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_state_follows_panel_visibility_and_focus() {
        assert_eq!(
            ToolWindowButtonState::new(false, false),
            ToolWindowButtonState::Closed
        );
        assert_eq!(
            ToolWindowButtonState::new(false, true),
            ToolWindowButtonState::Closed,
            "a hidden panel cannot be shown as focused"
        );
        assert_eq!(
            ToolWindowButtonState::new(true, false),
            ToolWindowButtonState::Open
        );
        assert_eq!(
            ToolWindowButtonState::new(true, true),
            ToolWindowButtonState::Focused
        );
    }

    #[test]
    fn button_colors_distinguish_closed_open_and_focused() {
        for colors in [ThemeColors::dark(), ThemeColors::light()] {
            let closed = tool_window_button_colors(ToolWindowButtonState::Closed, None, &colors);
            let open = tool_window_button_colors(ToolWindowButtonState::Open, None, &colors);
            let focused = tool_window_button_colors(ToolWindowButtonState::Focused, None, &colors);

            assert_eq!(closed.background, None);
            assert_eq!(closed.icon, colors.icon);
            assert_eq!(open.background, Some(colors.ghost_element_active));
            assert_eq!(open.icon, colors.icon);
            assert_eq!(focused.background, Some(colors.text_accent));
            assert_eq!(focused.icon, contrasting_foreground(colors.text_accent));
        }
    }

    #[test]
    fn contrasting_foreground_picks_readable_icon_color() {
        assert_eq!(contrasting_foreground(gpui::black()), gpui::white());
        assert_eq!(contrasting_foreground(gpui::white()), gpui::black());
        assert_eq!(
            contrasting_foreground(gpui::hsla(0.6, 0.8, 0.45, 1.0)),
            gpui::white(),
            "a saturated mid blue accent takes a white icon"
        );
        assert_eq!(
            contrasting_foreground(gpui::hsla(0.15, 0.9, 0.7, 1.0)),
            gpui::black(),
            "a light yellow accent takes a black icon"
        );
    }

    fn bars_settings(icon_size: f32) -> ToolWindowBarsSettings {
        ToolWindowBarsSettings {
            icon_size: px(icon_size),
            show_names: false,
        }
    }

    #[test]
    fn tool_window_icon_maps_zed_icons_to_standard_artwork_at_default_size() {
        let settings = bars_settings(20.);
        for (zed_icon, expected) in [
            (IconName::FileTree, IconName::ToolWindowProject),
            (IconName::GitBranch, IconName::ToolWindowVcs),
            (IconName::TerminalAlt, IconName::ToolWindowTerminal),
            (IconName::MagnifyingGlass, IconName::ToolWindowSearch),
            (IconName::Warning, IconName::ToolWindowProblems),
            (IconName::BoltOutlined, IconName::ToolWindowServices),
            (IconName::Ellipsis, IconName::ToolWindowMore),
        ] {
            assert_eq!(
                tool_window_icon(zed_icon, &settings),
                expected,
                "{zed_icon:?} at 20px maps to its standard artwork"
            );
        }
    }

    #[test]
    fn tool_window_icon_uses_compact_artwork_in_compact_density() {
        let settings = bars_settings(16.);
        for (zed_icon, expected) in [
            (IconName::FileTree, IconName::ToolWindowProjectCompact),
            (IconName::GitBranch, IconName::ToolWindowVcsCompact),
            (IconName::TerminalAlt, IconName::ToolWindowTerminalCompact),
            (IconName::MagnifyingGlass, IconName::ToolWindowSearchCompact),
            (IconName::Warning, IconName::ToolWindowProblemsCompact),
            (IconName::BoltOutlined, IconName::ToolWindowServicesCompact),
            (IconName::Ellipsis, IconName::ToolWindowMoreCompact),
        ] {
            assert_eq!(
                tool_window_icon(zed_icon, &settings),
                expected,
                "{zed_icon:?} at 16px maps to its compact artwork"
            );
        }
    }

    #[test]
    fn tool_window_icon_keeps_icons_outside_the_mapping() {
        for icon_size in [16., 20.] {
            assert_eq!(
                tool_window_icon(IconName::Plus, &bars_settings(icon_size)),
                IconName::Plus,
                "an unmapped icon at {icon_size}px stays unchanged"
            );
        }
    }

    #[test]
    fn tool_window_button_metrics_fill_a_square_box_at_the_default_size() {
        let settings = bars_settings(20.);
        let metrics = ToolWindowButtonMetrics::new(&settings);
        assert_eq!(metrics.box_width, px(38.));
        assert_eq!(metrics.box_height, px(38.));
        assert_eq!(metrics.fill_width, px(30.));
        assert_eq!(metrics.fill_height, px(30.));
        assert_eq!(metrics.fill_insets, Edges::all(px(4.)));
        assert_eq!(metrics.radius, px(6.));
        assert_eq!(
            metrics.box_width,
            settings.bar_width(),
            "the button is as wide as the bar"
        );
    }

    #[test]
    fn tool_window_button_metrics_use_the_compact_geometry_below_the_size_limit() {
        let settings = bars_settings(16.);
        let metrics = ToolWindowButtonMetrics::new(&settings);
        assert_eq!(metrics.box_width, px(32.));
        assert_eq!(metrics.box_height, px(32.));
        assert_eq!(metrics.fill_width, px(24.));
        assert_eq!(metrics.fill_height, px(24.));
        assert_eq!(metrics.fill_insets, Edges::all(px(4.)));
        assert_eq!(metrics.radius, px(4.));
        assert_eq!(metrics.box_width, settings.bar_width());
    }

    fn names_settings(icon_size: f32) -> ToolWindowBarsSettings {
        ToolWindowBarsSettings {
            show_names: true,
            ..bars_settings(icon_size)
        }
    }

    #[test]
    fn tool_window_button_metrics_with_names_add_the_label_under_the_icon() {
        let default = ToolWindowButtonMetrics::new(&names_settings(20.));
        assert_eq!(default.box_width, px(60.));
        assert_eq!(
            default.box_height,
            px(54.),
            "the 38 px box plus a 3 px gap and a 13 px label"
        );
        assert_eq!(default.fill_width, px(52.));
        assert_eq!(default.fill_height, px(46.));
        assert_eq!(default.fill_insets, Edges::all(px(4.)));
        assert_eq!(default.radius, px(6.));

        let compact = ToolWindowButtonMetrics::new(&names_settings(16.));
        assert_eq!(compact.box_width, px(60.));
        assert_eq!(compact.box_height, px(48.));
        assert_eq!(compact.fill_width, px(52.));
        assert_eq!(compact.fill_height, px(40.));
        assert_eq!(compact.fill_insets, Edges::all(px(4.)));
        assert_eq!(compact.radius, px(4.));
    }

    #[test]
    fn more_tool_windows_tooltip_uses_the_intellij_sentence_case_title() {
        assert_eq!(MORE_TOOL_WINDOWS_TOOLTIP, "More tool windows");
    }

    #[test]
    fn stripe_label_splits_the_title_at_its_first_space_like_intellij() {
        assert_eq!(stripe_label_lines("Project"), vec!["Project"]);
        assert_eq!(
            stripe_label_lines("Project Diagnostics"),
            vec!["Project", "Diagnostics"]
        );
        assert_eq!(
            stripe_label_lines("Language Services"),
            vec!["Language", "Services"]
        );
        assert_eq!(
            stripe_label_lines("Find in Files"),
            vec!["Find", "in Files"],
            "only the first space splits, so the label has at most two lines"
        );
        assert_eq!(
            stripe_label_lines(" Terminal "),
            vec!["Terminal"],
            "the title is trimmed before it is split"
        );
    }

    #[test]
    fn tool_window_button_metrics_grow_by_one_label_height_per_extra_line() {
        for icon_size in [20., 16.] {
            let one_line = ToolWindowButtonMetrics::new(&names_settings(icon_size));
            assert_eq!(
                one_line.with_label_lines(1),
                one_line,
                "a one-line title keeps the named box at {icon_size} px"
            );
            let two_lines = one_line.with_label_lines(2);
            assert_eq!(two_lines.box_height, one_line.box_height + px(13.));
            assert_eq!(two_lines.fill_height, one_line.fill_height + px(13.));
            assert_eq!(two_lines.box_width, one_line.box_width);
            assert_eq!(two_lines.fill_width, one_line.fill_width);
            assert_eq!(two_lines.fill_insets, one_line.fill_insets);
        }
        let default = ToolWindowButtonMetrics::new(&names_settings(20.));
        assert_eq!(
            default.with_label_lines(2).box_height,
            px(67.),
            "the 38 px box plus a 3 px gap and two 13 px label lines"
        );
    }

    #[test]
    fn stripe_separator_uses_the_intellij_stripe_border_color() {
        assert_eq!(
            stripe_separator_color(false),
            gpui::hsla(0., 0., 1., 33. / 255.),
            "Islands Dark draws the separator in transparent-white-30"
        );
        assert_eq!(
            stripe_separator_color(true),
            gpui::hsla(0., 0., 0., 32. / 255.),
            "Islands Light draws the separator in transparent-black-30"
        );
    }
}

#[cfg(test)]
#[path = "tool_window_bar_tests.rs"]
mod tool_window_bar_tests;
