//! What a tool call shows: its line in the transcript, and the body under it once it is opened.
//! Both are worked out once per change of the call, the body only while it is open.

use std::{
    cell::RefCell,
    collections::{HashMap, hash_map::Entry},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
use agent_image::AgentImage;
use gpui::{AnyElement, WeakEntity};
use markdown::Markdown;
use ui::{DiffStat, Tooltip, prelude::*};
use util::paths::PathWithPosition;

use super::{
    child_session_view::{SubagentState, subagent_name},
    code_blocks::{
        CommandTexts, MAX_SHOWN_LINES, PreparedDiff, PreparedLines, PreparedOutput, render_command,
        render_diff_card, render_lines, render_output,
    },
    format::{format_duration, one_line, relative_path, tool_label, total_counts_if_known},
    kiro_tools::{
        KiroToolKind, KiroToolView, clean_kiro_command_output, kiro_fallback_label,
        kiro_tool_has_details, kiro_tool_view,
    },
    links, omp_tools,
    pictures::render_pictures,
    timeline::Timeline,
};
use crate::{
    harness::Harness,
    inspector::file_icon,
    thread::{
        ComputedDiff, Subagent, SubagentStatus, ToolEntry, ToolFailure, ToolOutput,
        command_summary::{cut_to, untitled_command},
        omp::{Answer, OmpToolBody, Source, TodoPhase},
    },
};

/// How many lines of a file or a search an omp tool shows before it cuts them.
const MAX_OMP_LINES: usize = 80;
const MAX_REASON_CHARS: usize = 80;

/// Whose way of reading a tool call is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToolLook {
    Plain,
    Kiro,
    Omp,
}

impl ToolLook {
    pub(super) fn of(harness: Harness) -> Self {
        match harness {
            Harness::ClaudeCode | Harness::Codex => Self::Plain,
            Harness::KiroCli => Self::Kiro,
            Harness::Omp => Self::Omp,
        }
    }
}

/// The line of a tool call.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ToolSummary {
    pub(super) label: SharedString,
    pub(super) detail: Option<SharedString>,
    /// Lines added and removed, when the call changed files.
    pub(super) counts: Option<(usize, usize)>,
    /// Whether there is a body to open.
    pub(super) expandable: bool,
    /// The file the call is about, when it is about a single one.
    pub(super) location: Option<PathWithPosition>,
    /// Whether the label is the command itself, which is set in the code font.
    pub(super) command: bool,
}

/// One part of a tool call's body, ready to draw.
#[derive(Debug, Clone)]
pub(super) enum ToolSection {
    Diff {
        /// Which file changed, when the call's line does not say it.
        path: Option<PathBuf>,
        diff: Rc<PreparedDiff>,
        counts: Option<(usize, usize)>,
    },
    Output(PreparedOutput),
    Command {
        selector: &'static str,
        command: SharedString,
        output: Option<PreparedOutput>,
    },
    Lines {
        selector: &'static str,
        lines: PreparedLines,
    },
    Todo(Vec<TodoPhase>),
    Answers(Vec<Answer>),
    Sources(Vec<Source>),
    Subagents(Rc<Vec<omp_tools::PlannedSubagent>>),
    Pictures(Vec<AgentImage>),
}

impl ToolSection {
    pub(super) fn shows_call(&self) -> bool {
        match self {
            Self::Command { .. } | Self::Diff { .. } | Self::Subagents(_) => true,
            Self::Output(_)
            | Self::Lines { .. }
            | Self::Todo(_)
            | Self::Answers(_)
            | Self::Sources(_)
            | Self::Pictures(_) => false,
        }
    }
}

fn summarize(look: ToolLook, tool: &ToolEntry) -> ToolSummary {
    let mut summary = summary_in(look, tool);
    if tool.status == ToolCallStatus::Failed {
        summary.detail = match tool.failure {
            Some(ToolFailure::Cancelled | ToolFailure::StoppedBeforeAllowed) => {
                Some("Stopped".into())
            }
            Some(ToolFailure::Denied) => Some("Denied".into()),
            None => summary.detail.or_else(|| failure_reason(look, tool)),
        };
    }
    if let Some(detail) = &summary.detail {
        summary.detail = Some(plain_duration(detail));
    }
    if tool.kind == ToolKind::Execute
        && let Some(command) = summary.label.strip_prefix("$ ")
    {
        summary.label = command.to_string().into();
        summary.command = true;
    }
    if tool.kind == ToolKind::Search {
        summary.label = quoted_search(&summary.label, tool);
    }
    summary
}

