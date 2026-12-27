//! The composer in a narrow window.

use super::*;

#[gpui::test]
async fn narrow_composer_and_footer_labels_stay_inside_the_viewport(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let long_name = "very-long-model-name-".repeat(12);
    let models = json!([
        {
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": "openai/long-model",
            "options": [
                {"value": "openai/long-model", "name": long_name},
                {"value": "openai/other", "name": "Other"},
            ],
        },
        {
            "id": "mode",
            "name": "Mode",
            "category": "mode",
            "type": "select",
            "currentValue": "default",
            "options": [
                {"value": "default", "name": "Default"},
                {"value": "plan", "name": "Plan"},
            ],
        },
    ]);
    let launcher = agent(json!([]), models);
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(760.), px(720.)));
    view.update_in(cx, |view, window, cx| view.show_panel(window, cx));
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.status = ThreadStatus::Idle;
            thread.last_turn = Some(TurnStats {
                duration: Duration::from_secs(1),
                output_tokens: Some(19_300),
                ..TurnStats::default()
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);

    let timeline = assert_bounds(cx, "thread-timeline");
    let composer = assert_bounds(cx, "thread-composer");
    let picker = assert_bounds(cx, "thread-model-picker");
    let send = assert_bounds(cx, "ICON-ArrowUp");
    let footer = assert_bounds(cx, "session-footer");
    assert!(composer.right() <= timeline.right() + px(2.));
    assert!(footer.right() <= timeline.right() + px(2.));
    assert!(picker.right() <= send.left() + px(1.));
    assert!(send.right() <= composer.right() + px(1.));
    let details = view.read_with(cx, |view, cx| view.composer_area.read(cx).usage_details(cx));
    let (_, speed) = details
        .iter()
        .find(|(label, _)| label.as_ref() == "Speed")
        .expect("the speed is in the details");
    assert!(speed.ends_with(" tok/s"), "{speed}");
}
