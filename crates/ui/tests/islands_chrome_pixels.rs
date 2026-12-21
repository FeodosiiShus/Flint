#![cfg(target_os = "macos")]

use gpui::{
    AppContext as _, Context, HeadlessAppContext, Hsla, InteractiveElement as _, IntoElement,
    NoopTextSystem, ParentElement, Pixels, Render, Rgba, ScrollHandle, Size,
    StatefulInteractiveElement as _, Styled, Window, div, point, px, rgb, size,
};
use image::RgbaImage;
use settings::SettingsStore;
use std::sync::Arc;
use theme::{LoadThemes, UiDensity};
use ui::{
    ActiveTheme, IslandTabMetrics, Tab, TabBar, TabPosition, Toggleable, project_gradient_layer,
};

const GRADIENT_WINDOW_WIDTH: f32 = 200.;
const GRADIENT_WINDOW_HEIGHT: f32 = 40.;
const GRADIENT_SURFACE: u32 = 0x406080;
const GRADIENT_CHANNEL_TOLERANCE: u8 = 4;
const TINT_MARGIN: i32 = 10;
const TAB_STRIP_WIDTH: f32 = 200.;
const TAB_LABEL_WIDTH: f32 = 48.;
const CHANNEL_TOLERANCE: u8 = 2;
const FADE_END_TOLERANCE: u8 = 12;
const SCROLLED_TAB_STRIP_HEIGHT: f32 = 42.;
const CLEAR_CHANNELS: [f32; 3] = [0.; 3];

struct GradientSurface;

impl Render for GradientSurface {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(GRADIENT_SURFACE))
            .child(project_gradient_layer(gpui::red()))
    }
}

struct IslandTabStrip {
    pane_focused: bool,
}

impl Render for IslandTabStrip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            TabBar::new("tab_bar").islands(true).child(
                Tab::new("selected_tab")
                    .position(TabPosition::First)
                    .toggle_state(true)
                    .focused(self.pane_focused)
                    .islands(true)
                    .child(div().w(px(TAB_LABEL_WIDTH))),
            ),
        )
    }
}

const SCROLLED_TAB_WIDTH: f32 = 150.;

struct ScrolledTabStrip {
    scroll_handle: ScrollHandle,
}

impl Render for ScrolledTabStrip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let tab = |color: Hsla| {
            div()
                .flex_none()
                .w(px(SCROLLED_TAB_WIDTH))
                .h_full()
                .bg(color)
        };
        div().size_full().child(
            TabBar::new("tab_bar")
                .islands(true)
                .child(
                    div()
                        .id("scrolled_tabs")
                        .flex()
                        .w_full()
                        .h(px(SCROLLED_TAB_STRIP_HEIGHT))
                        .overflow_x_scroll()
                        .track_scroll(&self.scroll_handle)
                        .child(tab(gpui::red()))
                        .child(tab(gpui::red()))
                        .child(tab(gpui::red())),
                )
                .fade_cut_tabs(&self.scroll_handle, 3),
        )
    }
}

struct PillBounds {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl PillBounds {
    fn center_column(&self) -> u32 {
        (self.left + self.right) / 2
    }

    fn center_row(&self) -> u32 {
        (self.top + self.bottom) / 2
    }
}

fn headless_app() -> HeadlessAppContext {
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(NoopTextSystem::new()),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(LoadThemes::JustBase, cx);
    });
    cx
}

fn render_view<V: Render>(
    cx: &mut HeadlessAppContext,
    window_size: Size<Pixels>,
    view: V,
) -> RgbaImage {
    let window = cx
        .open_window(window_size, |_, cx| cx.new(|_| view))
        .expect("headless window should open");
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
        .expect("window should draw");
    cx.capture_screenshot(window.into())
        .expect("headless renderer should capture the window")
}

fn render_island_tab_strip(cx: &mut HeadlessAppContext, pane_focused: bool) -> RgbaImage {
    let bar_height = cx.update(|cx| TabBar::strip_height(true, cx));
    render_view(
        cx,
        size(px(TAB_STRIP_WIDTH), bar_height),
        IslandTabStrip { pane_focused },
    )
}

