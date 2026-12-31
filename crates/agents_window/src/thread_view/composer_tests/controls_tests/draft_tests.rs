//! Recalling an earlier prompt keeps the unsent draft reachable.

use super::super::attachment_tests::file_agent;
use super::*;

#[gpui::test]
async fn the_unsent_draft_comes_back_after_the_earlier_prompts(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = file_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("look at ");
    paste_image(cx, b"one");
    cx.simulate_input("this");
    cx.simulate_keystrokes("enter");
    paste_image(cx, b"two");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("a draft ");
    paste_image(cx, b"three");

    cx.simulate_keystrokes("up");
    assert_eq!(
        composer_text(&view, cx),
        "look at this",
        "the pictures of a prompt do not come back, so neither do their places"
    );
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
    cx.simulate_keystrokes("down");
    assert_eq!(composer_text(&view, cx), "a draft [Image #1] ");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        sent_prompts(&launcher).last(),
        Some(&(
            "a draft [Image #1]".to_string(),
            vec!["dGhyZWU=".to_string()]
        ))
    );
}

#[gpui::test]
async fn a_changed_recalled_prompt_keeps_the_unsent_draft_reachable(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = file_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first"]);
    cx.simulate_input("my draft");
    cx.simulate_keystrokes("up");
    assert_eq!(composer_text(&view, cx), "first");
    cx.simulate_input("!");
    assert_eq!(composer_text(&view, cx), "first!");

    cx.simulate_keystrokes("down");
    assert_eq!(
        composer_text(&view, cx),
        "my draft",
        "down past the newest prompt brings back what was not sent"
    );

    cx.simulate_keystrokes("up");
    cx.simulate_input("!");
    cx.simulate_keystrokes("up");
    cx.simulate_keystrokes("down");
    assert_eq!(composer_text(&view, cx), "first!");
    cx.simulate_keystrokes("down");
    assert_eq!(
        composer_text(&view, cx),
        "my draft",
        "up from the changed text keeps it reachable"
    );

    cx.simulate_keystrokes("up");
    cx.simulate_input("!");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "my draft");
    assert_eq!(sent_messages(&view, cx), ["first", "first!"]);

    cx.simulate_keystrokes("up up enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "my draft");
    assert_eq!(sent_messages(&view, cx), ["first", "first!", "first"]);
}

#[gpui::test]
async fn down_from_a_changed_prompt_does_not_lose_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = file_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first", "second"]);
    cx.simulate_input("my draft");
    cx.simulate_keystrokes("up up");
    cx.simulate_input("!");
    assert_eq!(
        shown_after(&view, &["down", "down", "down", "down"], cx),
        ["second", "my draft", "first!", "my draft"]
    );
    let saved = view.read_with(cx, |view, cx| view.composer_area.read(cx).draft(cx).text);
    assert_eq!(saved, "my draft\n\nfirst!");
}
