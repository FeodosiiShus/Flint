use std::{
    path::PathBuf,
    sync::{Arc, atomic},
};

use futures::channel::oneshot;
use fuzzy::{StringMatch, StringMatchCandidate};
use gpui::{AppContext, Entity, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};
use picker::{Picker, PickerDelegate};
use project::Project;
use serde_json::json;
use util::path;
use workspace::{AppState, MultiWorkspace, Workspace};

use crate::{CandidateInfo, DirectoryState, OpenPathDelegate, OpenPathPrompt};

#[gpui::test]
async fn test_open_path_prompt(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/root"),
            json!({
                ".a1": ".A1",
                ".b1": ".B1",
                "a1": "A1",
                "a2": "A2",
                "a3": "A3",
                "dir1": {},
                "dir2": {
                    "c": "C",
                    "d1": "D1",
                    "d2": "D2",
                    "d3": "D3",
                    "dir3": {},
                    "dir4": {}
                }
            }),
        )
        .await;

    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;

    let (picker, cx) = build_open_path_prompt(project, false, false, cx);

    insert_query(path!("sadjaoislkdjasldj"), &picker, cx).await;
    assert_eq!(collect_match_candidates(&picker, cx), Vec::<String>::new());

    let query = path!("/root");
    insert_query(query, &picker, cx).await;
    assert_eq!(collect_match_candidates(&picker, cx), vec!["root"]);

    #[cfg(not(windows))]
    let expected_separator = "./";
    #[cfg(windows)]
    let expected_separator = ".\\";

    // If the query ends with a slash, the picker should show the contents of the directory and not show any of the hidden entries.
    let query = path!("/root/");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        collect_match_candidates(&picker, cx),
        vec![expected_separator, "dir1", "dir2", "a1", "a2", "a3"]
    );

    // Show candidates for the query "a".
    let query = path!("/root/a");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        collect_match_candidates(&picker, cx),
        vec!["a1", "a2", "a3"]
    );

    // Show candidates for the query "d".
    let query = path!("/root/d");
    insert_query(query, &picker, cx).await;
    assert_eq!(collect_match_candidates(&picker, cx), vec!["dir1", "dir2"]);

    let query = path!("/root/dir2");
    insert_query(query, &picker, cx).await;
    assert_eq!(collect_match_candidates(&picker, cx), vec!["dir2"]);

    let query = path!("/root/dir2/");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        collect_match_candidates(&picker, cx),
        vec![expected_separator, "dir3", "dir4", "c", "d1", "d2", "d3"]
    );

    // Show candidates for the query "d".
    let query = path!("/root/dir2/d");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        collect_match_candidates(&picker, cx),
        vec!["dir3", "dir4", "d1", "d2", "d3"]
    );

    let query = path!("/root/dir2/di");
    insert_query(query, &picker, cx).await;
    assert_eq!(collect_match_candidates(&picker, cx), vec!["dir3", "dir4"]);

    // Don't show candidates for the query ".".
    let query = path!("/root/.");
    insert_query(query, &picker, cx).await;
    assert_eq!(collect_match_candidates(&picker, cx), Vec::<String>::new());

    // Don't show any candidates for the query ".a".
    let query = path!("/root/.a");
    insert_query(query, &picker, cx).await;
    assert_eq!(collect_match_candidates(&picker, cx), Vec::<String>::new());

    // Show candidates for the query "./".
    // Should show current directory and contents.
    let query = path!("/root/./");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        collect_match_candidates(&picker, cx),
        vec![expected_separator, "dir1", "dir2", "a1", "a2", "a3"]
    );

    // Show candidates for the query "../". Show parent contents.
    let query = path!("/root/dir1/../");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        collect_match_candidates(&picker, cx),
        vec![expected_separator, "dir1", "dir2", "a1", "a2", "a3"]
    );
}

