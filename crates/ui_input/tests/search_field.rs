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
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, Modifiers,
    ParentElement as _, Render, Styled as _, TestAppContext, VisualTestContext, Window, div, px,
};
use settings::SettingsStore;
use ui_input::InputField;

const CROSS: &str = "CLOSE_BUTTON-clear-search";

struct Probe {
    field: Entity<InputField>,
}

impl Render for Probe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme_settings::setup_ui_font(window, cx);
        div().w(px(400.)).child(self.field.clone())
    }
}

fn open_with(
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut App) -> InputField + 'static,
) -> (Entity<InputField>, &mut VisualTestContext) {
    cx.update(|cx| {
        let settings = SettingsStore::new(cx, &settings::default_settings());
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
    });
    let (probe, cx) = cx.add_window_view(|window, cx| Probe {
        field: cx.new(|cx| build(window, cx)),
    });
    let field = probe.read_with(cx, |probe, _| probe.field.clone());
    (field, cx)
}

fn open(cx: &mut TestAppContext) -> (Entity<InputField>, &mut VisualTestContext) {
    let (field, cx) = open_with(cx, |window, cx| {
        InputField::new(window, cx, "Search…").search()
    });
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
    let field_bounds = cx.debug_bounds("SEARCH_FIELD").expect("the search field");
    let cross = cx.debug_bounds(CROSS).expect("a cross beside the text");
    let text = cx.debug_bounds("SEARCH_TEXT").expect("the text");
    assert_eq!(text.left() - field_bounds.left(), px(32.));
    assert_eq!(field_bounds.right() - cross.right(), px(8.));
    assert_eq!(cross.size.width, px(16.));
    assert_eq!(cross.size.height, px(16.));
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

#[gpui::test]
fn a_search_field_puts_the_magnifier_at_8_px_and_the_text_at_32_px(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    let field = cx.debug_bounds("SEARCH_FIELD").expect("the search field");
    let magnifier = cx.debug_bounds("SEARCH_ICON").expect("the magnifier");
    let text = cx.debug_bounds("SEARCH_TEXT").expect("the text");

    assert_eq!(magnifier.left() - field.left(), px(8.));
    assert_eq!(magnifier.top() - field.top(), px(6.));
    assert_eq!(magnifier.size.width, px(16.));
    assert_eq!(magnifier.size.height, px(16.));
    assert_eq!(text.left() - field.left(), px(32.));
    assert_eq!(text.top() - field.top(), px(4.));
    assert_eq!(text.size.height, px(20.));
}

#[gpui::test]
fn a_sidebar_search_field_is_30_px_high_with_the_same_insets(cx: &mut TestAppContext) {
    let (_, cx) = open_with(cx, |window, cx| {
        InputField::new(window, cx, "Search…").search().sidebar()
    });
    cx.run_until_parked();
    let field = cx.debug_bounds("SEARCH_FIELD").expect("the search field");
    let magnifier = cx.debug_bounds("SEARCH_ICON").expect("the magnifier");
    let text = cx.debug_bounds("SEARCH_TEXT").expect("the text");

    assert_eq!(field.size.height, px(30.));
    assert_eq!(magnifier.left() - field.left(), px(8.));
    assert_eq!(magnifier.top() - field.top(), px(7.));
    assert_eq!(text.left() - field.left(), px(32.));
    assert_eq!(text.top() - field.top(), px(5.));
}
