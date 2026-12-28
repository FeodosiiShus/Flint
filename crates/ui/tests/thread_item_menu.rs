#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use std::time::Duration;

use gpui::{Context, Modifiers, Render, TestAppContext, Window, div, px};
use settings::SettingsStore;
use ui::{ThreadItem, prelude::*};

struct Row {
    menu_open: bool,
}

impl Render for Row {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            div()
                .w(px(300.))
                .debug_selector(|| "ROW".into())
                .child(ThreadItem::new("thread", "Weather forecast").menu_open(self.menu_open)),
        )
    }
}

fn hovering_shows_the_tooltip(menu_open: bool, cx: &mut TestAppContext) -> bool {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let (_, cx) = cx.add_window_view(move |_, _| Row { menu_open });
    cx.run_until_parked();
    let row = cx.debug_bounds("ROW").expect("the row is painted");
    cx.simulate_mouse_move(row.center(), None, Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    cx.debug_bounds("thread-item-tooltip").is_some()
}

#[gpui::test]
fn a_hovered_row_shows_its_tooltip(cx: &mut TestAppContext) {
    assert!(hovering_shows_the_tooltip(false, cx));
}

#[gpui::test]
fn a_row_with_an_open_menu_shows_no_tooltip(cx: &mut TestAppContext) {
    assert!(!hovering_shows_the_tooltip(true, cx));
}
