use std::{path::Path, sync::Arc};

use git::{
    Oid,
    repository::{CommitData, InitialGraphCommitData},
};
use gpui::{TestAppContext, VisualTestContext, point, px, size};
use project::{FakeFs, Project};
use serde_json::json;
use settings::SettingsStore;

use super::*;

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        cx.set_global(db::AppDatabase::test_new());
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
        crate::init(cx);
    });
}

fn sha(byte: u8) -> Oid {
    Oid::from_bytes(&[byte; 20]).unwrap()
}

fn graph_commit(own: u8, parents: &[u8], ref_names: &[&str]) -> Arc<InitialGraphCommitData> {
    Arc::new(InitialGraphCommitData {
        sha: sha(own),
        parents: parents.iter().map(|parent| sha(*parent)).collect(),
        ref_names: ref_names
            .iter()
            .map(|name| SharedString::from(name.to_string()))
            .collect(),
        committer_timestamp: i64::from(own),
        dotted_parents: Vec::new(),
    })
}

fn commit_data(own: u8, parents: &[u8], subject: &str) -> CommitData {
    CommitData {
        sha: sha(own),
        parents: parents.iter().map(|parent| sha(*parent)).collect(),
        author_name: "Author".into(),
        author_email: "author@example.com".into(),
        commit_timestamp: i64::from(own),
        author_timestamp: i64::from(own),
        committer_name: "Author".into(),
        committer_email: "author@example.com".into(),
        committer_timestamp: i64::from(own),
        subject: subject.to_string().into(),
        message: subject.to_string().into(),
    }
}

async fn project_with_commits(cx: &mut TestAppContext) -> Entity<Project> {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        Path::new("/project"),
        json!({
            ".git": {},
            "file.txt": "content",
        }),
    )
    .await;
    fs.set_graph_commits(
        Path::new("/project/.git"),
        vec![
            graph_commit(1, &[2], &["HEAD -> main"]),
            graph_commit(2, &[3], &["tag: v1.0"]),
            graph_commit(3, &[], &[]),
        ],
    );
    fs.set_commit_data(
        Path::new("/project/.git"),
        [
            (commit_data(1, &[2], "Third"), false),
            (commit_data(2, &[3], "Second"), false),
            (commit_data(3, &[], "First"), false),
        ],
    );
    let project = Project::test(fs.clone(), [Path::new("/project")], cx).await;
    cx.run_until_parked();
    project
}

fn open_table(project: &Entity<Project>, cx: &mut VisualTestContext) -> Entity<CommitTable> {
    let table = create_table(project, cx);
    draw_table(&table, cx);
    table
}

fn create_table(project: &Entity<Project>, cx: &mut VisualTestContext) -> Entity<CommitTable> {
    let repository = project.read_with(&*cx, |project, cx| {
        project
            .active_repository(cx)
            .expect("the project should have a repository")
    });
    let workspace = cx.new_window_entity(|window, cx| {
        workspace::MultiWorkspace::test_new(project.clone(), window, cx)
    });
    let workspace = workspace.read_with(&*cx, |multi, _| multi.workspace().downgrade());
    let table = cx.new_window_entity(|window, cx| {
        CommitTable::new(
            workspace,
            LogAppProperties::default(),
            LogTabProperties::default(),
            window,
            cx,
        )
    });
    table.update(cx, |table, cx| table.set_repository(Some(repository), cx));
    cx.run_until_parked();
    table
}

fn draw_table(table: &Entity<CommitTable>, cx: &mut VisualTestContext) {
    let table = table.clone();
    cx.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| {
        table.into_any_element()
    });
    cx.run_until_parked();
}

