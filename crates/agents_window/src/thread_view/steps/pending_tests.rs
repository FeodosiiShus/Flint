use std::collections::HashSet;

use super::*;
use crate::thread::{ComputedDiff, FileDiff, ToolFailure};

fn tool(
    id: &str,
    kind: ToolKind,
    status: ToolCallStatus,
    paths: &[&str],
    diffs: &[(&str, usize)],
) -> ThreadEntry {
    tool_with(id, kind, status, paths, diffs, None, None, None)
}

fn tool_with(
    id: &str,
    kind: ToolKind,
    status: ToolCallStatus,
    paths: &[&str],
    diffs: &[(&str, usize)],
    failure: Option<ToolFailure>,
    raw_input: Option<serde_json::Value>,
    title: Option<&str>,
) -> ThreadEntry {
    let diffs = diffs
        .iter()
        .map(|(path, lines)| {
            ComputedDiff::new(FileDiff {
                path: PathBuf::from(path),
                old_text: None,
                new_text: (0..*lines).map(|line| format!("line {line}\n")).collect(),
            })
        })
        .collect::<Vec<_>>();
    ThreadEntry::Tool(ToolEntry {
        id: id.to_string().into(),
        title: title.unwrap_or(id).to_string().into(),
        kind,
        status,
        paths: paths.iter().map(PathBuf::from).collect(),
        diffs,
        output: None,
        raw_output: None,
        raw_input,
        tool_name: None,
        failure,
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: Default::default(),
    })
}

fn lines(entries: &[ThreadEntry], rows: Range<usize>) -> LineText {
    line_text(entries, rows, Path::new("/code/app"))
}

#[test]
fn an_edit_that_has_not_run_is_not_said_to_be_edited() {
    let waited = HashSet::from(["edit-1".into()]);
    let both = vec![
        tool(
            "edit-1",
            ToolKind::Edit,
            ToolCallStatus::Pending,
            &["/code/app/src/one.txt"],
            &[("/code/app/src/one.txt", 1)],
        ),
        tool(
            "edit-2",
            ToolKind::Edit,
            ToolCallStatus::Pending,
            &["/code/app/src/two.txt"],
            &[("/code/app/src/two.txt", 1)],
        ),
    ];
    assert_eq!(step_kind(&both[0], &waited), None);
    let second = lines(&both, 1..2);
    assert!(
        !second.text.starts_with("Edited"),
        "an edit that has not run is not said to be edited: {}",
        second.text
    );
    assert_eq!(second.counts, None);

    let commands = vec![
        tool(
            "cmd-1",
            ToolKind::Execute,
            ToolCallStatus::Pending,
            &[],
            &[],
        ),
        tool(
            "cmd-2",
            ToolKind::Execute,
            ToolCallStatus::Pending,
            &[],
            &[],
        ),
    ];
    let waited_commands = HashSet::from(["cmd-1".into()]);
    assert_eq!(step_kind(&commands[0], &waited_commands), None);
    let second_command = lines(&commands, 1..2);
    assert!(
        !second_command.text.starts_with("Ran"),
        "a command that has not run is not said to have run: {}",
        second_command.text
    );

    let mixed = vec![
        tool(
            "done",
            ToolKind::Edit,
            ToolCallStatus::Completed,
            &["/code/app/src/one.txt"],
            &[("/code/app/src/one.txt", 1)],
        ),
        tool(
            "waiting",
            ToolKind::Edit,
            ToolCallStatus::Pending,
            &["/code/app/src/two.txt"],
            &[("/code/app/src/two.txt", 1)],
        ),
    ];
    let mixed_line = lines(&mixed, 0..mixed.len());
    assert!(
        mixed_line.text.contains("one.txt"),
        "the finished edit is named: {}",
        mixed_line.text
    );
    assert!(
        !mixed_line.text.contains("two.txt"),
        "the pending edit is not counted as edited: {}",
        mixed_line.text
    );
    assert_eq!(mixed_line.counts, Some((1, 0)));

    let finished = vec![
        tool(
            "edit-1",
            ToolKind::Edit,
            ToolCallStatus::Completed,
            &["/code/app/src/one.txt"],
            &[("/code/app/src/one.txt", 1)],
        ),
        tool(
            "edit-2",
            ToolKind::Edit,
            ToolCallStatus::Completed,
            &["/code/app/src/two.txt"],
            &[("/code/app/src/two.txt", 1)],
        ),
    ];
    let finished_line = lines(&finished, 0..finished.len());
    assert_eq!(finished_line.text.as_ref(), "Edited 2 files");
    assert_eq!(finished_line.counts, Some((2, 0)));
}