fn border_rows(image: &RgbaImage, strip_height: Pixels) -> u32 {
    let scale = image.height() as f32 / f32::from(strip_height);
    let metrics = IslandTabMetrics::for_density(UiDensity::Default);
    (f32::from(metrics.bottom_border_width) * scale).round() as u32
}

fn rgb_channels(color: Hsla) -> [f32; 3] {
    let rgba = Rgba::from(color);
    [rgba.r, rgba.g, rgba.b]
}

fn composite_over(color: Hsla, backdrop: [f32; 3]) -> [f32; 3] {
    let channels = rgb_channels(color);
    std::array::from_fn(|index| channels[index] * color.a + backdrop[index] * (1. - color.a))
}

fn to_pixel(channels: [f32; 3]) -> [u8; 3] {
    channels.map(|channel| (channel.clamp(0., 1.) * 255.).round() as u8)
}

fn hex_pixel(hex: u32) -> [u8; 3] {
    let [_, red, green, blue] = hex.to_be_bytes();
    [red, green, blue]
}

fn pixel_at(image: &RgbaImage, column: u32, row: u32) -> [u8; 3] {
    let [red, green, blue, _] = image.get_pixel(column, row).0;
    [red, green, blue]
}

fn pixels_near(actual: [u8; 3], expected: [u8; 3], tolerance: u8) -> bool {
    actual
        .iter()
        .zip(expected)
        .all(|(actual, expected)| actual.abs_diff(expected) <= tolerance)
}

#[track_caller]
fn assert_pixel_near(actual: [u8; 3], expected: [u8; 3], tolerance: u8, description: &str) {
    assert!(
        pixels_near(actual, expected, tolerance),
        "{description}: got {actual:?}, expected {expected:?} within {tolerance}"
    );
}

fn find_pill(image: &RgbaImage, bar: [u8; 3], border_rows: u32) -> PillBounds {
    let differs_from_bar =
        |column: u32, row: u32| !pixels_near(pixel_at(image, column, row), bar, CHANNEL_TOLERANCE);
    let content_rows = image.height() - border_rows;
    let middle_row = content_rows / 2;
    let left = (0..image.width())
        .find(|&column| differs_from_bar(column, middle_row))
        .expect("the pill should cross the middle row of the tab bar");
    let right = (0..image.width())
        .rev()
        .find(|&column| differs_from_bar(column, middle_row))
        .expect("the pill should have a right edge");
    let center_column = (left + right) / 2;
    let top = (0..content_rows)
        .find(|&row| differs_from_bar(center_column, row))
        .expect("the pill should have a top edge");
    let bottom = (0..content_rows)
        .rev()
        .find(|&row| differs_from_bar(center_column, row))
        .expect("the pill should have a bottom edge");
    PillBounds {
        left,
        top,
        right,
        bottom,
    }
}

#[test]
fn pixels_project_gradient_tints_the_left_edge_and_fades_into_the_surface() {
    let mut cx = headless_app();
    let image = render_view(
        &mut cx,
        size(px(GRADIENT_WINDOW_WIDTH), px(GRADIENT_WINDOW_HEIGHT)),
        GradientSurface,
    );
    let surface = hex_pixel(GRADIENT_SURFACE);
    let [surface_red, surface_green, surface_blue] = surface.map(i32::from);
    let width = image.width();
    let row = image.height() / 2;

    for column in [0, 1] {
        let pixel = pixel_at(&image, column, row);
        let [red, green, blue] = pixel.map(i32::from);
        assert!(
            red >= surface_red + TINT_MARGIN
                && green <= surface_green - TINT_MARGIN
                && blue <= surface_blue - TINT_MARGIN,
            "column {column} should be tinted towards red, got {pixel:?} over {surface:?}"
        );
        assert!(
            green >= surface_green / 3 && blue >= surface_blue / 3,
            "column {column} should stay translucent, got {pixel:?} over {surface:?}"
        );
    }

    let reds_across_the_fade =
        [0, width / 8, width / 4].map(|column| i32::from(pixel_at(&image, column, row)[0]));
    assert!(
        reds_across_the_fade
            .windows(2)
            .all(|pair| pair[0] > pair[1]),
        "the tint should fade towards the right, got reds {reds_across_the_fade:?}"
    );

    for column in [width * 3 / 4, width - 1] {
        assert_pixel_near(
            pixel_at(&image, column, row),
            surface,
            GRADIENT_CHANNEL_TOLERANCE,
            &format!("column {column} lies past the fade end and shows the bare surface"),
        );
    }
}

