use std::collections::HashSet;

use super::*;
use crate::thread::{ComputedDiff, FileDiff};

fn tool(
    id: &str,
    kind: ToolKind,
    status: ToolCallStatus,
    paths: &[&str],
    diffs: &[(&str, usize)],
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
        title: id.to_string().into(),
        kind,
        status,
        paths: paths.iter().map(PathBuf::from).collect(),
        diffs,
        output: None,
        raw_output: None,
        raw_input: None,
        tool_name: None,
        failure: None,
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
