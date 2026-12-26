#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
use gpui::{
    AppContext as _, Context, HeadlessAppContext, Hsla, InteractiveElement as _, IntoElement,
    NoopTextSystem, ParentElement, Pixels, Render, Rgba, ScrollHandle, Size,
    StatefulInteractiveElement as _, Styled, Window, div, point, px, size,
};
use image::RgbaImage;
use settings::SettingsStore;
use std::sync::Arc;
use theme::LoadThemes;
use ui::{ActiveTheme, PillTab, TabBar, Toggleable};

const TAB_STRIP_WIDTH: f32 = 200.;
const TAB_LABEL_WIDTH: f32 = 48.;
const CHANNEL_TOLERANCE: u8 = 2;
const FADE_END_TOLERANCE: u8 = 12;
const SCROLLED_TAB_STRIP_HEIGHT: f32 = 42.;
const CLEAR_CHANNELS: [f32; 3] = [0.; 3];

struct FileTabStrip;

impl Render for FileTabStrip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            TabBar::new("tab_bar").islands(true).child(
                PillTab::new("selected_tab")
                    .toggle_state(true)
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

fn find_pill(image: &RgbaImage, bar: [u8; 3]) -> PillBounds {
    let differs_from_bar =
        |column: u32, row: u32| !pixels_near(pixel_at(image, column, row), bar, CHANNEL_TOLERANCE);
    let middle_row = image.height() / 2;
    let left = (0..image.width())
        .find(|&column| differs_from_bar(column, middle_row))
        .expect("the pill should cross the middle row of the tab bar");
    let right = (0..image.width())
        .rev()
        .find(|&column| differs_from_bar(column, middle_row))
        .expect("the pill should have a right edge");
    let center_column = (left + right) / 2;
    let top = (0..image.height())
        .find(|&row| differs_from_bar(center_column, row))
        .expect("the pill should have a top edge");
    let bottom = (0..image.height())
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
fn pixels_the_open_file_tab_is_a_filled_pill_without_an_outline_or_a_line_below() {
    let mut cx = headless_app();
    let strip_height = cx.update(|cx| TabBar::strip_height(true, cx));
    let image = render_view(
        &mut cx,
        size(px(TAB_STRIP_WIDTH), strip_height),
        FileTabStrip,
    );
    let (bar_background, open_fill) = cx.update(|cx| {
        (
            cx.theme().colors().editor_background,
            ui::window_fills(cx).open,
        )
    });
    let bar = composite_over(bar_background, CLEAR_CHANNELS);
    let expected_bar = to_pixel(bar);
    let expected_fill = to_pixel(composite_over(open_fill, bar));
    let scale = image.height() as f32 / f32::from(strip_height);

    let pill = find_pill(&image, expected_bar);
    let height = (pill.bottom - pill.top + 1) as f32;
    assert!((height - f32::from(ui::PILL_TAB_HEIGHT) * scale).abs() <= 1.);
    assert!((pill.left as f32 - f32::from(ui::SIDEBAR_INSET) * scale).abs() <= 1.);
    for row in [pill.top, pill.center_row(), pill.bottom] {
        assert_pixel_near(
            pixel_at(&image, pill.center_column(), row),
            expected_fill,
            CHANNEL_TOLERANCE,
            "the pill has one fill from edge to edge",
        );
    }
    for row in [0, image.height() - 1] {
        assert_pixel_near(
            pixel_at(&image, image.width() / 2, row),
            expected_bar,
            CHANNEL_TOLERANCE,
            "the strip has no line",
        );
    }
}

#[test]
fn pixels_tabs_cut_by_the_strip_edges_fade_into_the_strip() {
    for (scroll_offset, cut_at_start, cut_at_end) in [
        (0., false, true),
        (-50., true, true),
        // The row is 16 px narrower than the bar, so its end is this far.
        (-116., true, false),
        (-266., true, false),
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
        // The tabs end 8 px before the edges of the row.
        let inset = column_at(f32::from(ui::SIDEBAR_INSET));
        for (column, cut) in [
            (inset, cut_at_start),
            (image.width() - 1 - inset, cut_at_end),
        ] {
            assert_pixel_near(
                pixel_at(&image, column, row),
                if cut { strip } else { tab },
                FADE_END_TOLERANCE,
                &format!("the edge at column {column} with the strip scrolled by {scroll_offset}"),
            );
        }
        for position in [40., TAB_STRIP_WIDTH / 2., TAB_STRIP_WIDTH - 40.] {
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
                    let end = TAB_STRIP_WIDTH - f32::from(ui::SIDEBAR_INSET);
                    pixel_at(&image, column_at(end - 24. + step as f32), row)[0]
                })
                .collect::<Vec<_>>();
            assert!(
                reds.windows(2).all(|pair| pair[0] >= pair[1]),
                "the tab dissolves gradually towards the edge: {reds:?}"
            );
        }
    }
}
