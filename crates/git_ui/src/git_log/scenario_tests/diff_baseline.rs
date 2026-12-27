use zed_actions::git as git_actions;

use super::*;
use crate::project_diff::ProjectDiff;

const COMMITTED: &str = "line 01\nline 02\nline 03\n";
const EDITED: &str = "line 01\nline 03\n";

fn sample_history(sandbox: &Sandbox) -> PathBuf {
    let repository = new_repository(&sandbox.root, "project");
    commit_file(&repository, "sample.txt", COMMITTED, "add sample");
    repository
}

impl Scenario {
    fn show_uncommitted_changes(&mut self) {
        self.focus_log();
        self.cx.dispatch_action(git_actions::ViewUncommittedChanges);
        self.cx.run_until_parked();
    }

    /// The committed side of each file that the Uncommitted Changes tab shows.
    fn shown_baselines(&mut self) -> Vec<String> {
        self.workspace.read_with(&self.cx, |workspace, cx| {
            let Some(diff) = workspace.items_of_type::<ProjectDiff>(cx).next() else {
                return Vec::new();
            };
            let multibuffer = diff.read(cx).multibuffer(cx);
            let multibuffer = multibuffer.read(cx);
            multibuffer
                .all_buffers()
                .into_iter()
                .filter_map(|buffer| {
                    let diff = multibuffer.diff_for(buffer.read(cx).remote_id())?;
                    diff.read(cx).base_text_string(cx)
                })
                .collect()
        })
    }

    async fn expect_baseline(&mut self, expected: &[&str]) {
        let expected: Vec<String> = expected.iter().map(|text| text.to_string()).collect();
        let description = format!("the diff against {expected:?}");
        self.wait_for(&description, |scenario| {
            scenario.shown_baselines() == expected
        })
        .await;
    }

    async fn commit_all(&mut self, repository: &Path) {
        git(repository, &["add", "-A"]);
        let committed = self
            .repository_at(repository)
            .update(&mut self.cx, |repository, cx| {
                repository.commit(
                    "change sample".into(),
                    None,
                    Default::default(),
                    askpass::AskPassDelegate::new(&mut cx.to_async(), |_prompt, _tx, _cx| {}),
                    cx,
                )
            });
        committed
            .await
            .expect("the commit job runs")
            .expect("git commits");
    }
}

#[gpui::test]
async fn an_edit_after_a_commit_is_compared_with_that_commit(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let repository = sample_history(&sandbox);
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    write(&repository, "sample.txt", EDITED);
    scenario.show_uncommitted_changes();
    scenario.expect_baseline(&[COMMITTED]).await;

    scenario.commit_all(&repository).await;
    scenario.expect_baseline(&[]).await;
    write(&repository, "sample.txt", "line 01\nline 03 again\n");

    scenario.expect_baseline(&[EDITED]).await;
}

#[gpui::test]
async fn undoing_a_commit_shows_the_returned_change_in_the_diff(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let repository = sample_history(&sandbox);
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    write(&repository, "sample.txt", EDITED);
    scenario.show_uncommitted_changes();
    scenario.expect_baseline(&[COMMITTED]).await;
    scenario.commit_all(&repository).await;
    scenario.expect_baseline(&[]).await;

    scenario.activate_log();
    let committed = head(&repository);
    scenario.right_click_commit(&committed).await;
    scenario.choose("Undo Commit…").await;
    scenario
        .wait_for("the undo", |_| head(&repository) != committed)
        .await;
    scenario.show_uncommitted_changes();

    scenario.expect_baseline(&[COMMITTED]).await;
}
