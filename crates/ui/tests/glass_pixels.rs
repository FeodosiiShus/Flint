//! Renders the standard surfaces with the headless renderer over a code-like backdrop — a dark
//! editor background with bright syntax-coloured runs — to check the Liquid Glass material:
//! popup text stays readable over bright code while the backdrop shows through muted. The
//! window frame's own glass and islands are rendered over a background picture.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use gpui::{
    AnyElement, App, AppContext as _, Context, Corners, Div, HeadlessAppContext,
    InteractiveElement as _, IntoElement, Modifiers, NoopTextSystem, ParentElement, Render,
    RenderImage, Rgba, Styled, TestAppContext, TestDispatcher, VisualTestContext, Window, div,
    point, px, size,
};
use image::RgbaImage;
use settings::SettingsStore;
use std::sync::Arc;
use theme::LoadThemes;
use ui::{
    ActiveTheme, BackgroundImageAlignment, BackgroundImageLayers, BackgroundImageMode,
    BackgroundImagePaintLayer, DialogWidth, GLASS_RADIUS_MEDIUM, GLASS_TINT, StyledSurface,
    ToolbarWidgetColors, WindowBackgroundImages, frame_control_layer, frame_glass_layer,
    frame_image_layer, frame_image_opacity, island, island_cover_layer,
};

const WINDOW_SIZE: f32 = 300.;
const SURFACE_ORIGIN: f32 = 60.;
const SURFACE_SIZE: f32 = 160.;
const ROW_STEP: f32 = 16.;
const ROW_TOP: f32 = 10.;
const BAR_HEIGHT: f32 = 8.;
const RUN_GAP: f32 = 16.;

/// One-Dark-like syntax colours for the text-like runs behind the surface.
const RUN_COLORS: [u32; 6] = [0xe5c07b, 0x61afef, 0x98c379, 0xc678dd, 0xe06c75, 0x56b6c2];
const RUN_WIDTHS: [f32; 4] = [96., 56., 120., 40.];

/// A simulated popup row: theme foreground painted over the glass, like glyphs would be.
const TEXT_BAR_TOP: f32 = 70.;
const TEXT_BAR_LEFT: f32 = 30.;
const TEXT_BAR_WIDTH: f32 = 100.;
const TEXT_BAR_HEIGHT: f32 = 8.;

const PICTURE_SIDE: u32 = 300;
const BLURRED_PICTURE_SIDE: u32 = PICTURE_SIDE / 4;
const STRIPE_PERIOD: u32 = 4;
const STRIPE_MEAN: u8 = 128;
const PICTURE_OPACITY: f32 = 0.5;
const PICTURE_TOLERANCE: f32 = 8. / 255.;
const DARK_STRIPE_POINT: (f32, f32) = (140.5, 140.5);
const LIGHT_STRIPE_POINT: (f32, f32) = (142.5, 140.5);

const CONTROL_WIDTH: f32 = 120.;
const CONTROL_HEIGHT: f32 = 30.;
const CONTROL_GROUP: &str = "title-bar-control";
const CONTROL_POINT: (f32, f32) = (
    SURFACE_ORIGIN + CONTROL_WIDTH / 2.,
    SURFACE_ORIGIN + CONTROL_HEIGHT / 2.,
);

const SCROLLED_ROW_HEIGHT: f32 = 40.;
const STICKY_HEADER_HEIGHT: f32 = 20.;

#[derive(Clone, Copy, Debug)]
enum Surface {
    Popup,
    Dialog,
    Balloon,
    Tooltip,
    PopupFilledWithPanelColour,
    PopupKeepingItsFill,
    FadedPopup(f32),
}

struct SurfaceOverCode {
    surface: Option<Surface>,
    backdrop: Option<u32>,
}

fn code_runs() -> Vec<Div> {
    let mut runs = Vec::new();
    let mut row = 0;
    let mut y = ROW_TOP;
    while y + BAR_HEIGHT <= WINDOW_SIZE {
        let mut x = if row % 2 == 0 { 12. } else { 28. };
        let mut run = 0;
        while x < WINDOW_SIZE {
            let width = RUN_WIDTHS[(row + run) % RUN_WIDTHS.len()].min(WINDOW_SIZE - x);
            let color = RUN_COLORS[(row + run) % RUN_COLORS.len()];
            runs.push(
                div()
                    .absolute()
                    .top(px(y))
                    .left(px(x))
                    .w(px(width))
                    .h(px(BAR_HEIGHT))
                    .bg(gpui::rgb(color)),
            );
            x += width + RUN_GAP;
            run += 1;
        }
        y += ROW_STEP;
        row += 1;
    }
    runs
}

