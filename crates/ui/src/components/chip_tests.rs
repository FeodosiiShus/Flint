use super::*;
use crate::{OPEN_FILL_OPACITY, light_fill};
use gpui::{Bounds, Quad, TestAppContext, VisualTestContext};

const CHIP: &str = "CHIP";

struct Probe(fn() -> Chip);

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().size_full().items_start().p_4().child(
            div()
                .debug_selector(|| CHIP.into())
                .flex_none()
                .child((self.0)()),
        )
    }
}

fn draw(chip: fn() -> Chip, cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(|cx| {
        let settings = settings::SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    cx.add_window_view(|_, _| Probe(chip)).1
}

fn bounds(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds(CHIP).expect("the chip is drawn")
}

fn surface(cx: &mut VisualTestContext) -> Quad {
    let bounds = bounds(cx);
    cx.update(|window, _| {
        let bounds = bounds.scale(window.scale_factor());
        window
            .painted_quads()
            .into_iter()
            .find(|quad| quad.bounds == bounds)
            .expect("the chip has a surface")
    })
}

#[gpui::test]
fn a_chip_is_a_light_fill_of_18_px_without_an_outline(cx: &mut TestAppContext) {
    let cx = draw(|| Chip::new("v1.2"), cx);
    assert_eq!(bounds(cx).size.height, px(18.));
    let surface = surface(cx);
    let fill = cx.update(|_, cx| light_fill(OPEN_FILL_OPACITY, cx));
    assert_eq!(surface.background.as_solid(), Some(fill));
    assert_eq!(surface.border_widths.top.0, 0.);
}

#[gpui::test]
fn an_icon_does_not_make_a_chip_higher(cx: &mut TestAppContext) {
    let cx = draw(|| Chip::new("main").icon(IconName::Check), cx);
    assert_eq!(bounds(cx).size.height, px(18.));
}

#[test]
fn the_text_of_a_chip_is_not_smaller_than_12_px() {
    assert_eq!(Chip::new("v1.2").label_size, LabelSize::Small);
}
