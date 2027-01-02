//! Git changed from outside, as by `git stash` in a terminal, shows in the open session's Changes.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use gpui::TestAppContext;
use serde_json::json;

use super::{AgentsTest, Fixture, git, text};
use crate::{AppState, ToggleReview, acp::AgentCommand, harness::Harness};

const CHANGED_FILE: &str = "file-head-file-name";
const NO_CHANGES: &str = "inspector-changes-empty";
const COMMIT_BUTTON: &str = "inspector-commit-changes";

pub(super) async fn session_with_changes_shown(
    folder: &Path,
    cx: &mut TestAppContext,
) -> AgentsTest {
    session_with_harness_and_changes_shown(folder, None, cx).await
}

async fn session_with_harness_and_changes_shown(
    folder: &Path,
    harness: Option<Harness>,
    cx: &mut TestAppContext,
) -> AgentsTest {
    let mut test = AgentsTest::open(folder, cx).await;
    // The side panel is made only with the global state, which the app always has.
    let app_state = test
        .view
        .read_with(&test.cx, |this, _| this.app_state.clone());
    test.cx.update(|_, cx| AppState::set_global(app_state, cx));
    if let Some(harness) = harness {
        test.view.update_in(&mut test.cx, |this, _, _| {
            this.installed = vec![(
                harness,
                Some(AgentCommand {
                    program: PathBuf::from("/bin/kiro-cli"),
                    arguments: vec!["acp".to_string()],
                    environment: Vec::new(),
                }),
            )];
            this.selected_harness = harness;
        });
    }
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
    crate::sidebar::tests::end_turn(&test.launcher.agent());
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

/// A commit taken back by moving the branch only, which writes neither `HEAD` nor the index.
async fn a_commit_taken_back_shows_in_changes(
    folder: &Path,
    take_back: &[&str],
    cx: &mut TestAppContext,
) {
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
    crate::sidebar::tests::end_turn(&test.launcher.agent());
    test.cx.run_until_parked();
    test.wait_until_painted(CHANGED_FILE, "the agent's change")
        .await;
    test.settle_reads().await;
    git(
        folder,
        &["commit", "-q", "-m", "one", "--", "packages/web/index.ts"],
    );
    test.wait_until_painted(NO_CHANGES, "no changes after `git commit`")
        .await;
    test.settle_reads().await;

    git(folder, take_back);

    test.wait_until_painted(CHANGED_FILE, "the change that is uncommitted again")
        .await;
}

#[gpui::test]
async fn a_soft_reset_in_a_terminal_updates_changes_of_a_folder(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    a_commit_taken_back_shows_in_changes(&fixture.app, &["reset", "-q", "--soft", "HEAD~1"], cx)
        .await;
}

#[gpui::test]
async fn a_soft_reset_in_a_terminal_updates_changes_of_a_linked_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    a_commit_taken_back_shows_in_changes(&worktree, &["reset", "-q", "--soft", "HEAD~1"], cx).await;
}

#[gpui::test]
async fn a_ref_update_in_a_terminal_updates_changes_of_a_folder(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    a_commit_taken_back_shows_in_changes(&fixture.app, &["update-ref", "HEAD", "HEAD~1"], cx).await;
}

#[gpui::test]
async fn a_ref_update_in_a_terminal_updates_changes_of_a_linked_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    a_commit_taken_back_shows_in_changes(&worktree, &["update-ref", "HEAD", "HEAD~1"], cx).await;
}

/// The branches of the New Worktree form, as its list shows them.
fn listed_branches(test: &mut AgentsTest) -> Vec<String> {
    let list = test
        .form()
        .read_with(&test.cx, |form, _| form.branch_list().clone());
    list.read_with(&test.cx, |picker, _| {
        picker
            .delegate
            .visible_entries()
            .iter()
            .map(|entry| entry.name.to_string())
            .collect()
    })
}

#[gpui::test]
async fn branches_made_in_a_terminal_show_in_the_new_worktree_form(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "chosen"]);
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;
    test.name_branch("agent").await;
    test.choose_branch(&form, "chosen");

    git(&fixture.app, &["branch", "topic/one"]);
    test.wait_until_listed("topic/one", true).await;
    git(&fixture.app, &["branch", "-D", "topic/one"]);
    test.wait_until_listed("topic/one", false).await;
    fixture.publish("published");
    git(&fixture.app, &["fetch", "origin"]);
    test.wait_until_listed("origin/published", true).await;

    let request = form
        .read_with(&test.cx, |form, cx| form.request(cx))
        .expect("the form is complete");
    assert_eq!(request.branch_name(), "agent");
    let list = form.read_with(&test.cx, |form, _| form.branch_list().clone());
    let chosen = list.read_with(&test.cx, |picker, _| {
        picker.delegate.chosen().map(|entry| entry.name.to_string())
    });
    assert_eq!(chosen.as_deref(), Some("chosen"));
}