#[track_caller]
fn assert_pill_geometry(image: &RgbaImage, pill: &PillBounds, strip_height: Pixels) {
    let scale = image.height() as f32 / f32::from(strip_height);
    let metrics = IslandTabMetrics::for_density(UiDensity::Default);
    let physical = |logical: Pixels| f32::from(logical) * scale;
    let expected_height = physical(metrics.pill_height);
    let expected_width =
        physical(metrics.content_start_padding + px(TAB_LABEL_WIDTH) + metrics.content_end_padding);
    let expected_left = physical(metrics.first_pill_offset());
    let measured_height = (pill.bottom - pill.top + 1) as f32;
    let measured_width = (pill.right - pill.left + 1) as f32;
    assert!(
        (measured_height - expected_height).abs() <= 1.,
        "the pill is {measured_height}px tall, expected {expected_height}px"
    );
    assert!(
        (measured_width - expected_width).abs() <= 1.,
        "the pill is {measured_width}px wide, expected {expected_width}px"
    );
    assert!(
        (pill.left as f32 - expected_left).abs() <= 1.,
        "the pill starts {}px from the strip edge, expected {expected_left}px",
        pill.left
    );
    let space_above = pill.top as f32;
    let space_below = (image.height() - 1 - pill.bottom) as f32;
    assert!(
        (space_above - space_below).abs() <= 1.,
        "the pill is centered vertically: {space_above}px above, {space_below}px below"
    );
}

#[test]
fn pixels_selected_island_tab_in_a_focused_pane_is_a_filled_pill_with_the_selected_border() {
    let mut cx = headless_app();
    let image = render_island_tab_strip(&mut cx, true);
    let (bar_background, tab_active_background, border_selected, strip_height) = cx.update(|cx| {
        let colors = cx.theme().colors();
        (
            colors.editor_background,
            colors.tab_active_background,
            colors.border_selected,
            TabBar::strip_height(true, cx),
        )
    });
    let bar = composite_over(bar_background, CLEAR_CHANNELS);
    let fill = composite_over(tab_active_background, bar);
    let expected_border = to_pixel(composite_over(border_selected, fill));
    let expected_fill = to_pixel(fill);
    let expected_bar = to_pixel(bar);
    assert!(
        !pixels_near(expected_border, expected_fill, CHANNEL_TOLERANCE),
        "the selected border {expected_border:?} should stand out from the fill {expected_fill:?}"
    );

    let pill = find_pill(&image, expected_bar, border_rows(&image, strip_height));
    assert_pill_geometry(&image, &pill, strip_height);
    assert_pixel_near(
        pixel_at(&image, pill.center_column(), pill.top),
        expected_border,
        CHANNEL_TOLERANCE,
        "the pill border is the selected border color",
    );
    assert_pixel_near(
        pixel_at(&image, pill.center_column(), pill.center_row()),
        expected_fill,
        CHANNEL_TOLERANCE,
        "the pill center is the active tab fill",
    );
    assert_pixel_near(
        pixel_at(&image, pill.left, pill.top),
        expected_bar,
        CHANNEL_TOLERANCE,
        "the corner of the pill's bounding box lies outside its rounded radius",
    );
}

#[test]
fn pixels_selected_island_tab_in_an_unfocused_pane_is_a_frame_filled_pill_with_the_border_color() {
    let mut cx = headless_app();
    let image = render_island_tab_strip(&mut cx, false);
    let (bar_background, frame_background, border, strip_height) = cx.update(|cx| {
        let colors = cx.theme().colors();
        (
            colors.editor_background,
            colors.background,
            colors.border,
            TabBar::strip_height(true, cx),
        )
    });
    let bar = composite_over(bar_background, CLEAR_CHANNELS);
    let fill = composite_over(frame_background, bar);
    let expected_border = to_pixel(composite_over(border, fill));
    let expected_fill = to_pixel(fill);
    let expected_bar = to_pixel(bar);
    assert!(
        !pixels_near(expected_border, expected_bar, CHANNEL_TOLERANCE),
        "the border color {expected_border:?} should stand out from the bar {expected_bar:?}"
    );

    let pill = find_pill(&image, expected_bar, border_rows(&image, strip_height));
    assert_pill_geometry(&image, &pill, strip_height);
    assert_pixel_near(
        pixel_at(&image, pill.center_column(), pill.top),
        expected_border,
        CHANNEL_TOLERANCE,
        "the unfocused pill border is the theme border color",
    );
    assert_pixel_near(
        pixel_at(&image, pill.center_column(), pill.center_row()),
        expected_fill,
        CHANNEL_TOLERANCE,
        "the unfocused pill is filled with the frame background",
    );
    assert_pixel_near(
        pixel_at(&image, pill.left, pill.top),
        expected_bar,
        CHANNEL_TOLERANCE,
        "the corner of the unfocused pill's bounding box lies outside its rounded radius",
    );
}

