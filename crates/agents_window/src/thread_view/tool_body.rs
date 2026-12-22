//! What a tool call shows: its line in the transcript, and the body under it once it is opened.
//! Both are worked out once per change of the call, the body only while it is open.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, hash_map::Entry},
    hash::{DefaultHasher, Hash as _, Hasher as _},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use agent_client_protocol_schema::v1::ToolKind;
use gpui::AnyElement;
use ui::{Tooltip, prelude::*};
use util::paths::PathWithPosition;

use super::{
    code_blocks::{
        MAX_SHOWN_LINES, PreparedDiff, PreparedLines, PreparedOutput, render_command,
        render_diff_card, render_lines, render_output,
    },
    format::{relative_path, tool_label, total_counts},
    kiro_tools::{
        KiroToolKind, KiroToolView, kiro_fallback_label, kiro_tool_has_details, kiro_tool_view,
    },
    links, omp_tools,
};
use crate::{
    harness::Harness,
    thread::{
        Subagent, ToolEntry,
        omp::{Answer, OmpToolBody, Source, TodoPhase},
    },
};

/// How many lines of a file or a search an omp tool shows before it cuts them.
const MAX_OMP_LINES: usize = 80;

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
    pub(super) location: Option<PathBuf>,
}

/// One part of a tool call's body, ready to draw.
#[derive(Debug, Clone)]
pub(super) enum ToolSection {
    Diff {
        /// Which file changed, when the call's line does not say it.
        path: Option<PathBuf>,
        diff: Rc<PreparedDiff>,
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
}

fn summarize(look: ToolLook, tool: &ToolEntry) -> ToolSummary {
    let counts = (!tool.diffs.is_empty()).then(|| total_counts(&tool.diffs));
    let has_plain_body = !tool.diffs.is_empty() || shown_output(tool).is_some();
    let location = single_location(tool);
    let plain = |label: SharedString| ToolSummary {
        label,
        detail: None,
        counts,
        expandable: has_plain_body,
        location: location.clone(),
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
            },
            None => plain(kiro_fallback_label(tool)),
        },
        ToolLook::Omp => match crate::thread::omp::tool_view(tool) {
            Some(view) => ToolSummary {
                expandable: has_plain_body || view.body != OmpToolBody::Default,
                label: view.label,
                detail: view.summary,
                counts,
                location,
            },
            None => plain(tool_label(tool)),
        },
    }
}

fn single_location(tool: &ToolEntry) -> Option<PathBuf> {
    // A command says where it runs, which is not what its line reads like.
    if tool.kind == ToolKind::Execute {
        return None;
    }
    let mut paths = tool
        .paths
        .iter()
        .chain(tool.diffs.iter().map(|diff| &diff.file.path));
    let first = paths.next()?;
    paths.all(|path| path == first).then(|| first.clone())
}

fn shown_output(tool: &ToolEntry) -> Option<&SharedString> {
    tool.output
        .as_ref()
        .filter(|output| !output.trim().is_empty())
}

pub(super) fn tool_sections(look: ToolLook, tool: &ToolEntry) -> Vec<ToolSection> {
    let special = match look {
        ToolLook::Plain => None,
        ToolLook::Kiro => kiro_tool_view(tool).map(|view| kiro_sections(view, tool)),
        ToolLook::Omp => crate::thread::omp::tool_view(tool)
            .and_then(|view| omp_section(view.body))
            .map(|section| vec![section]),
    };
    special.unwrap_or_else(|| diff_sections(tool).chain(output_section(tool)).collect())
}

fn diff_sections(tool: &ToolEntry) -> impl Iterator<Item = ToolSection> {
    let names_files = tool.diffs.len() > 1;
    tool.diffs.iter().map(move |diff| ToolSection::Diff {
        path: names_files.then(|| diff.file.path.clone()),
        diff: PreparedDiff::new(diff.lines.clone()),
    })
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
        OmpToolBody::Command { command, output } => ToolSection::Command {
            selector: "omp-command",
            command,
            output: output.map(|output| PreparedOutput::new(output, MAX_OMP_LINES)),
        },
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

fn render_file_name(id: &str, path: &Path, directory: &Path) -> AnyElement {
    let file = PathWithPosition::from_path(directory.join(path));
    let selector = format!("{id}-file");
    h_flex()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector)
        .min_w_0()
        .cursor_pointer()
        .hover(|style| style.underline())
        .tooltip(Tooltip::text("Open File"))
        .on_click(move |_, window, cx| links::open_file(file.clone(), window, cx))
        .child(
            Label::new(relative_path(path, directory))
                .size(LabelSize::Small)
                .color(Color::Muted)
                .truncate(),
        )
        .into_any_element()
}