/// omp's `took 174.00s` as the other times are written.
fn plain_duration(detail: &SharedString) -> SharedString {
    let Some(rest) = detail.strip_prefix("took ") else {
        return detail.clone();
    };
    let (time, more) = rest.split_at(rest.find(" · ").unwrap_or(rest.len()));
    let long = time
        .strip_suffix('s')
        .and_then(|seconds| seconds.parse::<f64>().ok())
        .filter(|seconds| *seconds >= 60.);
    match long {
        Some(seconds) => format!(
            "{}{more}",
            format_duration(Duration::from_secs_f64(seconds))
        ),
        None => format!("{time}{more}"),
    }
    .into()
}

/// Puts the text searched for in quotes where the label says it bare.
fn quoted_search(label: &SharedString, tool: &ToolEntry) -> SharedString {
    let pattern = tool.raw_input.as_ref().and_then(|input| {
        ["pattern", "query"]
            .iter()
            .find_map(|name| input.get(name)?.as_str())
    });
    let Some(pattern) = pattern.filter(|pattern| !pattern.is_empty()) else {
        return label.clone();
    };
    match label.split_once(&format!(" for {pattern}")) {
        Some((before, after)) if after.is_empty() || after.starts_with(' ') => {
            format!("{before} for “{pattern}”{after}").into()
        }
        _ => label.clone(),
    }
}

fn failure_reason(look: ToolLook, tool: &ToolEntry) -> Option<SharedString> {
    let output = shown_output(tool)?;
    let cleaned = (look == ToolLook::Kiro).then(|| clean_kiro_command_output(output));
    let output = cleaned.as_deref().unwrap_or(output);
    let reason = crate::thread::claude::exit_failure(output)
        .map(ToOwned::to_owned)
        .or_else(|| {
            output
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty() && !line.starts_with("```"))
                .map(ToOwned::to_owned)
        })?;
    Some(cut_to(reason, MAX_REASON_CHARS).into())
}

fn summary_in(look: ToolLook, tool: &ToolEntry) -> ToolSummary {
    let counts = if tool.diffs.is_empty() {
        None
    } else {
        total_counts_if_known(&tool.diffs)
    };
    let has_plain_body =
        !tool.diffs.is_empty() || !tool.images.is_empty() || shown_output(tool).is_some();
    let location = single_location(tool);
    let plain = |label: SharedString| ToolSummary {
        label,
        detail: None,
        counts,
        expandable: has_plain_body || untitled_command(tool).is_some(),
        location: location.clone(),
        command: false,
    };
    match look {
        ToolLook::Plain => plain(tool_label(tool)),
        ToolLook::Kiro => match kiro_tool_view(tool) {
            Some(view) => ToolSummary {
                expandable: has_plain_body || kiro_tool_has_details(&view, tool),
                label: view.label,
                detail: view.summary,
                counts,
                location,
                command: false,
            },
            None => plain(kiro_fallback_label(tool)),
        },
        ToolLook::Omp => match crate::thread::omp::tool_header(tool) {
            Some(header) => ToolSummary {
                expandable: has_plain_body || header.has_body,
                label: header.label,
                detail: header.summary,
                counts,
                location,
                command: false,
            },
            None => plain(tool_label(tool)),
        },
    }
}

fn single_location(tool: &ToolEntry) -> Option<PathWithPosition> {
    // A command says where it runs, which is not what its line reads like.
    if tool.kind == ToolKind::Execute {
        return None;
    }
    let mut paths = tool
        .paths
        .iter()
        .chain(tool.diffs.iter().map(|diff| &diff.file.path));
    let first = paths.next()?;
    paths.all(|path| path == first).then(|| PathWithPosition {
        path: first.clone(),
        row: tool.line,
        column: None,
    })
}

fn shown_output(tool: &ToolEntry) -> Option<&SharedString> {
    tool.output
        .as_ref()
        .and_then(ToolOutput::as_ref)
        .filter(|output| !output.trim().is_empty() && !repeats_command(tool, output))
}

