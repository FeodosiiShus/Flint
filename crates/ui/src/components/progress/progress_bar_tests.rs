use std::time::Duration;

use super::*;
use gpui::{Bounds, Quad, TestAppContext, VisualTestContext};

const BAR: &str = "PROGRESS_BAR";
const WIDTH: Pixels = px(200.);

struct Probe(fn(&App) -> ProgressBar);

impl Render for Probe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().flex_col().p_4().child(
            div()
                .debug_selector(|| BAR.into())
                .flex_none()
                .w(WIDTH)
                .child((self.0)(cx)),
        )
    }
}

fn draw(bar: fn(&App) -> ProgressBar, cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(|cx| {
        let settings = settings::SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    cx.add_window_view(|_, _| Probe(bar)).1
}

fn bounds(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds(BAR).expect("the bar is drawn")
}

/// The blue part, as fractions of the bar: where it starts and how wide it is.
fn blue_part(cx: &mut VisualTestContext) -> Option<(f32, f32)> {
    let bar = bounds(cx);
    cx.update(|window, cx| {
        let accent = cx.theme().colors().text_accent;
        let scale = window.scale_factor();
        window
            .painted_quads()
            .into_iter()
            .find(|quad: &Quad| quad.background.as_solid() == Some(accent))
            .map(|quad| {
                let left = quad.bounds.origin.x.0 / scale - f32::from(bar.left());
                let width = quad.bounds.size.width.0 / scale;
                (left / f32::from(WIDTH), width / f32::from(WIDTH))
            })
    })
}

#[gpui::test]
fn a_bar_is_4_px_high_and_casts_no_shadow(cx: &mut TestAppContext) {
    let cx = draw(|cx| ProgressBar::new("bar", 1., 2., cx), cx);
    assert_eq!(bounds(cx).size.height, px(4.));
    assert_eq!(cx.update(|window, _| window.painted_shadows().len()), 0);
}

#[gpui::test]
fn the_blue_part_is_as_long_as_what_is_done(cx: &mut TestAppContext) {
    let cx = draw(|cx| ProgressBar::new("bar", 1., 4., cx), cx);
    let (start, width) = blue_part(cx).expect("the bar is blue");
    assert!(start.abs() < 0.01, "it starts at the left, not at {start}");
    assert!(
        (width - 0.25).abs() < 0.01,
        "a quarter is done, not {width}"
    );
}

#[gpui::test]
fn without_an_end_a_piece_runs_through_the_bar(cx: &mut TestAppContext) {
    let cx = draw(|cx| ProgressBar::indeterminate("bar", cx), cx);
    let mut starts = Vec::new();
    for _ in 0..4 {
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let (start, _) = blue_part(cx).expect("the piece is blue");
        starts.push(start);
    }
    assert!(
        starts.windows(2).all(|pair| pair[0] < pair[1]),
        "it moves to the right: {starts:?}"
    );
}

#[gpui::test]
fn without_an_end_and_motion_the_piece_stands_in_the_middle(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let cx = draw(|cx| ProgressBar::indeterminate("bar", cx), cx);
    let (start, width) = blue_part(cx).expect("the piece is blue");
    assert!(
        (start + width / 2. - 0.5).abs() < 0.01,
        "it stands in the middle, not at {start} with a width of {width}"
    );
    assert_eq!(cx.update(|window, cx| window.simulate_next_frame(cx)), 0);
}