#[gpui::test]
async fn test_open_path_prompt_completion(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/root"),
            json!({
                "a": "A",
                "dir1": {},
                "dir2": {
                    "c": "C",
                    "d": "D",
                    "dir3": {},
                    "dir4": {}
                }
            }),
        )
        .await;

    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;

    let (picker, cx) = build_open_path_prompt(project, false, false, cx);

    // Confirm completion for the query "/root", since it's a directory, it should add a trailing slash.
    let query = path!("/root");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        confirm_completion(query, 0, &picker, cx).unwrap(),
        path!("/root/")
    );

    // Confirm completion for the query "/root/", selecting the first candidate "dir1", since it's a directory, it should add a trailing slash.
    let query = path!("/root/");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        confirm_completion(query, 0, &picker, cx),
        None,
        "First entry is `./` and when we confirm completion, it is tabbed below"
    );
    assert_eq!(
        confirm_completion(query, 1, &picker, cx).unwrap(),
        path!("/root/dir1/"),
        "Second entry is the first directory"
    );

    // Confirm completion for the query "/root/", selecting the third candidate "a", since it's a file, it should not add a trailing slash.
    let query = path!("/root/");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        confirm_completion(query, 3, &picker, cx).unwrap(),
        path!("/root/a")
    );

    let query = path!("/root/a");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        confirm_completion(query, 0, &picker, cx).unwrap(),
        path!("/root/a")
    );

    let query = path!("/root/d");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        confirm_completion(query, 1, &picker, cx).unwrap(),
        path!("/root/dir2/")
    );

    let query = path!("/root/dir2");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        confirm_completion(query, 0, &picker, cx).unwrap(),
        path!("/root/dir2/")
    );

    let query = path!("/root/dir2/");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        confirm_completion(query, 1, &picker, cx).unwrap(),
        path!("/root/dir2/dir3/")
    );

    let query = path!("/root/dir2/");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        confirm_completion(query, 3, &picker, cx).unwrap(),
        path!("/root/dir2/c")
    );

    let query = path!("/root/dir2/d");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        confirm_completion(query, 0, &picker, cx).unwrap(),
        path!("/root/dir2/dir3/")
    );

    let query = path!("/root/dir2/d");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        confirm_completion(query, 1, &picker, cx).unwrap(),
        path!("/root/dir2/dir4/")
    );

    let query = path!("/root/dir2/di");
    insert_query(query, &picker, cx).await;
    assert_eq!(
        confirm_completion(query, 1, &picker, cx).unwrap(),
        path!("/root/dir2/dir4/")
    );
}

#[gpui::test]
async fn test_new_path_prompt(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/root"),
            json!({
                "a1": "A1",
                "a2": "A2",
                "a3": "A3",
                "dir1": {},
                "dir2": {
                    "c": "C",
                    "d1": "D1",
                    "d2": "D2",
                    "d3": "D3",
                    "dir3": {},
                    "dir4": {}
                }
            }),
        )
        .await;

    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;

    let (picker, cx) = build_open_path_prompt(project, true, false, cx);

    insert_query(path!("/root"), &picker, cx).await;
    assert_eq!(collect_match_candidates(&picker, cx), vec!["root"]);

    insert_query(path!("/root/d"), &picker, cx).await;
    assert_eq!(
        collect_match_candidates(&picker, cx),
        vec!["d", "dir1", "dir2"]
    );

    insert_query(path!("/root/dir1"), &picker, cx).await;
    assert_eq!(collect_match_candidates(&picker, cx), vec!["dir1"]);

    insert_query(path!("/root/dir12"), &picker, cx).await;
    assert_eq!(collect_match_candidates(&picker, cx), vec!["dir12"]);

    insert_query(path!("/root/dir1"), &picker, cx).await;
    assert_eq!(collect_match_candidates(&picker, cx), vec!["dir1"]);
}