impl AgentsTest {
    async fn wait_until_listed(&mut self, branch: &str, is_listed: bool) {
        for _ in 0..500 {
            if listed_branches(self).iter().any(|name| name == branch) == is_listed {
                return;
            }
            self.let_time_pass().await;
        }
        panic!(
            "{branch} is listed should be {is_listed}, but the form lists {:?}",
            listed_branches(self)
        );
    }

    /// The worktrees of the start page with their branches, except the folder's own.
    async fn wait_for_other_worktrees(&mut self, expected: &[(&Path, Option<&str>)]) {
        let mut shown = Vec::new();
        for _ in 0..500 {
            shown = self.view.read_with(&self.cx, |this, _| {
                this.checkouts
                    .worktrees
                    .iter()
                    .filter(|worktree| !this.checkouts.is_current(worktree))
                    .map(|worktree| (worktree.path.clone(), worktree.branch.clone()))
                    .collect::<Vec<_>>()
            });
            let is_reached = shown
                .iter()
                .map(|(path, branch)| (path.as_path(), branch.as_deref()))
                .eq(expected.iter().copied());
            if is_reached {
                return;
            }
            self.let_time_pass().await;
        }
        panic!("the start page should offer {expected:?}, but it offers {shown:?}");
    }
}

/// Adds, moves and removes a worktree while the start page shows `folder`. `others` are the
/// worktrees that it offers all the time.
async fn worktrees_show_on_the_start_page(
    folder: &Path,
    added: &Path,
    others: &[(&Path, Option<&str>)],
    cx: &mut TestAppContext,
) {
    let mut test = AgentsTest::open(folder, cx).await;
    let with_added = |branch| [others, &[(added, branch)]].concat();
    // Without a branch nothing in `refs` changes.
    git(folder, &["worktree", "add", "--detach", text(added)]);
    test.wait_for_other_worktrees(&with_added(None)).await;
    git(added, &["checkout", "-b", "in-added"]);
    test.wait_for_other_worktrees(&with_added(Some("in-added")))
        .await;
    git(folder, &["worktree", "remove", text(added)]);
    test.wait_for_other_worktrees(others).await;
}

#[gpui::test]
async fn worktrees_made_in_a_terminal_show_on_the_start_page(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let added = fixture.root.join("zz-added");
    worktrees_show_on_the_start_page(&fixture.app, &added, &[], cx).await;
}

#[gpui::test]
async fn worktrees_made_in_a_terminal_show_on_the_start_page_of_a_linked_worktree(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let linked = fixture.linked_worktree("linked");
    let added = fixture.root.join("zz-added");
    let main = (fixture.app.as_path(), Some("main"));
    worktrees_show_on_the_start_page(&linked, &added, &[main], cx).await;
}

impl AgentsTest {
    pub(crate) async fn edit(&mut self, path: &Path, old_text: &str, new_text: &str) {
        std::fs::write(path, new_text).expect("the file is written");
        self.launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "tool_call", "toolCallId": path, "title": "Edit",
                "kind": "edit", "status": "completed", "content": [{"type": "diff",
                    "path": path, "oldText": old_text, "newText": new_text}]}),
        );
        self.cx.run_until_parked();
    }

    pub(super) fn report_command(&mut self, call: &str) {
        let agent = self.launcher.agent();
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "git",
                "kind": "execute", "status": "in_progress"}),
        );
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
                "status": "completed"}),
        );
    }

    /// Waits until both the list above the message field and the Changes tab have these files.
    pub(crate) async fn expect_changes(&mut self, expected: &[&Path]) {
        let mut expected = expected
            .iter()
            .map(|path| path.to_path_buf())
            .collect::<Vec<_>>();
        expected.sort();
        let mut shown = Vec::new();
        let mut rows = 0;
        for _ in 0..1000 {
            self.cx.run_until_parked();
            shown = self.view.read_with(&self.cx, |this, cx| {
                let session = this.active_session().expect("a session is active");
                let files = session.thread.read(cx).changed_diffs();
                files
                    .iter()
                    .map(|file| file.path().to_path_buf())
                    .collect::<Vec<_>>()
            });
            shown.sort();
            rows = self
                .cx
                .debug_bounds_with_prefix("file-head-file-name")
                .into_iter()
                .filter(|(name, _)| name.as_str() == "file-head-file-name")
                .count();
            if shown == expected && rows == expected.len() {
                return;
            }
            self.cx.executor().timer(Duration::from_millis(10)).await;
        }
        assert_eq!(shown, expected);
        assert_eq!(rows, expected.len(), "the files in the Changes tab");
    }
}

