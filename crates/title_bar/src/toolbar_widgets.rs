use std::rc::Rc;

use gpui::{Action, AnyView, ClickEvent, CursorStyle, KeyDownEvent, MouseButton, Role, Toggled};
use ui::{ChromeRegion, CommonAnimationExt, KeyBinding, Tooltip, prelude::*};

pub(crate) const TOOLBAR_WIDGET_ICON_DEBUG_SELECTOR: &str = "title_bar_widget_icon";
pub(crate) const TOOLBAR_WIDGET_CHEVRON_DEBUG_SELECTOR: &str = "title_bar_widget_chevron";
pub(crate) const TOOLBAR_WIDGET_ICON_SIDE: Pixels = px(16.);
const TOOLBAR_WIDGET_ARROW_SIDE: Pixels = px(14.);
const TOOLBAR_WIDGET_CHEVRON_SIDE: Pixels = px(14.);
const TOOLBAR_WIDGET_COUNT_GAP: Pixels = px(2.);
// The focus ring is a permanent `border_2` that is transparent until focused, so the padding
// shrinks by its width to keep the 8 px and 6 px insets.
const TOOLBAR_WIDGET_FOCUS_RING_WIDTH: Pixels = px(2.);
const TOOLBAR_WIDGET_PADDING_LEFT: Pixels = px(8.);
const TOOLBAR_WIDGET_PADDING_RIGHT: Pixels = px(6.);
const TOOLBAR_WIDGET_ICON_TEXT_GAP: Pixels = px(6.);
const TOOLBAR_WIDGET_CHEVRON_GAP: Pixels = px(6.);
pub const SEARCH_FIELD_DEBUG_SELECTOR: &str = "title_bar_search_field";
const TOOLBAR_SEARCH_FIELD_WIDTH: Pixels = px(260.);
const TOOLBAR_SEARCH_FIELD_PADDING: Pixels = px(8.);
const TOOLBAR_SEARCH_FIELD_BORDER_WIDTH: Pixels = px(1.);
pub(crate) const TOOLBAR_CONTROL_GROUP: &str = "title_bar_control";

fn toolbar_control_layer(border_width: Pixels, toggled: bool, cx: &App) -> impl IntoElement {
    div()
        .absolute()
        .top(-border_width)
        .left(-border_width)
        .right(-border_width)
        .bottom(-border_width)
        .child(ui::frame_control_layer(
            SharedString::new_static(TOOLBAR_CONTROL_GROUP),
            toggled,
            cx,
        ))
}

/// A widget has no surface of its own: only the mouse or its open popup fill it.
fn flat_control_fill(toggled: bool, cx: &App) -> impl IntoElement {
    let fills = ui::window_fills(cx);
    div()
        .id(TOOLBAR_CONTROL_GROUP)
        .absolute()
        .top(-TOOLBAR_WIDGET_FOCUS_RING_WIDTH)
        .left(-TOOLBAR_WIDGET_FOCUS_RING_WIDTH)
        .right(-TOOLBAR_WIDGET_FOCUS_RING_WIDTH)
        .bottom(-TOOLBAR_WIDGET_FOCUS_RING_WIDTH)
        .rounded(ui::GLASS_RADIUS_MEDIUM)
        .when(toggled, |this| this.bg(fills.hover))
        .group_hover(TOOLBAR_CONTROL_GROUP, move |style| style.bg(fills.hover))
        .group_active(TOOLBAR_CONTROL_GROUP, move |style| style.bg(fills.open))
}

pub(crate) fn toolbar_widget_icon_color() -> Color {
    Color::Muted
}

#[derive(IntoElement)]
pub(crate) struct ToolbarWidget {
    id: ElementId,
    icon: Option<Icon>,
    label: SharedString,
    upstream: Option<UpstreamTracking>,
    loading: bool,
    toggled: bool,
    tab_index: Option<isize>,
    cursor_style: CursorStyle,
    tooltip: Option<Box<dyn Fn(&mut Window, &mut App) -> AnyView>>,
    on_click: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
}

