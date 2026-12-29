use super::*;
use gpui::{
    Context, Decorations, Entity, IntoElement, ParentElement, Render, TestAppContext, Tiling,
    UpdateGlobal as _, VisualTestContext, Window, WindowButton, WindowButtonLayout, div, point, px,
};
use settings::{SettingsStore, UiDensity};
use ui::{
    PlatformStyle,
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
            let control_height = cx.update(|_, cx| title_bar_widget_height(cx));
            assert_eq!(control.size.height, control_height, "{description}");
            assert!(
                control.top() >= bar.top() && control.bottom() <= bar.bottom(),
                "the control is cut off at {description}: {control:?} in {bar:?}"
            );
            let above = control.top() - bar.top();
            let below = bar.bottom() - control.bottom();
            assert!(
                (above - below).abs() <= px(1.),
                "the control is centred in the title row at {description}: {above:?} above, {below:?} below"
            );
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

#[gpui::test]
async fn the_title_bar_spans_the_window_at_the_platform_height(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let bounds = cx
        .debug_bounds(PLATFORM_TITLE_BAR_DEBUG_SELECTOR)
        .expect("platform title bar is rendered");
    let expected_height = bar.update_in(cx, |_, window, cx| platform_title_bar_height(window, cx));
    assert_eq!(bounds.size.height, expected_height);
    assert_eq!(bounds.origin, point(px(0.), px(0.)));
    let viewport = cx.update(|window, _| window.viewport_size());
    assert_eq!(bounds.size.width, viewport.width);
}

#[gpui::test]
async fn only_linux_client_decorations_get_window_buttons(cx: &mut TestAppContext) {
    init_test(cx);
    let (bar, cx) = add_title_bar(cx);
    let client = Decorations::Client {
        tiling: Tiling::default(),
    };
    let own = button_layout();
    let platform = cx.update(|_, cx| cx.button_layout());
    let cases = [
        (PlatformStyle::Linux, client, Some(own), Some(own)),
        (PlatformStyle::Linux, client, None, platform),
        (PlatformStyle::Linux, Decorations::Server, Some(own), None),
        (PlatformStyle::Mac, client, Some(own), None),
    ];
    for (style, decorations, configured, expected) in cases {
        let actual = bar.update_in(cx, |bar, _window, cx| {
            bar.platform_style = style;
            bar.button_layout = configured;
            bar.effective_button_layout(&decorations, cx)
        });
        assert_eq!(actual, expected, "{style:?} {decorations:?} {configured:?}");
    }
}
