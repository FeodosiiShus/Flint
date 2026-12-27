//! Draws the previews of the shared elements and compares them with the pictures in
//! `crates/ui/design/elements`, so that the design references always show the real elements.
//!
//! `UPDATE_DESIGN_PICTURES=all` replaces the pictures instead of comparing them, and
//! `UPDATE_DESIGN_PICTURES=Button,Checkbox` draws and replaces only these.

use std::path::{Path, PathBuf};

use component::{ComponentMetadata, ExampleState};
use gpui::{
    AnyElement, Bounds, Context, FontWeight, IntoElement, Modifiers, MouseButton, Pixels, Point,
    Render, TestAppContext, VisualTestContext, Window, div, point, prelude::*, px, size,
};
use image::{DynamicImage, RgbaImage, imageops};
use theme::ActiveTheme as _;

use crate::TextSize;

/// The scale of the approved pictures of the windows, so that sizes can be compared.
const SCALE: f32 = 1.5;
const PAGE_WIDTH: Pixels = px(960.);
const PAGE_PADDING: Pixels = px(32.);
/// Room for a page before its height is known.
const TALLEST_PAGE: Pixels = px(5000.);
const PAGE_SELECTOR: &str = "DESIGN_PICTURE_PAGE";
const TITLE_SIZE: Pixels = px(18.);
/// A focus ring and a shadow reach over the edge of their element.
const STATE_MARGIN: Pixels = px(6.);
const UPDATE_VARIABLE: &str = "UPDATE_DESIGN_PICTURES";

/// How different the colours of a pixel may be, from 0 to 1, as in `dify` and `pixelmatch`.
const COLOR_THRESHOLD: f32 = 0.1;
const MAX_COLOR_DISTANCE: f32 = 35215.;

fn pictures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("design/elements")
}

fn differences() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/design-pictures/elements")
}

struct Page {
    component: ComponentMetadata,
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = theme::theme_settings(cx);
        let font = settings.ui_font(cx).clone();
        window.set_rem_size(settings.ui_font_size(cx));
        let preview: AnyElement = (self.component.preview())(window, cx);
        let colors = cx.theme().colors();
        div()
            .size_full()
            .bg(colors.background)
            .font(font)
            .text_size(TextSize::Default.pixels(cx))
            .text_color(colors.text)
            .child(
                div()
                    .debug_selector(|| PAGE_SELECTOR.into())
                    .flex()
                    .flex_col()
                    .w_full()
                    .p(PAGE_PADDING)
                    .child(
                        div()
                            .text_size(TITLE_SIZE)
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.component.scopeless_name()),
                    )
                    .child(
                        div()
                            .pt_1()
                            .pb_5()
                            .text_color(colors.text_muted)
                            .child(self.component.description()),
                    )
                    .child(preview),
            )
    }
}

fn settle(cx: &mut VisualTestContext) {
    // Popups take the focus in the frame after they open, and hover fades run on the clock.
    for _ in 0..2 {
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(500));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }
}

fn capture(cx: &mut VisualTestContext) -> RgbaImage {
    settle(cx);
    cx.update(|window, _| window.render_to_image())
        .expect("the headless renderer captures the window")
}

fn device_pixels(value: Pixels) -> u32 {
    (f32::from(value) * SCALE).round().max(0.) as u32
}

fn copy_region(from: &RgbaImage, to: &mut RgbaImage, bounds: Bounds<Pixels>) {
    let bounds = bounds.dilate(STATE_MARGIN);
    let (left, top) = (device_pixels(bounds.left()), device_pixels(bounds.top()));
    let region = imageops::crop_imm(
        from,
        left,
        top,
        device_pixels(bounds.size.width),
        device_pixels(bounds.size.height),
    )
    .to_image();
    imageops::replace(to, &region, left.into(), top.into());
}

fn outside() -> Point<Pixels> {
    point(px(1.), px(1.))
}

/// Moves the focus from element to element until the keyboard shows it inside `bounds`.
fn focus_within(cx: &mut VisualTestContext, bounds: Bounds<Pixels>, name: &str) {
    let painted = |cx: &mut VisualTestContext| {
        settle(cx);
        let area = bounds.dilate(STATE_MARGIN).scale(SCALE);
        cx.update(|window, _| {
            let quads = window
                .painted_quads()
                .into_iter()
                .filter(|quad| area.contains(&quad.bounds.center()))
                .map(|quad| format!("{:?} {:?}", quad.border_color, quad.background));
            let shadows = window
                .painted_shadows()
                .into_iter()
                .filter(|shadow| area.contains(&shadow.bounds.center()))
                .map(|shadow| format!("{:?} {:?}", shadow.bounds, shadow.color));
            quads.chain(shadows).collect::<Vec<_>>()
        })
    };
    cx.update(|window, cx| window.blur(cx));
    // Focus shows only after the keyboard was used.
    cx.simulate_keystrokes("f12");
    let at_rest = painted(cx);
    let mut visited = Vec::new();
    loop {
        cx.update(|window, cx| window.focus_next(cx));
        let focused = cx.update(|window, cx| window.focused(cx));
        assert!(
            !visited.contains(&focused),
            "the keyboard can't reach {name}, or its focus doesn't show"
        );
        visited.push(focused);
        if painted(cx) != at_rest {
            return;
        }
    }
}