#[gpui::test]
async fn a_history_streamed_in_chunks_is_shown_whole_once_loaded(cx: &mut TestAppContext) {
    const COMMIT_COUNT: u32 = 5 * git::repository::GRAPH_CHUNK_SIZE as u32 + 7;
    init_test(cx);
    let numbered_sha =
        |number: u32| Oid::from_bytes(&[&number.to_be_bytes()[..], &[1; 16]].concat()).unwrap();
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        Path::new("/project"),
        json!({ ".git": {}, "file.txt": "content" }),
    )
    .await;
    fs.set_graph_commits(
        Path::new("/project/.git"),
        (0..COMMIT_COUNT)
            .map(|number| {
                Arc::new(InitialGraphCommitData {
                    sha: numbered_sha(number),
                    parents: (number + 1 < COMMIT_COUNT)
                        .then(|| numbered_sha(number + 1))
                        .into_iter()
                        .collect(),
                    ref_names: if number == 0 {
                        vec!["HEAD -> main".into()]
                    } else {
                        Vec::new()
                    },
                    committer_timestamp: i64::from(COMMIT_COUNT - number),
                    dotted_parents: Vec::new(),
                })
            })
            .collect(),
    );
    let project = Project::test(fs.clone(), [Path::new("/project")], cx).await;
    cx.run_until_parked();
    let cx = cx.add_empty_window();
    let table = open_table(&project, cx);

    table.read_with(&*cx, |table, _| {
        assert_eq!(table.row_count(), COMMIT_COUNT as usize);
        assert_eq!(
            table
                .displayed
                .as_ref()
                .and_then(|displayed| displayed.contained_in_head.as_ref())
                .map(|contained| contained.iter().filter(|reachable| **reachable).count()),
            Some(COMMIT_COUNT as usize),
            "every commit of a linear history is reachable from HEAD"
        );
    });
}

#[gpui::test]
async fn history_loads_once_the_table_is_first_drawn(cx: &mut TestAppContext) {
    init_test(cx);
    let project = project_with_commits(cx).await;
    let cx = cx.add_empty_window();
    let table = create_table(&project, cx);
    let repository = project.read_with(&*cx, |project, cx| {
        project
            .active_repository(cx)
            .expect("the project should have a repository")
    });
    let log_source = table.read_with(&*cx, |table, _| table.log_source());

    table.read_with(&*cx, |table, _| assert_eq!(table.row_count(), 0));
    repository.read_with(&*cx, |repository, _| {
        assert!(
            repository
                .get_graph_data(log_source.clone(), LOG_ORDER)
                .is_none(),
            "a table that was never drawn shouldn't load the history"
        )
    });

    draw_table(&table, cx);
    table.read_with(&*cx, |table, _| assert_eq!(table.row_count(), 3));
}

async fn table_as_window(
    commits: Vec<Arc<InitialGraphCommitData>>,
    cx: &mut TestAppContext,
) -> (Entity<CommitTable>, &mut VisualTestContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        Path::new("/project"),
        json!({ ".git": {}, "file.txt": "content" }),
    )
    .await;
    fs.set_graph_commits(Path::new("/project/.git"), commits);
    let project = Project::test(fs, [Path::new("/project")], cx).await;
    cx.run_until_parked();
    let repository = project.read_with(cx, |project, cx| {
        project
            .active_repository(cx)
            .expect("the project should have a repository")
    });
    let workspace = cx
        .add_window(|window, cx| workspace::MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = workspace
        .read_with(cx, |multi, _| multi.workspace().downgrade())
        .expect("the window is open");
    cx.add_window_view(|window, cx| {
        let mut table = CommitTable::new(
            workspace,
            LogAppProperties::default(),
            LogTabProperties::default(),
            window,
            cx,
        );
        table.set_repository(Some(repository), cx);
        table
    })
}

fn shows_progress(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        let accent = cx.theme().colors().text_accent;
        let height = PROGRESS_STRIPE_HEIGHT.scale(window.scale_factor());
        window
            .painted_quads()
            .iter()
            .any(|quad| quad.bounds.size.height == height && quad.background == accent.into())
    })
}

fn status_text(table: &Entity<CommitTable>, cx: &VisualTestContext) -> String {
    table.read_with(cx, |table, _| table.status().0.to_string())
}

/// Every text that takes the place of the commits until nothing is left to do.
fn film_status(table: &Entity<CommitTable>, cx: &mut VisualTestContext) -> Vec<String> {
    let mut texts = vec![status_text(table, cx)];
    while cx.executor().tick() {
        texts.push(status_text(table, cx));
    }
    texts.dedup();
    texts
}

