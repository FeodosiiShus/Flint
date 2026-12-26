use std::{
    any::{Any, TypeId},
    borrow::Cow,
    cell::{OnceCell, RefCell},
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash as _, Hasher as _},
    ops::{Deref, Range},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use fs::Fs;

use agent_client_protocol_schema::v1::{
    self as schema, AGENT_METHOD_NAMES, ContentBlock, SessionConfigKind, SessionConfigOption,
    SessionConfigOptionCategory, SessionConfigSelectOptions, SessionUpdate, ToolCallContent,
    ToolCallStatus, ToolKind,
};
use anyhow::{Context as _, Result, anyhow};
use base64::Engine as _;
use futures::future::LocalBoxFuture;
use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Image, SharedString, Task};
use language::LanguageRegistry;
use markdown::Markdown;
use memchr::memmem;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use util::ResultExt as _;

use crate::{
    acp::{
        self, AcpConnection, AgentCommand, AgentEvent, AgentEvents, AgentLauncher, StartOutcome,
    },
    harness::Harness,
};

mod activity;
mod agent_file;
mod agent_image;
pub mod child_sessions;
pub mod claude;
pub(crate) mod command_changes;
pub(crate) mod command_summary;
pub mod elicitation;
pub mod keywords;
pub mod kiro;
pub mod mentions;
pub(crate) mod message_answer;
pub mod message_queue;
pub mod omp;
mod printed_text;
mod retry;
pub mod sessions;
mod streaming_text;
mod text_search;
mod transcript;
pub(crate) mod transcript_tail;
pub(crate) mod working_folder;

use activity::{
    Generated, Loading, MidTurnMessages, RunningTurn, SentMessage, estimated_argument_tokens,
    estimated_tokens,
};
#[cfg(test)]
pub(crate) use agent_file::HASHED_FILES;
pub use agent_file::{AgentFile, FileKind, FileSource, files_of_raw};
pub use agent_image::{AgentImage, decode_picture};
use child_sessions::ChildSessions;
use mentions::MentionDelivery;
use message_queue::{MessageQueue, UserMessage};
use printed_text::PrintedText;
pub(crate) use printed_text::printed;
use sessions::{AgentFeatures, PastSession};
use streaming_text::StreamingText;
use text_search::{
    as_claude_shows, common_end, common_start, finder_of, only_place, only_place_of, shared_lines,
};
use transcript::{MIN_ESTIMATED_TOKENS, MIN_GENERATING, Transcript};
use transcript_tail::TranscriptTail;

/// A request that sets an option, answered with the agent's options after it.
type OptionRequest = LocalBoxFuture<'static, Result<Option<Vec<SessionConfigOption>>>>;

/// Shows the stored session with this id where another agent works in it, and says whether one
/// does.
type ShowRunningSession = Box<dyn Fn(&str, &mut App) -> bool>;

#[derive(Debug, Clone, PartialEq)]
pub enum ThreadStatus {
    Starting,
    Idle,
    Working { since: Instant },
    NeedsApproval,
    Failed(SharedString),
    Closed(SharedString),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TitleSource {
    FirstMessage,
    Agent,
    Generated,
    User,
}

impl ThreadStatus {
    pub fn is_running(&self) -> bool {
        matches!(
            self,
            ThreadStatus::Starting | ThreadStatus::Working { .. } | ThreadStatus::NeedsApproval
        )
    }
}

#[derive(Clone)]
pub enum ThreadEntry {
    User {
        text: SharedString,
    },
    Assistant {
        text: String,
        markdown: Entity<Markdown>,
    },
    Thought {
        text: String,
        started: Instant,
        duration: Option<Duration>,
    },
    Tool(ToolEntry),
    Notice {
        text: SharedString,
        is_error: bool,
    },
    TurnEnd(TurnStats),
    /// A subagent Claude Code or Codex runs as a child session, by its id in
    /// [`AgentThread::children`].
    Subagent(SharedString),
}

impl ThreadEntry {
    pub(crate) fn may_have_run_a_command(&self) -> bool {
        matches!(self, ThreadEntry::Tool(tool) if tool.may_have_run_a_command())
    }

    pub(crate) fn holds_subagents(&self) -> bool {
        match self {
            ThreadEntry::Tool(tool) => !tool.reading(ToolEntry::subagents).is_empty(),
            ThreadEntry::Subagent(_) => true,
            ThreadEntry::User { .. }
            | ThreadEntry::Assistant { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_) => false,
        }
    }
}

/// What one turn took, as the agent reports it when the turn ends.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TurnStats {
    pub duration: Duration,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cached_read_tokens: Option<u64>,
    pub cached_write_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    pub cost: Option<f64>,
    /// Kiro bills turns in credits instead of money.
    pub credits: Option<f64>,
    #[serde(default)]
    pub generating: Option<Duration>,
    #[serde(default)]
    pub estimated_output_tokens: Option<u64>,
}

impl TurnStats {
    pub fn tokens_per_second(&self) -> Option<f64> {
        self.rate_of(self.output_tokens)
    }

    pub fn estimated_tokens_per_second(&self) -> Option<f64> {
        self.rate_of(
            self.estimated_output_tokens
                .filter(|tokens| *tokens as f64 >= MIN_ESTIMATED_TOKENS),
        )
    }

    fn rate_of(&self, output_tokens: Option<u64>) -> Option<f64> {
        let output_tokens = output_tokens.filter(|tokens| *tokens > 0)? as f64;
        let generating = match self.generating {
            Some(generating) => (generating >= MIN_GENERATING).then_some(generating)?,
            None => self.duration,
        };
        let seconds = generating.as_secs_f64();
        (seconds > 0.).then(|| output_tokens / seconds)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionCost {
    pub amount: f64,
    pub currency: SharedString,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolEntry {
    pub id: SharedString,
    pub title: SharedString,
    pub kind: ToolKind,
    pub status: ToolCallStatus,
    pub paths: Vec<PathBuf>,
    pub diffs: Vec<ComputedDiff>,
    /// What the agent printed, assembled only when read.
    pub output: Option<ToolOutput>,
    /// The agent's own result data. omp's `task` tool reports its subagents
    /// here while they run.
    pub raw_output: Option<Value>,
    /// The tool's arguments, such as Claude Code's Bash `command`.
    pub raw_input: Option<Value>,
    /// The agent's own name for the tool, such as Claude Code's `Grep`.
    pub tool_name: Option<SharedString>,
    /// Why a failed tool did not do its work, when it did not simply go wrong.
    pub failure: Option<ToolFailure>,
    /// Whether the tool goes on without a turn, as a command the agent runs in the background.
    pub background: bool,
    /// The line of the file the tool is about, counted from 1.
    pub line: Option<u32>,
    /// The pictures it returned.
    pub images: Vec<AgentImage>,
    /// The files its content names. See [`Self::sent_files`] for the rest.
    pub files: Vec<AgentFile>,
    pub readings: ToolReadings,
}

/// What was read out of a tool's raw data, kept until the tool changes. A
/// transcript draws its tools far more often than they change.
#[derive(Default)]
pub struct ToolReadings {
    readings: RefCell<Vec<(TypeId, Rc<dyn Any>)>>,
}

impl std::fmt::Debug for ToolReadings {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ToolReadings")
    }
}

/// A copy may be changed right away, so it reads its data again.
impl Clone for ToolReadings {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// They only follow from the rest of the tool.
impl PartialEq for ToolReadings {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// Why a tool with [`ToolCallStatus::Failed`], which is all the protocol has
/// for it, did not run to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolFailure {
    /// The turn was stopped, or the agent went away.
    Cancelled,
    /// The user or a rule did not allow it.
    Denied,
}

/// A tool's output as the agent streams it: pieces are appended to the printed text once and
/// only assembled into a string when something reads it.
pub struct ToolOutput {
    printed: PrintedText,
    shared: OnceCell<Option<SharedString>>,
    #[cfg(test)]
    assemblies: std::cell::Cell<u64>,
}

impl ToolOutput {
    fn replace(&mut self, text: &str) {
        self.printed.clear();
        self.printed.push(text);
        self.printed.keep_last(MAX_TOOL_OUTPUT_BYTES);
        self.shared = OnceCell::new();
    }

    fn append(&mut self, delta: &str) {
        if self.printed.as_str().is_empty()
            && let Some(output) = self.shared.take().flatten()
        {
            self.printed.push(&output);
        }
        self.shared = OnceCell::new();
        self.printed.push(delta);
        let max = MAX_TOOL_OUTPUT_BYTES;
        if self.printed.current_line_len() >= max || self.printed.len() > max + max / 2 {
            self.printed.keep_last(max);
        }
    }

    /// The output as it is shown, assembled at most once until it changes.
    pub fn as_ref(&self) -> Option<&SharedString> {
        self.shared
            .get_or_init(|| {
                #[cfg(test)]
                self.assemblies.set(self.assemblies.get() + 1);
                let text = self.printed.last(MAX_TOOL_OUTPUT_BYTES);
                (!text.trim().is_empty()).then(|| SharedString::from(text))
            })
            .as_ref()
    }

    /// The output as it is shown, or `None` until it has anything to show.
    pub fn as_deref(&self) -> Option<&str> {
        self.as_ref().map(SharedString::as_str)
    }

    /// The output as it is shown, taken out of the tool.
    pub fn into_shared(self) -> Option<SharedString> {
        match self.shared.into_inner() {
            Some(output) => output,
            None => {
                let text = self.printed.last(MAX_TOOL_OUTPUT_BYTES);
                (!text.trim().is_empty()).then(|| SharedString::from(text))
            }
        }
    }

    fn is_empty_state(&self) -> bool {
        self.printed.is_empty_state() && self.shared.get().is_none_or(Option::is_none)
    }

    #[cfg(test)]
    pub(super) fn assemblies(&self) -> u64 {
        self.assemblies.get()
    }
}

impl Default for ToolOutput {
    fn default() -> Self {
        Self {
            printed: PrintedText::default(),
            shared: OnceCell::new(),
            #[cfg(test)]
            assemblies: std::cell::Cell::new(0),
        }
    }
}

impl Clone for ToolOutput {
    fn clone(&self) -> Self {
        let mut cloned = Self::default();
        cloned.shared = OnceCell::from(
            self.shared
                .get()
                .cloned()
                .unwrap_or_else(|| self.as_ref().cloned()),
        );
        cloned
    }
}

impl PartialEq for ToolOutput {
    fn eq(&self, other: &Self) -> bool {
        self.as_ref() == other.as_ref()
    }
}

impl std::fmt::Debug for ToolOutput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.as_ref(), formatter)
    }
}

impl std::fmt::Display for ToolOutput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_deref().unwrap_or_default())
    }
}

impl Deref for ToolOutput {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_deref().unwrap_or_default()
    }
}

impl From<SharedString> for ToolOutput {
    fn from(text: SharedString) -> Self {
        Self {
            shared: OnceCell::from(Some(text)),
            ..Self::default()
        }
    }
}

impl From<String> for ToolOutput {
    fn from(text: String) -> Self {
        Self::from(SharedString::from(text))
    }
}

impl From<&str> for ToolOutput {
    fn from(text: &str) -> Self {
        Self::from(SharedString::from(text))
    }
}

impl From<ToolOutput> for SharedString {
    fn from(output: ToolOutput) -> Self {
        output.into_shared().unwrap_or_default()
    }
}

impl ToolEntry {
    pub fn reading<Reading: 'static, Read: Fn(&Self) -> Reading + 'static>(
        &self,
        read: Read,
    ) -> Rc<Reading> {
        let key = TypeId::of::<Read>();
        let known = self
            .readings
            .readings
            .borrow()
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, reading)| reading.clone());
        if let Some(reading) = known.and_then(|reading| reading.downcast::<Reading>().ok()) {
            return reading;
        }
        let reading = Rc::new(read(self));
        self.readings
            .readings
            .borrow_mut()
            .push((key, reading.clone()));
        reading
    }

    fn forget_readings(&mut self) {
        self.readings = ToolReadings::default();
    }

    /// Whether `text` is not output but tells the model that the user turned the tool down.
    fn note_refusal(&mut self, text: &str) -> bool {
        let refusal = claude::refusal(text);
        self.failure = self.failure.or(refusal);
        refusal.is_some()
    }

    fn note_background_notice(&mut self, text: &str) -> bool {
        if claude::background_notice(text) {
            self.background = true;
            true
        } else {
            false
        }
    }

    fn replace_streamed_output(&mut self, text: &str) {
        if self.note_background_notice(text) || self.note_refusal(text) {
            return;
        }
        let mut output = self.output.take().unwrap_or_default();
        output.replace(text);
        self.output = (!output.is_empty_state()).then_some(output);
    }

    fn append_streamed_output(&mut self, delta: &str) {
        if delta.is_empty() || self.note_background_notice(delta) || self.note_refusal(delta) {
            return;
        }
        let is_empty = {
            let output = self.output.get_or_insert_with(ToolOutput::default);
            output.append(delta);
            output.is_empty_state()
        };
        if is_empty {
            self.output = None;
        }
    }

    fn may_have_run_a_command(&self) -> bool {
        matches!(self.kind, ToolKind::Execute | ToolKind::Other)
            && matches!(
                self.status,
                ToolCallStatus::Completed | ToolCallStatus::Failed
            )
    }

    pub fn subagents(&self) -> Vec<Subagent> {
        let mut subagents = self
            .raw_output
            .as_ref()
            .map(subagents_of)
            .unwrap_or_default();
        if self.failure == Some(ToolFailure::Cancelled) {
            for subagent in &mut subagents {
                if matches!(
                    subagent.status,
                    SubagentStatus::Pending | SubagentStatus::Running
                ) {
                    subagent.status = SubagentStatus::Aborted;
                }
            }
        }
        subagents
    }

    /// The files named in the tool's arguments or raw result.
    pub fn sent_files(&self) -> Vec<AgentFile> {
        files_of_raw(
            self.tool_name.as_deref(),
            self.raw_input.as_ref(),
            self.raw_output.as_ref(),
        )
    }

    pub fn has_files(&self) -> bool {
        !self.files.is_empty() || !self.reading(Self::sent_files).is_empty()
    }

    /// Returns whether the tool was open.
    fn cancel_if_open(&mut self) -> bool {
        // Agents report a command as completed once it is in the background.
        let is_open = std::mem::take(&mut self.background)
            || matches!(
                self.status,
                ToolCallStatus::Pending | ToolCallStatus::InProgress
            );
        if is_open {
            self.status = ToolCallStatus::Failed;
            self.failure = self.failure.or(Some(ToolFailure::Cancelled));
            self.name_failed_edit();
        }
        is_open
    }

    fn drop_image_copies(&mut self) {
        if !self.images.is_empty()
            && let Some(raw_output) = &mut self.raw_output
        {
            agent_image::drop_copies(raw_output, &self.images);
        }
    }

    fn name_failed_edit(&mut self) {
        if self.kind != ToolKind::Edit
            || self.status != ToolCallStatus::Failed
            || !NAMELESS_EDIT_TITLES.contains(&self.title.as_ref())
        {
            return;
        }
        let mut names = Vec::new();
        let paths = self.diffs.iter().map(|diff| &diff.file.path);
        for path in self.paths.iter().chain(paths) {
            if let Some(name) = path.file_name().map(|name| name.to_string_lossy())
                && !names.contains(&name)
            {
                names.push(name);
            }
        }
        if !names.is_empty() {
            self.title = format!("Edit {}", names.join(", ")).into();
        }
    }
}

const NAMELESS_EDIT_TITLES: [&str; 2] = ["Edit files", "Editing files"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Aborted,
}

/// One agent a `task` tool runs, as omp reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct Subagent {
    pub id: SharedString,
    pub agent: SharedString,
    pub task: SharedString,
    pub status: SubagentStatus,
    pub activity: Option<SharedString>,
    pub recent_tools: Vec<SharedString>,
    pub tool_count: u64,
    pub tokens: u64,
    pub output_tokens: Option<u64>,
    pub context: Option<ContextUsage>,
    pub cost: Option<f64>,
    pub duration: Option<Duration>,
    /// The `provider/id` the subagent runs on.
    pub model: Option<SharedString>,
    pub thinking: Option<SharedString>,
    /// The model role the task asked for, such as `smol`.
    pub role: Option<SharedString>,
    /// Whether `model` stands in for the configured one after a failure.
    pub model_is_fallback: bool,
    pub output: Option<String>,
}

fn subagents_of(raw_output: &Value) -> Vec<Subagent> {
    let Some(details) = raw_output.get("details") else {
        return Vec::new();
    };
    let text = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(|text| SharedString::from(text.to_string()))
    };
    let number = |value: &Value, key: &str| value.get(key).and_then(Value::as_u64);
    let context = |value: &Value| {
        Some(ContextUsage {
            used: number(value, "contextTokens")?,
            size: number(value, "contextWindow").filter(|size| *size > 0)?,
        })
    };
    let model = |value: &Value| {
        text(value, "resolvedModelIdentity").or_else(|| text(value, "resolvedModel"))
    };
    let identity = |value: &Value| {
        text(value, "id").unwrap_or_else(|| {
            SharedString::from(number(value, "index").unwrap_or_default().to_string())
        })
    };
    let task_of = |value: &Value| {
        text(value, "assignment")
            .or_else(|| text(value, "description"))
            .or_else(|| text(value, "task"))
            .unwrap_or_default()
    };
    let recent_tool = |tool: &Value| {
        if let Some(intent) = text(tool, "intent") {
            return Some(intent);
        }
        let name = text(tool, "tool")?;
        Some(match text(tool, "args") {
            Some(args) => SharedString::from(format!("{name} {args}")),
            None => name,
        })
    };
    let duration = |value: &Value| {
        number(value, "durationMs")
            .filter(|milliseconds| *milliseconds > 0)
            .map(Duration::from_millis)
    };
    let last_output = |progress: &Value| {
        let newest_first = progress
            .get("recentOutput")
            .and_then(Value::as_array)
            .filter(|lines| !lines.is_empty())?;
        let lines = newest_first
            .iter()
            .rev()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        Some(lines.join("\n"))
    };
    let mut subagents: Vec<Subagent> = details
        .get("progress")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|progress| Subagent {
            id: identity(progress),
            agent: text(progress, "agent").unwrap_or_else(|| "agent".into()),
            task: task_of(progress),
            status: match progress.get("status").and_then(Value::as_str) {
                Some("running") => SubagentStatus::Running,
                Some("completed") => SubagentStatus::Completed,
                Some("failed") => SubagentStatus::Failed,
                Some("aborted") => SubagentStatus::Aborted,
                _ => SubagentStatus::Pending,
            },
            activity: text(progress, "currentToolIntent")
                .or_else(|| text(progress, "lastIntent"))
                .or_else(|| text(progress, "currentTool")),
            recent_tools: progress
                .get("recentTools")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|tool| recent_tool(tool))
                .collect(),
            tool_count: number(progress, "toolCount").unwrap_or_default(),
            tokens: number(progress, "tokens").unwrap_or_default(),
            output_tokens: None,
            context: context(progress),
            cost: progress.get("cost").and_then(Value::as_f64).or_else(|| {
                progress
                    .pointer("/usage/cost/total")
                    .and_then(Value::as_f64)
            }),
            duration: duration(progress),
            model: model(progress),
            thinking: text(progress, "resolvedThinkingLevel"),
            role: text(progress, "modelRole"),
            model_is_fallback: progress
                .get("resolvedModelIsFallback")
                .and_then(Value::as_bool)
                == Some(true),
            output: last_output(progress),
        })
        .collect();
    for result in details
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = identity(result);
        let failed = result.get("error").is_some_and(|error| !error.is_null())
            || number(result, "exitCode").is_some_and(|code| code != 0);
        let aborted = result.get("aborted").and_then(Value::as_bool) == Some(true);
        let status = if aborted {
            SubagentStatus::Aborted
        } else if failed {
            SubagentStatus::Failed
        } else {
            SubagentStatus::Completed
        };
        let output = text(result, "output")
            .or_else(|| text(result, "error"))
            .map(|output| output.to_string());
        let index = match subagents.iter().position(|subagent| subagent.id == id) {
            Some(index) => index,
            None => {
                subagents.push(Subagent {
                    id,
                    agent: text(result, "agent").unwrap_or_else(|| "agent".into()),
                    task: task_of(result),
                    status,
                    activity: text(result, "lastIntent"),
                    recent_tools: Vec::new(),
                    tool_count: 0,
                    tokens: 0,
                    output_tokens: None,
                    context: None,
                    cost: None,
                    duration: None,
                    model: None,
                    thinking: None,
                    role: None,
                    model_is_fallback: false,
                    output: None,
                });
                subagents.len() - 1
            }
        };
        let Some(subagent) = subagents.get_mut(index) else {
            continue;
        };
        subagent.status = status;
        subagent.output = output.or_else(|| subagent.output.take());
        subagent.output_tokens = result.pointer("/usage/output").and_then(Value::as_u64);
        if let Some(assignment) = text(result, "assignment") {
            subagent.task = assignment;
        } else if subagent.task.is_empty() {
            subagent.task = task_of(result);
        }
        if let Some(tokens) = number(result, "tokens") {
            subagent.tokens = tokens;
        }
        if let Some(duration) = duration(result) {
            subagent.duration = Some(duration);
        }
        if let Some(model) = model(result) {
            subagent.model = Some(model);
        }
        if let Some(thinking) = text(result, "resolvedThinkingLevel") {
            subagent.thinking = Some(thinking);
        }
        if let Some(role) = text(result, "modelRole") {
            subagent.role = Some(role);
        }
        if let Some(is_fallback) = result
            .get("resolvedModelIsFallback")
            .and_then(Value::as_bool)
        {
            subagent.model_is_fallback = is_fallback;
        }
        if let Some(context) = context(result) {
            subagent.context = Some(context);
        }
        if let Some(cost) = result
            .pointer("/usage/cost/total")
            .and_then(Value::as_f64)
            .or_else(|| result.get("cost").and_then(Value::as_f64))
        {
            subagent.cost = Some(cost);
        }
    }
    subagents
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileDiff {
    pub path: PathBuf,
    pub old_text: Option<String>,
    pub new_text: String,
}

impl FileDiff {
    fn size(&self) -> usize {
        self.old_text.as_ref().map_or(0, String::len) + self.new_text.len()
    }

    /// Whether the text is the one it was. An empty one may be of a file that was moved here.
    fn is_as_before(&self) -> bool {
        !self.new_text.is_empty() && self.old_text.as_ref() == Some(&self.new_text)
    }

    fn as_claude_shows(&self) -> Option<Self> {
        let old_text = self.old_text.as_deref().map(as_claude_shows);
        let new_text = as_claude_shows(&self.new_text);
        if !matches!(old_text, Some(Cow::Owned(_))) && matches!(new_text, Cow::Borrowed(_)) {
            return None;
        }
        Some(Self {
            path: self.path.clone(),
            old_text: old_text.map(Cow::into_owned),
            new_text: new_text.into_owned(),
        })
    }

    /// The unified diff, one entry per line, with a header before each hunk.
    pub fn lines(&self) -> Vec<DiffLine> {
        self.lines_after(Some(0))
    }

    fn lines_after(&self, lines_before: Option<usize>) -> Vec<DiffLine> {
        let old_text = self.old_text.as_deref().unwrap_or("");
        let new_text = self.new_text.as_str();
        // The last line of an excerpt is not another one because more lines follow it.
        let is_cut = |text: &str| !text.is_empty() && !text.ends_with('\n');
        let ended = (is_cut(old_text) && is_cut(new_text))
            .then(|| (format!("{old_text}\n"), format!("{new_text}\n")));
        let (old_text, new_text) = ended
            .as_ref()
            .map_or((old_text, new_text), |(old_text, new_text)| {
                (old_text.as_str(), new_text.as_str())
            });
        let patch = diffy::create_patch(old_text, new_text);
        let mut lines = Vec::new();
        for hunk in patch.hunks() {
            lines.push(DiffLine::Hunk(match lines_before {
                Some(lines_before) => format!(
                    "@@ -{},{} +{},{} @@",
                    hunk.old_range().start() + lines_before,
                    hunk.old_range().len(),
                    hunk.new_range().start() + lines_before,
                    hunk.new_range().len()
                ),
                None => UNPLACED_HUNK.to_string(),
            }));
            for line in hunk.lines() {
                lines.push(match line {
                    diffy::Line::Insert(text) => DiffLine::Added(trim_newline(text)),
                    diffy::Line::Delete(text) => DiffLine::Removed(trim_newline(text)),
                    diffy::Line::Context(text) => DiffLine::Context(trim_newline(text)),
                });
            }
        }
        lines
    }

    #[cfg(test)]
    pub fn line_counts(&self) -> (usize, usize) {
        count_lines(&self.lines())
    }
}

fn count_lines(lines: &[DiffLine]) -> (usize, usize) {
    lines
        .iter()
        .fold((0, 0), |(added, removed), line| match line {
            DiffLine::Added(_) => (added + 1, removed),
            DiffLine::Removed(_) => (added, removed + 1),
            DiffLine::Hunk(_) | DiffLine::Context(_) => (added, removed),
        })
}

