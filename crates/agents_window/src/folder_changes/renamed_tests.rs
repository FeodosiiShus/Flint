use std::{path::Path, time::Duration};

use gpui::{Modifiers, Role, TestAppContext, point, px, size};

use crate::{
    AppState, ToggleReview,
    thread::DiffState,
    worktree_scenario_tests::{AgentsTest, Fixture, git},
};

const OLD_NAME: &str = "old.txt";
const NEW_NAME: &str = "new.txt";
const FIRST_LINE: &str = "first unique line";
const CHANGED_LINE: &str = "changed line";
const TOTAL_LINES: usize = 300;

fn lines(replacement: Option<&str>) -> String {
    (1..=TOTAL_LINES)
        .map(|number| {
            if number == 1 {
                format!("{FIRST_LINE}\n")
            } else if number == 150 {
                format!("{}\n", replacement.unwrap_or("line 150"))
            } else {
                format!("line {number}\n")
            }
        })
        .collect()
}

fn checkout(contents: &str) -> Fixture {
    let fixture = Fixture::new();
    std::fs::write(fixture.app.join(OLD_NAME), contents).expect("the file is written");
    git(&fixture.app, &["add", OLD_NAME]);
    git(&fixture.app, &["commit", "-m", "add the file to rename"]);
    fixture
}

