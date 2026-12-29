use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::{App, TestAppContext};
use serde_json::json;

use super::Refresh;
use crate::{
    AgentsWindow, AppState, CHECKOUT_MAX_AGE, ToggleReview,
    thread::ChangesState,
    worktree_scenario_tests::{AgentsTest, Fixture, git},
};

fn text(path: &Path) -> &str {
    path.to_str().expect("temporary paths are unicode")
}

async fn session_in(folder: &Path, cx: &mut TestAppContext) -> AgentsTest {
    let mut test = AgentsTest::open(folder, cx).await;
    let app_state = test
        .view
        .read_with(&test.cx, |this, _| this.app_state.clone());
    test.cx.update(|_, cx| AppState::set_global(app_state, cx));
    test.write_task("fix the build");
    test.start().await;
    test.cx.dispatch_action(ToggleReview);
    test.cx.run_until_parked();
    let mut frames = 0;
    while test.bounds("inspector-changes-header").is_none() && frames < 20 {
        test.cx.executor().advance_clock(Duration::from_millis(400));
        frames += 1;
    }
    test.expect_bounds("inspector-changes-header");
    test
}

fn refresh(test: &mut AgentsTest) {
    test.cx.executor().advance_clock(CHECKOUT_MAX_AGE);
    test.cx.deactivate_window();
    test.cx.update(|window, _| window.activate_window());
    test.cx.run_until_parked();
}

fn counted_lines(window: &AgentsWindow, cx: &App) -> Option<(usize, usize)> {
    let shown = window.sidebar.read(cx).summary(window.active_session?)?;
    Some((shown.lines_added, shown.lines_removed))
}

fn shown_changes(test: &AgentsTest) -> Vec<Vec<PathBuf>> {
    test.view.read_with(&test.cx, |this, cx| {
        this.sessions
            .iter()
            .map(|session| {
                let mut paths = session
                    .thread
                    .read(cx)
                    .changed_diffs()
                    .iter()
                    .map(|diff| diff.path().to_path_buf())
                    .collect::<Vec<_>>();
                paths.sort();
                paths
            })
            .collect()
    })
}

#[gpui::test]
async fn two_sessions_in_a_folder_share_changes_until_a_commit(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let changed = fixture.app.join("packages/web/index.ts");
    std::fs::write(&changed, "export const changed = 1\n").expect("the file is written");
    let mut test = session_in(&fixture.app, cx).await;
    let first = test.view.read_with(&test.cx, |this, _| {
        this.active_session.expect("a session is active")
    });
    test.view.update_in(&mut test.cx, |this, window, cx| {
        this.spawn_session(first, "more work".to_string(), None, window, cx);
    });
    test.cx.run_until_parked();
    test.wait("both sessions show the changed file", |this, cx| {
        this.sessions.len() == 2
            && this.sessions.iter().all(|session| {
                session
                    .thread
                    .read(cx)
                    .changed_diffs()
                    .iter()
                    .any(|diff| diff.path() == changed.as_path())
            })
    })
    .await;
    assert_eq!(
        shown_changes(&test),
        vec![vec![changed.clone()], vec![changed.clone()]]
    );

    git(&fixture.app, &["add", "packages/web/index.ts"]);
    git(&fixture.app, &["commit", "-m", "second"]);
    refresh(&mut test);
    test.wait("both sessions lose the committed file", |this, cx| {
        this.sessions.len() == 2
            && this
                .sessions
                .iter()
                .all(|session| session.thread.read(cx).changed_diffs().is_empty())
    })
    .await;
    assert_eq!(
        shown_changes(&test),
        vec![Vec::<PathBuf>::new(), Vec::<PathBuf>::new()]
    );
}

