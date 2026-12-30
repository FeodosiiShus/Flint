use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
    time::Duration,
};

use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
use gpui::SharedString;
use serde_json::Value;

use super::format::{KnownCounts, format_duration, relative_path, sum_of_counts};
use crate::thread::{NoticeKind, ThreadEntry, ToolEntry, ToolFailure, command_summary::first_line};

pub(crate) mod kiro_hooks;

#[cfg(test)]
mod wrapper_tests;

const BACKGROUND_JOB_PREFIX: &str = "Background job ";
const FAILED_SEPARATOR: &str = ", ";
const SHORTEST_SHOWN_DURATION: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StepKind {
    Edit,
    Quiet,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Run {
    pub(super) kind: StepKind,
    pub(super) rows: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LineText {
    pub(super) text: SharedString,
    pub(super) failed_range: Option<Range<usize>>,
    pub(super) counts: Option<(usize, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuietCategory {
    Execute,
    Read,
    Search,
    Fetch,
    Other,
}

impl LineText {
    pub(super) fn label_and_failed(&self) -> (&str, Option<(&str, Range<usize>)>) {
        let Some(failed_range) = &self.failed_range else {
            return (&self.text, None);
        };
        let (label, failed) = self
            .text
            .split_at(failed_range.start - FAILED_SEPARATOR.len());
        (label, Some((failed, FAILED_SEPARATOR.len()..failed.len())))
    }
}

pub(super) fn is_edit(tool: &ToolEntry) -> bool {
    !tool.diffs.is_empty()
        || matches!(
            tool.kind,
            ToolKind::Edit | ToolKind::Delete | ToolKind::Move
        )
}

pub(super) fn step_kind(
    entry: &ThreadEntry,
    waited_tools: &HashSet<SharedString>,
) -> Option<StepKind> {
    match entry {
        ThreadEntry::Tool(tool) => {
            if waited_tools.contains(&tool.id)
                || tool.kind == ToolKind::SwitchMode
                // What the agent hands over is never hidden in a fold.
                || tool.has_files()
                || !tool.reading(ToolEntry::subagents).is_empty()
            {
                return None;
            }
            if is_edit(tool) {
                Some(StepKind::Edit)
            } else {
                Some(StepKind::Quiet)
            }
        }
        ThreadEntry::Thought { .. } => Some(StepKind::Quiet),
        ThreadEntry::Notice { text, kind } => (kiro_hooks::is_hook_notice(text)
            || (*kind == NoticeKind::Info && text.starts_with(BACKGROUND_JOB_PREFIX)))
        .then_some(StepKind::Quiet),
        ThreadEntry::User { .. }
        | ThreadEntry::Assistant { .. }
        | ThreadEntry::TurnEnd(_)
        | ThreadEntry::Subagent(_) => None,
    }
}

pub(super) fn runs_of(entries: &[ThreadEntry], waited_tools: &HashSet<SharedString>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for (row, entry) in entries.iter().enumerate() {
        let Some(kind) = kiro_hooks::run_kind(entries, row, entry, waited_tools) else {
            continue;
        };
        match runs.last_mut() {
            Some(run) if run.kind == kind && run.rows.end == row => run.rows.end = row + 1,
            _ => runs.push(Run {
                kind,
                rows: row..row + 1,
            }),
        }
    }
    runs
}

pub(super) fn is_unfinished(entry: &ThreadEntry) -> bool {
    match entry {
        ThreadEntry::Tool(tool) => {
            matches!(
                tool.status,
                ToolCallStatus::Pending | ToolCallStatus::InProgress
            ) && !tool.background
        }
        ThreadEntry::Thought { duration: None, .. } => true,
        ThreadEntry::Thought { .. }
        | ThreadEntry::User { .. }
        | ThreadEntry::Assistant { .. }
        | ThreadEntry::Notice { .. }
        | ThreadEntry::TurnEnd(_)
        | ThreadEntry::Subagent(_) => false,
    }
}

pub(super) fn live_words(entry: &ThreadEntry) -> Option<SharedString> {
    match entry {
        ThreadEntry::Tool(tool) => {
            let label = super::format::tool_label(tool);
            Some(match label.strip_prefix("$ ") {
                Some(command) if tool.kind == ToolKind::Execute => {
                    format!("Running {command}").into()
                }
                _ => label,
            })
        }
        ThreadEntry::Thought { duration: None, .. } => Some("Thinking".into()),
        ThreadEntry::Thought { .. }
        | ThreadEntry::User { .. }
        | ThreadEntry::Assistant { .. }
        | ThreadEntry::Notice { .. }
        | ThreadEntry::TurnEnd(_)
        | ThreadEntry::Subagent(_) => None,
    }
}

pub(super) fn line_text(entries: &[ThreadEntry], rows: Range<usize>, directory: &Path) -> LineText {
    let hook_failures = kiro_hooks::failed_hook_suffix(entries, rows.clone(), FAILED_SEPARATOR);
    let has_edit = rows
        .clone()
        .any(|row| matches!(entries.get(row), Some(ThreadEntry::Tool(tool)) if is_edit(tool)));
    let failed = rows
        .clone()
        .filter_map(|row| entries.get(row))
        .filter(|entry| {
            matches!(
                entry,
                ThreadEntry::Tool(tool)
                    if tool.status == ToolCallStatus::Failed && tool.failure.is_none()
            )
        })
        .count()
        + kiro_hooks::failed_hook_count(entries, rows.clone(), !hook_failures.is_empty());
    // A line of one call says these beside itself.
    let notes = (rows.len() > 1).then(|| {
        let mut stopped = 0;
        let mut denied = 0;
        let mut background = 0;
        for entry in rows.clone().filter_map(|row| entries.get(row)) {
            if let ThreadEntry::Tool(tool) = entry {
                if tool.failure.is_some_and(ToolFailure::is_stopped) {
                    stopped += 1;
                } else if tool.failure == Some(ToolFailure::Denied) {
                    denied += 1;
                }
                background += usize::from(tool.background);
            }
        }
        [
            (stopped, "stopped"),
            (denied, "denied"),
            (background, "in the background"),
        ]
    });
    let (label, counts) = if has_edit {
        edit_text(entries, rows, directory)
    } else {
        (quiet_text(entries, rows), None)
    };
    let mut text = label;
    for (count, note) in notes.into_iter().flatten() {
        if count > 0 {
            text.push_str(&format!("{FAILED_SEPARATOR}{count} {note}"));
        }
    }
    text.push_str(&hook_failures);
    let failed_range = if failed > 0 {
        text.push_str(FAILED_SEPARATOR);
        let start = text.len();
        text.push_str(&failed.to_string());
        text.push_str(" failed");
        Some(start..text.len())
    } else {
        None
    };
    LineText {
        text: text.into(),
        failed_range,
        counts,
    }
}

fn edit_text(
    entries: &[ThreadEntry],
    rows: Range<usize>,
    directory: &Path,
) -> (String, Option<(usize, usize)>) {
    let mut tools = rows
        .filter_map(|row| match entries.get(row) {
            Some(ThreadEntry::Tool(tool)) => Some(tool),
            _ => None,
        })
        .collect::<Vec<_>>();
    // Calls the user denied changed nothing. They are named only when there is nothing else.
    let all_not_allowed = tools.iter().all(|tool| is_not_allowed(tool));
    if !all_not_allowed {
        tools.retain(|tool| !is_not_allowed(tool));
    }
    let mut files: Vec<PathBuf> = Vec::new();
    for tool in &tools {
        for path in tool
            .paths
            .iter()
            .chain(tool.diffs.iter().map(|diff| &diff.file.path))
        {
            let path = directory.join(path);
            if !files.contains(&path) {
                files.push(path);
            }
        }
    }
    let counts = (!all_not_allowed)
        .then(|| {
            sum_of_counts(
                tools
                    .iter()
                    .flat_map(|tool| tool.diffs.iter().map(KnownCounts::of)),
            )
        })
        .flatten();
    let all_delete = !tools.is_empty() && tools.iter().all(|tool| tool.kind == ToolKind::Delete);
    let all_move = !tools.is_empty() && tools.iter().all(|tool| tool.kind == ToolKind::Move);
    let all_edit = !tools.is_empty() && tools.iter().all(|tool| tool.kind == ToolKind::Edit);
    let verb = match (all_not_allowed, all_delete, all_move, all_edit) {
        (false, true, _, _) => "Deleted",
        (false, false, true, _) => "Moved",
        (false, false, false, true) => "Edited",
        (false, false, false, false) => "Changed",
        (true, true, _, _) => "Requested deletion of",
        (true, false, true, _) => "Requested move of",
        (true, false, false, true) => "Requested edit of",
        (true, false, false, false) => "Requested change of",
    };
    let text = match files.as_slice() {
        [path] => format!("{verb} {}", file_label(path, directory)),
        [] if tools.len() == 1 => format!("{verb} 1 file"),
        [] => format!("{verb} {} files", tools.len()),
        _ => format!("{verb} {} files", files.len()),
    };
    (text, counts)
}

fn is_not_allowed(tool: &ToolEntry) -> bool {
    tool.failure.is_some_and(ToolFailure::is_not_allowed)
}

fn file_label(path: &Path, directory: &Path) -> String {
    if path.starts_with(directory) {
        let relative = relative_path(path, directory);
        if !relative.is_empty() {
            return relative;
        }
    }
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| relative_path(path, directory))
}

fn quiet_text(entries: &[ThreadEntry], rows: Range<usize>) -> String {
    if let Some(text) = single_quiet_tool_text(entries, rows.clone()) {
        return text;
    }
    let mut categories: Vec<((QuietCategory, bool), usize)> = Vec::new();
    let mut read_paths: HashSet<PathBuf> = HashSet::new();
    let mut pathless_reads = 0usize;
    let mut duration = Duration::ZERO;
    let mut thoughts = 0usize;
    let mut reports = 0usize;
    let mut hooks = 0usize;
    for entry in rows.filter_map(|row| entries.get(row)) {
        match entry {
            ThreadEntry::Tool(tool) => {
                let category = match tool.kind {
                    ToolKind::Execute => QuietCategory::Execute,
                    ToolKind::Read => QuietCategory::Read,
                    ToolKind::Search => QuietCategory::Search,
                    ToolKind::Fetch => QuietCategory::Fetch,
                    _ => QuietCategory::Other,
                };
                let denied = is_not_allowed(tool);
                note(&mut categories, (category, denied));
                if category == QuietCategory::Read && !denied {
                    let mut has_path = false;
                    for path in tool
                        .paths
                        .iter()
                        .chain(tool.diffs.iter().map(|diff| &diff.file.path))
                    {
                        has_path = true;
                        read_paths.insert(path.clone());
                    }
                    if !has_path {
                        pathless_reads += 1;
                    }
                }
            }
            ThreadEntry::Thought {
                duration: Some(took),
                ..
            } => {
                thoughts += 1;
                duration += *took;
            }
            ThreadEntry::Thought { duration: None, .. } => thoughts += 1,
            ThreadEntry::Notice { text, .. } if kiro_hooks::is_hook_notice(text) => hooks += 1,
            ThreadEntry::Notice { .. } => reports += 1,
            ThreadEntry::User { .. }
            | ThreadEntry::Assistant { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => {}
        }
    }
    let parts = categories
        .into_iter()
        .map(|((category, denied), count)| {
            let files = read_paths.len() + pathless_reads;
            category_words(category, denied, count, files)
        })
        .collect::<Vec<_>>();
    if parts.is_empty() {
        if thoughts > 0 {
            if duration < SHORTEST_SHOWN_DURATION {
                "Thought".to_string()
            } else {
                format!("Thought for {}", format_duration(duration))
            }
        } else if reports > 1 {
            format!("{reports} background jobs finished")
        } else if reports == 1 {
            "Background job finished".to_string()
        } else if hooks > 0 {
            format!("Ran {hooks} {}", if hooks == 1 { "hook" } else { "hooks" })
        } else {
            "Thought".to_string()
        }
    } else {
        capitalize_first(&parts.join(", "))
    }
}

fn category_words(category: QuietCategory, denied: bool, count: usize, files: usize) -> String {
    let number = if category == QuietCategory::Read && !denied {
        files
    } else {
        count
    };
    let (verb, one, many) = match category {
        QuietCategory::Execute => ("ran", "command", "commands"),
        QuietCategory::Read => ("read", "file", "files"),
        QuietCategory::Search if !denied => return "searched code".to_string(),
        QuietCategory::Search => return "requested a code search".to_string(),
        QuietCategory::Fetch => ("opened", "page", "pages"),
        QuietCategory::Other => ("used", "tool", "tools"),
    };
    let verb = match (denied, category) {
        (false, _) => verb,
        (true, QuietCategory::Read) => "requested to read",
        (true, _) => "requested",
    };
    let noun = if number == 1 { one } else { many };
    format!("{verb} {number} {noun}")
}

fn single_quiet_tool_text(entries: &[ThreadEntry], rows: Range<usize>) -> Option<String> {
    let mut tool = None;
    for row in rows {
        match entries.get(row)? {
            ThreadEntry::Tool(found) => {
                if tool.is_some() {
                    return None;
                }
                tool = Some(found);
            }
            ThreadEntry::Notice { .. } | ThreadEntry::Thought { .. } => {}
            ThreadEntry::User { .. }
            | ThreadEntry::Assistant { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => return None,
        }
    }
    single_tool_text(tool?)
}

fn single_tool_text(tool: &ToolEntry) -> Option<String> {
    let denied = is_not_allowed(tool);
    if denied && tool.kind != ToolKind::Execute {
        return None;
    }
    match tool.kind {
        ToolKind::Execute => {
            let command = raw_command_text(tool).or_else(|| title_text(tool))?;
            let verb = if denied { "Requested" } else { "Ran" };
            Some(format!("{verb} `{command}`"))
        }
        ToolKind::Search => {
            let words = raw_text(tool, &["pattern", "query"]).or_else(|| title_text(tool))?;
            Some(format!("Searched for “{words}”"))
        }
        ToolKind::Fetch => {
            let address = raw_text(tool, &["url"]).or_else(|| title_text(tool))?;
            Some(format!("Opened {address}"))
        }
        ToolKind::Read => None,
        _ => {
            let name = tool
                .tool_name
                .as_deref()
                .map(first_line)
                .filter(|name| !name.is_empty())
                .map(str::to_string)
                .or_else(|| title_text(tool))?;
            Some(format!("Used {name}"))
        }
    }
}

fn raw_command_text(tool: &ToolEntry) -> Option<String> {
    let command = tool.raw_input.as_ref()?.get("command")?;
    let text = match command {
        Value::String(text) => text.as_str(),
        Value::Array(words) => match words.as_slice() {
            [.., flag, script] if matches!(flag.as_str(), Some("-lc" | "-c")) => script.as_str()?,
            _ => return None,
        },
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => return None,
    };
    let line = first_line(text);
    (!line.is_empty()).then(|| line.to_string())
}

fn raw_text(tool: &ToolEntry, keys: &[&str]) -> Option<String> {
    let input = tool.raw_input.as_ref()?;
    keys.iter().find_map(|key| {
        let text = first_line(input.get(*key)?.as_str()?);
        (!text.is_empty()).then(|| text.to_string())
    })
}

fn title_text(tool: &ToolEntry) -> Option<String> {
    let title = first_line(&tool.title);
    (!title.is_empty()).then(|| title.to_string())
}

fn note(categories: &mut Vec<((QuietCategory, bool), usize)>, category: (QuietCategory, bool)) {
    match categories.iter_mut().find(|(known, _)| *known == category) {
        Some((_, count)) => *count += 1,
        None => categories.push((category, 1)),
    }
}

fn capitalize_first(text: &str) -> String {
    let mut characters = text.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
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
    fn the_live_step_is_the_last_unfinished_tool_or_thought() {
        let pending = tool(
            "pending",
            ToolKind::Execute,
            ToolCallStatus::Pending,
            &[],
            &[],
            None,
        );
        assert!(is_unfinished(&pending));
        assert_eq!(live_words(&pending).as_deref(), Some("pending"));
        let command = tool(
            "$ cargo check",
            ToolKind::Execute,
            ToolCallStatus::InProgress,
            &[],
            &[],
            None,
        );
        assert_eq!(live_words(&command).as_deref(), Some("Running cargo check"));
        let mut background = pending;
        if let ThreadEntry::Tool(tool) = &mut background {
            tool.background = true;
        }
        assert!(!is_unfinished(&background));
        let running = ThreadEntry::Thought {
            text: "wait".into(),
            started: std::time::Instant::now(),
            duration: None,
        };
        assert!(is_unfinished(&running));
        assert_eq!(live_words(&running).as_deref(), Some("Thinking"));
        assert!(!is_unfinished(&thought(1)));
    }
}