#[gpui::test]
async fn only_a_slow_history_shows_that_it_loads(cx: &mut TestAppContext) {
    init_test(cx);
    let (table, cx) = table_as_window(vec![graph_commit(1, &[], &["HEAD -> main"])], cx).await;
    cx.run_until_parked();
    assert!(!shows_progress(cx));

    table.update(cx, |table, cx| {
        table.set_loading(true, cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(
        !shows_progress(cx),
        "a history that loads at once doesn't flash the stripe"
    );
    cx.executor().advance_clock(ui::LOADING_SHOW_DELAY);
    cx.run_until_parked();
    assert!(shows_progress(cx), "a slow one shows the stripe");

    cx.executor().advance_clock(ui::LOADING_MIN_VISIBLE);
    table.update(cx, |table, cx| {
        table.set_loading(false, cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(!shows_progress(cx), "the stripe goes with the work");

    table.update(cx, |table, cx| {
        table.displayed = None;
        table.set_loading(true, cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(status_text(&table, cx), "");
    cx.executor().advance_clock(ui::LOADING_SHOW_DELAY);
    cx.run_until_parked();
    assert_eq!(status_text(&table, cx), LOADING_STATUS);
}

#[gpui::test]
async fn an_empty_history_is_called_empty_only_once_it_is_known(cx: &mut TestAppContext) {
    init_test(cx);
    let (table, cx) = table_as_window(Vec::new(), cx).await;
    table.update(cx, |table, cx| {
        table.displayed = None;
        table.schedule_reload(cx);
    });
    assert_eq!(film_status(&table, cx), ["", NO_COMMITS_STATUS]);

    table.update(cx, |table, cx| table.schedule_reload(cx));
    assert_eq!(
        film_status(&table, cx),
        [NO_COMMITS_STATUS],
        "loading it again keeps the text"
    );

    table.update(cx, |table, cx| {
        table.load_error = Some("broken".into());
        table.schedule_reload(cx);
    });
    assert_eq!(
        film_status(&table, cx),
        ["", NO_COMMITS_STATUS],
        "a history that failed to load wasn't known to be empty"
    );
}

#[gpui::test]
async fn keyboard_selection_follows_jtable_and_copies_hashes_oldest_first(cx: &mut TestAppContext) {
    init_test(cx);
    let project = project_with_commits(cx).await;
    let cx = cx.add_empty_window();
    let table = open_table(&project, cx);

    table.read_with(&*cx, |table, _| assert_eq!(table.row_count(), 3));

    table.update_in(cx, |table, window, cx| {
        table.select_next(&menu::SelectNext, window, cx)
    });
    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits(), vec![sha(1)])
    });

    table.update_in(cx, |table, window, cx| {
        table.extend_selection_down(&ExtendSelectionDown, window, cx)
    });
    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits(), vec![sha(1), sha(2)])
    });

    table.update_in(cx, |table, window, cx| {
        table.copy_revision_number(&CopyRevisionNumber, window, cx)
    });
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(format!("{} {}", sha(2), sha(1)))
    );

    table.update_in(cx, |table, window, cx| {
        table.select_previous(&menu::SelectPrevious, window, cx)
    });
    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits(), vec![sha(1)])
    });

    table.update_in(cx, |table, window, cx| {
        table.select_all(&SelectAll, window, cx)
    });
    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits(), vec![sha(1), sha(2), sha(3)])
    });
}

#[gpui::test]
async fn jump_to_revision_prefers_references_then_hash_prefixes(cx: &mut TestAppContext) {
    init_test(cx);
    let project = project_with_commits(cx).await;
    let cx = cx.add_empty_window();
    let table = open_table(&project, cx);

    table.update_in(cx, |table, window, cx| {
        table.jump_to_revision("v1".into(), window, cx)
    });
    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits(), vec![sha(2)])
    });

    table.update_in(cx, |table, window, cx| {
        table.jump_to_revision("(030303)".into(), window, cx)
    });
    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits(), vec![sha(3)])
    });

    table.update_in(cx, |table, window, cx| {
        table.jump_to_revision("main".into(), window, cx)
    });
    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits(), vec![sha(1)])
    });

    table.update_in(cx, |table, window, cx| {
        table.jump_to_revision("no-such-ref".into(), window, cx)
    });
    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits(), vec![sha(1)]);
        assert_eq!(table.pending_jump, None);
    });
}

