use super::*;
use gpui::{
    Backdrop, Context, IntoElement, Quad, Render, TestAppContext, VisualTestContext, Window, div,
    px,
};
use settings::SettingsStore;

const SURFACE_WIDTH: f32 = 240.;
const SURFACE_HEIGHT: f32 = 80.;

#[derive(Clone, Copy)]
enum Probe {
    Header,
}

struct SurfaceProbe(Probe);

impl Render for SurfaceProbe {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let surface = div().w(px(SURFACE_WIDTH)).h(px(SURFACE_HEIGHT));
        match self.0 {
            Probe::Header => surface.bar_surface(cx.theme().colors().panel_background, cx),
        }
    }
}

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
}

fn paint(cx: &mut TestAppContext, probe: Probe) -> (&mut VisualTestContext, Vec<Backdrop>) {
    let (_view, cx) = cx.add_window_view(move |_, _| SurfaceProbe(probe));
    cx.run_until_parked();
    let backdrops = cx.update(|window, _| window.painted_backdrops());
    (cx, backdrops)
}

fn surface_quads(cx: &mut VisualTestContext) -> Vec<Quad> {
    cx.update(|window, _| {
        let scale = window.scale_factor();
        window
            .painted_quads()
            .into_iter()
            .filter(|quad| (quad.bounds.size.width.0 - SURFACE_WIDTH * scale).abs() < 0.01)
            .collect()
    })
}

#[test]
fn glass_tints_follow_the_surface_kind_and_appearance() {
    assert_eq!(glass_tint(SurfaceKind::Popup, false), DARK_SURFACE_TINT);
    assert_eq!(glass_tint(SurfaceKind::Popup, true), POPUP_TINT_LIGHT);
    assert_eq!(glass_tint(SurfaceKind::Balloon, false), DARK_SURFACE_TINT);
    assert_eq!(glass_tint(SurfaceKind::Balloon, true), POPUP_TINT_LIGHT);
    assert_eq!(glass_tint(SurfaceKind::Dialog, false), DARK_DIALOG_TINT);
    assert_eq!(glass_tint(SurfaceKind::Dialog, true), DIALOG_TINT_LIGHT);
    assert_eq!(glass_tint(SurfaceKind::Tooltip, false), 1.);
}

#[gpui::test]
fn a_floating_header_blurs_what_scrolls_under_it_and_tints_it_with_its_own_fill(
    cx: &mut TestAppContext,
) {
    init(cx);
    let fill = cx.update(|cx| cx.theme().colors().panel_background);
    let (cx, backdrops) = paint(cx, Probe::Header);
    let scale = cx.update(|window, _| window.scale_factor());

    let [backdrop] = backdrops.as_slice() else {
        panic!("the header blurs what lies behind it once: {backdrops:?}");
    };
    assert_eq!(backdrop.blur_radius.0, f32::from(BAR_BLUR_RADIUS) * scale);
    let fills: Vec<_> = surface_quads(cx)
        .iter()
        .filter_map(|quad| quad.background.as_solid())
        .collect();
    assert_eq!(fills, [fill.opacity(BAR_TINT)]);
}

#[gpui::test]
fn a_floating_header_paints_its_fill_opaque_with_reduce_transparency(cx: &mut TestAppContext) {
    init(cx);
    cx.set_reduce_transparency(true);
    let fill = cx.update(|cx| cx.theme().colors().panel_background);
    let (cx, backdrops) = paint(cx, Probe::Header);

    assert!(backdrops.is_empty(), "nothing is blurred: {backdrops:?}");
    let fills: Vec<_> = surface_quads(cx)
        .iter()
        .filter_map(|quad| quad.background.as_solid())
        .collect();
    assert_eq!(fills, [fill]);
}
