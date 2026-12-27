#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
use std::{sync::Arc, time::Duration};

use gpui::{
    AnyWindowHandle, AppContext as _, Context, HeadlessAppContext, IntoElement, NoopTextSystem,
    ParentElement as _, Render, Styled as _, Window, div, px, size,
};
use image::RgbaImage;
use settings::SettingsStore;
use theme::LoadThemes;
use ui::{Color, Spinner};

const SPINNER_SIDE: f32 = 14.;

struct SpinnerOnBlack;

impl Render for SpinnerOnBlack {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_start()
            .bg(gpui::black())
            .child(Spinner::new("spinner").color(Color::Custom(gpui::white())))
    }
}

fn open(cx: &mut HeadlessAppContext) -> AnyWindowHandle {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(LoadThemes::JustBase, cx);
    });
    cx.open_window(size(px(SPINNER_SIDE), px(SPINNER_SIDE)), |window, cx| {
        window.set_rem_size(px(15.));
        cx.new(|_| SpinnerOnBlack)
    })
    .expect("the window opens")
    .into()
}

fn headless() -> HeadlessAppContext {
    HeadlessAppContext::with_platform(
        Arc::new(NoopTextSystem::new()),
        Arc::new(assets::Assets),
        gpui_platform::current_headless_renderer,
    )
}

fn capture_after(
    wait: Duration,
    window: AnyWindowHandle,
    cx: &mut HeadlessAppContext,
) -> RgbaImage {
    cx.advance_clock(wait);
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
        .expect("the window draws");
    cx.capture_screenshot(window)
        .expect("the headless renderer captures the window")
}

/// The brightest pixel on the ring in the direction of `clock` hours, from 0 to 1.
fn light_at(clock: f32, picture: &RgbaImage) -> f32 {
    let center = picture.width() as f32 / 2.;
    let scale = picture.width() as f32 / SPINNER_SIDE;
    let angle = clock / 12. * std::f32::consts::TAU;
    let brightest = (0..=20)
        .map(|step| {
            let radius = (4. + step as f32 / 10.) * scale;
            let x = center + angle.sin() * radius;
            let y = center - angle.cos() * radius;
            picture.get_pixel(x as u32, y as u32).0[0]
        })
        .max()
        .unwrap_or_default();
    f32::from(brightest) / 255.
}

#[test]
fn a_spinner_is_a_faint_ring_with_a_bright_quarter() {
    let mut cx = headless();
    cx.update(|cx| cx.set_reduce_motion(true));
    let window = open(&mut cx);
    let picture = capture_after(Duration::ZERO, window, &mut cx);
    for clock in [1., 2.] {
        let light = light_at(clock, &picture);
        assert!(light > 0.8, "bright at {clock} o'clock, got {light}");
    }
    for clock in [4., 5., 6., 7., 8., 9., 10., 11.] {
        let light = light_at(clock, &picture);
        assert!(
            (0.15..0.45).contains(&light),
            "faint at {clock} o'clock, got {light}"
        );
    }
}

#[test]
fn a_spinner_turns_once_per_second() {
    let mut cx = headless();
    let window = open(&mut cx);
    let start = capture_after(Duration::ZERO, window, &mut cx);
    let half = capture_after(Duration::from_millis(500), window, &mut cx);
    let whole = capture_after(Duration::from_millis(500), window, &mut cx);
    assert!(start != half, "it moves");
    assert!(start == whole, "after a second it is where it was");
}