#[gpui::test]
async fn jump_to_revision_prefers_the_exact_reference_over_a_longer_one(cx: &mut TestAppContext) {
    init_test(cx);
    let project = project_with_commits(cx).await;
    let fs = project.read_with(cx, |project, _| project.fs().clone());
    fs.as_fake().set_graph_commits(
        Path::new("/project/.git"),
        vec![
            graph_commit(1, &[2], &["HEAD -> main", "v1-hotfix"]),
            graph_commit(2, &[], &["tag: v1"]),
        ],
    );
    let cx = cx.add_empty_window();
    let table = open_table(&project, cx);

    table.update_in(cx, |table, window, cx| {
        table.jump_to_revision("v1".into(), window, cx)
    });

    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits(), vec![sha(2)])
    });
}

#[gpui::test]
async fn right_click_outside_a_multiple_selection_selects_the_clicked_commit(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let project = project_with_commits(cx).await;
    let cx = cx.add_empty_window();
    let table = open_table(&project, cx);

    table.update_in(cx, |table, window, cx| {
        table.select_first(&menu::SelectFirst, window, cx);
        table.extend_selection_down(&ExtendSelectionDown, window, cx);
        table.handle_row_secondary_mouse_down(1, &MouseDownEvent::default(), window, cx);
    });
    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits(), vec![sha(1), sha(2)])
    });

    table.update_in(cx, |table, window, cx| {
        table.handle_row_secondary_mouse_down(2, &MouseDownEvent::default(), window, cx);
    });
    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits(), vec![sha(3)])
    });
}

#[gpui::test]
async fn undo_commit_in_a_filtered_log_resets_to_the_real_parent(cx: &mut TestAppContext) {
    init_test(cx);
    let project = project_with_commits(cx).await;
    let fs = project.read_with(cx, |project, _| project.fs().clone());
    let fs = fs.as_fake();
    let other_author = CommitData {
        author_name: "Other".into(),
        author_email: "other@example.com".into(),
        ..commit_data(2, &[3], "Second")
    };
    fs.set_commit_data(
        Path::new("/project/.git"),
        [
            (commit_data(1, &[2], "Third"), false),
            (other_author, false),
            (commit_data(3, &[], "First"), false),
        ],
    );
    let repository = project.read_with(cx, |project, cx| {
        project
            .active_repository(cx)
            .expect("the project should have a repository")
    });
    let cx = cx.add_empty_window();
    let table = create_table(&project, cx);
    table.update(cx, |table, cx| {
        table.set_filter(
            LogFilter {
                authors: vec!["Author <author@example.com>".into()],
                ..LogFilter::default()
            },
            cx,
        )
    });
    draw_table(&table, cx);
    draw_table(&table, cx);
    draw_table(&table, cx);
    table.update_in(cx, |table, window, cx| {
        table.select_first(&menu::SelectFirst, window, cx)
    });
    let commit = table.read_with(&*cx, |table, _| {
        assert_eq!(table.row_count(), 2);
        table.selected_menu_commits().remove(0)
    });
    assert_eq!(commit.parents, vec![sha(2)]);
    let unloaded = MenuCommit {
        parents: vec![sha(3)],
        data: None,
        ..commit.clone()
    };

    for commit in [commit, unloaded] {
        for _ in 0..2 {
            let askpass = askpass::AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {});
            let committed = repository.update(cx, |repository, cx| {
                repository.commit(
                    "Commit".into(),
                    None,
                    git::repository::CommitOptions {
                        allow_empty: true,
                        ..Default::default()
                    },
                    askpass,
                    cx,
                )
            });
            cx.run_until_parked();
            committed
                .await
                .expect("the commit job should finish")
                .expect("the commit should succeed");
        }
        fs.with_git_state(Path::new("/project/.git"), true, |state| {
            let outdated = state.commit_history.len() - 2;
            state.commit_history.drain(..outdated);
            for (snapshot, own) in state.commit_history.iter_mut().zip([3, 2]) {
                snapshot.sha = sha(own).to_string();
            }
            state.refs.insert("HEAD".into(), sha(1).to_string());
        })
        .expect("seed the history");
        let context = BranchContext::new(
            table.read_with(&*cx, |table, _| table.workspace.clone()),
            repository.clone(),
        );
        cx.update(|window, cx| reset_dialog::undo_commit(context, commit, window, cx));
        cx.run_until_parked();

        let head = fs
            .with_git_state(Path::new("/project/.git"), false, |state| {
                state.refs.get("HEAD").cloned()
            })
            .expect("read HEAD");
        assert_eq!(head, Some(sha(2).to_string()));
    }
}