/// Texts up to this size are diffed one after the other in the background.
/// Each larger one gets a task of its own, so the others need not wait for it.
const SMALL_DIFF_BYTES: usize = 64 * 1024;
/// Texts above this size are not diffed line by line at all.
pub(crate) const MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;
pub(crate) const UNPLACED_HUNK: &str = "@@";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffState {
    Ready,
    /// Being diffed in the background. Until then its lines are those of the
    /// diff it replaces, or only say so.
    Pending,
    /// Larger than [`MAX_DIFF_BYTES`]; its lines only say so.
    TooLarge,
}

/// A file diff with its lines worked out once, when the agent sends the
/// texts. The transcript redraws on every streamed chunk, and diffing there
/// would redo the same work for every tool on every frame.
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedDiff {
    pub file: Arc<FileDiff>,
    pub lines: Arc<[DiffLine]>,
    pub added: usize,
    pub removed: usize,
    pub state: DiffState,
    /// The line where the text is, if the agent told it.
    line: Option<u32>,
    /// The path the file had before it was renamed to the diff's.
    pub(crate) renamed_from: Option<PathBuf>,
}

impl ComputedDiff {
    pub fn new(file: FileDiff) -> Self {
        Self::computed(Arc::new(file))
    }

    fn computed(file: Arc<FileDiff>) -> Self {
        Self::placed(file, Some(0))
    }

    fn placed(file: Arc<FileDiff>, lines_before: Option<usize>) -> Self {
        let lines: Arc<[DiffLine]> = file.lines_after(lines_before).into();
        let (added, removed) = count_lines(&lines);
        Self {
            file,
            lines,
            added,
            removed,
            state: DiffState::Ready,
            line: None,
            renamed_from: None,
        }
    }

    /// Leaves the texts [`DiffState::Pending`] for the thread to diff in the
    /// background: diffing takes long enough to stall the window. The largest
    /// are never diffed.
    pub(crate) fn deferred(file: impl Into<Arc<FileDiff>>) -> Self {
        let file = file.into();
        let size = file.size();
        if size == 0 {
            return Self::computed(file);
        }
        let (state, note) = if size > MAX_DIFF_BYTES {
            (
                DiffState::TooLarge,
                format!(
                    "Too large to compare line by line ({} MB)",
                    size.div_ceil(1024 * 1024)
                ),
            )
        } else {
            (DiffState::Pending, "Comparing…".to_string())
        };
        Self {
            file,
            lines: Arc::from([DiffLine::Hunk(note)]),
            added: 0,
            removed: 0,
            state,
            line: None,
            renamed_from: None,
        }
    }

    /// Shows the lines of the diff this one replaces until it has its own.
    fn replacing(mut self, previous: Option<&Self>) -> Self {
        if self.state == DiffState::Pending
            && let Some(previous) = previous
        {
            self.lines = previous.lines.clone();
            self.added = previous.added;
            self.removed = previous.removed;
        }
        self
    }

    /// A file that moved to the diff's path. One whose text is the same has no lines to
    /// compare, however large it is.
    fn renamed(file: FileDiff, renamed_from: Option<PathBuf>) -> Self {
        let mut diff = if file.old_text.as_ref() == Some(&file.new_text) {
            Self {
                file: Arc::new(file),
                lines: Arc::from([]),
                added: 0,
                removed: 0,
                state: DiffState::Ready,
                line: None,
                renamed_from: None,
            }
        } else {
            Self::deferred(file)
        };
        diff.renamed_from = renamed_from;
        diff
    }

