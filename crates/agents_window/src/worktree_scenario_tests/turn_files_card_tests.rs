//! A finished turn shows a card below its answer listing the files it changed.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::{Bounds, Pixels, TestAppContext};
use serde_json::json;

use super::{AgentsTest, Fixture, git, text};
use crate::sidebar::tests::end_turn;

const CARD: &str = "turn-files-card";
const ROW: &str = "turn-files-row";

fn row_nodes(test: &mut AgentsTest) -> Vec<(String, Option<bool>, Bounds<Pixels>)> {
    let card = test.expect_bounds(CARD);
    test.cx.update(|window, cx| {
        let scale = f64::from(window.scale_factor());
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .filter_map(|node| {
                let rect = node.bounds()?;
                if !inside(&(rect.x0, rect.y0, rect.x1, rect.y1), &card, scale) {
                    return None;
                }
                let bounds = Bounds {
                    origin: gpui::point(
                        gpui::px((rect.x0 / scale) as f32),
                        gpui::px((rect.y0 / scale) as f32),
                    ),
                    size: gpui::size(
                        gpui::px(((rect.x1 - rect.x0) / scale) as f32),
                        gpui::px(((rect.y1 - rect.y0) / scale) as f32),
                    ),
                };
                let label = node.label().map(ToString::to_string).unwrap_or_default();
                Some((label, node.is_expanded(), bounds))
            })
            .collect()
    })
}

fn row_is_open(test: &mut AgentsTest, row: usize) -> bool {
    let rows = card_rows(test);
    let Some(bounds) = rows.get(row) else {
        return false;
    };
    row_nodes(test).iter().any(|(_, expanded, node_bounds)| {
        *expanded == Some(true)
            && node_bounds.top() >= bounds.top()
            && node_bounds.bottom() <= bounds.bottom()
    })
}

fn click_card_row(test: &mut AgentsTest, row: usize) {
    let rows = card_rows(test);
    let bounds = rows.get(row).copied().expect("a row of the card");
    let position = bounds.left_center() + gpui::point(gpui::px(4.), gpui::px(0.));
    test.cx.simulate_click(position, gpui::Modifiers::none());
    test.cx.run_until_parked();
    test.draw();
}

fn diff_card_count(test: &mut AgentsTest) -> usize {
    test.draw();
    test.cx
        .debug_bounds_with_prefix("diff-card")
        .into_iter()
        .filter(|(name, _)| name.as_str() == "diff-card")
        .count()
}

fn press_enter(test: &mut AgentsTest) {
    test.cx.simulate_keystrokes("enter");
    test.cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").expect("the key is known"),
    });
    test.cx.run_until_parked();
    test.draw();
}

fn timeline_of(test: &mut AgentsTest) -> gpui::Entity<crate::thread_view::TestTimeline> {
    test.view.read_with(&test.cx, |this, _| {
        this.active_session()
            .expect("a session is active")
            .view
            .read_with(&test.cx, |view, _| view.timeline.clone())
    })
}