#[gpui::test]
async fn a_failed_undo_commit_keeps_the_commit_message_draft(cx: &mut TestAppContext) {
    init_test(cx);
    let project = project_with_commits(cx).await;
    let repository = project.read_with(cx, |project, cx| {
        project
            .active_repository(cx)
            .expect("the project should have a repository")
    });
    let (multi_workspace, cx) = cx.add_window_view(|window, cx| {
        workspace::MultiWorkspace::test_new(project.clone(), window, cx)
    });
    let workspace = multi_workspace.read_with(&*cx, |multi, _| multi.workspace().clone());
    let panel = workspace.update_in(cx, crate::git_panel::GitPanel::new_test);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_panel(panel.clone(), window, cx)
    });
    cx.run_until_parked();
    let buffer = panel.read_with(&*cx, |panel, cx| panel.commit_message_buffer(cx));
    buffer.update(cx, |buffer, cx| buffer.set_text("Merge draft", cx));
    let commit = MenuCommit {
        sha: sha(1),
        parents: vec![sha(2)],
        labels: Vec::new(),
        data: Some(Arc::new(commit_data(1, &[2], "Third"))),
    };
    let context = BranchContext::new(workspace.downgrade(), repository);

    cx.update(|window, cx| reset_dialog::undo_commit(context, commit, window, cx));
    cx.run_until_parked();

    let message = panel.read_with(&*cx, |panel, cx| {
        panel.commit_message_buffer(cx).read(cx).text()
    });
    assert_eq!(message, "Merge draft");
}

#[gpui::test]
async fn undoing_a_commit_during_an_amend_keeps_its_message(cx: &mut TestAppContext) {
    init_test(cx);
    let project = project_with_commits(cx).await;
    let fs = project.read_with(cx, |project, _| project.fs().clone());
    let fs = fs.as_fake();
    let repository = project.read_with(cx, |project, cx| {
        project
            .active_repository(cx)
            .expect("the project should have a repository")
    });
    let (multi_workspace, cx) = cx.add_window_view(|window, cx| {
        workspace::MultiWorkspace::test_new(project.clone(), window, cx)
    });
    let workspace = multi_workspace.read_with(&*cx, |multi, _| multi.workspace().clone());
    let panel = workspace.update_in(cx, crate::git_panel::GitPanel::new_test);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_panel(panel.clone(), window, cx)
    });
    for _ in 0..2 {
        let askpass = askpass::AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {});
        let committed = repository.update(cx, |repository, cx| {
            repository.commit(
                "Commit".into(),
                None,
                git::repository::CommitOptions {
                    allow_empty: true,
                    ..Default::default()
                },
                askpass,
                cx,
            )
        });
        cx.run_until_parked();
        committed
            .await
            .expect("the commit job should finish")
            .expect("the commit should succeed");
    }
    fs.with_git_state(Path::new("/project/.git"), true, |state| {
        let outdated = state.commit_history.len() - 2;
        state.commit_history.drain(..outdated);
        for (snapshot, own) in state.commit_history.iter_mut().zip([3, 2]) {
            snapshot.sha = sha(own).to_string();
        }
        state.refs.insert("HEAD".into(), sha(1).to_string());
    })
    .expect("seed the history");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    panel.update(cx, |panel, cx| panel.set_amend_pending(true, cx));
    cx.run_until_parked();
    let commit = MenuCommit {
        sha: sha(1),
        parents: vec![sha(2)],
        labels: Vec::new(),
        data: Some(Arc::new(commit_data(1, &[2], "Third"))),
    };
    let context = BranchContext::new(workspace.downgrade(), repository);

    cx.update(|window, cx| reset_dialog::undo_commit(context, commit, window, cx));
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();

    let (amend_pending, message) = panel.read_with(&*cx, |panel, cx| {
        (
            panel.amend_pending(),
            panel.commit_message_buffer(cx).read(cx).text(),
        )
    });
    assert!(!amend_pending);
    assert!(message.starts_with("Third"), "{message:?}");
}

