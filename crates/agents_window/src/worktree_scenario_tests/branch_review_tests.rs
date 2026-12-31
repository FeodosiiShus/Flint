use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::TestAppContext;
use serde_json::json;

use super::{AgentsTest, Fixture, git, text};
use crate::{AppState, CHECKOUT_MAX_AGE, ToggleReview};

const UNCOMMITTED_SCOPE: &str = "changes-range-uncommitted";
const BRANCH_SCOPE: &str = "changes-range-branch";
const SHOW_BRANCH_CHANGES: &str = "changes-show-branch";
const CHANGED_FILE_ROW: &str = "file-head-file-name";

fn branch_review_text(test: &mut AgentsTest) -> String {
    test.cx.update(|window, cx| {
        let mut pieces = Vec::new();
        for node in window.read_accessibility_tree(cx) {
            if let Some(label) = node.label() {
                pieces.push(label.to_string());
            }
            if let Some(value) = node.value() {
                pieces.push(value.to_string());
            }
        }
        pieces.join(" ")
    })
}

fn branch_review_has_token(shown: &str, token: &str) -> bool {
    shown.split_whitespace().any(|piece| piece == token)
}

async fn start_on_feature_branch(
    fixture: &Fixture,
    cx: &mut TestAppContext,
) -> (AgentsTest, PathBuf) {
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let app_state = test
        .view
        .read_with(&test.cx, |this, _| this.app_state.clone());
    test.cx.update(|_, cx| AppState::set_global(app_state, cx));
    test.show_form().await;
    test.name_branch("feature/wishlist").await;
    test.write_task("add the wishlist");
    test.start().await;
    let directory = test.session().directory;
    open_changes_tab(&mut test);
    (test, directory)
}

async fn start_on_base(
    fixture: &Fixture,
    base: &str,
    cx: &mut TestAppContext,
) -> (AgentsTest, PathBuf) {
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let app_state = test
        .view
        .read_with(&test.cx, |this, _| this.app_state.clone());
    test.cx.update(|_, cx| AppState::set_global(app_state, cx));
    let form = test.show_form().await;
    test.name_branch("feature/wishlist").await;
    test.choose_branch(&form, base);
    test.wait_until_ready().await;
    test.write_task("add the wishlist");
    test.start().await;
    let directory = test.session().directory;
    open_changes_tab(&mut test);
    (test, directory)
}

async fn start_in_checkout(folder: &Path, cx: &mut TestAppContext) -> AgentsTest {
    let mut test = AgentsTest::open(folder, cx).await;
    let app_state = test
        .view
        .read_with(&test.cx, |this, _| this.app_state.clone());
    test.cx.update(|_, cx| AppState::set_global(app_state, cx));
    test.write_task("add the wishlist");
    test.start().await;
    open_changes_tab(&mut test);
    test
}

fn open_changes_tab(test: &mut AgentsTest) {
    test.cx.dispatch_action(ToggleReview);
    test.cx.run_until_parked();
    let mut frames = 0;
    while test.bounds("inspector-changes-header").is_none() && frames < 20 {
        test.cx.executor().advance_clock(Duration::from_millis(400));
        frames += 1;
    }
    test.expect_bounds("inspector-changes-header");
}

fn refresh_branch_changes(test: &mut AgentsTest) {
    test.cx.executor().advance_clock(CHECKOUT_MAX_AGE);
    test.cx.deactivate_window();
    test.cx.update(|window, _| window.activate_window());
    test.cx.run_until_parked();
}

fn changed_file_rows(test: &mut AgentsTest) -> usize {
    test.draw();
    let rows = test.cx.debug_bounds_with_prefix(CHANGED_FILE_ROW);
    rows.into_iter()
        .filter(|(name, _)| name.as_str() == CHANGED_FILE_ROW)
        .count()
}