fn install_counting_opener(test: &mut AgentsTest) -> Arc<Mutex<Vec<PathBuf>>> {
    let folders = Arc::new(Mutex::new(Vec::new()));
    let recorded = folders.clone();
    test.cx.update(|_, cx| {
        git_ui_core::commit_window::set_commit_window_opener(
            move |request, _, _| {
                recorded
                    .lock()
                    .expect("the opener records its calls")
                    .push(request.folder.clone());
                request
                    .closed
                    .send(git_ui_core::commit_window::CommitWindowOutcome {
                        closed: true,
                        may_have_changed: false,
                    })
                    .expect("the outcome receiver is alive");
            },
            cx,
        );
    });
    folders
}

fn codex_moves_to(test: &mut AgentsTest, call: &str, folder: &Path) {
    test.launcher.agent().update(
        "session-1",
        json!({
            "sessionUpdate": "tool_call",
            "toolCallId": call,
            "title": "ls",
            "kind": "execute",
            "status": "completed",
            "rawInput": {"command": "ls", "cwd": text(folder)},
        }),
    );
    test.cx.run_until_parked();
}

async fn wait_for_working_folder(test: &mut AgentsTest, folder: &Path) {
    test.wait("the working folder moves", |this, cx| {
        this.active_session()
            .is_some_and(|session| session.thread.read(cx).working_directory() == folder)
    })
    .await;
}

fn hovered_tooltip(test: &mut AgentsTest, selector: &str) -> String {
    test.hover(selector);
    test.cx.executor().advance_clock(Duration::from_secs(2));
    test.cx.run_until_parked();
    test.draw();
    test.cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .flat_map(|node| {
                [
                    node.label().map(str::to_string),
                    node.value().map(str::to_string),
                ]
            })
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    })
}

#[gpui::test]
async fn the_commit_button_commits_the_worktrees_file_and_keeps_the_other(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    assert_eq!(git(&worktree, &["branch", "--show-current"]), "linked");
    let main_head = git(&fixture.app, &["rev-parse", "HEAD"]);
    let tracked = worktree.join("packages/web/index.ts");
    std::fs::write(&tracked, "export const changed = 1\n").expect("the file is written");
    let other = worktree.join("notes.txt");
    std::fs::write(&other, "notes\n").expect("the file is written");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[&tracked, &other]).await;
    assert!(
        test.bounds(COMMIT_BUTTON).is_some(),
        "the Changes panel has a Commit button"
    );
    let expected_window = test.cx.update(|window, _| window.window_handle());

    let opened = Arc::new(Mutex::new(Vec::<(PathBuf, gpui::AnyWindowHandle)>::new()));
    let record = opened.clone();
    test.cx.update(|_, cx| {
        git_ui_core::commit_window::set_commit_window_opener(
            move |request, window, _| {
                record
                    .lock()
                    .expect("the opener records its calls")
                    .push((request.folder.clone(), window.window_handle()));
                git(
                    &request.folder,
                    &["commit", "-q", "-m", "From the Commit button"],
                );
                request
                    .closed
                    .send(git_ui_core::commit_window::CommitWindowOutcome {
                        closed: true,
                        may_have_changed: true,
                    })
                    .expect("the button awaits the outcome");
            },
            cx,
        );
    });

    test.click(COMMIT_BUTTON);
    {
        let opened = opened.lock().expect("the opener records its calls");
        assert_eq!(opened.len(), 1, "the click opens the commit window once");
        assert_eq!(
            opened[0].0, worktree,
            "the worktree is the folder to commit"
        );
        assert_eq!(
            opened[0].1, expected_window,
            "the commit window opens over the Agents window"
        );
    }
    test.expect_changes(&[&other]).await;
    assert_eq!(
        git(&worktree, &["log", "-1", "--format=%s"]),
        "From the Commit button"
    );
    assert_eq!(git(&worktree, &["branch", "--show-current"]), "linked");
    assert_eq!(
        git(&fixture.app, &["rev-parse", "HEAD"]),
        main_head,
        "the main worktree is unchanged"
    );
    assert_eq!(
        test.cx.cx.update(|cx| cx.active_window()),
        Some(expected_window),
        "the Agents window stays in front after the commit window closes"
    );
}

