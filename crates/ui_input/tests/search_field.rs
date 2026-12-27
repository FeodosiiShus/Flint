//! The search form of `InputField`, with the editor the app puts into it.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use gpui::{
    AppContext as _, Context, Entity, Focusable as _, IntoElement, Modifiers, ParentElement as _,
    Render, Styled as _, TestAppContext, VisualTestContext, Window, div, px,
};
use settings::SettingsStore;
use ui_input::InputField;

const CROSS: &str = "CLOSE_BUTTON-clear-search";

struct Probe {
    field: Entity<InputField>,
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(400.)).child(self.field.clone())
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<InputField>, &mut VisualTestContext) {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
    });
    let (probe, cx) = cx.add_window_view(|window, cx| Probe {
        field: cx.new(|cx| InputField::new(window, cx, "Search…").search()),
    });
    let field = probe.read_with(cx, |probe, _| probe.field.clone());
    cx.update(|window, cx| {
        let focus = field.focus_handle(cx);
        window.focus(&focus, cx);
    });
    cx.run_until_parked();
    (field, cx)
}

#[gpui::test]
fn the_cross_shows_once_there_is_text_and_clears_it(cx: &mut TestAppContext) {
    let (field, cx) = open(cx);
    assert!(cx.debug_bounds(CROSS).is_none());

    cx.simulate_input("pascal");
    let cross = cx.debug_bounds(CROSS).expect("a cross beside the text");
    cx.simulate_click(cross.center(), Modifiers::none());
    cx.run_until_parked();

    assert_eq!(field.read_with(cx, |field, cx| field.text(cx)), "");
    assert!(cx.debug_bounds(CROSS).is_none());
    cx.simulate_input("go");
    assert_eq!(field.read_with(cx, |field, cx| field.text(cx)), "go");
}

#[gpui::test]
fn a_search_field_is_28_px_high_with_and_without_text(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    let height = |cx: &mut VisualTestContext| {
        cx.debug_bounds("SEARCH_FIELD")
            .expect("the search field")
            .size
            .height
    };
    assert_eq!(height(cx), px(28.));

    cx.simulate_input("pascal");
    assert_eq!(height(cx), px(28.));
}