#[test]
fn waiting_kinds_are_not_said_in_the_past_tense() {
    let edit_waiting = tool(
        "edit",
        ToolKind::Edit,
        ToolCallStatus::Pending,
        &["/code/app/a.rs"],
        &[("/code/app/a.rs", 2)],
    );
    let edit_line = lines(std::slice::from_ref(&edit_waiting), 0..1);
    assert_eq!(edit_line.text.as_ref(), "Waiting to edit a.rs");
    assert_eq!(edit_line.counts, None);

    let delete_waiting = tool(
        "delete",
        ToolKind::Delete,
        ToolCallStatus::Pending,
        &["/code/app/a.rs"],
        &[],
    );
    assert_eq!(
        lines(std::slice::from_ref(&delete_waiting), 0..1)
            .text
            .as_ref(),
        "Waiting to delete a.rs"
    );

    let move_waiting = tool(
        "move",
        ToolKind::Move,
        ToolCallStatus::InProgress,
        &["/code/app/a.rs"],
        &[],
    );
    assert_eq!(
        lines(std::slice::from_ref(&move_waiting), 0..1)
            .text
            .as_ref(),
        "Waiting to move a.rs"
    );

    let read_waiting = tool(
        "read",
        ToolKind::Read,
        ToolCallStatus::Pending,
        &["/code/app/a.rs"],
        &[],
    );
    assert_eq!(
        lines(std::slice::from_ref(&read_waiting), 0..1)
            .text
            .as_ref(),
        "Waiting to read 1 file"
    );

    let search_waiting = tool(
        "search",
        ToolKind::Search,
        ToolCallStatus::Pending,
        &[],
        &[],
    );
    assert_eq!(
        lines(std::slice::from_ref(&search_waiting), 0..1)
            .text
            .as_ref(),
        "Waiting to search for “search”"
    );

    let fetch_waiting = tool_with(
        "fetch",
        ToolKind::Fetch,
        ToolCallStatus::Pending,
        &[],
        &[],
        None,
        Some(serde_json::json!({"url": "https://example.com"})),
        None,
    );
    assert_eq!(
        lines(std::slice::from_ref(&fetch_waiting), 0..1)
            .text
            .as_ref(),
        "Waiting to open https://example.com"
    );

    let command_waiting = tool_with(
        "command",
        ToolKind::Execute,
        ToolCallStatus::Pending,
        &[],
        &[],
        None,
        Some(serde_json::json!({"command": "cargo check"})),
        None,
    );
    assert_eq!(
        lines(std::slice::from_ref(&command_waiting), 0..1)
            .text
            .as_ref(),
        "Waiting to run `cargo check`"
    );

    let other_waiting = tool_with(
        "other",
        ToolKind::Other,
        ToolCallStatus::Pending,
        &[],
        &[],
        None,
        None,
        Some("Web search"),
    );
    assert_eq!(
        lines(std::slice::from_ref(&other_waiting), 0..1)
            .text
            .as_ref(),
        "Waiting to use Web search"
    );

    let denied_other = tool_with(
        "denied",
        ToolKind::Other,
        ToolCallStatus::Failed,
        &[],
        &[],
        Some(ToolFailure::Denied),
        None,
        Some("Web search"),
    );
    assert_eq!(
        lines(std::slice::from_ref(&denied_other), 0..1)
            .text
            .as_ref(),
        "Requested 1 tool"
    );
}

#[test]
fn a_group_counts_only_the_steps_that_have_run() {
    let entries = vec![
        tool(
            "done-read",
            ToolKind::Read,
            ToolCallStatus::Completed,
            &["/code/app/a.rs"],
            &[],
        ),
        tool(
            "waiting-read",
            ToolKind::Read,
            ToolCallStatus::Pending,
            &["/code/app/b.rs"],
            &[],
        ),
        tool(
            "done-command",
            ToolKind::Execute,
            ToolCallStatus::Completed,
            &[],
            &[],
        ),
        tool(
            "waiting-command",
            ToolKind::Execute,
            ToolCallStatus::Pending,
            &[],
            &[],
        ),
        tool(
            "done-search",
            ToolKind::Search,
            ToolCallStatus::Completed,
            &[],
            &[],
        ),
        tool(
            "waiting-search",
            ToolKind::Search,
            ToolCallStatus::Pending,
            &[],
            &[],
        ),
    ];
    let line = lines(&entries, 0..entries.len());
    assert_eq!(
        line.text.as_ref(),
        "Read 1 file, waiting to read 1 file, ran 1 command, waiting to run 1 command, searched code, waiting to run a code search"
    );

    let waiting_reads = vec![
        tool(
            "r1",
            ToolKind::Read,
            ToolCallStatus::Pending,
            &["/code/app/a.rs"],
            &[],
        ),
        tool(
            "r2",
            ToolKind::Read,
            ToolCallStatus::Pending,
            &["/code/app/b.rs"],
            &[],
        ),
    ];
    assert_eq!(
        lines(&waiting_reads, 0..waiting_reads.len()).text.as_ref(),
        "Waiting to read 2 files"
    );

    let waiting_commands = vec![
        tool("c1", ToolKind::Execute, ToolCallStatus::Pending, &[], &[]),
        tool("c2", ToolKind::Execute, ToolCallStatus::Pending, &[], &[]),
    ];
    assert_eq!(
        lines(&waiting_commands, 0..waiting_commands.len())
            .text
            .as_ref(),
        "Waiting to run 2 commands"
    );
}