impl ToolbarWidget {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        icon: Icon,
        label: impl Into<SharedString>,
    ) -> Self {
        Self {
            icon: Some(icon),
            ..Self::text(id, label)
        }
    }

    /// A widget with only its text and the chevron, like IntelliJ's VCS widget for a project
    /// without version control.
    pub(crate) fn text(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon: None,
            label: label.into(),
            upstream: None,
            loading: false,
            toggled: false,
            tab_index: None,
            cursor_style: CursorStyle::PointingHand,
            tooltip: None,
            on_click: None,
        }
    }

    pub(crate) fn upstream(mut self, upstream: Option<UpstreamTracking>) -> Self {
        self.upstream = upstream;
        self
    }

    pub(crate) fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    pub(crate) fn tab_index(mut self, tab_index: isize) -> Self {
        self.tab_index = Some(tab_index);
        self
    }

    pub(crate) fn tooltip(
        mut self,
        tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        self.tooltip = Some(Box::new(tooltip));
        self
    }
}

impl Clickable for ToolbarWidget {
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    fn cursor_style(mut self, cursor_style: CursorStyle) -> Self {
        self.cursor_style = cursor_style;
        self
    }
}

impl Toggleable for ToolbarWidget {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.toggled = selected;
        self
    }
}

impl RenderOnce for ToolbarWidget {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let toggled = self.toggled;
        let focus_color = cx.theme().colors().border_focused;
        let rem_size = window.rem_size();
        // The sizes are logical pixels like IntelliJ's, scaled only by `title_bar.icon_size`,
        // never by `ui_font_size`.
        let icon_scale = ui::chrome_icon_scale(ChromeRegion::TitleBar, cx).unwrap_or(1.);
        let icon_size = ui::exact_icon_size(TOOLBAR_WIDGET_ICON_SIDE * icon_scale, rem_size);
        let arrow_size = ui::exact_icon_size(TOOLBAR_WIDGET_ARROW_SIDE * icon_scale, rem_size);
        let chevron_size =
            ui::exact_icon_size(TOOLBAR_WIDGET_CHEVRON_SIDE * icon_scale, rem_size);
        let leading_icon = if self.loading {
            Some(
                Icon::new(IconName::LoadCircle)
                    .size(icon_size)
                    .color(Color::Muted)
                    .with_keyed_rotate_animation((self.id.clone(), "loading"), 2)
                    .into_any_element(),
            )
        } else {
            self.icon
                .map(|icon| icon.size(icon_size).into_any_element())
        };
        let leading_icon = leading_icon.map(|icon| {
            div()
                .debug_selector(|| TOOLBAR_WIDGET_ICON_DEBUG_SELECTOR.into())
                .flex_none()
                .child(icon)
                .into_any_element()
        });
        let debug_label = self.label.clone();