async fn session_showing_changes(folder: &Path, cx: &mut TestAppContext) -> AgentsTest {
    let mut test = AgentsTest::open(folder, cx).await;
    test.cx.simulate_resize(size(px(1400.), px(760.)));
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

async fn wait_for_change(test: &mut AgentsTest, path: &Path) {
    for _ in 0..500 {
        test.cx.run_until_parked();
        let ready = test.view.read_with(&test.cx, |this, cx| {
            let session = this.active_session().expect("a session is active");
            session
                .thread
                .read(cx)
                .changed_diffs()
                .iter()
                .any(|diff| diff.path() == path && diff.state == DiffState::Ready)
        });
        if ready {
            for _ in 0..40 {
                if test.bounds("file-head-file-name").is_some() {
                    return;
                }
                test.cx.executor().advance_clock(Duration::from_millis(25));
                test.cx.run_until_parked();
            }
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!("the change to {path:?} is shown");
}

fn visible_text(test: &mut AgentsTest) -> String {
    test.cx.update(|window, cx| {
        let mut pieces = Vec::new();
        for node in window.read_accessibility_tree(cx) {
            if node.role() != Role::MultilineTextInput
                && let Some(label) = node.label()
            {
                pieces.push(label.to_string());
            }
            if let Some(value) = node.value() {
                pieces.push(value.to_string());
            }
        }
        pieces.join(" ")
    })
}

fn has_token(shown: &str, token: &str) -> bool {
    shown.split_whitespace().any(|piece| piece == token)
}

#[gpui::test]
async fn a_renamed_file_is_one_entry_named_from_old_to_new_with_only_changed_lines(
    cx: &mut TestAppContext,
) {
    let fixture = checkout(&lines(None));
    git(&fixture.app, &["mv", OLD_NAME, NEW_NAME]);
    std::fs::write(fixture.app.join(NEW_NAME), lines(Some(CHANGED_LINE)))
        .expect("the renamed file is edited");
    let new_path = fixture.app.join(NEW_NAME);
    let mut test = session_showing_changes(&fixture.app, cx).await;
    wait_for_change(&mut test, &new_path).await;

    let shown = visible_text(&mut test);
    let rename = format!("{OLD_NAME} → {NEW_NAME}");
    assert!(shown.contains("1 file changed"), "{shown}");
    assert!(shown.contains(rename.as_str()), "{shown}");
    let before = shown.matches(rename.as_str()).count();
    assert!(has_token(&shown, "+1"), "{shown}");
    assert!(has_token(&shown, "−1"), "{shown}");
    assert!(!has_token(&shown, "+300"), "{shown}");
    assert!(!has_token(&shown, "−300"), "{shown}");
    assert!(shown.contains(CHANGED_LINE), "{shown}");
    assert!(!shown.contains(FIRST_LINE), "{shown}");

    let header = test.expect_bounds("thread-edits-header");
    test.cx.simulate_click(
        header.left_center() + point(px(12.), px(0.)),
        Modifiers::none(),
    );
    test.cx.run_until_parked();
    let shown = visible_text(&mut test);
    let after = shown.matches(rename.as_str()).count();
    assert!(after > before, "the edit list names the rename: {shown}");
}

#[gpui::test]
async fn a_pure_rename_is_one_entry_without_line_counts(cx: &mut TestAppContext) {
    let fixture = checkout(&lines(None));
    git(&fixture.app, &["mv", OLD_NAME, NEW_NAME]);
    let new_path = fixture.app.join(NEW_NAME);
    let mut test = session_showing_changes(&fixture.app, cx).await;
    wait_for_change(&mut test, &new_path).await;

    let shown = visible_text(&mut test);
    let rename = format!("{OLD_NAME} → {NEW_NAME}");
    assert!(shown.contains("1 file changed"), "{shown}");
    assert!(shown.contains(rename.as_str()), "{shown}");
    assert!(shown.contains("No text changes"), "{shown}");
    assert!(!has_token(&shown, "+300"), "{shown}");
    assert!(!has_token(&shown, "−300"), "{shown}");
    assert!(!shown.contains(FIRST_LINE), "{shown}");
}

#[gpui::test]
async fn a_plain_worktree_rename_is_one_entry_with_only_its_changed_lines(cx: &mut TestAppContext) {
    let fixture = checkout(&lines(None));
    std::fs::rename(fixture.app.join(OLD_NAME), fixture.app.join(NEW_NAME))
        .expect("the file is moved");
    std::fs::write(fixture.app.join(NEW_NAME), lines(Some(CHANGED_LINE)))
        .expect("the moved file is edited");
    let new_path = fixture.app.join(NEW_NAME);
    let mut test = session_showing_changes(&fixture.app, cx).await;
    wait_for_change(&mut test, &new_path).await;

    let shown = visible_text(&mut test);
    let rename = format!("{OLD_NAME} → {NEW_NAME}");
    assert!(shown.contains("1 file changed"), "{shown}");
    assert!(shown.contains(rename.as_str()), "{shown}");
    assert!(has_token(&shown, "+1"), "{shown}");
    assert!(has_token(&shown, "−1"), "{shown}");
    assert!(!has_token(&shown, "+300"), "{shown}");
    assert!(!has_token(&shown, "−300"), "{shown}");
    assert!(shown.contains(CHANGED_LINE), "{shown}");
    assert!(!shown.contains(FIRST_LINE), "{shown}");
}

#[gpui::test]
async fn a_file_moved_to_another_folder_names_both_folders(cx: &mut TestAppContext) {
    let fixture = checkout(&lines(None));
    let api = fixture.app.join("packages/api");
    std::fs::create_dir_all(&api).expect("the new folder is created");
    git(&fixture.app, &["mv", OLD_NAME, "packages/api/old.txt"]);
    git(
        &fixture.app,
        &["mv", "packages/web/index.ts", "packages/api/main.ts"],
    );
    let mut test = session_showing_changes(&fixture.app, cx).await;
    wait_for_change(&mut test, &api.join(OLD_NAME)).await;
    wait_for_change(&mut test, &api.join("main.ts")).await;

    let shown = visible_text(&mut test);
    assert!(shown.contains("2 files changed"), "{shown}");
    assert!(shown.contains(". → packages/api"), "{shown}");
    assert!(shown.contains("packages/web → packages/api"), "{shown}");
    assert!(shown.contains("index.ts → main.ts"), "{shown}");
}