#[gpui::test]
async fn the_commit_button_is_disabled_outside_a_git_repository(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let plain = fixture.root.join("plain");
    std::fs::create_dir_all(&plain).expect("the folder is made");
    let mut test = session_with_changes_shown(&plain, cx).await;
    let openings = install_counting_opener(&mut test);
    assert!(
        test.bounds(COMMIT_BUTTON).is_some(),
        "the Changes panel has a Commit button"
    );
    test.click(COMMIT_BUTTON);
    assert!(
        openings
            .lock()
            .expect("the opener records its calls")
            .is_empty(),
        "the disabled button opens nothing"
    );
    let tooltip = hovered_tooltip(&mut test, COMMIT_BUTTON);
    assert!(
        tooltip.contains("not in a Git repository"),
        "the tooltip says why it is disabled: {tooltip:?}"
    );
}

#[gpui::test]
async fn the_commit_button_is_disabled_with_nothing_to_commit(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = session_with_changes_shown(&fixture.app, cx).await;
    let openings = install_counting_opener(&mut test);
    assert!(
        test.bounds(COMMIT_BUTTON).is_some(),
        "the Changes panel has a Commit button"
    );
    test.click(COMMIT_BUTTON);
    assert!(
        openings
            .lock()
            .expect("the opener records its calls")
            .is_empty(),
        "the disabled button opens nothing"
    );
    let tooltip = hovered_tooltip(&mut test, COMMIT_BUTTON);
    assert!(
        tooltip.contains("No changes to commit"),
        "the tooltip says why it is disabled: {tooltip:?}"
    );
}

#[gpui::test]
async fn the_commit_button_is_disabled_when_the_working_folder_moves_outside_git(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let tracked = fixture.app.join("packages/web/index.ts");
    std::fs::write(&tracked, "export const changed = 1\n").expect("the file is written");
    let plain = fixture.root.join("plain");
    std::fs::create_dir_all(&plain).expect("the folder is made");
    let mut test =
        session_with_harness_and_changes_shown(&fixture.app, Some(Harness::Codex), cx).await;
    test.wait_until_painted(CHANGED_FILE, "the repository change")
        .await;
    let openings = install_counting_opener(&mut test);

    codex_moves_to(&mut test, "leave-git", &plain);
    wait_for_working_folder(&mut test, &plain).await;
    test.settle_reads().await;
    test.draw();
    assert!(
        test.bounds(COMMIT_BUTTON).is_some(),
        "the Changes panel has a Commit button"
    );
    test.click(COMMIT_BUTTON);
    assert!(
        openings
            .lock()
            .expect("the opener records its calls")
            .is_empty(),
        "a clean working folder outside Git opens nothing"
    );
    let tooltip = hovered_tooltip(&mut test, COMMIT_BUTTON);
    assert!(
        tooltip.contains("not in a Git repository"),
        "the tooltip says why it is disabled: {tooltip:?}"
    );
}

#[gpui::test]
async fn the_commit_button_enables_for_a_working_folder_moved_into_git(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let plain = fixture.root.join("plain");
    std::fs::create_dir_all(&plain).expect("the folder is made");
    let tracked = fixture.app.join("packages/web/index.ts");
    std::fs::write(&tracked, "export const changed = 1\n").expect("the file is written");
    let mut test = session_with_harness_and_changes_shown(&plain, Some(Harness::Codex), cx).await;
    let openings = install_counting_opener(&mut test);

    codex_moves_to(&mut test, "enter-git", &fixture.app);
    wait_for_working_folder(&mut test, &fixture.app).await;
    test.settle_reads().await;
    test.wait_until_painted(CHANGED_FILE, "the repository change")
        .await;
    test.draw();
    assert!(
        test.bounds(COMMIT_BUTTON).is_some(),
        "the Changes panel has a Commit button"
    );
    test.click(COMMIT_BUTTON);
    {
        let opened = openings.lock().expect("the opener records its calls");
        assert_eq!(
            opened.first(),
            Some(&fixture.app),
            "the button opens the commit window for the working folder"
        );
    }

    codex_moves_to(&mut test, "back", &plain);
    wait_for_working_folder(&mut test, &plain).await;
    test.settle_reads().await;
    test.click(COMMIT_BUTTON);
    assert_eq!(
        openings.lock().expect("the opener records its calls").len(),
        1,
        "moving back outside Git disables the button"
    );
    let tooltip = hovered_tooltip(&mut test, COMMIT_BUTTON);
    assert!(
        tooltip.contains("not in a Git repository"),
        "the tooltip says why it is disabled: {tooltip:?}"
    );
}

