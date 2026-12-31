//! A finished turn shows a card below its answer with the files it changed during that turn.
//!
//! The card is new with this issue, so these tests talk about it the way a reader sees it —
//! the text of the card and its rows in the window, and the file it opens — and name its
//! selectors in one place. The strip above the message field keeps counting every
//! uncommitted file, so the rows before the turn are still there.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{Bounds, Pixels, Role, TestAppContext};
use serde_json::json;

use super::super::{AgentsTest, Fixture, git, text};
use crate::sidebar::tests::end_turn;

const CARD: &str = "turn-files-card";
const ROW: &str = "turn-files-row";
const CARD_HEADER: &str = "2 changed files";
const STRIP_HEADER: &str = "4 files";

fn card_rows(test: &mut AgentsTest) -> Vec<Bounds<Pixels>> {
    test.draw();
    test.cx
        .debug_bounds_with_prefix(ROW)
        .into_iter()
        .map(|(_, bounds)| bounds)
        .collect()
}

/// The rows of the card, from top to bottom, with their bounds.
fn card_row_bounds(test: &mut AgentsTest) -> Vec<Bounds<Pixels>> {
    let mut rows = card_rows(test);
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

/// Everything a screen reader reads inside the card below the answer: its header, the file
/// names and their line counts, and its rows and what they are set to.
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

fn row_nodes(test: &mut AgentsTest) -> Vec<(String, Option<bool>, Bounds<Pixels>)> {
    let card = test.expect_bounds(CARD);
    test.cx.update(|window, cx| {
        let scale = f64::from(window.scale_factor());
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .filter(|node| node.role() == Role::DisclosureTriangle)
            .filter_map(|node| {
                let rect = node.bounds()?;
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
                if !inside(&(rect.x0, rect.y0, rect.x1, rect.y1), &card, scale) {
                    return None;
                }
                let label = node.label().map(ToString::to_string).unwrap_or_default();
                Some((label, node.is_expanded(), bounds))
            })
            .collect()
    })
}

fn row_is_open(test: &mut AgentsTest, row: usize) -> bool {
    let rows = card_row_bounds(test);
    let Some(bounds) = rows.get(row) else {
        return false;
    };
    row_nodes(test).iter().any(|(_, expanded, node_bounds)| {
        *expanded == Some(true)
            && node_bounds.top() >= bounds.top()
            && node_bounds.bottom() <= bounds.bottom()
    })
}

/// Clicks the row at `row` of the card, as a person clicking it would.
fn click_card_row(test: &mut AgentsTest, row: usize) {
    let rows = card_row_bounds(test);
    let bounds = rows.get(row).expect("a row of the card");
    let position = bounds.left_center() + gpui::point(gpui::px(4.), gpui::px(0.));
    test.cx.simulate_click(position, gpui::Modifiers::none());
    test.cx.run_until_parked();
    test.draw();
}

fn all_text(test: &mut AgentsTest) -> String {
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

fn thread_of(test: &mut AgentsTest) -> gpui::Entity<crate::thread::AgentThread> {
    test.view.read_with(&test.cx, |this, _| {
        this.active_session()
            .expect("a session is active")
            .thread
            .clone()
    })
}

async fn send_turn(test: &mut AgentsTest, message: &str) {
    // Parking lets the clock run in real time, so `run_turn`'s wait for
    // the opening checkpoint is measured against the real `git` work
    // taking it, and the prompt goes out right after it. Advancing the
    // clock here would make that wait's timer win over `git`, and the
    // checkpoint would race whatever the test writes next. What was
    // there before the turn must already be written by the caller.
    test.cx.executor().allow_parking();
    let thread = thread_of(test);
    // Count what the agent was already handed: the opening prompt of the
    // session may carry the same words, and a message sent while that turn
    // still runs goes out as `_session/steer`, not a new prompt.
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
    test.cx.run_until_parked();
    let mut prompt_arrived = false;
    for _ in 0..1000 {
        test.cx.run_until_parked();
        if handed(test) > before {
            prompt_arrived = true;
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    test.cx.run_until_parked();
    assert!(
        prompt_arrived,
        "send_turn({message:?}): the agent never received the prompt"
    );
    // The prompt goes out only after `run_turn` has stored the opening
    // checkpoint's task, so waiting for it here cannot race the writes
    // the caller makes next: the state at the start of the turn is taken.
    let mut checkpoint_ready = false;
    for _ in 0..1000 {
        test.cx.run_until_parked();
        checkpoint_ready = thread.read_with(&test.cx, |thread, _| {
            thread.turn_files_pending_task_ready_for_test()
        });
        if checkpoint_ready {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    test.cx.run_until_parked();
    assert!(
        checkpoint_ready,
        "send_turn({message:?}): the opening checkpoint was not ready"
    );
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

/// Waits for the end of the Git work that reads the folder, instead of a fixed time: the
/// card is computed once when the turn ends, so its header appears once that work is done
/// and the window answers again.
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

fn answer(test: &mut AgentsTest, text: &str) {
    test.launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}),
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

fn shell_tool(test: &mut AgentsTest, call: &str, command: &str) {
    let agent = test.launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": command,
            "kind": "execute", "status": "in_progress",
            "rawInput": {"command": command}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "status": "completed"}),
    );
    test.cx.run_until_parked();
}

/// Clicks the name of the card row at `row`, as a person clicking it would.
fn click_card_name(test: &mut AgentsTest, row: usize) {
    test.draw();
    let mut names: Vec<Bounds<Pixels>> = test
        .cx
        .debug_bounds_with_prefix("turn-files-name")
        .into_iter()
        .map(|(_, bounds)| bounds)
        .collect();
    names.sort_by(|left, right| {
        left.top()
            .partial_cmp(&right.top())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let name = names
        .get(row)
        .copied()
        .expect("the name of a card row is painted");
    test.cx
        .simulate_click(name.center(), gpui::Modifiers::none());
    test.cx.run_until_parked();
    test.draw();
}

/// Puts the keyboard on the transcript, as a person clicking into the
/// conversation would: Tab from there reaches the card the way it does for
/// the steps above it.
fn focus_transcript(test: &mut AgentsTest) {
    test.draw();
    let timeline = test.expect_bounds("thread-timeline");
    test.cx.simulate_click(
        timeline.left_center() + gpui::point(gpui::px(3.), gpui::px(0.)),
        gpui::Modifiers::none(),
    );
    test.cx.run_until_parked();
    test.draw();
}

fn press_enter(test: &mut AgentsTest) {
    test.cx.simulate_keystrokes("enter");
    test.cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").expect("the key is known"),
    });
    test.cx.run_until_parked();
}

async fn open_session(app: &Path, cx: &mut TestAppContext) -> (AgentsTest, PathBuf) {
    let mut test = AgentsTest::open(app, cx).await;
    test.write_task("change two files");
    test.start().await;
    // The opening prompt starts a turn that the fake agent never answers, so
    // end it the way a real agent would: the next message must start a turn
    // of its own, not join this one. Starting only says the session exists;
    // the prompt itself may still be on its way, so wait for it first.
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

/// Waits until the files the strip counts are the ones given, by waiting for the end of the
/// Git work that reads the folder instead of a fixed time. Unlike `expect_changes` this
/// does not need the Changes tab on screen.
async fn wait_for_strip_files(test: &mut AgentsTest, expected: &[&Path]) {
    let mut expected = expected
        .iter()
        .map(|path| path.to_path_buf())
        .collect::<Vec<_>>();
    expected.sort();
    for _ in 0..200 {
        test.cx.run_until_parked();
        let mut shown = thread_of(test).read_with(&test.cx, |thread, _| {
            thread
                .changed_diffs()
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect::<Vec<_>>()
        });
        shown.sort();
        // A file in a linked worktree is listed by its path there.
        if shown == expected {
            return;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    let shown = thread_of(test).read_with(&test.cx, |thread, _| {
        thread
            .changed_diffs()
            .iter()
            .map(|file| file.path().to_path_buf())
            .collect::<Vec<_>>()
    });
    assert_eq!(shown, expected, "the files the strip counts");
}

#[gpui::test]
async fn a_finished_turn_lists_only_the_files_it_changed_below_the_answer(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    // Two untracked files that were there before the turn. The strip counts them; the card
    // does not.
    std::fs::write(fixture.app.join("перед.txt"), "before one\n").expect("the file is written");
    std::fs::write(fixture.app.join("before-two.txt"), "before two\n")
        .expect("the file is written");
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    wait_for_strip_files(
        &mut test,
        &[
            &fixture.app.join("перед.txt"),
            &fixture.app.join("before-two.txt"),
        ],
    )
    .await;

    send_turn(&mut test, "change two files").await;
    let edited = directory.join("packages/web/index.ts");
    // One file through the edit tool the agent reports, one only on disk, as a shell command
    // would leave it.
    let edited_new = "export {}\nexport const changed = true\n";
    std::fs::write(&edited, edited_new).expect("the file is written");
    edit_tool(&mut test, "edit-1", &edited, "export {}\n", edited_new);
    let shelled = directory.join("shelled.txt");
    std::fs::write(&shelled, "written by a shell command\n").expect("the file is written");
    shell_tool(
        &mut test,
        "run-1",
        "printf 'written by a shell command\\n' > shelled.txt",
    );
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;

    let card = test.expect_bounds(CARD);
    let answer_row = test.expect_bounds("message-text-2");
    assert!(
        card.top() >= answer_row.bottom(),
        "the card stands below the answer: {card:?} under {answer_row:?}"
    );
    assert_eq!(
        card_row_bounds(&mut test).len(),
        2,
        "one row per file of the turn"
    );

    let texts = texts_in_card(&mut test);
    let joined = texts.join(" ");
    assert!(joined.contains(CARD_HEADER), "the card header: {joined}");
    assert!(
        joined.contains("+2"),
        "the added lines of the card: {joined}"
    );
    assert!(
        joined.contains("shelled.txt"),
        "the shelled file is listed: {joined}"
    );
    assert!(
        joined.contains("index.ts"),
        "the edited file is listed: {joined}"
    );
    assert!(
        !joined.contains("перед.txt") && !joined.contains("before-two.txt"),
        "files from before the turn stay out of the card: {joined}"
    );

    // The strip above the message field still counts every uncommitted file.
    wait_for_strip_files(
        &mut test,
        &[
            &fixture.app.join("перед.txt"),
            &fixture.app.join("before-two.txt"),
            &edited,
            &shelled,
        ],
    )
    .await;
    test.draw();
    let strip = test.bounds(STRIP_HEADER);
    assert!(
        strip.is_some() || all_text(&mut test).contains(STRIP_HEADER),
        "the strip still says {STRIP_HEADER}: {}",
        all_text(&mut test)
    );

    // Rows are folded at first, and the header says so to a screen reader.
    for (label, expanded, _) in row_nodes(&mut test) {
        assert_eq!(expanded, Some(false), "a folded row: {label}");
    }
}

#[gpui::test]
async fn a_turn_with_several_edits_and_kinds_of_change_lists_combined_rows(
    cx: &mut TestAppContext,
) {
    // A table: what the turn did, and the rows the card shows. Each case is a file whose
    // text at the start of the turn and at its end differs in one way, with Cyrillic and an
    // emoji in a name and in content.
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    wait_for_strip_files(&mut test, &[]).await;

    let multi = directory.join("файл 🎉.txt");
    std::fs::write(&multi, "старая строка\n").expect("the file is written");
    git(&directory, &["add", "файл 🎉.txt"]);
    git(&directory, &["commit", "-m", "add the unicode file"]);
    let renamed_from = directory.join("старое.txt");
    std::fs::write(&renamed_from, "переименовать меня\n").expect("the file is written");
    git(&directory, &["add", "старое.txt"]);
    git(&directory, &["commit", "-m", "add the file to rename"]);
    let deleted = directory.join("deleted.txt");
    std::fs::write(&deleted, "удалить меня\n").expect("the file is written");
    git(&directory, &["add", "deleted.txt"]);
    git(&directory, &["commit", "-m", "add the file to delete"]);
    let already = directory.join("already.txt");
    std::fs::write(&already, "было до хода\n").expect("the file is written");
    git(&directory, &["add", "already.txt"]);
    git(&directory, &["commit", "-m", "add a file changed before"]);
    std::fs::write(&already, "было до хода и ещё\n").expect("the file is written");
    let back = directory.join("back.txt");
    std::fs::write(&back, "old\n").expect("the file is written");
    git(&directory, &["add", "back.txt"]);
    git(&directory, &["commit", "-m", "add the unchanged file"]);
    // Wait until the folder scan has settled on the pre-turn state, so the
    // opening checkpoint of the turn sees the same files the strip counts.
    wait_for_strip_files(&mut test, &[&already]).await;

    send_turn(&mut test, "several edits").await;
    // Several edits of one file, and back to its old text in between.
    std::fs::write(&multi, "промежуточная 🎉\n").expect("the file is written");
    edit_tool(
        &mut test,
        "edit-multi-early",
        &multi,
        "старая строка\n",
        "промежуточная 🎉\n",
    );
    shell_tool(&mut test, "run-multi", "printf x > multi");
    // A file changed by an edit tool and then by a shell command, and a file
    // whose new text has lines that look like patch headers.
    let shelled_after_edit = directory.join("shelled after edit.txt");
    std::fs::write(&shelled_after_edit, "-- x\n++ y\n").expect("the file is written");
    edit_tool(
        &mut test,
        "edit-shelled",
        &shelled_after_edit,
        "старое\n",
        "-- промежуточное\n",
    );
    std::fs::write(&multi, "старая строка\nновая строка 🎉\n").expect("the file is written");
    edit_tool(
        &mut test,
        "edit-multi",
        &multi,
        "старая строка\n",
        "старая строка\nновая строка 🎉\n",
    );
    // A file back to its old text at the end is not listed. It was committed
    // before the turn, so the turn only ever changes it away and back.
    std::fs::write(&back, "temporary\n").expect("the file is written");
    std::fs::write(&back, "old\n").expect("the file is written");
    // Added, deleted and renamed.
    let added = directory.join("added.txt");
    std::fs::write(&added, "добавлено\n").expect("the file is written");
    shell_tool(&mut test, "run-added", "printf x > added.txt");
    std::fs::remove_file(&deleted).expect("the file is removed");
    shell_tool(&mut test, "run-deleted", "rm deleted.txt");
    git(&directory, &["mv", "старое.txt", "new-name.txt"]);
    shell_tool(&mut test, "run-renamed", "git mv");
    // A file that already had uncommitted changes shows only this turn's lines.
    std::fs::write(&already, "было до хода\nещё одна строка хода\n").expect("the file is written");
    edit_tool(
        &mut test,
        "edit-already",
        &already,
        "было до хода\nещё\n",
        "было до хода\nещё одна строка хода\n",
    );
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;

    let rows = card_row_bounds(&mut test);
    assert_eq!(
        rows.len(),
        6,
        "multi, added, deleted, already, the shelled file, the renamed file"
    );
    let joined = texts_in_card(&mut test).join(" ");
    assert!(
        joined.contains("файл 🎉.txt"),
        "the unicode file is listed: {joined}"
    );
    assert!(
        !joined.contains("новая строка 🎉"),
        "a folded row does not read its diff aloud: {joined}"
    );
    assert!(joined.contains("added.txt"), "an added file: {joined}");
    assert!(joined.contains("deleted.txt"), "a deleted file: {joined}");
    assert!(
        joined.contains("new-name.txt") && joined.contains("старое.txt"),
        "a renamed file names both paths: {joined}"
    );
    assert!(
        joined.contains("already.txt"),
        "the file changed before: {joined}"
    );
    assert!(
        joined.contains("shelled after edit.txt"),
        "a file changed by an edit tool and by a shell command, with a space in its name: {joined}"
    );
    // Unfold that row: the diff is the text on disk at the end of the turn
    // (`-- x`, `++ y`), not the intermediate text the edit tool reported
    // (`-- промежуточное`), and its numbers count the on-disk lines.
    // Find the row by its accessibility label, then click it.
    let nodes = row_nodes(&mut test);
    let shelled_at = nodes
        .iter()
        .position(|(label, _, _)| label.contains("shelled after edit.txt"))
        .expect("the shelled file's row");
    click_card_row(&mut test, shelled_at);
    assert!(
        row_is_open(&mut test, shelled_at),
        "the shelled row unfolds"
    );
    let unfolded = texts_in_card(&mut test).join(" ");
    assert!(
        unfolded.contains("-- x") && unfolded.contains("++ y"),
        "the diff shows the on-disk text: {unfolded}"
    );
    assert!(
        !unfolded.contains("промежуточное"),
        "the reported intermediate text is not shown: {unfolded}"
    );
    assert!(
        unfolded.contains("+2"),
        "the on-disk lines are counted: {unfolded}"
    );
    assert!(
        !joined.contains("back.txt"),
        "a file back to its old text: {joined}"
    );
    assert_already_row_shows_only_this_turn(&mut test);
}

fn assert_already_row_shows_only_this_turn(test: &mut AgentsTest) {
    // The already-changed file adds one line in this turn, not its two
    // uncommitted lines: assert on its own row label and unfolded diff,
    // not the whole card (other rows legitimately show `+1` too).
    let nodes = row_nodes(test);
    let already_at = nodes
        .iter()
        .position(|(label, _, _)| label.contains("already.txt"))
        .expect("already.txt's row");
    let already_label = &nodes[already_at].0;
    assert!(
        already_label.contains("+2") && already_label.contains("−1"),
        "only this turn's lines of already.txt: {already_label}"
    );
    click_card_row(test, already_at);
    let already_unfolded = texts_in_card(test).join(" ");
    assert!(
        already_unfolded.contains("ещё одна строка хода"),
        "this turn's line is in already.txt's diff: {already_unfolded}"
    );
    // The pre-turn line is this turn's one removed line (+2 -1 above);
    // it is in the diff only because the turn replaced it.
    assert!(
        already_unfolded.contains("было до хода и ещё"),
        "the pre-turn line is the removed side of this turn's diff: {already_unfolded}"
    );
}

#[gpui::test]
async fn a_stopped_turn_lists_what_it_changed_until_then(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change one file and stop").await;
    let edited = directory.join("stopped.txt");
    std::fs::write(&edited, "changed before the stop\n").expect("the file is written");
    shell_tool(&mut test, "run-1", "printf x > stopped.txt");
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

    assert!(test.bounds(CARD).is_some(), "a stopped turn has a card");
    let joined = texts_in_card(&mut test).join(" ");
    assert!(
        joined.contains("stopped.txt"),
        "the file changed until the stop: {joined}"
    );
}

#[gpui::test]
async fn a_failed_turn_lists_what_it_changed_until_then(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change one file and fail").await;
    let edited = directory.join("failed.txt");
    std::fs::write(&edited, "changed before the failure\n").expect("the file is written");
    shell_tool(&mut test, "run-1", "printf x > failed.txt");
    answer(&mut test, "Working on it.");
    let prompt = last_prompt(&mut test);
    test.launcher.agent().fail(&prompt, "the agent broke");
    test.cx.run_until_parked();
    wait_for_card(&mut test).await;

    assert!(test.bounds(CARD).is_some(), "a failed turn has a card");
    let joined = texts_in_card(&mut test).join(" ");
    assert!(
        joined.contains("failed.txt"),
        "the file changed until the failure: {joined}"
    );
}

#[gpui::test]
async fn a_turn_without_changes_has_no_card(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, _directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "just answer").await;
    answer(&mut test, "Nothing changed.");
    finish_turn(&mut test).await;
    // Git work for the end of the turn has to be able to finish; waiting for the card would
    // hang here, so wait until the turn is over and the window has answered.
    for _ in 0..200 {
        test.cx.run_until_parked();
        let over = thread_of(&mut test).read_with(&test.cx, |thread, _| {
            matches!(thread.status, crate::thread::ThreadStatus::Idle)
        });
        if over && test.bounds("turn-footer-2").is_some() {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    test.draw();
    assert!(
        test.bounds(CARD).is_none(),
        "a turn that changed nothing has no card"
    );
    assert!(card_rows(&mut test).is_empty());
    let joined = all_text(&mut test);
    assert!(
        !joined.contains("changed files"),
        "no card header without changes: {joined}"
    );
}

#[gpui::test]
async fn a_row_unfolds_and_opens_its_file_with_the_keyboard(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change one file").await;
    let edited = directory.join("keyboard.txt");
    std::fs::write(&edited, "line one\nline two 🎉\n").expect("the file is written");
    shell_tool(&mut test, "run-1", "printf x > keyboard.txt");
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;

    let rows = card_row_bounds(&mut test);
    assert_eq!(rows.len(), 1, "one row in the card");
    assert!(!row_is_open(&mut test, 0), "the row starts folded");
    assert!(
        test.bounds("diff-card").is_none(),
        "no diff is drawn while folded"
    );

    // Tab through the transcript into the card row, as a person would: Enter
    // on the row unfolds it, and again folds it. The row's handles carry
    // `.tab_stop(true)` (`timeline/turn_files.rs`): a plain `cx.focus_handle()`
    // defaults to `tab_stop: false`, so no amount of waiting or redrawing
    // puts the row in the tab order — a user tabbing through the transcript
    // would never reach it.
    focus_transcript(&mut test);
    // The card row is in the virtual list: scroll its entry into view so it
    // is painted (and therefore a tab stop), as scrolling there would.
    let (timeline_entity, row_count) = test.view.read_with(&test.cx, |window, cx| {
        let view = window
            .active_session()
            .expect("a session is active")
            .view
            .read(cx);
        (
            view.timeline.clone(),
            view.timeline.read(cx).keys_len_for_test(),
        )
    });
    test.cx.update(|_, cx| {
        timeline_entity.update(cx, |timeline, cx| {
            timeline.scroll_to_row(row_count.saturating_sub(1), cx);
        });
    });
    test.cx.run_until_parked();
    test.draw();
    // The one pair of handles for the painted row, read once it is on the
    // screen. It is stable across frames: `turn_file_focus` is keyed by the
    // row and only cleared when the rows are reset.
    let (row_focus, name_focus) = test
        .view
        .read_with(&test.cx, |window, cx| {
            let view = window
                .active_session()
                .expect("a session is active")
                .view
                .read(cx);
            view.timeline.read(cx).turn_file_focuses()
        })
        .into_iter()
        .next()
        .expect("the card row has a focus handle");
    let mut on_row = false;
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..40 {
        test.cx.update(|window, cx| window.focus_next(cx));
        test.cx.run_until_parked();
        test.draw();
        let focused = test.cx.update(|window, cx| window.focused(cx));
        seen.push(format!("{focused:?}"));
        if focused.as_ref() == Some(&row_focus) {
            on_row = true;
            break;
        }
        if focused.as_ref() == Some(&name_focus) {
            break;
        }
    }
    assert!(
        on_row,
        "Tab reaches the card row itself (row {row_focus:?}, name {name_focus:?}, saw {seen:?})"
    );
    press_enter(&mut test);
    assert!(row_is_open(&mut test, 0), "Enter unfolds the row");
    assert!(
        test.bounds("diff-card").is_some(),
        "the diff is drawn inside the conversation"
    );
    press_enter(&mut test);
    assert!(
        !row_is_open(&mut test, 0),
        "Enter on the row folds it again"
    );
    assert!(
        test.bounds("diff-card").is_none(),
        "the diff is gone once folded"
    );

    // One more tab stop reaches the name: Enter on it opens the file beside the
    // conversation.
    test.cx.update(|window, cx| window.focus_next(cx));
    test.cx.run_until_parked();
    test.draw();
    let focused = test.cx.update(|window, cx| window.focused(cx));
    assert_eq!(
        focused.as_ref(),
        Some(&name_focus),
        "Tab from the row reaches its name"
    );
    press_enter(&mut test);
    test.cx.run_until_parked();
    test.draw();
    test.expect_bounds("inspector-file-name");
    let panel = all_text(&mut test);
    assert!(
        panel.contains("keyboard.txt") && panel.contains("line two"),
        "Enter on the name opens its file: {panel}"
    );
}

#[gpui::test]
async fn a_click_on_the_name_opens_the_file_without_unfolding_the_row(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change one file").await;
    let edited = directory.join("clicked.txt");
    std::fs::write(&edited, "line one\nline two 🎉\n").expect("the file is written");
    shell_tool(&mut test, "run-1", "printf x > clicked.txt");
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;

    assert!(!row_is_open(&mut test, 0), "the row starts folded");
    click_card_name(&mut test, 0);
    test.expect_bounds("inspector-file-name");
    let panel = all_text(&mut test);
    assert!(
        panel.contains("clicked.txt") && panel.contains("line two"),
        "clicking the name opens its file: {panel}"
    );
    assert!(
        !row_is_open(&mut test, 0),
        "clicking the name does not unfold the row"
    );
    assert!(test.bounds("diff-card").is_none(), "the diff stays folded");
}

#[gpui::test]
async fn a_turn_the_agent_dies_over_still_shows_its_card(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change one file and die").await;
    let edited = directory.join("died.txt");
    std::fs::write(&edited, "changed before the agent died\n").expect("the file is written");
    shell_tool(&mut test, "run-1", "printf x > died.txt");
    answer(&mut test, "Working on it.");
    // No prompt response ever arrives: the card can only come from the
    // closing checkpoint `close()` takes when the agent dies, not from
    // `finish_turn`.
    test.launcher.agent().exit();
    test.cx.run_until_parked();
    wait_for_card(&mut test).await;
    assert_eq!(
        card_row_bounds(&mut test).len(),
        1,
        "only the shell-changed file is listed"
    );
    let joined = texts_in_card(&mut test).join(" ");
    assert!(
        joined.contains("died.txt"),
        "the file changed until the agent died: {joined}"
    );
    assert!(joined.contains("+1"), "its one added line: {joined}");
    // The row's old side is the pre-turn state (the file did not exist):
    // unfolding shows only the added line, so the opening checkpoint
    // behind the card predates the edit. The sign and the line text are
    // separate nodes, and a removed line renders with a U+2212 minus:
    // look for the sign node belonging to this line's text.
    click_card_row(&mut test, 0);
    let lines = texts_in_card(&mut test);
    // The tree order is the line text, its number, then its sign.
    let signed = |sign: &str, wanted: &str| {
        lines
            .windows(3)
            .any(|triple| triple[0] == wanted && triple[2] == sign)
    };
    assert!(
        signed("+", "changed before the agent died"),
        "the added line unfolds as added: {lines:?}"
    );
    assert!(
        !signed("\u{2212}", "changed before the agent died"),
        "no removed line from a stale opening snapshot: {lines:?}"
    );
    assert!(
        joined.contains("1 changed file"),
        "one file in the card: {joined}"
    );
}

#[gpui::test]
async fn a_turn_the_agent_dies_over_after_streaming_keeps_the_prompt_unanswered(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (mut test, _directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "answer and die 🎉").await;
    answer(&mut test, "Working on it 🎉");
    test.launcher.agent().exit();
    test.cx.run_until_parked();
    for _ in 0..100 {
        let closed = thread_of(&mut test).read_with(&test.cx, |thread, _| {
            matches!(thread.status, crate::thread::ThreadStatus::Closed(_))
                || matches!(thread.status, crate::thread::ThreadStatus::Failed(_))
        });
        if closed {
            break;
        }
        test.cx.run_until_parked();
    }
    let unanswered = thread_of(&mut test).read_with(&test.cx, |thread, _| {
        thread
            .unanswered_messages()
            .iter()
            .map(|m| m.text.to_string())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        unanswered,
        ["answer and die 🎉"],
        "the prompt the agent died over is unanswered"
    );
}

#[gpui::test]
async fn outside_a_git_repository_the_card_lists_the_reported_edits(cx: &mut TestAppContext) {
    // A plain folder with no .git anywhere above the session folder.
    let directory = tempfile::tempdir().expect("a plain folder");
    let root = directory.path().canonicalize().expect("the folder exists");
    let plain = root.join("plain");
    std::fs::create_dir_all(&plain).expect("the folder is made");
    std::fs::write(plain.join("seed.txt"), "seed\n").expect("the file is written");
    let (mut test, session_dir) = open_session(&plain, cx).await;
    // The session really is outside a repository: its folder is the plain
    // folder, and no `.git` lies on the way up from it.
    assert_eq!(
        thread_of(&mut test).read_with(&test.cx, |thread, _| thread
            .working_directory()
            .to_path_buf()),
        session_dir,
        "the session works in the plain folder"
    );
    assert!(
        !plain.ancestors().any(|dir| dir.join(".git").exists()),
        "{} is outside every repository",
        plain.display()
    );
    send_turn(&mut test, "edit one file").await;
    let edited = session_dir.join("reported.txt");
    std::fs::write(&edited, "line one\nline two 🎉\n").expect("the file is written");
    edit_tool(
        &mut test,
        "edit-1",
        &edited,
        "line one\n",
        "line one\nline two 🎉\n",
    );
    // A shell-changed file with no reported edit must NOT be listed: there
    // is no checkpoint outside a repository, so only reported edits count.
    let shelled = session_dir.join("shelled-only.txt");
    std::fs::write(&shelled, "not reported\n").expect("the file is written");
    shell_tool(&mut test, "run-1", "printf x > shelled-only.txt");
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;
    assert_eq!(
        card_row_bounds(&mut test).len(),
        1,
        "only the reported edit is listed outside a repository"
    );
    let joined = texts_in_card(&mut test).join(" ");
    assert!(
        joined.contains("reported.txt"),
        "the reported edit is listed outside a repository: {joined}"
    );
    assert!(
        !joined.contains("shelled-only.txt"),
        "an unreported shell edit has no checkpoint to find it outside a repository: {joined}"
    );
}

#[gpui::test]
async fn edits_and_commits_after_the_card_do_not_change_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change one file").await;
    let edited = directory.join("frozen.txt");
    std::fs::write(&edited, "one\n").expect("the file is written");
    shell_tool(&mut test, "run-1", "printf x > frozen.txt");
    answer(&mut test, "Done.");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;
    let before = texts_in_card(&mut test).join(" ");
    // Edit by hand and commit afterwards: the card is the state at turn end.
    std::fs::write(&edited, "one\ntwo\nthree\n").expect("the file is written");
    git(&directory, &["add", "frozen.txt"]);
    git(&directory, &["commit", "-m", "after the turn"]);
    test.cx.run_until_parked();
    test.draw();
    let after = texts_in_card(&mut test).join(" ");
    assert_eq!(
        before, after,
        "later edits and commits do not change the card"
    );
    // A later turn that changes nothing must not overwrite it either.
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
    assert!(
        test.bounds(CARD).is_some(),
        "the first card is still there after a later turn"
    );
    let later = texts_in_card(&mut test).join(" ");
    assert_eq!(
        later, before,
        "a later turn does not overwrite or remove the first card"
    );
}

#[gpui::test]
async fn reopening_the_session_shows_no_card(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, directory) = open_session(&fixture.app, cx).await;
    send_turn(&mut test, "change one file 🎉").await;
    let edited = directory.join("reopened.txt");
    std::fs::write(&edited, "one\n").expect("the file is written");
    shell_tool(&mut test, "run-1", "printf x > reopened.txt");
    answer(&mut test, "Done 🎉");
    finish_turn(&mut test).await;
    wait_for_card(&mut test).await;
    assert!(
        test.bounds(CARD).is_some(),
        "the card shows in the live session"
    );
    // Cards are not kept when the session is opened again: they live only
    // in the in-memory transcript, never in the stored tail. The stored
    // tail is what a reopen shows first (`show_until_loaded`), through
    // `shown_entries` and `turn_files`, which answers empty while a
    // stored tail is shown. Drive that reopen path on this same thread:
    // take its tail as it would be stored, show it as a reopen does, and
    // assert the transcript is there but no card is.
    let thread = thread_of(&mut test);
    let tail = thread.read_with(&test.cx, |thread, _| {
        thread
            .tail_to_store()
            .expect("the finished conversation can be stored")
    });
    assert!(
        tail.messages().any(|text| text.contains("change one file")),
        "the stored tail carries the prompt"
    );
    assert!(
        tail.messages().any(|text| text.contains("Done")),
        "the stored tail carries the answer"
    );
    test.cx.update(|_, cx| {
        thread.update(cx, |thread, cx| thread.show_until_loaded(tail, cx));
    });
    test.cx.run_until_parked();
    test.draw();
    let shown = thread.read_with(&test.cx, |thread, _| {
        thread
            .shown_entries()
            .iter()
            .filter_map(|entry| match entry {
                crate::thread::ThreadEntry::User { text } => Some(text.to_string()),
                crate::thread::ThreadEntry::Assistant { text, .. } => Some(text.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
    });
    assert!(
        shown.iter().any(|text| text.contains("change one file"))
            && shown.iter().any(|text| text.contains("Done")),
        "the reopened transcript is shown: {shown:?}"
    );
    assert!(
        test.bounds(CARD).is_none(),
        "no card is drawn for a reopened session"
    );
    assert!(
        card_rows(&mut test).is_empty(),
        "no card rows for a reopened session"
    );
}
