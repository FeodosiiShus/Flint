//! Git changed from outside, as by `git stash` in a terminal, shows in the open session's Changes.

use std::path::Path;
use std::time::Duration;

use gpui::TestAppContext;
use serde_json::json;

use super::{AgentsTest, Fixture, git, text};
use crate::{AppState, ToggleReview};

const CHANGED_FILE: &str = "inspector-change-name-0";
const NO_CHANGES: &str = "inspector-changes-empty";

pub(super) async fn session_with_changes_shown(
    folder: &Path,
    cx: &mut TestAppContext,
) -> AgentsTest {
    let mut test = AgentsTest::open(folder, cx).await;
    // The side panel is made only with the global state, which the app always has.
    let app_state = test
        .view
        .read_with(&test.cx, |this, _| this.app_state.clone());
    test.cx.update(|_, cx| AppState::set_global(app_state, cx));
    test.write_task("fix the build");
    test.start().await;
    // Not a click: the start page is still leaving over the button.
    test.cx.dispatch_action(ToggleReview);
    test.cx.run_until_parked();
    // Each part comes in on the test clock, once what holds it is on screen.
    let mut frames = 0;
    while test.bounds("inspector-changes-header").is_none() && frames < 20 {
        test.cx.executor().advance_clock(Duration::from_millis(400));
        frames += 1;
    }
    test.expect_bounds("inspector-changes-header");
    test
}

impl AgentsTest {
    /// Real time for the events of the file system to arrive, then test time for the reads
    /// that they ask for.
    #[allow(clippy::disallowed_methods)]
    async fn let_time_pass(&mut self) {
        std::thread::sleep(Duration::from_millis(20));
        self.cx.executor().advance_clock(Duration::from_millis(500));
        self.cx.run_until_parked();
    }

    async fn wait_until_painted(&mut self, selector: &str, expectation: &str) {
        for _ in 0..500 {
            if self.bounds(selector).is_some() {
                return;
            }
            self.let_time_pass().await;
        }
        panic!("never shown: {expectation}");
    }

    fn checkout_reads(&mut self) -> usize {
        self.view.read_with(&self.cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .checkout_reads
        })
    }

    /// Lets the reads that are still due run.
    async fn settle_reads(&mut self) {
        for _ in 0..30 {
            self.let_time_pass().await;
        }
    }
}

async fn stash_and_pop_show_in_changes(folder: &Path, cx: &mut TestAppContext) {
    let file = folder.join("packages/web/index.ts");
    let mut test = session_with_changes_shown(folder, cx).await;
    let new_text = "export {}\nexport const one = 1\n";
    std::fs::write(&file, new_text).expect("the file is written");
    test.launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit",
            "kind": "edit", "status": "completed", "content": [{"type": "diff",
                "path": text(&file), "oldText": "export {}\n", "newText": new_text}]}),
    );
    test.cx.run_until_parked();
    test.wait_until_painted(CHANGED_FILE, "the agent's change")
        .await;
    test.settle_reads().await;

    git(folder, &["stash", "push", "--", "packages/web/index.ts"]);
    test.wait_until_painted(NO_CHANGES, "no changes after `git stash`")
        .await;

    git(folder, &["stash", "pop"]);
    test.wait_until_painted(CHANGED_FILE, "the change after `git stash pop`")
        .await;

    test.settle_reads().await;
    let reads = test.checkout_reads();
    test.settle_reads().await;
    assert_eq!(
        test.checkout_reads(),
        reads,
        "Git runs while nothing changes"
    );
}

#[gpui::test]
async fn stash_in_a_terminal_updates_changes_of_a_folder(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    stash_and_pop_show_in_changes(&fixture.app, cx).await;
}

#[gpui::test]
async fn stash_in_a_terminal_updates_changes_of_a_linked_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    stash_and_pop_show_in_changes(&worktree, cx).await;
}

/// Checks a branch out in a terminal, first on the start page and then in a running session.
async fn checkouts_show_in_the_window(folder: &Path, cx: &mut TestAppContext) {
    let mut test = AgentsTest::open(folder, cx).await;
    let before = git(folder, &["branch", "--show-current"]);
    assert_eq!(test.start_page_branch(), Some(before));

    git(folder, &["checkout", "-b", "chosen-before"]);
    test.wait_for_branch(
        "the start page",
        "chosen-before",
        AgentsTest::start_page_branch,
    )
    .await;

    test.write_task("fix the build");
    test.start().await;
    test.wait_for_branch("the session", "chosen-before", AgentsTest::session_branch)
        .await;
    git(folder, &["checkout", "-b", "test/agents-local"]);
    test.wait_for_branch(
        "the session",
        "test/agents-local",
        AgentsTest::session_branch,
    )
    .await;
}