#[gpui::test]
async fn a_commit_window_that_fails_to_open_tells_the_user(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let tracked = fixture.app.join("packages/web/index.ts");
    std::fs::write(&tracked, "export const changed = 1\n").expect("the file is written");
    let mut test = session_with_changes_shown(&fixture.app, cx).await;
    test.wait_until_painted(CHANGED_FILE, "the repository change")
        .await;
    test.cx.update(|_, cx| {
        git_ui_core::commit_window::set_commit_window_opener(|request, _, _| drop(request), cx);
    });
    test.click(COMMIT_BUTTON);
    test.draw();
    test.cx.run_until_parked();
    let (message, detail) = test
        .cx
        .pending_prompt()
        .expect("the failed open is reported");
    assert_eq!(
        message,
        format!(
            "Could not open the commit window for {}",
            fixture.app.display()
        )
    );
    assert!(
        detail.contains("closed before it opened"),
        "the reason is shown: {detail:?}"
    );
}

fn bind_default_keymap(test: &mut AgentsTest) {
    test.cx.update(|_, cx| {
        let bindings = match settings::KeymapFile::load(
            include_str!("../../../../assets/keymaps/default-macos.json"),
            cx,
        ) {
            settings::KeymapFileLoadResult::Success { key_bindings }
            | settings::KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => key_bindings,
            settings::KeymapFileLoadResult::JsonParseFailure { error } => {
                panic!("the default keymap does not parse: {error}")
            }
        };
        cx.bind_keys(bindings);
    });
}

fn window_text(test: &mut AgentsTest) -> String {
    test.cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .flat_map(|node| {
                [
                    node.label().map(str::to_string),
                    node.value().map(str::to_string),
                ]
            })
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    })
}

async fn wait_for_commit_target(test: &mut AgentsTest) {
    test.wait("the folder's changes are read", |this, cx| {
        this.active_session().is_some_and(|session| {
            let thread = session.thread.read(cx);
            *thread.changes_state() == crate::thread::ChangesState::Read
                && crate::thread::changed_files::commit_target(&thread).has_uncommitted_changes
        })
    })
    .await;
}

#[gpui::test]
async fn the_changes_panel_warns_while_the_agent_works_and_stops_when_it_does_not(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let tracked = fixture.app.join("packages/web/index.ts");
    std::fs::write(&tracked, "export const changed = 1\n").expect("the file is written");
    let mut test = session_with_changes_shown(&fixture.app, cx).await;
    wait_for_commit_target(&mut test).await;
    test.draw();
    assert!(
        test.bounds("inspector-agent-working").is_some(),
        "the Changes panel says that the agent still works"
    );
    let note = window_text(&mut test);
    assert!(
        note.contains("agent is still working") && note.contains("files may still change"),
        "the note says why to wait: {note:?}"
    );

    crate::sidebar::tests::end_turn(&test.launcher.agent());
    test.wait("the agent stops", |this, cx| {
        this.active_session()
            .is_some_and(|session| !session.thread.read(cx).status.is_running())
    })
    .await;
    test.draw();
    assert!(
        test.bounds("inspector-agent-working").is_none(),
        "the note is gone once the agent stops"
    );
    let note = window_text(&mut test);
    assert!(
        !note.contains("files may still change"),
        "no warning without the agent working: {note:?}"
    );
}