#[gpui::test]
async fn test_open_path_prompt_panics_with_stale_highlight_positions(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(path!("/root"), json!({}))
        .await;

    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;
    let (picker, cx) = build_open_path_prompt(project, false, false, cx);

    picker.update_in(cx, |picker, window, cx| {
        picker.delegate.prompt_root = "/".to_string();
        picker.delegate.directory_state = DirectoryState::List {
            parent_path: picker.delegate.prompt_root.clone(),
            entries: vec![CandidateInfo {
                path: StringMatchCandidate::new(0, "éclair"),
                is_dir: false,
            }],
            error: None,
        };
        picker.delegate.string_matches = vec![StringMatch {
            candidate_id: 0,
            score: 0.0,
            positions: vec![1],
            string: "ab".to_string(),
        }];

        picker.delegate.render_match(0, false, window, cx);
    });
}

#[gpui::test]
async fn test_open_path_prompt_with_show_hidden(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/root"),
            json!({
                "directory_1": {},
                "directory_2": {},
                ".hidden": {}
            }),
        )
        .await;

    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;

    let (picker, cx) = build_open_path_prompt(project, false, true, cx);

    #[cfg(not(windows))]
    let expected_separator = "./";
    #[cfg(windows)]
    let expected_separator = ".\\";

    insert_query(path!("/root/"), &picker, cx).await;
    assert_eq!(
        collect_match_candidates(&picker, cx),
        vec![expected_separator, ".hidden", "directory_1", "directory_2"]
    );

    insert_query(path!("/root/."), &picker, cx).await;
    assert_eq!(collect_match_candidates(&picker, cx), vec![".hidden"]);
}

#[gpui::test]
async fn test_dismiss_cancels_in_flight_match(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/root"),
            json!({
                "a1": "A1",
                "a2": "A2",
                "a3": "A3",
            }),
        )
        .await;

    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;
    let (picker, cx) = build_open_path_prompt(project, false, false, cx);

    insert_query(path!("/root/a"), &picker, cx).await;

    let cancel_flag = picker.read_with(cx, |picker, _| picker.delegate.cancel_flag.clone());
    assert!(
        !cancel_flag.load(atomic::Ordering::Acquire),
        "cancel flag should be clear while the prompt is active"
    );

    picker.update_in(cx, |picker, window, cx| {
        picker.delegate.dismissed(window, cx);
    });

    assert!(
        cancel_flag.load(atomic::Ordering::Acquire),
        "dismissing the prompt must cancel the in-flight fuzzy match"
    );
}

fn init_test(cx: &mut TestAppContext) -> Arc<AppState> {
    cx.update(|cx| {
        let state = AppState::test(cx);
        theme_settings::init(theme::LoadThemes::JustBase, cx);

        editor::init(cx);
        state
    })
}

fn build_open_path_prompt(
    project: Entity<Project>,
    creating_path: bool,
    show_hidden: bool,
    cx: &mut TestAppContext,
) -> (Entity<Picker<OpenPathDelegate>>, &mut VisualTestContext) {
    let (tx, _) = futures::channel::oneshot::channel();
    let lister = project::DirectoryLister::Project(project.clone());

    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
    (
        workspace.update_in(cx, |_, window, cx| {
            let delegate = OpenPathDelegate::new(tx, lister.clone(), creating_path, cx);
            let delegate = if show_hidden {
                delegate.show_hidden()
            } else {
                delegate
            };
            cx.new(|cx| {
                let picker = Picker::uniform_list(delegate, window, cx).embedded();
                let query = lister.default_query(cx);
                picker.set_query(&query, window, cx);
                picker
            })
        }),
        cx,
    )
}

async fn insert_query(
    query: &str,
    picker: &Entity<Picker<OpenPathDelegate>>,
    cx: &mut VisualTestContext,
) {
    picker
        .update_in(cx, |f, window, cx| {
            f.delegate.update_matches(query.to_string(), window, cx)
        })
        .await;
}

fn confirm_completion(
    query: &str,
    select: usize,
    picker: &Entity<Picker<OpenPathDelegate>>,
    cx: &mut VisualTestContext,
) -> Option<String> {
    picker.update_in(cx, |f, window, cx| {
        if f.delegate.selected_index() != select {
            f.delegate.set_selected_index(select, window, cx);
        }
        f.delegate.confirm_completion(query.to_string(), window, cx)
    })
}