    fn joined(edits: &[&Self]) -> Self {
        let texts = |text: fn(&FileDiff) -> &str| {
            edits
                .iter()
                .map(|edit| text(&edit.file))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let is_new = edits
            .first()
            .is_none_or(|edit| edit.file.old_text.is_none());
        let is_pending = edits.iter().any(|edit| edit.state == DiffState::Pending);
        let mut hunks = edits
            .iter()
            .flat_map(|edit| {
                edit.lines
                    .chunk_by(|_, next| !matches!(next, DiffLine::Hunk(_)))
            })
            .collect::<Vec<_>>();
        hunks.sort_by_key(|hunk| hunk_place(hunk));
        Self {
            file: Arc::new(FileDiff {
                path: edits
                    .first()
                    .map(|edit| edit.file.path.clone())
                    .unwrap_or_default(),
                old_text: (!is_new)
                    .then(|| texts(|file| file.old_text.as_deref().unwrap_or_default())),
                new_text: texts(|file| &file.new_text),
            }),
            lines: hunks.into_iter().flatten().cloned().collect(),
            added: edits.iter().map(|edit| edit.added).sum(),
            removed: edits.iter().map(|edit| edit.removed).sum(),
            state: if is_pending {
                DiffState::Pending
            } else {
                DiffState::Ready
            },
            line: None,
            renamed_from: None,
        }
    }

    pub fn path(&self) -> &Path {
        &self.file.path
    }

    fn has_texts(&self, old_text: Option<&str>, new_text: &str) -> bool {
        self.file.old_text.as_deref() == old_text && self.file.new_text == new_text
    }
}

fn hunk_place(hunk: &[DiffLine]) -> (bool, usize) {
    let start = match hunk.first() {
        Some(DiffLine::Hunk(header)) => header
            .split_once(" +")
            .and_then(|(_, new_range)| new_range.split([',', ' ']).next())
            .and_then(|start| start.parse().ok()),
        Some(DiffLine::Context(_) | DiffLine::Added(_) | DiffLine::Removed(_)) | None => None,
    };
    (start.is_none(), start.unwrap_or_default())
}

fn trim_newline(text: &str) -> String {
    text.strip_suffix('\n')
        .map(|text| text.strip_suffix('\r').unwrap_or(text))
        .unwrap_or(text)
        .to_string()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffLine {
    Hunk(String),
    Context(String),
    Added(String),
    Removed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanItem {
    pub content: SharedString,
    pub status: schema::PlanEntryStatus,
}

#[derive(Debug, Clone)]
pub struct PendingPermission {
    pub request_id: Value,
    pub title: SharedString,
    pub options: Vec<schema::PermissionOption>,
    pub tool_call_id: SharedString,
    /// The subagent that asks, when a child session does.
    pub child_session: Option<SharedString>,
    /// What Kiro asks consent for, which an "always" answer keeps.
    pub consent: Option<kiro::Consent>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContextUsage {
    pub used: u64,
    pub size: u64,
}

impl ContextUsage {
    pub fn percent(&self) -> u64 {
        self.used
            .saturating_mul(100)
            .checked_div(self.size)
            .unwrap_or(0)
            .min(100)
    }
}

/// One choice the agent lets the user make, such as its model or mode.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ThreadOption {
    pub id: SharedString,
    pub name: SharedString,
    pub category: OptionCategory,
    pub current: SharedString,
    pub choices: Vec<OptionChoice>,
    pub source: OptionSource,
}

/// How the agent is told about a new value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum OptionSource {
    /// `session/set_config_option`.
    ConfigOption,
    /// The legacy `session/set_mode` modes, which have no config id.
    LegacyMode,
    /// The `session/set_model` models, which Kiro's V2 agent uses.
    LegacyModel,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OptionChoice {
    pub value: SharedString,
    pub name: SharedString,
    pub description: Option<SharedString>,
    /// The heading the choice is listed under, such as a model's provider.
    pub group: Option<SharedString>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum OptionCategory {
    Model,
    Mode,
    Thinking,
    Other,
}

impl ThreadOption {
    pub fn current_name(&self) -> SharedString {
        self.choices
            .iter()
            .find(|choice| choice.value == self.current)
            .map(|choice| choice.name.clone())
            .unwrap_or_else(|| self.current.clone())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SlashCommand {
    pub name: SharedString,
    pub description: SharedString,
    pub hint: Option<SharedString>,
}

impl SlashCommand {
    /// What the user types to run it: Codex lists its skills as `$name`, and
    /// they run without a slash.
    pub fn invocation(&self) -> String {
        if self.name.starts_with('$') {
            self.name.to_string()
        } else {
            format!("/{}", self.name)
        }
    }

    fn from_agent(name: &str, description: String, hint: Option<String>) -> Option<Self> {
        let name = name.trim().trim_start_matches('/');
        if name.is_empty() {
            return None;
        }
        Some(Self {
            name: name.to_string().into(),
            description: description.into(),
            hint: hint
                .map(|hint| hint.trim().to_string())
                .filter(|hint| !hint.is_empty())
                .map(Into::into),
        })
    }
}

fn with_extension(options: StartOptions) -> StartOptions {
    StartOptions {
        command: command_with_extension(options.harness, options.command),
        ..options
    }
}

/// Adds the extension that Flint gives to omp.
fn command_with_extension(harness: Harness, mut command: AgentCommand) -> AgentCommand {
    if harness == Harness::Omp {
        omp::extension::attach(&mut command, &omp::extension::install_directory());
    }
    command
}

pub(crate) fn folder_is_gone(directory: &Path) -> String {
    format!(
        "{} is gone, and the session ran there.",
        directory.display()
    )
}

/// What changed in a thread. The changes of what the transcript shows are only
/// told here; `cx.notify` tells of everything else, such as the status.
#[derive(Debug, Clone, PartialEq)]
pub enum ThreadEvent {
    /// The entry at this index was added at the end of [`AgentThread::entries`];
    /// told once for each. All changes of one batch are made by then, so more
    /// entries can follow it already.
    NewEntry(usize),
    /// The entry at this index changed, or what the thread shows with it: its
    /// tool's permission, its subagent. An answer's markdown tells itself when
    /// it shows more of the entry's text.
    EntryUpdated(usize),
    EntriesRemoved(Range<usize>),
    /// The transcript is another one: any entry may have changed.
    EntriesReset,
    /// [`AgentThread::queue`] changed.
    QueueChanged,
    /// [`AgentThread::options`] changed.
    OptionsChanged,
    /// A message went to the agent.
    MessageSent,
    /// The thread goes on in the session `session_id`.
    SessionChanged {
        session_id: SharedString,
        change: SessionChange,
    },
    StatusChanged,
    TitleChanged,
    TurnFinished,
    /// A subagent has finished a command or its work, which may have changed files.
    SubagentRanCommand,
    /// [`AgentThread::work_evidence`] is another.
    WorkingFolderMoved,
    /// Kiro's `/spawn`: `prompt` runs in a new session with the same agent.
    SpawnSession {
        prompt: String,
        title: Option<SharedString>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionChange {
    /// The thread's first session is open.
    Started,
    /// Another conversation took the place of the last one, which stays to be
    /// resumed.
    Switched,
    /// A copy took the place of the last session, which nobody needs any more.
    Replaced,
}

pub struct StartOptions {
    pub harness: Harness,
    pub command: AgentCommand,
    pub directory: PathBuf,
    pub model: Option<SharedString>,
    pub effort: Option<SharedString>,
    /// The access mode picked before the session started, instead of the default one.
    pub mode: Option<SharedString>,
    pub client_version: String,
}

fn client_meta_for(
    harness: Harness,
    home_directory: &Path,
) -> Option<serde_json::Map<String, Value>> {
    match harness {
        Harness::KiroCli => Some(kiro::client_meta(
            kiro::read_settings_file(home_directory).as_ref(),
        )),
        Harness::ClaudeCode => Some(claude::client_meta()),
        Harness::Omp | Harness::Codex => None,
    }
}

/// The limits of the account an agent uses, as the agent reports them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentQuota {
    /// Empty when the agent was asked and has no numbers.
    pub pools: Vec<schema::QuotaPool>,
    /// The agent has not told newer numbers for [`QUOTA_STALE_AFTER`].
    pub is_stale: bool,
}

/// An agent started for a question of its own, without a session. It ends when this is dropped.
struct BriefAgent {
    connection: Rc<AcpConnection>,
    initialize: schema::InitializeResponse,
    /// Mostly unread, but an agent whose messages nobody takes counts as gone.
    events: AgentEvents,
}

async fn start_brief_agent(
    options: &StartOptions,
    launcher: &dyn AgentLauncher,
    executor: &gpui::BackgroundExecutor,
) -> Result<BriefAgent> {
    let command = launcher.resolve(options.command.clone(), executor).await?;
    let transport = launcher.launch(&command, &options.directory, executor)?;
    let (connection, events) = AcpConnection::new(transport, executor);
    let initialize = connection
        .initialize(
            options.client_version.clone(),
            client_meta_for(options.harness, &launcher.home_directory()),
            false,
        )
        .await?;
    acp::ensure_supported_protocol(&initialize)?;
    Ok(BriefAgent {
        connection,
        initialize,
        events,
    })
}

/// Has an agent started just for it delete a stored session, if it can.
pub(crate) async fn delete_unloaded_session(
    options: StartOptions,
    session_id: SharedString,
    launcher: Arc<dyn AgentLauncher>,
    executor: &gpui::BackgroundExecutor,
) -> Result<()> {
    let agent = start_brief_agent(&options, launcher.as_ref(), executor).await?;
    if !AgentFeatures::from_initialize(&agent.initialize).delete {
        return Ok(());
    }
    sessions::request_delete(&agent.connection, &session_id).await
}

/// Why the models of an agent nobody is signed in to are not known.
#[derive(Debug)]
pub(crate) struct SignInRequired {
    pub(crate) harness: Harness,
}

impl std::fmt::Display for SignInRequired {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "Sign in to {} to see its models",
            self.harness.name()
        )
    }
}

impl std::error::Error for SignInRequired {}

pub(crate) struct AgentOffer {
    pub models: ThreadOption,
    pub access: Option<ThreadOption>,
    pub effort_model: SharedString,
    pub effort: Option<ThreadOption>,
}

/// The models `harness` offers. An error that means the user has to sign in
/// first can be downcast to [`SignInRequired`].
pub(crate) async fn probe_model_option(
    harness: Harness,
    command: AgentCommand,
    directory: PathBuf,
    model: Option<SharedString>,
    client_version: String,
    launcher: Arc<dyn AgentLauncher>,
    executor: &gpui::BackgroundExecutor,
) -> Result<Option<AgentOffer>> {
    request_model_option(
        harness,
        command,
        directory,
        model,
        client_version,
        launcher,
        executor,
    )
    .await
    .map_err(|error| {
        if sessions::is_auth_error(&format!("{error:#}")) {
            error.context(SignInRequired { harness })
        } else {
            error
        }
    })
}

async fn request_model_option(
    harness: Harness,
    command: AgentCommand,
    directory: PathBuf,
    model: Option<SharedString>,
    client_version: String,
    launcher: Arc<dyn AgentLauncher>,
    executor: &gpui::BackgroundExecutor,
) -> Result<Option<AgentOffer>> {
    if harness == Harness::KiroCli
        && model.is_none()
        && let Some(models) =
            kiro::list_models(&command, &directory, launcher.as_ref(), executor).await?
    {
        return Ok(Some(AgentOffer {
            models,
            access: None,
            effort_model: SharedString::default(),
            effort: None,
        }));
    }
    let options = StartOptions {
        harness,
        command,
        directory: directory.clone(),
        model: None,
        effort: None,
        mode: None,
        client_version,
    };
    let mut agent = start_brief_agent(&options, launcher.as_ref(), executor).await?;
    let connection = agent.connection.clone();
    let raw_session: Value = connection
        .request(
            AGENT_METHOD_NAMES.session_new,
            schema::NewSessionRequest::new(directory),
        )
        .await?;
    let session: schema::NewSessionResponse =
        serde_json::from_value(raw_session.clone()).context("reading the session/new response")?;
    let session_id = session.session_id.clone();
    let config_options = session.config_options.as_deref().unwrap_or_default();
    let mut options = thread_options(config_options, session.modes.as_ref());
    if options
        .iter()
        .all(|option| option.category != OptionCategory::Model)
        && let Some(models) = legacy_models(&raw_session)
    {
        options.push(models);
    }
    if harness == Harness::KiroCli && !config_options.is_empty() {
        kiro::decorate_options(&mut options, config_options);
        kiro::drop_unloaded_models(&mut options, config_options);
    }
    if harness == Harness::Omp {
        omp::decorate_options(&mut options);
    }
    let options = if harness == Harness::KiroCli
        && options
            .iter()
            .all(|option| option.category != OptionCategory::Model)
    {
        kiro::options_with_models_to_come(&mut agent.events, &session_id, executor).await
    } else {
        Ok(options)
    };
    let offer = match options {
        Ok(options) => Ok(agent_offer(harness, &connection, &session_id, options, model).await),
        Err(error) => Err(error),
    };
    let features = AgentFeatures::from_initialize(&agent.initialize);
    let cleanup = async {
        if features.delete {
            sessions::request_delete(&connection, session_id.0.as_ref()).await
        } else if features.close {
            connection
                .request::<_, Value>(
                    AGENT_METHOD_NAMES.session_close,
                    serde_json::json!({"sessionId": session_id.0.as_ref()}),
                )
                .await
                .map(|_| ())
        } else {
            Ok(())
        }
    };
    let cleanup = std::pin::pin!(cleanup);
    let timeout = executor.timer(PROBE_CLEANUP_TIME);
    match futures::future::select(cleanup, timeout).await {
        futures::future::Either::Left((result, _)) => {
            result.log_err();
        }
        futures::future::Either::Right(_) => {
            log::warn!("{} did not remove the session of a probe", harness.name());
        }
    }
    offer
}

async fn agent_offer(
    harness: Harness,
    connection: &AcpConnection,
    session_id: &schema::SessionId,
    mut options: Vec<ThreadOption>,
    model: Option<SharedString>,
) -> Option<AgentOffer> {
    let models = options
        .iter()
        .find(|option| option.category == OptionCategory::Model)
        .cloned()?;
    // Kiro's choices are only complete in a session of its own.
    let access = access_option(harness, &options)
        .filter(|_| harness != Harness::KiroCli)
        .cloned();
    let asked = model
        .and_then(|model| {
            models
                .choices
                .iter()
                .find(|choice| choice.value == model || choice.name == model)
        })
        .map(|choice| choice.value.clone());
    let mut effort_model = asked.clone().unwrap_or_else(|| models.current.clone());
    if let Some(asked) = asked.filter(|asked| *asked != models.current) {
        match select_probed_model(harness, connection, session_id, &models, &asked).await {
            Ok(Some(changed_options)) => options = changed_options,
            Ok(None) => {}
            Err(error) => {
                log::warn!(
                    "{} did not take the model {asked}: {error:#}",
                    harness.name()
                );
                effort_model = SharedString::default();
            }
        }
    }
    let effort = options
        .into_iter()
        .find(|option| option.category == OptionCategory::Thinking && !option.choices.is_empty())
        .filter(|_| !effort_model.is_empty());
    Some(AgentOffer {
        models,
        access,
        effort_model,
        effort,
    })
}

async fn select_probed_model(
    harness: Harness,
    connection: &AcpConnection,
    session_id: &schema::SessionId,
    models: &ThreadOption,
    model: &str,
) -> Result<Option<Vec<ThreadOption>>> {
    match models.source {
        OptionSource::ConfigOption => {
            let response = connection
                .request::<_, schema::SetSessionConfigOptionResponse>(
                    AGENT_METHOD_NAMES.session_set_config_option,
                    schema::SetSessionConfigOptionRequest::new(
                        session_id.clone(),
                        models.id.to_string(),
                        model,
                    ),
                )
                .await?;
            let mut options = thread_options(&response.config_options, None);
            if harness == Harness::KiroCli {
                kiro::decorate_options(&mut options, &response.config_options);
            }
            Ok(Some(options))
        }
        OptionSource::LegacyModel => {
            connection
                .request::<_, Value>(
                    SET_MODEL_METHOD,
                    serde_json::json!({"sessionId": session_id.0.as_ref(), "modelId": model}),
                )
                .await?;
            Ok(None)
        }
        OptionSource::LegacyMode => Ok(None),
    }
}

const PROBE_CLEANUP_TIME: Duration = Duration::from_secs(2);
/// What a session is called until the agent or the first message names it.
pub const UNTITLED: &str = "New session";
/// How often omp's subscription numbers are fetched while nothing happens.
const QUOTA_REFRESH_INTERVAL: Duration = Duration::from_secs(120);
/// One failed refresh says little, so the numbers are called old only later.
const QUOTA_STALE_AFTER: Duration = Duration::from_secs(300);
const OMP_USAGE_METHOD: &str = "_omp/usage";
/// The steering extension Claude Code, Codex and omp advertise in their
/// `initialize` `_meta`: a message sent during a turn joins that turn.
const STEERING_METHOD: &str = "_session/steering";
/// Kiro's legacy way to pick a model, from before config options.
const SET_MODEL_METHOD: &str = "session/set_model";
/// The most agent events applied between two redraws.
const EVENT_BATCH_SIZE: usize = 256;
const LIVE_RATE_MIN_TOKENS: f64 = 1.;

pub(in crate::thread) struct TranscriptState {
    entries: Vec<ThreadEntry>,
    user_images: HashMap<usize, Vec<Arc<Image>>>,
    user_image_numbers: HashMap<usize, Vec<usize>>,
    answer_images: HashMap<usize, Vec<AgentImage>>,
    answer_files: HashMap<usize, Vec<AgentFile>>,
    plan: Vec<PlanItem>,
    permissions: Vec<PendingPermission>,
    elicitations: Vec<elicitation::Elicitation>,
    children: ChildSessions,
    changed_files: Vec<ComputedDiff>,
    changed_file_sources: Vec<ChangedFileSource>,
    renamed_sources: Vec<(PathBuf, ChangedFileSource)>,
    recorded_changes: omp::change_log::RecordedChanges,
    command_changes: command_changes::CommandChanges,
    committed_edits: HashMap<PathBuf, CommittedFile>,
    context: Option<ContextUsage>,
    context_percent: Option<f64>,
    last_turn: Option<TurnStats>,
    last_turn_failed: bool,
    thoughts_may_be_open: bool,
    streaming_text: Option<StreamingText>,
    assistant_message_id: Option<String>,
    reported_message: Option<(usize, Option<String>)>,
    turn_credits: Option<f64>,
    kiro: Option<kiro::KiroSessionSnapshot>,
}

pub(crate) struct UncommittedFile {
    pub(crate) path: PathBuf,
    edits: Vec<Arc<FileDiff>>,
    /// The hashes of the texts omp has written, whose one edit goes from the first to the last.
    written: Vec<u64>,
    /// How many times omp had written the file when git took its last text back.
    taken_back_after: Option<usize>,
}

/// What of a file's edits the last commit has.
#[derive(Default)]
struct CommittedFile {
    edits: Vec<Arc<FileDiff>>,
    /// See [`UncommittedFile::taken_back_after`].
    taken_back_after: Option<usize>,
}

impl UncommittedFile {
    /// The file as it is when nothing in it differs from the last commit, which has `text`. That
    /// is another text than omp wrote after git took the change back.
    pub(crate) fn as_committed(mut self, text: Option<&str>) -> Self {
        if !self.written.is_empty()
            && let Some(text) = text
            && let Some(edit) = self.edits.first()
            && edit.new_text != text
        {
            self.taken_back_after = Some(self.written.len());
            self.edits = vec![Arc::new(FileDiff {
                path: edit.path.clone(),
                old_text: edit.old_text.clone(),
                new_text: text.to_string(),
            })];
        }
        self
    }

    /// The file with only those of its edits that are in `text`, the one of the last commit.
    pub(crate) fn committed_in(mut self, text: &str) -> Option<Self> {
        if !self.written.is_empty() {
            let edit = self.edits.first()?;
            let committed = FileDiff {
                path: edit.path.clone(),
                old_text: edit.old_text.clone(),
                new_text: text.to_string(),
            };
            self.edits = vec![Arc::new(committed)];
            return self.written.contains(&hash_of(text)).then_some(self);
        }
        let shown_text = as_claude_shows(text);
        let mut excerpts = Vec::new();
        // Kept with the excerpts, so that none of the pointers is used again.
        let mut known: HashMap<*const FileDiff, (Arc<FileDiff>, bool)> = HashMap::default();
        let mut committed = 0;
        for (index, edit) in self.edits.iter().enumerate() {
            add_excerpt(&mut excerpts, index, edit);
            let is_committed = excerpts.iter().all(|excerpt| {
                let (_, is_committed) =
                    known.entry(Arc::as_ptr(&excerpt.file)).or_insert_with(|| {
                        let is_committed = excerpt.is_written_in(text, &shown_text);
                        (excerpt.file.clone(), is_committed)
                    });
                *is_committed
            });
            if is_committed {
                committed = index + 1;
            }
        }
        self.edits.truncate(committed);
        (committed > 0).then_some(self)
    }
}

/// A file some of whose edits are committed, which therefore are not listed.
pub(crate) struct HiddenFile {
    committed: UncommittedFile,
    /// The edits made since, which are listed.
    later: Vec<Arc<FileDiff>>,
}

impl HiddenFile {
    pub(crate) fn path(&self) -> &Path {
        &self.committed.path
    }

    /// For a file that is not as in the last commit: what of its hidden edits that commit still
    /// has, if the disk has more of them, as after `git stash pop` or `git reset --soft`.
    /// `head` is the commit's text and `disk` the file's, `None` where there is no file.
    pub(crate) fn uncommitted_again(
        self,
        head: Option<&str>,
        disk: Option<&str>,
    ) -> Option<UncommittedFile> {
        let Self {
            mut committed,
            later,
        } = self;
        if !committed.written.is_empty() {
            let disk = disk.unwrap_or_default();
            if head == Some(disk) || !committed.written.contains(&hash_of(disk)) {
                return None;
            }
            let first = committed.edits.first()?;
            committed.edits = head
                .filter(|head| committed.written.contains(&hash_of(head)))
                .map(|head| {
                    Arc::new(FileDiff {
                        path: first.path.clone(),
                        old_text: first.old_text.clone(),
                        new_text: head.to_string(),
                    })
                })
                .into_iter()
                .collect();
            return Some(committed);
        }
        let mut edits = committed.edits.clone();
        edits.extend(later);
        let last_text = &edits.last()?.new_text;
        // How many of the edits, from the first one on, are written in the text.
        let written_in = |text: &str| {
            if last_text == text {
                return edits.len();
            }
            let file = UncommittedFile {
                path: committed.path.clone(),
                edits: edits.clone(),
                written: Vec::new(),
                taken_back_after: None,
            };
            file.committed_in(text).map_or(0, |file| file.edits.len())
        };
        let in_head = head.map_or(0, written_in);
        if in_head >= committed.edits.len() {
            return None;
        }
        let on_disk = match disk {
            // Someone has made a new file where the agent's was deleted.
            Some(disk) if head.is_none() && last_text.is_empty() && !disk.is_empty() => 0,
            Some(disk) => written_in(disk),
            None if last_text.is_empty() => edits.len(),
            None => 0,
        };
        (on_disk > in_head).then(|| {
            committed.edits.truncate(in_head);
            committed
        })
    }
}

fn hash_of(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// The first and the latest diff of a changed file, which its own goes across.
struct ChangedFileSource {
    edits: Vec<Arc<FileDiff>>,
    writes: usize,
    waits_for_edits: bool,
    /// What the edits come to if they are excerpts of the file; empty if they are whole files.
    excerpts: Vec<SourceExcerpt>,
}

/// An excerpt as the agent sent it, or what became of it when later edits touched it.
#[derive(Clone)]
struct SourceExcerpt {
    /// The index of the edit that sent it.
    edit: usize,
    combined: Option<ComputedDiff>,
    /// `combined`'s or the edit's file as Claude Code shows it, once it was asked for.
    shown: Option<Option<Arc<FileDiff>>>,
}

/// A message on its way into the running turn, which shows already.
struct JoiningMessage {
    id: usize,
    entry: usize,
    send_now: bool,
    turn_started: Option<Instant>,
}

/// Diffs a background task works on.
struct DiffJob {
    id: usize,
    files: Vec<Arc<FileDiff>>,
    _task: Task<()>,
}

/// A change of an option the agent has not answered yet.
struct PendingChoice {
    change: u64,
    option_id: SharedString,
    value: SharedString,
    /// The last value the agent is known to run, to return to when it
    /// refuses this one.
    previous: SharedString,
    previous_picked: Option<SharedString>,
    /// The agent has taken a newer value for the option, so the answer to
    /// this one no longer changes what is chosen.
    superseded: bool,
}

pub struct AgentThread {
    pub harness: Harness,
    pub directory: PathBuf,
    pub title: SharedString,
    /// What the agent has spent in this session, subagents included.
    pub cost: Option<SessionCost>,
    pub last_turn: Option<TurnStats>,
    last_turn_failed: bool,
    last_turn_stopped: bool,
    /// omp's subscription reports for every account it can use; the footer
    /// picks the ones of the model's provider.
    pub quota_reports: Option<Value>,
    pub quota_reports_stale: bool,
    pub quota_reports_time: Option<chrono::DateTime<chrono::Utc>>,
    /// The limits an agent with the `quota` capability reports. `None` until it
    /// answered.
    pub agent_quota: Option<AgentQuota>,
    agent_quota_told_at: Option<Instant>,
    /// The same by the clock, to show it.
    pub agent_quota_time: Option<chrono::DateTime<chrono::Utc>>,
    /// The plan of the account, as the agent reports it.
    pub agent_plan: Option<SharedString>,
    title_source: TitleSource,
    title_asked: bool,
    _title: Task<()>,
    /// Whether Flint allows every tool call the agent asks about.
    approves_all_tools: bool,
    quota_unsupported: bool,
    /// The prompt the agent works on.
    turn: Option<RunningTurn>,
    /// The session being opened, if one is.
    loading: Option<Loading>,
    /// Tells the answer to an abandoned request for a session from the one
    /// the thread waits for.
    loading_id: usize,
    pub status: ThreadStatus,
    pub entries: Transcript,
    /// The end of the stored conversation, which shows in the place of the entries until the
    /// agent has replayed them.
    stored_tail: Option<Rc<[ThreadEntry]>>,
    /// The model the stored session ran, to show until the agent tells its options.
    stored_model: Option<ThreadOption>,
    pub plan: Vec<PlanItem>,
    pub options: Vec<ThreadOption>,
    /// The commands the agent offers, its own and those it lists through an
    /// extension, without the ones only its terminal can run.
    pub commands: Vec<SlashCommand>,
    agent_commands: Vec<SlashCommand>,
    extension_commands: Vec<SlashCommand>,
    pub context: Option<ContextUsage>,
    /// How full the context is when the agent reports only a share of it,
    /// as Kiro does.
    pub context_percent: Option<f64>,
    /// The Kiro credits this session spent.
    pub credits: Option<f64>,
    turn_credits: Option<f64>,
    pub permissions: Vec<PendingPermission>,
    /// Forms the agent waits on, such as omp's `ask` and plan approval.
    pub elicitations: Vec<elicitation::Elicitation>,
    /// The id of the assistant message being written, so that the next
    /// message of the same turn starts an entry of its own.
    assistant_message_id: Option<String>,
    stopped_on_restore: HashSet<SharedString>,
    /// The transcript entry and id of the user message being reported, so
    /// that the next one starts an entry of its own.
    reported_message: Option<(usize, Option<String>)>,
    /// What the running turn was sent, to know it when the agent echoes it.
    sent_messages: Vec<SentMessage>,
    echoed_message_id: Option<String>,
    /// omp's settings and the moves only its terminal offers.
    pub omp: omp::OmpState,
    /// The command the agent was started with, which omp's command line and
    /// terminal run as well.
    agent_command: AgentCommand,
    /// Whether it is known yet how to start the agent.
    has_agent_command: bool,
    launcher: Arc<dyn AgentLauncher>,
    client_version: String,
    startup_model: Option<SharedString>,
    startup_effort: Option<SharedString>,
    startup_mode: Option<SharedString>,
    /// The stored session the thread starts with instead of a new one.
    restored_session: Option<PastSession>,
    options_to_restore: Vec<sessions::ChosenOption>,
    session_is_new: bool,
    show_running_session: Option<ShowRunningSession>,
    pub accepts_images: bool,
    /// Whether mentioned files can travel inside the prompt.
    accepts_embedded_context: bool,
    /// Whether a message sent during a turn can join it.
    pub supports_steering: bool,
    changed_files: Vec<ComputedDiff>,
    /// What each of the changed files was worked out from.
    changed_file_sources: Vec<ChangedFileSource>,
    /// The old paths of renamed files, which are not listed on their own.
    renamed_sources: Vec<(PathBuf, ChangedFileSource)>,
    /// Whether a tool changed so that the changed files may be others now.
    changed_files_are_stale: bool,
    subagents_changed: bool,
    /// How many commands of subagents, and how many subagents, had finished when last told.
    finished_subagent_work: (usize, usize),
    recorded_changes: omp::change_log::RecordedChanges,
    command_changes: command_changes::CommandChanges,
    committed_edits: HashMap<PathBuf, CommittedFile>,
    work_trail: working_folder::WorkTrail,
    followed_changes: omp::change_log::FollowedChanges,
    #[cfg(test)]
    changed_file_refreshes: usize,
    diff_jobs: Vec<DiffJob>,
    next_diff_job: usize,
    /// Whether a thought was opened since the open ones were last closed.
    thoughts_may_be_open: bool,
    streaming_text: Option<StreamingText>,
    /// Whether the session is shown and its window is visible.
    on_screen: bool,
    /// The message a new session starts with, which shows while the session is
    /// being opened.
    opening_prompt: Option<UserMessage>,
    /// A message the agent did not have the session for, sent again once it is loaded.
    lost_prompt: Option<UserMessage>,
    /// The model the session started with or the user chose since. Claude Code and Codex also
    /// change it by themselves, such as to plan with another one.
    picked_model: Option<SharedString>,
    /// Which of the agent's messages the last thought chunk belonged to.
    thought_message_id: Option<String>,
    /// What the last message gave to `/model`, which makes the change that follows the user's.
    sent_model_command: Option<String>,
    queue: MessageQueue,
    /// What waited in the session the thread left last, until its owner stores it.
    left_messages: Vec<UserMessage>,
    /// The entry of the message that the agent worked on or that waited for a sign-in when the
    /// agent went away.
    cut_off_at: Option<usize>,
    joining_messages: Vec<JoiningMessage>,
    next_joining_message: usize,
    send_now_joining: bool,
    /// Images pasted for the next message, sent after its text.
    pending_images: Vec<Arc<Image>>,
    /// Subagents that run as child sessions, of this session or of each
    /// other.
    pub children: ChildSessions,
    pub features: AgentFeatures,
    effort_raise: Option<claude::EffortRaise>,
    /// Changes of options the agent has yet to answer, oldest first.
    pending_choices: Vec<PendingChoice>,
    option_changes: u64,
    /// Whether the options changed since the listeners were last told.
    options_have_changed: bool,
    kiro: Option<kiro::KiroState>,
    connection: Option<Rc<AcpConnection>>,
    hibernated: bool,
    reattaching: bool,
    session_id: Option<schema::SessionId>,
    language_registry: Option<Arc<LanguageRegistry>>,
    fs: Option<Arc<dyn Fs>>,
    _events: Task<()>,
    _turn: Task<()>,
    _quota_fetch: Task<()>,
    _quota_timer: Task<()>,
    _kiro_models_wait: Task<()>,
}

impl EventEmitter<ThreadEvent> for AgentThread {}

impl AgentThread {
    /// Starts an agent with a new session, and sends it `prompt`.
    pub fn start(
        options: StartOptions,
        prompt: Option<String>,
        launcher: Arc<dyn AgentLauncher>,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let prompt = prompt.map(UserMessage::from);
        let options = with_extension(options);
        let mut this = Self::new(options, prompt, None, launcher, language_registry, cx);
        this.start_agent(cx);
        this
    }

    /// Starts an agent with a new session, and sends it `message` with its images.
    pub fn start_with_message(
        options: StartOptions,
        message: UserMessage,
        launcher: Arc<dyn AgentLauncher>,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(
            with_extension(options),
            Some(message),
            None,
            launcher,
            language_registry,
            cx,
        );
        this.start_agent(cx);
        this
    }

    /// Starts an agent that goes on in a session it stored: one of another
    /// day, or one whose agent went away.
    pub fn restore(
        options: StartOptions,
        session: PastSession,
        launcher: Arc<dyn AgentLauncher>,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(
            with_extension(options),
            None,
            Some(session),
            launcher,
            language_registry,
            cx,
        );
        this.start_agent(cx);
        this
    }

    /// Like [`Self::restore`], but the agent waits for [`Self::start_stored`], which tells how to
    /// start it.
    pub fn stored(
        harness: Harness,
        session: PastSession,
        client_version: String,
        launcher: Arc<dyn AgentLauncher>,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let options = StartOptions {
            harness,
            command: AgentCommand {
                program: harness.program().into(),
                arguments: Vec::new(),
                environment: Vec::new(),
            },
            directory: session.cwd.clone(),
            model: None,
            effort: None,
            mode: None,
            client_version,
        };
        let mut this = Self::new(
            options,
            None,
            Some(session),
            launcher,
            language_registry,
            cx,
        );
        this.has_agent_command = false;
        this
    }

    fn new(
        options: StartOptions,
        prompt: Option<UserMessage>,
        restored_session: Option<PastSession>,
        launcher: Arc<dyn AgentLauncher>,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let StartOptions {
            harness,
            mut command,
            directory,
            model,
            effort,
            mode,
            client_version,
        } = options;
        // omp takes this one when it starts.
        if harness == Harness::Omp
            && let Some(mode) = &mode
            && (mode == YOLO || Some(mode.as_ref()) == asking_value(harness))
        {
            omp::set_approval_mode(&mut command, mode == YOLO);
        }
        let restored_title = restored_session
            .as_ref()
            .and_then(|session| session.title.clone());
        let title_source = if restored_title.is_some() {
            TitleSource::Agent
        } else {
            TitleSource::FirstMessage
        };
        let has_restored_session = restored_session.is_some();
        let title = restored_title.unwrap_or_else(|| {
            crate::harness::session_title(prompt.as_ref().map(|prompt| prompt.text.as_ref()))
        });
        let mut this = Self {
            harness,
            directory: directory.clone(),
            title,
            cost: None,
            last_turn: None,
            quota_reports: None,
            quota_reports_stale: false,
            quota_reports_time: None,
            agent_quota: None,
            agent_quota_told_at: None,
            agent_quota_time: None,
            agent_plan: None,
            title_source,
            title_asked: false,
            quota_unsupported: false,
            turn: None,
            loading: Some(if has_restored_session {
                Loading::Restored
            } else {
                Loading::First
            }),
            loading_id: 0,
            status: ThreadStatus::Starting,
            entries: Transcript::default(),
            stored_tail: None,
            stored_model: None,
            plan: Vec::new(),
            options: Vec::new(),
            commands: Vec::new(),
            agent_commands: Vec::new(),
            extension_commands: match harness {
                Harness::KiroCli => kiro::local_commands(),
                Harness::Omp => omp::local_commands(),
                Harness::ClaudeCode | Harness::Codex => Vec::new(),
            },
            context: None,
            context_percent: None,
            credits: None,
            last_turn_failed: false,
            last_turn_stopped: false,
            turn_credits: None,
            permissions: Vec::new(),
            elicitations: Vec::new(),
            assistant_message_id: None,
            stopped_on_restore: HashSet::new(),
            reported_message: None,
            sent_messages: Vec::new(),
            echoed_message_id: None,
            omp: omp::OmpState::new((harness == Harness::Omp).then(|| {
                Arc::new(omp::ProcessOmpCli::new(
                    &command,
                    &directory,
                    cx.background_executor().clone(),
                )) as Arc<dyn omp::OmpCli>
            })),
            agent_command: command.clone(),
            has_agent_command: true,
            launcher,
            client_version,
            startup_model: model,
            startup_effort: effort,
            startup_mode: mode,
            restored_session,
            options_to_restore: Vec::new(),
            session_is_new: !has_restored_session,
            show_running_session: None,
            accepts_images: false,
            accepts_embedded_context: false,
            supports_steering: false,
            changed_files: Vec::new(),
            changed_file_sources: Vec::new(),
            renamed_sources: Vec::new(),
            changed_files_are_stale: false,
            subagents_changed: false,
            finished_subagent_work: (0, 0),
            recorded_changes: Default::default(),
            command_changes: Default::default(),
            committed_edits: HashMap::default(),
            work_trail: working_folder::WorkTrail::new(options.harness),
            followed_changes: Default::default(),
            #[cfg(test)]
            changed_file_refreshes: 0,
            diff_jobs: Vec::new(),
            next_diff_job: 0,
            thoughts_may_be_open: false,
            streaming_text: None,
            on_screen: true,
            opening_prompt: None,
            lost_prompt: None,
            picked_model: None,
            thought_message_id: None,
            sent_model_command: None,
            queue: MessageQueue::default(),
            left_messages: Vec::new(),
            cut_off_at: None,
            joining_messages: Vec::new(),
            next_joining_message: 0,
            send_now_joining: false,
            pending_images: Vec::new(),
            children: ChildSessions::default(),
            features: AgentFeatures::default(),
            effort_raise: None,
            pending_choices: Vec::new(),
            option_changes: 0,
            approves_all_tools: harness == Harness::Omp && omp::starts_in_yolo(&command),
            options_have_changed: false,
            kiro: (harness == Harness::KiroCli).then(|| {
                kiro::KiroState::new(Arc::new(kiro::commands::ProcessKiroCli::new(
                    &command,
                    &directory,
                    cx.background_executor().clone(),
                )))
            }),
            connection: None,
            hibernated: false,
            reattaching: false,
            session_id: None,
            language_registry,
            fs: workspace::AppState::try_global(cx).map(|app_state| app_state.fs.clone()),
            _events: Task::ready(()),
            _title: Task::ready(()),
            _turn: Task::ready(()),
            _quota_fetch: Task::ready(()),
            _quota_timer: Task::ready(()),
            _kiro_models_wait: Task::ready(()),
        };
        if let Some(prompt) = prompt {
            this.push_user_message(&prompt);
            this.opening_prompt = Some(prompt);
        }
        // Most changes are followed by a notification, which so tells of the
        // entries as well.
        cx.observe_self(Self::publish).detach();
        if harness == Harness::KiroCli {
            cx.on_release(|this, cx| this.remove_kiro_checkpoints(cx))
                .detach();
        }
        this
    }

    /// Starts the agent of a [`Self::stored`] session. Its process is made in the background, as
    /// that copies the memory map of the whole app.
    pub fn start_stored(&mut self, mut command: AgentCommand, cx: &mut Context<Self>) {
        let launcher = self.launcher.clone();
        let harness = self.harness;
        let directory = self.directory.clone();
        let fs = self.fs.clone();
        let executor = cx.background_executor().clone();
        if harness == Harness::Omp {
            omp::set_approval_mode(&mut command, self.approves_all_tools);
        }
        self._turn = cx.spawn(async move |this, cx| {
            let (command, transport) = cx
                .background_spawn(async move {
                    let command = command_with_extension(harness, command);
                    let transport = match fs {
                        Some(fs) if !fs.is_dir(&directory).await => {
                            Err(anyhow!(folder_is_gone(&directory)))
                        }
                        _ => match launcher.resolve(command.clone(), &executor).await {
                            Ok(launched) => launcher
                                .launch(&launched, &directory, &executor)
                                .map(|transport| (launched.program, transport)),
                            Err(error) => Err(error),
                        },
                    };
                    (command, transport)
                })
                .await;
            this.update(cx, |this, cx| {
                this.set_agent_command(command, cx);
                this.connect(transport, cx);
            })
            .ok();
        });
    }

    fn set_agent_command(&mut self, command: AgentCommand, cx: &App) {
        let executor = cx.background_executor();
        if self.harness == Harness::Omp {
            let cli = omp::ProcessOmpCli::new(&command, &self.directory, executor.clone());
            self.omp.cli = Some(Arc::new(cli));
        }
        if let Some(kiro) = &mut self.kiro {
            let cli =
                kiro::commands::ProcessKiroCli::new(&command, &self.directory, executor.clone());
            kiro.cli = Some(kiro::CliHandle(Arc::new(cli)));
        }
        self.agent_command = command;
        self.has_agent_command = true;
    }

    pub fn has_agent_command(&self) -> bool {
        self.has_agent_command
    }

    /// Starts the agent's process, in the place of the one before it, and opens the thread's
    /// first session with it.
    fn start_agent(&mut self, cx: &mut Context<Self>) {
        if self.launcher.resolves(&self.agent_command) {
            self.start_stored(self.agent_command.clone(), cx);
            return;
        }
        let launcher = self.launcher.clone();
        let command = self.agent_command.clone();
        let directory = self.directory.clone();
        let executor = cx.background_executor().clone();
        let program = command.program.clone();
        self._turn = cx.spawn(async move |this, cx| {
            let launched = cx
                .background_spawn(async move {
                    launcher
                        .launch(&command, &directory, &executor)
                        .map(|transport| (program, transport))
                })
                .await;
            this.update(cx, |this, cx| this.connect(launched, cx)).ok();
        });
    }

    /// `launched` is the agent and the program it runs.
    fn connect(
        &mut self,
        launched: Result<(PathBuf, acp::AgentTransport)>,
        cx: &mut Context<Self>,
    ) {
        let harness = self.harness;
        let executor = cx.background_executor().clone();
        let (launched_program, transport) = match launched {
            Ok(launched) => launched,
            Err(error) => {
                self.fail(format!("{error:#}"), cx);
                return;
            }
        };
        let (connection, events) = AcpConnection::new(transport, &executor);
        let events = events.into_batches(EVENT_BATCH_SIZE);
        self.connection = Some(connection.clone());
        self._events = cx.spawn(async move |this, cx| {
            let mut batches = events;
            while let Some(batch) = batches.next().await {
                if this
                    .update(cx, |this, cx| this.handle_events(batch, cx))
                    .is_err()
                {
                    break;
                }
                // A long session replays faster than it is applied, and the
                // window has to draw and take input meanwhile.
                smol::future::yield_now().await;
            }
        });
        let client_meta = client_meta_for(harness, &self.launcher.home_directory());
        if let (Some(kiro), Some(meta)) = (self.kiro.as_mut(), client_meta.as_ref()) {
            kiro.checkpoints_on_start = kiro::checkpoints::enabled_in(meta);
        }
        let program = self.agent_command.program.clone();
        let client_version = self.client_version.clone();
        let note = {
            let launcher = self.launcher.clone();
            let command = self.agent_command.clone();
            let launched_program = launched_program.clone();
            move |outcome| {
                let launcher = launcher.clone();
                let command = command.clone();
                let launched_program = launched_program.clone();
                executor
                    .spawn({
                        let executor = executor.clone();
                        async move {
                            launcher
                                .note_start(command, launched_program, outcome, &executor)
                                .await
                        }
                    })
                    .detach();
            }
        };
        let started = Instant::now();
        let is_npx = launched_program
            .file_name()
            .is_some_and(|name| name == "npx");
        let through = if is_npx { "npx" } else { "its own program" };
        self._turn = cx.spawn(async move |this, cx| {
            let opened = async {
                let initialize = connection
                    .initialize(client_version, client_meta, harness == Harness::Omp)
                    .await;
                note(if initialize.is_ok() {
                    StartOutcome::Answered
                } else {
                    StartOutcome::Failed
                });
                let initialize = initialize?;
                log::info!(
                    "{} answered {} ms after it was started through {through}",
                    harness.name(),
                    started.elapsed().as_millis()
                );
                acp::ensure_supported_protocol(&initialize)?;
                // Kept even when the session fails: a missing login is
                // answered with the sign-ins it lists.
                let mut features = AgentFeatures::from_initialize(&initialize);
                if harness == Harness::KiroCli {
                    kiro::run_sign_in_in_terminal(&mut features, &program);
                }
                if harness == Harness::Omp {
                    omp::run_sign_in_in_terminal(&mut features, &initialize, &program);
                }
                this.update(cx, |this, cx| {
                    this.features = features;
                    if let Some(kiro) = this.kiro.as_mut() {
                        kiro.read_initialize(&initialize);
                        this.extension_commands = kiro.local_commands();
                    }
                    this.merge_commands();
                    let prompt_capabilities = &initialize.agent_capabilities.prompt_capabilities;
                    this.accepts_images = prompt_capabilities.image;
                    this.accepts_embedded_context = prompt_capabilities.embedded_context;
                    this.supports_steering = initialize
                        .meta
                        .as_ref()
                        .and_then(|meta| meta.get("steering"))
                        .and_then(|steering| steering.get("supported"))
                        .and_then(Value::as_bool)
                        == Some(true);
                    this.request_first_session(&connection, cx)
                })?
                .await
            }
            .await;
            if opened.is_ok() {
                note(StartOutcome::OpenedSession);
            }
            log::info!(
                "{} {} its session {} ms after it was started",
                harness.name(),
                if opened.is_ok() {
                    "opened"
                } else {
                    "did not open"
                },
                started.elapsed().as_millis()
            );
            Self::enter_first_session(this, opened, |error| format!("{error:#}"), cx).await;
        });
    }

    /// Whether a message can have images. An agent that is still starting has not said yet whether
    /// it takes them.
    pub(crate) fn may_accept_images(&self) -> bool {
        self.accepts_images || matches!(self.loading, Some(Loading::First | Loading::Restored))
    }

    /// Adds images to the next message, as a pasted screenshot goes with the
    /// message in the terminal.
    pub fn attach_images(&mut self, images: Vec<Arc<Image>>) {
        if self.may_accept_images() {
            self.pending_images.extend(images);
        }
    }

    /// Sends a message: it starts a turn, joins the running turn when the
    /// agent supports steering, or waits for the running turn to end.
    pub fn send(&mut self, text: String, cx: &mut Context<Self>) {
        if self.harness == Harness::Omp && self.omp.in_terminal {
            return;
        }
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        if self.runs_command_itself(&text)
            && (self.run_kiro_command(&text, cx) || self.run_omp_local_command(&text, cx))
        {
            // A command that sends a message takes the images along.
            if !std::mem::take(&mut self.pending_images).is_empty() {
                self.push_notice(
                    "Images do not go with this command, so it left them out.",
                    false,
                );
            }
            return;
        }
        if self.hibernated {
            self.wake(cx);
        }
        let refused = self.refuse_message_request(&text, cx);
        if self.harness == Harness::Omp {
            self.capture_omp_loop_prompt(&text);
        }
        let message = self.message_with_images(text);
        // A message says that the user goes on, after a Stop too. It goes first then, whether or
        // not the turn has ended by now.
        let goes_first = refused || (self.queue.waits_for_the_user() && self.is_stopping());
        self.queue.resume();
        if self.can_start_turn() {
            self.start_turn(message, cx);
        } else if self.queue.is_empty() && self.turn_can_take(&message) {
            self.join_turn(message, cx);
        } else if self.awaits_opening_prompt() {
            self.show_user_message(&message, cx);
            self.opening_prompt = Some(message);
        } else if goes_first {
            self.queue.push_front(message);
        } else {
            self.queue.push(message);
        }
        cx.notify();
    }

    /// The message `text` with the images attached to it.
    fn message_with_images(&mut self, text: String) -> UserMessage {
        UserMessage {
            text: text.into(),
            images: std::mem::take(&mut self.pending_images),
        }
    }

    fn push_user_entry(&mut self, text: impl Into<SharedString>) {
        self.entries.push(ThreadEntry::User { text: text.into() });
    }

    fn push_user_message(&mut self, message: &UserMessage) {
        self.push_user_entry(message.text.clone());
        let index = self.entries.len().saturating_sub(1);
        self.entries.set_user_images(index, message.images.clone());
    }

    pub fn awaits_answer(&self) -> bool {
        self.permissions.is_empty() && !self.elicitations.is_empty()
    }

    /// Whether a command or subagent runs on in the background without a turn.
    pub fn has_background_work(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| matches!(entry, ThreadEntry::Tool(tool) if tool.background))
            || self.children.any_running()
            || self.has_unfinished_subagents()
    }

    /// What the background work is called, such as the command that runs on.
    pub fn background_work_label(&self) -> Option<SharedString> {
        self.entries.iter().find_map(|entry| match entry {
            ThreadEntry::Tool(tool) if tool.background => Some(match self.harness {
                Harness::Omp => {
                    omp::tool_header(tool).map_or_else(|| tool.title.clone(), |view| view.label)
                }
                Harness::ClaudeCode | Harness::Codex | Harness::KiroCli => tool.title.clone(),
            }),
            _ => None,
        })
    }

    /// Whether a turn the agent keeps open waits only on background work.
    pub fn is_waiting_for_background(&self) -> bool {
        self.harness == Harness::Omp
            && self.turn.is_some()
            && !self.is_stopping()
            && self.has_background_work()
            && matches!(self.entries.last(), Some(ThreadEntry::Assistant { .. }))
    }

    pub fn last_turn_failed(&self) -> bool {
        self.last_turn_failed
    }

    /// Whether the user stopped the last turn that ended.
    pub fn last_turn_stopped(&self) -> bool {
        self.last_turn_stopped
    }

    /// Whether the first message of this run still has to be answered.
    pub fn awaits_first_answer(&self) -> bool {
        self.opening_prompt.is_some()
    }

    /// What the agent asks the user first.
    pub fn open_question(&self) -> Option<SharedString> {
        let permission = self
            .permissions
            .first()
            .map(|request| request.title.clone());
        permission.or_else(|| Some(self.elicitations.first()?.question()))
    }

    /// Shows a message and starts a turn with it.
    fn start_turn(&mut self, message: UserMessage, cx: &mut Context<Self>) {
        self.show_user_message(&message, cx);
        self.run_turn(message, cx);
    }

    /// Shows a message and hands it to the running turn, for which
    /// [`Self::turn_can_take`] says whether it can.
    fn join_turn(&mut self, message: UserMessage, cx: &mut Context<Self>) {
        self.show_user_message(&message, cx);
        if self.supports_steering {
            self.steer(message, cx);
        } else {
            self.kiro_steer(message, cx);
        }
    }

    fn join_turn_now(&mut self, message: UserMessage, cx: &mut Context<Self>) {
        self.show_user_message(&message, cx);
        self.send_now_joining = true;
        if self.supports_steering {
            self.steer(message, cx);
        } else {
            self.kiro_steer(message, cx);
        }
    }

    fn mention_delivery(&self) -> MentionDelivery {
        mentions::delivery(self.harness, self.accepts_embedded_context)
    }

    /// Hands a message, which the last entry shows, to the running turn. When
    /// the turn has already ended, or the agent turns the message down, it
    /// waits for a turn of its own.
    fn steer(&mut self, message: UserMessage, cx: &mut Context<Self>) {
        let joining = self.note_joining_message();
        let (Some(connection), Some(session_id)) = (
            self.connection.as_ref().map(Rc::downgrade),
            self.session_id.clone(),
        ) else {
            self.queue_refused_message(joining, message, cx);
            return;
        };
        self.note_sent_message(&message.text);
        cx.emit(ThreadEvent::MessageSent);
        let prompt = self.prompt_blocks(&message, cx);
        // Detached, so it holds the connection only while sending: an agent
        // that never answers must not stay running after its thread is gone.
        cx.spawn(async move |this, cx| {
            let prompt = prompt.await;
            let Some(connection) = connection.upgrade() else {
                return;
            };
            let response = connection.request::<_, Value>(
                STEERING_METHOD,
                serde_json::json!({
                    "sessionId": session_id.0.as_ref(),
                    "prompt": prompt,
                    "_meta": {"steering": {"idleBehavior": "promptRequired"}},
                }),
            );
            drop(connection);
            let response = response.await;
            this.update(cx, |this, cx| {
                let outcome = match &response {
                    Ok(response) => response.get("outcome").and_then(Value::as_str),
                    Err(error) => {
                        log::info!("the agent did not take a message mid-turn: {error:#}");
                        if acp::is_method_missing(error) {
                            this.supports_steering = false;
                        }
                        None
                    }
                };
                if matches!(outcome, Some("injected" | "startedNewTurn")) {
                    this.take_joining_message(joining);
                    if let Some(turn) = &mut this.turn {
                        turn.generation.note_steered(cx.background_executor().now());
                    }
                } else {
                    this.queue_refused_message(joining, message, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Notes that the message the last entry shows is on its way into the
    /// running turn. The id it returns tells the message when the agent took
    /// it or not.
    fn note_joining_message(&mut self) -> usize {
        self.next_joining_message += 1;
        let send_now = std::mem::take(&mut self.send_now_joining);
        self.joining_messages.push(JoiningMessage {
            id: self.next_joining_message,
            entry: self.entries.len().saturating_sub(1),
            send_now,
            turn_started: self.turn.as_ref().map(|turn| turn.started),
        });
        self.next_joining_message
    }

    /// The message that was on its way into a turn. `None` when the thread has
    /// left the session meanwhile.
    fn take_joining_message(&mut self, id: usize) -> Option<JoiningMessage> {
        let index = self
            .joining_messages
            .iter()
            .position(|joining| joining.id == id)?;
        Some(self.joining_messages.remove(index))
    }

    /// Queues a message the running turn did not take, and shows it again only
    /// when it is sent.
    fn queue_refused_message(
        &mut self,
        joining: usize,
        message: UserMessage,
        cx: &mut Context<Self>,
    ) {
        let Some(joining) = self.take_joining_message(joining) else {
            return;
        };
        self.remove_entry(joining.entry);
        if joining.send_now {
            self.queue.push_front(message);
            let still_runs = self
                .turn
                .as_ref()
                .is_some_and(|turn| Some(turn.started) == joining.turn_started);
            if self.can_start_turn() {
                self.run_waiting_work(cx);
            } else if still_runs && !self.is_stopping() && !self.queue.waits_for_the_user() {
                self.stop_turn(cx);
            }
        } else {
            self.queue.push(message);
            self.run_waiting_work(cx);
        }
        cx.notify();
    }

    fn remove_entry(&mut self, index: usize) {
        self.entries.remove(index);
        let shifted = |entry: usize| if entry > index { entry - 1 } else { entry };
        for joining in &mut self.joining_messages {
            joining.entry = shifted(joining.entry);
        }
        self.sent_messages.retain(|sent| sent.entry != Some(index));
        for sent in &mut self.sent_messages {
            sent.entry = sent.entry.map(shifted);
        }
        self.reported_message = self
            .reported_message
            .take()
            .filter(|(entry, _)| *entry != index)
            .map(|(entry, id)| (shifted(entry), id));
        if let Some(kiro) = &mut self.kiro {
            kiro.entry_removed(index);
        }
    }

    /// What is sent for a message: its text with what it mentions, then its
    /// images.
    fn prompt_blocks(&self, message: &UserMessage, cx: &App) -> Task<Vec<ContentBlock>> {
        let text = message.text.clone();
        let images = message.images.clone();
        let delivery = self.mention_delivery();
        let directory = self.directory.clone();
        let fs = self.fs.clone();
        cx.background_spawn(async move {
            let mut blocks = mentions::prompt_blocks(&text, &directory, delivery, fs).await;
            blocks.extend(images.iter().map(|image| {
                ContentBlock::Image(schema::ImageContent::new(
                    base64::engine::general_purpose::STANDARD.encode(&image.bytes),
                    image.format.mime_type(),
                ))
            }));
            blocks
        })
    }

    /// Starts a turn with a message the transcript already shows.
    fn run_turn(&mut self, message: UserMessage, cx: &mut Context<Self>) {
        let (Some(connection), Some(session_id)) =
            (self.connection.clone(), self.session_id.clone())
        else {
            return;
        };
        self.cut_off_at = None;
        self.last_turn_failed = false;
        let mut turn = RunningTurn::new(self.cost.as_ref(), MidTurnMessages::Join);
        turn.message = Some(message.clone());
        turn.asked_before = self.open_requests().cloned().collect();
        turn.generation.begin(cx.background_executor().now());
        match self.turn.take() {
            Some(previous) => {
                previous.generation.finish();
            }
            None => self.assistant_message_id = None,
        }
        self.turn = Some(turn);
        self.turn_credits = None;
        self.note_sent_message(&message.text);
        cx.emit(ThreadEvent::MessageSent);
        self.settle_status(cx);
        let effort_request = self.raise_effort_for(&message.text);
        let prompt = self.prompt_blocks(&message, cx);
        self._turn = cx.spawn(async move |this, cx| {
            if let Some((change, effort_request)) = effort_request {
                let result = effort_request
                    .await
                    .context("Could not raise the effort for ultrathink");
                this.update(cx, |this, cx| {
                    if !this.finish_option_change(change, result, cx) {
                        this.effort_raise = None;
                    }
                })
                .ok();
            }
            let prompt = prompt.await;
            // A cancel sent before the prompt stops nothing, so a prompt the
            // user stopped by now is not sent at all.
            let is_stopped = this
                .update(cx, |this, cx| {
                    let is_stopped = this.is_stopping();
                    if is_stopped {
                        let response = schema::PromptResponse::new(schema::StopReason::Cancelled);
                        this.finish_turn(Ok(response), cx);
                    }
                    is_stopped
                })
                .unwrap_or(true);
            if is_stopped {
                return;
            }
            let request = schema::PromptRequest::new(session_id, prompt);
            let response: Result<schema::PromptResponse> = connection
                .request(AGENT_METHOD_NAMES.session_prompt, request)
                .await;
            this.update(cx, |this, cx| this.finish_turn(response, cx))
                .ok();
        });
    }

    pub fn live_tokens_per_second(&self) -> Option<f64> {
        match &self.status {
            ThreadStatus::Working { .. } => self.turn.as_ref()?.generation.live_rate(),
            _ => None,
        }
    }

    /// The pictures that follow the text of an answer.
    pub(crate) fn answer_images(&self, index: usize) -> &[AgentImage] {
        if self.stored_tail.is_some() {
            return &[];
        }
        self.entries.answer_images(index)
    }

    /// The files that came with an answer.
    pub(crate) fn answer_files(&self, index: usize) -> &[AgentFile] {
        if self.stored_tail.is_some() {
            return &[];
        }
        self.entries.answer_files(index)
    }

    fn finish_turn(&mut self, response: Result<schema::PromptResponse>, cx: &mut Context<Self>) {
        if response.is_err() && self.is_agent_gone() {
            // The connection's end follows, which says why and ends the rest.
            return;
        }
        if self.turn.is_none() {
            return;
        }
        if let Err(error) = &response
            && acp::is_resource_not_found(error)
            && self.load_lost_session(cx)
        {
            return;
        }
        self.show_held_kiro_text(cx);
        let Some(mut turn) = self.turn.take() else {
            return;
        };
        if let Some(asked) = self.sent_model_command.take()
            && let Some(model) = self.current_model_if_called(&asked)
            && self.picked_model.as_ref() != Some(&model)
        {
            self.picked_model = Some(model);
            self.options_have_changed = true;
        }
        let failed = response.is_err();
        self.followed_changes.fall_behind();
        self.last_turn_failed = failed;
        let prompt_entry = self.sent_messages.first().and_then(|sent| sent.entry);
        self.sent_messages.clear();
        self.flush_streamed_text(cx);
        self.end_thoughts();
        self.restore_effort(cx);
        let was_cancelled = matches!(
            &response,
            Ok(response) if response.stop_reason == schema::StopReason::Cancelled
        );
        self.last_turn_stopped = was_cancelled || turn.is_stopping();
        let ended_early = match &response {
            Ok(response) => response.stop_reason != schema::StopReason::EndTurn,
            Err(_) => true,
        };
        if ended_early {
            self.cancel_open_tools_of_turn();
        } else {
            self.entries.update_each(|entry| match entry {
                // The other agents say themselves what goes on in the background.
                ThreadEntry::Tool(tool)
                    if matches!(self.harness, Harness::Codex | Harness::ClaudeCode)
                        && tool.kind == ToolKind::Execute
                        && !tool.background
                        && matches!(
                            tool.status,
                            ToolCallStatus::Pending | ToolCallStatus::InProgress
                        ) =>
                {
                    tool.background = true;
                    true
                }
                _ => false,
            });
        }
        if was_cancelled {
            self.cancel_child_tools_of_turn();
            self.cancel_children_of_turn(cx.background_executor().now());
        }
        // A subagent in the background goes on without the turn, and so does
        // its question.
        self.turn_down_requests(|this, child| {
            !child
                .and_then(|child| this.children.get(child))
                .is_some_and(|child| child.is_running())
        });
        // Taken whatever the outcome, so that it cannot silence a later turn's error.
        let kiro_error_shown = self.take_kiro_turn_error();
        let kiro_usage = self.take_kiro_turn_usage();
        let generated = std::mem::take(&mut turn.generation).finish();
        let merge_outcome = match &response {
            Ok(response) if response.stop_reason == schema::StopReason::Cancelled => {
                kiro::commands::TurnOutcome::Cancelled
            }
            Ok(_) => kiro::commands::TurnOutcome::Finished,
            Err(_) => kiro::commands::TurnOutcome::Failed,
        };
        let mut failure = None;
        match response {
            Ok(response) => {
                let notice = match response.stop_reason {
                    schema::StopReason::MaxTokens => Some("The agent hit its token limit."),
                    schema::StopReason::MaxTurnRequests => {
                        Some("The agent hit its limit of requests for one turn.")
                    }
                    schema::StopReason::Refusal => Some("The agent refused to continue."),
                    schema::StopReason::Cancelled => Some("Stopped."),
                    _ => None,
                };
                if let Some(notice) = notice {
                    self.entries.push(ThreadEntry::Notice {
                        text: notice.into(),
                        is_error: false,
                    });
                }
                if let Some(stats) = self.turn_stats(
                    &turn,
                    response.usage.as_ref().or(kiro_usage.as_ref()),
                    &generated,
                ) {
                    self.entries.push(ThreadEntry::TurnEnd(stats.clone()));
                    self.last_turn = Some(stats);
                }
            }
            Err(error) => {
                let message = self
                    .limit_reached(&error)
                    .unwrap_or_else(|| format!("{error:#}"));
                let waits_for_login =
                    sessions::is_auth_error(&message) && !self.features.auth_methods.is_empty();
                // The next message would most likely fail the same way. A turn
                // ended for the sake of a queued message still makes way for it.
                if !turn.is_stopping() && !waits_for_login {
                    self.queue.pause();
                }
                if waits_for_login {
                    self.opening_prompt = turn.message.take();
                    failure = Some(message);
                } else if turn.resent && acp::is_resource_not_found(&error) {
                    self.cut_off_at = self.last_user_entry();
                    failure = Some(message);
                } else if !kiro_error_shown {
                    // Kiro already showed why the turn failed; its prompt error
                    // only repeats it as "Internal error".
                    self.entries.push(ThreadEntry::Notice {
                        text: message.into(),
                        is_error: true,
                    });
                }
            }
        }
        let previous_status = self.status.clone();
        if let Some(reason) = failure {
            self.status = ThreadStatus::Failed(reason.into());
            cx.emit(ThreadEvent::StatusChanged);
            cx.notify();
        } else {
            self.settle_status(cx);
        }
        if failed {
            if self.status == previous_status {
                cx.emit(ThreadEvent::StatusChanged);
            }
        } else {
            cx.emit(ThreadEvent::TurnFinished);
        }
        self.refresh_quota(cx);
        self.finish_kiro_turn(merge_outcome, prompt_entry, cx);
        self.run_waiting_work(cx);
        if self.harness == Harness::Omp {
            if failed {
                if self.pause_omp_loop() {
                    cx.notify();
                }
            } else {
                self.schedule_omp_loop(cx);
            }
        }
    }

    fn turn_stats(
        &mut self,
        turn: &RunningTurn,
        usage: Option<&schema::Usage>,
        generated: &Generated,
    ) -> Option<TurnStats> {
        // Claude Code answers `/compact` with a usage of nothing but zeros.
        let usage = usage.filter(|usage| usage.total_tokens > 0);
        let credits = self.turn_credits.take();
        let cost = self.cost.as_ref().and_then(|cost| {
            let before = match turn.cost_before {
                Some(before) => before,
                None if self.session_is_new => 0.,
                None => return None,
            };
            let cost = cost.amount - before;
            (cost > 0.).then_some(cost)
        });
        // An agent that reports none of them would only add a line with the
        // time.
        if usage.is_none() && cost.is_none() && credits.is_none() {
            return None;
        }
        Some(TurnStats {
            duration: turn.active_duration(Instant::now()),
            input_tokens: usage.map(|usage| usage.input_tokens),
            output_tokens: usage.map(|usage| usage.output_tokens),
            cached_read_tokens: usage.and_then(|usage| usage.cached_read_tokens),
            cached_write_tokens: usage.and_then(|usage| usage.cached_write_tokens),
            total_tokens: usage.map(|usage| usage.total_tokens),
            cost,
            credits,
            generating: Some(generated.time),
            estimated_output_tokens: usage
                .is_none_or(|usage| usage.output_tokens == 0)
                .then(|| generated.tokens.round() as u64)
                .filter(|tokens| *tokens > 0),
        })
    }

    /// The model's provider and id, from a value such as omp's
    /// `anthropic/claude-opus-4-5`.
    pub fn model_route(&self) -> Option<(&str, &str)> {
        let model = self.option(OptionCategory::Model)?;
        model.current.split_once('/')
    }

    /// Whether the agent itself is asked for the subscription's numbers. The
    /// others' numbers come from their own sign-ins instead.
    fn agent_tells_quota(&self) -> bool {
        self.harness == Harness::Omp || self.features.quota == Some(true)
    }

    /// Keeps the numbers the agent tells fresh.
    fn watch_quota(&mut self, cx: &mut Context<Self>) {
        if !self.agent_tells_quota() {
            return;
        }
        self._quota_timer = cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |this, cx| this.refresh_quota(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(QUOTA_REFRESH_INTERVAL).await;
            }
        });
    }

    fn refresh_quota(&mut self, cx: &mut Context<Self>) {
        if !self.agent_tells_quota() || self.quota_unsupported {
            return;
        }
        if self.features.quota == Some(true) {
            self.refresh_agent_quota(cx);
            return;
        }
        let (Some(connection), Some(session_id)) = (&self.connection, &self.session_id) else {
            return;
        };
        let response = connection.request::<_, Value>(
            OMP_USAGE_METHOD,
            serde_json::json!({ "sessionId": session_id.0.as_ref() }),
        );
        self._quota_fetch = cx.spawn(async move |this, cx| {
            match response.await {
                Ok(response) => {
                    this.update(cx, |this, cx| {
                        this.quota_reports = response.get("reports").cloned();
                        this.quota_reports_time = Some(chrono::Utc::now());
                        this.quota_reports_stale = false;
                        cx.notify();
                    })
                    .ok();
                }
                Err(error) => {
                    log::info!("omp did not report subscription usage: {error:#}");
                    // An omp without the method answers every time the same
                    // way, so it is not asked again. After any other error
                    // the last numbers stay until the next answer.
                    if acp::is_method_missing(&error) {
                        this.update(cx, |this, _| {
                            this.quota_unsupported = true;
                            this._quota_timer = Task::ready(());
                        })
                        .ok();
                    } else {
                        this.update(cx, |this, cx| {
                            this.quota_reports_stale = true;
                            cx.notify();
                        })
                        .ok();
                    }
                }
            }
        });
    }

    /// `quota/status`. Codex reads the account for it, and Claude Code asks
    /// through the running session, so it is sent once there is one.
    fn refresh_agent_quota(&mut self, cx: &mut Context<Self>) {
        let (Some(connection), Some(_)) = (&self.connection, &self.session_id) else {
            return;
        };
        let response = connection.request::<_, schema::QuotaStatusResponse>(
            AGENT_METHOD_NAMES.quota_status,
            schema::QuotaStatusRequest::new(),
        );
        self._quota_fetch = cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| match response {
                Ok(response) => this.take_agent_quota(response.pools, cx),
                Err(error) => {
                    log::info!("the agent did not report its limits: {error:#}");
                    let now = cx.background_executor().now();
                    let quota = AgentQuota {
                        is_stale: this
                            .agent_quota_told_at
                            .is_some_and(|told_at| now - told_at >= QUOTA_STALE_AFTER),
                        ..this.agent_quota.clone().unwrap_or_default()
                    };
                    this.set_agent_quota(quota, cx);
                }
            })
            .ok();
        });
    }

    fn take_agent_quota(&mut self, pools: Vec<schema::QuotaPool>, cx: &mut Context<Self>) {
        self.agent_quota_told_at = Some(cx.background_executor().now());
        self.agent_quota_time = Some(chrono::Utc::now());
        self.set_agent_quota(
            AgentQuota {
                pools,
                is_stale: false,
            },
            cx,
        );
    }

    /// Agents repeat the same numbers, and the footer is only drawn again for
    /// others.
    fn set_agent_quota(&mut self, quota: AgentQuota, cx: &mut Context<Self>) {
        if self.agent_quota.as_ref() != Some(&quota) {
            self.agent_quota = Some(quota);
            cx.notify();
        }
    }

    /// What to say when a turn ended because a limit of the account is used up.
    fn limit_reached(&self, error: &anyhow::Error) -> Option<String> {
        let error = error.downcast_ref::<acp::RpcError>()?;
        let exceeded = error.quota_exceeded.as_ref()?;
        if self.features.quota != Some(true) {
            return None;
        }
        let pools = self
            .agent_quota
            .as_ref()
            .map_or(&[][..], |quota| quota.pools.as_slice());
        Some(crate::usage::limit_reached_text(
            self.harness.name(),
            &error.message,
            exceeded,
            pools,
            chrono::Local::now(),
        ))
    }

    pub fn answer_permission(
        &mut self,
        request_id: &Value,
        option_id: Option<schema::PermissionOptionId>,
        cx: &mut Context<Self>,
    ) {
        self.answer_permission_with_meta(request_id, option_id, None, cx);
    }

    /// Answers with `meta` beside the choice, such as the consent Kiro
    /// keeps for an "always" answer.
    fn answer_permission_with_meta(
        &mut self,
        request_id: &Value,
        option_id: Option<schema::PermissionOptionId>,
        meta: Option<serde_json::Map<String, Value>>,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .permissions
            .iter()
            .position(|permission| &permission.request_id == request_id)
        else {
            return;
        };
        let permission = self.permissions.remove(index);
        self.note_permission_update(&permission);
        let is_denied = permission.options.iter().any(|option| {
            Some(&option.option_id) == option_id.as_ref()
                && matches!(
                    option.kind,
                    schema::PermissionOptionKind::RejectOnce
                        | schema::PermissionOptionKind::RejectAlways
                )
        });
        if is_denied {
            self.note_denied_tool(&permission.tool_call_id);
        }
        let outcome = match option_id {
            Some(option_id) => schema::RequestPermissionOutcome::Selected(
                schema::SelectedPermissionOutcome::new(option_id).meta(meta.clone()),
            ),
            None => schema::RequestPermissionOutcome::Cancelled,
        };
        if let Some(connection) = &self.connection {
            connection
                .respond(
                    permission.request_id,
                    schema::RequestPermissionResponse::new(outcome).meta(meta),
                )
                .log_err();
        }
        self.settle_status(cx);
        self.run_waiting_work(cx);
    }

    /// The model to remember and to go on with, which is not the one in use while the agent has
    /// changed it by itself.
    pub fn chosen_model(&self) -> Option<SharedString> {
        let current = &self.option(OptionCategory::Model)?.current;
        match self.harness {
            Harness::ClaudeCode | Harness::Codex => {
                Some(self.picked_model.as_ref().unwrap_or(current).clone())
            }
            Harness::Omp | Harness::KiroCli => Some(current.clone()),
        }
    }

    fn is_model_option(&self, option_id: &str) -> bool {
        self.option(OptionCategory::Model)
            .is_some_and(|option| option.id == option_id)
    }

    /// Keeps why the tool fails until the agent reports that it did.
    fn note_denied_tool(&mut self, id: &str) {
        if let Some(tool) = self.entries.tool_mut(id) {
            tool.failure = Some(ToolFailure::Denied);
            return;
        }
        let children = self.children.update_tools(|tool| {
            let is_denied = tool.id == id;
            if is_denied {
                tool.failure = Some(ToolFailure::Denied);
            }
            is_denied
        });
        self.note_child_updates(children);
    }

    pub fn set_option(&mut self, option_id: &str, value: SharedString, cx: &mut Context<Self>) {
        // From here on the user's choice counts, not the one from the start page.
        if self
            .access_option()
            .is_some_and(|option| option.id == option_id)
        {
            self.startup_mode = None;
        }
        if let Some(change) = self.change_option(option_id, value.clone(), None, cx) {
            change.detach();
            self.auto_approve(cx);
            self.note_later_approval_mode();
            return;
        }
        if !self.is_model_option(option_id) {
            return;
        }
        let previous = self.choose(option_id, value.clone());
        let mut changed = previous.is_some_and(|previous| previous != value);
        // Also when it is the one the agent changed to by itself, which is nothing to tell it.
        if self.picked_model.as_ref() != Some(&value) {
            self.picked_model = Some(value);
            self.options_have_changed = true;
            changed = true;
        }
        if changed {
            self.options_have_changed = true;
            cx.notify();
        }
    }

    pub(in crate::thread) fn set_option_then(
        &mut self,
        option_id: &str,
        value: SharedString,
        cx: &mut Context<Self>,
        after: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
    ) {
        let Some(change) = self.change_option(option_id, value, None, cx) else {
            after(self, true, cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let changed = change.await;
            this.update(cx, |this, cx| after(this, changed, cx)).ok();
        })
        .detach();
    }

    /// Shows `value` as chosen right away and tells the agent. The task says
    /// whether the agent took it; `purpose` starts the notice when it did
    /// not. `None` when there is nothing to change.
    fn change_option(
        &mut self,
        option_id: &str,
        value: SharedString,
        purpose: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> Option<Task<bool>> {
        let (change, request) = self.begin_option_change(option_id, value)?;
        cx.notify();
        Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            let result = match purpose {
                Some(purpose) => result.context(purpose),
                None => result,
            };
            this.update(cx, |this, cx| this.finish_option_change(change, result, cx))
                .unwrap_or(false)
        }))
    }

    /// The model in use, if it is the one that `/model` was sent with.
    fn current_model_if_called(&self, asked: &str) -> Option<SharedString> {
        let option = self.option(OptionCategory::Model)?;
        let is_called = is_called(&option.current, asked)
            || option
                .choices
                .iter()
                .any(|choice| choice.value == option.current && is_called(&choice.name, asked));
        is_called.then(|| option.current.clone())
    }

    /// Whether one of the offered models is the one that `/model` was sent with.
    fn offers_model_called(&self, asked: &str) -> bool {
        self.option(OptionCategory::Model).is_some_and(|option| {
            option
                .choices
                .iter()
                .any(|choice| is_called(&choice.value, asked) || is_called(&choice.name, asked))
        })
    }

    fn begin_option_change(
        &mut self,
        option_id: &str,
        value: SharedString,
    ) -> Option<(u64, OptionRequest)> {
        let option = self
            .options
            .iter()
            .find(|option| option.id == option_id && option.current != value)?;
        let option_id = option.id.clone();
        let request = self.option_request(option.source, option_id.clone(), value.clone())?;
        let previous = self.choose(&option_id, value.clone())?;
        let previous_picked = self.picked_model.clone();
        if self.is_model_option(&option_id) {
            self.sent_model_command = None;
            self.picked_model = Some(value.clone());
        }
        self.option_changes += 1;
        self.pending_choices.push(PendingChoice {
            change: self.option_changes,
            option_id,
            value,
            previous,
            previous_picked,
            superseded: false,
        });
        Some((self.option_changes, request))
    }

    /// Marks `value` as chosen, and returns what it replaced.
    fn choose(&mut self, option_id: &str, value: SharedString) -> Option<SharedString> {
        let option = self
            .options
            .iter_mut()
            .find(|option| option.id == option_id)?;
        if option.current != value {
            self.options_have_changed = true;
        }
        if offers_yolo(option) {
            if value == YOLO {
                self.approves_all_tools = true;
            } else if Some(value.as_ref()) == asking_value(self.harness) {
                self.approves_all_tools = false;
            }
        }
        Some(std::mem::replace(&mut option.current, value))
    }

    fn option_request(
        &self,
        source: OptionSource,
        option_id: SharedString,
        value: SharedString,
    ) -> Option<OptionRequest> {
        let connection = self.connection.as_ref()?;
        let session_id = self.session_id.clone()?;
        let value = asking_value(self.harness)
            .filter(|_| value == YOLO)
            .map_or(value, SharedString::from);
        // Sent now, so that the answer is waited for without the connection.
        Some(match source {
            OptionSource::LegacyMode => {
                let response = connection.request::<_, Value>(
                    AGENT_METHOD_NAMES.session_set_mode,
                    schema::SetSessionModeRequest::new(session_id, value.to_string()),
                );
                Box::pin(async move { response.await.map(|_| None) })
            }
            OptionSource::LegacyModel => {
                let response = connection.request::<_, Value>(
                    SET_MODEL_METHOD,
                    serde_json::json!({
                        "sessionId": session_id.0.as_ref(),
                        "modelId": value.as_ref(),
                    }),
                );
                Box::pin(async move { response.await.map(|_| None) })
            }
            OptionSource::ConfigOption => {
                let response = connection.request::<_, schema::SetSessionConfigOptionResponse>(
                    AGENT_METHOD_NAMES.session_set_config_option,
                    schema::SetSessionConfigOptionRequest::new(
                        session_id,
                        option_id.to_string(),
                        value.as_ref(),
                    ),
                );
                Box::pin(async move { Ok(Some(response.await?.config_options)) })
            }
        })
    }

    /// Takes the options the agent sends back, since a new model can come
    /// with other thinking levels, or undoes the choice when it failed.
    /// Choices made after this one stay as they are. Returns whether the
    /// agent took the choice.
    fn finish_option_change(
        &mut self,
        change: u64,
        result: Result<Option<Vec<SessionConfigOption>>>,
        cx: &mut Context<Self>,
    ) -> bool {
        // One that is not pending any more was made in a session the thread
        // has left.
        let Some(index) = self
            .pending_choices
            .iter()
            .position(|choice| choice.change == change)
        else {
            return false;
        };
        let choice = self.pending_choices.remove(index);
        let succeeded = result.is_ok();
        if succeeded {
            for older in &mut self.pending_choices {
                if older.change < change && older.option_id == choice.option_id {
                    older.superseded = true;
                }
            }
        }
        match result {
            Ok(Some(config_options)) => {
                self.replace_config_options(&config_options);
                self.auto_approve(cx);
            }
            Ok(None) => {}
            Err(error) => {
                match self
                    .pending_choices
                    .iter_mut()
                    .find(|newer| newer.change > change && newer.option_id == choice.option_id)
                {
                    Some(newer) => {
                        newer.previous = choice.previous;
                        newer.previous_picked = choice.previous_picked;
                    }
                    None => {
                        if !choice.superseded {
                            if self.is_model_option(&choice.option_id) {
                                self.picked_model = choice.previous_picked;
                            }
                            self.choose(&choice.option_id, choice.previous);
                        }
                    }
                }
                self.push_notice(format!("{error:#}"), true);
            }
        }
        cx.notify();
        succeeded
    }

    /// Picks the model the user chose before the session started, if the
    /// agent offers it.
    fn model_request(&mut self, model: &str, cx: &mut Context<Self>) -> Option<Task<bool>> {
        let option = self.options.iter().find(|option| {
            option.category == OptionCategory::Model && option.source != OptionSource::LegacyMode
        })?;
        let choice = option
            .choices
            .iter()
            .find(|choice| choice.value == model || choice.name == model)?
            .value
            .clone();
        let option_id = option.id.clone();
        self.change_option(&option_id, choice, Some("choosing the model"), cx)
    }

    fn effort_request(&mut self, effort: &str, cx: &mut Context<Self>) -> Option<Task<bool>> {
        let option = self.options.iter().find(|option| {
            option.category == OptionCategory::Thinking && option.source != OptionSource::LegacyMode
        })?;
        let choice = option
            .choices
            .iter()
            .find(|choice| choice.value == effort)?
            .value
            .clone();
        let option_id = option.id.clone();
        self.change_option(&option_id, choice, Some("choosing the effort"), cx)
    }

    /// Puts a new session into the mode that asks the least of those the agent offers. The agents
    /// leave out the modes that an administrator doesn't allow. A mode of another kind that the
    /// agent's settings chose, such as `plan` or a permission profile, stays.
    fn auto_approval_request(&mut self, cx: &mut Context<Self>) -> Option<Task<bool>> {
        let (option_id, value) = match self.harness {
            Harness::ClaudeCode => {
                let option = self.permission_mode_option()?;
                let value = preferred_mode_choice(
                    option,
                    default_modes(self.harness),
                    &["default", "manual", "acceptEdits", "auto"],
                )?;
                (option.id.clone(), value)
            }
            Harness::Codex => {
                let option = self.permission_mode_option()?;
                let value = preferred_mode_choice(
                    option,
                    default_modes(self.harness),
                    &["default", "manual", "read-only", "workspace-write", "agent"],
                )?;
                (option.id.clone(), value)
            }
            Harness::KiroCli => {
                let option = self
                    .options
                    .iter()
                    .find(|option| option.id == kiro::AUTOPILOT_OPTION)?;
                let value = if offers_yolo(option) {
                    if Some(option.current.as_ref()) == asking_value(self.harness) {
                        self.set_auto_approval(true, cx);
                        return None;
                    }
                    YOLO
                } else if option.choices.is_empty() {
                    "on"
                } else {
                    return None;
                };
                (option.id.clone(), SharedString::from(value))
            }
            Harness::Omp => {
                if self.approves_all_tools {
                    self.set_auto_approval(true, cx);
                }
                return None;
            }
        };
        self.change_option(
            &option_id,
            value,
            Some("choosing the auto-approve mode"),
            cx,
        )
    }

    fn permission_mode_option(&self) -> Option<&ThreadOption> {
        permission_mode_option(&self.options)
    }

    /// The choice of how much the agent may do without asking.
    pub(crate) fn access_option(&self) -> Option<&ThreadOption> {
        access_option(self.harness, &self.options)
    }

    /// The mode picked on the start page that the agent is not known to be in yet. A session
    /// that takes this one's place has to start in it.
    pub(crate) fn unapplied_mode(&self) -> Option<SharedString> {
        self.startup_mode.clone()
    }

    /// Puts the first session into the mode picked on the start page. Without one, or when the
    /// agent no longer offers it, into the default mode.
    fn startup_mode_request(
        &mut self,
        mode: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Option<Task<bool>> {
        let mode = mode.filter(|mode| mode != YOLO);
        let picked = mode.as_ref().and_then(|mode| {
            let option = self.access_option()?;
            option
                .choices
                .iter()
                .any(|choice| choice.value == *mode)
                .then(|| (option.id.clone(), mode.clone()))
        });
        let Some((option_id, mode)) = picked else {
            if let Some(mode) = mode {
                self.push_notice(
                    format!(
                        "The agent no longer offers the access mode {mode}, so the session is in \
                         the default one."
                    ),
                    false,
                );
            }
            return self.auto_approval_request(cx);
        };
        if asking_value(self.harness).is_some() {
            self.approves_all_tools = false;
            self.show_yolo();
        }
        self.change_option(&option_id, mode, Some("choosing the access mode"), cx)
    }

    pub(crate) fn push_notice(&mut self, text: impl Into<SharedString>, is_error: bool) {
        self.entries.push(ThreadEntry::Notice {
            text: text.into(),
            is_error,
        });
    }

    pub(crate) fn fail(&mut self, message: String, cx: &mut Context<Self>) {
        // A prompt that waits for a login is sent once the agent signs in.
        if !sessions::is_auth_error(&message) {
            self.opening_prompt = None;
            self.queue.pause_for_agent();
        }
        self.loading = None;
        self.reattaching = false;
        self.hibernated = false;
        self.status = ThreadStatus::Failed(message.into());
        cx.emit(ThreadEvent::StatusChanged);
        cx.notify();
    }

    /// Whether an update of `session` belongs to the conversation shown. The
    /// first ones may arrive before the agent named the session; while a new
    /// one is on its way, those of the one before it are left out.
    fn is_shown(&self, session: &str) -> bool {
        match (&self.session_id, &self.loading) {
            (Some(own), _) => own.0.as_ref() == session,
            (None, Some(Loading::Switch(previous) | Loading::Reload(previous))) => previous
                .id
                .as_ref()
                .is_none_or(|previous| previous.0.as_ref() != session),
            (None, Some(Loading::First | Loading::Restored | Loading::Fork) | None) => true,
        }
    }

    /// Applies what the agent sent, then tells of it once: a streamed answer
    /// arrives in many small chunks.
    pub(crate) fn handle_events(&mut self, events: Vec<AgentEvent>, cx: &mut Context<Self>) {
        for event in events {
            self.handle_event(event, cx);
        }
        self.publish(cx);
    }

    /// Works out what follows from the changes made since the last call, and
    /// tells the listeners of them. Runs after each notification as well.
    pub(crate) fn publish(&mut self, cx: &mut Context<Self>) {
        self.settle_streamed_text(cx);
        if std::mem::take(&mut self.changed_files_are_stale) {
            self.refresh_changed_files(cx);
        }
        self.follow_change_log(cx);
        if std::mem::take(&mut self.subagents_changed) {
            self.tell_of_finished_subagent_work(cx);
        }
        if self.stored_tail.is_some() && self.loading.is_none() && !self.entries.is_empty() {
            self.stored_tail = None;
            self.entries.tell_again();
        }
        if self.stored_tail.is_none() {
            for event in self.entries.take_events() {
                cx.emit(event);
            }
        }
        if std::mem::take(&mut self.options_have_changed) {
            cx.emit(ThreadEvent::OptionsChanged);
        }
        if self.queue.take_change() {
            cx.emit(ThreadEvent::QueueChanged);
        }
    }

    fn tell_of_finished_subagent_work(&mut self, cx: &mut Context<Self>) {
        let commands = self
            .children
            .iter()
            .flat_map(|child| child.tools())
            .filter(|tool| tool.may_have_run_a_command())
            .count();
        let subagents = self
            .children
            .iter()
            .filter(|child| !child.is_running())
            .count();
        if std::mem::replace(&mut self.finished_subagent_work, (commands, subagents))
            != (commands, subagents)
        {
            cx.emit(ThreadEvent::SubagentRanCommand);
        }
    }

    /// Shows the end of the stored conversation until the agent has loaded all of it.
    pub(crate) fn show_until_loaded(&mut self, tail: TranscriptTail, cx: &mut Context<Self>) {
        if !tail.is_empty() {
            let entries = tail.into_entries(self.language_registry.clone(), cx);
            self.stored_tail = Some(entries.into());
        }
    }

    pub(crate) fn show_model_until_loaded(&mut self, model: ThreadOption) {
        self.stored_model = Some(model);
    }

    /// The model to show while the agent has not told its options yet.
    pub(crate) fn stored_model(&self) -> Option<&ThreadOption> {
        self.stored_model
            .as_ref()
            .filter(|_| self.options.is_empty() && self.status == ThreadStatus::Starting)
    }

    pub(crate) fn stored_tail(&self) -> Option<&Rc<[ThreadEntry]>> {
        self.stored_tail.as_ref()
    }

    /// The entries on screen.
    pub(crate) fn shown_entries(&self) -> &[ThreadEntry] {
        self.stored_tail.as_deref().unwrap_or(&self.entries)
    }

    /// The pictures sent with the entry at `index`.
    pub(crate) fn shown_images(&self, index: usize) -> Option<&[Arc<Image>]> {
        if self.stored_tail.is_some() {
            return None;
        }
        self.entries.user_images(index)
    }

    pub(crate) fn rows_with_subagents(&self) -> Vec<usize> {
        match &self.stored_tail {
            Some(tail) => tail
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry.holds_subagents())
                .map(|(row, _)| row)
                .collect(),
            None => self.entries.rows_with_subagents(),
        }
    }

    /// The end of the conversation to keep, unless it is not all there yet.
    pub(crate) fn tail_to_store(&self) -> Option<TranscriptTail> {
        let is_whole = self.loading.is_none() && self.stored_tail.is_none();
        (is_whole && self.session_id.is_some() && self.has_conversation())
            .then(|| TranscriptTail::of(&self.entries))
    }

    /// Shows the conversation as the agent replayed it from now on. Some agents go on in a session
    /// without replaying it, and then what was kept of it is all there is to show.
    fn leave_stored_tail(&mut self) {
        let Some(tail) = self.stored_tail.take() else {
            return;
        };
        if !self.has_conversation() {
            let replayed = self.entries.take();
            self.entries.extend(tail.iter().cloned().chain(replayed));
            self.changed_files_are_stale = true;
        }
        self.entries.tell_again();
    }

    /// Notes that the tool a permission is asked for shows something else.
    fn note_permission_update(&mut self, permission: &PendingPermission) {
        match &permission.child_session {
            Some(child) => self.note_child_update(child),
            None => self.entries.note_tool_update(&permission.tool_call_id),
        }
    }

    fn note_elicitation_update(&mut self, elicitation: &elicitation::Elicitation) {
        if let Some(session) = &elicitation.session_id {
            self.note_child_update(session);
        }
        if let Some(tool) = &elicitation.tool_call_id {
            self.entries.note_tool_update(tool);
        }
    }

    fn note_child_updates(&mut self, children: impl IntoIterator<Item = SharedString>) {
        for child in children {
            self.note_child_update(&child);
        }
    }

    /// Notes that the subagent `id` changed, which shows in its own entry or in
    /// the one of the subagent that started it.
    fn note_child_update(&mut self, id: &str) {
        self.subagents_changed = true;
        let shown = self
            .children
            .with_ancestors(id)
            .find(|child| self.entries.has_subagent(child))
            .map(ToOwned::to_owned);
        if let Some(shown) = shown {
            self.entries.note_subagent_update(&shown);
        }
    }

    fn handle_event(&mut self, event: AgentEvent, cx: &mut Context<Self>) {
        match event {
            AgentEvent::Update(mut notification) => {
                if self.reattaching && repeats_conversation(&notification.update) {
                    return;
                }
                match &mut notification.update {
                    SessionUpdate::ToolCall(call) => self.fill_in_paths(&mut call.content),
                    SessionUpdate::ToolCallUpdate(update) => {
                        self.fill_in_paths(update.fields.content.as_deref_mut().unwrap_or_default())
                    }
                    _ => {}
                }
                let session = notification.session_id.0.as_ref();
                if self.children.contains(session) {
                    self.apply_child_update(session, notification.update, cx);
                } else if self.is_shown(session) {
                    self.note_unprompted_work(&notification.update, cx);
                    self.note_turn_start(&notification.update);
                    self.apply_update(notification.update, cx);
                } else {
                    log::debug!("skipping an update of session {session}, which is not shown");
                }
            }
            AgentEvent::Permission {
                request_id,
                mut request,
            } => {
                if self.is_stopping() {
                    self.cancel_permission(request_id);
                    return;
                }
                self.prepare_kiro_permission(&mut request);
                let content = &mut request.tool_call.fields.content;
                self.fill_in_paths(content.as_deref_mut().unwrap_or_default());
                let tool_call_id: SharedString =
                    request.tool_call.tool_call_id.0.to_string().into();
                let child_session = Some(request.session_id.0.to_string())
                    .filter(|session| self.children.contains(session))
                    .map(SharedString::from)
                    .or_else(|| {
                        if self.kiro.is_none() {
                            return None;
                        }
                        kiro::tool_subtask_id(request.meta.as_ref())
                            .or_else(|| kiro::tool_subtask_id(request.tool_call.meta.as_ref()))
                            .filter(|id| self.children.contains(id.as_ref()))
                            .or_else(|| self.children.session_of_tool(tool_call_id.as_ref()))
                    });
                let title = request
                    .tool_call
                    .fields
                    .title
                    .clone()
                    .or_else(|| match &child_session {
                        Some(child) => self
                            .children
                            .get(child.as_ref())
                            .and_then(|child| {
                                child
                                    .tools()
                                    .find(|tool| tool.id.as_ref() == tool_call_id.as_ref())
                            })
                            .map(|tool| tool.title.to_string()),
                        None => self
                            .tool(tool_call_id.as_ref())
                            .map(|tool| tool.title.to_string()),
                    })
                    .unwrap_or_else(|| "The agent asks to continue".to_string());
                match &child_session {
                    Some(child) => {
                        self.children.apply_tool_update(child, &request.tool_call);
                        self.changed_files_are_stale = true;
                    }
                    None => {
                        let is_new_call = self.tool(&request.tool_call.tool_call_id.0).is_none();
                        self.apply_tool_update(&request.tool_call);
                        self.measure_tool_update(&request.tool_call, is_new_call, cx);
                    }
                }
                let consent = self
                    .kiro
                    .as_ref()
                    .and_then(|_| kiro::Consent::from_request_meta(request.meta.as_ref()));
                let permission = PendingPermission {
                    request_id,
                    title: title.into(),
                    options: request.options,
                    tool_call_id,
                    child_session,
                    consent,
                };
                self.note_permission_update(&permission);
                self.permissions.push(permission);
                self.auto_approve(cx);
                self.settle_status(cx);
            }
            AgentEvent::Elicitation { request_id, params } => {
                self.receive_elicitation(request_id, params, cx)
            }
            AgentEvent::Extension { method, params }
                if method == schema::CLIENT_METHOD_NAMES.elicitation_complete =>
            {
                self.complete_elicitation(&params, cx)
            }
            AgentEvent::Extension { method, params }
                if method == schema::CLIENT_METHOD_NAMES.quota_status_update =>
            {
                match serde_json::from_value::<schema::QuotaStatusUpdateNotification>(params) {
                    Ok(update) => self.take_agent_quota(update.pools, cx),
                    Err(error) => log::debug!("skipping unreadable limits: {error}"),
                }
            }
            AgentEvent::Extension { method, params } if method == "_auth/status_update" => {
                let plan = crate::usage::plan_of_identity(&params);
                if self.agent_plan != plan {
                    self.agent_plan = plan;
                    cx.notify();
                }
            }
            AgentEvent::Extension { method, params } => {
                if !self.apply_kiro_notification(&method, &params, cx) {
                    self.apply_extension(&method, &params);
                }
                cx.notify();
            }
            AgentEvent::ExtensionRequest {
                request_id,
                method,
                params,
            } => {
                if !self.answer_kiro_request(request_id.clone(), &method, &params, cx)
                    && let Some(connection) = &self.connection
                {
                    connection
                        .respond_error(request_id, -32601, &format!("{method} is not supported"))
                        .log_err();
                }
            }
            AgentEvent::RequestCancelled { request_id } => self.withdraw_request(&request_id, cx),
            AgentEvent::Closed { reason } => {
                let had_session = self.session_id.is_some()
                    || matches!(&self.loading, Some(Loading::Switch(_) | Loading::Reload(_)));
                let status = if had_session {
                    ThreadStatus::Closed(reason.into())
                } else {
                    ThreadStatus::Failed(reason.into())
                };
                self.close(status, cx);
            }
        }
    }

    fn apply_update(&mut self, update: SessionUpdate, cx: &mut Context<Self>) {
        self.end_retry(&update);
        match update {
            SessionUpdate::AgentMessageChunk(chunk) => {
                if self.turn.as_ref().is_some_and(|turn| turn.silent) {
                    return;
                }
                if self.kiro.is_some()
                    && let Some(subtask_id) = kiro::tool_subtask_id(chunk.meta.as_ref())
                {
                    self.apply_kiro_child_update(
                        subtask_id,
                        SessionUpdate::AgentMessageChunk(chunk),
                        cx,
                    );
                    return;
                }
                self.end_open_thoughts();
                if let Some(image) = AgentImage::of(&chunk.content, &[]) {
                    let message_id = chunk.message_id.map(|id| id.0.to_string());
                    self.add_answer_image(image, message_id, cx);
                } else if let Some(file) = AgentFile::of(&chunk.content) {
                    let message_id = chunk.message_id.map(|id| id.0.to_string());
                    self.add_answer_file(file, message_id, cx);
                } else if let Some(text) = text_of(&chunk.content) {
                    let text = self.kiro_visible_text(&text);
                    if !text.is_empty() {
                        // omp writes several messages in one turn, such as when
                        // its background agents report back.
                        let message_id = chunk.message_id.map(|id| id.0.to_string());
                        let starts_message =
                            message_id.is_some() && message_id != self.assistant_message_id;
                        if starts_message {
                            self.assistant_message_id = message_id;
                            self.push_assistant_text(&text, cx);
                        } else if message_id.is_none()
                            || !self.continue_interrupted_message(&text, cx)
                        {
                            self.append_assistant_text(&text, cx);
                        }
                        self.measure_message_output(&text, starts_message, cx);
                        self.note_omp_compaction(&text);
                    }
                }
            }
            SessionUpdate::AgentThoughtChunk(chunk) => {
                if self.turn.as_ref().is_some_and(|turn| turn.silent) {
                    return;
                }
                if self.kiro.is_some()
                    && let Some(subtask_id) = kiro::tool_subtask_id(chunk.meta.as_ref())
                {
                    self.apply_kiro_child_update(
                        subtask_id,
                        SessionUpdate::AgentThoughtChunk(chunk),
                        cx,
                    );
                    return;
                }
                if let Some(text) = text_of(&chunk.content) {
                    let tokens = estimated_tokens(&text);
                    let continues = matches!(
                        self.entries.last(),
                        Some(ThreadEntry::Thought { duration: None, .. })
                    );
                    let item = chunk.message_id.map(|id| id.0.to_string());
                    let is_new_item = item.is_some() && item != self.thought_message_id;
                    self.thought_message_id = item;
                    if continues
                        && let Some(ThreadEntry::Thought { text: thought, .. }) =
                            self.entries.last_mut()
                    {
                        child_sessions::append_thought(thought, &text, is_new_item);
                    } else {
                        self.entries.push(ThreadEntry::Thought {
                            text,
                            started: Instant::now(),
                            duration: None,
                        });
                        self.thoughts_may_be_open = true;
                    }
                    self.measure_generation(cx, |generation, now| {
                        generation.add_thought(tokens, now);
                    });
                }
            }
            SessionUpdate::UserMessageChunk(chunk) => self.apply_user_message(chunk),
            SessionUpdate::ToolCall(tool_call) => {
                self.end_open_thoughts();
                let is_child_tool = self
                    .is_kiro_child_tool(&tool_call.tool_call_id.0, tool_call.meta.as_ref())
                    && kiro::subtask_spawn(&tool_call).is_none();
                let measured = (!is_child_tool).then(|| {
                    (
                        tool_call.tool_call_id.clone(),
                        tool_call.status,
                        tool_call
                            .raw_input
                            .as_ref()
                            .map_or(0., estimated_argument_tokens),
                        self.tool(&tool_call.tool_call_id.0).is_none(),
                    )
                });
                let meta = tool_call.meta.clone();
                let call_id = tool_call.tool_call_id.clone();
                if !self.apply_kiro_tool_call(&tool_call, cx) {
                    let id = tool_call.tool_call_id.0.to_string();
                    let entry = tool_from_call(tool_call, self.tool(&id));
                    let changes_files = !entry.diffs.is_empty();
                    let changed_files = match self.entries.tool_mut(&id) {
                        Some(existing) => !std::mem::replace(existing, entry).diffs.is_empty(),
                        None => {
                            self.entries.push(ThreadEntry::Tool(entry));
                            false
                        }
                    };
                    self.changed_files_are_stale |= changes_files || changed_files;
                    self.followed_changes.fall_behind();
                }
                if !is_child_tool {
                    self.note_working_folder(&call_id.0, meta.as_ref(), cx);
                }
                if let Some((id, status, input_tokens, is_new_call)) = measured {
                    self.measure_generation(cx, |generation, now| {
                        generation.note_tool(&id.0, input_tokens, Some(status), is_new_call, now);
                    });
                }
            }
            SessionUpdate::ToolCallUpdate(update) => {
                self.end_open_thoughts();
                let is_child_tool =
                    self.is_kiro_child_tool(&update.tool_call_id.0, update.meta.as_ref());
                let is_new_call = self.tool(&update.tool_call_id.0).is_none();
                if !self.apply_kiro_tool_update(&update, cx) {
                    self.apply_tool_update(&update);
                    self.note_kiro_tool(&update.tool_call_id.0, cx);
                }
                if !is_child_tool {
                    self.note_working_folder(&update.tool_call_id.0, update.meta.as_ref(), cx);
                    self.measure_tool_update(&update, is_new_call, cx);
                }
            }
            SessionUpdate::Plan(plan) => {
                self.plan = plan
                    .entries
                    .into_iter()
                    .map(|entry| PlanItem {
                        content: entry.content.into(),
                        status: entry.status,
                    })
                    .collect();
                cx.notify();
            }
            SessionUpdate::PlanRemoved(_) => {
                self.plan.clear();
                cx.notify();
            }
            SessionUpdate::SubagentUpdate(update) => {
                self.end_open_thoughts();
                let own = self
                    .session_id
                    .as_ref()
                    .map(|id| id.0.to_string())
                    .unwrap_or_default();
                let child: SharedString = update.session_id.0.to_string().into();
                if self
                    .children
                    .announce(&own, update, cx.background_executor().now())
                {
                    self.entries.push(ThreadEntry::Subagent(child));
                } else {
                    self.note_child_update(&child);
                }
                self.close_tools_of_stopped_subagents();
            }
            SessionUpdate::SessionMessage(message) => {
                let own = self
                    .session_id
                    .as_ref()
                    .map(|id| id.0.to_string())
                    .unwrap_or_default();
                if self.children.message(&own, &message) {
                    self.note_child_updates(child_sessions::ends_of(&message));
                } else if let agent_client_protocol_schema::MaybeUndefined::Value(content) =
                    message.content
                {
                    let text = content.iter().filter_map(text_of).collect::<Vec<_>>();
                    if !text.is_empty() {
                        self.end_open_thoughts();
                        self.append_assistant_text(&text.join("\n"), cx);
                    }
                }
            }
            SessionUpdate::AvailableCommandsUpdate(update) => {
                let is_kiro = self.kiro.is_some();
                self.agent_commands = update
                    .available_commands
                    .into_iter()
                    .filter(|command| !is_kiro || kiro::offered_command(command.meta.as_ref()))
                    .filter_map(|command| {
                        let hint = command.input.and_then(|input| match input {
                            schema::AvailableCommandInput::Unstructured(input) => Some(input.hint),
                            _ => None,
                        });
                        SlashCommand::from_agent(&command.name, command.description, hint)
                    })
                    .collect();
                self.note_kiro_prompts();
                self.merge_commands();
                cx.notify();
            }
            SessionUpdate::CurrentModeUpdate(update) => {
                let mode = SharedString::from(update.current_mode_id.0.to_string());
                // An agent that offers its modes as a config option may
                // still report them the older way.
                if let Some(option) = self.options.iter_mut().find(|option| {
                    option.source == OptionSource::LegacyMode
                        || option.category == OptionCategory::Mode
                            && option.choices.iter().any(|choice| choice.value == mode)
                }) {
                    self.options_have_changed |= option.current != mode;
                    option.current = mode;
                    self.show_yolo();
                    cx.notify();
                }
            }
            SessionUpdate::ConfigOptionUpdate(update) => {
                let model = |this: &Self| {
                    this.option(OptionCategory::Model)
                        .map(|option| option.current.clone())
                };
                let before = model(self);
                self.replace_config_options(&update.config_options);
                let after = model(self);
                // An alias, such as `/model best`, is the name of none of them.
                if let Some(asked) = &self.sent_model_command
                    && (self.current_model_if_called(asked).is_some()
                        || before != after && !self.offers_model_called(asked))
                {
                    self.picked_model = after;
                    self.sent_model_command = None;
                }
                self.auto_approve(cx);
                cx.notify();
            }
            SessionUpdate::SessionInfoUpdate(update) => {
                self.apply_kiro_session_info(update.meta.as_ref(), cx);
                self.note_codex_retry(update.meta.as_ref(), cx);
                if let agent_client_protocol_schema::MaybeUndefined::Value(title) = update.title
                    && !title.trim().is_empty()
                {
                    let keeps_title = matches!(
                        self.title_source,
                        TitleSource::Generated | TitleSource::User
                    ) && !self.last_user_message_is_rename();
                    if !keeps_title {
                        self.title = title.into();
                        self.title_source = TitleSource::Agent;
                        cx.emit(ThreadEvent::TitleChanged);
                        cx.notify();
                    }
                }
            }
            SessionUpdate::UsageUpdate(update) => {
                self.context = Some(ContextUsage {
                    used: update.used,
                    size: update.size,
                });
                if let Some(cost) = update.cost {
                    self.cost = Some(SessionCost {
                        amount: cost.amount,
                        currency: cost.currency.into(),
                    });
                }
                cx.notify();
            }
            SessionUpdate::Notice(notice) => {
                let text = match notice.description {
                    Some(description) => format!("{}: {description}", notice.title),
                    None => notice.title,
                };
                self.push_notice(
                    text,
                    matches!(notice.severity, schema::NoticeSeverity::Error),
                );
            }
            _ => {}
        }
    }

    /// The commands the agent announced itself.
    pub fn announced_commands(&self) -> impl Iterator<Item = &SlashCommand> {
        self.agent_commands
            .iter()
            .filter(|command| !command.name.starts_with(omp::extension::COMMAND_PREFIX))
    }

    fn merge_commands(&mut self) {
        let mut commands = self
            .agent_commands
            .iter()
            .filter(|command| !command.name.starts_with(omp::extension::COMMAND_PREFIX))
            .cloned()
            .collect::<Vec<_>>();
        for command in &self.extension_commands {
            if !commands
                .iter()
                .any(|existing| existing.name == command.name)
            {
                commands.push(command.clone());
            }
        }
        for command in self.flint_commands() {
            if !commands
                .iter()
                .any(|existing| existing.name == command.name)
            {
                commands.push(command);
            }
        }
        self.commands = commands;
    }

    /// What agents send beyond the protocol: the progress of omp's compaction
    /// and retries that its terminal shows. Kiro's go to
    /// [`Self::apply_kiro_notification`].
    fn apply_extension(&mut self, method: &str, params: &Value) {
        if !params.is_object() {
            log::debug!("skipping the agent's {method} notification without parameters");
            return;
        }
        if let (Some(session_id), Some(own_session_id)) = (
            params.get("sessionId").and_then(Value::as_str),
            self.session_id.as_ref(),
        ) && session_id != own_session_id.0.as_ref()
        {
            return;
        }
        let text = |key: &str| {
            params
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
        };
        match method {
            "_omp/compaction/start" => self.push_notice("Compacting the conversation…", false),
            "_omp/compaction/end" => {
                if let Some(error) = text("errorMessage") {
                    self.push_notice(format!("Compacting failed: {error}"), true);
                } else if params.get("aborted").and_then(Value::as_bool) == Some(true) {
                    self.push_notice("Compacting stopped.", false);
                } else if params.get("skipped").and_then(Value::as_bool) != Some(true) {
                    self.push_notice("Compacted the conversation.", false);
                }
            }
            "_omp/retry/start" => {
                let attempt = params.get("attempt").and_then(Value::as_u64);
                let attempts = params.get("maxAttempts").and_then(Value::as_u64);
                let mut notice = match (attempt, attempts) {
                    (Some(attempt), Some(attempts)) => format!("Retrying ({attempt}/{attempts})"),
                    _ => "Retrying".to_string(),
                };
                if let Some(delay) = params.get("delayMs").and_then(Value::as_u64) {
                    notice.push_str(&format!(" in {}s", delay.div_ceil(1000)));
                }
                if let Some(error) = text("errorMessage") {
                    notice.push_str(&format!(" after: {error}"));
                }
                self.note_omp_retry(notice);
            }
            "_omp/retry/end" => {
                self.end_omp_retry();
                if params.get("success").and_then(Value::as_bool) == Some(false) {
                    self.push_notice(
                        match text("finalError") {
                            Some(error) => format!("Retrying failed: {error}"),
                            None => "Retrying failed.".to_string(),
                        },
                        true,
                    );
                }
            }
            "_claude/sdkMessage" => self.note_claude_retry(params),
            _ => log::debug!("skipping the agent's {method} notification"),
        }
    }

    /// Shows whether Flint answers the agent's questions, of which the agent knows nothing.
    fn show_yolo(&mut self) {
        let Some(asking_value) = asking_value(self.harness) else {
            return;
        };
        let (from, to) = if self.approves_all_tools {
            (asking_value, YOLO)
        } else {
            (YOLO, asking_value)
        };
        for option in &mut self.options {
            if offers_yolo(option) && option.current == from {
                option.current = to.into();
                self.options_have_changed = true;
            }
        }
    }

    fn replace_config_options(&mut self, config_options: &[SessionConfigOption]) {
        let legacy_options = self
            .options
            .iter()
            .filter(|option| option.source != OptionSource::ConfigOption)
            .cloned()
            .collect::<Vec<_>>();
        self.options = thread_options(config_options, None);
        for option in legacy_options {
            if !self
                .options
                .iter()
                .any(|existing| existing.category == option.category)
            {
                self.options.push(option);
            }
        }
        self.decorate_kiro_options(config_options);
        let newer_choices = self
            .pending_choices
            .iter()
            .filter(|choice| !choice.superseded)
            .map(|choice| (choice.option_id.clone(), choice.value.clone()))
            .collect::<Vec<_>>();
        for (option_id, value) in newer_choices {
            self.choose(&option_id, value);
        }
        self.options_have_changed = true;
    }

    /// omp answers `/compact` with "Tokens: 50439 -> 27667" and no `usage_update`.
    fn note_omp_compaction(&mut self, reply: &str) {
        let is_compacting = self.harness == Harness::Omp
            && self
                .turn
                .as_ref()
                .and_then(|turn| turn.message.as_ref())
                .is_some_and(|message| message.text.split_whitespace().next() == Some("/compact"));
        if !is_compacting {
            return;
        }
        let used = reply
            .split_once("Tokens: ")
            .and_then(|(_, counts)| counts.split_once("-> "))
            .and_then(|(_, after)| {
                after
                    .split(|character: char| !character.is_ascii_digit())
                    .next()?
                    .parse()
                    .ok()
            });
        if let (Some(used), Some(context)) = (used, self.context.as_mut()) {
            context.used = used;
        }
    }

    fn add_answer_image(
        &mut self,
        image: AgentImage,
        message_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.open_answer_for_attachment(message_id, cx);
        self.entries.add_answer_image(image);
    }

    fn add_answer_file(
        &mut self,
        file: AgentFile,
        message_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.open_answer_for_attachment(message_id, cx);
        self.entries.add_answer_file(file);
    }

    fn open_answer_for_attachment(&mut self, message_id: Option<String>, cx: &mut Context<Self>) {
        let starts_message = message_id.is_some() && message_id != self.assistant_message_id;
        if starts_message {
            self.assistant_message_id = message_id;
        }
        if starts_message || !matches!(self.entries.last(), Some(ThreadEntry::Assistant { .. })) {
            self.push_assistant_text("", cx);
        }
    }

    fn append_assistant_text(&mut self, text: &str, cx: &mut Context<Self>) {
        // Text after a picture belongs below it.
        if !matches!(self.entries.last(), Some(ThreadEntry::Assistant { .. }))
            || self.entries.ends_with_attachment()
        {
            self.push_assistant_text(text, cx);
            return;
        }
        if let Some(ThreadEntry::Assistant {
            text: existing,
            markdown,
        }) = self.entries.last_mut()
        {
            existing.push_str(text);
            let markdown = markdown.clone();
            self.stream_text(markdown, text, cx);
        }
    }

    fn continue_interrupted_message(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let interruptions = self
            .entries
            .iter()
            .rev()
            .take_while(|entry| matches!(entry, ThreadEntry::User { .. }))
            .count();
        if interruptions == 0 {
            return false;
        }
        let Some(ThreadEntry::Assistant {
            text: existing,
            markdown,
        }) = self
            .entries
            .len()
            .checked_sub(interruptions + 1)
            .filter(|index| {
                self.entries.answer_images(*index).is_empty()
                    && self.entries.answer_files(*index).is_empty()
            })
            .and_then(|index| self.entries.entry_mut(index))
        else {
            return false;
        };
        existing.push_str(text);
        let markdown = markdown.clone();
        self.stream_text(markdown, text, cx);
        true
    }

    fn push_assistant_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let language_registry = self.language_registry.clone();
        let source = SharedString::from(text.to_string());
        let markdown = cx.new(|cx| Markdown::new(source, language_registry, None, cx));
        self.entries.push(ThreadEntry::Assistant {
            text: text.to_string(),
            markdown,
        });
    }

    /// [`Self::end_thoughts`] for the chunks of a streamed turn, which would
    /// otherwise scan the whole transcript for each chunk.
    fn end_open_thoughts(&mut self) {
        if self.thoughts_may_be_open {
            self.end_thoughts();
        }
    }

    fn end_thoughts(&mut self) {
        let replayed = matches!(
            self.loading,
            Some(Loading::Restored | Loading::Switch(_) | Loading::Reload(_))
        );
        self.end_thoughts_for(replayed);
    }

    pub(super) fn end_thoughts_for(&mut self, replayed: bool) {
        self.thoughts_may_be_open = false;
        self.entries.update_each(|entry| {
            let ThreadEntry::Thought {
                started,
                duration: duration @ None,
                ..
            } = entry
            else {
                return false;
            };
            *duration = Some(if replayed {
                Duration::ZERO
            } else {
                started.elapsed()
            });
            true
        });
    }

    /// Agents may name a file as seen from the session's folder.
    fn fill_in_paths(&self, content: &mut [ToolCallContent]) {
        for content in content {
            let ToolCallContent::Diff(diff) = content else {
                continue;
            };
            let path = filesystem_path(std::mem::take(&mut diff.path));
            let is_named = !path.as_os_str().is_empty() && !path.to_string_lossy().contains("://");
            diff.path = if is_named && path.is_relative() {
                util::normalize_path(&self.directory.join(path))
            } else {
                path
            };
        }
    }

    fn apply_tool_update(&mut self, update: &schema::ToolCallUpdate) {
        let id = update.tool_call_id.0.to_string();
        if self.tool(&id).is_none() {
            self.entries.push(ThreadEntry::Tool(new_tool(update)));
        }
        let goes_on = self.stopped_on_restore.remove(id.as_str());
        if let Some(tool) = self.entries.tool_mut(&id) {
            let before_status = tool.status;
            if goes_on && tool.failure == Some(ToolFailure::Cancelled) {
                tool.failure = None;
                if update.fields.status.is_none() {
                    tool.status = ToolCallStatus::InProgress;
                }
            }
            let raw_changed = update_tool(tool, update);
            let files_may_change =
                update.fields.content.is_some() || tool.status != before_status || raw_changed;
            self.changed_files_are_stale |= files_may_change;
            self.followed_changes.fall_behind();
        }
        if self.harness == Harness::Omp
            && let Some(raw_output) = &update.fields.raw_output
        {
            let running = omp::async_running(raw_output);
            if self
                .tool(&id)
                .is_some_and(|tool| tool.background != running)
                && let Some(tool) = self.entries.tool_mut(&id)
            {
                tool.background = running;
            }
            self.settle_waited_subagents(raw_output);
        }
    }

    /// Applies an update of a subagent the thread knows.
    fn apply_child_update(&mut self, session: &str, update: SessionUpdate, cx: &mut Context<Self>) {
        let mut changed = vec![SharedString::from(session.to_string())];
        match &update {
            SessionUpdate::ToolCall(_) | SessionUpdate::ToolCallUpdate(_) => {
                self.changed_files_are_stale = true;
            }
            SessionUpdate::SessionMessage(message) => {
                changed.extend(child_sessions::ends_of(message));
            }
            _ => {}
        }
        let now = cx.background_executor().now();
        let is_subagent_update = matches!(update, SessionUpdate::SubagentUpdate(_));
        if self.children.apply(session, update, now) {
            self.note_child_updates(changed);
            if is_subagent_update {
                self.close_tools_of_stopped_subagents();
            }
        }
    }

    pub fn tool(&self, id: &str) -> Option<&ToolEntry> {
        self.entries.tool(id)
    }

    /// Every file the agent changed in this thread, with its latest text.
    #[cfg(test)]
    pub fn changed_files(&self) -> Vec<FileDiff> {
        self.changed_files
            .iter()
            .map(|diff| FileDiff::clone(&diff.file))
            .collect()
    }

    /// [`Self::changed_files`], diffed from each file's first text to its
    /// latest, without copying any text.
    pub fn changed_diffs(&self) -> &[ComputedDiff] {
        &self.changed_files
    }

    /// How many finished tools changed each of [`Self::changed_diffs`]. A tool tells what it is
    /// to change before it does, so only this says when a file is another one on disk.
    pub fn changed_file_writes(&self) -> impl Iterator<Item = usize> + '_ {
        self.changed_file_sources.iter().map(|source| source.writes)
    }

    pub fn changed_file_count(&self) -> usize {
        self.changed_files.len()
    }

    #[cfg(test)]
    pub(crate) fn command_change_count(&self) -> usize {
        self.command_changes.files.len()
    }

    pub(crate) fn uncommitted_files(&self) -> Vec<UncommittedFile> {
        self.changed_files
            .iter()
            .map(|diff| diff.path())
            .zip(&self.changed_file_sources)
            .chain(
                self.renamed_sources
                    .iter()
                    .map(|(path, source)| (path.as_path(), source)),
            )
            .map(|(path, source)| UncommittedFile {
                path: path.to_path_buf(),
                edits: source.edits.clone(),
                written: self.written_by_omp(path),
                taken_back_after: None,
            })
            .collect()
    }

    pub(crate) fn hidden_files(&self) -> Vec<HiddenFile> {
        let listed = self.uncommitted_files();
        self.committed_edits
            .iter()
            .map(|(path, committed)| HiddenFile {
                committed: UncommittedFile {
                    path: path.clone(),
                    edits: committed.edits.clone(),
                    written: self.written_by_omp(path),
                    taken_back_after: None,
                },
                later: listed
                    .iter()
                    .find(|file| &file.path == path)
                    .map(|file| file.edits.clone())
                    .unwrap_or_default(),
            })
            .collect()
    }

    fn written_by_omp(&self, path: &Path) -> Vec<u64> {
        self.recorded_changes
            .files
            .iter()
            .find(|recorded| recorded.diff.path == path)
            .map(|recorded| recorded.written.clone())
            .unwrap_or_default()
    }

    /// Lists again what [`HiddenFile::uncommitted_again`] found to be no longer committed.
    pub(crate) fn note_uncommitted(&mut self, files: Vec<UncommittedFile>, cx: &mut Context<Self>) {
        for file in files {
            if file.edits.is_empty() {
                self.committed_edits.remove(&file.path);
            } else if let Some(committed) = self.committed_edits.get_mut(&file.path) {
                committed.edits = file.edits;
                committed.taken_back_after = None;
            }
        }
        self.restore_command_changes();
        self.refresh_changed_files(cx);
    }

    pub(crate) fn note_committed(&mut self, files: Vec<UncommittedFile>, cx: &mut Context<Self>) {
        for file in files {
            let committed = self.committed_edits.entry(file.path).or_default();
            committed.taken_back_after = file.taken_back_after;
            for edit in file.edits {
                if committed.edits.last() != Some(&edit) || file.written.is_empty() {
                    committed.edits.push(edit);
                }
            }
        }
        self.refresh_changed_files(cx);
    }

    fn committed_edit_pointers(&self) -> HashSet<*const FileDiff> {
        self.committed_edits
            .values()
            .flat_map(|committed| &committed.edits)
            .map(Arc::as_ptr)
            .collect()
    }

    fn recorded_files(
        &self,
        pending: &mut Vec<ComputedDiff>,
    ) -> Vec<(ComputedDiff, ChangedFileSource)> {
        let known = self
            .changed_files
            .iter()
            .map(|diff| (diff.path(), diff))
            .collect::<HashMap<_, _>>();
        self.recorded_changes
            .files
            .iter()
            .filter_map(|recorded| {
                let committed = self.committed_edits.get(&recorded.diff.path);
                if committed.is_some_and(|committed| {
                    committed.taken_back_after == Some(recorded.written.len())
                }) {
                    return None;
                }
                let committed = committed.and_then(|committed| committed.edits.last());
                if committed.is_some_and(|committed| {
                    Arc::ptr_eq(committed, &recorded.diff)
                        || committed.new_text == recorded.diff.new_text
                }) {
                    return None;
                }
                let known = known.get(recorded.diff.path.as_path()).copied();
                let diff = known
                    .filter(|known| match committed {
                        Some(committed) => {
                            known.file.old_text.as_ref() == Some(&committed.new_text)
                                && known.file.new_text == recorded.diff.new_text
                        }
                        None => Arc::ptr_eq(&known.file, &recorded.diff),
                    })
                    .cloned()
                    .unwrap_or_else(|| {
                        let file = match committed {
                            Some(committed) => Arc::new(FileDiff {
                                path: recorded.diff.path.clone(),
                                old_text: Some(committed.new_text.clone()),
                                new_text: recorded.diff.new_text.clone(),
                            }),
                            None => recorded.diff.clone(),
                        };
                        ComputedDiff::deferred(file).replacing(known)
                    });
                if diff.state == DiffState::Pending {
                    pending.push(diff.clone());
                }
                let source = ChangedFileSource {
                    edits: vec![recorded.diff.clone()],
                    writes: recorded.writes,
                    waits_for_edits: false,
                    excerpts: Vec::new(),
                };
                Some((diff, source))
            })
            .collect()
    }

    /// A file one tool changed keeps that tool's diff, and a file changed again
    /// only gets a new diff when one of its texts did.
    fn refresh_changed_files(&mut self, cx: &mut Context<Self>) {
        #[cfg(test)]
        {
            self.changed_file_refreshes += 1;
        }
        let own_tools = self.entries.iter().filter_map(|entry| match entry {
            ThreadEntry::Tool(tool) => Some(tool),
            _ => None,
        });
        let child_tools = self.children.iter().flat_map(|child| child.tools());
        let mut files: Vec<(Vec<&ComputedDiff>, usize)> = Vec::new();
        let mut indices: HashMap<&Path, usize> = HashMap::new();
        let mut pending: Vec<ComputedDiff> = Vec::new();
        let recorded_files = self.recorded_files(&mut pending);
        let committed = self.committed_edit_pointers();
        for tool in own_tools.chain(child_tools) {
            for diff in &tool.diffs {
                if diff.state == DiffState::Pending {
                    pending.push(diff.clone());
                }
                let is_applied = match tool.status {
                    ToolCallStatus::Pending => false,
                    ToolCallStatus::Failed => omp::applied_in_part(tool),
                    ToolCallStatus::InProgress | ToolCallStatus::Completed => true,
                    _ => false,
                };
                if !is_applied
                    || is_claude_plan(diff.path())
                    || self.recorded_changes.knows(diff.path())
                    || committed.contains(&Arc::as_ptr(&diff.file))
                {
                    continue;
                }
                let writes = usize::from(tool.status != ToolCallStatus::InProgress);
                match indices
                    .get(diff.path())
                    .and_then(|index| files.get_mut(*index))
                {
                    Some((edits, known_writes)) => {
                        edits.push(diff);
                        *known_writes += writes;
                    }
                    None => {
                        indices.insert(diff.path(), files.len());
                        files.push((vec![diff], writes));
                    }
                }
            }
        }
        let command_changes = &self.command_changes.files;
        for change in command_changes {
            if committed.contains(&Arc::as_ptr(&change.diff.file)) {
                continue;
            }
            let index = *indices.entry(change.diff.path()).or_insert_with(|| {
                files.push((Vec::new(), 0));
                files.len() - 1
            });
            let Some((edits, writes)) = files.get_mut(index) else {
                continue;
            };
            let comes_before = |edit: &&ComputedDiff| {
                let is = |file: &Arc<FileDiff>| Arc::ptr_eq(file, &edit.file);
                change.after.as_ref().is_some_and(is)
                    || command_changes.iter().any(|change| is(&change.diff.file))
            };
            let position = edits.iter().rposition(comes_before);
            edits.insert(position.map_or(0, |position| position + 1), &change.diff);
            *writes += change.writes;
        }
        let covered = command_changes
            .iter()
            .chain(&self.command_changes.committed)
            .flat_map(|change| &change.covers)
            .chain(&self.command_changes.undone)
            .map(Arc::as_ptr)
            .collect::<HashSet<_>>();
        for (edits, _) in &mut files {
            edits.retain(|edit| !covered.contains(&Arc::as_ptr(&edit.file)));
        }
        let known = self
            .changed_files
            .iter()
            .zip(&self.changed_file_sources)
            // Its texts are those of two files.
            .filter(|(diff, _)| diff.renamed_from.is_none())
            .map(|(diff, source)| (diff.path(), (diff, source)))
            .collect::<HashMap<_, _>>();
        let files_of_tools = files
            .into_iter()
            .filter_map(|(edits, writes)| {
                let (first, latest) = (*edits.first()?, *edits.last()?);
                let mut source = ChangedFileSource {
                    edits: edits.iter().map(|edit| edit.file.clone()).collect(),
                    writes,
                    waits_for_edits: false,
                    excerpts: Vec::new(),
                };
                if Arc::ptr_eq(&first.file, &latest.file) {
                    return (!first.file.is_as_before()).then(|| (first.clone(), source));
                }
                let known = known.get(first.path());
                // Combining excerpts searches all their texts, too slow to repeat for every
                // file each time the agent touches one, or for the edits already combined.
                let continued = known.filter(|(_, known)| {
                    known.edits.len() <= source.edits.len()
                        && known
                            .edits
                            .iter()
                            .zip(&source.edits)
                            .all(|(known, edit)| Arc::ptr_eq(known, edit))
                });
                if let Some((diff, known)) = continued
                    && !known.waits_for_edits
                    && known.edits.len() == source.edits.len()
                {
                    if diff.state == DiffState::Pending {
                        pending.push(ComputedDiff::clone(diff));
                    }
                    source.excerpts = known.excerpts.clone();
                    return Some((ComputedDiff::clone(diff), source));
                }
                if !are_whole_files(&edits) {
                    let combined =
                        combined_excerpt_results(&edits, continued.map(|(_, known)| *known));
                    let is_as_before = combined.iter().all(|excerpt| {
                        excerpt.file.old_text.as_ref() == Some(&excerpt.file.new_text)
                    });
                    if is_as_before {
                        return None;
                    }
                    let mut excerpts = Vec::new();
                    for excerpt in combined {
                        let edit = excerpt.edit;
                        let shown = excerpt.shown.into_inner();
                        if !excerpt.is_combined {
                            excerpts.push(ComputedDiff::clone(edits.get(edit)?));
                            source.excerpts.push(SourceExcerpt {
                                edit,
                                combined: None,
                                shown,
                            });
                            continue;
                        }
                        let file = excerpt.file;
                        let computed = known
                            .and_then(|(_, source)| {
                                source
                                    .excerpts
                                    .iter()
                                    .filter_map(|excerpt| excerpt.combined.as_ref())
                                    .find(|previous| previous.file == file)
                            })
                            .cloned()
                            .unwrap_or_else(|| ComputedDiff::deferred(Arc::unwrap_or_clone(file)));
                        if computed.state == DiffState::Pending {
                            pending.push(computed.clone());
                        }
                        source.excerpts.push(SourceExcerpt {
                            edit,
                            combined: Some(computed.clone()),
                            shown,
                        });
                        excerpts.push(computed);
                    }
                    let joined = match excerpts.as_slice() {
                        [only] => only.clone(),
                        _ => ComputedDiff::joined(&excerpts.iter().collect::<Vec<_>>()),
                    }
                    .replacing(known.map(|(diff, _)| *diff));
                    source.waits_for_edits = joined.state == DiffState::Pending;
                    return Some((joined, source));
                }
                let file = FileDiff {
                    path: first.file.path.clone(),
                    old_text: first.file.old_text.clone(),
                    new_text: latest.file.new_text.clone(),
                };
                if file.is_as_before() {
                    return None;
                }
                let diff = ComputedDiff::deferred(file).replacing(known.map(|(diff, _)| *diff));
                if diff.state == DiffState::Pending {
                    pending.push(diff.clone());
                }
                Some((diff, source))
            })
            .collect::<Vec<_>>();
        let mut listed = recorded_files
            .into_iter()
            .chain(files_of_tools)
            .collect::<Vec<_>>();
        self.renamed_sources = self.join_renames(&mut listed, &mut pending);
        let (changed_files, sources): (Vec<_>, Vec<_>) = listed.into_iter().unzip();
        let has_new_writes = !self
            .changed_file_writes()
            .eq(sources.iter().map(|source| source.writes));
        if has_new_writes || self.changed_files != changed_files {
            self.changed_files = changed_files;
            cx.notify();
        }
        self.changed_file_sources = sources;
        self.schedule_diffs(pending, cx);
    }

    /// Makes one entry of a file that a command renamed, out of the one of its old path and the
    /// one of its new path, and returns what the old paths were listed for.
    fn join_renames(
        &self,
        listed: &mut Vec<(ComputedDiff, ChangedFileSource)>,
        pending: &mut Vec<ComputedDiff>,
    ) -> Vec<(PathBuf, ChangedFileSource)> {
        let changes = &self.command_changes.files;
        if changes.iter().all(|change| change.renamed_from.is_none()) {
            return Vec::new();
        }
        // A folder of hundreds of files can be renamed, and this runs for every streamed chunk.
        let removals = changes
            .iter()
            .filter(|change| change.is_removal)
            .map(|change| ((change.turn, change.diff.path()), change))
            .collect::<HashMap<_, _>>();
        let indices = listed
            .iter()
            .enumerate()
            .map(|(index, (diff, _))| (diff.path().to_path_buf(), index))
            .collect::<HashMap<_, _>>();
        let previous_renames = self
            .changed_files
            .iter()
            .filter(|diff| diff.renamed_from.is_some())
            .map(|diff| (diff.path(), diff))
            .collect::<HashMap<_, _>>();
        let mut merged = HashSet::new();
        for change in changes {
            let Some(old_path) = change.renamed_from.as_deref() else {
                continue;
            };
            let Some(removal) = removals.get(&(change.turn, old_path)) else {
                continue;
            };
            let (Some(&old_index), Some(&new_index)) =
                (indices.get(old_path), indices.get(change.diff.path()))
            else {
                continue;
            };
            if merged.contains(&old_index) || merged.contains(&new_index) {
                continue;
            }
            let (Some((old, old_source)), Some((new, new_source))) =
                (listed.get(old_index), listed.get(new_index))
            else {
                continue;
            };
            // Neither a file made again at the old path, nor one whose new path holds only parts
            // of its text, is a rename any more.
            let is_rename = old_source
                .edits
                .last()
                .is_some_and(|edit| Arc::ptr_eq(edit, &removal.diff.file))
                && new.file.old_text.is_none()
                && new_source.excerpts.len() <= 1;
            if !is_rename {
                continue;
            }
            let renamed_from = match (&old.renamed_from, &old.file.old_text) {
                (Some(first_path), _) => Some(first_path.clone()),
                (None, Some(_)) => Some(old_path.to_path_buf()),
                // The file is new, wherever it is now.
                (None, None) => None,
            };
            if renamed_from.is_some() {
                let previous = previous_renames.get(change.diff.path()).filter(|previous| {
                    previous.renamed_from == renamed_from
                        && previous.file.old_text == old.file.old_text
                        && previous.file.new_text == new.file.new_text
                });
                let diff = match previous {
                    Some(previous) => ComputedDiff::clone(previous),
                    None => ComputedDiff::renamed(
                        FileDiff {
                            path: new.file.path.clone(),
                            old_text: old.file.old_text.clone(),
                            new_text: new.file.new_text.clone(),
                        },
                        renamed_from,
                    ),
                };
                if diff.state == DiffState::Pending {
                    pending.push(diff.clone());
                }
                if let Some((new, _)) = listed.get_mut(new_index) {
                    *new = diff;
                }
            }
            merged.insert(old_index);
        }
        let mut renamed_sources = Vec::new();
        let mut index = 0;
        listed.retain_mut(|(diff, source)| {
            let keep = !merged.contains(&index);
            if !keep {
                let source = ChangedFileSource {
                    edits: std::mem::take(&mut source.edits),
                    writes: source.writes,
                    waits_for_edits: false,
                    excerpts: Vec::new(),
                };
                renamed_sources.push((diff.path().to_path_buf(), source));
            }
            index += 1;
            keep
        });
        renamed_sources
    }

    /// Works `files` out in the background, except for those that already are.
    fn schedule_diffs(&mut self, diffs: Vec<ComputedDiff>, cx: &mut Context<Self>) {
        let mut scheduled = self
            .diff_jobs
            .iter()
            .flat_map(|job| job.files.iter().map(Arc::as_ptr))
            .collect::<HashSet<_>>();
        // Other agents may mean the line of the first change, not the one the text starts with.
        let tells_lines = self.harness == Harness::ClaudeCode;
        let (small, large): (Vec<_>, Vec<_>) = diffs
            .into_iter()
            .filter(|diff| scheduled.insert(Arc::as_ptr(&diff.file)))
            .map(|diff| (diff.file, diff.line.filter(|_| tells_lines)))
            .partition(|(file, _)| file.size() <= SMALL_DIFF_BYTES);
        let jobs = std::iter::once(small)
            .filter(|diffs| !diffs.is_empty())
            .chain(large.into_iter().map(|diff| vec![diff]));
        let excerpt_source =
            (self.harness != Harness::Omp).then(|| (self.fs.clone(), self.directory.clone()));
        for diffs in jobs {
            let id = self.next_diff_job;
            self.next_diff_job += 1;
            let files = diffs.iter().map(|(file, _)| file.clone()).collect();
            let computed = cx.background_spawn(placed_diffs(diffs, excerpt_source.clone()));
            let task = cx.spawn(async move |this, cx| {
                let computed = computed.await;
                this.update(cx, |this, cx| {
                    this.diff_jobs.retain(|job| job.id != id);
                    this.apply_computed_diffs(computed);
                    if this
                        .changed_file_sources
                        .iter()
                        .any(|source| source.waits_for_edits)
                    {
                        this.refresh_changed_files(cx);
                    }
                    cx.notify();
                })
                .ok();
            });
            self.diff_jobs.push(DiffJob {
                id,
                files,
                _task: task,
            });
        }
    }

    /// Gives diffs worked out in the background to every tool and changed file
    /// that waits on them.
    fn apply_computed_diffs(&mut self, computed: Vec<ComputedDiff>) {
        let computed = computed
            .into_iter()
            .map(|diff| (Arc::as_ptr(&diff.file), diff))
            .collect::<HashMap<_, _>>();
        let apply = |diff: &mut ComputedDiff| match computed.get(&Arc::as_ptr(&diff.file)) {
            Some(computed) => {
                let renamed_from = diff.renamed_from.take();
                *diff = computed.clone();
                diff.renamed_from = renamed_from;
                true
            }
            None => false,
        };
        let apply_to_tool = |tool: &mut ToolEntry| {
            tool.diffs
                .iter_mut()
                .fold(false, |changed, diff| apply(diff) || changed)
        };
        self.entries.update_each(|entry| {
            if let ThreadEntry::Tool(tool) = entry {
                apply_to_tool(tool)
            } else {
                false
            }
        });
        let children = self.children.update_tools(apply_to_tool);
        self.note_child_updates(children);
        let combined = self
            .changed_file_sources
            .iter_mut()
            .flat_map(|source| &mut source.excerpts)
            .filter_map(|excerpt| excerpt.combined.as_mut());
        for diff in self.changed_files.iter_mut().chain(combined) {
            apply(diff);
        }
    }

    pub fn option(&self, category: OptionCategory) -> Option<&ThreadOption> {
        self.options
            .iter()
            .find(|option| option.category == category)
    }
}

fn filesystem_path(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    let Ok(url) = url::Url::parse(text) else {
        return path;
    };
    let Ok(file_path) = url.to_file_path() else {
        return path;
    };
    file_path
}

fn permission_mode_option(options: &[ThreadOption]) -> Option<&ThreadOption> {
    options
        .iter()
        .find(|option| {
            option.category == OptionCategory::Mode && option.source == OptionSource::ConfigOption
        })
        .or_else(|| {
            options
                .iter()
                .find(|option| option.category == OptionCategory::Mode)
        })
}

fn access_option(harness: Harness, options: &[ThreadOption]) -> Option<&ThreadOption> {
    match harness {
        Harness::ClaudeCode | Harness::Codex => permission_mode_option(options),
        Harness::KiroCli => options
            .iter()
            .find(|option| option.id == kiro::AUTOPILOT_OPTION),
        Harness::Omp => options.iter().find(|option| offers_yolo(option)),
    }
}

/// The modes a new session is put into, the first the agent offers.
pub(crate) fn default_modes(harness: Harness) -> &'static [&'static str] {
    match harness {
        Harness::ClaudeCode => &["bypassPermissions", "auto", "acceptEdits"],
        Harness::Codex => &["agent-full-access", "agent", "workspace-write"],
        Harness::KiroCli | Harness::Omp => &[YOLO],
    }
}

/// The choice Flint adds for an agent that has no mode without questions while it runs: Flint
/// answers yes to all of them.
const YOLO: &str = "yolo";

/// The value of the option with the [`YOLO`] choice under which the agent does the ordinary work
/// by itself and asks about the rest. The agent runs under it in either case.
fn asking_value(harness: Harness) -> Option<&'static str> {
    match harness {
        Harness::KiroCli => Some("on"),
        Harness::Omp => Some("default"),
        Harness::ClaudeCode | Harness::Codex => None,
    }
}

/// Whether `asked` is the name of a model or whole words of it: `opus` is `claude-opus-5-6`, `op`
/// is not.
fn is_called(name: &str, asked: &str) -> bool {
    let (name, asked) = (name.to_lowercase(), asked.to_lowercase());
    let is_in_word = |next: Option<char>| next.is_some_and(char::is_alphanumeric);
    !asked.is_empty()
        && name.match_indices(&asked).any(|(start, found)| {
            !is_in_word(name[..start].chars().next_back())
                && !is_in_word(name[start + found.len()..].chars().next())
        })
}

fn offers_yolo(option: &ThreadOption) -> bool {
    option.choices.iter().any(|choice| choice.value == YOLO)
}

/// Names what the agent does under `asking_value`, and adds [`YOLO`] beside it.
fn offer_yolo(
    option: &mut ThreadOption,
    asking_value: &str,
    name: &'static str,
    description: &'static str,
) {
    let mut group = None;
    for choice in &mut option.choices {
        if choice.value == asking_value {
            choice.name = name.into();
            choice.description = Some(description.into());
            group = Some(choice.group.clone());
        }
    }
    if let Some(group) = group
        && !offers_yolo(option)
    {
        option.choices.push(OptionChoice {
            value: YOLO.into(),
            name: "YOLO".into(),
            description: Some("Auto-approve all tools".into()),
            group,
        });
    }
}

/// `replaced` are the modes the choice is made in place of.
pub(crate) fn preferred_mode_choice(
    option: &ThreadOption,
    candidates: &[&str],
    replaced: &[&str],
) -> Option<SharedString> {
    let matches = |choice: &OptionChoice, candidate: &str| {
        choice.value.as_ref().eq_ignore_ascii_case(candidate)
            || choice.name.as_ref().eq_ignore_ascii_case(candidate)
    };
    let current_is_replaced = replaced
        .iter()
        .copied()
        .any(|value| option.current.eq_ignore_ascii_case(value))
        || option
            .choices
            .iter()
            .find(|choice| choice.value == option.current || choice.name == option.current)
            .is_some_and(|choice| replaced.iter().copied().any(|value| matches(choice, value)));
    if !current_is_replaced {
        return None;
    }
    candidates.iter().copied().find_map(|candidate| {
        option
            .choices
            .iter()
            .find(|choice| matches(choice, candidate))
            .map(|choice| choice.value.clone())
    })
}

fn live_token_rate(generating: Duration, tokens: f64) -> Option<f64> {
    (generating >= MIN_GENERATING && tokens >= LIVE_RATE_MIN_TOKENS)
        .then(|| tokens / generating.as_secs_f64())
}

/// Whether the call is a command for the background. A subagent there has a row of its own.
fn starts_in_background(kind: ToolKind, raw_input: Option<&Value>) -> bool {
    kind == ToolKind::Execute
        && raw_input
            .and_then(|input| input.get("run_in_background"))
            .and_then(Value::as_bool)
            == Some(true)
}

fn repeats_conversation(update: &SessionUpdate) -> bool {
    match update {
        SessionUpdate::UserMessageChunk(_)
        | SessionUpdate::AgentMessageChunk(_)
        | SessionUpdate::AgentThoughtChunk(_)
        | SessionUpdate::ToolCall(_)
        | SessionUpdate::ToolCallUpdate(_)
        | SessionUpdate::Plan(_)
        | SessionUpdate::PlanRemoved(_)
        | SessionUpdate::SubagentUpdate(_)
        | SessionUpdate::SessionMessage(_) => true,
        SessionUpdate::AvailableCommandsUpdate(_)
        | SessionUpdate::CurrentModeUpdate(_)
        | SessionUpdate::ConfigOptionUpdate(_)
        | SessionUpdate::SessionInfoUpdate(_)
        | SessionUpdate::UsageUpdate(_)
        | SessionUpdate::Notice(_) => false,
        _ => false,
    }
}

fn text_of(content: &ContentBlock) -> Option<String> {
    match content {
        ContentBlock::Text(text) => Some(text.text.clone()),
        ContentBlock::ResourceLink(link) => Some(format!("[{}]({})", link.name, link.uri)),
        _ => None,
    }
}

/// The agent's name for a tool: ACP's `name`, or Claude Code's
/// `_meta.claudeCode.toolName`.
fn tool_name_of(name: Option<&str>, meta: Option<&schema::Meta>) -> Option<SharedString> {
    name.map(str::to_string)
        .or_else(|| {
            meta?
                .get("claudeCode")?
                .get("toolName")?
                .as_str()
                .map(str::to_string)
        })
        .filter(|name| !name.trim().is_empty())
        .map(SharedString::from)
}

fn tool_failure(status: ToolCallStatus, meta: Option<&schema::Meta>) -> Option<ToolFailure> {
    (status == ToolCallStatus::Failed)
        .then(|| kiro::tool_failure(meta).or_else(|| claude::tool_failure(meta)))
        .flatten()
}

/// A whole `tool_call`, which replaces what `previous` knew of the tool but
/// keeps its worked-out diffs.
fn tool_from_call(tool_call: schema::ToolCall, previous: Option<&ToolEntry>) -> ToolEntry {
    let mut diffs = diffs_of(
        &tool_call.content,
        previous
            .map(|tool| tool.diffs.as_slice())
            .unwrap_or_default(),
    );
    name_lines(&mut diffs, &tool_call.locations);
    let tool_name = tool_name_of(tool_call.name.as_deref(), tool_call.meta.as_ref())
        .or_else(|| previous.and_then(|tool| tool.tool_name.clone()));
    let output = output_of(&tool_call.content);
    let images = images_of(
        &tool_call.content,
        previous
            .map(|tool| tool.images.as_slice())
            .unwrap_or_default(),
    );
    let background = starts_in_background(tool_call.kind, tool_call.raw_input.as_ref())
        || tool_call
            .raw_output
            .as_ref()
            .is_some_and(omp::async_running);
    let mut tool = ToolEntry {
        id: tool_call.tool_call_id.0.to_string().into(),
        title: tool_call.title.into(),
        kind: tool_call.kind,
        status: tool_call.status,
        line: line_of(&tool_call.locations),
        paths: tool_call
            .locations
            .into_iter()
            .map(|location| filesystem_path(location.path))
            .collect(),
        diffs,
        output: None,
        raw_output: tool_call.raw_output,
        raw_input: tool_call.raw_input,
        tool_name,
        failure: tool_failure(tool_call.status, tool_call.meta.as_ref()),
        background,
        images,
        files: files_of(&tool_call.content),
        readings: ToolReadings::default(),
    };
    if let Some(output) = output {
        tool.replace_streamed_output(&output);
    }
    apply_tool_output_meta(&mut tool, tool_call.meta.as_ref());
    tool.drop_image_copies();
    add_written_file(&mut tool);
    tool.name_failed_edit();
    tool
}

/// A tool first heard of in a `tool_call_update`.
fn new_tool(update: &schema::ToolCallUpdate) -> ToolEntry {
    let fields = &update.fields;
    ToolEntry {
        id: update.tool_call_id.0.to_string().into(),
        title: fields.title.clone().unwrap_or_default().into(),
        kind: fields.kind.unwrap_or(ToolKind::Other),
        status: fields.status.unwrap_or(ToolCallStatus::Pending),
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_output: None,
        raw_input: None,
        tool_name: None,
        failure: None,
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: ToolReadings::default(),
    }
}

fn update_tool(tool: &mut ToolEntry, update: &schema::ToolCallUpdate) -> bool {
    let fields = &update.fields;
    let mut raw_changed = false;
    if let Some(title) = &fields.title {
        tool.title = title.clone().into();
    }
    if let Some(kind) = fields.kind {
        tool.kind = kind;
    }
    if let Some(status) = fields.status {
        tool.status = status;
        // Agents report a step that was stopped or denied like any other that failed.
        tool.failure = tool
            .failure
            .filter(|_| status == ToolCallStatus::Failed)
            .or_else(|| tool_failure(status, update.meta.as_ref()));
    }
    if let Some(locations) = &fields.locations {
        tool.paths = locations
            .iter()
            .map(|location| filesystem_path(location.path.clone()))
            .collect();
        tool.line = line_of(locations);
    }
    if let Some(content) = &fields.content {
        tool.diffs = diffs_of(content, &tool.diffs);
        name_lines(
            &mut tool.diffs,
            fields.locations.as_deref().unwrap_or_default(),
        );
        tool.images = images_of(content, &tool.images);
        tool.files = files_of(content);
        if let Some(output) = output_of(content) {
            tool.replace_streamed_output(&output);
        } else if !content
            .iter()
            .any(|content| matches!(content, ToolCallContent::Terminal(_)))
        {
            tool.replace_streamed_output("");
        }
    }
    if let Some(raw_output) = &fields.raw_output
        && tool.raw_output.as_ref() != Some(raw_output)
    {
        tool.raw_output = Some(raw_output.clone());
        raw_changed = true;
    }
    if let Some(raw_input) = &fields.raw_input
        && tool.raw_input.as_ref() != Some(raw_input)
    {
        tool.raw_input = Some(raw_input.clone());
        raw_changed = true;
    }
    if starts_in_background(tool.kind, fields.raw_input.as_ref()) {
        tool.background = true;
    }
    if tool.status == ToolCallStatus::Failed {
        // It was refused, or ended before it got there.
        tool.background = false;
    }
    if let Some(name) = tool_name_of(fields.name.as_deref(), update.meta.as_ref()) {
        tool.tool_name = Some(name);
    }
    apply_tool_output_meta(tool, update.meta.as_ref());
    if fields.content.is_some() || fields.raw_output.is_some() {
        tool.drop_image_copies();
    }
    add_written_file(tool);
    tool.name_failed_edit();
    raw_changed
}

fn add_written_file(tool: &mut ToolEntry) {
    if !tool.diffs.is_empty() || tool.status != ToolCallStatus::Completed {
        return;
    }
    if let Some(file) = omp::written_file(tool) {
        tool.diffs = vec![ComputedDiff::deferred(file)];
    }
}

fn apply_tool_output_meta(tool: &mut ToolEntry, meta: Option<&schema::Meta>) {
    let Some(meta) = meta else {
        return;
    };
    let data = |key: &str| {
        let value = meta.get(key)?;
        value
            .get("data")
            .and_then(Value::as_str)
            .or_else(|| value.as_str())
    };
    if let Some(output) = data("terminal_output") {
        tool.replace_streamed_output(output);
    } else if let Some(delta) = data("terminal_output_delta") {
        tool.append_streamed_output(delta);
    }
    if let Some(delta) = data("mcp_output_delta") {
        tool.append_streamed_output(delta);
    }
    if let Some(exit) = meta.get("terminal_exit") {
        let was_in_background = tool.background;
        if !tool.raw_output.as_ref().is_some_and(omp::async_running) {
            tool.background = false;
        }
        if !was_in_background || tool.background {
            // Agents give the status of a command that ran in the turn themselves.
            return;
        }
        let code_failed = exit
            .get("exit_code")
            .and_then(Value::as_i64)
            .is_some_and(|code| code != 0);
        let signalled = exit.get("signal").is_some_and(|signal| !signal.is_null());
        let output_failed = tool
            .output
            .as_deref()
            .is_some_and(|output| claude::exit_failure(output).is_some());
        if (code_failed || signalled || output_failed) && tool.status != ToolCallStatus::Failed {
            tool.status = ToolCallStatus::Failed;
            tool.failure = None;
        }
    }
}

const MAX_TOOL_OUTPUT_BYTES: usize = 2 * 1024 * 1024;

/// Agents send a tool's whole content with every update, so a diff whose
/// texts did not change keeps the lines worked out before.
fn diffs_of(content: &[ToolCallContent], previous: &[ComputedDiff]) -> Vec<ComputedDiff> {
    content
        .iter()
        .filter_map(|content| match content {
            ToolCallContent::Diff(diff) => Some(diff),
            _ => None,
        })
        .map(|diff| {
            let path = filesystem_path(diff.path.clone());
            let mut same_files = previous
                .iter()
                .filter(|previous| previous.path() == path.as_path());
            let same_file = same_files.clone().next();
            same_files
                .find(|previous| previous.has_texts(diff.old_text.as_deref(), &diff.new_text))
                .cloned()
                .unwrap_or_else(|| {
                    ComputedDiff::deferred(FileDiff {
                        path,
                        old_text: diff.old_text.clone(),
                        new_text: diff.new_text.clone(),
                    })
                    .replacing(same_file)
                })
        })
        .collect()
}

/// Claude Code names the place of each hunk beside the diff of it.
fn name_lines(diffs: &mut [ComputedDiff], locations: &[schema::ToolCallLocation]) {
    if diffs.len() != locations.len() {
        return;
    }
    for (diff, location) in diffs.iter_mut().zip(locations) {
        if diff.state == DiffState::Pending && diff.path().ends_with(&location.path) {
            diff.line = location.line;
        }
    }
}

fn are_whole_files(edits: &[&ComputedDiff]) -> bool {
    edits.windows(2).all(|pair| {
        let [earlier, later] = pair else {
            return false;
        };
        later.file.old_text.as_deref() == Some(earlier.file.new_text.as_str())
            || earlier.file == later.file
    })
}

/// What `edits` of excerpts come to: the index of the edit that sent each excerpt and, if other
/// edits touched the same place, what became of it. Goes on from `known`, whose edits are the
/// first of `edits`.
#[cfg(test)]
fn combined_excerpts(
    edits: &[&ComputedDiff],
    known: Option<&ChangedFileSource>,
) -> Vec<(usize, Option<Arc<FileDiff>>)> {
    combined_excerpt_results(edits, known)
        .into_iter()
        .map(|excerpt| (excerpt.edit, excerpt.is_combined.then_some(excerpt.file)))
        .collect()
}

fn combined_excerpt_results(
    edits: &[&ComputedDiff],
    known: Option<&ChangedFileSource>,
) -> Vec<CombinedExcerpt> {
    let known = known.filter(|known| !known.excerpts.is_empty());
    let mut excerpts = known
        .into_iter()
        .flat_map(|known| &known.excerpts)
        .filter_map(|excerpt| {
            let file = match &excerpt.combined {
                Some(combined) => &combined.file,
                None => &edits.get(excerpt.edit)?.file,
            };
            Some(CombinedExcerpt::with_shown(
                excerpt.edit,
                file.clone(),
                excerpt.combined.is_some(),
                excerpt.shown.clone(),
            ))
        })
        .collect::<Vec<_>>();
    let known_edits = known.map_or(0, |known| known.edits.len());
    for (index, edit) in edits.iter().enumerate().skip(known_edits) {
        add_excerpt(&mut excerpts, index, &edit.file);
    }
    excerpts
}

#[derive(Debug)]
struct CombinedExcerpt {
    edit: usize,
    file: Arc<FileDiff>,
    is_combined: bool,
    /// `file` as Claude Code shows it, if that is something else.
    shown: OnceCell<Option<Arc<FileDiff>>>,
}

impl PartialEq for CombinedExcerpt {
    fn eq(&self, other: &Self) -> bool {
        self.edit == other.edit && self.is_combined == other.is_combined && self.file == other.file
    }
}

impl CombinedExcerpt {
    fn new(edit: usize, file: Arc<FileDiff>, is_combined: bool) -> Self {
        Self {
            edit,
            file,
            is_combined,
            shown: OnceCell::new(),
        }
    }