fn card_rows(test: &mut AgentsTest) -> Vec<Bounds<Pixels>> {
    test.draw();
    let mut rows: Vec<Bounds<Pixels>> = test
        .cx
        .debug_bounds_with_prefix(ROW)
        .into_iter()
        .map(|(_, bounds)| bounds)
        .filter(|bounds| bounds.size.height > gpui::px(0.))
        .collect();
    rows.sort_by(|left, right| {
        left.top()
            .partial_cmp(&right.top())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rows
}

fn inside(node_bounds: &(f64, f64, f64, f64), card: &Bounds<Pixels>, scale: f64) -> bool {
    let (x0, y0, x1, y1) = *node_bounds;
    let left = f64::from(card.left().as_f32());
    let right = f64::from(card.right().as_f32());
    let top = f64::from(card.top().as_f32());
    let bottom = f64::from(card.bottom().as_f32());
    x0 / scale >= left && x1 / scale <= right && y0 / scale >= top && y1 / scale <= bottom
}

fn texts_in_card(test: &mut AgentsTest) -> Vec<String> {
    let card = test.expect_bounds(CARD);
    test.cx.update(|window, cx| {
        let scale = f64::from(window.scale_factor());
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .filter_map(|node| {
                let rect = node.bounds()?;
                if !inside(&(rect.x0, rect.y0, rect.x1, rect.y1), &card, scale) {
                    return None;
                }
                let label = node.label().map(ToString::to_string);
                let value = node.value().map(ToString::to_string);
                match (label, value) {
                    (Some(label), Some(value)) => Some(format!("{label} {value}")),
                    (Some(text), None) | (None, Some(text)) => Some(text),
                    (None, None) => None,
                }
            })
            .collect()
    })
}

fn thread_of(test: &mut AgentsTest) -> gpui::Entity<crate::thread::AgentThread> {
    test.view.read_with(&test.cx, |this, _| {
        this.active_session()
            .expect("a session is active")
            .thread
            .clone()
    })
}

fn with_global_app_state(test: &mut AgentsTest) {
    let app_state = test
        .view
        .read_with(&test.cx, |this, _| this.app_state.clone());
    test.cx
        .update(|_, cx| crate::AppState::set_global(app_state, cx));
}

async fn send_turn(test: &mut AgentsTest, message: &str) {
    test.cx.executor().allow_parking();
    let thread = thread_of(test);
    let handed = |test: &AgentsTest| {
        test.launcher
            .agent()
            .received
            .lock()
            .iter()
            .filter(|m| {
                (m["method"] == "session/prompt" && m["params"]["prompt"][0]["text"] == message)
                    || (m["method"] == "_session/steer" && m["params"]["message"] == message)
            })
            .count()
    };
    let before = handed(test);
    test.cx.update(|_, cx| {
        thread.update(cx, |thread, cx| thread.send(message.to_string(), cx));
    });
    for _ in 0..1000 {
        test.cx.run_until_parked();
        if handed(test) > before {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    for _ in 0..1000 {
        test.cx.run_until_parked();
        let checkpoint_ready = thread.read_with(&test.cx, |thread, _| {
            thread.turn_files_opening_ready_for_test()
        });
        if checkpoint_ready || !test.session().directory.join(".git").exists() {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    test.cx.run_until_parked();
}

fn last_prompt(test: &mut AgentsTest) -> serde_json::Value {
    let agent = test.launcher.agent();
    agent
        .received
        .lock()
        .iter()
        .rev()
        .find(|message| message["method"] == "session/prompt")
        .map(|message| message["id"].clone())
        .expect("the agent received a prompt")
}

async fn wait_for_card(test: &mut AgentsTest) {
    for _ in 0..200 {
        test.cx.run_until_parked();
        if test.bounds(CARD).is_some() {
            return;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!("the card below the answer never appeared");
}

async fn finish_turn(test: &mut AgentsTest) {
    end_turn(&test.launcher.agent());
    test.cx.run_until_parked();
    test.cx.executor().timer(Duration::from_millis(10)).await;
    test.cx.run_until_parked();
}

fn answer(test: &mut AgentsTest, text_value: &str) {
    test.launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text_value}}),
    );
    test.cx.run_until_parked();
}

fn edit_tool(test: &mut AgentsTest, call: &str, path: &Path, old_text: &str, new_text: &str) {
    test.launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Edit",
            "kind": "edit", "status": "completed", "content": [{"type": "diff",
                "path": text(path), "oldText": old_text, "newText": new_text}]}),
    );
    test.cx.run_until_parked();
}

async fn open_session(app: &Path, cx: &mut TestAppContext) -> (AgentsTest, PathBuf) {
    let mut test = AgentsTest::open(app, cx).await;
    with_global_app_state(&mut test);
    test.write_task("change two files");
    test.start().await;
    for _ in 0..1000 {
        test.cx.run_until_parked();
        if test
            .launcher
            .agent()
            .received_methods()
            .iter()
            .any(|method| method == "session/prompt")
        {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    answer(&mut test, "Opening answer.");
    finish_turn(&mut test).await;
    let directory = test.session().directory;
    (test, directory)
}

#[gpui::test]
async fn after_a_turn_that_changed_two_files_the_card_lists_them_and_a_click_opens_one(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change two files").await;
    let edited = directory.join("packages/web/index.ts");
    let edited_new = "export {}\nexport const changed = true\n";
    std::fs::write(&edited, edited_new).expect("the file is written");
    edit_tool(&mut test, "edit-1", &edited, "export {}\n", edited_new);
    let shelled = directory.join("shelled.txt");
    std::fs::write(&shelled, "one\ntwo\n").expect("the file is written");
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;

    let card = test.expect_bounds(CARD);
    assert_eq!(card_rows(&mut test).len(), 2, "one row per changed file");
    let joined = texts_in_card(&mut test).join(" ");
    assert!(joined.contains("2 changed files"), "the header: {joined}");
    assert!(joined.contains("index.ts"), "the edited file: {joined}");
    assert!(joined.contains("shelled.txt"), "the shelled file: {joined}");
    assert!(joined.contains("+3"), "added lines: {joined}");
    assert!(
        !joined.contains("changed by the agent"),
        "the card does not say who changed the files: {joined}"
    );

    // Click the shelled file's name: it is the row whose bounds hold its text.
    let names = {
        test.draw();
        let mut found: Vec<(Bounds<Pixels>, usize)> = test
            .cx
            .debug_bounds_with_prefix("turn-files-name")
            .into_iter()
            .map(|(selector, bounds)| {
                let row = selector
                    .rsplit('-')
                    .next()
                    .and_then(|suffix| suffix.parse::<usize>().ok())
                    .unwrap_or(usize::MAX);
                (bounds, row)
            })
            .collect();
        found.sort_by_key(|(bounds, _)| gpui::px(bounds.top().as_f32() * 1000.));
        found
    };
    let shelled_row = names
        .iter()
        .find(|(_, row)| *row == 1)
        .map(|(bounds, _)| *bounds)
        .expect("the shelled file's name is painted");
    let windows = test.cx.windows().len();
    test.cx
        .simulate_click(shelled_row.center(), gpui::Modifiers::none());
    test.cx.run_until_parked();
    test.draw();
    assert_eq!(
        test.cx.windows().len(),
        windows + 1,
        "clicking the name opens the file in the editor"
    );
    let editor_window = test
        .cx
        .windows()
        .into_iter()
        .find_map(|window| window.downcast::<workspace::MultiWorkspace>())
        .expect("the editor is open");
    let title = editor_window
        .update(&mut test.cx, |multi_workspace, _, cx| {
            let workspace = multi_workspace.workspace().read(cx);
            let item = workspace.active_item(cx).expect("a file is open");
            item.tab_content_text(0, cx).to_string()
        })
        .expect("the window is open");
    assert_eq!(title, "shelled.txt", "the clicked file");
    assert!(card.top() < card.bottom(), "the card is painted");
}

#[gpui::test]
async fn a_failed_turn_with_changes_has_a_card(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change one file and fail").await;
    std::fs::write(directory.join("failed.txt"), "changed\n").expect("the file is written");
    answer(&mut test, "Working on it.");
    let prompt = last_prompt(&mut test);
    test.launcher.agent().fail(&prompt, "the agent broke");
    test.cx.run_until_parked();
    wait_for_card(&mut test).await;
    let joined = texts_in_card(&mut test).join(" ");
    assert!(joined.contains("failed.txt"), "failed turn: {joined}");
}

#[gpui::test]
async fn a_later_turn_and_a_hand_edit_do_not_change_the_first_card(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change one file").await;
    let edited = directory.join("frozen.txt");
    std::fs::write(&edited, "one\n").expect("the file is written");
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;
    let before = texts_in_card(&mut test).join(" ");
    assert!(before.contains("1 changed file"), "before: {before}");

    std::fs::write(&edited, "one\ntwo\nthree 🎉\n").expect("the file is written");
    test.cx.run_until_parked();
    test.draw();
    assert_eq!(texts_in_card(&mut test).join(" "), before, "a hand edit");

    send_turn(&mut test, "just answer again").await;
    answer(&mut test, "Again.");
    finish_turn(&mut test).await;
    for _ in 0..200 {
        test.cx.run_until_parked();
        let over = thread_of(&mut test).read_with(&test.cx, |thread, _| {
            matches!(thread.status, crate::thread::ThreadStatus::Idle)
        });
        if over {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    test.draw();
    assert!(test.bounds(CARD).is_some(), "the first card is still there");
    assert_eq!(texts_in_card(&mut test).join(" "), before, "a later turn");
}

#[gpui::test]
async fn a_turn_without_changes_has_no_card(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, _directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "just answer").await;
    answer(&mut test, "Nothing changed.");
    finish_turn(&mut test).await;
    for _ in 0..200 {
        test.cx.run_until_parked();
        let over = thread_of(&mut test).read_with(&test.cx, |thread, _| {
            matches!(thread.status, crate::thread::ThreadStatus::Idle)
        });
        if over {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    test.draw();
    assert!(test.bounds(CARD).is_none(), "no card without changes");
    assert!(card_rows(&mut test).is_empty());
}

#[gpui::test]
async fn added_deleted_and_renamed_files_are_named_on_their_rows(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    let deleted = directory.join("deleted.txt");
    std::fs::write(&deleted, "gone\n").expect("the file is written");
    git(&directory, &["add", "deleted.txt"]);
    git(&directory, &["commit", "-m", "add the file to delete"]);
    let renamed_from = directory.join("старое.txt");
    std::fs::write(&renamed_from, "same\n").expect("the file is written");
    git(&directory, &["add", "старое.txt"]);
    git(&directory, &["commit", "-m", "add the file to rename"]);

    send_turn(&mut test, "add, delete and rename").await;
    std::fs::write(directory.join("added 🎉.txt"), "new\n").expect("the file is written");
    std::fs::remove_file(&deleted).expect("the file is removed");
    git(&directory, &["mv", "старое.txt", "new-name.txt"]);
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;

    assert_eq!(card_rows(&mut test).len(), 3, "added, deleted and renamed");
    let joined = texts_in_card(&mut test).join(" ");
    assert!(joined.contains("added 🎉.txt"), "added: {joined}");
    assert!(joined.contains("Added"), "added status: {joined}");
    assert!(joined.contains("deleted.txt"), "deleted: {joined}");
    assert!(joined.contains("Deleted"), "deleted status: {joined}");
    assert!(joined.contains("new-name.txt"), "renamed to: {joined}");
    assert!(joined.contains("старое.txt"), "renamed from: {joined}");
    assert!(joined.contains("Renamed"), "renamed status: {joined}");
}

#[gpui::test]
async fn a_stopped_turn_with_changes_has_a_card(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change one file and stop").await;
    std::fs::write(directory.join("stopped.txt"), "changed\n").expect("the file is written");
    answer(&mut test, "Working on it.");
    let thread = thread_of(&mut test);
    test.cx.update(|_, cx| {
        thread.update(cx, |thread, cx| thread.cancel(cx));
    });
    test.cx.run_until_parked();
    let prompt = last_prompt(&mut test);
    test.launcher
        .agent()
        .respond(&prompt, json!({"stopReason": "cancelled"}));
    test.cx.run_until_parked();
    wait_for_card(&mut test).await;
    let joined = texts_in_card(&mut test).join(" ");
    assert!(joined.contains("stopped.txt"), "stopped turn: {joined}");
}

#[gpui::test]
async fn an_emptied_file_is_not_deleted_and_a_binary_file_shows_its_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    let emptied = directory.join("emptied.txt");
    std::fs::write(&emptied, "gone soon\n").expect("the file is written");
    git(&directory, &["add", "emptied.txt"]);
    git(&directory, &["commit", "-m", "add the file to empty"]);
    let binary = directory.join("data.bin");
    std::fs::write(&binary, [0u8, 159, 146, 150]).expect("the file is written");
    git(&directory, &["add", "data.bin"]);
    git(&directory, &["commit", "-m", "add the binary file"]);

    send_turn(&mut test, "empty one file and change a binary").await;
    std::fs::write(&emptied, "").expect("the file is emptied");
    std::fs::write(&binary, [0u8, 1, 2, 3, 4]).expect("the file is written");
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;

    let joined = texts_in_card(&mut test).join(" ");
    assert!(joined.contains("emptied.txt"), "the emptied file: {joined}");
    assert!(
        !joined.contains("Deleted"),
        "an emptied file is not deleted: {joined}"
    );
    assert!(joined.contains("data.bin"), "the binary file: {joined}");
    assert!(
        joined.contains("Not a text file"),
        "the binary note is shown: {joined}"
    );
    assert!(
        !joined.contains("data.bin Deleted"),
        "a changed binary is not deleted: {joined}"
    );
}

#[gpui::test]
async fn outside_a_repository_a_reported_deletion_is_labelled_deleted(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("a plain folder");
    let root = directory.path().canonicalize().expect("the folder exists");
    let plain = root.join("plain");
    std::fs::create_dir_all(&plain).expect("the folder is made");
    std::fs::write(plain.join("seed.txt"), "seed\n").expect("the file is written");
    let (mut test, session_dir) = open_session(&plain, cx).await;
    assert!(
        !plain.ancestors().any(|dir| dir.join(".git").exists()),
        "{} is outside every repository",
        plain.display()
    );
    send_turn(&mut test, "delete one file").await;
    let gone = session_dir.join("gone.txt");
    test.launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "del-1", "title": "Delete gone.txt",
            "kind": "delete", "status": "completed", "content": [{"type": "diff",
                "path": text(&gone), "oldText": "gone\n", "newText": ""}]}),
    );
    test.cx.run_until_parked();
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;
    let joined = texts_in_card(&mut test).join(" ");
    assert!(joined.contains("gone.txt"), "the deleted file: {joined}");
    assert!(joined.contains("Deleted"), "labelled deleted: {joined}");
}

#[gpui::test]
async fn a_note_only_row_has_no_toggle_and_no_diff_card(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    let binary = directory.join("data.bin");
    std::fs::write(&binary, [0u8, 159, 146, 150]).expect("the file is written");
    git(&directory, &["add", "data.bin"]);
    git(&directory, &["commit", "-m", "add the binary file"]);

    send_turn(&mut test, "change a binary").await;
    std::fs::write(&binary, [0u8, 1, 2, 3, 4]).expect("the file is written");
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;

    let joined = texts_in_card(&mut test).join(" ");
    assert!(joined.contains("Not a text file"), "the note: {joined}");
    for (label, expanded, _) in row_nodes(&mut test) {
        if label.contains("data.bin") {
            assert_eq!(expanded, None, "a note-only row is no disclosure: {label}");
        }
    }
    click_card_row(&mut test, 0);
    assert_eq!(diff_card_count(&mut test), 0, "no empty diff card");
    let joined = texts_in_card(&mut test).join(" ");
    assert!(
        joined.contains("Not a text file"),
        "the note stays: {joined}"
    );
}

#[gpui::test]
async fn a_row_unfolds_and_folds_the_diff_of_its_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change one file").await;
    let edited = directory.join("keyboard.txt");
    std::fs::write(&edited, "line one\nline two 🎉\n").expect("the file is written");
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;

    assert_eq!(card_rows(&mut test).len(), 1, "one row in the card");
    assert!(!row_is_open(&mut test, 0), "the row starts folded");
    assert_eq!(diff_card_count(&mut test), 0, "no diff while folded");

    click_card_row(&mut test, 0);
    assert!(row_is_open(&mut test, 0), "the shelled row unfolds");
    assert_eq!(diff_card_count(&mut test), 1, "the diff is drawn");
    let unfolded = texts_in_card(&mut test).join(" ");
    assert!(
        unfolded.contains("line two 🎉"),
        "the turn's added line: {unfolded}"
    );

    click_card_row(&mut test, 0);
    assert!(!row_is_open(&mut test, 0), "a second click folds it");
    assert_eq!(diff_card_count(&mut test), 0, "the diff is gone");
}

#[gpui::test]
async fn two_rows_can_be_unfolded_at_the_same_time(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change two files").await;
    std::fs::write(directory.join("first.txt"), "first turn line\n").expect("the file is written");
    std::fs::write(directory.join("second.txt"), "second turn line\n")
        .expect("the file is written");
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;
    assert_eq!(card_rows(&mut test).len(), 2, "one row per file");

    click_card_row(&mut test, 0);
    click_card_row(&mut test, 1);
    assert_eq!(diff_card_count(&mut test), 2, "both diffs are drawn");
    let unfolded = texts_in_card(&mut test).join(" ");
    assert!(unfolded.contains("first turn line"), "first: {unfolded}");
    assert!(unfolded.contains("second turn line"), "second: {unfolded}");

    click_card_row(&mut test, 0);
    assert_eq!(
        diff_card_count(&mut test),
        1,
        "folding one leaves the other"
    );
}

#[gpui::test]
async fn after_a_later_change_the_unfolded_diff_is_still_that_of_its_turn(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change one file").await;
    let edited = directory.join("frozen.txt");
    std::fs::write(&edited, "turn line\n").expect("the file is written");
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;

    click_card_row(&mut test, 0);
    assert_eq!(diff_card_count(&mut test), 1);

    std::fs::write(&edited, "later hand edit 🎉\n").expect("the file is written");
    test.cx.run_until_parked();
    test.draw();
    let shown = texts_in_card(&mut test).join(" ");
    assert!(shown.contains("turn line"), "the turn's line: {shown}");
    assert!(
        !shown.contains("later hand edit"),
        "not the later text: {shown}"
    );
}

#[gpui::test]
async fn a_row_unfolds_with_the_keyboard(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change one file").await;
    let edited = directory.join("keyboard.txt");
    std::fs::write(&edited, "line one\nline two 🎉\n").expect("the file is written");
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;

    assert_eq!(card_rows(&mut test).len(), 1, "one row in the card");
    assert!(!row_is_open(&mut test, 0), "the row starts folded");
    assert_eq!(
        diff_card_count(&mut test),
        0,
        "no diff is drawn while folded"
    );

    // Put the keyboard on the transcript and scroll the card's entry into
    // view so its row is painted and therefore a tab stop.
    test.draw();
    let timeline_bounds = test.expect_bounds("thread-timeline");
    test.cx.simulate_click(
        timeline_bounds.left_center() + gpui::point(gpui::px(3.), gpui::px(0.)),
        gpui::Modifiers::none(),
    );
    test.cx.run_until_parked();
    let timeline = timeline_of(&mut test);
    let row_count = timeline.read_with(&test.cx, |timeline, _| timeline.keys_len_for_test());
    timeline.update(&mut test.cx, |timeline, cx| {
        timeline.scroll_to_row_for_test(row_count.saturating_sub(1), cx);
    });
    test.cx.run_until_parked();
    test.draw();

    let focuses = timeline.read_with(&test.cx, |timeline, _| timeline.turn_file_focuses());
    let (row_focus, name_focus) = focuses
        .into_iter()
        .next()
        .expect("the card row has focus handles");
    let mut on_row = false;
    for _ in 0..40 {
        test.cx.update(|window, cx| window.focus_next(cx));
        test.cx.run_until_parked();
        test.draw();
        let focused = test.cx.update(|window, cx| window.focused(cx));
        if focused.as_ref() == Some(&row_focus) {
            on_row = true;
            break;
        }
        if focused.as_ref() == Some(&name_focus) {
            break;
        }
    }
    assert!(on_row, "Tab reaches the card row itself");

    press_enter(&mut test);
    assert!(row_is_open(&mut test, 0), "Enter unfolds the row");
    assert_eq!(diff_card_count(&mut test), 1, "the diff is drawn");

    press_enter(&mut test);
    assert!(
        !row_is_open(&mut test, 0),
        "Enter on the row folds it again"
    );
    assert_eq!(
        diff_card_count(&mut test),
        0,
        "the diff is gone once folded"
    );
}