/// Draws a body; `prefix` tells the parts of one body from those of every other. The paths in it
/// are shown and opened from `directory`.
pub(super) fn render_sections(
    prefix: &str,
    sections: &[ToolSection],
    directory: &Path,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    sections
        .iter()
        .enumerate()
        .map(|(index, section)| {
            let id = format!("{prefix}-{index}");
            match section {
                ToolSection::Diff { path: None, diff } => render_diff_card(id, diff, window, cx),
                ToolSection::Diff {
                    path: Some(path),
                    diff,
                } => v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .child(render_file_name(&id, path, directory))
                    .child(render_diff_card(id, diff, window, cx))
                    .into_any_element(),
                ToolSection::Output(output) => render_output(id, output, cx),
                ToolSection::Command {
                    selector,
                    command,
                    output,
                } => render_command(id, selector, command, output.as_ref(), cx),
                ToolSection::Lines { selector, lines } => render_lines(id, selector, lines, cx),
                ToolSection::Todo(phases) => omp_tools::render_todo(phases, cx),
                ToolSection::Answers(answers) => omp_tools::render_answers(answers),
                ToolSection::Sources(sources) => omp_tools::render_sources(&id, sources),
            }
        })
        .collect()
}

/// A tool call as last worked out.
#[derive(Clone)]
pub(super) struct PreparedTool {
    pub(super) summary: Rc<ToolSummary>,
    pub(super) subagents: Rc<[PreparedSubagent]>,
    /// The body; `None` while it is closed.
    pub(super) sections: Option<Rc<[ToolSection]>>,
}

#[derive(Debug, Clone)]
pub(super) struct PreparedSubagent {
    pub(super) subagent: Subagent,
    pub(super) output: Option<PreparedOutput>,
}

/// The tool a prepared call belongs to: one of the session's own, or of a child session.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct ToolKey {
    pub(super) child_session: Option<SharedString>,
    pub(super) tool: SharedString,
}

struct CachedTool {
    fingerprint: u64,
    /// The thread's revision the fingerprint was last taken at.
    checked_at: usize,
    prepared: PreparedTool,
}

impl CachedTool {
    fn new(look: ToolLook, tool: &ToolEntry, fingerprint: u64, checked_at: usize) -> Self {
        let subagents = tool
            .subagents()
            .into_iter()
            .map(|mut subagent| PreparedSubagent {
                output: subagent
                    .output
                    .take()
                    .filter(|output| !output.trim().is_empty())
                    .map(|output| PreparedOutput::new(output.into(), MAX_SHOWN_LINES)),
                subagent,
            })
            .collect();
        Self {
            fingerprint,
            checked_at,
            prepared: PreparedTool {
                summary: Rc::new(summarize(look, tool)),
                subagents,
                sections: None,
            },
        }
    }
}

/// The tool calls shown so far. A call is worked out again only once its contents changed, which
/// is checked at most once per change of the thread.
#[derive(Default)]
pub(super) struct ToolCache {
    tools: RefCell<HashMap<ToolKey, CachedTool>>,
    revision: usize,
}

impl ToolCache {
    pub(super) fn thread_changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Forgets the calls no longer in the transcript.
    pub(super) fn retain(&mut self, tools: &HashSet<&SharedString>) {
        self.tools
            .get_mut()
            .retain(|key, _| key.child_session.is_some() || tools.contains(&key.tool));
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
        let mut tools = self.tools.borrow_mut();
        let cached = match tools.entry(key) {
            Entry::Occupied(cached) => {
                let cached = cached.into_mut();
                if cached.checked_at != self.revision {
                    let fingerprint = fingerprint_of(tool);
                    if cached.fingerprint == fingerprint {
                        cached.checked_at = self.revision;
                    } else {
                        *cached = CachedTool::new(look, tool, fingerprint, self.revision);
                    }
                }
                cached
            }
            Entry::Vacant(slot) => slot.insert(CachedTool::new(
                look,
                tool,
                fingerprint_of(tool),
                self.revision,
            )),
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

fn fingerprint_of(tool: &ToolEntry) -> u64 {
    let ToolEntry {
        id: _,
        title,
        kind,
        status,
        paths,
        diffs,
        output,
        raw_output,
        raw_input,
        tool_name,
        failure,
        readings: _,
    } = tool;
    let mut hasher = DefaultHasher::new();
    title.hash(&mut hasher);
    std::mem::discriminant(kind).hash(&mut hasher);
    std::mem::discriminant(status).hash(&mut hasher);
    paths.hash(&mut hasher);
    for diff in diffs {
        // The texts behind the pointers never change; a new diff is a new allocation, kept alive
        // by the prepared body as long as its address counts.
        Arc::as_ptr(&diff.lines).cast::<()>().hash(&mut hasher);
        (diff.added, diff.removed).hash(&mut hasher);
    }
    output.hash(&mut hasher);
    raw_output.hash(&mut hasher);
    raw_input.hash(&mut hasher);
    failure.hash(&mut hasher);
    tool_name.hash(&mut hasher);
    hasher.finish()
}