impl AgentsTest {
    fn start_page_branch(&mut self) -> Option<String> {
        self.view.read_with(&self.cx, |this, _| {
            this.checkouts
                .current_branch()
                .map(|branch| branch.to_string())
        })
    }

    fn session_branch(&mut self) -> Option<String> {
        self.session().branch
    }

    async fn wait_for_branch(
        &mut self,
        place: &str,
        expected: &str,
        shown: fn(&mut Self) -> Option<String>,
    ) {
        for _ in 0..500 {
            if shown(self).as_deref() == Some(expected) {
                return;
            }
            self.let_time_pass().await;
        }
        panic!("git is on {expected}, but {place} shows {:?}", shown(self));
    }
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_folder(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    checkouts_show_in_the_window(&fixture.app, cx).await;
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_subfolder(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    checkouts_show_in_the_window(&fixture.app.join("packages/web"), cx).await;
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_linked_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    checkouts_show_in_the_window(&worktree, cx).await;
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_folder_behind_a_symlink(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let link = fixture.root.join("link");
    std::os::unix::fs::symlink(&fixture.app, &link).expect("the link is made");
    checkouts_show_in_the_window(&link, cx).await;
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_subfolder_behind_a_symlink(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let link = fixture.root.join("web");
    std::os::unix::fs::symlink(fixture.app.join("packages/web"), &link).expect("the link is made");
    checkouts_show_in_the_window(&link, cx).await;
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_submodule(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (_, submodule) = fixture.submodule();
    git(&submodule, &["checkout", "-B", "main"]);
    checkouts_show_in_the_window(&submodule, cx).await;
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_folder_whose_git_directory_is_a_symlink(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let store = fixture.root.join("store");
    std::fs::rename(fixture.app.join(".git"), &store).expect("the Git directory moves");
    std::os::unix::fs::symlink(&store, fixture.app.join(".git")).expect("the link is made");
    checkouts_show_in_the_window(&fixture.app, cx).await;
}

/// Temporary: reports what one change of the index costs, and fails to show it in the CI log.
#[gpui::test]
#[allow(clippy::disallowed_methods)]
async fn measure_reads_per_index_change(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = session_with_changes_shown(&fixture.app, cx).await;
    let mut report = Vec::new();
    for count in [1, 5, 20] {
        while test.view.read_with(&test.cx, |this, _| this.sessions.len()) < count {
            test.view.update_in(&mut test.cx, |this, window, cx| {
                let source = this.active_session.expect("a session is active");
                this.spawn_session(source, "more work".to_string(), None, window, cx);
            });
            test.cx.run_until_parked();
        }
        for run in 0..3 {
            test.settle_reads().await;
            let reads = |test: &AgentsTest| {
                test.view.read_with(&test.cx, |this, _| {
                    this.sessions
                        .iter()
                        .map(|session| {
                            let visible = this.active_session == Some(session.id);
                            (session.id, visible, session.checkout_reads)
                        })
                        .collect::<Vec<_>>()
                })
            };
            let before = reads(&test);
            std::fs::write(fixture.app.join(format!("measure-{count}-{run}")), "one\n")
                .expect("the file is written");
            let started = std::time::Instant::now();
            git(&fixture.app, &["add", "-A"]);
            let mut after = reads(&test);
            while after.iter().zip(&before).any(|(new, old)| new.2 == old.2)
                && started.elapsed() < Duration::from_secs(20)
            {
                test.cx.run_until_parked();
                test.cx.executor().advance_clock(Duration::from_millis(10));
                std::thread::sleep(Duration::from_millis(2));
                after = reads(&test);
            }
            let (done, finished) = std::sync::mpsc::channel();
            test.view.update(&mut test.cx, |this, cx| {
                for (id, _, _) in &after {
                    let done = done.clone();
                    this.queue_git_work(*id, cx, async move |_, _| {
                        done.send(()).ok();
                    });
                }
            });
            for _ in &after {
                while finished.try_recv().is_err() && started.elapsed() < Duration::from_secs(40) {
                    test.cx.run_until_parked();
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            let elapsed = started.elapsed().as_millis();
            let count_of = |visible: bool| {
                after
                    .iter()
                    .zip(&before)
                    .filter(|(new, _)| new.1 == visible)
                    .map(|(new, old)| new.2 - old.2)
                    .sum::<usize>()
            };
            report.push(format!(
                "sessions={} run={run} reads_visible={} reads_hidden={} all_read_ms={elapsed}",
                after.len(),
                count_of(true),
                count_of(false),
            ));
        }
    }
    panic!("MEASURE\n{}", report.join("\n"));
}
