use git::repository::{CheckpointFile, RepoPath};

use super::super::DiffLine;
use super::*;

fn reported(path: &str, old_text: Option<&str>, new_text: &str) -> ComputedDiff {
    ComputedDiff::new(FileDiff {
        path: PathBuf::from(path),
        old_text: old_text.map(ToOwned::to_owned),
        new_text: new_text.to_string(),
    })
}

fn checkpoint_file(
    path: &str,
    renamed_from: Option<&str>,
    old: Option<&[u8]>,
    new: Option<&[u8]>,
    is_binary: bool,
) -> CheckpointFile {
    CheckpointFile {
        path: RepoPath::new(path).expect("a repo path"),
        renamed_from: renamed_from.map(|old| RepoPath::new(old).expect("a repo path")),
        old_content: old.map(<[u8]>::to_vec),
        new_content: new.map(<[u8]>::to_vec),
        is_binary,
        is_truncated: false,
        mode_changed: false,
    }
}

#[test]
fn several_edits_of_one_file_are_one_row_from_first_to_last() {
    let rows = combine(vec![
        reported("/repo/файл 🎉.txt", Some("старая\n"), "промежуточная\n"),
        reported(
            "/repo/файл 🎉.txt",
            Some("промежуточная\n"),
            "старая\nновая 🎉\n",
        ),
    ]);
    assert_eq!(rows.len(), 1);
    let Some(row) = rows.first() else {
        panic!("a row");
    };
    assert_eq!(row.file.old_text.as_deref(), Some("старая\n"));
    assert_eq!(row.file.new_text, "старая\nновая 🎉\n");
    assert_eq!((row.added, row.removed), (1, 0));
}

#[test]
fn a_file_back_to_its_old_text_is_not_listed() {
    let rows = combine(vec![
        reported("/repo/a.txt", Some("old\n"), "new\n"),
        reported("/repo/a.txt", Some("new\n"), "old\n"),
    ]);
    assert!(rows.is_empty());
    // And in a repository: the checkpoints of such a turn are equal, so
    // the file is not in the listing at all.
    let file = checkpoint_file("a.txt", None, Some(b"same\n"), Some(b"same\n"), false);
    assert!(checkpoint_row(&file, Path::new("/repo")).is_none());
}

#[test]
fn added_deleted_and_other_files_kept_in_report_order() {
    let rows = combine(vec![
        reported("/repo/b.txt", Some("было\n"), "стало\n"),
        reported("/repo/added.txt", None, "добавлено\n"),
        reported("/repo/a.txt", Some("было\n"), "стало\n"),
    ]);
    let paths: Vec<PathBuf> = rows.iter().map(|row| row.file.path.clone()).collect();
    assert_eq!(
        paths,
        vec![
            PathBuf::from("/repo/b.txt"),
            PathBuf::from("/repo/added.txt"),
            PathBuf::from("/repo/a.txt"),
        ]
    );
    let added = rows.get(1).expect("the added file");
    assert_eq!(added.file.old_text, None);
}

#[test]
fn checkpoint_rows_name_added_deleted_renamed_and_space_paths() {
    let work = Path::new("/repo");
    let added = checkpoint_file(
        "a file with a space.txt",
        None,
        None,
        Some("-- x\n++ y\nдобавлено 🎉\n".as_bytes()),
        false,
    );
    let row = checkpoint_row(&added, work).expect("an added file is a row");
    assert_eq!(
        row.file.path,
        PathBuf::from("/repo/a file with a space.txt")
    );
    assert_eq!(
        row.lines
            .iter()
            .filter(|line| matches!(line, DiffLine::Added(_)))
            .count(),
        3,
        "lines that look like patch headers stay file text: {:?}",
        row.lines
    );

    let deleted = checkpoint_file(
        "deleted.txt",
        None,
        Some("удалить\n".as_bytes()),
        None,
        false,
    );
    let row = checkpoint_row(&deleted, work).expect("a deleted file is a row");
    assert_eq!(row.file.new_text, "");
    assert_eq!(row.file.old_text.as_deref(), Some("удалить\n"));

    let renamed = checkpoint_file(
        "new name.txt",
        Some("старое.txt"),
        Some("переименовать\n".as_bytes()),
        Some("переименовать\n".as_bytes()),
        false,
    );
    let row = checkpoint_row(&renamed, work).expect("a pure rename is a row");
    assert_eq!((row.added, row.removed), (0, 0));
    assert_eq!(row.renamed_from, Some(PathBuf::from("/repo/старое.txt")));
}

