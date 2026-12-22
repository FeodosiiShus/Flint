use super::*;
use gpui::{
    AnyElement, Context, Decorations, ElementId, Entity, IntoElement, ParentElement, Render,
    TestAppContext, Tiling, UpdateGlobal as _, VisualTestContext, Window, WindowButton,
    WindowButtonLayout, div, point, px,
};
use settings::{SettingsStore, UiDensity};
use ui::{
    IslandMetrics, PlatformStyle,
    utils::{platform_title_bar_height, title_bar_widget_height},
};

const CONTROL_PROBE_DEBUG_SELECTOR: &str = "title_bar_control_probe";

struct ControlProbe {
    title_bar: Entity<PlatformTitleBar>,
}

impl Render for ControlProbe {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = title_bar_widget_height(cx);
        self.title_bar.update(cx, |title_bar, _| {
            title_bar.set_children([div()
                .debug_selector(|| CONTROL_PROBE_DEBUG_SELECTOR.into())
                .w(px(40.))
                .h(height)
                .into_any_element()]);
        });
        div().w_full().child(self.title_bar.clone())
    }
}

fn assert_paints_nothing(cx: &mut VisualTestContext) {
    let (quads, backdrops, shadows, sprites) = cx.update(|window, _| {
        (
            window.painted_quads(),
            window.painted_backdrops(),
            window.painted_shadows(),
            window.painted_polychrome_sprites(),
        )
    });
    assert!(
        quads.is_empty(),
        "the title bar paints no fill and no gradient: {quads:?}"
    );
    assert!(backdrops.is_empty(), "the title bar has no live blur");
    assert!(shadows.is_empty(), "the title bar paints no edge");
    assert!(sprites.is_empty(), "the title bar paints no picture");
}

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
async fn sidebar_render_state_defaults_when_no_multi_workspace(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let state = bar.read_with(cx, |bar, cx| bar.sidebar_render_state(cx));
    let _ = state;
    assert!(!state.open);
    assert_eq!(state.side, SidebarRenderState::default().side);
}

#[gpui::test]
async fn the_frame_shows_through_the_title_bar_of_an_active_and_an_inactive_window(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let (_bar, cx) = add_title_bar(cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_paints_nothing(cx);

    cx.deactivate_window();
    cx.run_until_parked();
    assert_paints_nothing(cx);
}

#[gpui::test]
async fn the_title_bar_never_paints_the_background_picture_itself(cx: &mut TestAppContext) {
    init_test(cx);
    let (_bar, cx) = add_title_bar(cx);
    let image = cx
        .update(|_, cx| cx.svg_renderer())
        .render_single_frame(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><rect width="1" height="1"/></svg>"#,
            1.,
        )
        .expect("a one pixel SVG renders");
    let layer = ui::BackgroundImagePaintLayer {
        image: image.clone(),
        blurred: image,
        opacity: 1.,
        mode: ui::BackgroundImageMode::Scale,
        alignment: ui::BackgroundImageAlignment::Center,
    };
    cx.update(|window, cx| {
        ui::BackgroundImageLayers::set_window(
            window.window_handle().window_id(),
            ui::WindowBackgroundImages {
                editor_and_tools: Some(layer.clone()),
                empty_frame: Some(layer),
            },
            cx,
        );
        window.refresh();
    });
    cx.run_until_parked();

    assert_paints_nothing(cx);
}

#[gpui::test]
async fn controls_stay_whole_and_centred_at_every_title_bar_height(cx: &mut TestAppContext) {
    init_test(cx);
    let (probe, cx) = cx.add_window_view(|_window, cx| ControlProbe {
        title_bar: cx.new(|cx| PlatformTitleBar::new("title-bar", cx)),
    });

    for density in [UiDensity::Default, UiDensity::Compact] {
        for configured_height in std::iter::once(None).chain((24..=64).map(Some)) {
            probe.update(cx, |_, cx| cx.notify());
            cx.update(|window, cx| {
                SettingsStore::update_global(cx, |store, cx| {
                    store.update_user_settings(cx, |settings| {
                        settings.theme.ui_density = Some(density);
                        settings.title_bar.get_or_insert_default().height = configured_height;
                    });
                });
                window.refresh();
            });
            cx.run_until_parked();

            let description = format!("{configured_height:?} in {density:?} density");
            let bar = cx
                .debug_bounds(PLATFORM_TITLE_BAR_DEBUG_SELECTOR)
                .expect("the title bar is rendered");
            let control = cx
                .debug_bounds(CONTROL_PROBE_DEBUG_SELECTOR)
                .expect("the control is rendered");
            let (control_height, half_gap) = cx.update(|_, cx| {
                (
                    title_bar_widget_height(cx),
                    IslandMetrics::current(cx).half_gap(),
                )
            });
            assert_eq!(control.size.height, control_height, "{description}");
            assert!(
                control.top() >= bar.top() && control.bottom() <= bar.bottom(),
                "the control is cut off at {description}: {control:?} in {bar:?}"
            );
            if bar.size.height >= control_height + half_gap {
                let above = control.top() - bar.top();
                let below = bar.bottom() + half_gap - control.bottom();
                assert!(
                    (above - below).abs() <= px(1.),
                    "the control is centred between the window top and the islands at {description}: {above:?} above, {below:?} below"
                );
            }
            #[cfg(target_os = "macos")]
            {
                let traffic_light_y = probe
                    .read_with(cx, |probe, cx| probe.title_bar.read(cx).traffic_light_y)
                    .expect("the traffic lights are placed");
                let default_center_offset =
                    DEFAULT_TITLE_BAR_HEIGHT / 2. - DEFAULT_TRAFFIC_LIGHT_POSITION.y;
                assert!(
                    (traffic_light_y + default_center_offset - control.center().y).abs() <= px(1.),
                    "the traffic lights are level with the control at {description}: {traffic_light_y:?}, {control:?}"
                );
            }
        }
    }
}

#[gpui::test]
async fn effective_button_layout_uses_own_layout_on_linux_client_decorations(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let layout = button_layout();
    let decorations = Decorations::Client {
        tiling: Tiling::default(),
    };
    bar.update_in(cx, |bar, _window, _cx| {
        bar.platform_style = PlatformStyle::Linux;
        bar.button_layout = Some(layout);
    });
    let actual = bar.update_in(cx, |bar, _window, cx| {
        bar.effective_button_layout(&decorations, cx)
    });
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
    let decorations = Decorations::Client {
        tiling: Tiling::default(),
    };
    bar.update_in(cx, |bar, _window, _cx| {
        bar.platform_style = PlatformStyle::Mac;
        bar.button_layout = Some(button_layout());
    });
    let actual = bar.update_in(cx, |bar, _window, cx| {
        bar.effective_button_layout(&decorations, cx)
    });
    assert_eq!(actual, None);
}

#[gpui::test]
async fn effective_button_layout_falls_back_to_platform_layout_on_linux(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let decorations = Decorations::Client {
        tiling: Tiling::default(),
    };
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