#[gpui::test]
async fn go_to_parent_and_child_follow_graph_edges(cx: &mut TestAppContext) {
    init_test(cx);
    let project = project_with_commits(cx).await;
    let cx = cx.add_empty_window();
    let table = open_table(&project, cx);

    table.update_in(cx, |table, window, cx| {
        table.select_first(&menu::SelectFirst, window, cx);
        table.go_to_parent_commit(&GoToParentCommit, window, cx);
    });
    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits(), vec![sha(2)])
    });

    table.update_in(cx, |table, window, cx| {
        table.go_to_child_commit(&GoToChildCommit, window, cx)
    });
    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits(), vec![sha(1)])
    });

    table.update_in(cx, |table, window, cx| {
        table.select_all(&SelectAll, window, cx);
        table.go_to_parent_commit(&GoToParentCommit, window, cx);
    });
    table.read_with(&*cx, |table, _| {
        assert_eq!(table.selected_commits().len(), 3)
    });
}

#[gpui::test]
async fn cherry_pick_is_enabled_only_for_selections_not_already_being_picked(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let project = project_with_commits(cx).await;
    let cx = cx.add_empty_window();
    let table = open_table(&project, cx);

    table.read_with(&*cx, |table, _| assert!(!table.can_cherry_pick()));

    table.update_in(cx, |table, window, cx| {
        table.select_last(&menu::SelectLast, window, cx)
    });
    table.read_with(&*cx, |table, _| assert!(table.can_cherry_pick()));

    table.update(cx, |table, _| {
        table.cherry_picks_in_progress.insert(sha(3));
    });
    table.read_with(&*cx, |table, _| assert!(!table.can_cherry_pick()));

    table.update(cx, |table, cx| table.set_repository(None, cx));
    table.read_with(&*cx, |table, _| assert!(!table.can_cherry_pick()));
}

#[gpui::test]
async fn the_rows_stay_unseen_until_the_columns_that_size_themselves_are_sized(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let project = project_with_commits(cx).await;
    let cx = &mut VisualTestContext::from_window(cx.add_empty_window().window_handle(), cx);
    let table = create_table(&project, cx);
    let rows_are_revealed = |table: &Entity<CommitTable>, cx: &mut VisualTestContext| {
        table.read_with(&*cx, |table, _| {
            table.rows_gate.as_ref().is_some_and(ReadyGate::is_revealed)
        })
    };

    // Drawing starts the history, which has no rows yet to size any column.
    draw_table(&table, cx);
    cx.run_until_parked();
    assert!(
        table.read_with(&*cx, |table, _| table.row_count() > 0),
        "the history has loaded"
    );

    // The author and date columns size themselves from the commits' metadata, which loads as the
    // rows are drawn: until then they would be squeezed, and then jump.
    draw_table(&table, cx);
    assert!(
        !rows_are_revealed(&table, cx),
        "rows whose columns are not sized yet are drawn unseen"
    );

    // Each frame sees the metadata the one before it loaded.
    let mut frames = 0;
    while !rows_are_revealed(&table, cx) && frames < 5 {
        cx.run_until_parked();
        draw_table(&table, cx);
        frames += 1;
    }
    assert!(
        rows_are_revealed(&table, cx),
        "the rows are shown once their columns are sized, within a few frames"
    );
}
