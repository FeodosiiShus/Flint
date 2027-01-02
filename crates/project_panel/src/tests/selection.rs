use super::super::*;
use crate::project_panel_tests::{init_test_with_editor, select_path, toggle_expand_dir};
use gpui::{TestAppContext, VisualTestContext};
use project::{FakeFs, Project};
use serde_json::json;
use ui::IndentGuideLayout;
use util::path;
use workspace::MultiWorkspace;

async fn panel_with_folder(
    cx: &mut TestAppContext,
) -> (
    Entity<ProjectPanel>,
    Entity<Workspace>,
    &mut VisualTestContext,
) {
    init_test_with_editor(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/root"),
        json!({ "folder": { "a.rs": "", "b.rs": "" }, "z.rs": "" }),
    )
    .await;
    let project = Project::test(fs, [path!("/root").as_ref()], cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window is open");
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let panel = workspace.update_in(cx, ProjectPanel::new);
    cx.run_until_parked();
    toggle_expand_dir(&panel, "root/folder", cx);
    (panel, workspace, cx)
}

#[gpui::test]
async fn only_a_selected_file_is_opened_in_a_split(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_with_folder(cx).await;
    // A split needs an open file to stand beside.
    select_path(&panel, "root/z.rs", cx);
    panel.update_in(cx, |panel, window, cx| panel.open(&Open, window, cx));
    cx.run_until_parked();
    for (path, panes) in [("root/folder", 1), ("root/folder/a.rs", 2)] {
        select_path(&panel, path, cx);
        panel.update_in(cx, |panel, window, cx| {
            panel.open_split_vertical(&OpenSplitVertical, window, cx)
        });
        cx.run_until_parked();
        workspace.read_with(cx, |workspace, _| {
            assert_eq!(workspace.panes().len(), panes, "{path}");
        });
    }
}

#[gpui::test]
async fn the_active_indent_guide_is_that_of_the_selected_folder(cx: &mut TestAppContext) {
    let (panel, _workspace, cx) = panel_with_folder(cx).await;
    // Rows: the root, the folder, its two files, z.rs. The folder's guide is the outermost one,
    // because the root's header has none.
    let guide = |level, row| IndentGuideLayout {
        offset: gpui::point(level, row),
        length: 1,
        continues_offscreen: false,
    };
    let guides = [guide(1, 2), guide(0, 10), guide(0, 2)];
    for (path, expected) in [
        ("root/folder", Some(2)),
        ("root/folder/b.rs", Some(2)),
        ("root/z.rs", None),
    ] {
        select_path(&panel, path, cx);
        let active = panel.read_with(cx, |panel, cx| panel.find_active_indent_guide(&guides, cx));
        assert_eq!(active, expected, "{path}");
    }
}

#[gpui::test]
async fn inverted_selection_range_does_not_panic(cx: &mut TestAppContext) {
    let (panel, _workspace, cx) = panel_with_folder(cx).await;
    let entry_count = panel.read_with(cx, |panel, _| {
        panel
            .state
            .visible_entries
            .iter()
            .map(|visible| visible.entries.len())
            .sum::<usize>()
    });
    let inverted_range = entry_count..entry_count.saturating_sub(1);
    assert!(
        inverted_range.start > inverted_range.end,
        "the range derived from the panel entries is inverted"
    );
    let selected = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        panel.read_with(cx, |panel, _| {
            panel
                .state
                .selections_in_range(inverted_range)
                .collect::<Vec<_>>()
        })
    }));
    assert!(
        matches!(&selected, Ok(selected) if selected.is_empty()),
        "an inverted selection range selects nothing and must not panic"
    );
}