impl Render for SurfaceOverCode {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor_background = cx.theme().colors().editor_background;
        let mut children = if self.backdrop.is_some() {
            Vec::new()
        } else {
            code_runs()
        };
        if let Some(surface) = self.surface {
            let foreground = cx.theme().colors().text;
            let element = div()
                .absolute()
                .top(px(SURFACE_ORIGIN))
                .left(px(SURFACE_ORIGIN))
                .size(px(SURFACE_SIZE));
            let element = match surface {
                Surface::Popup => element.popup_surface(cx),
                Surface::Dialog => element
                    .dialog_surface(DialogWidth::Small, window, cx)
                    .w(px(SURFACE_SIZE)),
                Surface::Balloon => element.balloon_surface(cx),
                Surface::Tooltip => element.tooltip_surface(cx),
                Surface::PopupFilledWithPanelColour => element.popup_surface(cx).child(
                    div()
                        .absolute()
                        .size_full()
                        .bg(cx.theme().colors().panel_background),
                ),
                Surface::PopupKeepingItsFill => element.popup_surface(cx).child(
                    div()
                        .absolute()
                        .size_full()
                        .bg(cx.theme().colors().panel_background)
                        .keep_glass_fill(),
                ),
                Surface::FadedPopup(opacity) => element.popup_surface(cx).opacity(opacity),
            };
            children.push(
                element.child(
                    div()
                        .absolute()
                        .top(px(TEXT_BAR_TOP))
                        .left(px(TEXT_BAR_LEFT))
                        .w(px(TEXT_BAR_WIDTH))
                        .h(px(TEXT_BAR_HEIGHT))
                        .bg(foreground),
                ),
            );
        }
        let background = match self.backdrop {
            Some(color) => gpui::rgb(color).into(),
            None => editor_background,
        };
        div()
            .size_full()
            .relative()
            .bg(background)
            .children(children)
    }
}

#[derive(Clone, Copy)]
enum FrameContent {
    StaticGlass,
    LiveGlass,
    Control,
    Island,
    CoveredIsland,
}

struct Frame(FrameContent);

fn placed(width: f32, height: f32) -> Div {
    div()
        .absolute()
        .top(px(SURFACE_ORIGIN))
        .left(px(SURFACE_ORIGIN))
        .w(px(width))
        .h(px(height))
}

fn scrolled_content_under_a_cover(cx: &App) -> Div {
    let row = |height: f32| div().absolute().top_0().left_0().w_full().h(px(height));
    div()
        .relative()
        .size_full()
        .uncovered_surface(cx)
        .child(row(SCROLLED_ROW_HEIGHT).bg(gpui::red()))
        .child(row(STICKY_HEADER_HEIGHT).child(island_cover_layer()))
}

impl Render for Frame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let surface = cx.theme().colors().elevated_surface_background;
        let frame = div()
            .size_full()
            .relative()
            .bg(cx.theme().colors().background);
        let content: AnyElement = match self.0 {
            FrameContent::StaticGlass => placed(SURFACE_SIZE, SURFACE_SIZE)
                .child(frame_glass_layer(surface, px(0.)))
                .into_any_element(),
            FrameContent::LiveGlass => placed(SURFACE_SIZE, SURFACE_SIZE)
                .bar_surface(surface, cx)
                .into_any_element(),
            FrameContent::Control => placed(CONTROL_WIDTH, CONTROL_HEIGHT)
                .rounded(GLASS_RADIUS_MEDIUM)
                .group(CONTROL_GROUP)
                .child(frame_control_layer(CONTROL_GROUP.into(), false, cx))
                .into_any_element(),
            FrameContent::Island => placed(SURFACE_SIZE, SURFACE_SIZE)
                .child(island(div(), cx))
                .into_any_element(),
            FrameContent::CoveredIsland => placed(SURFACE_SIZE, SURFACE_SIZE)
                .child(island(scrolled_content_under_a_cover(cx), cx))
                .into_any_element(),
        };
        let paints_frame_picture = matches!(
            self.0,
            FrameContent::StaticGlass | FrameContent::LiveGlass | FrameContent::Control
        );
        if paints_frame_picture {
            frame
                .child(frame_image_layer(Corners::default()))
                .child(content)
        } else {
            frame.child(content)
        }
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
    cx.run_until_parked();
    cx
}

