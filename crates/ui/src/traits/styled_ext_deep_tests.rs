use super::*;
use gpui::{
    Context, IntoElement, Render, TestAppContext, UpdateGlobal as _, Window, div, px,
};
use settings::SettingsStore;

const BAR_W: f32 = 240.;
const BAR_H: f32 = 80.;
const REFRACTION: f32 = 7.5;
const BLUR: f32 = 12.;

struct BarSurfaceProbe;

impl Render for BarSurfaceProbe {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(BAR_W))
            .h(px(BAR_H))
            .bar_surface(cx.theme().colors().panel_background, cx)
    }
}

fn install_glass_settings(cx: &mut TestAppContext, refraction: f32, blur_radius: f32) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.glass = Some(settings::GlassSettingsContent {
                    blur_radius: Some(blur_radius),
                    refraction: Some(refraction),
                    native: Some(false),
                    ..Default::default()
                });
            });
        });
    });
}

#[gpui::test]
async fn bar_surface_hands_the_refraction_setting_to_the_emulated_glass_renderer(
    cx: &mut TestAppContext,
) {
    install_glass_settings(cx, REFRACTION, BLUR);
    let (_view, cx) = cx.add_window_view(|_window, _cx| BarSurfaceProbe);
    cx.run_until_parked();
    let (scale, backdrops) =
        cx.update(|window, _cx| (window.scale_factor(), window.painted_backdrops()));

    assert!(
        !backdrops.is_empty(),
        "bar_surface paints a blurred backdrop when glass is enabled"
    );
    let expected_lens = REFRACTION * scale;
    assert!(
        backdrops
            .iter()
            .any(|backdrop| (backdrop.lens.0 - expected_lens).abs() < 1e-3),
        "bar_surface must pass glass.refraction as the backdrop lens, expected {expected_lens}, backdrops: {backdrops:?}"
    );
    let expected_blur = BLUR * scale;
    assert!(
        backdrops
            .iter()
            .any(|backdrop| (backdrop.blur_radius.0 - expected_blur).abs() < 1e-3),
        "bar_surface must pass glass.blur_radius to the backdrop, expected {expected_blur}, backdrops: {backdrops:?}"
    );
}

#[gpui::test]
async fn bar_surface_uses_zero_lens_when_refraction_is_not_set(cx: &mut TestAppContext) {
    install_glass_settings(cx, 0., BLUR);
    let (_view, cx) = cx.add_window_view(|_window, _cx| BarSurfaceProbe);
    cx.run_until_parked();
    let backdrops = cx.update(|window, _cx| window.painted_backdrops());
    assert!(
        !backdrops.is_empty(),
        "bar_surface still blurs with flat refraction"
    );
    assert!(
        backdrops.iter().all(|backdrop| backdrop.lens.0 == 0.),
        "flat refraction leaves the bar backdrop unbent: {backdrops:?}"
    );
}
