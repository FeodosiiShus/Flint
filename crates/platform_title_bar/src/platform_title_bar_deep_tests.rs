use super::*;
use gpui::{
    AnyElement, Context, Decorations, ElementId, Entity, IntoElement, ParentElement, Render,
    TestAppContext, Tiling, UpdateGlobal as _, VisualTestContext, Window, WindowButton,
    WindowButtonLayout, div, point, px, size,
};
use settings::SettingsStore;
use theme::ActiveTheme as _;
use theme_settings::ThemeSettings;
use ui::{PlatformStyle, utils::platform_title_bar_height};

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
}

fn button_layout() -> WindowButtonLayout {
    WindowButtonLayout {
        left: [Some(WindowButton::Close), None, None],
        right: [None, None, None],
    }
}

fn add_title_bar(cx: &mut TestAppContext) -> (Entity<PlatformTitleBar>, &mut VisualTestContext) {
    cx.add_window_view(|_window, cx| PlatformTitleBar::new("title-bar", cx))
}

#[gpui::test]
async fn new_title_bar_stores_id_and_platform_style(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    bar.read_with(cx, |bar, _| {
        assert_eq!(bar.id, ElementId::from("title-bar"));
        assert_eq!(bar.platform_style, PlatformStyle::platform());
    });
}

#[gpui::test]
async fn new_title_bar_starts_empty_and_stationary(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    bar.read_with(cx, |bar, _| {
        assert!(bar.children.is_empty());
        assert!(!bar.should_move);
    });
}

#[gpui::test]
async fn new_title_bar_has_no_overrides(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    bar.read_with(cx, |bar, _| {
        assert!(bar.button_layout.is_none());
        assert!(bar.multi_workspace.is_none());
        assert!(bar.project_gradient.is_none());
        #[cfg(target_os = "macos")]
        assert!(bar.traffic_light_y.is_none());
    });
}

#[gpui::test]
async fn new_title_bar_creates_system_window_tabs(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let tabs = bar.read_with(cx, |bar, _| bar.system_window_tabs.clone());
    let exists = tabs.read_with(cx, |_, _| true);
    assert!(exists);
}

#[gpui::test]
async fn set_children_replaces_existing_children(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    bar.update_in(cx, |bar, _window, _cx| {
        bar.set_children([div().into_any_element()]);
        assert_eq!(bar.children.len(), 1);
        bar.set_children([div().into_any_element(), div().into_any_element()]);
        assert_eq!(bar.children.len(), 2);
        bar.set_children(std::iter::empty::<AnyElement>());
        assert!(bar.children.is_empty());
    });
}

#[gpui::test]
async fn set_button_layout_stores_and_clears_layout(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let layout = button_layout();
    bar.update_in(cx, |bar, _window, _cx| {
        bar.set_button_layout(Some(layout));
        assert_eq!(bar.button_layout, Some(layout));
        bar.set_button_layout(None);
        assert_eq!(bar.button_layout, None);
    });
}

#[gpui::test]
async fn set_project_gradient_stores_and_clears_color(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let color = gpui::hsla(0.75, 0.6, 0.5, 1.);
    bar.update_in(cx, |bar, _window, _cx| {
        bar.set_project_gradient(Some(color));
        assert_eq!(bar.project_gradient, Some(color));
        bar.set_project_gradient(None);
        assert_eq!(bar.project_gradient, None);
    });
}

#[gpui::test]
async fn sidebar_render_state_defaults_when_no_multi_workspace(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let state = bar.read_with(cx, |bar, cx| bar.sidebar_render_state(cx));
    let _ = state;
    assert!(!state.open);
    assert_eq!(state.side, SidebarRenderState::default().side);
}

#[gpui::test]
async fn title_bar_color_with_islands_uses_the_window_background(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let color = bar.update_in(cx, |bar, window, cx| bar.title_bar_color(window, cx));
    let expected = cx.update(|_, cx| cx.theme().colors().background);
    let _ = expected;
    assert_eq!(color, expected);
}

#[gpui::test]
async fn title_bar_color_without_islands_uses_the_title_bar_background(cx: &mut TestAppContext) {
    init_test(cx);
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings
                    .workspace
                    .islands
                    .get_or_insert_default()
                    .enabled = Some(false);
            });
        });
    });
    let (bar, cx) = add_title_bar(cx);
    let color = bar.update_in(cx, |bar, window, cx| bar.title_bar_color(window, cx));
    let expected = cx.update(|_, cx| cx.theme().colors().title_bar_background);
    let _ = expected;
    assert_eq!(color, expected);
}

