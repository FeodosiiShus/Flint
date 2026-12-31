use super::*;
use crate::project_panel_tests::init_test;
use gpui::{TestAppContext, VisualTestContext};
use project::{FakeFs, Project};
use serde_json::{Value, json};
use settings::SettingsStore;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use util::path;
use util::rel_path::rel_path;
use workspace::MultiWorkspace;

fn ensure_initialized(cx: &mut TestAppContext) {
    let initialized = cx.update(|cx| cx.has_global::<SettingsStore>());
    if !initialized {
        init_test(cx);
    }
}

pub(crate) async fn open_panel_with_tree(
    tree: Value,
    cx: &mut TestAppContext,
) -> (Entity<ProjectPanel>, Arc<FakeFs>, &mut VisualTestContext) {
    ensure_initialized(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/root"), tree).await;
    let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace = cx.read(|cx| multi_workspace.read(cx).workspace().clone());
    let panel = workspace.update_in(cx, |workspace, window, cx| {
        let panel = ProjectPanel::new(workspace, window, cx);
        workspace.add_panel(panel.clone(), window, cx);
        workspace.open_panel::<ProjectPanel>(window, cx);
        panel
    });
    cx.run_until_parked();
    (panel, fs, cx)
}

pub(crate) fn simple_tree() -> Value {
    json!({
        "a.txt": "",
        "b": {
            "c.txt": ""
        },
        "d": {
            "e.txt": ""
        },
        "f.txt": ""
    })
}

fn shown_paths(panel: &Entity<ProjectPanel>, cx: &mut VisualTestContext) -> Vec<String> {
    panel.read_with(cx, |panel, _| {
        panel.state.visible_entries[0]
            .entries
            .iter()
            .map(|entry| entry.path.as_unix_str().to_string())
            .collect()
    })
}

pub(crate) fn selected_for(
    panel: &Entity<ProjectPanel>,
    path: &str,
    cx: &mut VisualTestContext,
) -> SelectedEntry {
    let path = rel_path(path);
    panel.read_with(cx, |panel, cx| {
        let worktree = panel
            .project
            .read(cx)
            .worktrees(cx)
            .next()
            .expect("worktree");
        let worktree = worktree.read(cx);
        let entry = worktree.entry_for_path(path).expect("entry");
        SelectedEntry {
            worktree_id: worktree.id(),
            entry_id: entry.id,
        }
    })
}

pub(crate) fn select_entry(panel: &Entity<ProjectPanel>, path: &str, cx: &mut VisualTestContext) {
    let selection = selected_for(panel, path, cx);
    panel.update(cx, |panel, cx| {
        panel.selection = Some(selection);
        cx.notify();
    });
    cx.run_until_parked();
}

fn selected_path(panel: &Entity<ProjectPanel>, cx: &mut VisualTestContext) -> Option<String> {
    panel.read_with(cx, |panel, cx| {
        let (_, entry) = panel.selected_entry(cx)?;
        Some(entry.path.as_unix_str().to_string())
    })
}

#[derive(Copy, Clone, Debug)]
enum Step {
    First,
    Last,
    Next,
    Previous,
    Parent,
    NextDirectory,
    PreviousDirectory,
    Expand,
    Collapse,
    CollapseAndChildren,
    ExpandAll,
}

fn perform_step(panel: &Entity<ProjectPanel>, step: Step, cx: &mut VisualTestContext) {
    panel.update_in(cx, |panel, window, cx| match step {
        Step::First => panel.select_first(&SelectFirst {}, window, cx),
        Step::Last => panel.select_last(&SelectLast {}, window, cx),
        Step::Next => panel.select_next(&SelectNext {}, window, cx),
        Step::Previous => panel.select_previous(&SelectPrevious {}, window, cx),
        Step::Parent => panel.select_parent(&SelectParent {}, window, cx),
        Step::NextDirectory => panel.select_next_directory(&SelectNextDirectory {}, window, cx),
        Step::PreviousDirectory => panel.select_prev_directory(&SelectPrevDirectory {}, window, cx),
        Step::Expand => panel.expand_selected_entry(&ExpandSelectedEntry, window, cx),
        Step::Collapse => panel.collapse_selected_entry(&CollapseSelectedEntry, window, cx),
        Step::CollapseAndChildren => panel.collapse_selected_entry_and_children(
            &CollapseSelectedEntryAndChildren,
            window,
            cx,
        ),
        Step::ExpandAll => panel.expand_all_entries(&ExpandAllEntries, window, cx),
    });
    cx.run_until_parked();
}

#[gpui::test]
async fn writing_to_existing_files_does_not_build_the_tree_again(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let built_tree = |panel: &Entity<ProjectPanel>, cx: &mut VisualTestContext| {
        panel.read_with(cx, |panel, _| {
            assert!(!panel.update_visible_entries_task.is_running);
            panel.state.visible_entries[0].entries.as_ptr()
        })
    };
    let tree_before = built_tree(&panel, cx);

    for (path, content) in [
        (path!("/root/a.txt"), "shown"),
        (path!("/root/b/c.txt"), "in a collapsed folder"),
    ] {
        // `insert_file` would put another file in its place.
        fs.write(path.as_ref(), content.as_bytes()).await.unwrap();
    }
    cx.run_until_parked();
    assert_eq!(built_tree(&panel, cx), tree_before);

    fs.insert_file(path!("/root/new.txt"), Vec::new()).await;
    cx.run_until_parked();
    assert_eq!(
        shown_paths(&panel, cx),
        ["", "b", "d", "a.txt", "f.txt", "new.txt"]
    );
}

#[gpui::test]
async fn files_that_stop_being_ignored_appear_in_the_tree(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(
        json!({ ".git": {}, ".gitignore": "", "a.log": "", "b.txt": "" }),
        cx,
    )
    .await;
    cx.update(|_, cx| {
        let settings = *ProjectPanelSettings::get_global(cx);
        ProjectPanelSettings::override_global(
            ProjectPanelSettings {
                hide_gitignore: true,
                ..settings
            },
            cx,
        );
    });
    cx.run_until_parked();

    for (gitignore, is_shown) in [("*.log", false), ("", true), ("*.log", false)] {
        fs.insert_file(path!("/root/.gitignore"), gitignore.into())
            .await;
        cx.run_until_parked();
        let paths = shown_paths(&panel, cx);
        assert_eq!(paths.iter().any(|path| path == "a.log"), is_shown);
        assert!(paths.iter().any(|path| path == "b.txt"));
    }
}

#[gpui::test]
async fn a_new_file_draws_the_tree_once(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let draws = Rc::new(Cell::new(0));
    cx.update(|_, cx| {
        let draws = draws.clone();
        cx.observe(&panel, move |_, _| draws.set(draws.get() + 1))
            .detach();
    });

    fs.insert_file(path!("/root/new.txt"), Vec::new()).await;
    cx.run_until_parked();

    assert!(shown_paths(&panel, cx).contains(&"new.txt".to_string()));
    assert_eq!(draws.get(), 1);
}

/// Runs what is needed for the panel to start building its entries, but not the building.
fn run_until_tree_is_being_built(panel: &Entity<ProjectPanel>, cx: &mut VisualTestContext) {
    while !panel.read_with(cx, |panel, _| panel.update_visible_entries_task.is_running) {
        assert!(cx.executor().tick(), "the tree was never built again");
    }
}

#[gpui::test(iterations = 10)]
async fn the_panel_reacts_while_the_tree_is_being_built(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let draws = Rc::new(Cell::new(0));
    cx.update(|_, cx| {
        let draws = draws.clone();
        cx.observe(&panel, move |_, _| draws.set(draws.get() + 1))
            .detach();
    });
    let folder_id = panel.read_with(cx, |panel, _| {
        panel.state.visible_entries[0]
            .entries
            .iter()
            .find(|entry| entry.path.as_unix_str() == "b")
            .unwrap()
            .id
    });

    fs.insert_file(path!("/root/new_1.txt"), Vec::new()).await;
    run_until_tree_is_being_built(&panel, cx);
    draws.set(0);
    panel.update_in(cx, |panel, window, cx| {
        panel.select_first(&SelectFirst, window, cx);
        panel.select_next(&SelectNext, window, cx);
    });
    assert_eq!(selected_path(&panel, cx).as_deref(), Some("b"));
    assert!(draws.get() > 0, "the selection is drawn at once");

    draws.set(0);
    panel.update_in(cx, |panel, window, cx| {
        panel.toggle_expanded(folder_id, window, cx);
    });
    assert!(draws.get() > 0, "the folder opens at once");
    cx.run_until_parked();
    let paths = shown_paths(&panel, cx);
    for path in ["b/c.txt", "new_1.txt"] {
        assert!(paths.iter().any(|shown| shown == path), "{path}: {paths:?}");
    }
    assert_eq!(selected_path(&panel, cx).as_deref(), Some("b"));

    fs.insert_file(path!("/root/new_2.txt"), Vec::new()).await;
    run_until_tree_is_being_built(&panel, cx);
    draws.set(0);
    panel.update_in(cx, |panel, window, cx| {
        panel.rename(&Rename, window, cx);
    });
    assert!(draws.get() > 0, "the name can be edited at once");
    cx.run_until_parked();

    fs.insert_file(path!("/root/new_3.txt"), Vec::new()).await;
    run_until_tree_is_being_built(&panel, cx);
    panel.update_in(cx, |panel, window, cx| {
        panel
            .filename_editor
            .update(cx, |editor, cx| editor.set_text("d", window, cx));
    });
    cx.run_until_parked();
    assert!(shown_paths(&panel, cx).contains(&"new_3.txt".to_string()));
    panel.read_with(cx, |panel, _| {
        let edit_state = panel.state.edit_state.as_ref().expect("still editing");
        assert!(
            matches!(edit_state.validation_state, ValidationState::Error(_)),
            "the folder `d` exists already"
        );
    });
}

#[gpui::test(iterations = 10)]
async fn the_tree_is_updated_while_files_change_without_a_pause(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let (worktree_id, root_id, project) = panel.read_with(cx, |panel, _| {
        let visible = &panel.state.visible_entries[0];
        (
            visible.worktree_id,
            visible.entries[0].id,
            panel.project.clone(),
        )
    });
    fs.insert_file(path!("/root/new.txt"), Vec::new()).await;

    let is_shown = (0..2_000).any(|_| {
        project.update(cx, |_, cx| {
            cx.emit(project::Event::WorktreeUpdatedEntries(
                worktree_id,
                Arc::new([(
                    rel_path("").into(),
                    root_id,
                    project::PathChange::AddedOrUpdated,
                )]),
            ));
        });
        cx.executor().tick();
        shown_paths(&panel, cx).contains(&"new.txt".to_string())
    });
    assert!(
        is_shown,
        "a change before the tree is built must not start it over"
    );
}

/// Each file is replaced in a batch of events of its own, so that the tree can't be built again
/// because of another one.
#[gpui::test]
async fn files_that_become_something_else_are_shown_as_such(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(
        json!({
            ".git": {},
            ".gitignore": "",
            "folded": { "inner": { "x.txt": "" } },
            "ignored.log": "",
            "to_folder": "",
            "to_link.txt": "",
            "to_upper.txt": "",
            "target.txt": "",
        }),
        cx,
    )
    .await;
    cx.update(|_, cx| {
        let settings = *ProjectPanelSettings::get_global(cx);
        ProjectPanelSettings::override_global(
            ProjectPanelSettings {
                auto_fold_dirs: true,
                ..settings
            },
            cx,
        );
    });
    panel.update_in(cx, |panel, window, cx| {
        panel.update_visible_entries(None, false, false, window, cx);
    });
    cx.run_until_parked();
    let shown = |path: &str, cx: &mut VisualTestContext| {
        panel.read_with(cx, |panel, _| {
            panel.state.visible_entries[0]
                .entries
                .iter()
                .find(|entry| entry.path.as_unix_str() == path)
                .map(|entry| entry.entry.clone())
        })
    };
    assert!(shown("folded/inner", cx).is_some());

    fs.pause_events();
    fs.remove_file(path!("/root/to_link.txt").as_ref(), Default::default())
        .await
        .unwrap();
    fs.insert_symlink(
        path!("/root/to_link.txt"),
        PathBuf::from(path!("/root/target.txt")),
    )
    .await;
    fs.unpause_events_and_flush();
    cx.run_until_parked();
    let link = shown("to_link.txt", cx).unwrap();
    assert_eq!(
        link.canonical_path.as_deref(),
        Some(Path::new(path!("/root/target.txt")))
    );

    fs.pause_events();
    fs.remove_file(path!("/root/to_folder").as_ref(), Default::default())
        .await
        .unwrap();
    fs.create_dir(path!("/root/to_folder").as_ref())
        .await
        .unwrap();
    fs.unpause_events_and_flush();
    cx.run_until_parked();
    assert!(shown("to_folder", cx).unwrap().is_dir());

    fs.rename(
        path!("/root/to_upper.txt").as_ref(),
        path!("/root/TO_UPPER.txt").as_ref(),
        Default::default(),
    )
    .await
    .unwrap();
    cx.run_until_parked();
    assert!(shown("to_upper.txt", cx).is_none());
    assert!(shown("TO_UPPER.txt", cx).is_some());

    assert!(!shown("ignored.log", cx).unwrap().is_ignored);
    fs.insert_file(path!("/root/.gitignore"), "*.log".into())
        .await;
    cx.run_until_parked();
    assert!(shown("ignored.log", cx).unwrap().is_ignored);

    fs.pause_events();
    fs.remove_dir(
        path!("/root/folded/inner").as_ref(),
        project::RemoveOptions {
            recursive: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    fs.insert_file(path!("/root/folded/inner"), Vec::new())
        .await;
    fs.unpause_events_and_flush();
    cx.run_until_parked();
    assert!(shown("folded/inner", cx).is_none());
    assert!(shown("folded", cx).unwrap().is_dir());
}

#[gpui::test]
async fn keyboard_navigation_selects_the_expected_entry(cx: &mut TestAppContext) {
    use Step::*;
    let cases: &[(&[Step], &str)] = &[
        (&[Parent], ""),
        (&[NextDirectory], ""),
        (&[First, Parent], ""),
        (&[First, Previous], ""),
        (&[Last, Next], "f.txt"),
        (&[First, Next, Parent], ""),
        (&[First, Next, Expand, Next], "b/c.txt"),
        (&[First, Next, Expand, Next, Next], "d"),
        (&[First, Next, Expand, Next, Previous], "b"),
        (&[First, Next, Expand, Next, Parent], "b"),
        (&[First, Next, Expand, Next, Collapse], "b"),
        (&[First, Next, Collapse], ""),
        (&[First, NextDirectory, NextDirectory, NextDirectory], ""),
        (&[First, PreviousDirectory], "d"),
        (&[First, ExpandAll, Next, CollapseAndChildren], "b"),
    ];
    for (steps, expected) in cases {
        let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
        for &step in *steps {
            perform_step(&panel, step, cx);
        }
        assert_eq!(
            selected_path(&panel, cx).as_deref(),
            Some(*expected),
            "{steps:?}"
        );
    }
}

#[gpui::test]
async fn open_and_open_permanent_expand_and_collapse_a_folder(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "b", cx);
    for (permanent, expanded) in [(false, true), (false, false), (true, true), (true, false)] {
        panel.update_in(cx, |panel, window, cx| {
            if permanent {
                panel.open_permanent(&OpenPermanent, window, cx);
            } else {
                panel.open(&Open, window, cx);
            }
        });
        cx.run_until_parked();
        assert_eq!(
            shown_paths(&panel, cx).contains(&"b/c.txt".to_string()),
            expanded,
            "permanent: {permanent}"
        );
    }
}

#[gpui::test]
async fn cancelling_a_rename_keeps_the_file_under_its_name(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "a.txt", cx);
    panel.update_in(cx, |panel, window, cx| panel.rename(&Rename, window, cx));
    cx.run_until_parked();
    panel.update_in(cx, |panel, window, cx| {
        panel.filename_editor.update(cx, |editor, cx| {
            editor.set_text("discarded.txt", window, cx);
        });
        panel.cancel(&menu::Cancel, window, cx);
    });
    cx.run_until_parked();
    assert!(fs.is_file(Path::new(path!("/root/a.txt"))).await);
    assert!(!fs.is_file(Path::new(path!("/root/discarded.txt"))).await);
    panel.read_with(cx, |panel, _| assert!(panel.state.edit_state.is_none()));
}

#[gpui::test]
async fn trashing_a_file_removes_it_from_the_tree(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "a.txt", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.trash(&Trash { skip_prompt: true }, window, cx);
    });
    cx.run_until_parked();
    assert!(!shown_paths(&panel, cx).contains(&"a.txt".to_string()));
}

