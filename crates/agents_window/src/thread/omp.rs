//! What omp's terminal shows that its ACP server leaves to the client: how
//! its own tools read (a command's output, a file's numbered lines, search
//! hits, the todo list, the answers to `ask`), its builtin commands, its
//! model roles and agents, and the session moves only its terminal offers.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2490 lines")
)]

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use agent_client_protocol_schema::v1::{self as schema};
use anyhow::{Context as _, Result, anyhow};
use futures::future::BoxFuture;
use gpui::{BackgroundExecutor, Context, SharedString, Task};
use serde_json::{Map, Value, json};
use util::ResultExt as _;

use super::{
    AgentThread, FileDiff, OptionCategory, SubagentStatus, ThreadEntry, ThreadOption, ThreadStatus,
    ToolCallStatus, ToolEntry,
    activity::{Loading, LoadingEnd},
    command_summary::{command_label, cut_to, first_line, name_list},
    sessions::{AgentFeatures, SignIn, shell_quote},
};
use crate::{acp::AgentCommand, harness::Harness};

pub(crate) mod catalog;
pub(crate) mod change_log;
pub(crate) mod session_file;
mod settled_subagents;
pub(crate) mod subagent_transcript;

const APPROVAL_MODE_FLAG: &str = "--approval-mode=";
const ASKING_APPROVAL_MODE: &str = "--approval-mode=write";
pub(crate) const YOLO_APPROVAL_MODE: &str = "--approval-mode=yolo";

fn asks_before_commands(command: &AgentCommand) -> Option<bool> {
    command
        .arguments
        .iter()
        .find(|argument| argument.starts_with(APPROVAL_MODE_FLAG))
        .map(|argument| argument == ASKING_APPROVAL_MODE)
}

pub(super) fn starts_in_yolo(command: &AgentCommand) -> bool {
    asks_before_commands(command) != Some(true)
}

pub(crate) fn set_approval_mode(command: &mut AgentCommand, approves_all_tools: bool) {
    let mode = if approves_all_tools {
        YOLO_APPROVAL_MODE
    } else {
        ASKING_APPROVAL_MODE
    };
    for argument in &mut command.arguments {
        if argument.starts_with(APPROVAL_MODE_FLAG) {
            *argument = mode.to_string();
        }
    }
}

impl AgentThread {
    fn runs_in_other_approval_mode(&self) -> bool {
        self.harness == Harness::Omp
            && self.connection.is_some()
            && !self.omp.in_terminal
            && asks_before_commands(&self.agent_command) == Some(self.approves_all_tools)
    }

    pub(crate) fn should_restart_for_approvals(&self) -> bool {
        self.runs_in_other_approval_mode()
            && self.status == ThreadStatus::Idle
            && self.loading.is_none()
            && !self.has_unfinished_subagents()
    }

    pub(super) fn note_later_approval_mode(&mut self) {
        if self.runs_in_other_approval_mode()
            && !self.approves_all_tools
            && !self.should_restart_for_approvals()
        {
            self.push_notice("omp asks before commands once this work is done.", false);
        }
    }
}

/// How one of omp's tools reads, as its terminal shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct OmpTool {
    pub label: SharedString,
    /// A short note after the label, such as `2 matches in 1 file`.
    pub summary: Option<SharedString>,
    pub body: OmpToolBody,
}

/// The line of one of omp's tool calls, without its body.
#[derive(Debug, Clone, PartialEq)]
pub struct OmpToolHeader {
    pub label: SharedString,
    pub summary: Option<SharedString>,
    pub has_body: bool,
}

struct OmpToolParts {
    label: SharedString,
    summary: Option<SharedString>,
    has_body: bool,
    body: OmpToolBody,
}

impl OmpToolParts {
    fn into_header(self) -> OmpToolHeader {
        OmpToolHeader {
            label: self.label,
            summary: self.summary,
            has_body: self.has_body,
        }
    }