#[gpui::test]
async fn effective_button_layout_uses_own_layout_on_linux_client_decorations(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let layout = button_layout();
    let decorations = Decorations::Client { tiling: Tiling::default() };
    bar.update_in(cx, |bar, _window, _cx| {
        bar.platform_style = PlatformStyle::Linux;
        bar.button_layout = Some(layout);
    });
    let actual = bar.update_in(cx, |bar, _window, cx| bar.effective_button_layout(&decorations, cx));
    assert_eq!(actual, Some(layout));
}

#[gpui::test]
async fn effective_button_layout_is_none_on_linux_server_decorations(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    bar.update_in(cx, |bar, _window, _cx| {
        bar.platform_style = PlatformStyle::Linux;
        bar.button_layout = Some(button_layout());
    });
    let actual = bar.update_in(cx, |bar, _window, cx| {
        bar.effective_button_layout(&Decorations::Server, cx)
    });
    assert_eq!(actual, None);
}

#[gpui::test]
async fn effective_button_layout_is_none_on_mac_client_decorations(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let decorations = Decorations::Client { tiling: Tiling::default() };
    bar.update_in(cx, |bar, _window, _cx| {
        bar.platform_style = PlatformStyle::Mac;
        bar.button_layout = Some(button_layout());
    });
    let actual = bar.update_in(cx, |bar, _window, cx| bar.effective_button_layout(&decorations, cx));
    assert_eq!(actual, None);
}

#[gpui::test]
async fn effective_button_layout_falls_back_to_platform_layout_on_linux(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let decorations = Decorations::Client { tiling: Tiling::default() };
    bar.update_in(cx, |bar, _window, _cx| {
        bar.platform_style = PlatformStyle::Linux;
        bar.button_layout = None;
    });
    let (actual, platform_layout) = bar.update_in(cx, |bar, _window, cx| {
        (
            bar.effective_button_layout(&decorations, cx),
            cx.button_layout(),
        )
    });
    assert_eq!(actual, platform_layout);
}

#[gpui::test]
async fn rendered_title_bar_has_debug_bounds_at_the_platform_height(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let bounds = cx
        .debug_bounds(PLATFORM_TITLE_BAR_DEBUG_SELECTOR)
        .expect("platform title bar is rendered");
    let expected_height = bar.update_in(cx, |_, window, cx| platform_title_bar_height(window, cx));
    assert_eq!(bounds.size.height, expected_height);
    assert_eq!(bounds.origin, point(px(0.), px(0.)));
}

#[gpui::test]
async fn rendered_title_bar_spans_the_viewport_width(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let viewport = cx.update(|window, _| window.viewport_size());
    let bounds = cx.debug_bounds(PLATFORM_TITLE_BAR_DEBUG_SELECTOR).unwrap();
    assert_eq!(bounds.size.width, viewport.width);
    let _ = bar;
}

#[gpui::test]
async fn rendered_children_appear_inside_the_title_bar(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = cx.add_window_view(|_window, cx| {
        let mut bar = PlatformTitleBar::new("title-bar", cx);
        bar.set_children([div()
            .debug_selector(|| "title-bar-child-probe".into())
            .size(px(24.))
            .into_any_element()]);
        bar
    });
    let outer = cx.debug_bounds(PLATFORM_TITLE_BAR_DEBUG_SELECTOR).unwrap();
    let child = cx.debug_bounds("title-bar-child-probe").unwrap();
    assert!(child.left() >= outer.left());
    assert!(child.right() <= outer.right());
    assert!(child.top() >= outer.top());
    assert!(child.bottom() <= outer.bottom());
    let _ = bar;
}

#[gpui::test]
async fn project_gradient_overlay_renders_its_debug_selector(cx: &mut TestAppContext) {
    struct GradientProbe;
    impl Render for GradientProbe {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .relative()
                .w(px(200.))
                .h(px(80.))
                .child(project_gradient_overlay(gpui::hsla(0.75, 0.6, 0.5, 1.), 0.75))
        }
    }
    init_test(cx);
    let (_probe, cx) = cx.add_window_view(|_window, _| GradientProbe);
    let bounds = cx.debug_bounds("project_gradient").expect("gradient overlay paints");
    assert_eq!(bounds.size, size(px(200.), px(80.)));
    assert_eq!(bounds.origin, point(px(0.), px(0.)));
}

#[gpui::test]
async fn window_controls_rendering_helpers_are_unimplemented(cx: &mut TestAppContext) {
    let cx = cx.add_empty_window();
    let (left, right) = cx.update(|window, cx| {
        (
            render_left_window_controls(None, Box::new(workspace::CloseWindow), window),
            render_right_window_controls(None, Box::new(workspace::CloseWindow), window, cx),
        )
    });
    assert!(left.is_none());
    assert!(right.is_none());
}