#[gpui::test]
async fn a_subagent_worktree_change_is_listed_in_the_session(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("subagent");
    let changed = worktree.join("packages/web/index.ts");
    std::fs::write(&changed, "export const subagent = 1\n").expect("the file is written");
    let mut test = session_in(&fixture.app, cx).await;
    test.launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "cwd": text(&worktree), "capabilities": {"cancel": {}}}),
    );
    test.cx.run_until_parked();
    refresh(&mut test);
    test.expect_changes(&[&changed]).await;
}

#[gpui::test]
async fn a_repository_inside_the_folder_is_listed_but_another_sessions_worktree_is_not(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let inner = fixture.app.join("vendor/inner");
    std::fs::create_dir_all(&inner).expect("the folder is made");
    git(&inner, &["init", "-b", "main"]);
    let changed = inner.join("inner.txt");
    std::fs::write(&changed, "one\n").expect("the file is written");
    git(&inner, &["add", "."]);
    git(&inner, &["commit", "-m", "inner"]);
    std::fs::write(&changed, "two\n").expect("the file is written");
    let worktree = fixture.app.join("trees/other");
    git(
        &fixture.app,
        &["worktree", "add", "-b", "other", text(&worktree)],
    );
    let other_changed = worktree.join("packages/web/index.ts");
    std::fs::write(&other_changed, "export const other = 1\n").expect("the file is written");

    let mut test = session_in(&fixture.app, cx).await;
    test.expect_changes(&[&changed]).await;

    let late = fixture.app.join("trees/late");
    git(
        &fixture.app,
        &["worktree", "add", "-b", "late", text(&late)],
    );
    std::fs::write(late.join("late.txt"), "late\n").expect("the file is written");
    let own = fixture.app.join("own.txt");
    std::fs::write(&own, "own\n").expect("the file is written");
    refresh(&mut test);
    test.expect_changes(&[&own, &changed]).await;
}

#[gpui::test]
async fn a_folder_that_becomes_a_repository_shows_its_own_changes(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    std::fs::write(fixture.app.join(".git/info/exclude"), "scratch/\n")
        .expect("the file is written");
    let scratch = fixture.app.join("scratch");
    std::fs::create_dir_all(&scratch).expect("the folder is made");
    let note = scratch.join("note.txt");
    std::fs::write(&note, "one\n").expect("the file is written");
    let mut test = session_in(&scratch, cx).await;
    test.expect_changes(&[]).await;

    git(&scratch, &["init", "-b", "own"]);
    test.view.update(&mut test.cx, |this, cx| {
        let id = this.active_session.expect("a session is active");
        this.read_checkout(id, Duration::ZERO, cx);
    });
    test.expect_changes(&[&note]).await;
    test.wait("the branch of the new repository is shown", |this, _| {
        this.active_session()
            .is_some_and(|session| session.branch.as_deref() == Some("own"))
    })
    .await;
}

#[gpui::test]
async fn git_initialized_below_an_outer_repository_replaces_its_files_in_the_review(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let workspace = fixture.app.join("workspace");
    std::fs::create_dir_all(workspace.join("src")).expect("the folders are made");
    let readme = workspace.join("README.md");
    let notes = workspace.join("notes.txt");
    let app = workspace.join("src/app.ts");
    std::fs::write(&readme, "# Flint regression workspace\n").expect("the file is written");
    std::fs::write(&notes, "A short note.\n").expect("the file is written");
    std::fs::write(&app, "export const greet = 1\n").expect("the file is written");
    git(&fixture.app, &["add", "workspace"]);
    let mut test = session_in(&workspace, cx).await;
    test.expect_changes(&[&readme, &notes, &app]).await;

    git(&workspace, &["init", "-b", "main"]);
    git(&workspace, &["add", "--all"]);
    git(&workspace, &["commit", "-m", "baseline"]);
    refresh(&mut test);
    test.expect_changes(&[]).await;

    let calculator = workspace.join("src/calculator.js");
    std::fs::write(&calculator, "export const answer = 42\n").expect("the file is written");
    refresh(&mut test);
    test.expect_changes(&[&calculator]).await;
}