fn frame_app() -> TestAppContext {
    let cx = TestAppContext::build_with_headless_renderer(
        TestDispatcher::new(0),
        None,
        Arc::new(NoopTextSystem::new()),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(LoadThemes::JustBase, cx);
    });
    cx.run_until_parked();
    cx
}

fn finish(cx: TestAppContext) {
    cx.quit();
    cx.run_until_parked();
}

fn render_image(picture: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![image::Frame::new(picture)]))
}

fn striped_picture() -> (Arc<RenderImage>, Arc<RenderImage>) {
    let stripes = RgbaImage::from_fn(PICTURE_SIDE, PICTURE_SIDE, |column, _| {
        let shade = if column % STRIPE_PERIOD < STRIPE_PERIOD / 2 {
            0
        } else {
            u8::MAX
        };
        image::Rgba([shade, shade, shade, u8::MAX])
    });
    let mean = RgbaImage::from_pixel(
        BLURRED_PICTURE_SIDE,
        BLURRED_PICTURE_SIDE,
        image::Rgba([STRIPE_MEAN, STRIPE_MEAN, STRIPE_MEAN, u8::MAX]),
    );
    (render_image(stripes), render_image(mean))
}

fn blue_picture() -> (Arc<RenderImage>, Arc<RenderImage>) {
    let blue_in_bgra = image::Rgba([u8::MAX, 0, 0, u8::MAX]);
    (
        render_image(RgbaImage::from_pixel(
            PICTURE_SIDE,
            PICTURE_SIDE,
            blue_in_bgra,
        )),
        render_image(RgbaImage::from_pixel(
            BLURRED_PICTURE_SIDE,
            BLURRED_PICTURE_SIDE,
            blue_in_bgra,
        )),
    )
}

fn open_frame(
    cx: &mut TestAppContext,
    content: FrameContent,
    (image, blurred): (Arc<RenderImage>, Arc<RenderImage>),
) -> VisualTestContext {
    let images = WindowBackgroundImages {
        editor_and_tools: Some(BackgroundImagePaintLayer {
            image,
            blurred,
            opacity: PICTURE_OPACITY,
            mode: BackgroundImageMode::Plain,
            alignment: BackgroundImageAlignment::TopLeft,
        }),
        empty_frame: None,
    };
    let window = cx.open_window(size(px(WINDOW_SIZE), px(WINDOW_SIZE)), |window, cx| {
        BackgroundImageLayers::set_window(window.window_handle().window_id(), images, cx);
        Frame(content)
    });
    let window = VisualTestContext::from_window(window.into(), cx);
    window.run_until_parked();
    window
}

fn capture(window: &mut VisualTestContext) -> RgbaImage {
    window
        .update(|window, cx| {
            window.draw(cx).clear(cx);
            window.render_to_image()
        })
        .expect("headless renderer should capture the window")
}

fn pixel_of_window(image: &RgbaImage, (x, y): (f32, f32)) -> [f32; 3] {
    pixel(image, x, y, image.width() as f32 / WINDOW_SIZE)
}

fn rgb_channels(color: gpui::Hsla) -> [f32; 3] {
    let color = Rgba::from(color);
    [color.r, color.g, color.b]
}

fn mix(top: [f32; 3], bottom: [f32; 3], coverage: f32) -> [f32; 3] {
    std::array::from_fn(|index| top[index] * coverage + bottom[index] * (1. - coverage))
}

fn render(surface: Option<Surface>) -> (RgbaImage, f32, [f32; 3], [f32; 3]) {
    render_over(surface, None)
}

fn render_over(
    surface: Option<Surface>,
    backdrop: Option<u32>,
) -> (RgbaImage, f32, [f32; 3], [f32; 3]) {
    let mut cx = headless_app();
    let (surface_color, foreground) = cx.update(|cx| {
        let colors = cx.theme().colors();
        let surface = Rgba::from(colors.elevated_surface_background);
        let text = Rgba::from(colors.text);
        ([surface.r, surface.g, surface.b], [text.r, text.g, text.b])
    });
    let window = cx
        .open_window(size(px(WINDOW_SIZE), px(WINDOW_SIZE)), |_, cx| {
            cx.new(|_| SurfaceOverCode { surface, backdrop })
        })
        .expect("headless window should open");
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
        .expect("window should draw");
    let image = cx
        .capture_screenshot(window.into())
        .expect("headless renderer should capture the window");
    save_for_inspection(&image, surface);
    let scale = image.height() as f32 / WINDOW_SIZE;
    (image, scale, surface_color, foreground)
}