    fn with_shown(
        edit: usize,
        file: Arc<FileDiff>,
        is_combined: bool,
        shown: Option<Option<Arc<FileDiff>>>,
    ) -> Self {
        Self {
            edit,
            file,
            is_combined,
            shown: shown.map_or_else(OnceCell::new, OnceCell::from),
        }
    }

    fn shown(&self) -> Option<&Arc<FileDiff>> {
        self.shown
            .get_or_init(|| self.file.as_claude_shows().map(Arc::new))
            .as_ref()
    }

    fn has_shown(&self) -> bool {
        self.shown().is_some()
    }

    fn text(&self, as_shown: bool) -> &Arc<FileDiff> {
        if as_shown {
            self.shown().unwrap_or(&self.file)
        } else {
            &self.file
        }
    }

    /// Whether `text`, which Claude Code shows as `shown_text`, has what was written here.
    fn is_written_in(&self, text: &str, shown_text: &str) -> bool {
        if self.file.old_text.is_none() {
            let shown = self.text(true);
            return text == self.file.new_text || shown_text == shown.new_text;
        }
        if self.file.old_text.as_deref() == Some("") {
            return false;
        }
        fn old_text(file: &FileDiff) -> &str {
            file.old_text.as_deref().unwrap_or_default()
        }
        let has = |text: &str, part: &str| memmem::find(text.as_bytes(), part.as_bytes()).is_some();
        let shown = self.text(true);
        has(shown_text, &shown.new_text)
            && (has(&shown.new_text, old_text(shown))
                || !has(shown_text, old_text(shown)) && !has(text, old_text(&self.file)))
    }
}

/// Adds the edit with this index to what became of the excerpts before it.
fn add_excerpt(excerpts: &mut Vec<CombinedExcerpt>, index: usize, edit: &Arc<FileDiff>) {
    let added = CombinedExcerpt::new(index, edit.clone(), false);
    if edit.old_text.is_none() {
        // The whole file is written, so nothing is left of the edits before.
        let replaces = !excerpts.is_empty();
        excerpts.clear();
        excerpts.push(CombinedExcerpt {
            is_combined: replaces,
            ..added
        });
        return;
    }
    // Claude Code sends what it writes as it is, but what it edits as it shows it.
    if !combine_excerpt(excerpts, &added, false) {
        let has_shown_texts = added.has_shown() || excerpts.iter().any(CombinedExcerpt::has_shown);
        if !(has_shown_texts && combine_excerpt(excerpts, &added, true)) {
            excerpts.push(added);
        }
    }
}

/// Combines the edit with the excerpts it touches. Returns whether there are any.
fn combine_excerpt(
    excerpts: &mut Vec<CombinedExcerpt>,
    added: &CombinedExcerpt,
    as_shown: bool,
) -> bool {
    let edit = added.text(as_shown);
    let old_text = edit.old_text.as_deref().unwrap_or_default();
    // Made once, as that costs more than a search and a file can have hundreds of edits.
    let finder = finder_of(old_text);
    let mut holders = excerpts.iter_mut().enumerate().filter(|(_, earlier)| {
        !old_text.is_empty() && only_place_of(&finder, &earlier.text(as_shown).new_text).is_some()
    });
    if let (Some((held, holder)), None) = (holders.next(), holders.next()) {
        let earlier = holder.text(as_shown);
        let file = FileDiff {
            path: earlier.path.clone(),
            old_text: earlier.old_text.clone(),
            new_text: earlier.new_text.replacen(old_text, &edit.new_text, 1),
        };
        *holder = CombinedExcerpt::new(holder.edit, Arc::new(file), true);
        drop_changed_context(excerpts, edit, as_shown, Some(held));
        return true;
    }
    let mut touched = excerpts
        .iter()
        .enumerate()
        .filter_map(|(index, earlier)| Some((place_in_edit(earlier.text(as_shown), edit)?, index)))
        .collect::<Vec<_>>();
    touched.sort_unstable();
    let Some(file) = with_touched_excerpts(edit, &mut touched, |index| {
        excerpts
            .get(index)
            .map(|excerpt| excerpt.text(as_shown).as_ref())
    }) else {
        return false;
    };
    let mut index = 0;
    excerpts.retain(|_| {
        let is_touched = touched.iter().any(|(_, touched)| *touched == index);
        index += 1;
        !is_touched
    });
    drop_changed_context(excerpts, edit, as_shown, None);
    excerpts.push(CombinedExcerpt::new(added.edit, Arc::new(file), true));
    true
}

/// Takes the lines that `edit` changes out of the context of the excerpts it was not combined with.
fn drop_changed_context(
    excerpts: &mut [CombinedExcerpt],
    edit: &FileDiff,
    as_shown: bool,
    combined: Option<usize>,
) {
    for (index, excerpt) in excerpts.iter_mut().enumerate() {
        if combined != Some(index)
            && let Some(file) = without_changed_context(excerpt.text(as_shown), edit)
        {
            *excerpt = CombinedExcerpt::new(excerpt.edit, Arc::new(file), true);
        }
    }
}

/// `earlier` without the context lines that `edit` removed or rewrote. Excerpts that share only
/// context stay apart, so one of them would go on showing such lines after the other got the edit.
fn without_changed_context(earlier: &FileDiff, edit: &FileDiff) -> Option<FileDiff> {
    let edited = edit.old_text.as_deref()?;
    let place = only_place(edited, &earlier.new_text)?;
    let before = edited.split('\n').collect::<Vec<_>>();
    let after = edit.new_text.split('\n').collect::<Vec<_>>();
    let same = |(one, other): &(&&str, &&str)| one == other;
    let start = before.iter().zip(&after).take_while(same).count();
    let kept_at_end = before.iter().rev().zip(after.iter().rev());
    let kept_at_end = kept_at_end
        .take_while(same)
        .count()
        .min(before.len().min(after.len()) - start);
    let end = before.len() - kept_at_end;

    let mut written = earlier.new_text.split('\n').collect::<Vec<_>>();
    let mut replaced = earlier.old_text.as_deref()?.split('\n').collect::<Vec<_>>();
    let first = edited.get(..place)?.matches('\n').count();
    // The lines of `earlier` that the edit changes, none of them if it only inserts between two.
    let from = start.saturating_sub(first).min(written.len());
    let to = end.saturating_sub(first).min(written.len());
    let leading = written.iter().zip(&replaced).take_while(same).count();
    let trailing = written.iter().rev().zip(replaced.iter().rev());
    let trailing = trailing.take_while(same).count();
    // Everything from there to the edge goes, so that what is left stays in one piece.
    if to <= leading && to > 0 {
        written.drain(..to);
        replaced.drain(..to);
    } else if from >= written.len() - trailing && from < written.len() {
        let cut = written.len() - from;
        written.truncate(from);
        replaced.truncate(replaced.len().checked_sub(cut)?);
    } else {
        return None;
    }
    Some(FileDiff {
        path: earlier.path.clone(),
        old_text: Some(replaced.join("\n")),
        new_text: written.join("\n"),
    })
}

/// Where the text of `earlier` starts in the old text of `edit`, negative if it starts above that.
/// It may be there as a whole, or reach over one of its ends.
fn place_in_edit(earlier: &FileDiff, edit: &FileDiff) -> Option<isize> {
    let old_text = edit.old_text.as_deref()?;
    let written = earlier.new_text.as_str();
    if written.is_empty() {
        return None;
    }
    if let Some(place) = only_place(old_text, written) {
        return isize::try_from(place).ok();
    }
    let replaced = earlier.old_text.as_deref().unwrap_or_default();
    // Lines around a change say little: there are many blank ones and brackets in a file.
    let is_told = |shared: &str, unchanged: usize| {
        shared.len() > unchanged && shared.contains(char::is_alphanumeric)
    };
    let above = shared_lines(written, old_text).filter_map(|shared| {
        let unchanged = common_end(replaced, written).min(common_start(old_text, &edit.new_text));
        is_told(old_text.get(..shared)?, unchanged).then(|| {
            isize::try_from(written.len() - shared)
                .ok()
                .map(|start| -start)
        })?
    });
    let below = shared_lines(old_text, written).filter_map(|shared| {
        let unchanged = common_start(replaced, written).min(common_end(old_text, &edit.new_text));
        is_told(written.get(..shared)?, unchanged)
            .then(|| isize::try_from(old_text.len() - shared).ok())?
    });
    let mut places = above.chain(below);
    let place = places.next()?;
    places.next().is_none().then_some(place)
}

/// `edit` together with the excerpts it touches, which are in the order of their places in its old
/// text. Those that don't fit beside the others are taken out of `touched`.
fn with_touched_excerpts<'a>(
    edit: &FileDiff,
    touched: &mut Vec<(isize, usize)>,
    excerpt: impl Fn(usize) -> Option<&'a FileDiff>,
) -> Option<FileDiff> {
    let edited = edit.old_text.as_deref()?;
    let length = isize::try_from(edited.len()).ok()?;
    let part = |from: isize, to: isize| {
        let range = usize::try_from(from).ok()?..usize::try_from(to).ok()?;
        edited.get(range)
    };
    let mut above = "";
    let mut below = "";
    let mut old_text = String::new();
    let mut done = touched.first()?.0.min(0);
    let mut creates = false;
    touched.retain(|(start, index)| {
        let Some(earlier) = excerpt(*index) else {
            return false;
        };
        let replaced = earlier.old_text.as_deref().unwrap_or_default();
        // The unchanged lines after one change may be those before the next one as well.
        let repeated = usize::try_from(done - start).unwrap_or_default();
        if repeated > common_start(replaced, &earlier.new_text) {
            return false;
        }
        let Ok(end) = isize::try_from(earlier.new_text.len()).map(|length| start + length) else {
            return false;
        };
        if *start < 0 && above.is_empty() {
            above = earlier
                .new_text
                .get(..start.unsigned_abs())
                .unwrap_or_default();
        }
        if end > length.max(done) {
            below = usize::try_from(length - start)
                .ok()
                .and_then(|inside| earlier.new_text.get(inside..))
                .unwrap_or_default();
        }
        old_text.push_str(part(done, *start).unwrap_or_default());
        old_text.push_str(replaced.get(repeated..).unwrap_or_default());
        done = done.max(end);
        creates |= earlier.old_text.is_none();
        true
    });
    if touched.is_empty() {
        return None;
    }
    old_text.push_str(part(done, length).unwrap_or_default());
    Some(FileDiff {
        path: edit.path.clone(),
        old_text: (!(creates && old_text.is_empty())).then_some(old_text),
        new_text: [above, edit.new_text.as_str(), below].concat(),
    })
}

