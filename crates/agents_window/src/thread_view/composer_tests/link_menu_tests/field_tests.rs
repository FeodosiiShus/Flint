//! Links written in the message field.

use super::super::*;
use super::{super::view_tests::opened_editor, menu_is_open};

fn type_text(text: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(text);
    cx.run_until_parked();
    // Files are looked for after a pause in typing.
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
}

fn open_field<'a>(
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    let launcher = agent(json!([]), json!([]));
    open(Harness::ClaudeCode, &launcher, app_state, cx)
}

fn colored(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |view, cx| {
        crate::typing::links::colored(&view.composer, cx)
    })
}

#[gpui::test]
async fn bare_addresses_have_the_link_colour_without_the_punctuation_after_them(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let (view, cx) = open_field(&app_state, cx);
    type_text(
        "see https://a.dev/x, (www.b.org) and \"me@c.io\". Not main.rs or e.g. this",
        cx,
    );
    assert_eq!(
        colored(&view, cx),
        ["https://a.dev/x", "www.b.org", "me@c.io"]
    );
}

#[gpui::test]
async fn files_of_the_session_folder_and_mentions_have_the_link_colour(cx: &mut TestAppContext) {
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"src": {"main.rs": ""}, "a b.txt": ""}))
        .await;
    let (view, cx) = open_field(&app_state, cx);
    type_text(
        "`src/main.rs:12`, src/missing.rs, @src/ @\"a b.txt\" (src/main.rs).",
        cx,
    );
    assert_eq!(
        colored(&view, cx),
        ["src/main.rs:12", "@src/", "@\"a b.txt\"", "src/main.rs"]
    );
}

#[gpui::test]
async fn pasting_an_address_over_words_makes_them_a_link(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open_field(&app_state, cx);
    type_text("read the docs", cx);
    cx.simulate_keystrokes("shift-cmd-left");
    cx.write_to_clipboard(ClipboardItem::new_string("https://a.dev/docs".into()));
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    assert_eq!(
        composer_text(&view, cx),
        "[read the docs](https://a.dev/docs)"
    );
}

fn press_undo(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    draw(cx);
}

#[gpui::test]
async fn cmd_click_on_a_path_opens_the_file_at_its_line(cx: &mut TestAppContext) {
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"a.rs": "one\ntwo\n"}))
        .await;
    let (view, cx) = open_field(&app_state, cx);
    type_text("a.rs:2", cx);
    draw(cx);
    let position = first_word(&view, cx);
    cx.simulate_click(position, gpui::Modifiers::secondary_key());
    cx.run_until_parked();
    assert_eq!(opened_editor(cx), ("a.rs".to_string(), 1));
}

/// Where the first word of the field is.
fn first_word(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> gpui::Point<gpui::Pixels> {
    view.read_with(cx, |view, cx| {
        let bounds = view.composer.read(cx).last_bounds().copied();
        let bounds = bounds.expect("the field is drawn");
        gpui::point(bounds.left() + px(12.), bounds.top() + px(10.))
    })
}

#[gpui::test]
async fn cmd_click_on_an_address_asks_and_a_plain_click_only_places_the_cursor(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let (view, cx) = open_field(&app_state, cx);
    type_text("https://a.dev/docs", cx);
    draw(cx);
    let position = first_word(&view, cx);
    cx.simulate_click(position, gpui::Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert!(!menu_is_open(cx));
    cx.simulate_input("!");
    let text = composer_text(&view, cx);
    assert!(
        !text.ends_with('!'),
        "the cursor went to the click: {text:?}"
    );
    press_undo(cx);

    cx.simulate_click(position, gpui::Modifiers::secondary_key());
    cx.run_until_parked();
    draw(cx);
    assert!(menu_is_open(cx));
    assert_eq!(cx.opened_url(), None);
}