#[gpui::test]
async fn copy_path_and_reveal_use_the_selected_entry(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let clipboard = |cx: &mut VisualTestContext| cx.read_from_clipboard()?.text();
    panel.update_in(cx, |panel, window, cx| {
        panel.copy_path(&zed_actions::workspace::CopyPath, window, cx);
    });
    assert_eq!(clipboard(cx), None, "nothing is selected yet");

    select_entry(&panel, "b/c.txt", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.copy_path(&zed_actions::workspace::CopyPath, window, cx);
    });
    assert_eq!(clipboard(cx), Some(path!("/root/b/c.txt").to_string()));
    panel.update_in(cx, |panel, window, cx| {
        panel.copy_relative_path(&zed_actions::workspace::CopyRelativePath, window, cx);
    });
    assert_eq!(
        clipboard(cx),
        Some(rel_path("b/c.txt").display(PathStyle::local()).into_owned())
    );
    assert_eq!(
        panel.read_with(cx, |panel, cx| panel.reveal_in_file_manager_path(cx)),
        Some(PathBuf::from(path!("/root/b/c.txt")))
    );
}

#[gpui::test]
async fn the_context_menu_without_a_selection_is_opened_for_the_root(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    panel.update_in(cx, |panel, window, cx| {
        panel.open_context_menu(&OpenContextMenu, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(selected_path(&panel, cx).as_deref(), Some(""));
    assert!(panel.read_with(cx, |panel, _| panel.context_menu.is_some()));
}

#[gpui::test]
async fn keybindings_can_tell_whether_a_name_is_being_edited(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    perform_step(&panel, Step::First, cx);
    let context = panel.update_in(cx, |panel, window, cx| panel.dispatch_context(window, cx));
    assert!(context.contains("not_editing"));
    assert!(!context.contains("editing"));

    panel.update_in(cx, |panel, window, cx| panel.new_file(&NewFile, window, cx));
    cx.run_until_parked();
    let context = panel.update_in(cx, |panel, window, cx| panel.dispatch_context(window, cx));
    assert!(context.contains("editing"));
    assert!(!context.contains("not_editing"));
}

#[gpui::test]
async fn cut_and_paste_in_the_same_directory_keeps_the_file(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "b/c.txt", cx);
    panel.update_in(cx, |panel, window, cx| panel.cut(&Cut, window, cx));
    panel.update_in(cx, |panel, window, cx| panel.paste(&Paste, window, cx));
    cx.run_until_parked();
    assert!(fs.is_file(Path::new(path!("/root/b/c.txt"))).await);
    assert!(!fs.is_file(Path::new(path!("/root/b/c copy.txt"))).await);

    // Nothing was moved, so the file is still cut and moves with the next paste.
    select_entry(&panel, "d", cx);
    panel.update_in(cx, |panel, window, cx| panel.paste(&Paste, window, cx));
    cx.run_until_parked();
    assert!(!fs.is_file(Path::new(path!("/root/b/c.txt"))).await);
    assert!(fs.is_file(Path::new(path!("/root/d/c.txt"))).await);
}

#[gpui::test]
async fn pasting_two_same_named_files_keeps_both(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(
        json!({
            "a": { "notes.txt": "from a" },
            "b": { "notes.txt": "from b" },
            "c": {},
        }),
        cx,
    )
    .await;
    for directory in ["a", "b"] {
        let entry_id = selected_for(&panel, directory, cx).entry_id;
        panel.update_in(cx, |panel, window, cx| {
            panel.toggle_expanded(entry_id, window, cx)
        });
        cx.run_until_parked();
    }
    let first = selected_for(&panel, "a/notes.txt", cx);
    let second = selected_for(&panel, "b/notes.txt", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.selection = Some(second);
        panel.marked_entries = vec![first, second].into();
        panel.copy(&Copy, window, cx);
        panel.marked_entries.clear();
    });
    select_entry(&panel, "c", cx);
    panel.update_in(cx, |panel, window, cx| panel.paste(&Paste, window, cx));
    cx.executor().run_until_parked();

    let mut contents = Vec::new();
    for name in [path!("/root/c/notes.txt"), path!("/root/c/notes copy.txt")] {
        contents.push(fs.load(Path::new(name)).await.ok());
    }
    contents.sort();
    assert_eq!(
        contents,
        [Some("from a".to_string()), Some("from b".to_string())]
    );
}

#[gpui::test]
async fn deleting_a_folder_warns_about_unsaved_files_inside_it(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let project = panel.read_with(cx, |panel, _| panel.project.clone());
    let worktree_id = selected_for(&panel, "b", cx).worktree_id;
    let buffer = project
        .update(cx, |project, cx| {
            project.open_buffer((worktree_id, rel_path("b/c.txt")), cx)
        })
        .await
        .expect("open the buffer");
    buffer.update(cx, |buffer, cx| buffer.edit([(0..0, "unsaved")], None, cx));
    cx.run_until_parked();

    select_entry(&panel, "b", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.delete(&Delete { skip_prompt: false }, window, cx)
    });
    let (message, detail) = cx.pending_prompt().expect("delete prompt");
    assert_eq!(message, "Are you sure you want to permanently delete “b”?");
    assert_eq!(
        detail,
        "This cannot be undone.\n\nIt has unsaved changes, which will be lost."
    );
}

