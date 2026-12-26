//! Git changed from outside, as by `git stash` in a terminal, shows in the open session's Changes.

use std::path::Path;
use std::time::Duration;

use gpui::TestAppContext;
use serde_json::json;

use super::{AgentsTest, Fixture, git, text};
use crate::ToggleReview;

const CHANGED_FILE: &str = "inspector-change-name-0";
const NO_CHANGES: &str = "inspector-changes-empty";

impl AgentsTest {
    /// Waits in real time too, which the events of the file system take.
    #[allow(clippy::disallowed_methods)]
    async fn let_time_pass(&mut self) {
        std::thread::sleep(Duration::from_millis(10));
        self.cx.executor().timer(Duration::from_millis(10)).await;
        self.cx.run_until_parked();
    }

    async fn wait_until_painted(&mut self, selector: &str, expectation: &str) {
        for _ in 0..1000 {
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
        for _ in 0..500 {
            self.let_time_pass().await;
        }
    }
}

async fn stash_and_pop_show_in_changes(folder: &Path, cx: &mut TestAppContext) {
    let file = folder.join("packages/web/index.ts");
    let mut test = AgentsTest::open(folder, cx).await;
    test.start().await;
    let new_text = "export {}\nexport const one = 1\n";
    std::fs::write(&file, new_text).expect("the file is written");
    test.launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit",
            "kind": "edit", "status": "completed", "content": [{"type": "diff",
                "path": text(&file), "oldText": "export {}\n", "newText": new_text}]}),
    );
    test.cx.run_until_parked();
    test.cx.dispatch_action(ToggleReview);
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
