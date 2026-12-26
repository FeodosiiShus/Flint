#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
use gpui::{
    Context, IntoElement, NoopTextSystem, Render, Styled, TestAppContext, TestDispatcher, Window,
    div, rgb,
};
use std::sync::Arc;

const FILL: u32 = 0xff0000;
const FILL_PIXEL: [u8; 4] = [255, 0, 0, 255];
const CHANNEL_TOLERANCE: u8 = 2;

struct Filled;

impl Render for Filled {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(FILL))
    }
}

#[test]
fn a_test_context_with_a_headless_renderer_captures_the_window_pixels() {
    let mut cx = TestAppContext::build_with_headless_renderer(
        TestDispatcher::new(0),
        None,
        Arc::new(NoopTextSystem),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let (_, window_cx) = cx.add_window_view(|_, _| Filled);

    let image = window_cx
        .update(|window, cx| {
            window.draw(cx).clear(cx);
            window.render_to_image()
        })
        .expect("the headless renderer captures the window");

    assert!(image.width() > 0 && image.height() > 0);
    let center = image.get_pixel(image.width() / 2, image.height() / 2).0;
    assert!(
        center
            .iter()
            .zip(FILL_PIXEL)
            .all(|(actual, expected)| actual.abs_diff(expected) <= CHANNEL_TOLERANCE),
        "{center:?}"
    );

    cx.update(|cx| cx.quit());
    cx.run_until_parked();
}