async fn wait_for_changed_rows(test: &mut AgentsTest, expected: usize, expectation: &str) {
    for _ in 0..1000 {
        test.cx.run_until_parked();
        if changed_file_rows(test) == expected {
            return;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!(
        "timed out waiting until {expectation}: {} file rows are shown",
        changed_file_rows(test)
    );
}

async fn wait_for_empty_changes(test: &mut AgentsTest) {
    for _ in 0..1000 {
        test.cx.run_until_parked();
        if test.bounds("inspector-changes-empty").is_some() && changed_file_rows(test) == 0 {
            return;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!(
        "timed out waiting for the empty changes list: {} file rows are shown",
        changed_file_rows(test)
    );
}

/// The list is also empty before the commit, until Git has read the branch again.
async fn wait_for_committed_changes(test: &mut AgentsTest, commits: &str) {
    for _ in 0..1000 {
        wait_for_empty_changes(test).await;
        if branch_review_text(test).contains(commits) {
            return;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    let text = branch_review_text(test);
    panic!("timed out waiting for {commits:?}: {text}");
}

#[gpui::test]
async fn committing_a_branch_offers_branch_review_with_committed_files_and_counts(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (mut test, worktree) = start_on_feature_branch(&fixture, cx).await;
    let index = worktree.join("packages/web/index.ts");
    let feature = worktree.join("feature.ts");
    let review_before = test.expect_bounds("toggle-review").size.width;

    test.edit(&index, "export {}\n", "export {}\nexport const a = 1\n")
        .await;
    refresh_branch_changes(&mut test);
    wait_for_changed_rows(&mut test, 1, "the uncommitted file is shown").await;
    let text = branch_review_text(&mut test);
    assert!(text.contains("1 file changed"), "{text}");
    assert!(branch_review_has_token(&text, "+1"), "{text}");
    assert!(
        test.bounds("thread-edits-header").is_some(),
        "the strip above the message field counts the uncommitted file"
    );
    assert!(test.expect_bounds("toggle-review").size.width > review_before);

    std::fs::write(&feature, "export const b = 2\n").expect("the new file is written");
    git(&worktree, &["add", "packages/web/index.ts", "feature.ts"]);
    git(&worktree, &["commit", "-m", "add the wishlist"]);
    refresh_branch_changes(&mut test);
    wait_for_committed_changes(&mut test, "1 commit on feature/wishlist").await;
    let text = branch_review_text(&mut test);
    assert!(text.contains("No uncommitted changes"), "{text}");
    assert!(text.contains("1 commit on feature/wishlist"), "{text}");
    test.expect_bounds("inspector-changes-empty");
    test.expect_bounds(SHOW_BRANCH_CHANGES);
    assert!(
        test.bounds("thread-edits-header").is_none(),
        "the uncommitted strip is empty after the commit"
    );
    assert_eq!(
        test.expect_bounds("toggle-review").size.width,
        review_before
    );

    test.click(SHOW_BRANCH_CHANGES);
    wait_for_changed_rows(&mut test, 2, "the committed files are shown on the branch").await;
    let text = branch_review_text(&mut test);
    assert!(text.contains("2 files changed"), "{text}");
    assert!(branch_review_has_token(&text, "+2"), "{text}");
    test.expect_bounds(UNCOMMITTED_SCOPE);
    test.expect_bounds(BRANCH_SCOPE);
    assert!(
        test.bounds("thread-edits-header").is_some(),
        "the strip above the message field counts the branch"
    );
    assert!(test.expect_bounds("toggle-review").size.width > review_before);

    test.click(UNCOMMITTED_SCOPE);
    wait_for_committed_changes(&mut test, "1 commit on feature/wishlist").await;
    test.expect_bounds(SHOW_BRANCH_CHANGES);
    assert!(test.bounds("thread-edits-header").is_none());

    test.click(BRANCH_SCOPE);
    wait_for_changed_rows(&mut test, 2, "the branch files return").await;
}

#[gpui::test]
async fn branch_review_lists_committed_and_uncommitted_changes_without_newer_main_commits(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (mut test, worktree) = start_on_feature_branch(&fixture, cx).await;
    assert!(
        test.bounds(UNCOMMITTED_SCOPE).is_some(),
        "the Changes tab offers Uncommitted"
    );
    assert!(
        test.bounds(BRANCH_SCOPE).is_some(),
        "the Changes tab offers Branch"
    );
    let text = branch_review_text(&mut test);
    assert!(text.contains("Uncommitted"), "{text}");
    assert!(text.contains("Branch"), "{text}");

    let index = worktree.join("packages/web/index.ts");
    let feature = worktree.join("feature.ts");
    let notes = worktree.join("notes.txt");
    test.edit(&index, "export {}\n", "export {}\nexport const one = 1\n")
        .await;
    std::fs::write(&feature, "export const two = 2\n").expect("the new file is written");
    git(&worktree, &["add", "packages/web/index.ts", "feature.ts"]);
    git(&worktree, &["commit", "-m", "first branch commit"]);

    std::fs::write(fixture.app.join("main-only.ts"), "export const main = 0\n")
        .expect("the main file is written");
    git(&fixture.app, &["add", "main-only.ts"]);
    git(&fixture.app, &["commit", "-m", "main moves on"]);
    git(&fixture.app, &["push", "origin", "main"]);
    git(&fixture.app, &["fetch", "origin"]);

    test.edit(
        &index,
        "export {}\nexport const one = 1\n",
        "export {}\nexport const one = 1\nexport const three = 3\n",
    )
    .await;
    std::fs::write(&notes, "note\n").expect("the note is written");
    refresh_branch_changes(&mut test);
    wait_for_changed_rows(&mut test, 2, "the uncommitted files are listed").await;
    let text = branch_review_text(&mut test);
    assert!(text.contains("2 files changed"), "{text}");
    assert!(branch_review_has_token(&text, "+2"), "{text}");

    test.click(BRANCH_SCOPE);
    wait_for_changed_rows(&mut test, 3, "the branch lists every changed file").await;
    let text = branch_review_text(&mut test);
    assert!(text.contains("3 files changed"), "{text}");
    assert!(branch_review_has_token(&text, "+4"), "{text}");
    assert!(test.bounds("thread-edits-header").is_some());

    git(&worktree, &["add", "packages/web/index.ts", "notes.txt"]);
    git(&worktree, &["commit", "-m", "second branch commit"]);
    refresh_branch_changes(&mut test);
    test.click(UNCOMMITTED_SCOPE);
    wait_for_committed_changes(&mut test, "2 commits on feature/wishlist").await;
    let text = branch_review_text(&mut test);
    assert!(text.contains("2 commits on feature/wishlist"), "{text}");
    test.click(SHOW_BRANCH_CHANGES);
    wait_for_changed_rows(&mut test, 3, "the branch keeps both commits").await;
}

#[gpui::test]
async fn branch_review_pairs_a_renamed_file_into_one_entry(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, worktree) = start_on_feature_branch(&fixture, cx).await;
    git(
        &worktree,
        &["mv", "packages/web/index.ts", "packages/web/home.ts"],
    );
    git(&worktree, &["commit", "-m", "rename the entry"]);
    refresh_branch_changes(&mut test);
    wait_for_committed_changes(&mut test, "1 commit on feature/wishlist").await;
    test.click(SHOW_BRANCH_CHANGES);
    wait_for_changed_rows(&mut test, 1, "the renamed file is one branch change").await;
    let text = branch_review_text(&mut test);
    assert!(text.contains("1 file changed"), "{text}");
    assert!(text.contains("index.ts → home.ts"), "{text}");
    assert!(text.contains("No text changes"), "{text}");
}

#[gpui::test]
async fn branch_review_uses_the_chosen_base_after_pushing_to_upstream(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, worktree) = start_on_feature_branch(&fixture, cx).await;
    let index = worktree.join("packages/web/index.ts");
    test.edit(&index, "export {}\n", "export {}\nexport const a = 1\n")
        .await;
    git(&worktree, &["add", "packages/web/index.ts"]);
    git(&worktree, &["commit", "-m", "add the wishlist"]);
    git(&fixture.app, &["push", "origin", "feature/wishlist"]);
    git(&fixture.app, &["fetch", "origin"]);
    git(
        &worktree,
        &[
            "branch",
            "--set-upstream-to=origin/feature/wishlist",
            "feature/wishlist",
        ],
    );
    assert_eq!(
        git(&worktree, &["rev-parse", "--abbrev-ref", "@{u}"]),
        "origin/feature/wishlist"
    );
    refresh_branch_changes(&mut test);
    wait_for_committed_changes(&mut test, "1 commit on feature/wishlist").await;
    test.click(SHOW_BRANCH_CHANGES);
    wait_for_changed_rows(&mut test, 1, "the committed file stays on the branch").await;
    let text = branch_review_text(&mut test);
    assert!(text.contains("1 file changed"), "{text}");
    assert!(branch_review_has_token(&text, "+1"), "{text}");
}

#[gpui::test]
async fn branch_review_uses_the_chosen_base_branch_not_the_default_branch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "develop"]);
    git(&fixture.app, &["checkout", "develop"]);
    std::fs::write(
        fixture.app.join("develop-only.ts"),
        "export const develop = 1\n",
    )
    .expect("the develop file is written");
    git(&fixture.app, &["add", "develop-only.ts"]);
    git(&fixture.app, &["commit", "-m", "develop work"]);
    git(&fixture.app, &["checkout", "main"]);

    let (mut test, worktree) = start_on_base(&fixture, "develop", cx).await;
    std::fs::write(worktree.join("wishlist.ts"), "export const wishlist = 1\n")
        .expect("the feature file is written");
    git(&worktree, &["add", "wishlist.ts"]);
    git(&worktree, &["commit", "-m", "add the wishlist"]);
    refresh_branch_changes(&mut test);
    wait_for_committed_changes(&mut test, "1 commit on feature/wishlist").await;
    test.click(SHOW_BRANCH_CHANGES);
    wait_for_changed_rows(&mut test, 1, "only the branch's own file is listed").await;
    let text = branch_review_text(&mut test);
    assert!(text.contains("1 file changed"), "{text}");
    assert!(text.contains("wishlist.ts"), "{text}");
    assert!(!text.contains("develop-only.ts"), "{text}");
}

#[gpui::test]
async fn branch_review_ignores_a_stale_upstream_of_an_existing_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("feature");
    let feature = worktree.join("wishlist.ts");
    std::fs::write(&feature, "export const wishlist = 1\n").expect("the feature file is written");
    git(&worktree, &["add", "wishlist.ts"]);
    git(&worktree, &["commit", "-m", "add the wishlist"]);
    git(
        &fixture.app,
        &["push", "origin", "feature:refs/heads/other"],
    );
    git(&fixture.app, &["fetch", "origin"]);
    git(
        &worktree,
        &["branch", "--set-upstream-to=origin/other", "feature"],
    );
    assert_eq!(
        git(&worktree, &["rev-parse", "--abbrev-ref", "@{u}"]),
        "origin/other"
    );

    let mut test = start_in_checkout(&worktree, cx).await;
    refresh_branch_changes(&mut test);
    wait_for_changed_rows(&mut test, 0, "no uncommitted changes").await;
    test.click(BRANCH_SCOPE);
    wait_for_changed_rows(&mut test, 1, "the feature commit is listed").await;
    let text = branch_review_text(&mut test);
    assert!(text.contains("1 file changed"), "{text}");
    assert!(text.contains("wishlist.ts"), "{text}");
}

