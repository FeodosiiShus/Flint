use super::*;

#[gpui::test]
async fn choices_are_tabbed_to_and_chosen_with_enter(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let request = form(json!({
        "name": {"type": "string", "title": "Name"},
        "database": {"type": "string", "title": "Database", "enum": ["pg", "sqlite"]},
    }));
    let (launcher, _view, cx) = open_asking(request, &app_state, cx);
    click_at(cx, "elicitation-text-0");
    cx.simulate_input("demo");
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.simulate_keystrokes("tab");
    cx.simulate_keystrokes("enter");
    click_at(cx, "elicitation-submit");
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept", "content": {"name": "demo", "database": "sqlite"}})]
    );
}

#[gpui::test]
async fn enter_in_an_empty_field_goes_to_the_open_question(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, view, cx) = open_asking(
        form(json!({"name": {"type": "string", "title": "Name"}})),
        &app_state,
        cx,
    );
    draw(cx);
    assert!(
        !has_bounds(cx, "send-message"),
        "a running turn with nothing typed only offers to stop"
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_input("one");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept", "content": {"name": "one"}})]
    );
    drop(view);
}

#[gpui::test]
async fn digits_answer_the_question_while_the_message_field_is_empty(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let request = form(json!({
        "database": {"type": "string", "title": "Database", "enum": ["pg", "sqlite"]},
        "extras": {"type": "array", "title": "Extras",
            "items": {"type": "string", "enum": ["cache", "queue"]}},
        "tests": {"type": "boolean", "title": "Tests"},
    }));
    let (launcher, view, cx) = open_asking(request, &app_state, cx);
    let numbered = |cx: &mut VisualTestContext| {
        draw(cx);
        let mut rows = cx
            .debug_bounds_with_prefix("elicitation-number-")
            .into_iter()
            .map(|(selector, _)| selector)
            .collect::<Vec<_>>();
        rows.sort();
        rows
    };
    assert_eq!(
        numbered(cx),
        ["elicitation-number-0-1", "elicitation-number-0-2"],
        "the options of the first question have numbers"
    );
    cx.simulate_keystrokes("2");
    assert_eq!(
        numbered(cx),
        ["elicitation-number-1-1", "elicitation-number-1-2"],
        "the next question has them now"
    );
    cx.simulate_keystrokes("1 2");
    assert_eq!(
        numbered(cx),
        ["elicitation-number-1-1", "elicitation-number-1-2"],
        "several options of this question can be picked"
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(
        numbered(cx),
        ["elicitation-number-2-1", "elicitation-number-2-2"],
        "Enter goes on to the next question"
    );
    assert!(answers_to(&launcher, "ask-1").is_empty());
    cx.simulate_keystrokes("1 enter");
    cx.run_until_parked();
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept",
            "content": {"database": "sqlite", "extras": ["cache", "queue"], "tests": true}})]
    );
    assert_eq!(composer_text(&view, cx), "");
}
