use super::*;
use crate::project_panel_tests::{
    find_project_entry, init_test, init_test_with_editor, select_path_with_mark,
};
use gpui::{TestAppContext, VisualTestContext};
use project::FakeFs;
use serde_json::json;
use util::rel_path::rel_path;
use workspace::{ItemHandle as _, MultiWorkspace};

fn selected(entry_id: usize) -> SelectedEntry {
    SelectedEntry {
        worktree_id: WorktreeId::from_usize(1),
        entry_id: ProjectEntryId::from_usize(entry_id),
    }
}

async fn open_panel(
    tree: serde_json::Value,
    cx: &mut TestAppContext,
) -> (Entity<ProjectPanel>, VisualTestContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root", tree).await;
    let project = Project::test(fs, [Path::new("/root")], cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let panel = workspace.update_in(&mut cx, |workspace, window, cx| {
        let panel = ProjectPanel::new(workspace, window, cx);
        workspace.add_panel(panel.clone(), window, cx);
        workspace.open_panel::<ProjectPanel>(window, cx);
        panel
    });
    cx.run_until_parked();
    (panel, cx)
}

#[test]
fn mark_snapshot_is_shared_until_marks_change() {
    let mut marks = Marks::default();
    let first = selected(1);
    let second = selected(2);
    marks.insert_unique(first);
    marks.push(first);
    marks.insert_unique(second);
    assert_eq!(&marks[..], [first, first, second]);
    assert!(marks.contains(&first));
    let first_snapshot = marks.snapshot();
    let same_snapshot = marks.snapshot();
    assert!(Arc::ptr_eq(&first_snapshot, &same_snapshot));
    assert_eq!(&*first_snapshot, &marks[..]);
    marks.toggle(first);
    assert_eq!(&marks[..], [first, second]);
    assert!(marks.contains(&first));
    marks.toggle(first);
    assert_eq!(&marks[..], [second]);
    assert!(!marks.contains(&first));
    let changed_snapshot = marks.snapshot();
    assert!(!Arc::ptr_eq(&first_snapshot, &changed_snapshot));
}

#[gpui::test]
async fn keyboard_marked_duplicates_keep_order_and_effective_selection(cx: &mut TestAppContext) {
    let (panel, mut cx) = open_panel(json!({"a.txt": ""}), cx).await;
    cx.simulate_modifiers_change(Modifiers {
        shift: true,
        ..Default::default()
    });
    panel.update_in(&mut cx, |panel, window, cx| {
        panel.select_first(&SelectFirst {}, window, cx);
        panel.select_first(&SelectFirst {}, window, cx);
    });
    let root = panel.read_with(&cx, |panel, _| panel.selection.unwrap());
    let marked = panel.read_with(&cx, |panel, _| panel.marked_entries.to_vec());
    assert_eq!(marked, [root, root]);
    cx.simulate_modifiers_change(Default::default());
    panel.update_in(&mut cx, |panel, window, cx| {
        panel.select_next(&SelectNext {}, window, cx)
    });
    panel.read_with(&cx, |panel, _| {
        assert_ne!(panel.selection.unwrap(), root);
        assert_eq!(panel.effective_entries(), BTreeSet::from([root]));
        assert_eq!(panel.marks_snapshot().len(), 2);
    });
}

fn reset_details_built() {
    DETAILS_BUILT.with(|built| built.set(0));
}

fn details_built() -> usize {
    DETAILS_BUILT.with(|built| built.get())
}

fn row_bounds(
    panel: &Entity<ProjectPanel>,
    index: usize,
    cx: &mut VisualTestContext,
) -> Bounds<Pixels> {
    panel.read_with(cx, |panel, _| {
        let row_height = panel.entry_row_height().expect("rows are measured");
        let viewport = panel.scroll_handle.viewport();
        let top = viewport.top() + panel.scroll_handle.offset().y + row_height * index;
        Bounds::new(
            point(viewport.left(), top),
            size(viewport.size.width, row_height),
        )
    })
}

#[gpui::test]
async fn shift_click_across_worktrees_marks_range_without_building_entry_details(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let files = |prefix: &str| -> serde_json::Value {
        (0..1024)
            .map(|index| (format!("{prefix}_{index:04}.txt"), json!("")))
            .collect::<serde_json::Map<_, _>>()
            .into()
    };
    fs.insert_tree("/root1", files("a")).await;
    fs.insert_tree("/root2", files("b")).await;
    let project = Project::test(fs, [Path::new("/root1"), Path::new("/root2")], cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let panel = workspace.update_in(&mut cx, |workspace, window, cx| {
        let panel = ProjectPanel::new(workspace, window, cx);
        workspace.add_panel(panel.clone(), window, cx);
        workspace.open_panel::<ProjectPanel>(window, cx);
        panel
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    let target_index = 1400;
    let (first, target) = panel.read_with(&cx, |panel, _| {
        let first = &panel.state.visible_entries[0];
        let target = panel.entry_at_index(target_index).unwrap();
        (
            SelectedEntry {
                worktree_id: first.worktree_id,
                entry_id: first.entries[1].id,
            },
            SelectedEntry {
                worktree_id: target.0,
                entry_id: target.1.id,
            },
        )
    });
    assert_ne!(first.worktree_id, target.worktree_id);
    panel.update(&mut cx, |panel, _| panel.selection = Some(first));
    panel.update(&mut cx, |panel, cx| {
        panel
            .scroll_handle
            .scroll_to_item_strict(target_index, ScrollStrategy::Center);
        cx.notify();
    });
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    let bounds = row_bounds(&panel, target_index, &mut cx);
    reset_details_built();
    cx.simulate_click(
        bounds.center(),
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    let built = details_built();
    cx.run_until_parked();
    assert!(
        built < target_index / 2,
        "{built} entry details built for {target_index} selected rows"
    );
    panel.read_with(&cx, |panel, _| {
        assert_eq!(panel.selection, Some(target));
        assert_eq!(panel.marked_entries.len(), target_index);
        assert_eq!(panel.marked_entries[0], first);
        assert_eq!(*panel.marked_entries.last().unwrap(), target);
    });
}

#[gpui::test]
async fn test_compare_selected_files(cx: &mut TestAppContext) {
    init_test_with_editor(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        "/root",
        json!({
            "file1.txt": "content of file1",
            "file2.txt": "content of file2",
            "dir1": {
                "file3.txt": "content of file3"
            }
        }),
    )
    .await;

    let project = Project::test(fs.clone(), ["/root".as_ref()], cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = window
        .read_with(cx, |mw, _| mw.workspace().clone())
        .unwrap();
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    let panel = workspace.update_in(cx, ProjectPanel::new);
    cx.run_until_parked();

    let file1_path = "root/file1.txt";
    let file2_path = "root/file2.txt";
    select_path_with_mark(&panel, file1_path, cx);
    select_path_with_mark(&panel, file2_path, cx);

    panel.update_in(cx, |panel, window, cx| {
        panel.compare_marked_files(&CompareMarkedFiles, window, cx);
    });
    cx.executor().run_until_parked();

    workspace.update_in(cx, |workspace, _, cx| {
        let active_items = workspace
            .panes()
            .iter()
            .filter_map(|pane| pane.read(cx).active_item())
            .collect::<Vec<_>>();
        assert_eq!(active_items.len(), 1);
        let diff_view = active_items
            .into_iter()
            .next()
            .unwrap()
            .downcast::<FileDiffView>()
            .expect("Open item should be an FileDiffView");
        assert_eq!(diff_view.tab_content_text(0, cx), "file1.txt ↔ file2.txt");
        assert_eq!(
            diff_view.tab_tooltip_text(cx).unwrap(),
            format!(
                "{} ↔ {}",
                rel_path(file1_path).display(PathStyle::local()),
                rel_path(file2_path).display(PathStyle::local())
            )
        );
    });

    let file1_entry_id = find_project_entry(&panel, file1_path, cx).unwrap();
    let file2_entry_id = find_project_entry(&panel, file2_path, cx).unwrap();
    let worktree_id = panel.update(cx, |panel, cx| {
        panel
            .project
            .read(cx)
            .worktrees(cx)
            .next()
            .unwrap()
            .read(cx)
            .id()
    });

    let expected_entries = [
        SelectedEntry {
            worktree_id,
            entry_id: file1_entry_id,
        },
        SelectedEntry {
            worktree_id,
            entry_id: file2_entry_id,
        },
    ];
    panel.update(cx, |panel, _cx| {
        let marked = &panel.marked_entries[..];
        assert_eq!(
            marked,
            &expected_entries[..],
            "Should keep marked entries after comparison"
        );
    });

    panel.update(cx, |panel, cx| {
        panel.project.update(cx, |_, cx| {
            cx.emit(project::Event::RevealInProjectPanel(file2_entry_id))
        })
    });

    panel.update(cx, |panel, _cx| {
        let marked = &panel.marked_entries[..];
        let message = "Marked entries should persist after focusing back on the project panel";
        assert_eq!(marked, &expected_entries[..], "{message}");
    });
}
