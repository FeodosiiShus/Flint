use fs::FakeFs;
use gpui::TestAppContext;
use project::Project;

#[gpui::test]
async fn an_empty_project_pane_shows_the_four_ways_to_open_a_file(cx: &mut TestAppContext) {
    crate::tests::init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, ["root".as_ref()], cx).await;
    let (_workspace, cx) =
        cx.add_window_view(|window, cx| crate::Workspace::test_new(project, window, cx));
    cx.run_until_parked();
    for selector in [
        "empty_pane_hint_search",
        "empty_pane_hint_recent",
        "empty_pane_hint_palette",
        "empty_pane_hint_new",
    ] {
        assert!(
            cx.debug_bounds(selector).is_some(),
            "missing hint {selector}"
        );
    }
}