#[test]
fn undecodable_sides_never_read_as_known_zero_counts() {
    use super::super::DiffState;
    // A known binary header makes decode_git_text fail on both sides
    // while the blob flag says text: counts stay unknown (a note
    // row), never a known (0,0) "renamed".
    let both_bad = checkpoint_file(
        "both.bin",
        None,
        Some(b"\x89PNG\r\n\x1a\n\0\0"),
        Some(b"\x89PNG\r\n\x1a\n\0\x01"),
        false,
    );
    let row = checkpoint_row(&both_bad, Path::new("/repo")).expect("the file is shown");
    assert_eq!(
        row.state,
        DiffState::Pending,
        "counts unknown, not known zero"
    );
    assert_eq!((row.added, row.removed), (0, 0));
    assert!(
        row.lines
            .iter()
            .all(|line| matches!(line, DiffLine::Hunk(_))),
        "a bare note row: {:?}",
        row.lines
    );
    // An added file whose new side is undecodable: still added
    // (`old_text: None`), counts unknown.
    let added_bytes: &[u8] = b"\x89PNG\r\n\x1a\n\0\0";
    let added = checkpoint_file("added.bin", None, None, Some(&added_bytes), false);
    let row = checkpoint_row(&added, Path::new("/repo")).expect("the file is shown");
    assert_eq!(row.file.old_text, None, "still an added file");
    assert_eq!(row.state, DiffState::Pending);
    // A renamed file whose old side is undecodable but whose new side
    // decoded: the new side still counts, against the bad side shown
    // empty. This is not an added file: its old side is present.
    let renamed_bad_old = checkpoint_file(
        "new-name.txt",
        Some("старое.bin"),
        Some(b"\x89PNG\r\n\x1a\n\0\0"),
        Some("чистый текст\n".as_bytes()),
        false,
    );
    let row = checkpoint_row(&renamed_bad_old, Path::new("/repo")).expect("the file is shown");
    assert_eq!(
        row.file.old_text,
        Some(String::new()),
        "old side present but bad"
    );
    assert_eq!((row.added, row.removed), (1, 0), "new side counted");
    assert_eq!(row.state, DiffState::Ready);
    // A modified file whose new side is undecodable: the good old side
    // still counts as removed lines, shown against the bad side empty.
    let modified_bad_new = checkpoint_file(
        "modified.bin",
        None,
        Some("было\nещё строка\n".as_bytes()),
        Some(b"\x89PNG\r\n\x1a\n\0\0"),
        false,
    );
    let row = checkpoint_row(&modified_bad_new, Path::new("/repo")).expect("the file is shown");
    assert_eq!(
        (row.added, row.removed),
        (0, 2),
        "old side counted as removed"
    );
    assert_eq!(row.file.new_text, "", "bad new side shown empty");
    assert_eq!(row.state, DiffState::Ready);
    assert!(
        row.lines
            .iter()
            .any(|line| matches!(line, DiffLine::Removed(text)
            if text == "ещё строка")),
        "the removed lines stay visible: {:?}",
        row.lines
    );
    // A file with no old side at all cannot have a bad old side: a pure
    // added file with a decoded new side counts every line as added.
    let pure_added = checkpoint_file(
        "pure-added.txt",
        None,
        None,
        Some("added 🎉\n".as_bytes()),
        false,
    );
    let row = checkpoint_row(&pure_added, Path::new("/repo")).expect("the file is shown");
    assert_eq!(row.file.old_text, None, "still an added file");
    assert_eq!((row.added, row.removed), (1, 0));
    assert_eq!(row.state, DiffState::Ready);
}

#[test]
fn a_file_that_cannot_be_decoded_is_shown_with_a_note() {
    let file = checkpoint_file(
        "бинарный.bin",
        None,
        Some(b"\x89PNG\r\n\x1a\n\0\0"),
        Some(b"\x89PNG\r\n\x1a\n\0\x01"),
        false,
    );
    let row = checkpoint_row(&file, Path::new("/repo")).expect("the file is shown");
    assert!(
        row.lines
            .iter()
            .any(|line| matches!(line, DiffLine::Hunk(note) if note == "Not a text file")),
        "shown as the other diffs show it: {:?}",
        row.lines
    );
}