fn draw(component: ComponentMetadata, cx: &mut TestAppContext) -> RgbaImage {
    let element = component.scopeless_name();
    let window = cx.open_window(size(PAGE_WIDTH, TALLEST_PAGE), |_, _| Page { component });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let cx = &mut cx;
    cx.simulate_scale_factor_change(SCALE);
    settle(cx);
    let page = cx
        .debug_bounds(PAGE_SELECTOR)
        .expect("the page has been drawn");
    assert!(
        page.size.height < TALLEST_PAGE,
        "split the preview: it is {:?} high",
        page.size.height
    );
    // An odd height would end in half a pixel.
    let height = px((f32::from(page.size.height) / 2.).ceil() * 2.);
    cx.simulate_resize(size(PAGE_WIDTH, height));
    cx.simulate_mouse_move(outside(), None, Modifiers::none());
    let mut picture = capture(cx);

    for state in ExampleState::ALL {
        for (name, bounds) in cx.debug_bounds_with_prefix(state.selector_prefix()) {
            match state {
                ExampleState::Hovered => {
                    cx.simulate_mouse_move(bounds.center(), None, Modifiers::none());
                    copy_region(&capture(cx), &mut picture, bounds);
                }
                ExampleState::Pressed => {
                    cx.simulate_mouse_move(bounds.center(), None, Modifiers::none());
                    cx.simulate_mouse_down(bounds.center(), MouseButton::Left, Modifiers::none());
                    copy_region(&capture(cx), &mut picture, bounds);
                    cx.simulate_mouse_up(outside(), MouseButton::Left, Modifiers::none());
                }
                ExampleState::Focused => {
                    focus_within(cx, bounds, &format!("{element}, {name}"));
                    copy_region(&capture(cx), &mut picture, bounds);
                }
            }
            cx.simulate_mouse_move(outside(), None, Modifiers::none());
        }
    }
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    picture
}

/// The encoder of `image` makes files almost three times as large.
fn save_reference(picture: &RgbaImage, path: &Path) {
    let mut config = webp::WebPConfig::new().expect("the version of libwebp fits");
    config.lossless = 1;
    config.quality = 100.;
    config.method = 6;
    let picture = DynamicImage::from(picture.clone()).into_rgb8();
    let encoded = webp::Encoder::from_rgb(&picture, picture.width(), picture.height())
        .encode_advanced(&config)
        .expect("the picture is encoded");
    create_folder_of(path);
    std::fs::write(path, &*encoded).expect("the picture is saved");
}

fn save_png(picture: &RgbaImage, path: &Path) {
    create_folder_of(path);
    picture.save(path).expect("the picture is saved");
}

fn create_folder_of(path: &Path) {
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory).expect("the folder of the picture is created");
    }
}

fn difference(expected: RgbaImage, actual: &RgbaImage) -> Option<(String, Option<RgbaImage>)> {
    if expected.dimensions() != actual.dimensions() {
        return Some((
            format!(
                "is {:?} pixels, not {:?}",
                actual.dimensions(),
                expected.dimensions()
            ),
            None,
        ));
    }
    if expected.as_raw() == actual.as_raw() {
        return None;
    }
    let pixels = expected.width() * expected.height();
    let (different, marked) = dify::diff::get_results(
        expected,
        actual.clone(),
        MAX_COLOR_DISTANCE * COLOR_THRESHOLD * COLOR_THRESHOLD,
        true,
        Some(0.1),
        &None,
        &None,
    )?;
    (different > 0).then(|| {
        (
            format!("differs in {different} of {pixels} pixels"),
            Some(marked),
        )
    })
}

/// Draws the previews of `components` in the current theme and compares each with its picture in
/// the folder `theme`. Panics with everything that differs, after it saved the new picture and
/// the marked differences in `target/design-pictures/elements`.
pub fn assert_design_pictures(
    components: Vec<ComponentMetadata>,
    theme: &str,
    cx: &mut TestAppContext,
) {
    // Otherwise a spinner stands at an angle that depends on the pictures drawn before it, and
    // each of its frames is drawn while the test waits.
    cx.update(|cx| cx.set_reduce_motion(true));
    let update = std::env::var(UPDATE_VARIABLE).ok();
    let mut problems = Vec::new();
    for component in components {
        let name = component.scopeless_name();
        if let Some(wanted) = &update
            && wanted != "all"
            && !wanted.split(',').any(|wanted| *wanted == *name)
        {
            continue;
        }
        let actual = draw(component, cx);
        let path = pictures().join(theme).join(format!("{name}.webp"));
        if update.is_some() {
            save_reference(&actual, &path);
            continue;
        }
        let problem = match image::open(&path) {
            Ok(expected) => difference(expected.into_rgba8(), &actual),
            Err(error) => Some((format!("has no picture: {error}"), None)),
        };
        let Some((problem, marked)) = problem else {
            continue;
        };
        problems.push(format!("{name} {problem}"));
        let directory = differences().join(theme);
        save_png(&actual, &directory.join(format!("{name}.new.png")));
        if let Some(marked) = marked {
            save_png(&marked, &directory.join(format!("{name}.diff.png")));
        }
    }
    assert!(
        problems.is_empty(),
        "elements that don't look like their design in crates/ui/design/elements/{theme}:\n{}\n\
         The new pictures are in target/design-pictures/elements. If the design was meant to \
         change, look at them and run the test again with {UPDATE_VARIABLE}=all.",
        problems.join("\n")
    );
}