fn lines_before_excerpt(text: &str, old_text: &str, new_text: &str) -> Option<usize> {
    let written = only_place(text, new_text)
        .filter(|_| !text.contains(old_text) || new_text.contains(old_text));
    let place = written.or_else(|| {
        only_place(text, old_text)
            .filter(|_| !text.contains(new_text) || old_text.contains(new_text))
    })?;
    Some(text.get(..place)?.matches('\n').count())
}

async fn lines_before_in_file(
    fs: Option<&dyn Fs>,
    path: &Path,
    old_text: &str,
    new_text: &str,
) -> Option<usize> {
    let fs = fs?;
    let metadata = fs.metadata(path).await.log_err()??;
    if metadata.is_dir || metadata.len > MAX_DIFF_BYTES as u64 {
        return None;
    }
    let text = fs.load(path).await.log_err()?;
    lines_before_excerpt(&text, old_text, new_text).or_else(|| {
        lines_before_excerpt(
            &as_claude_shows(&text),
            &as_claude_shows(old_text),
            &as_claude_shows(new_text),
        )
    })
}

async fn placed_diffs(
    files: Vec<(Arc<FileDiff>, Option<u32>)>,
    excerpt_source: Option<(Option<Arc<dyn Fs>>, PathBuf)>,
) -> Vec<ComputedDiff> {
    let mut diffs = Vec::with_capacity(files.len());
    for (file, line) in files {
        let lines_before = match (&excerpt_source, file.old_text.as_deref()) {
            (Some((fs, directory)), Some(old_text)) if !old_text.is_empty() => {
                let path = directory.join(&file.path);
                lines_before_in_file(fs.as_deref(), &path, old_text, &file.new_text)
                    .await
                    .or_else(|| usize::try_from(line?.saturating_sub(1)).ok())
            }
            _ => Some(0),
        };
        diffs.push(ComputedDiff::placed(file, lines_before));
    }
    diffs
}