#[test]
fn title_bar_debug_selector_is_stable() {
    assert_eq!(PLATFORM_TITLE_BAR_DEBUG_SELECTOR, "platform_title_bar");
}

#[cfg(target_os = "macos")]
#[test]
fn default_traffic_light_position_is_nine_nine() {
    assert_eq!(DEFAULT_TRAFFIC_LIGHT_POSITION, point(px(9.), px(9.)));
    assert_eq!(DEFAULT_TITLE_BAR_HEIGHT, px(34.));
}

#[cfg(target_os = "macos")]
#[gpui::test]
async fn traffic_light_y_centers_on_the_title_bar_height(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let (default_y, taller_y) = bar.update_in(cx, |bar, window, _cx| {
        bar.update_traffic_light_position(DEFAULT_TITLE_BAR_HEIGHT, window);
        let default_y = bar.traffic_light_y;
        bar.update_traffic_light_position(px(50.), window);
        (default_y, bar.traffic_light_y)
    });
    assert_eq!(default_y, Some(px(9.)));
    assert_eq!(taller_y, Some(px(17.)));
}

#[cfg(target_os = "macos")]
#[gpui::test]
async fn traffic_light_y_is_unchanged_for_the_same_height(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let y = bar.update_in(cx, |bar, window, _cx| {
        bar.update_traffic_light_position(DEFAULT_TITLE_BAR_HEIGHT, window);
        bar.update_traffic_light_position(DEFAULT_TITLE_BAR_HEIGHT, window);
        bar.traffic_light_y
    });
    assert_eq!(y, Some(px(9.)));
}

#[gpui::test]
async fn set_children_accepts_many_elements(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let children = (0..5).map(|_| div().into_any_element()).collect::<Vec<_>>();
    bar.update_in(cx, |bar, _window, _cx| {
        bar.set_children(children);
        assert_eq!(bar.children.len(), 5);
    });
}

#[gpui::test]
async fn set_project_gradient_round_trips_distinct_colors(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let first = gpui::hsla(0.1, 0.2, 0.3, 1.);
    let second = gpui::hsla(0.9, 0.8, 0.7, 0.5);
    bar.update_in(cx, |bar, _window, _cx| {
        bar.set_project_gradient(Some(first));
        bar.set_project_gradient(Some(second));
        assert_eq!(bar.project_gradient, Some(second));
    });
}

#[gpui::test]
async fn title_bar_color_matches_theme_on_inactive_window(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    cx.deactivate_window();
    cx.run_until_parked();
    let color = bar.update_in(cx, |bar, window, cx| bar.title_bar_color(window, cx));
    let expected = cx.update(|_, cx| cx.theme().colors().background);
    let _ = expected;
    assert_eq!(color, expected);
}

#[gpui::test]
async fn title_bar_color_without_islands_is_stable_on_inactive_window(cx: &mut TestAppContext) {
    init_test(cx);
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings
                    .workspace
                    .islands
                    .get_or_insert_default()
                    .enabled = Some(false);
            });
        });
    });
    let (bar, cx) = add_title_bar(cx);
    cx.deactivate_window();
    cx.run_until_parked();
    let color = bar.update_in(cx, |bar, window, cx| bar.title_bar_color(window, cx));
    let expected = cx.update(|_, cx| cx.theme().colors().title_bar_background);
    let _ = expected;
    assert_eq!(color, expected);
}

#[cfg(target_os = "macos")]
#[gpui::test]
async fn traffic_light_position_centered_above_default_height(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let y = bar.update_in(cx, |bar, window, _cx| {
        bar.update_traffic_light_position(px(40.), window);
        bar.traffic_light_y
    });
    assert_eq!(y, Some(px(12.)));
}

#[cfg(target_os = "macos")]
#[gpui::test]
async fn traffic_light_position_centered_below_default_height(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let y = bar.update_in(cx, |bar, window, _cx| {
        bar.update_traffic_light_position(px(24.), window);
        bar.traffic_light_y
    });
    assert_eq!(y, Some(px(4.)));
}

#[gpui::test]
async fn rendered_title_bar_has_a_valid_height_in_fullscreen(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    cx.update(|window, _| {
        window.toggle_fullscreen();
        window.refresh();
    });
    cx.run_until_parked();
    let bounds = cx.debug_bounds(PLATFORM_TITLE_BAR_DEBUG_SELECTOR).unwrap();
    let expected = bar.update_in(cx, |_, window, cx| platform_title_bar_height(window, cx));
    assert_eq!(bounds.size.height, expected);
}

#[test]
fn button_layout_constructor_keeps_button_order() {
    let layout = button_layout();
    assert_eq!(layout.left, [Some(WindowButton::Close), None, None]);
    assert_eq!(layout.right, [None, None, None]);
}
