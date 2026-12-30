//! A click on a web link asks whether to open it or to copy it.

use gpui::{Modifiers, MouseButton};

use super::{view_tests::opened_editor, *};

mod field_tests;
mod html_page_tests;
mod preview_tests;

const DOCS: &str = "https://example.com/docs";

fn start<'a>(
    text: &str,
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, app_state, cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": text}}),
    );
    cx.run_until_parked();
    draw(cx);
    (view, cx)
}

/// The first word of the only answer.
fn link(cx: &mut VisualTestContext) -> gpui::Point<gpui::Pixels> {
    let markdown = assert_bounds(cx, "inner");
    gpui::point(markdown.left() + px(8.), markdown.top() + px(11.))
}

fn click_link(cx: &mut VisualTestContext) {
    let position = link(cx);
    cx.simulate_click(position, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
}

fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

fn menu_is_open(cx: &mut VisualTestContext) -> bool {
    has_bounds(cx, "MENU_ITEM-Open in Browser") && has_bounds(cx, "MENU_ITEM-Copy Link")
}

#[gpui::test]
async fn a_click_on_a_web_link_asks_before_the_browser_opens(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for url in [
        DOCS,
        "http://example.com",
        "mailto:me@example.com",
        "tel:+100",
    ] {
        let (_view, cx) = start(&format!("[the docs]({url})"), &app_state, cx);
        click_link(cx);
        assert!(menu_is_open(cx), "{url}");
        assert_eq!(cx.opened_url(), None, "{url}");
    }
}

#[gpui::test]
async fn open_in_browser_opens_exactly_the_link(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = start("[the docs](https://example.com/docs)", &app_state, cx);
    let top = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let top = view.timeline.read(cx).list.logical_scroll_top();
            (top.item_ix, top.offset_in_item)
        })
    };
    let before = (top(cx), assert_bounds(cx, "inner"));
    click_link(cx);
    assert_eq!((top(cx), assert_bounds(cx, "inner")), before);

    click_at(cx, "MENU_ITEM-Open in Browser");
    draw(cx);
    assert_eq!(cx.opened_url().as_deref(), Some(DOCS));
    assert_eq!(clipboard(cx), None);
    assert!(!menu_is_open(cx));
}

#[gpui::test]
async fn copy_link_copies_without_opening(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_view, cx) = start("[the docs](https://example.com/docs)", &app_state, cx);
    click_link(cx);
    click_at(cx, "MENU_ITEM-Copy Link");
    draw(cx);
    assert_eq!(clipboard(cx).as_deref(), Some(DOCS));
    assert_eq!(cx.opened_url(), None);
    assert!(!menu_is_open(cx));
}

#[gpui::test]
async fn enter_opens_the_link_and_escape_or_a_click_beside_close_the_menu(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_view, cx) = start("[the docs](https://example.com/docs)", &app_state, cx);

    click_link(cx);
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!menu_is_open(cx));

    click_link(cx);
    let beside = assert_bounds(cx, "thread-timeline");
    cx.simulate_click(
        gpui::point(beside.left() + px(4.), beside.bottom() - px(4.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
    draw(cx);
    assert!(!menu_is_open(cx));
    assert_eq!(cx.opened_url(), None);

    click_link(cx);
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(cx.opened_url().as_deref(), Some(DOCS));
    assert!(!menu_is_open(cx));
}

#[gpui::test]
async fn a_right_click_on_a_web_link_offers_the_browser_too(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_view, cx) = start("[the docs](https://example.com/docs)", &app_state, cx);
    let position = link(cx);
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    click_at(cx, "MENU_ITEM-Open in Browser");
    assert_eq!(cx.opened_url().as_deref(), Some(DOCS));
}

#[gpui::test]
async fn a_click_on_a_file_link_opens_the_file_at_once(cx: &mut TestAppContext) {
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"a.rs": "one\ntwo\n"}))
        .await;
    let (_view, cx) = start("[the file](a.rs:2)", &app_state, cx);
    click_link(cx);
    assert!(!has_bounds(cx, "MENU_ITEM-Copy Link"));
    assert_eq!(cx.opened_url(), None);
    assert_eq!(opened_editor(cx), ("a.rs".to_string(), 1));
}

#[gpui::test]
async fn a_link_in_a_subagents_conversation_asks_too(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "reader",
            "title": "reader", "state": {"state": "running"}}),
    );
    launcher.agent().update(
        "reader",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "[the docs](https://example.com/docs)"}}),
    );
    cx.run_until_parked();
    draw(cx);
    click_at(cx, "thread-child-0-reader");
    draw(cx);

    click_link(cx);
    assert!(menu_is_open(cx));
    assert_eq!(cx.opened_url(), None);
    click_at(cx, "MENU_ITEM-Open in Browser");
    assert_eq!(cx.opened_url().as_deref(), Some(DOCS));
}

#[gpui::test]
async fn a_link_that_is_no_web_page_or_file_is_not_opened(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_view, cx) = start("[the app](x-app://run)", &app_state, cx);
    click_link(cx);
    assert_eq!(cx.opened_url(), None);
    assert!(cx.has_pending_prompt(), "the user is asked");
}