#[gpui::test]
async fn a_failed_opening_or_closing_checkpoint_falls_back_to_reported(
    cx: &mut gpui::TestAppContext,
) {
    // No opening at all (the pending task resolved to None: no
    // repository, or the opening checkpoint failed): reported only.
    let pending = cx.spawn(async move |_| None::<TurnStart>);
    let rows = compute_files(
        Some(pending),
        vec![reported("/repo/reported.txt", Some("old\n"), "new\n")],
    )
    .await;
    assert_eq!(rows.len(), 1, "only the reported edit, no opening");
    assert_eq!(rows[0].file.path, PathBuf::from("/repo/reported.txt"));

    // An opening whose finish fails (closing checkpoint or diff):
    // reported only. This pins the `Err => reported` wiring of
    // `compute_files`; that a real bad blob is what makes
    // `read_diff_files` fail inside a repository is covered by that
    // function's own contract (one bad blob fails the whole listing),
    // not driven end to end here.
    let fs = fs::FakeFs::new(cx.executor());
    fs.insert_tree("/repo", serde_json::json!({".git": {}, "a.txt": "old\n"}))
        .await;
    let repository = fs
        .open_repo(Path::new("/repo/.git"), None)
        .expect("the fake repository opens");
    let start = TurnStart {
        repository,
        checkpoint: git::repository::GitRepositoryCheckpoint {
            commit_sha: git::Oid::from_bytes(&[7u8; 20]).expect("an oid"),
        },
        work_directory: PathBuf::from("/repo"),
    };
    let pending = cx.spawn(async move |_| Some(start));
    let rows = compute_files(
        Some(pending),
        vec![reported("/repo/reported.txt", Some("old\n"), "new\n")],
    )
    .await;
    assert_eq!(rows.len(), 1, "only the reported edit, failed finish");
    assert_eq!(rows[0].file.path, PathBuf::from("/repo/reported.txt"));
}

fn user(text: &str) -> ThreadEntry {
    ThreadEntry::User { text: text.into() }
}

fn assistant(text: &str) -> ThreadEntry {
    ThreadEntry::Thought {
        text: text.into(),
        started: std::time::Instant::now(),
        duration: None,
    }
}

fn notice(text: &str) -> ThreadEntry {
    ThreadEntry::Notice {
        text: text.into(),
        kind: super::super::NoticeKind::Info,
    }
}

fn turn_end_is(entries: &[ThreadEntry], end: usize, prompt: usize) -> bool {
    is_turn_files_end(entries, end, prompt)
}

#[test]
fn a_pending_end_held_after_an_insert_before_it_still_holds() {
    // Insert before `end` and remap the pending end with it; the strict
    // check then still sees `end` as this turn's last entry.
    let entries = [user("fix 🎉"), assistant("one"), assistant("two")];
    assert!(turn_end_is(&entries, 2, 0));
    // A later turn has not started, and the entry after `end` is absent.
    let with_next = [
        user("fix 🎉"),
        assistant("one"),
        assistant("two"),
        user("next"),
    ];
    assert!(
        turn_end_is(&with_next, 2, 0),
        "the next user entry bounds the turn"
    );
    // An answer entry right after `end` means the turn goes on there.
    let goes_on = [
        user("fix 🎉"),
        assistant("one"),
        assistant("two"),
        assistant("three"),
    ];
    assert!(
        turn_end_is(&goes_on, 2, 0),
        "entries after end do not refuse the card"
    );
    // A card under an earlier entry of the same turn is refused the
    // same way: an answer follows it inside the turn.
    assert!(
        turn_end_is(&goes_on, 1, 0),
        "the identity check in store_turn_files refuses a wrong end"
    );
    // The turn that follows in `other_turn` ends at its own last entry:
    // for its prompt, that entry holds; claimed for the earlier turn,
    // the answer that follows `end` inside the later turn refuses it.
    let other_turn = [
        user("fix 🎉"),
        assistant("one"),
        user("next"),
        assistant("two"),
        assistant("three"),
    ];
    assert!(turn_end_is(&other_turn, 4, 2));
    assert!(turn_end_is(&other_turn, 3, 0));
    // A user entry inside the turn is a message that joined it: the
    // turn's last entry still holds for the prompt it began at.
    let joined = [
        user("fix 🎉"),
        user("and this too"),
        assistant("one"),
        assistant("two"),
    ];
    assert!(turn_end_is(&joined, 3, 0));
    // A prompt that is also its turn's last entry holds, at the end of
    // the transcript or right before the next turn's prompt.
    let lone = [notice("before"), user("fix")];
    assert!(turn_end_is(&lone, 1, 1));
    let lone_next = [user("fix"), user("next")];
    assert!(turn_end_is(&lone_next, 0, 0));
    // A notice between `end` and a later answer does not hide that the
    // turn went on: the scan runs to the next user entry, not one step.
    let separated = [
        user("fix 🎉"),
        assistant("one"),
        notice("a note 🚀"),
        assistant("two"),
    ];
    assert!(
        turn_end_is(&separated, 1, 0),
        "an answer after a notice does not refuse it"
    );
    // Notices alone after `end` still hold, up to the next user entry.
    let noted = [
        user("fix 🎉"),
        assistant("one"),
        notice("a note 🚀"),
        user("next"),
    ];
    assert!(turn_end_is(&noted, 1, 0), "only notices follow");
}