fn collect_match_candidates(
    picker: &Entity<Picker<OpenPathDelegate>>,
    cx: &mut VisualTestContext,
) -> Vec<String> {
    picker.update(cx, |f, _| f.delegate.collect_match_candidates())
}

#[gpui::test]
async fn test_new_path_prompt_keeps_entries_listed_after_an_existing_file(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/root"),
            json!({
                "lib": "",
                "lib.rs": "",
                "library.md": "",
            }),
        )
        .await;

    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;
    let (picker, cx) = build_open_path_prompt(project, true, false, cx);

    insert_query(path!("/root/lib"), &picker, cx).await;
    let mut candidates = collect_match_candidates(&picker, cx);
    candidates.sort();
    assert_eq!(candidates, vec!["lib", "lib.rs", "library.md"]);
}

#[gpui::test]
async fn test_new_path_prompt_asks_before_replacing_another_spelling(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    fs.set_case_sensitive(false);
    fs.insert_tree(path!("/root"), json!({ "README.md": "", "notes.md": "" }))
        .await;

    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;
    let (picker, cx) = build_open_path_prompt(project, true, false, cx);

    insert_query(path!("/root/readme.md"), &picker, cx).await;
    picker.update_in(cx, |picker, window, cx| {
        picker.delegate.confirm(false, window, cx)
    });
    cx.run_until_parked();
    let pending = picker.read_with(cx, |picker, _| {
        picker
            .delegate
            .pending_replace
            .as_ref()
            .map(|confirmation| confirmation.path().to_path_buf())
    });
    assert_eq!(pending, Some(PathBuf::from(path!("/root/readme.md"))));
    picker.update_in(cx, |picker, window, cx| {
        picker.cancel(&menu::Cancel, window, cx);
    });
    cx.run_until_parked();
    picker.read_with(cx, |picker, _| {
        assert!(
            picker.delegate.pending_replace.is_none(),
            "Escape cancels the replace confirmation"
        );
    });

    insert_query(path!("/root/new.md"), &picker, cx).await;
    picker.update_in(cx, |picker, window, cx| {
        picker.delegate.confirm(false, window, cx)
    });
    picker.read_with(cx, |picker, _| {
        assert!(picker.delegate.pending_replace.is_none());
    });
}

/// Opens the prompt for a new file like "Save As" does and types `query` into it.
fn save_as<'a>(
    project: Entity<Project>,
    query: &str,
    cx: &'a mut TestAppContext,
) -> (
    Entity<Workspace>,
    oneshot::Receiver<Option<Vec<PathBuf>>>,
    &'a mut VisualTestContext,
) {
    cx.update(|cx| {
        cx.bind_keys([
            gpui::KeyBinding::new("down", menu::SelectNext, None),
            gpui::KeyBinding::new("tab", menu::SelectNext, None),
            gpui::KeyBinding::new("shift-tab", menu::SelectPrevious, None),
            gpui::KeyBinding::new("left", menu::SelectPrevious, Some("Prompt")),
            gpui::KeyBinding::new("right", menu::SelectNext, Some("Prompt")),
            gpui::KeyBinding::new("enter", menu::Confirm, None),
            gpui::KeyBinding::new("escape", menu::Cancel, None),
        ])
    });
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let (sender, receiver) = oneshot::channel();
    workspace.update_in(cx, |workspace, window, cx| {
        let lister = project::DirectoryLister::Project(project);
        OpenPathPrompt::prompt_for_new_path(workspace, lister, None, sender, window, cx);
    });
    cx.run_until_parked();
    cx.simulate_input(query);
    cx.run_until_parked();
    (workspace, receiver, cx)
}