#[gpui::test]
async fn a_branch_switched_where_the_agent_works_is_shown(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("agent");
    let edited = worktree.join("packages/web/index.ts");
    let committed = std::fs::read_to_string(&edited).expect("the file is there");
    let mut test = session_in(&fixture.app, cx).await;
    test.edit(&edited, &committed, "export const agent = 1\n")
        .await;
    let works_on = |this: &AgentsWindow, branch: &str| {
        this.active_session()
            .and_then(|session| session.working.as_ref())
            .is_some_and(|working| working.branch.as_deref() == Some(branch))
    };
    test.wait("the agent works in the worktree", |this, _| {
        works_on(this, "agent")
    })
    .await;
    test.expect_changes(&[&edited]).await;

    git(&worktree, &["switch", "-c", "moved"]);
    test.view.update(&mut test.cx, |this, cx| {
        for changes in this.folder_changes.values() {
            changes
                .update(cx, |changes, cx| changes.refresh(Refresh::Everything, cx))
                .expect("the folder is followed");
        }
    });
    test.wait("the switched branch is shown", |this, _| {
        works_on(this, "moved")
    })
    .await;
}

#[gpui::test]
async fn an_empty_new_file_does_not_hold_back_the_counts_of_a_hidden_window(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let mut test = session_in(&fixture.app, cx).await;
    test.expect_changes(&[]).await;
    test.cx
        .simulate_visibility_change(gpui::WindowVisibility::Hidden);
    test.cx.run_until_parked();

    std::fs::write(fixture.app.join("empty.txt"), "").expect("the file is written");
    std::fs::write(fixture.app.join("three.txt"), "1\n2\n3\n").expect("the file is written");
    test.view.update(&mut test.cx, |this, cx| {
        let id = this.active_session.expect("a session is active");
        this.read_checkout(id, Duration::ZERO, cx);
    });
    test.wait("the sidebar counts the lines", |this, cx| {
        counted_lines(this, cx) == Some((3, 0))
    })
    .await;
}

#[gpui::test]
async fn a_session_in_a_linked_worktree_shows_that_it_is_one(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let linked = fixture.linked_worktree("linked");
    let mut test = session_in(&linked, cx).await;
    test.wait("the linked worktree is shown", |this, _| {
        this.active_session()
            .is_some_and(|session| session.worktree.is_some())
    })
    .await;
    let shown = test.view.read_with(&test.cx, |this, cx| {
        let session = this.active_session().expect("a session is active");
        (
            session.worktree.is_some(),
            session.branch.clone(),
            session.view.read(cx).is_linked_worktree(),
            this.store.read(cx).entry(session.id).cloned(),
        )
    });
    assert!(shown.0);
    assert_eq!(shown.1.as_deref(), Some("linked"));
    assert!(shown.2);
    let stored = shown.3.expect("the session is stored");
    assert_eq!(stored.branch.as_deref(), Some("linked"));
    assert!(stored.is_linked_worktree);
}

#[gpui::test]
async fn a_file_edited_in_a_repository_below_a_folder_without_git_is_listed(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let notes = fixture.root.join("notes");
    let inner = notes.join("inner");
    std::fs::create_dir_all(&inner).expect("the folder is made");
    git(&inner, &["init", "-b", "main"]);
    let edited = inner.join("inner.txt");
    std::fs::write(&edited, "one\n").expect("the file is written");
    git(&inner, &["add", "."]);
    git(&inner, &["commit", "-m", "inner"]);
    let mut test = session_in(&notes, cx).await;
    test.wait("the folder has no repository", |this, cx| {
        this.active_session().is_some_and(|session| {
            session.thread.read(cx).changes_state() == &ChangesState::NoRepository
        })
    })
    .await;
    test.edit(&edited, "one\n", "two\n").await;
    refresh(&mut test);
    test.expect_changes(&[&edited]).await;
    test.wait("the sidebar counts the lines", |this, cx| {
        counted_lines(this, cx) == Some((1, 1))
    })
    .await;
}