/// Writes the rendered surface as a PNG when `FLINT_UI_SCREENSHOTS` names a directory, so the
/// glass can be inspected on a Mac without opening the app.
fn save_for_inspection(image: &RgbaImage, surface: Option<Surface>) {
    let Ok(directory) = std::env::var("FLINT_UI_SCREENSHOTS") else {
        return;
    };
    std::fs::create_dir_all(&directory).expect("the screenshot directory should be writable");
    let name = match surface {
        Some(surface) => format!("glass-{surface:?}.png"),
        None => "glass-code-backdrop.png".to_string(),
    };
    let path = std::path::Path::new(&directory).join(name);
    image
        .save(&path)
        .expect("the rendered surface should be saved as a PNG");
}

fn pixel(image: &RgbaImage, x: f32, y: f32, scale: f32) -> [f32; 3] {
    let [red, green, blue, _] = image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
    [red, green, blue].map(|channel| channel as f32 / 255.)
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b).abs())
        .fold(0., f32::max)
}

fn luminance(rgb: [f32; 3]) -> f32 {
    let linear = rgb.map(|channel| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
}

fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (lighter, darker) = if luminance(a) >= luminance(b) {
        (a, b)
    } else {
        (b, a)
    };
    (luminance(lighter) + 0.05) / (luminance(darker) + 0.05)
}

/// A point inside the surface over a bright syntax run, next to the simulated text row.
fn bleed_point() -> (f32, f32) {
    // Row 8 starts at y 138 with bars 12..108, 124..180, 196..300: (152, 142) sits in the
    // middle of its second run, below the text bar (which ends at y 138).
    (152., 142.)
}

fn text_point() -> (f32, f32) {
    (
        SURFACE_ORIGIN + TEXT_BAR_LEFT + TEXT_BAR_WIDTH / 2.,
        SURFACE_ORIGIN + TEXT_BAR_TOP + TEXT_BAR_HEIGHT / 2.,
    )
}