/// A thread whose first message is `prompt`, with the harness answering
/// session setup and holding every prompt until the test ends it.
fn started_thread(prompt: &str, cx: &mut gpui::TestAppContext) -> gpui::Entity<AgentThread> {
    use std::sync::Arc;

    use serde_json::json;

    use crate::{
        acp::tests::{FakeLauncher, method},
        harness::Harness,
        thread::StartOptions,
    };
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1,
                    "agentCapabilities": {"promptCapabilities": {"image": true}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => {}
            _ => {
                agent.respond(id, json!({}));
            }
        }
    }));
    let thread = cx.new(|cx| {
        AgentThread::start(
            StartOptions {
                harness: Harness::ClaudeCode,
                command: crate::acp::AgentCommand {
                    program: PathBuf::from("agent"),
                    arguments: Vec::new(),
                    environment: Vec::new(),
                },
                directory: PathBuf::from("/code/app"),
                model: None,
                effort: None,
                mode: None,
                client_version: "0.0.0".into(),
            },
            Some(prompt.to_string()),
            launcher,
            None,
            cx,
        )
    });
    cx.run_until_parked();
    thread
}

fn edit_tool(id: &str, path: &str, old_text: &str, new_text: &str) -> ThreadEntry {
    use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};

    ThreadEntry::Tool(super::super::ToolEntry {
        id: id.into(),
        title: "Edit".into(),
        kind: ToolKind::Edit,
        status: ToolCallStatus::Completed,
        paths: vec![PathBuf::from(path)],
        diffs: vec![reported(path, Some(old_text), new_text)],
        output: None,
        raw_output: None,
        raw_input: None,
        tool_name: Some("edit".into()),
        failure: None,
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: Default::default(),
    })
}

/// One file under the last entry of the turn, as the reader sees it.
fn card_files(thread: &AgentThread) -> Vec<PathBuf> {
    thread
        .entries
        .iter()
        .enumerate()
        .filter_map(|(index, _)| {
            let files = thread.entries.turn_files(index);
            (!files.is_empty()).then(|| files[0].file.path.clone())
        })
        .collect()
}

