use std::rc::Rc;

use gpui::{AnyView, ClickEvent, CursorStyle, KeyDownEvent};
use ui::{ButtonLike, ChromeRegion, Spinner, prelude::*};

pub(crate) const TOOLBAR_WIDGET_ICON_DEBUG_SELECTOR: &str = "title_bar_widget_icon";
pub(crate) const TOOLBAR_WIDGET_CHEVRON_DEBUG_SELECTOR: &str = "title_bar_widget_chevron";
pub(crate) const TOOLBAR_WIDGET_ICON_SIDE: Pixels = px(16.);
const TOOLBAR_WIDGET_ARROW_SIDE: Pixels = px(12.);
const TOOLBAR_WIDGET_CHEVRON_SIDE: Pixels = px(16.);
const TOOLBAR_WIDGET_SPINNER_SIDE: Pixels = px(14.);
const TOOLBAR_WIDGET_COUNT_GAP: Pixels = px(2.);
// The focus ring is a permanent `border_2` that is transparent until focused, so the padding
// shrinks by its width to keep the 8 px and 6 px insets.
const TOOLBAR_WIDGET_PADDING_LEFT: Pixels = px(8.);
const TOOLBAR_WIDGET_PADDING_RIGHT: Pixels = px(8.);
const TOOLBAR_WIDGET_ICON_TEXT_GAP: Pixels = px(6.);
const TOOLBAR_WIDGET_CHEVRON_GAP: Pixels = px(6.);
pub(crate) const TOOLBAR_CONTROL_GROUP: &str = "title_bar_control";

fn toolbar_widget_fill(toggled: bool, id: &ElementId, cx: &App) -> impl IntoElement {
    let fills = ui::window_fills(cx);
    div()
        .id((id.clone(), "toolbar-widget-fill"))
        .absolute()
        .inset_0()
        .rounded(ui::GLASS_RADIUS_MEDIUM)
        .when(toggled, |this| this.bg(fills.hover))
        .group_hover(TOOLBAR_CONTROL_GROUP, move |style| style.bg(fills.hover))
        .group_active(TOOLBAR_CONTROL_GROUP, move |style| style.bg(fills.open))
}

fn toolbar_widget_icon(
    icon: Option<Icon>,
    loading: bool,
    id: &ElementId,
    icon_scale: f32,
    rem_size: Pixels,
) -> Option<AnyElement> {
    let icon_side = TOOLBAR_WIDGET_ICON_SIDE * icon_scale;
    let icon = if loading {
        Spinner::new((id.clone(), "loading"))
            .size(ui::exact_icon_size(
                TOOLBAR_WIDGET_SPINNER_SIDE * icon_scale,
                rem_size,
            ))
            .color(Color::Muted)
            .into_any_element()
    } else {
        icon?
            .size(ui::exact_icon_size(icon_side, rem_size))
            .into_any_element()
    };
    Some(
        div()
            .debug_selector(|| TOOLBAR_WIDGET_ICON_DEBUG_SELECTOR.into())
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .w(icon_side)
            .h(icon_side)
            .child(icon)
            .into_any_element(),
    )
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
        let rem_size = window.rem_size();
        // The sizes are logical pixels like IntelliJ's, scaled only by `title_bar.icon_size`,
        // never by `ui_font_size`.
        let icon_scale = ui::chrome_icon_scale(ChromeRegion::TitleBar, cx).unwrap_or(1.);
        let arrow_size = ui::exact_icon_size(TOOLBAR_WIDGET_ARROW_SIDE * icon_scale, rem_size);
        let chevron_size = ui::exact_icon_size(TOOLBAR_WIDGET_CHEVRON_SIDE * icon_scale, rem_size);
        let id = self.id;
        let leading_icon = toolbar_widget_icon(self.icon, self.loading, &id, icon_scale, rem_size);
        let debug_label = self.label.clone();
        let open_on_down_key = self.on_click.clone();
        let label = self.label;
        let upstream = self.upstream;
        let tooltip = self.tooltip;
        let on_click = self.on_click;
        let tab_index = self.tab_index;

        let button = ButtonLike::new(id.clone())
            .style(ButtonStyle::Transparent)
            .size(ButtonSize::Medium)
            .hug_content()
            .full_width()
            .height(ui::TITLE_ROW_BUTTON_SIDE.into())
            .aria_label(label.clone())
            .toggle_state(toggled)
            .cursor_style(self.cursor_style)
            .when_some(tab_index, |this, tab_index| this.tab_index(tab_index))
            .when_some(tooltip.filter(|_| !toggled), |this, tooltip| {
                this.tooltip(move |window, cx| tooltip(window, cx))
            })
            .when_some(on_click, |this, on_click| {
                this.on_click(move |event, window, cx| on_click(event, window, cx))
            })
            .child(
                h_flex()
                    .min_w_0()
                    .h_full()
                    .pl(TOOLBAR_WIDGET_PADDING_LEFT)
                    .pr(TOOLBAR_WIDGET_PADDING_RIGHT)
                    .gap(TOOLBAR_WIDGET_ICON_TEXT_GAP)
                    .when_some(leading_icon, |this, leading| this.child(leading))
                    .when(!label.is_empty(), |this| {
                        this.child(
                            h_flex()
                                .min_w_0()
                                .gap(TOOLBAR_WIDGET_CHEVRON_GAP)
                                .child(Label::new(label).color(Color::Muted).truncate())
                                .when_some(upstream, |this, upstream| {
                                    this.child(upstream_tracking_counts(upstream, arrow_size))
                                })
                                .child(
                                    div()
                                        .debug_selector(|| {
                                            TOOLBAR_WIDGET_CHEVRON_DEBUG_SELECTOR.into()
                                        })
                                        .flex_none()
                                        .child(
                                            Icon::new(IconName::ChevronDown)
                                                .size(chevron_size)
                                                .color(Color::Placeholder),
                                        ),
                                ),
                        )
                    }),
            );

        h_flex()
            .id((id.clone(), "toolbar-widget"))
            .debug_selector(move || format!("TOOLBAR_WIDGET-{debug_label}"))
            .relative()
            .group(TOOLBAR_CONTROL_GROUP)
            .min_w_0()
            .when_some(open_on_down_key, |this, on_click| {
                this.on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "down" && !event.keystroke.modifiers.modified() {
                        cx.stop_propagation();
                        on_click(&ClickEvent::default(), window, cx)
                    }
                })
            })
            .child(toolbar_widget_fill(toggled, &id, cx))
            .child(button)
    }
}

/// An arrow and a count for every direction that has commits, incoming first.
fn upstream_tracking_counts(upstream: UpstreamTracking, arrow_size: IconSize) -> impl IntoElement {
    let direction =
        |icon: IconName, count: u32, selector: &'static str, arrow_selector: &'static str| {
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
            cx.update(|window, _| window.painted_shadows())
                .iter()
                .any(|shadow| shadow.inset == 1 && shadow.color == focus_color)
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
