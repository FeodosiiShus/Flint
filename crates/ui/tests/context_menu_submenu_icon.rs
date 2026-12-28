#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use gpui::{TestAppContext, px};
use settings::SettingsStore;
use ui::{ContextMenu, IconName};

#[gpui::test]
fn a_submenu_row_icon_is_the_entry_icon_size(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let (_menu, cx) = cx.add_window_view(|window, cx| {
        ContextMenu::new(window, cx, |menu, _, _| {
            menu.submenu_with_icon("More", IconName::Check, |menu, _, _| menu)
                .entry("Other", None, |_, _| {})
        })
    });
    cx.run_until_parked();
    let icon = cx
        .debug_bounds("SUBMENU_ICON")
        .expect("the submenu icon is painted");
    assert_eq!(icon.size.width, px(16.));
    assert_eq!(icon.size.height, px(16.));
}