#[gpui::test]
async fn an_absolute_or_escaping_new_name_is_rejected_instead_of_being_reinterpreted(
    cx: &mut TestAppContext,
) {
    let (panel, fs, cx) = open_panel_with_tree(
        json!({
            "sentinel.ts": "keep me\n",
            "src": {},
        }),
        cx,
    )
    .await;

    for rejected in [path!("/root/sentinel.ts"), "../sentinel.ts"] {
        select_entry(&panel, "src", cx);
        panel.update_in(cx, |panel, window, cx| panel.new_file(&NewFile, window, cx));
        cx.run_until_parked();
        let confirmed = panel.update_in(cx, |panel, window, cx| {
            panel
                .filename_editor
                .update(cx, |editor, cx| editor.set_text(rejected, window, cx));
            panel.populate_validation_error(cx);
            let validation = panel
                .state
                .edit_state
                .as_ref()
                .map(|state| match &state.validation_state {
                    ValidationState::Error(message) => Some(format!("error: {message}")),
                    ValidationState::Warning(message) => Some(format!("warning: {message}")),
                    ValidationState::None => None,
                })
                .unwrap_or_default();
            let result = panel.confirm_edit(true, window, cx);
            (validation, result.is_some())
        });
        assert_eq!(
            confirmed.0.as_deref(),
            Some(if rejected.starts_with('/') {
                "error: File or directory name cannot be an absolute path. Enter a path relative to the selected directory."
            } else {
                "error: File or directory name cannot go outside its directory with “..”."
            })
        );
        assert!(!confirmed.1, "{rejected:?} should not confirm");
        panel.update_in(cx, |panel, window, cx| {
            panel.discard_edit_state(window, cx);
        });
        cx.run_until_parked();
    }

    assert!(
        !fs.is_file(Path::new(path!("/root/src/root/sentinel.ts")))
            .await
    );
    assert!(!fs.is_file(Path::new(path!("/root/src/tmp"))).await);
    assert_eq!(
        fs.load(Path::new(path!("/root/sentinel.ts")))
            .await
            .expect("the sentinel is still there"),
        "keep me\n"
    );

    // A name with surrounding whitespace warns but still creates the file.
    select_entry(&panel, "src", cx);
    panel.update_in(cx, |panel, window, cx| panel.new_file(&NewFile, window, cx));
    cx.run_until_parked();
    let confirmed = panel.update_in(cx, |panel, window, cx| {
        panel
            .filename_editor
            .update(cx, |editor, cx| editor.set_text(" padded.txt", window, cx));
        panel.populate_validation_error(cx);
        let validation = panel
            .state
            .edit_state
            .as_ref()
            .map(|state| match &state.validation_state {
                ValidationState::Warning(message) => Some(message.clone()),
                ValidationState::Error(_) | ValidationState::None => None,
            })
            .unwrap_or_default();
        let result = panel.confirm_edit(true, window, cx);
        (validation, result)
    });
    assert_eq!(
        confirmed.0.as_deref(),
        Some("File or directory name contains leading or trailing whitespace.")
    );
    confirmed
        .1
        .expect("a padded name still confirms")
        .await
        .expect("created");
    cx.run_until_parked();
    assert!(fs.is_file(Path::new(path!("/root/src/ padded.txt"))).await);
}
