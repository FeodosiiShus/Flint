use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
    time::Duration,
};

use super::format::{KnownCounts, format_duration, relative_path, sum_of_counts};
use crate::thread::{
    NoticeKind, ThreadEntry, ThreadStatus, ToolEntry, ToolFailure,
    command_summary::{first_line, named_command, named_title},
};
use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
use gpui::SharedString;

pub(crate) mod kiro_hooks;

#[cfg(test)]
mod pending_tests;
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

/// Says which steps run now, or `None` if nothing runs in this state.
///
/// Claude Code calls a step pending until it has run for a while or ends. Only while a question
/// waits for an answer does a pending step wait too.
pub(super) fn running_steps(status: &ThreadStatus) -> Option<fn(&ThreadEntry) -> bool> {
    match status {
        ThreadStatus::Working { .. } => Some(is_unfinished),
        ThreadStatus::NeedsApproval => Some(is_reported_as_running),
        ThreadStatus::Starting
        | ThreadStatus::Idle
        | ThreadStatus::Failed(_)
        | ThreadStatus::Closed(_) => None,
    }
}

fn is_unfinished(entry: &ThreadEntry) -> bool {
    match entry {
        ThreadEntry::Tool(tool) => has_not_finished(tool),
        ThreadEntry::Thought { duration: None, .. } => true,
        ThreadEntry::Thought { .. }
        | ThreadEntry::User { .. }
        | ThreadEntry::Assistant { .. }
        | ThreadEntry::Notice { .. }
        | ThreadEntry::TurnEnd(_)
        | ThreadEntry::Subagent(_) => false,
    }
}

fn is_reported_as_running(entry: &ThreadEntry) -> bool {
    let is_pending =
        matches!(entry, ThreadEntry::Tool(tool) if tool.status == ToolCallStatus::Pending);
    !is_pending && is_unfinished(entry)
}