fn repeats_command(tool: &ToolEntry, output: &str) -> bool {
    let command = tool
        .raw_input
        .as_ref()
        .and_then(|input| input.get("command"))
        .and_then(serde_json::Value::as_str);
    command.is_some_and(|command| echoes_command(command, output))
}

fn echoes_command(command: &str, output: &str) -> bool {
    output.trim().strip_prefix("$ ").map(str::trim) == Some(command.trim())
}

pub(super) fn tool_sections(look: ToolLook, tool: &ToolEntry) -> Vec<ToolSection> {
    let special = match look {
        ToolLook::Plain => None,
        ToolLook::Kiro => kiro_tool_view(tool).map(|view| kiro_sections(view, tool)),
        ToolLook::Omp => crate::thread::omp::tool_view(tool)
            .and_then(|view| omp_section(view.body))
            .map(|section| vec![section]),
    };
    let sections = special.unwrap_or_else(|| match untitled_command(tool) {
        Some(command) => std::iter::once(command_section(&command, tool))
            .chain(diff_sections(tool))
            .collect(),
        None => diff_sections(tool).chain(output_section(tool)).collect(),
    });
    let mut sections = without_redundant_edit_output(sections, tool);
    let planned = (look == ToolLook::Omp).then(|| tool.reading(omp_tools::planned_subagents));
    if let Some(planned) = planned.filter(|planned| !planned.is_empty()) {
        sections.push(ToolSection::Subagents(planned));
    }
    if !tool.images.is_empty() {
        sections.push(ToolSection::Pictures(tool.images.clone()));
    }
    sections
}

fn command_section(command: &str, tool: &ToolEntry) -> ToolSection {
    ToolSection::Command {
        selector: "tool-command",
        command: command.to_string().into(),
        output: shown_output(tool)
            .map(|output| PreparedOutput::new(output.clone(), MAX_SHOWN_LINES)),
    }
}

fn diff_sections(tool: &ToolEntry) -> impl Iterator<Item = ToolSection> {
    let names_files = tool.diffs.len() > 1 || tool.status != ToolCallStatus::Completed;
    tool.diffs.iter().map(move |diff| ToolSection::Diff {
        path: names_files.then(|| diff.file.path.clone()),
        diff: PreparedDiff::with_file(diff.lines.clone(), diff.file.clone(), diff.place),
        counts: total_counts_if_known(std::slice::from_ref(diff)),
    })
}

fn without_redundant_edit_output(sections: Vec<ToolSection>, tool: &ToolEntry) -> Vec<ToolSection> {
    if tool.diffs.is_empty() {
        return sections;
    }
    let Some(output) = shown_output(tool).map(SharedString::as_str) else {
        return sections;
    };
    let redundant = tool.diffs.iter().any(|diff| {
        repeats_new_content(output, diff)
            || (tool.status == ToolCallStatus::Completed && only_names_the_file(output, diff))
    });
    if !redundant {
        return sections;
    }
    sections
        .into_iter()
        .filter(|section| !matches!(section, ToolSection::Output(_)))
        .collect()
}

fn only_names_the_file(output: &str, diff: &ComputedDiff) -> bool {
    const WORDS_BESIDE_THE_NAME: usize = 8;
    let output = output.trim();
    let Some(name) = diff.file.path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let lower = output.to_ascii_lowercase();
    output.lines().count() == 1
        && output.contains(name)
        && output.split_whitespace().count() <= WORDS_BESIDE_THE_NAME
        && !["fail", "error", "warn", "not "]
            .iter()
            .any(|problem| lower.contains(problem))
}

fn repeats_new_content(output: &str, diff: &ComputedDiff) -> bool {
    let new_text = diff.file.new_text.replace("\r\n", "\n");
    let expected = new_text.trim();
    if expected.is_empty() {
        return false;
    }
    let output = output.replace("\r\n", "\n");
    output.trim() == expected
        || content_without_line_numbers(&output) == expected
        || shows_only_numbered_lines_of(&output, &new_text)
}

fn shows_only_numbered_lines_of(output: &str, new_text: &str) -> bool {
    let new_lines = new_text.lines().collect::<Vec<_>>();
    let mut shown = lines_below_header(output.trim_matches('\n')).peekable();
    shown.peek().is_some()
        && shown.all(|line| {
            split_line_number(line).is_some_and(|(number, content)| {
                number.checked_sub(1).and_then(|index| new_lines.get(index)) == Some(&content)
            })
        })
}

