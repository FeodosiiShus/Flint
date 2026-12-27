#[cfg(test)]
mod tests {
    use crate::{
        Editor, EditorMode, MultiBuffer,
        actions::{ToggleBookmarkWithLabel, ViewBookmarks},
        editor_tests::init_test,
    };
    use gpui::{AppContext as _, Focusable as _, TestAppContext, VisualTestContext};
    use project::{FakeFs, Project};
    use serde_json::json;
    use util::{path, rel_path::rel_path};
    use workspace::MultiWorkspace;

    #[gpui::test]
    async fn test_bookmarks_view_shows_labels(cx: &mut TestAppContext) {
        init_test(cx, |_| {});

        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(path!("/a"), json!({ "sample.txt": "one\ntwo\n" }))
            .await;
        let project = Project::test(fs, [path!("/a").as_ref()], cx).await;
        let window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let mut cx = VisualTestContext::from_window(*window, cx);
        let worktree_id = project.update(&mut cx, |project, cx| {
            project.worktrees(cx).next().unwrap().read(cx).id()
        });
        let buffer = project
            .update(&mut cx, |project, cx| {
                project.open_buffer((worktree_id, rel_path("sample.txt")), cx)
            })
            .await
            .unwrap();
        workspace.update_in(&mut cx, |workspace, window, cx| {
            let multibuffer = cx.new(|cx| MultiBuffer::singleton(buffer, cx));
            let editor = cx.new(|cx| {
                Editor::new(
                    EditorMode::full(),
                    multibuffer,
                    Some(project.clone()),
                    window,
                    cx,
                )
            });
            workspace.add_item_to_active_pane(Box::new(editor.clone()), None, true, window, cx);
            window.focus(&editor.focus_handle(cx), cx);
        });
        cx.run_until_parked();

        cx.dispatch_action(ToggleBookmarkWithLabel);
        cx.run_until_parked();
        cx.simulate_input("qzlabel");
        cx.dispatch_action(menu::Confirm);
        cx.run_until_parked();

        cx.dispatch_action(ViewBookmarks);
        cx.run_until_parked();

        assert!(
            cx.debug_bounds("bookmark-label:qzlabel").is_some(),
            "the Bookmarks view shows the label"
        );
    }
}
