use agent_client_protocol_schema::v1::ToolCallStatus;

use super::*;
use crate::thread::{ComputedDiff, FileDiff};

fn tool(
    id: &str,
    kind: ToolKind,
    status: ToolCallStatus,
    paths: &[&str],
    diffs: &[(&str, usize)],
    failure: Option<ToolFailure>,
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
        failure,
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: Default::default(),
    })
}

fn command(id: &str) -> ThreadEntry {
    tool(
        id,
        ToolKind::Execute,
        ToolCallStatus::Completed,
        &[],
        &[],
        None,
    )
}

fn read(id: &str, path: Option<&str>) -> ThreadEntry {
    let paths = path.into_iter().collect::<Vec<_>>();
    tool(
        id,
        ToolKind::Read,
        ToolCallStatus::Completed,
        &paths,
        &[],
        None,
    )
}

fn thought(seconds: u64) -> ThreadEntry {
    ThreadEntry::Thought {
        text: "thinking".into(),
        started: std::time::Instant::now(),
        duration: Some(Duration::from_secs(seconds)),
    }
}

fn background_notice() -> ThreadEntry {
    ThreadEntry::Notice {
        text: "Background job x finished".into(),
        kind: NoticeKind::Info,
    }
}

fn lines(entries: &[ThreadEntry], rows: Range<usize>) -> LineText {
    line_text(entries, rows, Path::new("/code/app"))
}

#[test]
fn runs_split_at_non_steps_and_between_kinds() {
    let waited = HashSet::from(["waited".into()]);
    let entries = vec![
        command("one"),
        read("two", Some("/code/app/a.rs")),
        tool(
            "waited",
            ToolKind::Execute,
            ToolCallStatus::Pending,
            &[],
            &[],
            None,
        ),
        tool(
            "edit",
            ToolKind::Edit,
            ToolCallStatus::Completed,
            &["/code/app/a.rs"],
            &[("/code/app/a.rs", 1)],
            None,
        ),
        background_notice(),
        thread_entry_thought(),
        ThreadEntry::Notice {
            text: "Problem".into(),
            kind: NoticeKind::Error,
        },
        command("three"),
        ThreadEntry::User { text: "hi".into() },
        command("four"),
        tool(
            "switch",
            ToolKind::SwitchMode,
            ToolCallStatus::Completed,
            &[],
            &[],
            None,
        ),
    ];
    let runs = runs_of(&entries, &waited);
    assert_eq!(
        runs,
        [
            Run {
                kind: StepKind::Quiet,
                rows: 0..2
            },
            Run {
                kind: StepKind::Edit,
                rows: 3..4
            },
            Run {
                kind: StepKind::Quiet,
                rows: 4..6
            },
            Run {
                kind: StepKind::Quiet,
                rows: 7..8
            },
            Run {
                kind: StepKind::Quiet,
                rows: 9..10
            }
        ]
    );
    assert_eq!(step_kind(&entries[2], &waited), None);
    assert_eq!(step_kind(&entries[10], &waited), None);
}

fn thread_entry_thought() -> ThreadEntry {
    ThreadEntry::Thought {
        text: "thinking".into(),
        started: std::time::Instant::now(),
        duration: None,
    }
}

#[test]
fn quiet_words_follow_first_appearance_and_count_each_kind() {
    let entries = vec![
        read("r1", Some("/code/app/a.rs")),
        command("c1"),
        tool(
            "s",
            ToolKind::Search,
            ToolCallStatus::Completed,
            &[],
            &[],
            None,
        ),
        tool(
            "f",
            ToolKind::Fetch,
            ToolCallStatus::Completed,
            &[],
            &[],
            None,
        ),
        read("r2", Some("/code/app/b.rs")),
        command("c2"),
        tool(
            "o",
            ToolKind::Other,
            ToolCallStatus::Completed,
            &[],
            &[],
            None,
        ),
        command("c3"),
        tool(
            "f2",
            ToolKind::Fetch,
            ToolCallStatus::Completed,
            &[],
            &[],
            None,
        ),
        read("r3", Some("/code/app/c.rs")),
        read("r4", Some("/code/app/d.rs")),
        tool(
            "o2",
            ToolKind::Other,
            ToolCallStatus::Completed,
            &[],
            &[],
            None,
        ),
        tool(
            "o3",
            ToolKind::Other,
            ToolCallStatus::Completed,
            &[],
            &[],
            None,
        ),
    ];
    let line = lines(&entries, 0..entries.len());
    assert_eq!(
        line.text.as_ref(),
        "Read 4 files, ran 3 commands, searched code, opened 2 pages, used 3 tools"
    );
    assert_eq!(line.failed_range, None);
    assert_eq!(line.counts, None);
}

