use super::view_tests::answer;
use super::*;

fn code_height(cx: &mut VisualTestContext) -> gpui::Pixels {
    cx.debug_bounds_with_prefix("markdown-code-block-")
        .first()
        .expect("a code block is painted")
        .1
        .size
        .height
}

#[gpui::test]
async fn code_wider_than_the_column_can_be_wrapped(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(
        Harness::ClaudeCode,
        &agent(json!([]), json!([])),
        &app_state,
        cx,
    );
    let code = format!("```text\n{}\n```", "a long line of code ".repeat(30));
    let entry = answer(&code, cx);
    push_entries(&view, cx, vec![entry]);
    draw(cx);
    let unwrapped = code_height(cx);

    let row = assert_bounds(cx, "timeline-row-content-0");
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::default());
    draw(cx);
    click_at(cx, "ICON-TextWrap");
    draw(cx);
    assert!(code_height(cx) > unwrapped, "the long line wraps");
}