    fn into_view(self) -> OmpTool {
        OmpTool {
            label: self.label,
            summary: self.summary,
            body: self.body,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum OmpToolBody {
    /// The diffs and output every tool shows.
    Default,
    Command {
        command: SharedString,
        output: Option<SharedString>,
    },
    /// Lines of a file, with their numbers when omp gives them.
    Lines(Vec<NumberedLine>),
    Files(Vec<SharedString>),
    Todo(Vec<TodoPhase>),
    Answers(Vec<Answer>),
    Sources(Vec<Source>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct NumberedLine {
    pub number: Option<u64>,
    pub text: SharedString,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TodoPhase {
    pub name: SharedString,
    pub tasks: Vec<TodoTask>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TodoTask {
    pub content: SharedString,
    pub status: TodoStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TodoStatus {
    Pending,
    InProgress,
    Completed,
    Abandoned,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub question: SharedString,
    pub answer: SharedString,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub title: SharedString,
    pub url: SharedString,
}

pub(super) fn written_file(tool: &ToolEntry) -> Option<FileDiff> {
    if tool.tool_name.as_deref() != Some("write") {
        return None;
    }
    let input = tool.raw_input.as_ref();
    let is_project_file = !string_at(input, "path")?.contains("://");
    let details = tool.raw_output.as_ref()?.get("details");
    let path = string_at(details, "resolvedPath").filter(|_| is_project_file)?;
    let old_text = match details?.get("flintBefore")? {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => return None,
    };
    Some(FileDiff {
        path: PathBuf::from(path),
        old_text,
        new_text: string_at(input, "content")?.to_string(),
    })
}

pub(super) fn applied_in_part(tool: &ToolEntry) -> bool {
    let details = tool
        .raw_output
        .as_ref()
        .and_then(|output| output.get("details"));
    tool.tool_name.as_deref() == Some("edit") && string_at(details, "rejected").is_some()
}

/// Whether omp's async job in `raw_output` still runs.
pub(super) fn async_running(raw_output: &Value) -> bool {
    let Some(details) = raw_output.get("details") else {
        return false;
    };
    let Some(state) = details
        .get("async")
        .filter(|value| !value.is_null())
        .map(|async_details| string_at(Some(async_details), "state"))
    else {
        return false;
    };
    !matches!(state, Some("completed" | "failed" | "cancelled"))
}

fn started_job(tool: &ToolEntry, job: &str) -> bool {
    let Some(started) = tool
        .raw_output
        .as_ref()
        .and_then(|output| output.get("details")?.get("async"))
    else {
        return false;
    };
    string_at(Some(started), "jobId") == Some(job)
        || started
            .get("jobIds")
            .and_then(Value::as_array)
            .is_some_and(|jobs| jobs.iter().any(|started| started.as_str() == Some(job)))
}

impl AgentThread {
    pub(super) fn reports_omp_job(&self, text: &str) -> bool {
        let Some((job, _)) = text
            .strip_prefix("Background job ")
            .and_then(|report| report.split_once(' '))
        else {
            return false;
        };
        self.entries
            .iter()
            .any(|entry| matches!(entry, ThreadEntry::Tool(tool) if started_job(tool, job)))
    }

    pub(super) fn settle_reported_job(&mut self, report: &str) {
        let ended = report
            .lines()
            .filter_map(|line| line.strip_prefix("Background job ")?.split_once(' '))
            .map(|(job, _)| job)
            .collect::<Vec<_>>();
        if ended.is_empty() {
            return;
        }
        self.entries.update_each(|entry| match entry {
            ThreadEntry::Tool(tool)
                if tool.background && ended.iter().any(|job| started_job(tool, job)) =>
            {
                // One call can start several subagents, which are told about one by one.
                tool.background = tool.subagents().iter().any(|subagent| {
                    matches!(
                        subagent.status,
                        SubagentStatus::Pending | SubagentStatus::Running
                    )
                });
                !tool.background
            }
            _ => false,
        });
    }
}

fn string_at<'a>(value: Option<&'a Value>, key: &str) -> Option<&'a str> {
    value?.get(key)?.as_str()
}

pub(super) fn file_name(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
}

fn plural(count: u64, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

fn clean_result_text(text: String) -> Option<String> {
    let lines = text
        .lines()
        .filter(|line| !(line.starts_with("[took ") && line.ends_with(']')))
        .collect::<Vec<_>>();
    let text = lines.join("\n").trim_end().to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
std::thread_local! {
    static RESULT_TEXT_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_result_text_calls() {
    RESULT_TEXT_CALLS.set(0);
}

#[cfg(test)]
pub(crate) fn result_text_calls() -> usize {
    RESULT_TEXT_CALLS.get()
}

fn has_clean_text(text: &str) -> bool {
    text.lines()
        .any(|line| !(line.starts_with("[took ") && line.ends_with(']')) && !line.trim().is_empty())
}

fn has_clean_text_in_blocks(blocks: &[Value]) -> bool {
    let mut texts = blocks
        .iter()
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .peekable();
    while let Some(text) = texts.next() {
        let is_last = texts.peek().is_none();
        let mut lines = text.lines().peekable();
        while let Some(line) = lines.next() {
            let is_last_line = lines.peek().is_none();
            let line = if is_last_line && !is_last && !text.ends_with('\n') {
                line.strip_suffix('\r').unwrap_or(line)
            } else {
                line
            };
            if !(line.starts_with("[took ") && line.ends_with(']')) && !line.trim().is_empty() {
                return true;
            }
        }
    }
    false
}

fn has_result_text(tool: &ToolEntry) -> bool {
    if tool
        .raw_output
        .as_ref()
        .and_then(|output| output.get("content"))
        .and_then(Value::as_array)
        .is_some_and(|blocks| has_clean_text_in_blocks(blocks))
    {
        return true;
    }
    tool.output
        .as_ref()
        .is_some_and(|output| has_clean_text(output))
}

/// The text omp returned to the model, without its `[took …]` notes.
fn result_text(tool: &ToolEntry) -> Option<String> {
    #[cfg(test)]
    RESULT_TEXT_CALLS.set(RESULT_TEXT_CALLS.get() + 1);
    tool.raw_output
        .as_ref()
        .and_then(|output| output.get("content"))
        .and_then(Value::as_array)
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|block| block.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .and_then(clean_result_text)
        .or_else(|| {
            tool.output
                .as_ref()
                .map(ToString::to_string)
                .and_then(clean_result_text)
        })
}

/// A path as omp's `read` takes it: `src/main.rs:10-20` reads lines 10 to 20.
fn split_range(path: &str) -> (&str, Option<&str>) {
    match path.rsplit_once(':') {
        Some((file, range))
            if !file.is_empty()
                && !range.is_empty()
                && range
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == '-' || c == '+') =>
        {
            (file, Some(range))
        }
        _ => (path, None),
    }
}

const MAX_JOB_NAME_CHARS: usize = 60;

fn job_name(job: &Value) -> Option<String> {
    let name = [string_at(Some(job), "label"), string_at(Some(job), "id")]
        .into_iter()
        .flatten()
        .map(first_line)
        .find(|name| !name.is_empty())?;
    Some(cut_to(name.to_string(), MAX_JOB_NAME_CHARS))
}

fn job_outcome(job: &Value) -> Option<String> {
    let outcome = match string_at(Some(job), "status")? {
        "completed" => "finished",
        "failed" => "failed",
        "cancelled" => "cancelled",
        _ => return None,
    };
    Some(format!("{} {outcome}", job_name(job)?))
}

fn waited_view(details: Option<&Value>, done: bool) -> (String, Option<String>) {
    let jobs = details
        .and_then(|details| details.get("jobs"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let names = jobs.iter().filter_map(job_name).collect::<Vec<_>>();
    let verb = if done { "Waited" } else { "Waiting" };
    if names.is_empty() {
        return (verb.to_string(), None);
    }
    let outcome = done.then(|| {
        let settled = jobs.iter().filter_map(job_outcome).collect::<Vec<_>>();
        if settled.is_empty() {
            "still running".to_string()
        } else {
            name_list(&settled)
        }
    });
    (format!("{verb} for {}", name_list(&names)), outcome)
}

fn eval_view(tool: &ToolEntry, done: bool, with_body: bool) -> Option<OmpToolParts> {
    let input = tool.raw_input.as_ref();
    let code = string_at(input, "code")?.trim_end();
    let title = string_at(input, "title")
        .map(first_line)
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| first_line(code));
    let language = match string_at(input, "language") {
        Some("py") => Some("Python"),
        Some("js") => Some("JavaScript"),
        _ => None,
    };
    let verb = if done { "Ran" } else { "Running" };
    Some(OmpToolParts {
        label: format!("{verb} {title}").into(),
        summary: language.map(Into::into),
        has_body: true,
        body: if with_body {
            OmpToolBody::Command {
                command: code.to_string().into(),
                output: result_text(tool).map(Into::into),
            }
        } else {
            OmpToolBody::Default
        },
    })
}

/// The line of one of omp's tool calls, without working out its body.
pub fn tool_header(tool: &ToolEntry) -> Option<OmpToolHeader> {
    parse_tool(tool, false).map(OmpToolParts::into_header)
}

/// Reads one of omp's tool calls the way its terminal shows it. Tools Flint
/// knows nothing special about, and `edit` and `task`, whose diffs and
/// subagents already show, read as every other agent's.
pub fn tool_view(tool: &ToolEntry) -> Option<OmpTool> {
    parse_tool(tool, true).map(OmpToolParts::into_view)
}

#[expect(clippy::too_many_lines, reason = "Has to be split")]
fn parse_tool(tool: &ToolEntry, with_body: bool) -> Option<OmpToolParts> {
    let name = tool.tool_name.as_deref()?;
    let input = tool.raw_input.as_ref();
    let details = tool
        .raw_output
        .as_ref()
        .and_then(|output| output.get("details"));
    let done = !matches!(
        tool.status,
        ToolCallStatus::Pending | ToolCallStatus::InProgress
    );
    let failed = tool.status == ToolCallStatus::Failed;
    let view = |label: String,
                summary: Option<String>,
                has_body: bool,
                body: OmpToolBody|
     -> OmpToolParts {
        OmpToolParts {
            label: label.into(),
            summary: summary.map(Into::into),
            has_body: has_body && !failed,
            body: if failed { OmpToolBody::Default } else { body },
        }
    };
    match name {
        "bash" => {
            let command = string_at(input, "command")?.trim().to_string();
            let took = details
                .and_then(|details| details.get("wallTimeMs"))
                .and_then(Value::as_f64)
                .filter(|_| done)
                // Rounded first, so 999.7 reads as 1.00s rather than 1000ms.
                .map(f64::round)
                .map(|milliseconds| {
                    if milliseconds < 1000. {
                        format!("took {milliseconds:.0}ms")
                    } else {
                        format!("took {:.2}s", milliseconds / 1000.)
                    }
                });
            let exit = details
                .and_then(|details| details.get("exitCode"))
                .and_then(Value::as_i64)
                .filter(|code| *code != 0)
                .map(|code| format!("exit {code}"));
            let summary = [took, exit].into_iter().flatten().collect::<Vec<_>>();
            Some(OmpToolParts {
                label: command_label(&command, done).into(),
                summary: (!summary.is_empty()).then(|| summary.join(" · ").into()),
                has_body: true,
                body: if with_body {
                    OmpToolBody::Command {
                        command: command.into(),
                        output: result_text(tool).map(Into::into),
                    }
                } else {
                    OmpToolBody::Default
                },
            })
        }
        "eval" => eval_view(tool, done, with_body),
        "edit" if failed && &*tool.title == name => Some(view(
            "Edit failed".into(),
            None,
            false,
            OmpToolBody::Default,
        )),
        "wait" => {
            let (label, outcome) = waited_view(details, done);
            Some(view(label, outcome, false, OmpToolBody::Default))
        }
        "read" => {
            let path = string_at(input, "path")?;
            let (file, range) = split_range(path);
            let verb = if done { "Read" } else { "Reading" };
            let range = range.map(|range| format!("lines {range}")).or_else(|| {
                let offset = input?.get("offset")?.as_u64()?;
                let limit = input.and_then(|input| input.get("limit")?.as_u64());
                Some(match limit {
                    Some(limit) => format!(
                        "lines {offset}-{}",
                        offset.saturating_add(limit).saturating_sub(1)
                    ),
                    None => format!("from line {offset}"),
                })
            });
            let total = details
                .and_then(|details| details.get("totalLines"))
                .and_then(Value::as_u64)
                .map(|total| plural(total, "line", "lines"));
            let display = details.and_then(|details| details.get("displayContent"));
            let text = display
                .and_then(|display| display.get("text"))
                .and_then(Value::as_str);
            let has_body = text.is_some();
            let lines = if with_body && !failed {
                text.map(|text| {
                    let numbers = display
                        .and_then(|display| display.get("lineNumbers"))
                        .and_then(Value::as_array);
                    let start = display
                        .and_then(|display| display.get("startLine"))
                        .and_then(Value::as_u64);
                    text.lines()
                        .enumerate()
                        .map(|(index, line)| NumberedLine {
                            number: numbers
                                .and_then(|numbers| numbers.get(index))
                                .and_then(Value::as_u64)
                                .or_else(|| start.map(|start| start + index as u64)),
                            text: line.to_string().into(),
                        })
                        .collect::<Vec<_>>()
                })
            } else {
                None
            };
            Some(view(
                format!("{verb} {}", file_name(file)),
                range.or(total),
                has_body,
                lines.map_or(OmpToolBody::Default, OmpToolBody::Lines),
            ))
        }
        "write" => {
            let path = string_at(input, "path")?;
            let content = string_at(input, "content");
            let verb = if done { "Wrote" } else { "Writing" };
            let summary =
                content.map(|content| plural(content.lines().count() as u64, "line", "lines"));
            let has_body = content.is_some();
            let lines = if with_body && !failed {
                content.map(|content| {
                    content
                        .lines()
                        .enumerate()
                        .map(|(index, line)| NumberedLine {
                            number: Some(index as u64 + 1),
                            text: line.to_string().into(),
                        })
                        .collect()
                })
            } else {
                None
            };
            Some(view(
                format!("{verb} {}", file_name(path)),
                summary,
                has_body,
                lines.map_or(OmpToolBody::Default, OmpToolBody::Lines),
            ))
        }
        "grep" | "ast_grep" => {
            let pattern = string_at(input, "pattern")?;
            let scope = string_at(input, "path").filter(|path| *path != ".");
            let verb = if done {
                "Searched for"
            } else {
                "Searching for"
            };
            let label = match scope {
                Some(scope) => format!("{verb} “{pattern}” in {scope}"),
                None => format!("{verb} “{pattern}”"),
            };
            let matches = details
                .and_then(|details| details.get("matchCount"))
                .and_then(Value::as_u64);
            let files = details
                .and_then(|details| details.get("fileCount"))
                .and_then(Value::as_u64);
            let summary = match (matches, files) {
                (Some(0), _) => Some("no matches".to_string()),
                (Some(matches), Some(files)) => Some(format!(
                    "{} in {}",
                    plural(matches, "match", "matches"),
                    plural(files, "file", "files")
                )),
                (Some(matches), None) => Some(plural(matches, "match", "matches")),
                _ => None,
            };
            let display_content = details
                .and_then(|details| details.get("displayContent"))
                .and_then(Value::as_str);
            let has_body = !failed && (display_content.is_some() || has_result_text(tool));
            let lines = if with_body && !failed {
                display_content
                    .map(ToOwned::to_owned)
                    .or_else(|| result_text(tool))
                    .map(|display| {
                        display
                            .lines()
                            .map(|line| NumberedLine {
                                number: None,
                                text: line.to_string().into(),
                            })
                            .collect()
                    })
            } else {
                None
            };
            Some(view(
                label,
                summary,
                has_body,
                lines.map_or(OmpToolBody::Default, OmpToolBody::Lines),
            ))
        }
        "glob" | "find" => {
            let pattern = string_at(input, "path").or_else(|| string_at(input, "pattern"))?;
            let verb = if done { "Found" } else { "Finding" };
            let files = details
                .and_then(|details| details.get("files"))
                .and_then(Value::as_array)
                .map(|files| {
                    files
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|file| SharedString::from(file.to_string()))
                        .collect::<Vec<_>>()
                });
            let count = details
                .and_then(|details| details.get("fileCount"))
                .and_then(Value::as_u64)
                .or_else(|| files.as_ref().map(|files| files.len() as u64));
            let has_body = files.is_some();
            let body = if with_body && !failed {
                files.map_or(OmpToolBody::Default, OmpToolBody::Files)
            } else {
                OmpToolBody::Default
            };
            Some(view(
                format!("{verb} files matching {pattern}"),
                count.map(|count| plural(count, "file", "files")),
                has_body,
                body,
            ))
        }
        "todo" => {
            let phases = details
                .and_then(|details| details.get("phases"))
                .and_then(Value::as_array)
                .map(|phases| phases.iter().filter_map(todo_phase).collect::<Vec<_>>())
                .unwrap_or_default();
            let tasks = phases.iter().flat_map(|phase| &phase.tasks);
            let total = tasks.clone().count();
            let finished = tasks
                .filter(|task| task.status == TodoStatus::Completed)
                .count();
            let task = string_at(input, "task");
            let label = match (string_at(input, "op"), task) {
                (Some("init"), _) if total > 0 => {
                    format!("Planned {}", plural(total as u64, "task", "tasks"))
                }
                (Some("start"), Some(task)) => format!("Started {task}"),
                (Some("done"), Some(task)) => format!("Finished {task}"),
                (Some("drop" | "rm"), Some(task)) => format!("Dropped {task}"),
                (Some("append"), _) => "Added to the todo list".to_string(),
                _ => "Updated the todo list".to_string(),
            };
            let has_body = !phases.is_empty();
            let body = if with_body && !failed && has_body {
                OmpToolBody::Todo(phases)
            } else {
                OmpToolBody::Default
            };
            Some(view(
                label,
                (total > 0).then(|| format!("{finished}/{total} done")),
                has_body,
                body,
            ))
        }
        "ask" => {
            let answers = details
                .and_then(|details| details.get("answers"))
                .and_then(Value::as_array)
                .map(|answers| {
                    answers
                        .iter()
                        .filter_map(|answer| {
                            Some(Answer {
                                question: answer
                                    .get("question")
                                    .or_else(|| answer.get("name"))?
                                    .as_str()?
                                    .to_string()
                                    .into(),
                                answer: match answer.get("answer")? {
                                    Value::String(text) => text.clone(),
                                    other => other.to_string(),
                                }
                                .into(),
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .filter(|answers| !answers.is_empty());
            let has_body = answers.is_some();
            let body = if with_body && !failed {
                answers.map_or(OmpToolBody::Default, OmpToolBody::Answers)
            } else {
                OmpToolBody::Default
            };
            Some(view(
                if done { "Asked you" } else { "Asking you" }.to_string(),
                None,
                has_body,
                body,
            ))
        }
        "web_search" => {
            let query = string_at(input, "query")?;
            let response = details.and_then(|details| details.get("response"));
            let sources = response
                .and_then(|response| response.get("sources"))
                .and_then(Value::as_array)
                .map(|sources| {
                    sources
                        .iter()
                        .filter_map(|source| {
                            Some(Source {
                                title: source
                                    .get("title")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_string()
                                    .into(),
                                url: source.get("url")?.as_str()?.to_string().into(),
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let error = details
                .and_then(|details| details.get("error"))
                .is_some_and(|error| !error.is_null());
            let verb = if done {
                "Searched the web for"
            } else {
                "Searching the web for"
            };
            let source_count = sources.len();
            let has_body = !failed && source_count > 0;
            let body = if with_body && has_body {
                OmpToolBody::Sources(sources)
            } else {
                OmpToolBody::Default
            };
            Some(OmpToolParts {
                label: format!("{verb} “{query}”").into(),
                summary: if error {
                    Some("failed".into())
                } else {
                    string_at(response, "provider").map(|provider| {
                        format!(
                            "{} · {provider}",
                            plural(source_count as u64, "source", "sources")
                        )
                        .into()
                    })
                },
                has_body,
                body,
            })
        }
        "fetch" | "web_fetch" => {
            let url = string_at(input, "url")?;
            let verb = if done { "Fetched" } else { "Fetching" };
            Some(view(
                format!("{verb} {url}"),
                None,
                false,
                OmpToolBody::Default,
            ))
        }
        _ => None,
    }
}

fn todo_phase(phase: &Value) -> Option<TodoPhase> {
    Some(TodoPhase {
        name: phase.get("name")?.as_str()?.to_string().into(),
        tasks: phase
            .get("tasks")?
            .as_array()?
            .iter()
            .filter_map(|task| {
                Some(TodoTask {
                    content: task.get("content")?.as_str()?.to_string().into(),
                    status: match task.get("status").and_then(Value::as_str) {
                        Some("in_progress") => TodoStatus::InProgress,
                        Some("completed" | "done") => TodoStatus::Completed,
                        Some("abandoned" | "dropped") => TodoStatus::Abandoned,
                        _ => TodoStatus::Pending,
                    },
                })
            })
            .collect(),
    })
}

/// A model role of omp's: the model a kind of work runs on, as `/model`'s
/// role tabs and `omp config` name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleInfo {
    pub id: &'static str,
    pub name: &'static str,
    /// Whether the role takes a chat model, which Flint's model list offers.
    /// The others take image, speech, search or judge models.
    pub chat: bool,
}

/// omp's built-in roles, in the order its model browser lists them
/// (`config/model-roles.ts`).
pub const ROLES: &[RoleInfo] = &[
    RoleInfo {
        id: "default",
        name: "Default",
        chat: true,
    },
    RoleInfo {
        id: "smol",
        name: "Fast",
        chat: true,
    },
    RoleInfo {
        id: "slow",
        name: "Thinking",
        chat: true,
    },
    RoleInfo {
        id: "vision",
        name: "Vision",
        chat: true,
    },
    RoleInfo {
        id: "plan",
        name: "Architect",
        chat: true,
    },
    RoleInfo {
        id: "commit",
        name: "Commit",
        chat: true,
    },
    RoleInfo {
        id: "tiny",
        name: "Tiny",
        chat: true,
    },
    RoleInfo {
        id: "memory",
        name: "Memory",
        chat: true,
    },
    RoleInfo {
        id: "task",
        name: "Subtask",
        chat: true,
    },
    RoleInfo {
        id: "advisor",
        name: "Advisor",
        chat: true,
    },
    RoleInfo {
        id: "widget",
        name: "Job widgets",
        chat: true,
    },
    RoleInfo {
        id: "image",
        name: "Image generation",
        chat: false,
    },
    RoleInfo {
        id: "web",
        name: "Web search",
        chat: false,
    },
    RoleInfo {
        id: "speech",
        name: "Speech",
        chat: false,
    },
    RoleInfo {
        id: "dictation",
        name: "Dictation",
        chat: false,
    },
    RoleInfo {
        id: "judge",
        name: "Judge",
        chat: false,
    },
];

/// The thinking levels a role's model can carry, as in `smol: provider/id:low`.
pub const ROLE_THINKING_LEVELS: &[&str] = &["off", "minimal", "low", "medium", "high", "xhigh"];

const MODEL_ROLES_KEY: &str = "modelRoles";
const EXTENSIONS_METHOD: &str = "_omp/extensions";
const EXTENSIONS_TOGGLE_METHOD: &str = "_omp/extensions/toggle";
const AGENT_MODELS_KEY: &str = "task.agentModelOverrides";
const DISABLED_AGENTS_KEY: &str = "task.disabledAgents";
const CAP_EFFORT_KEY: &str = "task.capEffortAtParent";

/// A model as omp's settings write it: `provider/id`, with an optional
/// `:level` for the thinking it runs at.
pub fn split_thinking(model: &str) -> (&str, Option<&str>) {
    match model.rsplit_once(':') {
        Some((model, level))
            if ROLE_THINKING_LEVELS.contains(&level)
                || matches!(level, "auto" | "max" | "persistent") =>
        {
            (model, Some(level))
        }
        _ => (model, None),
    }
}

/// Whether a role's model is omp's alias for the `default` role's model. With a
/// `:level` it is how a role follows the main model and thinks on its own.
pub fn follows_default(model: &str) -> bool {
    matches!(split_thinking(model).0, "@default" | "pi/default" | "*")
}

/// One of the agents omp's `task` tool runs.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskAgent {
    pub name: SharedString,
    pub description: Option<SharedString>,
    /// The models the agent's file asks for, in order, such as `@smol`.
    pub models: Vec<SharedString>,
    pub thinking: Option<SharedString>,
    pub source: AgentSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSource {
    Bundled,
    User,
    Project,
}

/// What `omp config` and the agent files say, as the roles panel shows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OmpConfig {
    pub roles: Map<String, Value>,
    pub agent_models: Map<String, Value>,
    pub disabled_agents: Vec<String>,
    pub agents: Vec<TaskAgent>,
    /// Whether omp keeps a subagent from thinking harder than its session.
    pub caps_effort_at_parent: bool,
}

impl OmpConfig {
    pub fn role(&self, role: &str) -> Option<&str> {
        self.roles.get(role).and_then(Value::as_str)
    }

    pub fn agent_override(&self, agent: &str) -> Option<&str> {
        self.agent_models.get(agent).and_then(Value::as_str)
    }

    pub fn follows_task_role(&self, agent: &TaskAgent) -> bool {
        self.agent_override(&agent.name)
            .or_else(|| agent.models.first().map(|model| model.as_ref()))
            .is_some_and(|model| matches!(split_thinking(model).0, "@task" | "pi/task"))
    }

    /// The model an agent runs on: its override, else the first model its
    /// file names, with `@role` read through the roles. `None` means the
    /// session's own model.
    pub fn agent_model(&self, agent: &TaskAgent) -> Option<String> {
        let model = self
            .agent_override(&agent.name)
            .map(ToOwned::to_owned)
            .or_else(|| agent.models.first().map(ToString::to_string))?;
        let Some(role) = model.strip_prefix('@') else {
            return Some(model);
        };
        let value = self.role(role).or_else(|| self.role("default"))?;
        if !follows_default(value) {
            return Some(value.to_owned());
        }
        let default = self.role("default")?;
        Some(match split_thinking(value).1 {
            Some(level) => format!("{}:{level}", split_thinking(default).0),
            None => default.to_owned(),
        })
    }
}

/// Runs the omp command line beside the ACP server: the settings and agent
/// files are not part of the protocol.
pub trait OmpCli: Send + Sync {
    fn run(&self, arguments: Vec<String>) -> BoxFuture<'static, Result<String>>;
    /// The agent files in `directories`, as `(directory, file name, text)`.
    fn read_agent_files(
        &self,
        directories: Vec<PathBuf>,
    ) -> BoxFuture<'static, Vec<(PathBuf, String, String)>>;
    /// Opens a terminal that runs `command_line` in `directory`.
    fn open_terminal(
        &self,
        directory: PathBuf,
        command_line: Vec<String>,
    ) -> BoxFuture<'static, Result<()>>;
}

/// Reading and writing settings is quick; an omp that takes longer waits
/// on something that will not come, such as a lock another omp holds.
pub(crate) const OMP_CLI_TIMEOUT: Duration = Duration::from_secs(30);

pub struct ProcessOmpCli {
    program: PathBuf,
    directory: PathBuf,
    executor: BackgroundExecutor,
}

impl ProcessOmpCli {
    pub fn new(command: &AgentCommand, directory: &Path, executor: BackgroundExecutor) -> Self {
        Self {
            program: command.program.clone(),
            directory: directory.to_path_buf(),
            executor,
        }
    }
}

impl OmpCli for ProcessOmpCli {
    fn run(&self, arguments: Vec<String>) -> BoxFuture<'static, Result<String>> {
        let program = self.program.clone();
        let directory = self.directory.clone();
        let timeout = self.executor.timer(OMP_CLI_TIMEOUT);
        Box::pin(async move {
            let mut command = util::command::new_command(&program);
            command
                .args(&arguments)
                .current_dir(&directory)
                .kill_on_drop(true);
            let output = std::pin::pin!(command.output());
            let output = match futures::future::select(output, timeout).await {
                futures::future::Either::Left((output, _)) => {
                    output.with_context(|| format!("running {}", program.display()))?
                }
                futures::future::Either::Right(_) => {
                    return Err(anyhow!(
                        "{} did not finish within {} seconds",
                        program.display(),
                        OMP_CLI_TIMEOUT.as_secs()
                    ));
                }
            };
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let message = stderr
                    .lines()
                    .chain(stdout.lines())
                    .find(|line| !line.trim().is_empty())
                    .unwrap_or("omp failed")
                    .trim()
                    .to_string();
                return Err(anyhow!(message));
            }
            Ok(stdout)
        })
    }

    fn read_agent_files(
        &self,
        directories: Vec<PathBuf>,
    ) -> BoxFuture<'static, Vec<(PathBuf, String, String)>> {
        Box::pin(async move {
            let mut files = Vec::new();
            for directory in directories {
                let Ok(entries) = std::fs::read_dir(&directory) else {
                    continue;
                };
                let mut names = entries
                    .filter_map(|entry| entry.ok())
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .filter(|name| name.ends_with(".md"))
                    .collect::<Vec<_>>();
                names.sort();
                for name in names {
                    if let Some(text) = std::fs::read_to_string(directory.join(&name)).log_err() {
                        files.push((directory.clone(), name, text));
                    }
                }
            }
            files
        })
    }

    fn open_terminal(
        &self,
        directory: PathBuf,
        command_line: Vec<String>,
    ) -> BoxFuture<'static, Result<()>> {
        Box::pin(async move {
            let is_macos = cfg!(target_os = "macos");
            let ghostty_app = if is_macos {
                [
                    PathBuf::from("/Applications/Ghostty.app"),
                    util::paths::home_dir().join("Applications/Ghostty.app"),
                ]
                .into_iter()
                .find(|candidate| candidate.is_dir())
            } else {
                None
            };
            // Not finding Ghostty only means another terminal opens.
            let ghostty_on_path = (!is_macos).then(|| which::which("ghostty").ok()).flatten();
            let (program, arguments) = terminal_command(
                ghostty_app,
                ghostty_on_path,
                &directory,
                &command_line,
                is_macos,
            );
            let status = util::command::new_command(&program)
                .args(&arguments)
                .current_dir(&directory)
                .status()
                .await
                .with_context(|| format!("starting {program}"))?;
            if !status.success() {
                return Err(anyhow!("{program} exited with {status}"));
            }
            Ok(())
        })
    }
}

/// One of the rules, skills, commands, hooks, MCP servers and other context
/// sources omp's `/extensions` dashboard lists.
#[derive(Debug, Clone, PartialEq)]
pub struct OmpExtension {
    pub id: SharedString,
    pub kind: SharedString,
    pub name: SharedString,
    pub description: Option<SharedString>,
    pub provider: SharedString,
    pub provider_name: SharedString,
    /// `active`, `disabled` or `shadowed`.
    pub state: SharedString,
}

/// Reads `_omp/extensions`.
pub fn parse_extensions(response: &Value) -> Vec<OmpExtension> {
    response
        .get("extensions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|extension| {
            let text = |key: &str| {
                extension
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|text| !text.trim().is_empty())
                    .map(|text| SharedString::from(text.trim().to_string()))
            };
            let source = extension.get("source");
            let provider = string_at(source, "provider")?.to_string();
            Some(OmpExtension {
                id: text("id")?,
                kind: text("kind").unwrap_or_default(),
                name: text("displayName").or_else(|| text("name"))?,
                description: text("description"),
                provider_name: string_at(source, "providerName")
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| provider.clone())
                    .into(),
                provider: provider.into(),
                state: text("state").unwrap_or_else(|| "active".into()),
            })
        })
        .collect()
}

pub fn decorate_options(options: &mut [ThreadOption]) {
    for option in options {
        if option.category == OptionCategory::Model {
            option
                .choices
                .retain(|choice| is_offered_model(&choice.value));
            for choice in &mut option.choices {
                if let Some(provider) = offered_provider(&choice.value) {
                    choice.group = Some(provider.into());
                }
            }
        }
        if option.id == "mode" || option.category == OptionCategory::Mode {
            super::offer_yolo(
                option,
                "default",
                "Ask before commands",
                "Read and edit files, ask before running commands",
            );
        }
    }
}

/// The providers whose models Flint offers, by omp's ids for them (`@oh-my-pi/pi-catalog`), and
/// what the lists call them. `openai-codex` is OpenAI too, signed in with a ChatGPT subscription.
const OFFERED_PROVIDERS: [(&str, &str); 4] = [
    ("anthropic", "Anthropic"),
    ("openai", "OpenAI"),
    ("openai-codex", "OpenAI (ChatGPT)"),
    ("opencode-go", "OpenCode Go"),
];

fn offered_provider(model: &str) -> Option<&'static str> {
    let (provider, _) = model.split_once('/')?;
    OFFERED_PROVIDERS
        .iter()
        .find(|(id, _)| *id == provider)
        .map(|(_, name)| *name)
}

/// Whether `model`, a `provider/id`, is offered. A session that runs another one goes on with it.
pub(crate) fn is_offered_model(model: &str) -> bool {
    !model.contains('/') || offered_provider(model).is_some()
}

pub(crate) fn offered_provider_names() -> impl Iterator<Item = &'static str> {
    OFFERED_PROVIDERS.iter().map(|(_, name)| *name)
}

/// The roles panel's view of omp's settings, and the work that keeps it.
#[derive(Default)]
pub struct OmpState {
    pub cli: Option<Arc<dyn OmpCli>>,
    pub config: Option<OmpConfig>,
    pub loading: bool,
    pub error: Option<SharedString>,
    /// Whether the session went on in omp's own terminal.
    pub in_terminal: bool,
    /// A terminal-only command the user typed, which the view offers to
    /// open the terminal for.
    pub wants_terminal: Option<SharedString>,
    pub extensions: Option<Vec<OmpExtension>>,
    pub catalog: Option<Arc<[catalog::CatalogModel]>>,
    pub catalog_error: Option<SharedString>,
    catalog_loading: bool,
    /// What Flint's extension for omp read and left for the view.
    pub extension: extension::ExtensionState,
    pub scheduling: scheduling::SchedulingState,
    /// Settings that still have to be written, oldest first.
    unsaved_settings: Vec<OmpSettingChange>,
    saves_settings: bool,
    _load: Option<Task<()>>,
}

#[derive(Debug, Clone)]
struct OmpSettingChange {
    key: &'static str,
    entry: String,
    value: Option<Value>,
}

impl OmpSettingChange {
    fn apply(&self, current: Value) -> Value {
        match self.key {
            MODEL_ROLES_KEY | AGENT_MODELS_KEY => {
                let mut entries = current.as_object().cloned().unwrap_or_default();
                match &self.value {
                    Some(value) => {
                        entries.insert(self.entry.clone(), value.clone());
                    }
                    None => {
                        entries.remove(&self.entry);
                    }
                }
                Value::Object(entries)
            }
            DISABLED_AGENTS_KEY => {
                let enabled = self.value.as_ref().and_then(Value::as_bool).unwrap_or(true);
                let mut agents = current
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter(|agent| *agent != self.entry)
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>();
                if !enabled {
                    agents.push(self.entry.clone());
                }
                json!(agents)
            }
            _ => Value::Null,
        }
    }
}

async fn write_omp_change(cli: Arc<dyn OmpCli>, change: OmpSettingChange) -> Result<()> {
    let current = cli
        .run(vec![
            "config".into(),
            "get".into(),
            change.key.into(),
            "--json".into(),
        ])
        .await?;
    let current = config_value(&current)?;
    let value = change.apply(current);
    cli.run(vec![
        "config".into(),
        "set".into(),
        change.key.into(),
        value.to_string(),
        "--json".into(),
    ])
    .await?;
    Ok(())
}

impl OmpState {
    pub fn new(cli: Option<Arc<dyn OmpCli>>) -> Self {
        Self {
            cli,
            ..Self::default()
        }
    }
}

/// Reads the `name`, `description`, `model` and `thinkingLevel` of an agent
/// file's front matter: the keys the roles panel shows.
pub fn parse_agent_file(text: &str, source: AgentSource) -> Option<TaskAgent> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let unquote = |value: &str| {
        let value = value.trim();
        value
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .or_else(|| {
                value
                    .strip_prefix('\'')
                    .and_then(|value| value.strip_suffix('\''))
            })
            .unwrap_or(value)
            .to_string()
    };
    let mut fields: Vec<(String, String, Vec<String>)> = Vec::new();
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        // YAML lets a key's list items sit at the left margin as well as
        // indented under it.
        if let Some(item) = line.trim_start().strip_prefix("- ") {
            if let Some((_, _, items)) = fields.last_mut() {
                items.push(unquote(item));
            }
            continue;
        }
        if line.starts_with(char::is_whitespace) {
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            fields.push((key.trim().to_string(), unquote(value), Vec::new()));
        }
    }
    let field = |key: &str| fields.iter().find(|(name, _, _)| name == key);
    let text_of = |key: &str| {
        field(key)
            .map(|(_, value, _)| value.clone())
            .filter(|value| !value.is_empty())
    };
    let models = match field("model") {
        Some((_, value, items)) if value.is_empty() => items.clone(),
        Some((_, value, _)) => value
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(unquote)
            .filter(|model| !model.is_empty())
            .collect(),
        None => Vec::new(),
    };
    Some(TaskAgent {
        name: text_of("name")?.into(),
        description: text_of("description").map(Into::into),
        models: models.into_iter().map(Into::into).collect(),
        thinking: text_of("thinkingLevel").map(Into::into),
        source,
    })
}

/// Where `omp agents unpack` puts the bundled agents for Flint to read.
fn bundled_agents_directory() -> PathBuf {
    std::env::temp_dir().join("flint-omp-agents")
}

fn config_value(output: &str) -> Result<Value> {
    let response: Value = serde_json::from_str(output.trim()).context("reading omp config")?;
    Ok(response.get("value").cloned().unwrap_or(Value::Null))
}

async fn load_config(cli: Arc<dyn OmpCli>, project: PathBuf) -> Result<OmpConfig> {
    let get = |key: &str| {
        cli.run(vec![
            "config".into(),
            "get".into(),
            key.into(),
            "--json".into(),
        ])
    };
    let roles = config_value(&get(MODEL_ROLES_KEY).await?)?;
    let agent_models = config_value(&get(AGENT_MODELS_KEY).await?)?;
    let disabled_agents = config_value(&get(DISABLED_AGENTS_KEY).await?)?;
    // An omp before 19.8.5 doesn't know the setting, and caps nothing.
    let caps_effort_at_parent = match get(CAP_EFFORT_KEY).await {
        Ok(output) => config_value(&output)?.as_bool().unwrap_or(false),
        Err(error) => {
            log::info!("omp has no {CAP_EFFORT_KEY}: {error:#}");
            false
        }
    };
    let bundled = bundled_agents_directory();
    // The bundled agents live inside omp's binary; unpacking them is the
    // only way to read them from outside.
    cli.run(vec![
        "agents".into(),
        "unpack".into(),
        "--dir".into(),
        bundled.to_string_lossy().into_owned(),
        "--force".into(),
        "--json".into(),
    ])
    .await
    .log_err();
    let user = util::paths::home_dir().join(".omp/agent/agents");
    let project_agents = project.join(".omp/agents");
    let files = cli
        .read_agent_files(vec![bundled.clone(), user.clone(), project_agents.clone()])
        .await;
    let mut agents: Vec<TaskAgent> = Vec::new();
    for (directory, _, text) in files {
        let source = if directory == project_agents {
            AgentSource::Project
        } else if directory == user {
            AgentSource::User
        } else {
            AgentSource::Bundled
        };
        let Some(agent) = parse_agent_file(&text, source) else {
            continue;
        };
        // A user's or project's file of the same name stands in for the
        // bundled one, as omp's discovery does.
        match agents
            .iter_mut()
            .find(|existing| existing.name == agent.name)
        {
            Some(existing) => *existing = agent,
            None => agents.push(agent),
        }
    }
    Ok(OmpConfig {
        caps_effort_at_parent,
        roles: roles.as_object().cloned().unwrap_or_default(),
        agent_models: agent_models.as_object().cloned().unwrap_or_default(),
        disabled_agents: disabled_agents
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect(),
        agents,
    })
}

/// One of omp's builtin commands that runs inside its ACP server, offered
/// as a menu item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OmpAction {
    pub label: &'static str,
    pub command: &'static str,
}

pub(crate) const MODELS_COMMAND: &str = "/model";

/// omp's builtin commands, grouped as the session menu lists them. Each runs
/// in omp itself, the same as typing it.
pub const SESSION_ACTIONS: &[(&str, &[OmpAction])] = &[
    (
        "Conversation",
        &[
            OmpAction {
                label: "Compact",
                command: "/compact",
            },
            OmpAction {
                label: "Context usage",
                command: "/context",
            },
            OmpAction {
                label: "Retry last turn",
                command: "/retry",
            },
            OmpAction {
                label: "Shake out heavy content",
                command: "/shake",
            },
            OmpAction {
                label: "Reload context",
                command: "/reload",
            },
            OmpAction {
                label: "Start fresh, keeping memory",
                command: "/fresh",
            },
            OmpAction {
                label: "Hand off to a new session",
                command: "/handoff",
            },
        ],
    ),
    (
        "Session",
        &[
            OmpAction {
                label: "Session info",
                command: "/session info",
            },
            OmpAction {
                label: "Usage and limits",
                command: "/usage",
            },
            OmpAction {
                label: "Stats",
                command: "/stats",
            },
            OmpAction {
                label: "Todo list",
                command: "/todo",
            },
            OmpAction {
                label: "Background jobs",
                command: "/jobs",
            },
            OmpAction {
                label: "Tools",
                command: "/tools",
            },
            OmpAction {
                label: "Rename with a generated title",
                command: "/rename",
            },
            OmpAction {
                label: "Export to HTML",
                command: "/export",
            },
            OmpAction {
                label: "Share",
                command: "/share",
            },
            OmpAction {
                label: "Copy transcript dump",
                command: "/dump",
            },
        ],
    ),
    (
        "Model",
        &[
            OmpAction {
                label: "Models…",
                command: MODELS_COMMAND,
            },
            OmpAction {
                label: "Model presets",
                command: "/modelpreset list",
            },
            OmpAction {
                label: "Reasoning effort",
                command: "/effort",
            },
            OmpAction {
                label: "Toggle fast service",
                command: "/fast",
            },
            OmpAction {
                label: "Advisor status",
                command: "/advisor status",
            },
            OmpAction {
                label: "Sampling",
                command: "/sampling",
            },
        ],
    ),
    (
        "Workspace",
        &[
            OmpAction {
                label: "MCP servers",
                command: "/mcp list",
            },
            OmpAction {
                label: "Memory",
                command: "/memory stats",
            },
            OmpAction {
                label: "Directories",
                command: "/dirs",
            },
            OmpAction {
                label: "Plugins",
                command: "/plugins",
            },
            OmpAction {
                label: "Commit with omp",
                command: "/commit",
            },
            OmpAction {
                label: "What's new",
                command: "/changelog",
            },
        ],
    ),
];

/// The builtin commands omp 19.8.4 runs only in its own terminal (they have
/// a `handleTui` and no ACP `handle`), with what each does there.
pub const TERMINAL_ONLY_COMMANDS: &[(&str, &str)] = &[
    ("settings", "Open omp's settings"),
    ("setup", "Run omp's setup"),
    ("agents", "Open the agents hub"),
    ("extensions", "Manage extensions"),
    ("skills", "Browse skills"),
    ("hotkeys", "Show the terminal's key bindings"),
    ("login", "Sign in to a provider"),
    ("logout", "Sign out of a provider"),
    ("secrets", "Manage secrets"),
    ("git", "Open the git view"),
    ("hub", "Open the hub"),
    ("goal", "Work toward a goal"),
    ("guided-goal", "Work toward a goal, step by step"),
    ("plan-review", "Review the plan"),
    ("vibe", "Vibe mode"),
    ("precise", "Precise mode"),
    ("collab", "Collaborate on the session"),
    ("join", "Join a collaborative session"),
    ("leave", "Leave a collaborative session"),
    ("copy", "Copy the last answer"),
    ("open", "Open a file or link"),
    ("debug", "Debug tools"),
    ("live", "Live mode"),
    ("record", "Record the session"),
    ("pause", "Pause the session"),
    ("delete", "Delete the session and start a new one"),
    ("local", "Open a session local:// file in an editor"),
    ("tan", "Run a background agent on tangential work"),
    ("omfg", "Forge a rule from a complaint"),
    ("cleanse", "Fix the project's diagnostics with subagents"),
];

pub(crate) const FLINT_CHOOSER_COMMANDS: &[&str] = &["agents", "extensions"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OmpChooser {
    Models,
    Agents,
    Extensions,
    Effort,
}

/// The terminal's session commands Flint runs itself over ACP. The tree
/// ones and `/btw` need Flint's extension, and go to the terminal without
/// it.
const FLINT_RUN_COMMANDS: &[(&str, &str)] = &[
    ("new", "Start a new session"),
    (
        "clear",
        "Clear the conversation context in place, keeping the session",
    ),
    ("fork", "Fork the session into a copy and go on in it"),
    ("tree", "Navigate the session tree (switch branches)"),
    (
        "branch",
        "Rewind to a previous message, keeping the old path as a branch",
    ),
    (
        "btw",
        "Ask a side question that stays out of the conversation",
    ),
    ("loop", "Re-send the next prompt after every answer"),
    ("queue", "Queue a message for after the agent yields"),
    ("schedule", "Send a prompt later"),
];

/// What the terminal's own names do, which the Flint session does not
/// need: it stays open until closed in the sidebar.
const APP_COMMANDS: &[(&str, &str)] = &[
    (
        "exit",
        "/exit quits omp's terminal. Close the session in the sidebar to stop it here.",
    ),
    (
        "quit",
        "/quit quits omp's terminal. Close the session in the sidebar to stop it here.",
    ),
    (
        "restart",
        "/restart restarts omp's terminal. This session keeps running; close it and pick it up with /resume to start omp afresh.",
    ),
];

/// The terminal's other names for its commands.
const COMMAND_ALIASES: &[(&str, &str)] = &[
    ("providers", "setup"),
    ("status", "extensions"),
    ("subagents", "hub"),
    ("rewind", "branch"),
    ("q", "quit"),
];

/// The command `text` names, as omp's terminal reads it, and what follows
/// it: the name ends at a space or a `:`.
pub fn parse_command(text: &str) -> Option<(&str, &str)> {
    let rest = text.trim().strip_prefix('/')?;
    let end = rest
        .find(|character: char| character.is_whitespace() || character == ':')
        .unwrap_or(rest.len());
    let (name, arguments) = rest.split_at(end);
    if name.is_empty() {
        return None;
    }
    let arguments = arguments.strip_prefix(':').unwrap_or(arguments);
    Some((name, arguments.trim()))
}

fn canonical_name(name: &str) -> &str {
    COMMAND_ALIASES
        .iter()
        .find(|(alias, _)| *alias == name)
        .map_or(name, |(_, command)| command)
}

/// The commands of omp's terminal that its ACP server does not list:
/// Flint runs the session ones itself, and opens the terminal for the rest.
pub fn local_commands() -> Vec<super::SlashCommand> {
    FLINT_RUN_COMMANDS
        .iter()
        .map(|(name, description)| (*name, (*description).to_string()))
        .chain(TERMINAL_ONLY_COMMANDS.iter().map(|(name, description)| {
            let description = if FLINT_CHOOSER_COMMANDS.contains(name) {
                (*description).to_string()
            } else {
                format!("{description} (in omp's terminal)")
            };
            (*name, description)
        }))
        .map(|(name, description)| super::SlashCommand {
            name: name.into(),
            description: description.into(),
            hint: None,
        })
        .collect()
}

/// omp's builtin commands whose answer is a plain-text report with lines
/// and columns of its own, such as `/context`'s bars, rather than Markdown.
const REPORT_COMMANDS: &[&str] = &[
    "context",
    "usage",
    "session",
    "jobs",
    "tools",
    "model",
    "models",
    "switch",
    "todo",
    "mcp",
    "memory",
    "advisor",
    "dirs",
    "modelpreset",
    "effort",
    "sampling",
    "changelog",
    "stats",
    "perf",
    "plugins",
    "marketplace",
    "fast",
    "ultrafast",
    "slow",
    "skillful",
    "extended-context",
    "computer",
    "browser",
    "ssh",
    "reload",
    "shake",
    "fresh",
    "pin",
    "unpin",
    "forget-approvals",
    "add-dir",
    "remove-dir",
    "security",
    "prewalk",
    "trace",
    "export",
    "share",
    "dump",
];

/// Whether the assistant entry at `index` is omp's report for a builtin
/// command typed just before it, which reads as its terminal prints it.
pub fn is_command_report(entries: &[super::ThreadEntry], index: usize) -> bool {
    let Some(previous) = index
        .checked_sub(1)
        .and_then(|previous| entries.get(previous))
    else {
        return false;
    };
    let super::ThreadEntry::User { text } = previous else {
        return false;
    };
    text.strip_prefix('/')
        .and_then(|rest| rest.split_whitespace().next())
        .is_some_and(|name| REPORT_COMMANDS.contains(&name))
}

/// omp names only the arguments of its sign-in in a terminal, not its program.
/// Its other sign-in, "Use existing local credentials", does nothing, so it is
/// left out beside this one.
pub fn run_sign_in_in_terminal(
    features: &mut AgentFeatures,
    initialize: &schema::InitializeResponse,
    program: &Path,
) {
    let program = shell_quote(&program.to_string_lossy());
    let mut sign_ins = Vec::new();
    for method in &initialize.auth_methods {
        let schema::AuthMethod::Terminal(method) = method else {
            continue;
        };
        let arguments = method.args.iter().map(|argument| shell_quote(argument));
        let command = std::iter::once(program.clone())
            .chain(arguments)
            .collect::<Vec<_>>()
            .join(" ");
        sign_ins.extend(
            features
                .auth_methods
                .iter()
                .find(|sign_in| sign_in.id.as_ref() == method.id.0.as_ref())
                .cloned()
                .map(|sign_in| SignIn {
                    terminal_command: Some(command.into()),
                    ..sign_in
                }),
        );
    }
    if !sign_ins.is_empty() {
        features.auth_methods = sign_ins;
    }
}

/// The program and arguments that open a terminal running `command_line` in
/// `directory`: Ghostty when it is installed, otherwise the system's
/// terminal.
pub fn terminal_command(
    ghostty_app: Option<PathBuf>,
    ghostty_on_path: Option<PathBuf>,
    directory: &Path,
    command_line: &[String],
    is_macos: bool,
) -> (String, Vec<String>) {
    let working_directory = format!("--working-directory={}", directory.to_string_lossy());
    let run = |mut arguments: Vec<String>| {
        arguments.push("-e".to_string());
        arguments.extend(command_line.iter().cloned());
        arguments
    };
    if is_macos {
        match ghostty_app {
            Some(app) => (
                "open".to_string(),
                run(vec![
                    "-na".to_string(),
                    app.to_string_lossy().into_owned(),
                    "--args".to_string(),
                    working_directory,
                ]),
            ),
            None => {
                let script = format!(
                    "cd {} && {}",
                    shell_quote(&directory.to_string_lossy()),
                    command_line
                        .iter()
                        .map(|word| shell_quote(word))
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                let escaped = script.replace('\\', "\\\\").replace('"', "\\\"");
                (
                    "osascript".to_string(),
                    vec![
                        "-e".to_string(),
                        format!("tell application \"Terminal\" to do script \"{escaped}\""),
                        "-e".to_string(),
                        "tell application \"Terminal\" to activate".to_string(),
                    ],
                )
            }
        }
    } else {
        match ghostty_on_path {
            Some(ghostty) => (
                ghostty.to_string_lossy().into_owned(),
                run(vec![working_directory]),
            ),
            None => ("x-terminal-emulator".to_string(), run(Vec::new())),
        }
    }
}

impl AgentThread {
    pub(crate) fn agent_lists_command(&self, name: &str) -> bool {
        self.agent_commands
            .iter()
            .any(|command| command.name == name)
    }

    pub(crate) fn omp_chooser(&self, text: &str) -> Option<OmpChooser> {
        let (typed, arguments) = parse_command(text)?;
        if self.harness != Harness::Omp || !arguments.is_empty() {
            return None;
        }
        let name = canonical_name(typed);
        match name {
            "model" | "models" => Some(OmpChooser::Models),
            "effort" => Some(OmpChooser::Effort),
            _ if self.agent_lists_command(typed) || self.agent_lists_command(name) => None,
            "agents" => Some(OmpChooser::Agents),
            "extensions" => Some(OmpChooser::Extensions),
            _ => None,
        }
    }

    /// Whether [`Self::run_omp_local_command`] runs `text`.
    pub(super) fn is_omp_local_command(&self, text: &str) -> bool {
        if self.harness != Harness::Omp {
            return false;
        }
        let Some((typed, _)) = parse_command(text) else {
            return false;
        };
        let name = canonical_name(typed);
        let known = name == "resume"
            || [FLINT_RUN_COMMANDS, APP_COMMANDS, TERMINAL_ONLY_COMMANDS]
                .into_iter()
                .flatten()
                .any(|(command, _)| *command == name);
        !self.agent_lists_command(typed) && !self.agent_lists_command(name) && known
    }

    /// Runs a command of omp's terminal that its ACP server leaves out.
    /// Returns whether `text` was one.
    pub(super) fn run_omp_local_command(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        if !self.is_omp_local_command(text) {
            return false;
        }
        let Some((typed, arguments)) = parse_command(text) else {
            return false;
        };
        let name = canonical_name(typed);
        let has_extension = self.has_flint_extension();
        match name {
            "new" => self.new_conversation(cx),
            "clear" if has_extension => {
                if self.status.is_running() {
                    self.push_notice(
                        "Wait for the current response to finish or abort it before resetting the context.",
                        false,
                    );
                } else {
                    self.clear_omp_context(text, cx);
                }
            }
            "clear" => self.new_conversation(cx),
            "fork" => self.fork_session(cx),
            "tree" | "branch" if has_extension => {
                self.omp.extension.open_tree = true;
                self.refresh_omp_tree(cx);
            }
            "btw" if has_extension => {
                if self.status.is_running() {
                    self.push_notice("The side question waits for the turn to end.", false);
                    self.omp.extension.deferred.push(text.to_string());
                } else {
                    self.ask_omp_btw(text, arguments, cx);
                }
            }
            "loop" | "queue" | "schedule" => self.run_omp_schedule_command(name, arguments, cx),
            "resume" => {
                self.push_user_entry(text.to_string());
                self.push_notice("Pick the session to resume from /resume's list.", false);
            }
            _ if APP_COMMANDS.iter().any(|(command, _)| *command == name) => {
                self.push_user_entry(text.to_string());
                if let Some((_, notice)) = APP_COMMANDS.iter().find(|(command, _)| *command == name)
                {
                    self.push_notice(*notice, false);
                }
            }
            "tree" | "branch" | "btw" => self.lead_to_terminal(text, name),
            _ if TERMINAL_ONLY_COMMANDS
                .iter()
                .any(|(command, _)| *command == name) =>
            {
                self.lead_to_terminal(text, name)
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn lead_to_terminal(&mut self, text: &str, name: &str) {
        self.push_user_entry(text.to_string());
        self.push_notice(
            format!(
                "/{name} runs only in omp's own terminal. Choose “Continue in omp's terminal” in the ⋯ menu to go on there, then pick the session back up here."
            ),
            false,
        );
        self.omp.wants_terminal = Some(name.to_string().into());
    }

    #[cfg(test)]
    pub fn set_omp_cli(&mut self, cli: Arc<dyn OmpCli>) {
        self.omp.cli = Some(cli);
    }

    /// Reads omp's roles, agent overrides and agent files again.
    pub fn refresh_omp_config(&mut self, cx: &mut Context<Self>) {
        let Some(cli) = self.omp.cli.clone() else {
            return;
        };
        self.omp.loading = true;
        self.omp.error = None;
        let project = self.directory.clone();
        self.omp._load = Some(cx.spawn(async move |this, cx| {
            let config = load_config(cli, project).await;
            this.update(cx, |this, cx| {
                this.omp.loading = false;
                match config {
                    Ok(config) => this.omp.config = Some(config),
                    Err(error) => {
                        this.omp.error =
                            Some(format!("Could not read omp's settings: {error:#}").into())
                    }
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    /// Saves a setting. omp rewrites its whole settings file each time, so
    /// one write waits for the other, and only the newest value of a setting
    /// is written.
    fn write_omp_setting(&mut self, change: OmpSettingChange, cx: &mut Context<Self>) {
        let Some(cli) = self.omp.cli.clone() else {
            return;
        };
        self.omp
            .unsaved_settings
            .retain(|queued| queued.key != change.key || queued.entry != change.entry);
        self.omp.unsaved_settings.push(change);
        if self.omp.saves_settings {
            return;
        }
        self.omp.saves_settings = true;
        self.omp.error = None;
        cx.spawn(async move |this, cx| {
            let mut failure = None;
            loop {
                let next = this.update(cx, |this, cx| {
                    if !this.omp.unsaved_settings.is_empty() {
                        return Some(this.omp.unsaved_settings.remove(0));
                    }
                    this.omp.saves_settings = false;
                    if let Some(failure) = failure.take() {
                        // What omp keeps is shown again, not what was asked.
                        this.refresh_omp_config(cx);
                        this.omp.error = Some(failure);
                    }
                    cx.notify();
                    None
                });
                let Ok(Some(change)) = next else {
                    return;
                };
                let key = change.key;
                if let Err(error) = write_omp_change(cli.clone(), change).await {
                    failure = Some(format!("Could not save {key}: {error:#}").into());
                }
            }
        })
        .detach();
    }

    /// Sets the model a role runs on, as picking it in omp's model browser
    /// does: it is saved to omp's settings, and the default role also
    /// switches this session's model.
    pub fn set_model_role(&mut self, role: &str, model: Option<String>, cx: &mut Context<Self>) {
        let Some(config) = self.omp.config.as_mut() else {
            return;
        };
        match &model {
            Some(model) => {
                config
                    .roles
                    .insert(role.to_string(), Value::String(model.clone()));
            }
            None => {
                config.roles.remove(role);
            }
        }
        self.write_omp_setting(
            OmpSettingChange {
                key: MODEL_ROLES_KEY,
                entry: role.to_string(),
                value: model.clone().map(Value::String),
            },
            cx,
        );
        if role == "default"
            && let Some(model) = model
        {
            let (model, _) = split_thinking(&model);
            if let Some(option) = self.option(super::OptionCategory::Model) {
                let option_id = option.id.to_string();
                self.set_option(&option_id, model.to_string().into(), cx);
            }
        }
        cx.notify();
    }

    /// Sets the model one of the task tool's agents runs on, as omp's agents
    /// hub does.
    pub fn set_agent_model(&mut self, agent: &str, model: Option<String>, cx: &mut Context<Self>) {
        let Some(config) = self.omp.config.as_mut() else {
            return;
        };
        match &model {
            Some(model) => {
                config
                    .agent_models
                    .insert(agent.to_string(), Value::String(model.clone()));
            }
            None => {
                config.agent_models.remove(agent);
            }
        }
        self.write_omp_setting(
            OmpSettingChange {
                key: AGENT_MODELS_KEY,
                entry: agent.to_string(),
                value: model.map(Value::String),
            },
            cx,
        );
        cx.notify();
    }

    pub fn set_agent_enabled(&mut self, agent: &str, enabled: bool, cx: &mut Context<Self>) {
        let Some(config) = self.omp.config.as_mut() else {
            return;
        };
        config.disabled_agents.retain(|disabled| disabled != agent);
        if !enabled {
            config.disabled_agents.push(agent.to_string());
        }
        self.write_omp_setting(
            OmpSettingChange {
                key: DISABLED_AGENTS_KEY,
                entry: agent.to_string(),
                value: Some(Value::Bool(enabled)),
            },
            cx,
        );
        cx.notify();
    }

    /// Lists omp's extensions, as its `/extensions` dashboard does.
    pub fn refresh_omp_extensions(&mut self, cx: &mut Context<Self>) {
        let Some(connection) = &self.connection else {
            return;
        };
        let response =
            connection.request::<_, Value>(EXTENSIONS_METHOD, json!({"cwd": self.directory}));
        cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| {
                match response {
                    Ok(response) => this.omp.extensions = Some(parse_extensions(&response)),
                    Err(error) => {
                        this.omp.error =
                            Some(format!("Could not list omp's extensions: {error:#}").into())
                    }
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    /// Turns every extension of one provider on or off, as the dashboard's
    /// provider switch does.
    pub fn toggle_omp_provider(&mut self, provider: &str, enabled: bool, cx: &mut Context<Self>) {
        let Some(connection) = &self.connection else {
            return;
        };
        let response = connection.request::<_, Value>(
            EXTENSIONS_TOGGLE_METHOD,
            json!({"providerId": provider, "enabled": enabled}),
        );
        let provider = provider.to_string();
        cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| {
                if let Err(error) = response {
                    this.omp.error = Some(format!("Could not switch {provider}: {error:#}").into());
                }
                this.refresh_omp_extensions(cx);
            })
            .log_err();
        })
        .detach();
    }

    /// Runs one of omp's builtin commands, the same as typing it.
    pub fn run_omp_command(&mut self, command: &str, cx: &mut Context<Self>) {
        self.send(command.to_string(), cx);
    }

    /// Goes on in a copy of the session, as omp's `/fork` does: the copy has
    /// the whole conversation, and the original stays as it was, to resume
    /// later.
    pub fn fork_session(&mut self, cx: &mut Context<Self>) {
        if self.status.is_running() {
            self.push_notice("Stop the running turn before forking the session.", false);
            cx.notify();
            return;
        }
        let (Some(connection), Some(session_id)) = (&self.connection, &self.session_id) else {
            return;
        };
        let response = connection.request::<_, Value>(
            "session/fork",
            json!({
                "sessionId": session_id.0.as_ref(),
                "cwd": self.directory,
                "mcpServers": [],
            }),
        );
        let loading = self.begin_loading(Loading::Fork, cx);
        cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| {
                let fork = response.and_then(|response| {
                    let id = response
                        .get("sessionId")
                        .and_then(Value::as_str)
                        .context("the fork has no session id")?
                        .to_string();
                    let options = response
                        .get("configOptions")
                        .cloned()
                        .map(serde_json::from_value::<Vec<schema::SessionConfigOption>>)
                        .transpose()
                        .context("reading the fork's options")?;
                    anyhow::Ok((schema::SessionId::new(id), options))
                });
                if this.loading_id != loading {
                    if let Ok((id, _)) = fork
                        && this.features.close
                    {
                        this.close_session(id, cx);
                    }
                    return;
                }
                match fork {
                    Ok((id, options)) => {
                        this.session_id = Some(id);
                        this.pending_choices.clear();
                        if let Some(options) = options {
                            this.replace_config_options(&options);
                        }
                        this.push_notice(
                            "Forked: this is a copy of the session. The original stays as it was.",
                            false,
                        );
                        this.finish_loading(LoadingEnd::Opened, cx);
                    }
                    Err(error) => this.finish_loading(
                        LoadingEnd::Failed(format!("Could not fork the session: {error:#}").into()),
                        cx,
                    ),
                }
            })
            .log_err();
        })
        .detach();
    }

    /// The command line that continues this session in omp's terminal.
    pub fn omp_terminal_command_line(&self, command: &AgentCommand) -> Option<Vec<String>> {
        let session_id = self.session_id.as_ref()?;
        Some(vec![
            command.program.to_string_lossy().into_owned(),
            "--resume".to_string(),
            session_id.0.to_string(),
        ])
    }

    /// Leaves the session to omp's terminal, for what only the terminal
    /// does: the ACP server lets go of it first, so the two do not write to
    /// it at once. Resuming it here picks it back up.
    pub fn continue_in_terminal(&mut self, cx: &mut Context<Self>) -> Option<Vec<String>> {
        if self.status.is_running() {
            return None;
        }
        let command_line = self.omp_terminal_command_line(&self.agent_command)?;
        if let Some(session_id) = self.session_id.clone() {
            self.close_session(session_id, cx);
        }
        self.omp.in_terminal = true;
        self.omp.wants_terminal = None;
        self.push_notice(
            "Continued in omp's terminal. Pick it back up here to go on in Flint.",
            false,
        );
        cx.notify();
        Some(command_line)
    }

    /// Picks the session back up after it went on in the terminal: omp
    /// replays it, with what was done there.
    pub fn pick_up_from_terminal(&mut self, cx: &mut Context<Self>) {
        self.refresh_omp_config(cx);
        let Some(session_id) = self.session_id.clone() else {
            return;
        };
        let can_load = self.features.load || self.features.resume;
        if self.status.is_running() || !can_load || self.connection.is_none() {
            self.push_notice(
                "Could not pick up the session because this agent cannot resume sessions.",
                true,
            );
            cx.notify();
            return;
        }
        self.load_session(
            super::sessions::PastSession {
                id: session_id.0.to_string().into(),
                cwd: self.directory.clone(),
                title: Some(self.title.clone()),
                updated_at: None,
            },
            true,
            super::SessionChange::Switched,
            cx,
        );
    }
}

pub mod extension;
#[cfg(test)]
pub(crate) mod fixtures;
pub mod scheduling;
#[cfg(test)]
pub(crate) mod tests;
