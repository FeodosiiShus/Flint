use std::path::PathBuf;
use std::time::Duration;

use gpui::TestAppContext;

use super::{AgentsTest, Fixture, git};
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
    wait_for_empty_changes(&mut test).await;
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
    wait_for_empty_changes(&mut test).await;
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
    wait_for_empty_changes(&mut test).await;
    let text = branch_review_text(&mut test);
    assert!(text.contains("2 commits on feature/wishlist"), "{text}");
    test.click(SHOW_BRANCH_CHANGES);
    wait_for_changed_rows(&mut test, 3, "the branch keeps both commits").await;
}