#[test]
fn pixels_glass_surfaces_keep_text_readable_and_mute_the_code_behind_them() {
    let (bare, bare_scale, _, _) = render(None);
    let (bleed_x, bleed_y) = bleed_point();
    let (text_x, text_y) = text_point();
    let bright = pixel(&bare, bleed_x, bleed_y, bare_scale);
    assert!(
        bright.iter().fold(0f32, |max, channel| max.max(*channel)) > 0.6,
        "the bleed point hits a bright syntax run outside the glass: {bright:?}"
    );

    for surface in [Surface::Popup, Surface::Dialog, Surface::Balloon] {
        let (image, scale, surface_color, foreground) = render(Some(surface));

        let text = pixel(&image, text_x, text_y, scale);
        assert!(
            distance(text, foreground) < 0.05,
            "the {surface:?} row paints its text in the theme foreground over the glass: {text:?} vs {foreground:?}"
        );

        let muted = pixel(&image, bleed_x, bleed_y, scale);
        assert!(
            distance(muted, bright) > 0.25,
            "the {surface:?} mutes the bright run behind it: {muted:?} vs {bright:?}"
        );
        assert!(
            distance(muted, surface_color) < 0.3,
            "the {surface:?} pulls the backdrop toward the surface colour: {muted:?} vs {surface_color:?}"
        );
        assert!(
            contrast(foreground, muted) >= 4.,
            "the {surface:?} keeps popup text readable over bright code: {foreground:?} on {muted:?}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn pixels_dark_macos_glass_surfaces_show_the_backdrop_through_them() {
    let (x, y) = bleed_point();
    for surface in [Surface::Popup, Surface::Dialog, Surface::Balloon] {
        let (over_white, white_scale, _, _) = render_over(Some(surface), Some(0xffffff));
        let (over_black, black_scale, _, _) = render_over(Some(surface), Some(0x000000));
        let bleed = distance(
            pixel(&over_white, x, y, white_scale),
            pixel(&over_black, x, y, black_scale),
        );
        assert!(
            bleed > 0.15,
            "the {surface:?} shows the backdrop through dark macOS glass: {bleed} between white and black"
        );
    }
}

#[test]
fn pixels_a_glass_surface_leaves_the_fills_of_its_content_transparent() {
    let (plain, plain_scale, _, _) = render(Some(Surface::Popup));
    let (filled, filled_scale, _, _) = render(Some(Surface::PopupFilledWithPanelColour));
    let (kept, kept_scale, _, _) = render(Some(Surface::PopupKeepingItsFill));
    let panel = {
        let mut cx = headless_app();
        cx.update(|cx| {
            let panel = Rgba::from(cx.theme().colors().panel_background);
            [panel.r, panel.g, panel.b]
        })
    };
    let (x, y) = bleed_point();

    assert!(
        distance(
            pixel(&filled, x, y, filled_scale),
            pixel(&plain, x, y, plain_scale)
        ) < 0.02,
        "a component that fills its area with the panel colour does not cover the glass, \
         without knowing it lies on glass"
    );
    assert!(
        distance(pixel(&kept, x, y, kept_scale), panel) < 0.03,
        "a fill that hides what lies behind it keeps its colour when it says so"
    );
}

#[test]
fn pixels_a_glass_surface_fades_with_its_content() {
    let (bare, bare_scale, _, _) = render(None);
    let (bleed_x, bleed_y) = bleed_point();
    let behind = pixel(&bare, bleed_x, bleed_y, bare_scale);

    let (hidden, hidden_scale, _, _) = render(Some(Surface::FadedPopup(0.)));
    assert!(
        distance(pixel(&hidden, bleed_x, bleed_y, hidden_scale), behind) < 0.02,
        "a surface held back with an opacity of 0 leaves the backdrop as it was, without a \
         blurred patch where its glass would be"
    );

    let (half, half_scale, _, _) = render(Some(Surface::FadedPopup(0.5)));
    let (shown, shown_scale, _, _) = render(Some(Surface::Popup));
    let half_way = distance(pixel(&half, bleed_x, bleed_y, half_scale), behind);
    let full = distance(pixel(&shown, bleed_x, bleed_y, shown_scale), behind);
    assert!(
        half_way > 0.05 && half_way < full,
        "a surface at half opacity shows part of its glass: {half_way} against {full}"
    );
}

#[test]
fn pixels_tooltips_stay_opaque_like_the_macos_tooltip_material() {
    let (image, scale, surface_color, _) = render(Some(Surface::Tooltip));
    let center = SURFACE_ORIGIN + SURFACE_SIZE / 2.;
    for offset in [0., ROW_STEP] {
        let inside = pixel(&image, center + offset, center, scale);
        assert!(
            distance(inside, surface_color) < 0.02,
            "the tooltip covers the code completely: {inside:?} vs {surface_color:?}"
        );
    }
}

#[test]
fn pixels_static_frame_glass_shows_the_blurred_tinted_picture_without_a_backdrop() {
    let mut cx = frame_app();
    let (background, surface) = cx.update(|cx| {
        let colors = cx.theme().colors();
        (
            rgb_channels(colors.background),
            rgb_channels(colors.elevated_surface_background),
        )
    });
    let mut window = open_frame(&mut cx, FrameContent::StaticGlass, striped_picture());
    let image = capture(&mut window);
    let backdrops = window.update(|window, _| window.painted_backdrops());
    assert!(
        backdrops.is_empty(),
        "nothing is blurred live: {backdrops:?}"
    );

    let mean = [STRIPE_MEAN as f32 / 255.; 3];
    let frame = mix(mean, background, frame_image_opacity(PICTURE_OPACITY));
    let expected = mix(surface, frame, GLASS_TINT);
    for position in [DARK_STRIPE_POINT, LIGHT_STRIPE_POINT] {
        let actual = pixel_of_window(&image, position);
        assert!(
            distance(actual, expected) < PICTURE_TOLERANCE,
            "at {position:?}: {actual:?}, expected {expected:?}"
        );
    }
    finish(cx);
}

#[test]
fn pixels_static_frame_glass_matches_live_glass_over_the_same_frame() {
    let mut cx = frame_app();
    let mut static_window = open_frame(&mut cx, FrameContent::StaticGlass, striped_picture());
    let static_image = capture(&mut static_window);
    let mut live_window = open_frame(&mut cx, FrameContent::LiveGlass, striped_picture());
    let live_image = capture(&mut live_window);
    let backdrops = live_window.update(|window, _| window.painted_backdrops());
    assert_eq!(backdrops.len(), 1, "the live glass blurs: {backdrops:?}");

    for position in [DARK_STRIPE_POINT, LIGHT_STRIPE_POINT] {
        let painted = pixel_of_window(&static_image, position);
        let blurred = pixel_of_window(&live_image, position);
        assert!(
            distance(painted, blurred) < PICTURE_TOLERANCE,
            "at {position:?}: static {painted:?}, live {blurred:?}"
        );
    }
    finish(cx);
}

#[test]
fn pixels_a_title_bar_control_brightens_under_the_pointer() {
    let mut cx = frame_app();
    let mut window = open_frame(&mut cx, FrameContent::Control, striped_picture());
    let rest = pixel_of_window(&capture(&mut window), CONTROL_POINT);

    window.simulate_mouse_move(
        point(px(CONTROL_POINT.0), px(CONTROL_POINT.1)),
        None,
        Modifiers::none(),
    );
    window.run_until_parked();
    let hovered = pixel_of_window(&capture(&mut window), CONTROL_POINT);
    assert!(
        luminance(hovered) > luminance(rest),
        "hovered {hovered:?}, at rest {rest:?}"
    );

    window.simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::none());
    window.run_until_parked();
    let left = pixel_of_window(&capture(&mut window), CONTROL_POINT);
    assert!(
        distance(left, rest) < 0.01,
        "the control returns to rest: {left:?} vs {rest:?}"
    );
    finish(cx);
}

#[test]
fn pixels_a_title_bar_control_is_opaque_with_reduce_transparency() {
    let mut cx = frame_app();
    cx.set_reduce_transparency(true);
    let rest_fill = cx.update(|cx| rgb_channels(ToolbarWidgetColors::current(cx).rest));
    let mut window = open_frame(&mut cx, FrameContent::Control, striped_picture());
    let image = capture(&mut window);

    for offset in [0., 2.] {
        let actual = pixel_of_window(&image, (CONTROL_POINT.0 + offset, CONTROL_POINT.1));
        assert!(
            distance(actual, rest_fill) < 0.01,
            "the picture behind the control is hidden: {actual:?} vs {rest_fill:?}"
        );
    }
    finish(cx);
}

#[test]
fn pixels_an_island_shows_the_picture_at_the_users_opacity_inside_its_corners() {
    let mut cx = frame_app();
    let (background, editor_background) = cx.update(|cx| {
        let colors = cx.theme().colors();
        (
            rgb_channels(colors.background),
            rgb_channels(colors.editor_background),
        )
    });
    let mut window = open_frame(&mut cx, FrameContent::Island, blue_picture());
    let image = capture(&mut window);

    let center = SURFACE_ORIGIN + SURFACE_SIZE / 2.;
    let expected = mix([0., 0., 1.], editor_background, PICTURE_OPACITY);
    let actual = pixel_of_window(&image, (center, center));
    assert!(
        distance(actual, expected) < PICTURE_TOLERANCE,
        "the island shows the picture: {actual:?}, expected {expected:?}"
    );
    let near_edge = SURFACE_ORIGIN + SURFACE_SIZE - 0.5;
    for corner in [
        (SURFACE_ORIGIN + 0.5, SURFACE_ORIGIN + 0.5),
        (near_edge, SURFACE_ORIGIN + 0.5),
        (SURFACE_ORIGIN + 0.5, near_edge),
        (near_edge, near_edge),
    ] {
        let actual = pixel_of_window(&image, corner);
        assert!(
            distance(actual, background) < 0.02,
            "the corner at {corner:?} shows the frame: {actual:?} vs {background:?}"
        );
    }
    finish(cx);
}

#[test]
fn pixels_an_island_cover_hides_what_scrolls_under_it_on_an_uncovered_surface() {
    let mut cx = frame_app();
    let mut window = open_frame(&mut cx, FrameContent::CoveredIsland, blue_picture());
    let image = capture(&mut window);

    let column = SURFACE_ORIGIN + SURFACE_SIZE / 2.;
    let island = pixel_of_window(&image, (column, SURFACE_ORIGIN + SURFACE_SIZE / 2.));
    let covered = pixel_of_window(&image, (column, SURFACE_ORIGIN + STICKY_HEADER_HEIGHT / 2.));
    let below_cover = pixel_of_window(
        &image,
        (
            column,
            SURFACE_ORIGIN + (STICKY_HEADER_HEIGHT + SCROLLED_ROW_HEIGHT) / 2.,
        ),
    );
    assert!(
        distance(covered, island) < 0.02,
        "the cover looks like the island around it: {covered:?} vs {island:?}"
    );
    assert!(
        distance(below_cover, [1., 0., 0.]) < 0.02,
        "the row below the cover still shows: {below_cover:?}"
    );
    finish(cx);
}
