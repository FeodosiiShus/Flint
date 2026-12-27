//! Keys on the selected row of a list are easier to read than on the others.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use std::sync::Arc;

use gpui::{
    AssetSource as _, BorrowAppContext as _, Context, IntoElement, KeybindingKeystroke, Keystroke,
    ParentElement as _, Render, Styled as _, TestAppContext, TestDispatcher, VisualTestContext,
    Window, div, px, size,
};
use image::RgbaImage;
use settings::{SettingsStore, ThemeName, ThemeSelection};
use theme::LoadThemes;
use ui::{
    ActiveTheme as _, KeyBinding, ListItem, PlatformStyle, StyledSurface as _, Toggleable as _,
};

const ROW_HEIGHT: u32 = 28;
const OTHER: u32 = 0;
const SELECTED: u32 = 1;
/// What WCAG asks for text of this size.
const READABLE: f32 = 4.5;
const THEMES: [&str; 2] = ["Eva Dark", "One Light"];

struct Rows;

impl Render for Rows {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(15.));
        let row = |id: &'static str, selected| {
            let keystroke = Keystroke::parse("alt-cmd-p").expect("the keystroke is valid");
            ListItem::new(id).toggle_state(selected).end_slot(
                KeyBinding::from_keystrokes(
                    [KeybindingKeystroke::from_keystroke(keystroke)].into(),
                    false,
                )
                .platform_style(PlatformStyle::Mac),
            )
        };
        div()
            .size_full()
            .bg(cx.theme().colors().editor_background)
            .child(
                div()
                    .size_full()
                    .popup_surface(cx)
                    .p_0()
                    .child(row("other", false))
                    .child(row("selected", true)),
            )
    }
}

fn draw(theme: &str, reduce_transparency: bool) -> RgbaImage {
    let dispatcher = TestDispatcher::new(0);
    let mut cx = TestAppContext::build_with_headless_renderer(
        dispatcher.clone(),
        None,
        gpui_platform::current_text_system(),
        Arc::new(assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.set_reduce_transparency(reduce_transparency);
    cx.update(|cx| {
        assets::Assets.load_fonts(cx).expect("the fonts load");
        let settings = SettingsStore::new(cx, &settings::default_settings());
        cx.set_global(settings);
        theme_settings::init(LoadThemes::JustBase, cx);
        let themes = theme::ThemeRegistry::global(cx);
        for family in ["themes/eva/eva.json", "themes/one/one.json"] {
            let family = assets::Assets
                .load(family)
                .expect("the assets answer")
                .expect("the theme is bundled");
            theme_settings::load_user_theme(&themes, &family).expect("the theme parses");
        }
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.theme.theme =
                    Some(ThemeSelection::Static(ThemeName(theme.to_string().into())));
            });
        });
        theme_settings::reload_theme(cx);
    });
    let window = cx.open_window(size(px(200.), px(2. * ROW_HEIGHT as f32)), |_, _| Rows);
    let mut window = VisualTestContext::from_window(window.into(), &mut cx);
    window.run_until_parked();
    let picture = window.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        window
            .render_to_image()
            .expect("the headless renderer captures the window")
    });
    window.update(|window, _| window.remove_window());
    drop(window);
    cx.quit();
    cx.run_until_parked();
    drop(cx);
    dispatcher.drain_tasks();
    picture
}

fn luminance(color: [u8; 3]) -> f32 {
    let channel = |value: u8| {
        let value = f32::from(value) / 255.;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color[0]) + 0.7152 * channel(color[1]) + 0.0722 * channel(color[2])
}

fn contrast(first: [u8; 3], second: [u8; 3]) -> f32 {
    let (first, second) = (luminance(first), luminance(second));
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

/// The strongest contrast of a pixel of `row` with the row itself.
fn drawn_contrast(picture: &RgbaImage, row: u32) -> f32 {
    let scale = picture.height() / (2 * ROW_HEIGHT);
    let pixel = |x: u32, y: u32| {
        let [red, green, blue, _] = picture.get_pixel(x, y).0;
        [red, green, blue]
    };
    let top = row * ROW_HEIGHT * scale;
    let background = pixel(picture.width() / 2, top + ROW_HEIGHT * scale / 2);
    (picture.width() / 2..picture.width() - 12 * scale)
        .flat_map(|x| (top + 6 * scale..top + 22 * scale).map(move |y| (x, y)))
        .map(|(x, y)| contrast(pixel(x, y), background))
        .fold(1., f32::max)
}

#[test]
fn keys_on_the_selected_row_of_a_menu_can_be_read() {
    for theme in THEMES {
        let contrast = drawn_contrast(&draw(theme, false), SELECTED);
        assert!(contrast >= READABLE, "{theme}: {contrast}");
    }
}

#[test]
fn keys_on_the_selected_row_can_be_read_with_reduce_transparency() {
    for theme in THEMES {
        let contrast = drawn_contrast(&draw(theme, true), SELECTED);
        assert!(contrast >= READABLE, "{theme}: {contrast}");
    }
}

#[test]
fn keys_on_the_other_rows_stay_quiet() {
    for theme in THEMES {
        let picture = draw(theme, false);
        let (other, selected) = (
            drawn_contrast(&picture, OTHER),
            drawn_contrast(&picture, SELECTED),
        );
        assert!(other < selected, "{theme}: {other}, selected {selected}");
    }
}