fn is_claude_plan(path: &Path) -> bool {
    path.parent()
        .is_some_and(|folder| folder.ends_with(".claude/plans"))
}

fn without_code_fence(text: &str) -> &str {
    let is_fence = |line: &str| line.starts_with("```");
    let trimmed = text.trim();
    let is_one_block = trimmed.lines().filter(|line| is_fence(line)).count() == 2
        && trimmed.lines().next().is_some_and(is_fence)
        && trimmed.lines().last().is_some_and(|line| line == "```");
    if !is_one_block {
        return text;
    }
    trimmed
        .split_once('\n')
        .and_then(|(_, rest)| rest.rsplit_once('\n').or(Some(("", rest))))
        .map_or(text, |(content, _)| content)
}

fn output_of(content: &[ToolCallContent]) -> Option<SharedString> {
    let text = content
        .iter()
        .filter_map(|content| match content {
            ToolCallContent::Content(content) => text_of(&content.content),
            _ => None,
        })
        .map(|text| without_code_fence(&text).to_string())
        .collect::<Vec<_>>()
        .join("\n");
    (!text.trim().is_empty()).then(|| text.into())
}

fn images_of(content: &[ToolCallContent], known: &[AgentImage]) -> Vec<AgentImage> {
    content
        .iter()
        .filter_map(|content| match content {
            ToolCallContent::Content(content) => AgentImage::of(&content.content, known),
            _ => None,
        })
        .collect()
}