#[test]
fn quiet_words_use_singular_and_count_distinct_read_paths() {
    let entries = vec![
        command("c"),
        tool(
            "s",
            ToolKind::Search,
            ToolCallStatus::Completed,
            &[],
            &[],
            None,
        ),
        tool(
            "f",
            ToolKind::Fetch,
            ToolCallStatus::Completed,
            &[],
            &[],
            None,
        ),
        tool(
            "o",
            ToolKind::Other,
            ToolCallStatus::Completed,
            &[],
            &[],
            None,
        ),
        read("r1", Some("/code/app/a.rs")),
        read("r2", Some("/code/app/a.rs")),
    ];
    let line = lines(&entries, 0..entries.len());
    assert_eq!(
        line.text.as_ref(),
        "Ran 1 command, searched code, opened 1 page, used 1 tool, read 1 file"
    );
}

#[test]
fn read_calls_without_a_path_count_separately() {
    let entries = vec![
        read("r1", None),
        read("r2", None),
        read("r3", Some("/code/app/a.rs")),
    ];
    assert_eq!(
        lines(&entries, 0..entries.len()).text.as_ref(),
        "Read 3 files"
    );
}

#[test]
fn thoughts_and_background_reports_are_counted_only_when_alone() {
    let mixed = vec![background_notice(), thought(7), read("r", None), thought(5)];
    assert_eq!(lines(&mixed, 0..mixed.len()).text.as_ref(), "Read 1 file");
    let thoughts = vec![thought(7), background_notice(), thought(5)];
    assert_eq!(
        lines(&thoughts, 0..thoughts.len()).text.as_ref(),
        "Thought for 12s"
    );
    let short = vec![ThreadEntry::Thought {
        text: "tf".into(),
        started: std::time::Instant::now(),
        duration: Some(Duration::from_millis(500)),
    }];
    assert_eq!(lines(&short, 0..short.len()).text.as_ref(), "Thought");
    let notice = vec![background_notice()];
    assert_eq!(
        lines(&notice, 0..notice.len()).text.as_ref(),
        "Background job finished"
    );
    let notices = vec![
        background_notice(),
        ThreadEntry::Notice {
            text: "Background job y finished".into(),
            kind: NoticeKind::Info,
        },
        ThreadEntry::Notice {
            text: "Background job z finished".into(),
            kind: NoticeKind::Info,
        },
    ];
    assert_eq!(
        lines(&notices, 0..notices.len()).text.as_ref(),
        "3 background jobs finished"
    );
}

#[test]
fn failed_steps_are_added_after_the_words() {
    let entries = vec![
        command("one"),
        tool(
            "failed",
            ToolKind::Execute,
            ToolCallStatus::Failed,
            &[],
            &[],
            None,
        ),
        tool(
            "stopped",
            ToolKind::Execute,
            ToolCallStatus::Failed,
            &[],
            &[],
            Some(ToolFailure::Cancelled),
        ),
    ];
    let line = lines(&entries, 0..entries.len());
    assert_eq!(line.text.as_ref(), "Ran 3 commands, 1 stopped, 1 failed");
    let failed = line.failed_range.expect("the failed count");
    assert_eq!(&line.text[failed], "1 failed");
}

#[test]
fn edit_words_name_one_file_or_count_the_rest() {
    let one = vec![tool(
        "edit",
        ToolKind::Edit,
        ToolCallStatus::Completed,
        &["/code/app/Cargo.toml"],
        &[("/code/app/Cargo.toml", 3)],
        None,
    )];
    let line = lines(&one, 0..one.len());
    assert_eq!(line.text.as_ref(), "Edited Cargo.toml");
    assert_eq!(line.counts, Some((3, 0)));

    let many = vec![
        tool(
            "edit-1",
            ToolKind::Edit,
            ToolCallStatus::Completed,
            &[],
            &[("/code/app/a.rs", 2), ("/code/app/b.rs", 1)],
            None,
        ),
        tool(
            "edit-2",
            ToolKind::Edit,
            ToolCallStatus::Completed,
            &[],
            &[("/code/app/b.rs", 4), ("/code/app/c.rs", 1)],
            None,
        ),
    ];
    let line = lines(&many, 0..many.len());
    assert_eq!(line.text.as_ref(), "Edited 3 files");
    assert_eq!(line.counts, Some((8, 0)));
}