#[gpui::test]
async fn a_pending_card_follows_its_end_through_removal_insertion_and_move(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::AppContext as _;

    // Each scenario: the first message opens the turn, a reported edit
    // and an answer end it, and its card is still being worked out when
    // an entry before the turn's end is removed, a kept mark is inserted
    // before it, or an entry inside the turn moves to the end. The card
    // must land under the turn's last entry whichever way it moved.
    for scenario in ["removed", "inserted", "at_end", "at_prompt", "moved"] {
        let thread = started_thread("fix 🎉", cx);
        let fs = fs::FakeFs::new(cx.executor());
        thread.update(cx, |thread, _| {
            thread.fs = Some(fs as std::sync::Arc<dyn fs::Fs>);
        });
        let answer =
            cx.new(|cx| markdown::Markdown::new_answer("It builds again 🚀".into(), None, cx));
        thread.update(cx, |thread, cx| {
            thread.entries.push(notice("before the turn 🚀"));
            if scenario != "at_end" {
                thread.entries.push(user("and this too 🚀"));
            }
            thread.entries.push(edit_tool(
                "edit-1",
                "/code/app/файл.txt",
                "старая\n",
                "новая 🎉\n",
            ));
            thread.entries.push(ThreadEntry::Assistant {
                text: "It builds again 🚀".into(),
                markdown: answer,
            });
            // The turn ends here: its card starts being worked out, with
            // the end still pending delivery. Its opening checkpoint is
            // still being taken, so the work cannot deliver yet either.
            thread.turn_files_pending = 7;
            let (release, hold) = futures::channel::oneshot::channel::<Option<super::TurnStart>>();
            std::mem::forget(release);
            thread.turn_files_pending_task =
                Some(cx.spawn(async move |_, _| hold.await.ok().flatten()));
            thread.finish_turn_files(Some(0), cx);
        });
        thread.read_with(cx, |thread, _| {
            assert!(
                thread.entries.has_turn_files_end(7),
                "{scenario}: the card is still pending"
            );
        });

        thread.update(cx, |thread, _| match scenario {
            // An entry before the turn's end goes away.
            "removed" => thread.remove_entry(1),
            // A kept mark lands before the turn's end, as a replay puts
            // a notice the agent left out back into its turn.
            "inserted" => {
                thread
                    .entries
                    .keep_marks(&[user("fix 🎉"), notice("kept 🚀")]);
            }
            // A kept mark inserted exactly at the pending end: it takes
            // the end's place and the end follows it. Under a strict `>`
            // remap the end would stay on the kept notice.
            "at_end" => {
                // The kept turn has the edit before the notice and no
                // answer: the notice belongs after both the tool and the
                // (absent) answers... place_offset lands it on the answer
                // entry itself, i.e. exactly at the pending end (3).
                thread.entries.keep_marks(&[
                    user("fix 🎉"),
                    edit_tool("edit-1", "/code/app/файл.txt", "старая\n", "новая 🎉\n"),
                    notice("kept 🚀"),
                ]);
            }
            // A kept mark inserted exactly at the prompt: prompt and end
            // shift together, so the card still hangs on the answer.
            "at_prompt" => {
                thread
                    .entries
                    .keep_marks(&[notice("kept 🚀"), user("fix 🎉")]);
            }
            // The joined message inside the turn moves behind the answer.
            _ => thread.move_entry_to_end(2),
        });
        thread.read_with(cx, |thread, _| {
            assert!(
                thread.entries.has_turn_files_end(7),
                "{scenario}: the pending end survived"
            );
        });

        // The worked-out card arrives now, and must sit under the
        // turn's last entry, none earlier.
        thread.update(cx, |thread, _| {
            thread.deliver_turn_files(
                7,
                thread.session_id.clone(),
                vec![reported(
                    "/code/app/файл.txt",
                    Some("старая\n"),
                    "новая 🎉\n",
                )],
            );
        });
        thread.read_with(cx, |thread, _| {
            // The turn's last entry after the move: the answer, at the
            // index the remapping above moved its end to.
            let expected = match scenario {
                "inserted" => 5,
                // Kept exactly at the pending end (3), the answer moves to 4.
                "at_end" => 4,
                // Kept at the prompt, everything moves by one: user 1,
                // notice 2 leaving the answer at 5.
                "at_prompt" => 5,
                _ => 3,
            };
            assert!(
                matches!(
                    thread.entries.get(expected),
                    Some(ThreadEntry::Assistant { .. })
                ),
                "{scenario}: the expected entry is the answer"
            );
            let landed: Vec<usize> = thread
                .entries
                .iter()
                .enumerate()
                .filter(|(index, _)| !thread.entries.turn_files(*index).is_empty())
                .map(|(index, _)| index)
                .collect();
            assert_eq!(
                landed,
                [expected],
                "{scenario}: the card sits under the turn's last entry"
            );
            assert_eq!(
                card_files(thread),
                [PathBuf::from("/code/app/файл.txt")],
                "{scenario}: the card of the turn"
            );
            assert!(
                !thread.entries.has_turn_files_end(7),
                "{scenario}: nothing is left pending"
            );
        });
    }
}

#[test]
fn a_deleted_empty_file_is_listed_and_an_added_empty_file_is_not_a_rename() {
    let rows = combine(vec![reported("/repo/empty.txt", None, "")]);
    assert_eq!(rows.len(), 1, "adding an empty file is a change");
    let file = checkpoint_file("empty.txt", None, Some(b""), None, false);
    assert!(
        checkpoint_row(&file, Path::new("/repo")).is_some(),
        "deleted empty file"
    );
    let added = checkpoint_file("new-empty.txt", None, None, Some(b""), false);
    let row = checkpoint_row(&added, Path::new("/repo")).expect("added empty file");
    assert_eq!((row.added, row.removed), (0, 0));
    assert!(row.renamed_from.is_none());
}

