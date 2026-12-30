use super::*;

fn say(text: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(text);
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

#[gpui::test]
async fn words_of_sent_prompts_are_offered_and_accepted_with_tab(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    say("please refactor the parser", cx);
    say("please refactor the parser", cx);

    cx.simulate_input("please refa");
    cx.run_until_parked();
    assert_eq!(
        composer_text(&view, cx),
        "please refa",
        "an offer is not part of the text"
    );
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "please refactor");

    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "please refactor the parser");
}