// A step in the background has started and is told like a finished one.
fn has_not_finished(tool: &ToolEntry) -> bool {
    matches!(
        tool.status,
        ToolCallStatus::Pending | ToolCallStatus::InProgress
    ) && !tool.background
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
    // Calls the user denied, and edits that failed, changed nothing. Name only the calls
    // that ran; if none ran, the ones still waiting; if none waits either, all of them —
    // a run of only denied and failed calls still has to name its files.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Named {
        Finished,
        Waiting,
        Requested,
    }
    let named = if tools
        .iter()
        .any(|tool| !is_not_allowed(tool) && !has_failed(tool) && !has_not_finished(tool))
    {
        tools.retain(|tool| !is_not_allowed(tool) && !has_failed(tool) && !has_not_finished(tool));
        Named::Finished
    } else if tools.iter().any(|tool| has_not_finished(tool)) {
        tools.retain(|tool| has_not_finished(tool));
        Named::Waiting
    } else {
        Named::Requested
    };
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
    let counts = (named == Named::Finished).then(|| {
        sum_of_counts(
            tools
                .iter()
                .flat_map(|tool| tool.diffs.iter().map(KnownCounts::of)),
        )
    });
    let counts = counts.flatten();
    let all_delete = !tools.is_empty() && tools.iter().all(|tool| tool.kind == ToolKind::Delete);
    let all_move = !tools.is_empty() && tools.iter().all(|tool| tool.kind == ToolKind::Move);
    let all_edit = !tools.is_empty() && tools.iter().all(|tool| tool.kind == ToolKind::Edit);
    let verb = match (named, all_delete, all_move, all_edit) {
        (Named::Waiting, true, _, _) => "Waiting to delete",
        (Named::Waiting, false, true, _) => "Waiting to move",
        (Named::Waiting, false, false, true) => "Waiting to edit",
        (Named::Waiting, false, false, false) => "Waiting to change",
        (Named::Finished, true, _, _) => "Deleted",
        (Named::Finished, false, true, _) => "Moved",
        (Named::Finished, false, false, true) => "Edited",
        (Named::Finished, false, false, false) => "Changed",
        (Named::Requested, true, _, _) => "Requested deletion of",
        (Named::Requested, false, true, _) => "Requested move of",
        (Named::Requested, false, false, true) => "Requested edit of",
        (Named::Requested, false, false, false) => "Requested change of",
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

// An edit that failed changed nothing, like one the user denied.
fn has_failed(tool: &ToolEntry) -> bool {
    tool.status == ToolCallStatus::Failed && tool.failure.is_none()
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
    let mut categories: Vec<((QuietCategory, ToolWords), usize)> = Vec::new();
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
                let state = tool_words(tool);
                note(&mut categories, (category, state));
                if category == QuietCategory::Read && state == ToolWords::Finished {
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
        .map(|((category, state), count)| {
            let files = read_paths.len() + pathless_reads;
            category_words(category, state, count, files)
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

fn category_words(category: QuietCategory, state: ToolWords, count: usize, files: usize) -> String {
    let number = if category == QuietCategory::Read && state == ToolWords::Finished {
        files
    } else {
        count
    };
    let (done, waiting, one, many) = match category {
        QuietCategory::Execute => ("ran", "waiting to run", "command", "commands"),
        QuietCategory::Read => ("read", "waiting to read", "file", "files"),
        // A search has no count.
        QuietCategory::Search => {
            return match state {
                ToolWords::Finished => "searched code".into(),
                ToolWords::Waiting => "waiting to run a code search".into(),
                ToolWords::Denied => "requested a code search".into(),
            };
        }
        QuietCategory::Fetch => ("opened", "waiting to open", "page", "pages"),
        QuietCategory::Other => ("used", "waiting to use", "tool", "tools"),
    };
    let verb = match state {
        ToolWords::Finished => done,
        ToolWords::Waiting => waiting,
        ToolWords::Denied if category == QuietCategory::Read => "requested to read",
        ToolWords::Denied => "requested",
    };
    let noun = if number == 1 { one } else { many };
    format!("{verb} {number} {noun}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolWords {
    Finished,
    Waiting,
    Denied,
}

fn tool_words(tool: &ToolEntry) -> ToolWords {
    if is_not_allowed(tool) {
        ToolWords::Denied
    } else if has_not_finished(tool) {
        ToolWords::Waiting
    } else {
        ToolWords::Finished
    }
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
    let state = tool_words(tool);
    if state == ToolWords::Denied && tool.kind != ToolKind::Execute {
        return None;
    }
    match tool.kind {
        ToolKind::Execute => {
            let command = raw_command_text(tool).or_else(|| title_text(tool))?;
            let verb = match state {
                ToolWords::Finished => "Ran",
                ToolWords::Waiting => "Waiting to run",
                ToolWords::Denied => "Requested",
            };
            Some(format!("{verb} `{command}`"))
        }
        ToolKind::Search => {
            let words = raw_text(tool, &["pattern", "query"]).or_else(|| title_text(tool))?;
            let verb = match state {
                ToolWords::Finished => "Searched for",
                ToolWords::Waiting => "Waiting to search for",
                ToolWords::Denied => "Requested a search for",
            };
            Some(format!("{verb} “{words}”"))
        }
        ToolKind::Fetch => {
            let address = raw_text(tool, &["url"]).or_else(|| title_text(tool))?;
            let verb = match state {
                ToolWords::Finished => "Opened",
                ToolWords::Waiting => "Waiting to open",
                ToolWords::Denied => "Requested",
            };
            Some(format!("{verb} {address}"))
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
            let verb = match state {
                ToolWords::Finished => "Used",
                ToolWords::Waiting => "Waiting to use",
                ToolWords::Denied => "Requested",
            };
            Some(format!("{verb} {name}"))
        }
    }
}

fn raw_command_text(tool: &ToolEntry) -> Option<String> {
    let text = named_command(tool.raw_input.as_ref()?.get("command")?)?;
    let line = first_line(&text);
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
    let named = (tool.kind == ToolKind::Execute).then(|| named_title(&tool.title));
    let line = first_line(named.as_deref().unwrap_or(&tool.title));
    (!line.is_empty()).then(|| line.to_string())
}

fn note(
    categories: &mut Vec<((QuietCategory, ToolWords), usize)>,
    category: (QuietCategory, ToolWords),
) {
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
mod tests;
