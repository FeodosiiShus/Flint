//! Compares every element of `ui` with its picture in `design/elements`.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use std::sync::Arc;

use gpui::{AssetSource as _, BorrowAppContext as _, KeyBinding, TestAppContext, TestDispatcher};
use settings::{SettingsStore, ThemeName, ThemeSelection};
use theme::LoadThemes;
use ui::utils::design_pictures::assert_design_pictures;

fn compare(theme: &str, folder: &str) {
    let dispatcher = TestDispatcher::new(0);
    let mut cx = TestAppContext::build_with_headless_renderer(
        dispatcher.clone(),
        None,
        gpui_platform::current_text_system(),
        Arc::new(assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        assets::Assets
            .load_fonts(cx)
            .expect("the bundled fonts load");
        let settings = SettingsStore::new(cx, &settings::default_settings());
        cx.set_global(settings);
        theme_settings::init(LoadThemes::JustBase, cx);
        let themes = theme::ThemeRegistry::global(cx);
        for family in ["themes/eva/eva.json", "themes/one/one.json"] {
            let family = assets::Assets
                .load(family)
                .expect("the asset source answers")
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
        // The keys that menus show are looked up by the action of a row.
        cx.bind_keys([
            KeyBinding::new("enter", menu::SelectFirst, None),
            KeyBinding::new("ctrl-w", menu::SelectLast, None),
            KeyBinding::new("ctrl-shift-t", menu::SecondaryConfirm, None),
        ]);
        component::init();
    });
    let elements = component::components().sorted_components();
    assert_design_pictures(elements, folder, &mut cx);
    cx.quit();
    cx.run_until_parked();
    drop(cx);
    dispatcher.drain_tasks();
}

#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "the tolerance for the font smoothing of macOS has to be measured, see design/refactoring.md"
)]
fn elements_look_like_their_design_in_the_dark_theme() {
    compare("Eva Dark", "dark");
}

#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "the tolerance for the font smoothing of macOS has to be measured, see design/refactoring.md"
)]
fn elements_look_like_their_design_in_the_light_theme() {
    compare("One Light", "light");
}
