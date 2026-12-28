use fs::FakeFs;
use gpui::TestAppContext;
use project::Project;
use serde_json::json;
use util::path;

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

#[gpui::test]
async fn a_narrow_pane_keeps_the_keys_of_the_hints_in_view(cx: &mut TestAppContext) {
    crate::tests::init_test(cx);
    cx.update(|cx| {
        cx.bind_keys([gpui::KeyBinding::new(
            "cmd-alt-shift-ctrl-p",
            zed_actions::command_palette::Toggle,
            None,
        )]);
    });
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, ["root".as_ref()], cx).await;
    let (_workspace, cx) =
        cx.add_window_view(|window, cx| crate::Workspace::test_new(project, window, cx));
    let width = gpui::px(260.);
    cx.simulate_resize(gpui::size(width, gpui::px(600.)));
    cx.run_until_parked();

    let key = cx
        .debug_bounds("empty_pane_hint_palette_key")
        .expect("the key of the command palette is drawn");
    assert!(key.right() <= width, "{key:?}");
}

#[gpui::test]
async fn a_pane_outside_the_center_group_shows_no_open_file_hints(cx: &mut TestAppContext) {
    crate::tests::init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/root"), json!({ "a.rs": "" })).await;
    let project = Project::test(fs, [path!("/root").as_ref()], cx).await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| crate::Workspace::test_new(project, window, cx));
    cx.run_until_parked();
    let pane = workspace.read_with(cx, |workspace, _| workspace.active_pane().clone());
    pane.update(cx, |pane, cx| {
        pane.in_center_group = false;
        cx.notify();
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("empty_pane_hint_search").is_none(),
        "a dock pane draws no open-file hints"
    );
}