#[gpui::test]
async fn branch_review_keeps_uncommitted_changes_of_repositories_without_commits(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let subagent = fixture.linked_worktree("subagent");
    let subagent_file = subagent.join("packages/web/index.ts");
    std::fs::write(&subagent_file, "export const subagent = 1\n")
        .expect("the subagent file is written");
    let (mut test, worktree) = start_on_feature_branch(&fixture, cx).await;
    std::fs::write(worktree.join("feature.ts"), "export const wishlist = 1\n")
        .expect("the feature file is written");
    git(&worktree, &["add", "feature.ts"]);
    git(&worktree, &["commit", "-m", "add the wishlist"]);
    test.launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "cwd": text(&subagent), "capabilities": {"cancel": {}}}),
    );
    test.cx.run_until_parked();
    refresh_branch_changes(&mut test);
    wait_for_changed_rows(&mut test, 1, "the subagent uncommitted edit is listed").await;
    test.click(BRANCH_SCOPE);
    wait_for_changed_rows(&mut test, 2, "the branch lists home and subagent changes").await;
    let text = branch_review_text(&mut test);
    assert!(text.contains("2 files changed"), "{text}");
}

#[gpui::test]
async fn branch_review_omits_files_with_no_net_change(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, worktree) = start_on_feature_branch(&fixture, cx).await;
    let index = worktree.join("packages/web/index.ts");
    test.edit(&index, "export {}\n", "export {}\nexport const a = 1\n")
        .await;
    git(&worktree, &["add", "packages/web/index.ts"]);
    git(&worktree, &["commit", "-m", "change the entry"]);
    std::fs::write(&index, "export {}\n").expect("the file is restored");
    refresh_branch_changes(&mut test);
    wait_for_changed_rows(&mut test, 1, "the reverted file is uncommitted").await;
    test.click(BRANCH_SCOPE);
    wait_for_empty_changes(&mut test).await;
    assert_eq!(changed_file_rows(&mut test), 0);
}

#[gpui::test]
async fn branch_review_drops_its_last_file_when_that_file_is_restored(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, worktree) = start_on_feature_branch(&fixture, cx).await;
    let index = worktree.join("packages/web/index.ts");
    test.edit(&index, "export {}\n", "export {}\nexport const a = 1\n")
        .await;
    git(&worktree, &["add", "packages/web/index.ts"]);
    git(&worktree, &["commit", "-m", "change the entry"]);
    refresh_branch_changes(&mut test);
    test.click(BRANCH_SCOPE);
    wait_for_changed_rows(&mut test, 1, "the committed file is on the branch").await;

    std::fs::write(&index, "export {}\n").expect("the file is restored");
    refresh_branch_changes(&mut test);
    wait_for_empty_changes(&mut test).await;
}
