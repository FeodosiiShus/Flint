use std::{path::Path, sync::Arc};

use gpui::{
    Bounds, Hsla, Modifiers, NoopTextSystem, Pixels, Point, TestAppContext, TestDispatcher,
    VisualTestContext, px,
};
use serde_json::json;

use crate::VideoView;

use super::*;

const MINIMUM_HANDLE_CONTRAST: f32 = 2.0;
const MINIMUM_HANDLE_TRACK_CONTRAST: f32 = 1.5;
const TRACK_ROW_PIXEL_DISTANCE: u32 = 8;

fn install_bundled_theme(cx: &mut VisualTestContext, theme_name: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/themes/one/one.json");
    let bytes = std::fs::read(path).expect("the bundled One theme family is readable");
    let family = theme_settings::deserialize_user_theme(&bytes)
        .expect("the bundled One theme family parses");
    let family = theme_settings::refine_theme_family(family);
    cx.update(|_, cx| {
        let registry = theme::ThemeRegistry::global(cx);
        registry.insert_theme_families([family]);
        let theme = registry
            .get(theme_name)
            .expect("the requested bundled theme is registered");
        theme::GlobalTheme::update_theme(cx, theme);
    });
}

fn pixel_color(pixel: [u8; 4]) -> Hsla {
    let [red, green, blue, _] = pixel.map(|channel| f32::from(channel) / 255.);
    Hsla::from(gpui::Rgba {
        r: red,
        g: green,
        b: blue,
        a: 1.0,
    })
}

fn pixel_distance(left: [u8; 4], right: [u8; 4]) -> u32 {
    left[..3]
        .iter()
        .zip(&right[..3])
        .map(|(left, right)| u32::from((*left).abs_diff(*right)))
        .sum()
}

fn image_coordinate(value: Pixels, scale_factor: f32) -> i64 {
    (value.as_f32() * scale_factor).round() as i64
}

fn assert_seek_handle_stands_out(
    cx: &mut VisualTestContext,
    seek_bounds: Bounds<Pixels>,
    position: &str,
) -> f32 {
    let (image, scale_factor) = cx.update(|window, _| {
        let scale_factor = window.scale_factor();
        let image = window
            .render_to_image()
            .expect("the headless renderer captures the window");
        (image, scale_factor)
    });
    let max_x = i64::from(image.width()) - 1;
    let max_y = i64::from(image.height()) - 1;
    let left = image_coordinate(seek_bounds.left() + px(1.), scale_factor).clamp(0, max_x) as u32;
    let right = image_coordinate(seek_bounds.right() - px(1.), scale_factor).clamp(0, max_x) as u32;
    let top = image_coordinate(seek_bounds.top() + px(1.), scale_factor).clamp(0, max_y) as u32;
    let bottom =
        image_coordinate(seek_bounds.bottom() - px(1.), scale_factor).clamp(0, max_y) as u32;
    let reference_x =
        image_coordinate(seek_bounds.right() - px(4.), scale_factor).clamp(0, max_x) as u32;
    let reference_y = image_coordinate(seek_bounds.center().y, scale_factor).clamp(0, max_y) as u32;
    let background_pixel = image.get_pixel(reference_x, top).0;
    let track_pixel = image.get_pixel(reference_x, reference_y).0;
    let background = pixel_color(background_pixel);
    let track = pixel_color(track_pixel);
    let track_rows = (top..=bottom)
        .filter(|row| {
            pixel_distance(image.get_pixel(reference_x, *row).0, background_pixel)
                > TRACK_ROW_PIXEL_DISTANCE
        })
        .collect::<Vec<_>>();
    assert!(
        !track_rows.is_empty(),
        "{position}: the seek track is rendered"
    );
    let mut background_contrast = 1.0_f32;
    let mut handle_pixels = Vec::new();
    for row in top..=bottom {
        if track_rows.contains(&row) {
            continue;
        }
        for column in left..=right {
            let color = pixel_color(image.get_pixel(column, row).0);
            let contrast = ui::utils::calculate_contrast_ratio(color, background);
            background_contrast = background_contrast.max(contrast);
            if contrast >= MINIMUM_HANDLE_CONTRAST {
                handle_pixels.push((column, color));
            }
        }
    }
    assert!(
        background_contrast >= MINIMUM_HANDLE_CONTRAST,
        "{position}: the rendered seek handle must stand out from the rendered background {background:?}, got contrast {background_contrast:.2}"
    );
    let track_contrast = handle_pixels
        .iter()
        .map(|(_, color)| ui::utils::calculate_contrast_ratio(*color, track))
        .fold(1.0_f32, f32::max);
    assert!(
        track_contrast >= MINIMUM_HANDLE_TRACK_CONTRAST,
        "{position}: the rendered seek handle must stand out from the rendered track {track:?}, got contrast {track_contrast:.2}"
    );
    let left = handle_pixels
        .iter()
        .map(|(column, _)| *column)
        .min()
        .expect("the rendered seek handle has pixel columns");
    let right = handle_pixels
        .iter()
        .map(|(column, _)| *column)
        .max()
        .expect("the rendered seek handle has pixel columns");
    (left as f32 + right as f32) / (2.0 * scale_factor)
}