        h_flex()
            .id(self.id)
            .debug_selector(move || format!("TOOLBAR_WIDGET-{debug_label}"))
            .role(Role::Button)
            .aria_label(self.label.clone())
            .aria_toggled(if toggled {
                Toggled::True
            } else {
                Toggled::False
            })
            .when_some(self.tab_index, |this, tab_index| this.tab_index(tab_index))
            .font_ui(cx)
            .relative()
            .group(TOOLBAR_CONTROL_GROUP)
            .h(ui::utils::title_bar_widget_height(cx))
            .border_2()
            .border_color(gpui::transparent_black())
            .pl(TOOLBAR_WIDGET_PADDING_LEFT - TOOLBAR_WIDGET_FOCUS_RING_WIDTH)
            .pr(TOOLBAR_WIDGET_PADDING_RIGHT - TOOLBAR_WIDGET_FOCUS_RING_WIDTH)
            .gap(TOOLBAR_WIDGET_ICON_TEXT_GAP)
            .rounded(ui::GLASS_RADIUS_MEDIUM)
            .cursor(self.cursor_style)
            .focus_visible(move |style| style.border_color(focus_color))
            .child(flat_control_fill(toggled, cx))
            .when_some(self.on_click, |this, on_click| {
                let open_on_down_key = on_click.clone();
                this.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(move |event, window, cx| {
                        cx.stop_propagation();
                        on_click(event, window, cx)
                    })
                    // GPUI already turns Enter and Space into a click; IntelliJ also opens the
                    // popup on Down (`ToolbarComboButtonUI.installKeyboardActions`).
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "down" && !event.keystroke.modifiers.modified() {
                            cx.stop_propagation();
                            open_on_down_key(&ClickEvent::default(), window, cx)
                        }
                    })
            })
            .when_some(self.tooltip.filter(|_| !toggled), |this, tooltip| {
                this.tooltip(move |window, cx| tooltip(window, cx))
            })
            .when_some(leading_icon, |this, leading| this.child(leading))
            .when(!self.label.is_empty(), |this| {
                this.child(
                    h_flex()
                        .min_w_0()
                        .gap(TOOLBAR_WIDGET_CHEVRON_GAP)
                        .child(Label::new(self.label).color(Color::Muted).truncate())
                        .when_some(self.upstream, |this, upstream| {
                            this.child(upstream_tracking_counts(upstream, arrow_size))
                        })
                        .child(
                            div()
                                .debug_selector(|| TOOLBAR_WIDGET_CHEVRON_DEBUG_SELECTOR.into())
                                .flex_none()
                                .child(
                                    Icon::new(IconName::ChevronDown)
                                        .size(chevron_size)
                                        .color(Color::Placeholder),
                                ),
                        ),
                )
            })
    }
}

/// A field-shaped button that opens Search Everywhere, like the main toolbar search field of
/// `SearchEverywhereRiderMainToolbarAction`: the magnifier, the muted text and the shortcut.
#[derive(IntoElement)]
pub(crate) struct ToolbarSearchField {
    id: ElementId,
    placeholder: SharedString,
    action: Box<dyn Action>,
}

impl ToolbarSearchField {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        placeholder: impl Into<SharedString>,
        action: Box<dyn Action>,
    ) -> Self {
        Self {
            id: id.into(),
            placeholder: placeholder.into(),
            action,
        }
    }
}

impl RenderOnce for ToolbarSearchField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus_color = cx.theme().colors().border_focused;
        let icon_scale = ui::chrome_icon_scale(ChromeRegion::TitleBar, cx).unwrap_or(1.);
        let icon_size =
            ui::exact_icon_size(TOOLBAR_WIDGET_ICON_SIDE * icon_scale, window.rem_size());
        let tooltip = Tooltip::for_action_title(self.placeholder.clone(), self.action.as_ref());
        let shortcut = KeyBinding::for_action(self.action.as_ref(), cx);
        let action = self.action;

        h_flex()
            .id(self.id)
            .debug_selector(|| SEARCH_FIELD_DEBUG_SELECTOR.into())
            .role(Role::Button)
            .aria_label(self.placeholder.clone())
            .tab_index(0)
            .font_ui(cx)
            .flex_1()
            .min_w_0()
            .relative()
            .group(TOOLBAR_CONTROL_GROUP)
            .max_w(TOOLBAR_SEARCH_FIELD_WIDTH * icon_scale)
            .h(ui::utils::title_bar_widget_height(cx))
            .px(TOOLBAR_SEARCH_FIELD_PADDING)
            .gap(TOOLBAR_WIDGET_ICON_TEXT_GAP)
            .rounded(ui::GLASS_RADIUS_MEDIUM)
            .border_1()
            .border_color(gpui::transparent_black())
            .cursor(CursorStyle::IBeam)
            .focus_visible(move |style| style.border_color(focus_color))
            .child(toolbar_control_layer(
                TOOLBAR_SEARCH_FIELD_BORDER_WIDTH,
                false,
                cx,
            ))
            // Keep the keyboard focus where it is, so Search Everywhere opens for the focused
            // editor just like Double Shift does.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                window.dispatch_action(action.boxed_clone(), cx)
            })
            .tooltip(tooltip)
            .child(
                div().flex_none().child(
                    Icon::new(IconName::MagnifyingGlass)
                        .size(icon_size)
                        .color(toolbar_widget_icon_color()),
                ),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(self.placeholder)
                        .color(Color::Placeholder)
                        .truncate(),
                ),
            )
            .child(div().flex_none().child(shortcut.color(Color::Placeholder)))
    }
}