fn prompt_query(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    let picker = workspace.read_with(cx, |workspace, cx| {
        workspace.active_modal::<Picker<OpenPathDelegate>>(cx)
    })?;
    Some(picker.read_with(cx, |picker, cx| picker.query(cx)))
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn has_focus_ring(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.update(|window, _| {
        let scale_factor = window.scale_factor();
        let center = bounds.center().scale(scale_factor);
        let widest_ring = (bounds.size.width + gpui::px(4.)).scale(scale_factor);
        window.painted_shadows().iter().any(|shadow| {
            shadow.inset == 1
                && shadow.color.a > 0.
                && shadow.element_bounds.size.width <= widest_ring
                && shadow.element_bounds.contains(&center)
        })
    })
}

fn press_space(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("space");
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("space").expect("a key"),
    });
    cx.run_until_parked();
}

#[gpui::test]
async fn test_enter_on_a_folder_in_the_new_path_prompt_opens_that_folder(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree(path!("/root"), json!({ "src": {}, "notes.md": "" }))
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;
    let (workspace, mut chosen, cx) = save_as(project, "s", cx);

    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(
        chosen.try_recv(),
        Ok(None),
        "the folder src was selected, not a new file named s"
    );
    assert_eq!(
        prompt_query(&workspace, cx).as_deref(),
        Some(path!("/root/src/"))
    );

    cx.simulate_input("new.rs");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        chosen.try_recv(),
        Ok(Some(Some(vec![PathBuf::from(path!("/root/src/new.rs"))])))
    );
}

#[gpui::test]
async fn test_enter_on_a_file_in_the_new_path_prompt_replaces_that_file(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree(path!("/root"), json!({ "notes.md": "" }))
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;
    let (workspace, mut chosen, cx) = save_as(project, "note", cx);

    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    let workspace_picker = workspace.read_with(cx, |workspace, cx| {
        workspace.active_modal::<Picker<OpenPathDelegate>>(cx)
    });
    let picker = workspace_picker.expect("the path prompt stays open while asking");
    picker.read_with(cx, |picker, _| {
        assert_eq!(
            picker
                .delegate
                .pending_replace
                .as_ref()
                .map(|confirmation| confirmation.path().to_path_buf()),
            Some(PathBuf::from(path!("/root/notes.md")))
        );
    });
    draw(cx);
    let replace_button = cx
        .debug_bounds("open-path-replace-confirm")
        .expect("the Replace button is drawn");
    cx.simulate_click(replace_button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        chosen.try_recv(),
        Ok(Some(Some(vec![PathBuf::from(path!("/root/notes.md"))])))
    );
}

#[gpui::test]
async fn test_keyboard_enter_replaces_the_selected_replace_button(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree(path!("/root"), json!({ "notes.md": "" }))
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;
    let (_workspace, mut chosen, cx) = save_as(project, "note", cx);

    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    draw(cx);
    assert!(has_focus_ring(cx, "open-path-replace-cancel"));
    assert!(!has_focus_ring(cx, "open-path-replace-confirm"));

    cx.simulate_keystrokes("right");
    draw(cx);
    assert!(has_focus_ring(cx, "open-path-replace-confirm"));
    assert!(!has_focus_ring(cx, "open-path-replace-cancel"));

    cx.simulate_keystrokes("left");
    draw(cx);
    assert!(has_focus_ring(cx, "open-path-replace-cancel"));

    cx.simulate_keystrokes("shift-tab");
    draw(cx);
    assert!(has_focus_ring(cx, "open-path-replace-confirm"));

    cx.simulate_keystrokes("tab");
    draw(cx);
    assert!(has_focus_ring(cx, "open-path-replace-cancel"));

    cx.simulate_keystrokes("tab");
    draw(cx);
    assert!(has_focus_ring(cx, "open-path-replace-confirm"));

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        chosen.try_recv(),
        Ok(Some(Some(vec![PathBuf::from(path!("/root/notes.md"))])))
    );
}

