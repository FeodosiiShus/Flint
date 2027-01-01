//! Git changed from outside, as by `git stash` in a terminal, shows in the open session's Changes.

use std::path::Path;
use std::time::Duration;

use gpui::TestAppContext;
use serde_json::json;

use super::{AgentsTest, Fixture, git, text};

mod commit_button_tests;
use crate::{AppState, ToggleReview};

const CHANGED_FILE: &str = "file-head-file-name";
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