#[test]
fn an_over_limit_file_is_cut_the_same_way_on_both_paths() {
    let big = "x".repeat(super::super::MAX_DIFF_BYTES + 1);
    let rows = combine(vec![reported("/repo/big.txt", Some("a\n"), &big)]);
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0]
            .lines
            .iter()
            .any(|line| matches!(line, DiffLine::Hunk(h) if h.contains("Too large"))),
        "reported path cuts over-limit diffs: {:?}",
        rows[0].lines
    );
    let file = checkpoint_file("big.txt", None, Some(b"a\n"), Some(big.as_bytes()), false);
    let row = checkpoint_row(&file, Path::new("/repo")).expect("checkpoint row");
    assert!(
        row.lines
            .iter()
            .any(|line| matches!(line, DiffLine::Hunk(h) if h.contains("Too large"))),
        "checkpoint path cuts over-limit diffs: {:?}",
        row.lines
    );
    let truncated = CheckpointFile {
        is_truncated: true,
        ..checkpoint_file("big.txt", None, Some(b"a\n"), Some(b"x"), false)
    };
    let row = checkpoint_row(&truncated, Path::new("/repo")).expect("truncated row");
    assert!(
        row.lines
            .iter()
            .any(|line| matches!(line, DiffLine::Hunk(h) if h.contains("Too large"))),
        "a truncated blob is too large, not binary: {:?}",
        row.lines
    );
}

#[test]
fn a_mode_only_change_is_listed() {
    let file = CheckpointFile {
        mode_changed: true,
        ..checkpoint_file(
            "script.sh",
            None,
            Some(b"echo hi\n"),
            Some(b"echo hi\n"),
            false,
        )
    };
    assert!(
        checkpoint_row(&file, Path::new("/repo")).is_some(),
        "same blob, new mode is still a change"
    );
    let same = checkpoint_file(
        "script.sh",
        None,
        Some(b"echo hi\n"),
        Some(b"echo hi\n"),
        false,
    );
    assert!(checkpoint_row(&same, Path::new("/repo")).is_none());
}

/// Unprompted work the agent begins by itself (a tool call with no turn
/// running) gets its opening checkpoint stored, not dropped: finishing it
/// records a pending card under its last entry, keyed unprompted.
#[gpui::test]
async fn unprompted_work_stores_its_opening_checkpoint(cx: &mut gpui::TestAppContext) {
    use agent_client_protocol_schema::v1 as schema;

    let thread = started_thread("fix 🎉", cx);
    let fs = fs::FakeFs::new(cx.executor());
    fs.insert_tree(
        "/code/app",
        serde_json::json!({".git": {}, "shelled.txt": "old 🚀\n"}),
    )
    .await;
    thread.update(cx, |thread, _| {
        thread.fs = Some(fs.clone() as std::sync::Arc<dyn fs::Fs>);
    });
    // End the prompted turn: answer it through the entry list the way
    // finish_turn would leave it, then let the agent speak by itself.
    thread.update(cx, |thread, cx| {
        let _ = thread.turn.take();
        thread.status = crate::thread::ThreadStatus::Idle;
        thread.entries.push(notice("before 🚀"));
        let update: schema::SessionUpdate = serde_json::from_value(serde_json::json!({
            "sessionUpdate": "tool_call", "toolCallId": "run-1", "title": "run",
            "kind": "execute", "status": "in_progress",
        }))
        .expect("a tool call update");
        assert!(matches!(update, schema::SessionUpdate::ToolCall(_)));
        thread.note_unprompted_work(&update, cx);
        assert!(
            thread.turn_files_pending_task.is_some(),
            "the opening checkpoint task is stored, not dropped"
        );
        assert_eq!(thread.turn_files_pending, 2, "its generation was begun");
    });
    // Let the opening checkpoint finish, then the shell command edits the
    // file (no reported diff, as `printf > file` reports none).
    cx.run_until_parked();
    fs.write(
        Path::new("/code/app/shelled.txt"),
        b"shelled by a command \n",
    )
    .await
    .expect("the shell edit");
    thread.update(cx, |thread, cx| {
        thread.finish_unprompted_work(cx);
        assert!(
            thread.entries.has_turn_files_end(2),
            "its card is pending under the unprompted turn's end"
        );
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            card_files(thread),
            [PathBuf::from("/code/app/shelled.txt")],
            "the finished unprompted card lists the shell-changed file"
        );
    });
}