fn files_of(content: &[ToolCallContent]) -> Vec<AgentFile> {
    content
        .iter()
        .filter_map(|content| match content {
            ToolCallContent::Content(content) => AgentFile::of(&content.content),
            _ => None,
        })
        .collect()
}

/// The line to open a tool's file at. It is only used for a tool that is about one file.
fn line_of(locations: &[schema::ToolCallLocation]) -> Option<u32> {
    locations.iter().find_map(|location| location.line)
}

fn thread_options(
    config_options: &[SessionConfigOption],
    modes: Option<&schema::SessionModeState>,
) -> Vec<ThreadOption> {
    let mut options = config_options
        .iter()
        .filter_map(|option| {
            let SessionConfigKind::Select(select) = &option.kind else {
                return None;
            };
            let choice = |choice: &schema::SessionConfigSelectOption,
                          group: Option<SharedString>| {
                OptionChoice {
                    value: choice.value.0.to_string().into(),
                    name: choice.name.clone().into(),
                    description: choice.description.clone().map(Into::into),
                    group,
                }
            };
            let choices: Vec<OptionChoice> = match &select.options {
                SessionConfigSelectOptions::Ungrouped(choices) => {
                    choices.iter().map(|value| choice(value, None)).collect()
                }
                SessionConfigSelectOptions::Grouped(groups) => groups
                    .iter()
                    .flat_map(|group| {
                        let name = SharedString::from(group.name.clone());
                        group
                            .options
                            .iter()
                            .map(move |value| choice(value, Some(name.clone())))
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let category = match &option.category {
                Some(SessionConfigOptionCategory::Model) => OptionCategory::Model,
                Some(SessionConfigOptionCategory::Mode) => OptionCategory::Mode,
                Some(SessionConfigOptionCategory::ThoughtLevel) => OptionCategory::Thinking,
                _ => OptionCategory::Other,
            };
            Some(ThreadOption {
                id: option.id.0.to_string().into(),
                name: option.name.clone().into(),
                category,
                current: select.current_value.0.to_string().into(),
                choices: if category == OptionCategory::Model {
                    with_provider_groups(choices)
                } else {
                    choices
                },
                source: OptionSource::ConfigOption,
            })
        })
        .collect::<Vec<_>>();
    let has_mode_option = options
        .iter()
        .any(|option| option.category == OptionCategory::Mode);
    if let Some(modes) = modes
        && !has_mode_option
        && !modes.available_modes.is_empty()
    {
        options.push(ThreadOption {
            id: "mode".into(),
            name: "Mode".into(),
            category: OptionCategory::Mode,
            current: modes.current_mode_id.0.to_string().into(),
            choices: modes
                .available_modes
                .iter()
                .map(|mode| OptionChoice {
                    value: mode.id.0.to_string().into(),
                    name: mode.name.clone().into(),
                    description: mode.description.clone().map(Into::into),
                    group: None,
                })
                .collect(),
            source: OptionSource::LegacyMode,
        });
    }
    options
}

/// Lists `provider/id` models under their provider, the way omp's model
/// picker does, when the agent did not group them itself.
fn with_provider_groups(mut choices: Vec<OptionChoice>) -> Vec<OptionChoice> {
    let has_groups = choices.iter().any(|choice| choice.group.is_some());
    let all_routed = choices.iter().all(|choice| {
        choice
            .value
            .split_once('/')
            .is_some_and(|(provider, id)| !provider.is_empty() && !id.is_empty())
    });
    if has_groups || !all_routed {
        return choices;
    }
    for choice in &mut choices {
        choice.group = choice
            .value
            .split_once('/')
            .map(|(provider, _)| SharedString::from(provider.to_string()));
    }
    choices
}

/// The models Kiro's V2 agent lists beside the protocol's config options.
fn legacy_models(session: &Value) -> Option<ThreadOption> {
    let models = session.get("models")?;
    let current = models.get("currentModelId")?.as_str()?;
    let text = |model: &Value, key: &str| {
        model
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(ToOwned::to_owned)
    };
    let choices: Vec<OptionChoice> = models
        .get("availableModels")?
        .as_array()?
        .iter()
        .filter_map(|model| {
            let value = text(model, "modelId")?;
            Some(OptionChoice {
                name: text(model, "name").unwrap_or_else(|| value.clone()).into(),
                description: text(model, "description").map(Into::into),
                value: value.into(),
                group: None,
            })
        })
        .collect();
    if choices.is_empty() {
        return None;
    }
    Some(ThreadOption {
        id: "model".into(),
        name: "Model".into(),
        category: OptionCategory::Model,
        current: current.to_string().into(),
        choices: with_provider_groups(choices),
        source: OptionSource::LegacyModel,
    })
}

#[cfg(test)]
mod claude_codex_tests;
#[cfg(test)]
mod events_tests;
#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod tests;