#[test]
fn an_edit_that_failed_is_not_said_to_be_edited() {
    let failed = vec![tool_with(
        "failed",
        ToolKind::Edit,
        ToolCallStatus::Failed,
        &["/code/app/src/сбой-🚀.txt"],
        &[("/code/app/src/сбой-🚀.txt", 3)],
        None,
        None,
        None,
    )];
    let line = lines(&failed, 0..failed.len());
    assert_eq!(
        line.text.as_ref(),
        "Requested edit of src/сбой-🚀.txt, 1 failed"
    );
    assert_eq!(line.counts, None);
    assert!(
        line.failed_range.is_some(),
        "the failure is still named: {}",
        line.text
    );

    let mixed = vec![
        tool(
            "done",
            ToolKind::Edit,
            ToolCallStatus::Completed,
            &["/code/app/src/файл-🚀.txt"],
            &[("/code/app/src/файл-🚀.txt", 1)],
        ),
        tool_with(
            "failed",
            ToolKind::Edit,
            ToolCallStatus::Failed,
            &["/code/app/src/сбой-🚀.txt"],
            &[("/code/app/src/сбой-🚀.txt", 3)],
            None,
            None,
            None,
        ),
    ];
    let line = lines(&mixed, 0..mixed.len());
    assert_eq!(line.text.as_ref(), "Edited src/файл-🚀.txt, 1 failed");
    assert_eq!(line.counts, Some((1, 0)));

    let denied_and_failed = vec![
        tool_with(
            "denied",
            ToolKind::Edit,
            ToolCallStatus::Failed,
            &["/code/app/src/файл-🚀.txt"],
            &[("/code/app/src/файл-🚀.txt", 1)],
            Some(crate::thread::ToolFailure::Denied),
            None,
            None,
        ),
        tool_with(
            "failed",
            ToolKind::Edit,
            ToolCallStatus::Failed,
            &["/code/app/src/сбой-🚀.txt"],
            &[("/code/app/src/сбой-🚀.txt", 3)],
            None,
            None,
            None,
        ),
    ];
    let line = lines(&denied_and_failed, 0..denied_and_failed.len());
    assert_eq!(
        line.text.as_ref(),
        "Requested edit of 2 files, 1 denied, 1 failed"
    );
    assert_eq!(line.counts, None);
}

#[test]
fn a_denied_edit_next_to_a_pending_one_still_waits_for_the_pending_one() {
    let entries = vec![
        tool_with(
            "denied",
            ToolKind::Edit,
            ToolCallStatus::Failed,
            &["/code/app/src/one.txt"],
            &[("/code/app/src/one.txt", 1)],
            Some(ToolFailure::Denied),
            None,
            None,
        ),
        tool(
            "waiting",
            ToolKind::Edit,
            ToolCallStatus::Pending,
            &["/code/app/src/two.txt"],
            &[("/code/app/src/two.txt", 1)],
        ),
    ];
    let line = lines(&entries, 0..entries.len());
    assert_eq!(line.text.as_ref(), "Waiting to edit src/two.txt, 1 denied");
    assert_eq!(line.counts, None);
    assert!(
        !line.text.contains("Changed 0 files"),
        "the pending edit is not lost behind the denied one: {}",
        line.text
    );
}

#[test]
fn a_command_running_in_the_background_is_not_said_to_wait() {
    // Claude Code can leave the command pending when its turn ends.
    for status in [ToolCallStatus::Pending, ToolCallStatus::InProgress] {
        let mut running = tool_with(
            "background",
            ToolKind::Execute,
            status,
            &[],
            &[],
            None,
            Some(serde_json::json!({"command": "cargo check"})),
            None,
        );
        if let ThreadEntry::Tool(tool) = &mut running {
            tool.background = true;
        }
        let single = lines(std::slice::from_ref(&running), 0..1);
        assert_eq!(single.text.as_ref(), "Ran `cargo check`");

        let done = tool(
            "done",
            ToolKind::Execute,
            ToolCallStatus::Completed,
            &[],
            &[],
        );
        let line = lines(&[running, done], 0..2);
        assert_eq!(line.text.as_ref(), "Ran 2 commands, 1 in the background");
    }
}