#[gpui::test]
async fn the_commit_button_opens_and_restores_the_keyboard_from_keys_only(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let tracked = fixture.app.join("packages/web/index.ts");
    std::fs::write(&tracked, "export const changed = 1\n").expect("the file is written");
    let mut test = session_with_changes_shown(&fixture.app, cx).await;
    wait_for_commit_target(&mut test).await;
    bind_default_keymap(&mut test);

    let outcome = Arc::new(Mutex::new(
        git_ui_core::commit_window::CommitWindowOutcome {
            closed: true,
            may_have_changed: false,
        },
    ));
    let opened = Arc::new(Mutex::new(Vec::new()));
    let record = opened.clone();
    let answer = outcome.clone();
    test.cx.update(|_, cx| {
        git_ui_core::commit_window::set_commit_window_opener(
            move |request, window, cx| {
                record
                    .lock()
                    .expect("the opener records its calls")
                    .push(request.folder.clone());
                window.blur(cx);
                request
                    .closed
                    .send(*answer.lock().expect("the outcome is set"))
                    .expect("the outcome receiver is alive");
            },
            cx,
        );
    });

    let inspector = test.view.read_with(&test.cx, |this, cx| {
        this.active_session()
            .expect("a session is active")
            .view
            .read(cx)
            .review_panel()
            .expect("the review is open")
            .clone()
    });
    let inspector_focus = inspector.read_with(&test.cx, |inspector, cx| {
        use gpui::Focusable as _;
        inspector.focus_handle(cx)
    });
    test.cx.update(|window, cx| {
        window.focus(&inspector_focus, cx);
    });
    test.cx.run_until_parked();
    test.draw();

    let mut button_focus = None;
    for _ in 0..30 {
        test.cx.simulate_keystrokes("tab");
        test.cx.run_until_parked();
        test.draw();
        let focused = test
            .cx
            .update(|window, cx| window.focused(cx))
            .expect("Tab puts the keyboard on a control");
        assert_ne!(
            focused, inspector_focus,
            "Tab leaves the panel's own handle for a control"
        );
        test.cx.simulate_keystrokes("enter");
        test.cx.run_until_parked();
        test.draw();
        if opened.lock().expect("the opener records its calls").len() == 1 {
            button_focus = Some(focused);
            break;
        }
    }
    let button_focus = button_focus.expect("Tab reaches the Commit button and Enter opens it");

    assert_eq!(
        opened.lock().expect("the opener records its calls").len(),
        1,
        "Enter on the Commit button opens the window"
    );
    let open_before_restore = test
        .cx
        .update(|window, cx| window.focused(cx))
        .expect("a control has the keyboard");
    assert_eq!(
        open_before_restore, button_focus,
        "the keyboard comes back after closing the window without a commit"
    );

    test.cx.simulate_keystrokes("shift-tab");
    test.cx.run_until_parked();
    test.draw();
    let after_shift_tab = test
        .cx
        .update(|window, cx| window.focused(cx))
        .expect("Shift-Tab moves the keyboard back");
    assert_ne!(
        after_shift_tab, button_focus,
        "Shift-Tab leaves the Commit button backwards"
    );
    test.cx.simulate_keystrokes("tab");
    test.cx.run_until_parked();
    test.draw();
    assert_eq!(
        test.cx
            .update(|window, cx| window.focused(cx))
            .expect("Tab moves the keyboard forwards"),
        button_focus,
        "Tab returns to the Commit button"
    );

    *outcome.lock().expect("the outcome is set") =
        git_ui_core::commit_window::CommitWindowOutcome {
            closed: true,
            may_have_changed: true,
        };
    test.cx.simulate_keystrokes("enter");
    test.cx.run_until_parked();
    test.draw();
    assert_eq!(
        opened.lock().expect("the opener records its calls").len(),
        2,
        "Enter opens the commit window again after closing without a commit"
    );
    let after_commit = test
        .cx
        .update(|window, cx| window.focused(cx))
        .expect("the keyboard came back");
    assert_eq!(
        after_commit, button_focus,
        "after a commit the keyboard returns to where it was"
    );
}

#[gpui::test]
async fn cmd_k_keeps_its_agents_window_behaviour(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let tracked = fixture.app.join("packages/web/index.ts");
    std::fs::write(&tracked, "export const changed = 1\n").expect("the file is written");
    let mut test = session_with_changes_shown(&fixture.app, cx).await;
    wait_for_commit_target(&mut test).await;
    bind_default_keymap(&mut test);
    let opened = install_counting_opener(&mut test);

    let inspector = test.view.read_with(&test.cx, |this, cx| {
        this.active_session()
            .expect("a session is active")
            .view
            .read(cx)
            .review_panel()
            .expect("the review is open")
            .clone()
    });
    let inspector_focus = inspector.read_with(&test.cx, |inspector, cx| {
        use gpui::Focusable as _;
        inspector.focus_handle(cx)
    });
    test.cx.update(|window, cx| {
        window.focus(&inspector_focus, cx);
    });
    test.cx.run_until_parked();
    test.draw();
    test.cx.simulate_keystrokes("cmd-k");
    test.cx.run_until_parked();
    test.draw();
    assert!(
        opened
            .lock()
            .expect("the opener records its calls")
            .is_empty(),
        "cmd-k does not open the commit window in the Agents window"
    );
}
