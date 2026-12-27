use super::*;
use crate::{GLASS_RADIUS_MEDIUM, danger_color, waiting_color};
use gpui::{Bounds, Hsla, Quad, TestAppContext, VisualTestContext};
use settings::UiDensity;

const BANNER: &str = "BANNER";

struct Probe(Severity);

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p_4().child(
            div().debug_selector(|| BANNER.into()).w(px(400.)).child(
                Banner::new()
                    .severity(self.0)
                    .child(Label::new("Some branches could not be loaded"))
                    .action_slot(
                        div()
                            .debug_selector(|| "ACTION".into())
                            .child(Button::new("retry", "Try again")),
                    ),
            ),
        )
    }
}

fn draw(severity: Severity, density: UiDensity, cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(|cx| {
        let settings = settings::SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        cx.update_global::<settings::SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.theme.ui_density = Some(density);
            });
        });
    });
    cx.add_window_view(|_, _| Probe(severity)).1
}

fn bounds(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds(BANNER).expect("the banner is drawn")
}

fn surface(cx: &mut VisualTestContext) -> (Quad, f32) {
    let bounds = bounds(cx);
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let quad = window
            .painted_quads()
            .into_iter()
            .find(|quad| quad.bounds == bounds.scale(scale))
            .expect("the banner has a surface");
        (quad, scale)
    })
}

#[gpui::test]
fn a_banner_has_a_radius_of_8_px_and_no_outline_in_every_density(cx: &mut TestAppContext) {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        let (surface, scale) = surface(draw(Severity::Info, density, cx));
        assert_eq!(
            surface.corner_radii.top_left.0 / scale,
            f32::from(GLASS_RADIUS_MEDIUM)
        );
        assert_eq!(surface.border_widths.top.0, 0.);
    }
}

#[gpui::test]
fn a_banner_is_filled_with_10_percent_of_the_colour_of_its_severity(cx: &mut TestAppContext) {
    let expected: [(Severity, fn(&App) -> Hsla); 4] = [
        (Severity::Info, |cx| cx.theme().colors().text_accent),
        (Severity::Success, |cx| cx.theme().status().success),
        (Severity::Warning, |cx| waiting_color(cx).color(cx)),
        (Severity::Error, danger_color),
    ];
    for (severity, color) in expected {
        let cx = draw(severity, UiDensity::Default, cx);
        let (surface, _) = surface(cx);
        let color = cx.update(|_, cx| color(cx));
        assert_eq!(
            surface.background.as_solid(),
            Some(color.opacity(0.1)),
            "{severity:?}"
        );
    }
}

#[gpui::test]
fn the_action_is_as_far_from_the_right_edge_as_the_icon_from_the_left(cx: &mut TestAppContext) {
    let cx = draw(Severity::Warning, UiDensity::Default, cx);
    let action = cx.debug_bounds("ACTION").expect("the action is drawn");
    assert_eq!(bounds(cx).right() - action.right(), BANNER_PADDING_X);
}