#[test]
fn one_file_named_by_a_relative_and_an_absolute_path_is_one_file() {
    let entries = vec![tool(
        "edit",
        ToolKind::Edit,
        ToolCallStatus::Completed,
        &["src/sum.rs"],
        &[("/code/app/src/sum.rs", 1)],
        None,
    )];
    assert_eq!(lines(&entries, 0..1).text.as_ref(), "Edited src/sum.rs");
    let unnamed = vec![tool(
        "edit",
        ToolKind::Edit,
        ToolCallStatus::Completed,
        &[],
        &[],
        None,
    )];
    assert_eq!(lines(&unnamed, 0..1).text.as_ref(), "Edited 1 file");
}

#[test]
fn edit_verbs_follow_the_kinds_of_all_steps() {
    let deleted = vec![tool(
        "delete",
        ToolKind::Delete,
        ToolCallStatus::Completed,
        &["/code/app/Cargo.toml"],
        &[],
        None,
    )];
    assert_eq!(
        lines(&deleted, 0..deleted.len()).text.as_ref(),
        "Deleted Cargo.toml"
    );
    let moved = vec![
        tool(
            "move-1",
            ToolKind::Move,
            ToolCallStatus::Completed,
            &["/code/app/a.rs"],
            &[],
            None,
        ),
        tool(
            "move-2",
            ToolKind::Move,
            ToolCallStatus::Completed,
            &["/code/app/b.rs"],
            &[],
            None,
        ),
    ];
    assert_eq!(lines(&moved, 0..moved.len()).text.as_ref(), "Moved 2 files");
    let mixed = vec![
        tool(
            "edit",
            ToolKind::Edit,
            ToolCallStatus::Completed,
            &["/code/app/a.rs"],
            &[("/code/app/a.rs", 1)],
            None,
        ),
        tool(
            "delete",
            ToolKind::Delete,
            ToolCallStatus::Completed,
            &["/code/app/b.rs"],
            &[],
            None,
        ),
    ];
    assert_eq!(
        lines(&mixed, 0..mixed.len()).text.as_ref(),
        "Changed 2 files"
    );
}

#[test]
fn a_step_runs_until_it_ends_and_waits_behind_a_question_unless_the_agent_says_it_runs() {
    let working = ThreadStatus::Working {
        since: std::time::Instant::now(),
    };
    let step = |status, background| {
        let mut step = tool("$ cargo check", ToolKind::Execute, status, &[], &[], None);
        if let ThreadEntry::Tool(tool) = &mut step {
            tool.background = background;
        }
        step
    };
    let thinking = ThreadEntry::Thought {
        text: "wait".into(),
        started: std::time::Instant::now(),
        duration: None,
    };
    // Whether the step runs while the agent works, and while a question waits.
    for (name, entry, while_working, while_asking) in [
        ("pending", step(ToolCallStatus::Pending, false), true, false),
        (
            "running",
            step(ToolCallStatus::InProgress, false),
            true,
            true,
        ),
        (
            "in the background",
            step(ToolCallStatus::InProgress, true),
            false,
            false,
        ),
        (
            "completed",
            step(ToolCallStatus::Completed, false),
            false,
            false,
        ),
        ("thinking", thinking, true, true),
        ("thought", thought(1), false, false),
    ] {
        let runs = |status: &ThreadStatus| {
            running_steps(status).is_some_and(|is_running| is_running(&entry))
        };
        assert_eq!(runs(&working), while_working, "{name}");
        assert_eq!(runs(&ThreadStatus::NeedsApproval), while_asking, "{name}");
        assert!(!runs(&ThreadStatus::Idle), "{name}");
    }
}

#[test]
fn the_live_words_name_the_command_or_the_tool() {
    let command = |title| {
        tool(
            title,
            ToolKind::Execute,
            ToolCallStatus::InProgress,
            &[],
            &[],
            None,
        )
    };
    assert_eq!(
        live_words(&command("$ cargo check")).as_deref(),
        Some("Running cargo check")
    );
    assert_eq!(live_words(&command("checks")).as_deref(), Some("checks"));
    let thinking = ThreadEntry::Thought {
        text: "wait".into(),
        started: std::time::Instant::now(),
        duration: None,
    };
    assert_eq!(live_words(&thinking).as_deref(), Some("Thinking"));
}