fn lines_below_header(output: &str) -> impl Iterator<Item = &str> {
    let has_header = output.lines().next().is_some_and(|line| {
        let trimmed = line.trim();
        trimmed.starts_with('[') && trimmed.ends_with(']')
    });
    output.lines().skip(usize::from(has_header))
}

fn content_without_line_numbers(output: &str) -> String {
    lines_below_header(output)
        .map(|line| split_line_number(line).map_or(line, |(_, content)| content))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn split_line_number(line: &str) -> Option<(usize, &str)> {
    let line = line.trim_start();
    if let Some((prefix, content)) = line.split_once(':')
        && let Some(number) = line_number(prefix)
    {
        return Some((number, content));
    }
    let (prefix, content) = line.split_once('|')?;
    let number = line_number(prefix.trim())?;
    Some((number, content.strip_prefix(' ').unwrap_or(content)))
}

fn line_number(text: &str) -> Option<usize> {
    if !text.chars().all(|character| character.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn output_section(tool: &ToolEntry) -> Option<ToolSection> {
    let output = shown_output(tool)?.clone();
    Some(ToolSection::Output(PreparedOutput::new(
        output,
        MAX_SHOWN_LINES,
    )))
}

fn kiro_sections(view: KiroToolView, tool: &ToolEntry) -> Vec<ToolSection> {
    let numbered = |lines: Vec<String>, start: usize| {
        PreparedLines::new(
            lines.into_iter().enumerate().map(|(offset, line)| {
                (
                    Some(start.saturating_add(offset) as u64),
                    SharedString::from(line),
                )
            }),
            MAX_SHOWN_LINES,
            "lines",
        )
    };
    let mut sections = Vec::new();
    match view.kind {
        KiroToolKind::Command => {
            sections.extend(view.command.map(|command| {
                ToolSection::Command {
                    selector: "kiro-command-body",
                    command: command.into(),
                    output: view
                        .output
                        .map(|output| PreparedOutput::new(output.into(), MAX_SHOWN_LINES)),
                }
            }));
            sections.extend(diff_sections(tool));
        }
        KiroToolKind::Read => {
            if !view.lines.is_empty() {
                sections.push(ToolSection::Lines {
                    selector: "kiro-read-body",
                    lines: numbered(view.lines, view.line_start),
                });
            }
            sections.extend(diff_sections(tool));
        }
        KiroToolKind::Write | KiroToolKind::Edit => {
            sections.extend(diff_sections(tool));
            if tool.diffs.is_empty()
                && let Some(text) = view.text
            {
                sections.push(ToolSection::Lines {
                    selector: "kiro-write-body",
                    lines: numbered(text.lines().map(str::to_string).collect(), 1),
                });
            }
            sections.extend(output_section(tool));
        }
    }
    sections
}

fn omp_section(body: OmpToolBody) -> Option<ToolSection> {
    Some(match body {
        OmpToolBody::Default => return None,
        OmpToolBody::Command { command, output } => {
            let output = output.filter(|output| !echoes_command(command.as_str(), output.as_str()));
            ToolSection::Command {
                selector: "omp-command",
                command,
                output: output.map(|output| PreparedOutput::new(output, MAX_OMP_LINES)),
            }
        }
        OmpToolBody::Lines(lines) => ToolSection::Lines {
            selector: "omp-lines",
            lines: PreparedLines::new(
                lines.into_iter().map(|line| (line.number, line.text)),
                MAX_OMP_LINES,
                "lines",
            ),
        },
        OmpToolBody::Files(files) => ToolSection::Lines {
            selector: "omp-files",
            lines: PreparedLines::new(
                files.into_iter().map(|file| (None, file)),
                MAX_OMP_LINES,
                "files",
            ),
        },
        OmpToolBody::Todo(phases) => ToolSection::Todo(phases),
        OmpToolBody::Answers(answers) => ToolSection::Answers(answers),
        OmpToolBody::Sources(sources) => ToolSection::Sources(sources),
    })
}

fn render_file_name(
    id: &str,
    path: &Path,
    directory: &Path,
    counts: Option<(usize, usize)>,
    cx: &App,
) -> AnyElement {
    let file = PathWithPosition::from_path(directory.join(path));
    let project = directory.to_path_buf();
    let selector = format!("{id}-file");
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let folder = path
        .parent()
        .map(|parent| relative_path(parent, directory))
        .filter(|folder| !folder.is_empty());
    h_flex()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector)
        .w_full()
        .min_w_0()
        .h(px(28.))
        .gap(px(8.))
        .items_center()
        .cursor_pointer()
        .tooltip(Tooltip::text("Open File"))
        .on_click(move |_, window, cx| {
            links::open_file(file.clone(), Some(project.clone()), window, cx)
        })
        .child(file_icon(path, cx))
        .child(
            div()
                .min_w_0()
                .hover(|style| style.underline())
                .child(Label::new(name).size(LabelSize::Default).truncate()),
        )
        .when_some(folder, |this, folder| {
            this.child(
                Label::new(folder)
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .truncate(),
            )
        })
        .when_some(counts, |this, (added, removed)| {
            this.child(DiffStat::new(
                SharedString::from(format!("{id}-counts")),
                added,
                removed,
            ))
        })
        .into_any_element()
}

/// The longest command a line of the steps shows whole.
const MAX_TITLE_COMMAND_CHARS: usize = 80;

pub(super) fn tool_running(tool: &ToolEntry) -> bool {
    tool.background
        || matches!(
            tool.status,
            ToolCallStatus::Pending | ToolCallStatus::InProgress
        )
}

/// The Markdown of a body's command and output, when ⌘F searches them.
#[derive(Clone)]
pub(super) struct BodyTexts {
    pub(super) command: Option<gpui::Entity<Markdown>>,
    pub(super) output: Option<gpui::Entity<Markdown>>,
}

/// Draws a body that ⌘F does not search.
pub(super) fn render_sections(
    prefix: &str,
    sections: &[ToolSection],
    directory: &Path,
    title: Option<&str>,
    running: bool,
    scroll_outputs: bool,
    timeline: Option<&WeakEntity<Timeline>>,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    render_sections_with_texts(
        prefix,
        sections,
        directory,
        title,
        None,
        running,
        scroll_outputs,
        timeline,
        window,
        cx,
    )
}

/// Draws a body; `prefix` tells the parts of one body from those of every other. The paths in it
/// are shown and opened from `directory`. A command that `title` above the body already says
/// whole is not said again.
pub(super) fn render_sections_with_texts(
    prefix: &str,
    sections: &[ToolSection],
    directory: &Path,
    title: Option<&str>,
    texts: Option<&BodyTexts>,
    running: bool,
    scroll_outputs: bool,
    timeline: Option<&WeakEntity<Timeline>>,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    sections
        .iter()
        .enumerate()
        .filter(|(_, section)| {
            !matches!(section, ToolSection::Command { command, output: None, .. }
                if is_said_by(title, command))
        })
        .map(|(index, section)| {
            let id = format!("{prefix}-{index}");
            match section {
                ToolSection::Diff {
                    path: None,
                    diff,
                    counts: _,
                } => render_diff_card(id, diff, window, cx),
                ToolSection::Diff {
                    path: Some(path),
                    diff,
                    counts,
                } => v_flex()
                    .w_full()
                    .min_w_0()
                    .gap(px(4.))
                    .child(render_file_name(&id, path, directory, *counts, cx))
                    .child(render_diff_card(id, diff, window, cx))
                    .into_any_element(),
                ToolSection::Output(output) => render_output(
                    id,
                    output,
                    texts.and_then(|texts| texts.output.clone()),
                    running,
                    scroll_outputs,
                    cx,
                ),
                ToolSection::Command {
                    selector,
                    command,
                    output,
                } => {
                    let said_by_title = is_said_by(title, command);
                    let command_texts = texts.map(|texts| CommandTexts {
                        command: (!said_by_title).then(|| texts.command.clone()).flatten(),
                        output: texts.output.clone(),
                    });
                    render_command(
                        id,
                        selector,
                        command,
                        !said_by_title,
                        output.as_ref(),
                        command_texts.as_ref(),
                        running,
                        scroll_outputs,
                        cx,
                    )
                }
                ToolSection::Lines { selector, lines } => render_lines(id, selector, lines, cx),
                ToolSection::Todo(phases) => omp_tools::render_todo(phases, cx),
                ToolSection::Answers(answers) => omp_tools::render_answers(answers),
                ToolSection::Sources(sources) => {
                    omp_tools::render_sources(&id, sources, directory, timeline)
                }
                ToolSection::Subagents(subagents) => {
                    omp_tools::render_planned_subagents(&id, subagents, cx)
                }
                ToolSection::Pictures(images) => render_pictures(&id, images),
            }
        })
        .collect()
}

pub(super) fn is_said_by(title: Option<&str>, command: &str) -> bool {
    let command = command.trim();
    title == Some(command) && command.chars().count() <= MAX_TITLE_COMMAND_CHARS
}

/// A tool call as last worked out.
#[derive(Clone)]
pub(super) struct PreparedTool {
    pub(super) summary: Rc<ToolSummary>,
    pub(super) subagents: Rc<Vec<Subagent>>,
    /// The body; `None` while it is closed.
    pub(super) sections: Option<Rc<[ToolSection]>>,
}

fn started_subagents_summary(subagents: &[Subagent]) -> ToolSummary {
    let total = subagents.len();
    let noun = if total == 1 { "subagent" } else { "subagents" };
    let names = subagents
        .iter()
        .map(|subagent| subagent_name(subagent).to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let done = subagents
        .iter()
        .filter(|subagent| !SubagentState::of_subagent(subagent.status).is_running())
        .count();
    let failed = subagents
        .iter()
        .filter(|subagent| subagent.status == SubagentStatus::Failed)
        .count();
    let mut detail = format!("{done} of {total} done");
    if failed > 0 {
        detail.push_str(&format!(" · {failed} failed"));
    }
    ToolSummary {
        label: format!("Started {total} {noun}: {names}").into(),
        detail: Some(detail.into()),
        counts: None,
        expandable: false,
        location: None,
        command: false,
    }
}

/// The tool a prepared call belongs to: one of the session's own, or of a child session.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct ToolKey {
    pub(super) child_session: Option<SharedString>,
    pub(super) tool: SharedString,
}

struct CachedTool {
    /// A reading of the tool, which is another one once the tool changed.
    version: Rc<ToolVersion>,
    prepared: PreparedTool,
}

struct ToolVersion;

impl CachedTool {
    fn new(look: ToolLook, tool: &ToolEntry, version: Rc<ToolVersion>) -> Self {
        let subagents = tool.reading(ToolEntry::subagents);
        let mut summary = if subagents.is_empty() {
            summarize(look, tool)
        } else {
            started_subagents_summary(&subagents)
        };
        if tool.background {
            summary.detail = Some(SharedString::new_static("Running in the background"));
        }
        summary.label = one_line(summary.label);
        Self {
            version,
            prepared: PreparedTool {
                summary: Rc::new(summary),
                subagents,
                sections: None,
            },
        }
    }
}

/// The tool calls shown so far. A call is worked out again only once it changed.
#[derive(Default)]
pub(super) struct ToolCache {
    tools: RefCell<HashMap<ToolKey, CachedTool>>,
}

impl ToolCache {
    /// Forgets the calls of the session that `is_present` does not know any more.
    pub(super) fn retain(&mut self, is_present: impl Fn(&SharedString) -> bool) {
        self.tools
            .get_mut()
            .retain(|key, _| key.child_session.is_some() || is_present(&key.tool));
    }

    pub(super) fn prepare(
        &self,
        child_session: Option<&SharedString>,
        look: ToolLook,
        tool: &ToolEntry,
        with_body: bool,
    ) -> PreparedTool {
        let key = ToolKey {
            child_session: child_session.cloned(),
            tool: tool.id.clone(),
        };
        let version = tool.reading(|_| ToolVersion);
        let mut tools = self.tools.borrow_mut();
        let cached = match tools.entry(key) {
            Entry::Occupied(cached) => {
                let cached = cached.into_mut();
                if !Rc::ptr_eq(&cached.version, &version) {
                    *cached = CachedTool::new(look, tool, version);
                }
                cached
            }
            Entry::Vacant(slot) => slot.insert(CachedTool::new(look, tool, version)),
        };
        if !with_body {
            cached.prepared.sections = None;
        } else if cached.prepared.sections.is_none() {
            cached.prepared.sections = Some(tool_sections(look, tool).into());
        }
        cached.prepared.clone()
    }

    #[cfg(test)]
    pub(super) fn open_bodies(&self) -> usize {
        self.tools
            .borrow()
            .values()
            .filter(|cached| cached.prepared.sections.is_some())
            .count()
    }
}