#[test]
fn pixels_tabs_cut_by_the_strip_edges_fade_into_the_strip() {
    for (scroll_offset, cut_at_start, cut_at_end) in [
        (0., false, true),
        (-50., true, true),
        (-100., true, false),
        (-250., true, false),
    ] {
        let mut cx = headless_app();
        let scroll_handle = ScrollHandle::new();
        scroll_handle.set_offset(point(px(scroll_offset), px(0.)));
        let image = render_view(
            &mut cx,
            size(px(TAB_STRIP_WIDTH), px(SCROLLED_TAB_STRIP_HEIGHT)),
            ScrolledTabStrip { scroll_handle },
        );
        let strip = cx.update(|cx| {
            to_pixel(composite_over(
                cx.theme().colors().editor_background,
                CLEAR_CHANNELS,
            ))
        });
        let tab = to_pixel(rgb_channels(gpui::red()));
        let row = image.height() / 2;
        let scale = image.width() as f32 / TAB_STRIP_WIDTH;
        let column_at = |position: f32| (position * scale) as u32;
        for (column, cut) in [(0, cut_at_start), (image.width() - 1, cut_at_end)] {
            assert_pixel_near(
                pixel_at(&image, column, row),
                if cut { strip } else { tab },
                FADE_END_TOLERANCE,
                &format!("the edge at column {column} with the strip scrolled by {scroll_offset}"),
            );
        }
        for position in [30., TAB_STRIP_WIDTH / 2., TAB_STRIP_WIDTH - 30.] {
            assert_pixel_near(
                pixel_at(&image, column_at(position), row),
                tab,
                CHANNEL_TOLERANCE,
                "a tab keeps its colors away from the edges",
            );
        }
        if cut_at_end {
            let reds = (0..24)
                .map(|step| {
                    pixel_at(&image, column_at(TAB_STRIP_WIDTH - 24. + step as f32), row)[0]
                })
                .collect::<Vec<_>>();
            assert!(
                reds.windows(2).all(|pair| pair[0] >= pair[1]),
                "the tab dissolves gradually towards the edge: {reds:?}"
            );
        }
    }
}

#[test]
fn pixels_island_tab_strip_ends_with_a_frame_colored_line_below_the_pills() {
    let mut cx = headless_app();
    let image = render_island_tab_strip(&mut cx, true);
    let (bar_background, frame_background, strip_height) = cx.update(|cx| {
        let colors = cx.theme().colors();
        (
            colors.editor_background,
            colors.background,
            TabBar::strip_height(true, cx),
        )
    });
    let bar = composite_over(bar_background, CLEAR_CHANNELS);
    let expected_bar = to_pixel(bar);
    let expected_line = to_pixel(composite_over(frame_background, bar));
    assert!(
        !pixels_near(expected_line, expected_bar, CHANNEL_TOLERANCE),
        "the line {expected_line:?} should stand out from the bar {expected_bar:?}"
    );
    let rows = border_rows(&image, strip_height);
    assert!(rows >= 1, "the line is at least one physical pixel thick");
    let column = image.width() / 2;
    for offset in 0..rows {
        assert_pixel_near(
            pixel_at(&image, column, image.height() - 1 - offset),
            expected_line,
            CHANNEL_TOLERANCE,
            "the last rows of the strip are the frame-colored line",
        );
    }
    assert_pixel_near(
        pixel_at(&image, column, image.height() - 1 - rows),
        expected_bar,
        CHANNEL_TOLERANCE,
        "the row above the line is the strip background",
    );
}
