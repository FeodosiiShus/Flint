use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::TestAppContext;
use serde_json::json;

use crate::{
    AppState, CHECKOUT_MAX_AGE, ToggleReview,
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
    test.expect_changes(&[&changed]).await;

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
    test.expect_changes(&[]).await;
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
}
