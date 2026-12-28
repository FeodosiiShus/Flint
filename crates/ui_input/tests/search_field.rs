//! The search form of `InputField`, with the editor the app puts into it.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    Modifiers, ParentElement as _, Render, Styled as _, TestAppContext, VisualTestContext, Window,
    div, px,
};
use settings::SettingsStore;
use ui::KeyBinding;
use ui_input::InputField;

const CROSS: &str = "CLOSE_BUTTON-clear-search";

fn key_hint(source: &str) -> KeyBinding {
    let keystrokes = gpui::Keystroke::parse(source)
        .ok()
        .map(gpui::KeybindingKeystroke::from_keystroke)
        .into_iter()
        .collect::<Vec<_>>();
    KeyBinding::from_keystrokes(keystrokes.into(), false)
}

fn focus(cx: &mut VisualTestContext, field: &Entity<InputField>) {
    cx.update(|window, cx| {
        let focus = field.focus_handle(cx);
        window.focus(&focus, cx);
    });
    cx.run_until_parked();
}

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

#[gpui::test]
fn the_end_slot_stands_before_the_cross(cx: &mut TestAppContext) {
    let (field, cx) = open_with(cx, |window, cx| {
        InputField::new(window, cx, "Search…")
            .search()
            .end_slot(|_, _| {
                div()
                    .debug_selector(|| "END_SLOT".into())
                    .w(px(22.))
                    .h(px(22.))
                    .into_any_element()
            })
    });
    focus(cx, &field);
    cx.simulate_input("button");

    let bounds = cx.debug_bounds("SEARCH_FIELD").expect("the search field");
    let text = cx.debug_bounds("SEARCH_TEXT").expect("the text");
    let end_slot = cx.debug_bounds("END_SLOT").expect("the end slot");
    let cross = cx.debug_bounds(CROSS).expect("the cross");
    assert_eq!(end_slot.left() - text.right(), px(8.));
    assert_eq!(cross.left() - end_slot.right(), px(8.));
    assert_eq!(bounds.right() - cross.right(), px(8.));
    assert_eq!(end_slot.size.width, px(22.));
    assert_eq!(end_slot.size.height, px(22.));
}

#[gpui::test]
fn the_key_hint_shows_while_empty_and_gives_its_place_to_the_cross(cx: &mut TestAppContext) {
    let (field, cx) = open_with(cx, |window, cx| {
        InputField::new(window, cx, "Search…")
            .search()
            .key_hint(key_hint("cmd-f"))
    });
    focus(cx, &field);
    assert_eq!(cx.debug_bounds_with_prefix("KEY_BINDING-").len(), 1);
    assert!(cx.debug_bounds(CROSS).is_none());

    cx.simulate_input("x");
    assert!(cx.debug_bounds_with_prefix("KEY_BINDING-").is_empty());
    let bounds = cx.debug_bounds("SEARCH_FIELD").expect("the search field");
    let cross = cx.debug_bounds(CROSS).expect("the cross");
    assert_eq!(bounds.right() - cross.right(), px(8.));
}

#[gpui::test]
fn on_clear_runs_only_for_the_cross(cx: &mut TestAppContext) {
    let clears = Rc::new(Cell::new(0));
    let cleared = clears.clone();
    let (field, cx) = open_with(cx, move |window, cx| {
        InputField::new(window, cx, "Search…")
            .search()
            .on_clear(move |_, _| cleared.set(cleared.get() + 1))
    });
    focus(cx, &field);
    cx.simulate_input("pascal");
    assert_eq!(clears.get(), 0);

    let cross = cx.debug_bounds(CROSS).expect("the cross");
    cx.simulate_click(cross.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(clears.get(), 1);
    assert_eq!(field.read_with(cx, |field, cx| field.text(cx)), "");
}

#[gpui::test]
fn clearable_false_leaves_the_cross_out(cx: &mut TestAppContext) {
    let (field, cx) = open_with(cx, |window, cx| {
        InputField::new(window, cx, "Search…")
            .search()
            .clearable(false)
            .end_slot(|_, _| {
                div()
                    .debug_selector(|| "END_SLOT".into())
                    .w(px(22.))
                    .h(px(22.))
                    .into_any_element()
            })
    });
    focus(cx, &field);
    cx.simulate_input("pascal");
    assert!(cx.debug_bounds(CROSS).is_none());
    assert!(cx.debug_bounds("END_SLOT").is_some());
}