#[gpui::test]
async fn test_keyboard_space_activates_cancel_and_replace(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree(path!("/root"), json!({ "notes.md": "" }))
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;
    let (workspace, mut chosen, cx) = save_as(project, "note", cx);

    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    draw(cx);
    assert!(has_focus_ring(cx, "open-path-replace-cancel"));
    press_space(cx);
    assert_eq!(chosen.try_recv(), Ok(None));
    let picker = workspace
        .read_with(cx, |workspace, cx| {
            workspace.active_modal::<Picker<OpenPathDelegate>>(cx)
        })
        .expect("the path prompt stays open after cancelling the replace");
    picker.read_with(cx, |picker, _| {
        assert!(picker.delegate.pending_replace.is_none());
    });

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert!(has_focus_ring(cx, "open-path-replace-cancel"));
    cx.simulate_keystrokes("tab");
    draw(cx);
    assert!(has_focus_ring(cx, "open-path-replace-confirm"));
    press_space(cx);
    assert_eq!(
        chosen.try_recv(),
        Ok(Some(Some(vec![PathBuf::from(path!("/root/notes.md"))])))
    );
}

#[gpui::test]
async fn test_keyboard_escape_cancels_replace_and_returns_to_the_query(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree(path!("/root"), json!({ "notes.md": "" }))
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/root").as_ref()], cx).await;
    let (workspace, mut chosen, cx) = save_as(project, "note", cx);

    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    draw(cx);
    assert!(has_focus_ring(cx, "open-path-replace-cancel"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    let picker = workspace
        .read_with(cx, |workspace, cx| {
            workspace.active_modal::<Picker<OpenPathDelegate>>(cx)
        })
        .expect("the path prompt stays open after cancelling the replace");
    picker.read_with(cx, |picker, _| {
        assert!(
            picker.delegate.pending_replace.is_none(),
            "Escape cancels the replace confirmation"
        );
    });
    assert_eq!(chosen.try_recv(), Ok(None));
    cx.simulate_input("s");
    cx.run_until_parked();
    assert_eq!(
        prompt_query(&workspace, cx).as_deref(),
        Some(path!("/root/notes")),
        "typing continues in the query after cancelling"
    );
    draw(cx);
    assert!(cx.debug_bounds("open-path-replace-confirm").is_none());
}

#[gpui::test]
async fn test_open_path_prompt_says_why_a_folder_cannot_be_listed(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    init_test(cx);
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("notes.md"), "").unwrap();
    let fs = fs::RealFs::new(None, cx.executor());
    let project = Project::test(fs, [directory.path()], cx).await;
    let (picker, cx) = build_open_path_prompt(project, false, true, cx);

    let query = format!("{}/notes.md/", directory.path().display());
    for query in [query.clone(), format!("{query}a")] {
        insert_query(&query, &picker, cx).await;
        let message = picker.update_in(cx, |picker, window, cx| {
            picker.delegate.no_matches_text(window, cx).unwrap()
        });
        assert!(message.contains("Not a directory"), "{query}: {message}");
    }
}

#[gpui::test]
async fn test_new_path_prompt_asks_before_replacing_a_file_in_a_folder_it_cannot_list(
    cx: &mut TestAppContext,
) {
    use std::os::unix::fs::PermissionsExt as _;

    cx.executor().allow_parking();
    init_test(cx);
    let directory = tempfile::tempdir().unwrap();
    let hidden = directory.path().join("hidden");
    std::fs::create_dir(&hidden).unwrap();
    std::fs::write(hidden.join("notes.md"), "").unwrap();
    std::fs::set_permissions(&hidden, std::fs::Permissions::from_mode(0o300)).unwrap();
    if std::fs::read_dir(&hidden).is_ok() {
        // Permissions don't stop the administrator.
        return;
    }
    let fs = fs::RealFs::new(None, cx.executor());
    let project = Project::test(fs, [directory.path()], cx).await;
    let (picker, cx) = build_open_path_prompt(project, true, true, cx);

    let query = hidden.join("notes.md");
    insert_query(&query.to_string_lossy(), &picker, cx).await;
    picker.update_in(cx, |picker, window, cx| {
        picker.delegate.confirm(false, window, cx)
    });
    let asked = picker.read_with(cx, |picker, _| picker.delegate.pending_replace.is_some());
    std::fs::set_permissions(&hidden, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(asked, "it would replace notes.md");
}