async fn assert_video_seek_handle_visible_in_theme(cx: &mut TestAppContext, theme_name: &str) {
    let (workspace, _project, worktree_id, cx) =
        open_workspace(cx, json!({ "clip.mp4": "" }), &[]).await;
    let handle = open_path(&workspace, worktree_id, "clip.mp4", false, cx).await;
    let view = handle
        .downcast::<VideoView>()
        .expect("active item is a VideoView");
    let (backend, state) = FakeVideoBackend::ready();
    state.borrow_mut().current_time = 0.0;
    view.update(cx, |view, cx| {
        view.replace_backend(Box::new(backend), cx);
    });
    install_bundled_theme(cx, theme_name);
    draw_window(cx);

    let seek_bounds = cx.debug_bounds("video-seek").expect("seek bar is rendered");
    let start_handle = assert_seek_handle_stands_out(cx, seek_bounds, "at the start");

    state.borrow_mut().current_time = INITIAL_VIDEO_TIME;
    draw_window(cx);
    let seek_bounds = cx
        .debug_bounds("video-seek")
        .expect("seek bar is rendered while paused");
    let paused_handle = assert_seek_handle_stands_out(cx, seek_bounds, "while paused");
    assert!(
        paused_handle > start_handle,
        "the rendered seek handle moves to the paused position"
    );

    cx.simulate_click(
        Point::new(
            seek_bounds.origin.x + seek_bounds.size.width * 0.25,
            seek_bounds.center().y,
        ),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_seek_approx(
        *state
            .borrow()
            .seeks
            .last()
            .expect("clicking the seek bar seeks"),
        25.0,
    );
    assert_seek_approx(state.borrow().current_time, 25.0);
}

fn run_video_seek_pixel_test(theme_name: &str) {
    let dispatcher = TestDispatcher::new(0);
    let mut cx = TestAppContext::build_with_headless_renderer(
        dispatcher.clone(),
        None,
        Arc::new(NoopTextSystem),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let executor = cx.foreground_executor().clone();
    executor.block_test(assert_video_seek_handle_visible_in_theme(
        &mut cx, theme_name,
    ));
    cx.run_until_parked();
    cx.update(|cx| {
        cx.background_executor().forbid_parking();
        cx.quit();
    });
    cx.run_until_parked();
    drop(cx);
    dispatcher.drain_tasks();
}

#[test]
fn video_seek_handle_stands_out_in_one_light_at_start_and_when_paused() {
    run_video_seek_pixel_test("One Light");
}

#[test]
fn video_seek_handle_stands_out_in_one_dark_at_start_and_when_paused() {
    run_video_seek_pixel_test("One Dark");
}