/// An arrow and a count for every direction that has commits, incoming first.
fn upstream_tracking_counts(upstream: UpstreamTracking, arrow_size: IconSize) -> impl IntoElement {
    let direction = |icon: IconName,
                     count: u32,
                     selector: &'static str,
                     arrow_selector: &'static str| {
        (count > 0).then(|| {
            h_flex()
                .debug_selector(|| selector.into())
                .gap(TOOLBAR_WIDGET_COUNT_GAP)
                .child(
                    div()
                        .debug_selector(|| arrow_selector.into())
                        .child(Icon::new(icon).size(arrow_size).color(Color::Placeholder)),
                )
                .child(
                    Label::new(count.to_string())
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
        })
    };
    h_flex()
        .flex_none()
        .gap(TOOLBAR_WIDGET_CHEVRON_GAP)
        .children(direction(
            IconName::IncomingCommits,
            upstream.incoming,
            "title_bar_incoming_commits",
            "title_bar_incoming_arrow",
        ))
        .children(direction(
            IconName::OutgoingCommits,
            upstream.outgoing,
            "title_bar_outgoing_commits",
            "title_bar_outgoing_arrow",
        ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UpstreamTracking {
    pub(crate) incoming: u32,
    pub(crate) outgoing: u32,
}

/// The counts shown for a branch that is behind or ahead of its upstream.
pub(crate) fn upstream_tracking(ahead: u32, behind: u32) -> Option<UpstreamTracking> {
    (ahead > 0 || behind > 0).then_some(UpstreamTracking {
        incoming: behind,
        outgoing: ahead,
    })
}

#[cfg(test)]
mod coverage_tests;

#[cfg(test)]
mod toolbar_widgets_deep_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};
    use settings::SettingsStore;
    use std::{cell::Cell, time::Duration};

    struct LoadingWidgetView {
        renders: Rc<Cell<usize>>,
    }

    impl Render for LoadingWidgetView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            ToolbarWidget::text("loading_test_widget", "main").loading(true)
        }
    }

    fn init_test(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
    }

    #[gpui::test]
    async fn test_loading_widget_redraws_at_most_thirty_times_a_second(cx: &mut TestAppContext) {
        init_test(cx);
        let renders = Rc::new(Cell::new(0));
        let (_view, cx) = cx.add_window_view({
            let renders = renders.clone();
            move |_window, _cx| LoadingWidgetView { renders }
        });
        cx.run_until_parked();
        let initial_renders = renders.get();

        assert_eq!(
            cx.update(|window, cx| window.simulate_next_frame(cx)),
            0,
            "the spinner asks for no redraw on every frame"
        );
        for _ in 0..100 {
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
        }
        let redraws = renders.get() - initial_renders;
        assert!(
            (1..=30).contains(&redraws),
            "the spinner turns at 30 frames a second at most, got {redraws} redraws in a second"
        );
    }

    #[test]
    fn test_upstream_tracking_is_hidden_when_in_sync() {
        assert_eq!(upstream_tracking(0, 0), None);
    }

    #[test]
    fn test_upstream_tracking_counts_each_direction() {
        for (ahead, behind) in [(0, 2), (3, 0), (3, 2), (u32::MAX, 1)] {
            assert_eq!(
                upstream_tracking(ahead, behind),
                Some(UpstreamTracking {
                    incoming: behind,
                    outgoing: ahead
                })
            );
        }
    }

    struct UpstreamWidgetView {
        upstream: Option<UpstreamTracking>,
    }

    impl Render for UpstreamWidgetView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            ToolbarWidget::new(
                "upstream_test_widget",
                Icon::new(IconName::GitBranch).color(Color::Muted),
                "main",
            )
            .upstream(self.upstream)
        }
    }

    #[gpui::test]
    async fn test_branch_widget_draws_the_incoming_then_outgoing_arrows(cx: &mut TestAppContext) {
        init_test(cx);
        let (_view, cx) = cx.add_window_view(|_window, _cx| UpstreamWidgetView {
            upstream: Some(UpstreamTracking {
                incoming: 2,
                outgoing: 1,
            }),
        });
        cx.run_until_parked();

        let incoming = cx
            .debug_bounds("title_bar_incoming_commits")
            .expect("an incoming branch draws the blue arrow");
        let outgoing = cx
            .debug_bounds("title_bar_outgoing_commits")
            .expect("an outgoing branch draws the green arrow");
        assert!(
            incoming.right() <= outgoing.left(),
            "the incoming arrow is drawn first, like the RowIcon of the IntelliJ widget: {incoming:?}, {outgoing:?}"
        );
        assert_eq!(
            incoming.size.height, outgoing.size.height,
            "both directions are drawn alike"
        );
    }

    #[gpui::test]
    async fn test_branch_widget_draws_only_the_nonzero_direction(cx: &mut TestAppContext) {
        init_test(cx);
        let (_view, cx) = cx.add_window_view(|_window, _cx| UpstreamWidgetView {
            upstream: Some(UpstreamTracking {
                incoming: 0,
                outgoing: 1,
            }),
        });
        cx.run_until_parked();

        assert_eq!(cx.debug_bounds("title_bar_incoming_commits"), None);
        assert!(cx.debug_bounds("title_bar_outgoing_commits").is_some());
    }

    struct KeyboardWidgetView {
        clicks: Rc<Cell<usize>>,
    }

    impl Render for KeyboardWidgetView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let clicks = self.clicks.clone();
            ToolbarWidget::new(
                "keyboard_test_widget",
                Icon::new(IconName::GitBranch),
                "main",
            )
            .tab_index(0)
            .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
        }
    }

    #[gpui::test]
    async fn test_focused_widget_opens_on_down_and_draws_a_focus_ring(cx: &mut TestAppContext) {
        init_test(cx);
        let clicks = Rc::new(Cell::new(0));
        let (_view, cx) = cx.add_window_view({
            let clicks = clicks.clone();
            move |_window, _cx| KeyboardWidgetView { clicks }
        });
        cx.run_until_parked();
        let focus_color = cx.update(|_, cx| cx.theme().colors().border_focused);
        let has_focus_ring = |cx: &mut VisualTestContext| {
            cx.update(|window, _| window.painted_quads())
                .iter()
                .any(|quad| quad.border_color == focus_color)
        };

        cx.update(|window, cx| window.focus_next(cx));
        cx.run_until_parked();
        assert!(
            !has_focus_ring(cx),
            "a widget focused without the keyboard draws no ring"
        );

        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        assert_eq!(
            clicks.get(),
            1,
            "Down opens the widget popup, like ToolbarComboButtonUI"
        );
        assert!(
            has_focus_ring(cx),
            "keyboard focus draws IntelliJ's focus ring around the control"
        );

        cx.simulate_keystrokes("shift-down");
        assert_eq!(
            clicks.get(),
            1,
            "a modified Down is left to the key bindings"
        );
    }

    #[gpui::test]
    async fn test_branch_widget_draws_no_arrows_in_sync(cx: &mut TestAppContext) {
        init_test(cx);
        let (_view, cx) = cx.add_window_view(|_window, _cx| UpstreamWidgetView { upstream: None });
        cx.run_until_parked();

        assert_eq!(cx.debug_bounds("title_bar_incoming_commits"), None);
        assert_eq!(cx.debug_bounds("title_bar_outgoing_commits"), None);
    }
}
