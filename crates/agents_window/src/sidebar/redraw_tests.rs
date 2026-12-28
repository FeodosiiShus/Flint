use gpui::TestAppContext;

use super::tests::{
    TestWindow, bring_window_to_front, keep_caret_still, let_time_pass, project_marks,
};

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
