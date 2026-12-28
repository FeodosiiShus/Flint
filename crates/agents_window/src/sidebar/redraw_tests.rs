use std::path::PathBuf;

use gpui::TestAppContext;
use serde_json::json;

use super::tests::{
    TestWindow, bring_window_to_front, keep_caret_still, let_time_pass, project_marks,
    render_counts,
};

#[gpui::test]
async fn a_session_out_of_sight_editing_files_draws_only_its_row(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    keep_caret_still(&mut window);
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    let fs = window.app_state.fs.as_fake();
    fs.insert_tree("/code/other", json!({".git": {}, "a.rs": "a\n"}))
        .await;
    fs.set_head_and_index_for_repo(
        &PathBuf::from("/code/other/.git"),
        &[("a.rs", "a\n".to_string())],
    );
    window.add("/code/other", "works");
    window.add("/code/app", "is shown");
    window.finish_turn(1);
    let_time_pass(&mut window, 5);
    let agent = window.launcher.agents.lock()[0].clone();
    let shown = |window: &TestWindow| {
        let [_, _, timeline, composer, title] = render_counts(window);
        (timeline, composer, title)
    };
    let before = shown(&window);
    for index in 0..20 {
        fs.insert_file("/code/other/a.rs", format!("b{index}\n").into_bytes())
            .await;
        agent.update(
            "s",
            json!({"sessionUpdate": "tool_call",
                "toolCallId": format!("edit-{index}"), "title": "Edit", "kind": "execute",
                "status": "completed"}),
        );
        window.cx.run_until_parked();
        window.cx.executor().advance_clock(crate::CHECKOUT_MAX_AGE);
        window.cx.run_until_parked();
    }
    assert_eq!(
        shown(&window),
        before,
        "an out-of-sight session's edits do not redraw the shown window"
    );
}

#[gpui::test]
async fn a_folded_project_whose_session_works_draws_the_sidebar_no_more(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    bring_window_to_front(&mut window);
    window.add("/code/app", "works");
    window.click("agent-project-/code/app");
    assert_eq!(project_marks(&mut window, "/code/app"), ["running"]);
    keep_caret_still(&mut window);
    let_time_pass(&mut window, 5);

    let before = window.render_count();
    let_time_pass(&mut window, 20);
    assert_eq!(
        window.render_count(),
        before,
        "the working mark turns its ring without drawing the sidebar again"
    );
}
