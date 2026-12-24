use std::{
    collections::HashMap,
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
use anyhow::{Context as _, Result};
use futures::{StreamExt as _, future::LocalBoxFuture};
use gpui::{AppContext as _, Context, Entity, EventEmitter, SharedString, Task, TaskExt as _};
use language::LanguageRegistry;
use markdown::Markdown;
use serde_json::Value;
use util::ResultExt as _;

use crate::{
    acp::{self, AcpConnection, AgentCommand, AgentEvent, AgentLauncher},
    harness::Harness,
};

pub mod child_sessions;
pub mod claude;
pub mod elicitation;
pub mod keywords;
pub mod kiro;
pub mod mentions;
pub mod omp;
pub mod sessions;

use child_sessions::ChildSessions;
use mentions::MentionDelivery;
use sessions::AgentFeatures;

/// A request that sets an option, answered with the agent's options after it.
type OptionRequest = LocalBoxFuture<'static, Result<Option<Vec<SessionConfigOption>>>>;

#[derive(Debug, Clone, PartialEq)]
pub enum ThreadStatus {
    Starting,
    Idle,
    Working { since: Instant },
    NeedsApproval,
    Failed(SharedString),
    Closed(SharedString),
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

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserMessage {
    pub text: String,
    pub images: Vec<schema::ImageContent>,
}

impl From<String> for UserMessage {
    fn from(text: String) -> Self {
        Self {
            text,
            images: Vec::new(),
        }
    }
}

/// What one turn took, as the agent reports it when the turn ends.
#[derive(Debug, Clone, Default, PartialEq)]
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
}

impl TurnStats {
    pub fn tokens_per_second(&self) -> Option<f64> {
        let output_tokens = self.output_tokens.filter(|tokens| *tokens > 0)? as f64;
        let seconds = self.duration.as_secs_f64();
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
    pub output: Option<SharedString>,
    /// The agent's own result data. omp's `task` tool reports its subagents
    /// here while they run.
    pub raw_output: Option<Value>,
    /// The tool's arguments, such as Claude Code's Bash `command`.
    pub raw_input: Option<Value>,
    /// The agent's own name for the tool, such as Claude Code's `Grep`.
    pub tool_name: Option<SharedString>,
}

impl ToolEntry {
    pub fn subagents(&self) -> Vec<Subagent> {
        self.raw_output
            .as_ref()
            .map(subagents_of)
            .unwrap_or_default()
    }
}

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
            context: context(progress),
            cost: progress.get("cost").and_then(Value::as_f64).or_else(|| {
                progress
                    .pointer("/usage/cost/total")
                    .and_then(Value::as_f64)
            }),
            duration: number(progress, "durationMs").map(Duration::from_millis),
            model: model(progress),
            thinking: text(progress, "resolvedThinkingLevel"),
            role: text(progress, "modelRole"),
            model_is_fallback: progress
                .get("resolvedModelIsFallback")
                .and_then(Value::as_bool)
                == Some(true),
            output: None,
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
        subagent.output = output;
        if let Some(assignment) = text(result, "assignment") {
            subagent.task = assignment;
        } else if subagent.task.is_empty() {
            subagent.task = task_of(result);
        }
        if let Some(tokens) = number(result, "tokens") {
            subagent.tokens = tokens;
        }
        if let Some(duration) = number(result, "durationMs") {
            subagent.duration = Some(Duration::from_millis(duration));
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
    /// The unified diff, one entry per line, with a header before each hunk.
    pub fn lines(&self) -> Vec<DiffLine> {
        let old_text = self.old_text.as_deref().unwrap_or("");
        let patch = diffy::create_patch(old_text, &self.new_text);
        let mut lines = Vec::new();
        for hunk in patch.hunks() {
            lines.push(DiffLine::Hunk(format!(
                "@@ -{},{} +{},{} @@",
                hunk.old_range().start(),
                hunk.old_range().len(),
                hunk.new_range().start(),
                hunk.new_range().len()
            )));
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

/// Texts up to this size are diffed when they arrive. Larger ones are diffed
/// in the background: diffing a big file takes long enough to stall the
/// window.
const IMMEDIATE_DIFF_BYTES: usize = 64 * 1024;
/// Texts above this size are not diffed line by line at all.
pub(crate) const MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffState {
    Ready,
    /// Being diffed in the background; its lines only say so until then.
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
}

impl ComputedDiff {
    pub fn new(file: FileDiff) -> Self {
        Self::computed(Arc::new(file))
    }

    fn computed(file: Arc<FileDiff>) -> Self {
        let lines: Arc<[DiffLine]> = file.lines().into();
        let (added, removed) = count_lines(&lines);
        Self {
            file,
            lines,
            added,
            removed,
            state: DiffState::Ready,
        }
    }

    /// Diffs small texts now. Larger ones are left [`DiffState::Pending`] for
    /// the thread to diff in the background, and the largest are never diffed.
    pub(crate) fn deferred(file: FileDiff) -> Self {
        let size = file.old_text.as_ref().map_or(0, String::len) + file.new_text.len();
        if size <= IMMEDIATE_DIFF_BYTES {
            return Self::new(file);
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
            file: Arc::new(file),
            lines: Arc::from([DiffLine::Hunk(note)]),
            added: 0,
            removed: 0,
            state,
        }
    }

    pub fn path(&self) -> &Path {
        &self.file.path
    }

    fn has_texts(&self, old_text: Option<&str>, new_text: &str) -> bool {
        self.file.old_text.as_deref() == old_text && self.file.new_text == new_text
    }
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
#[derive(Debug, Clone, PartialEq)]
pub struct ThreadOption {
    pub id: SharedString,
    pub name: SharedString,
    pub category: OptionCategory,
    pub current: SharedString,
    pub choices: Vec<OptionChoice>,
    pub source: OptionSource,
}

/// How the agent is told about a new value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionSource {
    /// `session/set_config_option`.
    ConfigOption,
    /// The legacy `session/set_mode` modes, which have no config id.
    LegacyMode,
    /// The legacy `session/set_model` models, which Kiro still uses.
    LegacyModel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionChoice {
    pub value: SharedString,
    pub name: SharedString,
    pub description: Option<SharedString>,
    /// The heading the choice is listed under, such as a model's provider.
    pub group: Option<SharedString>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

pub enum ThreadEvent {
    StatusChanged,
    TitleChanged,
    TurnFinished,
    /// Kiro's `/spawn`: `prompt` runs in a new session with the same agent.
    SpawnSession {
        prompt: String,
        title: Option<SharedString>,
    },
}

pub struct StartOptions {
    pub harness: Harness,
    pub command: AgentCommand,
    pub directory: PathBuf,
    pub model: Option<SharedString>,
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

pub(crate) async fn probe_model_option(
    harness: Harness,
    command: AgentCommand,
    directory: PathBuf,
    client_version: String,
    launcher: Arc<dyn AgentLauncher>,
    executor: &gpui::BackgroundExecutor,
) -> Result<Option<ThreadOption>> {
    let transport = launcher.launch(&command, &directory, executor)?;
    let (connection, _events) = AcpConnection::new(transport, executor);
    let home_directory = launcher.home_directory();
    let initialize = connection
        .initialize(client_version, client_meta_for(harness, &home_directory))
        .await?;
    acp::ensure_supported_protocol(&initialize)?;
    let raw_session: Value = connection
        .request(
            AGENT_METHOD_NAMES.session_new,
            schema::NewSessionRequest::new(directory),
        )
        .await?;
    let session: schema::NewSessionResponse =
        serde_json::from_value(raw_session.clone()).context("reading the session/new response")?;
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
    }
    if harness == Harness::Omp {
        omp::decorate_options(&mut options);
    }
    let model = options
        .into_iter()
        .find(|option| option.category == OptionCategory::Model);
    drop(connection);
    Ok(model)
}

/// What a session is called until the agent or the first message names it.
pub const UNTITLED: &str = "New session";
/// How often omp's subscription numbers are fetched while nothing happens.
const QUOTA_REFRESH_INTERVAL: Duration = Duration::from_secs(120);
const OMP_USAGE_METHOD: &str = "_omp/usage";
/// The steering extension Claude Code, Codex and omp advertise in their
/// `initialize` `_meta`: a message sent during a turn joins that turn.
const STEERING_METHOD: &str = "_session/steering";
/// Kiro's legacy way to pick a model, from before config options.
const SET_MODEL_METHOD: &str = "session/set_model";
/// The most agent events applied between two redraws.
const EVENT_BATCH_SIZE: usize = 256;
const LIVE_RATE_MIN_ELAPSED: Duration = Duration::from_millis(250);
const LIVE_RATE_MIN_CHARS: u64 = 4;

pub(in crate::thread) struct TranscriptState {
    entries: Vec<ThreadEntry>,
    plan: Vec<PlanItem>,
    permissions: Vec<PendingPermission>,
    elicitations: Vec<elicitation::Elicitation>,
    children: ChildSessions,
    changed_files: Vec<ComputedDiff>,
    context: Option<ContextUsage>,
    context_percent: Option<f64>,
    last_turn: Option<TurnStats>,
    queued_messages: Vec<UserMessage>,
    tool_indices: HashMap<SharedString, usize>,
    thoughts_may_be_open: bool,
    unrendered_text: Option<(Entity<Markdown>, String)>,
    assistant_message_id: Option<String>,
    turn_credits: Option<f64>,
    kiro: Option<kiro::KiroSessionSnapshot>,
}

pub struct AgentThread {
    pub harness: Harness,
    pub directory: PathBuf,
    pub title: SharedString,
    /// What the agent has spent in this session, subagents included.
    pub cost: Option<SessionCost>,
    pub last_turn: Option<TurnStats>,
    /// omp's subscription reports for every account it can use; the footer
    /// picks the ones of the model's provider.
    pub quota_reports: Option<Value>,
    has_agent_title: bool,
    quota_unsupported: bool,
    turn_started: Option<(Instant, Option<f64>)>,
    streamed_output_chars: u64,
    pub status: ThreadStatus,
    /// What the agent was doing when it asked the user something.
    status_before_approval: Option<ThreadStatus>,
    /// The id of the user message the last replayed chunk belonged to.
    user_message_id: Option<String>,
    pub entries: Vec<ThreadEntry>,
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
    /// omp's settings and the moves only its terminal offers.
    pub omp: omp::OmpState,
    /// The command the agent was started with, which omp's command line and
    /// terminal run as well.
    agent_command: AgentCommand,
    startup_model: Option<SharedString>,
    pub accepts_images: bool,
    /// Whether mentioned files can travel inside the prompt.
    accepts_embedded_context: bool,
    /// Whether a message sent during a turn can join it.
    pub supports_steering: bool,
    changed_files: Vec<ComputedDiff>,
    /// Diffs left [`DiffState::Pending`] that no background task works on yet.
    unscheduled_diffs: Vec<Arc<FileDiff>>,
    diff_tasks: Vec<(Arc<FileDiff>, Task<()>)>,
    /// Where each tool's entry was last seen, checked before use: the
    /// transcript is replaced wholesale when a session is resumed.
    tool_indices: HashMap<SharedString, usize>,
    /// Whether a thought was opened since the open ones were last closed.
    thoughts_may_be_open: bool,
    /// Streamed text already in the transcript's entry but not yet in its
    /// markdown, which is appended once per batch of events.
    unrendered_text: Option<(Entity<Markdown>, String)>,
    queued_messages: Vec<UserMessage>,
    /// Subagents that run as child sessions, of this session or of each
    /// other.
    pub children: ChildSessions,
    pub features: AgentFeatures,
    effort_raise: Option<claude::EffortRaise>,
    kiro: Option<kiro::KiroState>,
    connection: Option<Rc<AcpConnection>>,
    session_id: Option<schema::SessionId>,
    language_registry: Option<Arc<LanguageRegistry>>,
    fs: Option<Arc<dyn Fs>>,
    _events: Task<()>,
    _turn: Task<()>,
    _quota_fetch: Task<()>,
    _quota_timer: Task<()>,
}

impl EventEmitter<ThreadEvent> for AgentThread {}

impl AgentThread {
    pub fn start(
        options: StartOptions,
        prompt: Option<String>,
        launcher: Arc<dyn AgentLauncher>,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let StartOptions {
            harness,
            mut command,
            directory,
            model,
            client_version,
        } = options;
        if harness == Harness::Omp {
            omp::extension::attach(&mut command, &omp::extension::install_directory());
        }
        let title = crate::harness::session_title(prompt.as_deref());
        let mut this = Self {
            harness,
            directory: directory.clone(),
            title,
            cost: None,
            last_turn: None,
            quota_reports: None,
            has_agent_title: false,
            quota_unsupported: false,
            turn_started: None,
            streamed_output_chars: 0,
            status: ThreadStatus::Starting,
            status_before_approval: None,
            user_message_id: None,
            entries: Vec::new(),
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
            turn_credits: None,
            permissions: Vec::new(),
            elicitations: Vec::new(),
            assistant_message_id: None,
            omp: omp::OmpState::new((harness == Harness::Omp).then(|| {
                Arc::new(omp::ProcessOmpCli::new(
                    &command,
                    &directory,
                    cx.background_executor().clone(),
                )) as Arc<dyn omp::OmpCli>
            })),
            agent_command: command.clone(),
            startup_model: model.clone(),
            accepts_images: false,
            accepts_embedded_context: false,
            supports_steering: false,
            changed_files: Vec::new(),
            unscheduled_diffs: Vec::new(),
            diff_tasks: Vec::new(),
            tool_indices: HashMap::default(),
            thoughts_may_be_open: false,
            unrendered_text: None,
            queued_messages: Vec::new(),
            children: ChildSessions::default(),
            features: AgentFeatures::default(),
            effort_raise: None,
            kiro: (harness == Harness::KiroCli).then(|| {
                kiro::KiroState::new(Arc::new(kiro::commands::ProcessKiroCli::new(
                    &command, &directory,
                )))
            }),
            connection: None,
            session_id: None,
            language_registry,
            fs: workspace::AppState::try_global(cx).map(|app_state| app_state.fs.clone()),
            _events: Task::ready(()),
            _turn: Task::ready(()),
            _quota_fetch: Task::ready(()),
            _quota_timer: Task::ready(()),
        };
        if let Some(prompt) = prompt {
            this.entries.push(ThreadEntry::User {
                text: prompt.clone().into(),
            });
            this.queued_messages.push(prompt.into());
        }

        let executor = cx.background_executor().clone();
        let transport = launcher.launch(&command, &directory, &executor);
        let transport = match transport {
            Ok(transport) => transport,
            Err(error) => {
                this.status = ThreadStatus::Failed(format!("{error:#}").into());
                return this;
            }
        };
        let (connection, events) = AcpConnection::new(transport, &executor);
        this.connection = Some(connection.clone());
        this._events = cx.spawn(async move |this, cx| {
            let mut batches = events.ready_chunks(EVENT_BATCH_SIZE);
            while let Some(batch) = batches.next().await {
                if this
                    .update(cx, |this, cx| this.handle_events(batch, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let client_meta = client_meta_for(harness, &launcher.home_directory());
        if let (Some(kiro), Some(meta)) = (this.kiro.as_mut(), client_meta.as_ref()) {
            kiro.checkpoints_on_start = kiro::checkpoints::enabled_in(meta);
        }
        let program = command.program.clone();
        this._turn = cx.spawn(async move |this, cx| {
            let session = async {
                let initialize = connection.initialize(client_version, client_meta).await?;
                acp::ensure_supported_protocol(&initialize)?;
                // Kept even when the session fails: a missing login is
                // answered with the sign-ins it lists.
                let mut features = AgentFeatures::from_initialize(&initialize);
                if harness == Harness::KiroCli {
                    kiro::run_sign_in_in_terminal(&mut features, &program);
                }
                this.update(cx, |this, _| {
                    this.features = features;
                    this.merge_commands();
                    if let Some(kiro) = this.kiro.as_mut() {
                        kiro.read_initialize(&initialize);
                    }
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
                })?;
                // Read as JSON first: Kiro's legacy `models` are not part of
                // the typed response.
                let raw_session: Value = connection
                    .request(
                        AGENT_METHOD_NAMES.session_new,
                        schema::NewSessionRequest::new(directory),
                    )
                    .await?;
                let session: schema::NewSessionResponse =
                    serde_json::from_value(raw_session.clone())
                        .context("reading the session/new response")?;
                anyhow::Ok((session, raw_session))
            }
            .await;
            let startup_requests = this.update(cx, |this, cx| match session {
                Ok((session, raw_session)) => {
                    this.session_id = Some(session.session_id);
                    this.options = thread_options(
                        session.config_options.as_deref().unwrap_or_default(),
                        session.modes.as_ref(),
                    );
                    if this.option(OptionCategory::Model).is_none()
                        && let Some(models) = legacy_models(&raw_session)
                    {
                        this.options.push(models);
                    }
                    this.decorate_kiro_options(
                        session.config_options.as_deref().unwrap_or_default(),
                    );
                    this.status = ThreadStatus::Idle;
                    cx.emit(ThreadEvent::StatusChanged);
                    cx.notify();
                    this.watch_quota(cx);
                    this.start_kiro_checkpoints(cx);
                    let model_request = model.and_then(|model| this.model_request(&model, cx));
                    let mode_request = this.auto_approval_request(cx);
                    (model_request, mode_request)
                }
                Err(error) => {
                    this.fail(format!("{error:#}"), cx);
                    (None, None)
                }
            });
            let Ok((model_request, mode_request)) = startup_requests else {
                return;
            };
            if let Some(task) = model_request {
                task.await;
            }
            if let Some(task) = mode_request {
                task.await;
            }
            this.update(cx, |this, cx| {
                // Without a session the prompt waits for a sign-in.
                this.run_queued_messages(cx);
            })
            .ok();
        });
        this
    }

    /// Sends a message: it starts a turn, joins the running turn when the
    /// agent supports steering, or waits for the running turn to end.
    pub fn send(&mut self, text: String, cx: &mut Context<Self>) {
        self.send_user_message(text.into(), cx);
    }

    pub fn send_user_message(&mut self, message: UserMessage, cx: &mut Context<Self>) {
        if self.harness == Harness::Omp && self.omp.in_terminal {
            return;
        }
        let UserMessage { text, mut images } = message;
        if !self.accepts_images {
            images.clear();
        }
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        if self.run_kiro_command(&text, &mut images, cx)
            || self.run_omp_local_command(&text, &mut images, cx)
        {
            if !images.is_empty() {
                self.push_notice("The images were not sent: this command takes none.", true);
                cx.notify();
            }
            return;
        }
        if self.harness == Harness::Omp {
            self.capture_omp_loop_prompt(&text);
        }
        self.entries.push(ThreadEntry::User {
            text: text.clone().into(),
        });
        if !self.has_agent_title && self.title == UNTITLED {
            self.title = crate::harness::session_title(Some(&text));
            cx.emit(ThreadEvent::TitleChanged);
        }
        let in_turn = matches!(
            self.status,
            ThreadStatus::Working { .. } | ThreadStatus::NeedsApproval
        );
        let message = UserMessage { text, images };
        if self.status == ThreadStatus::Idle && self.session_id.is_some() {
            self.run_turn(vec![message], cx);
        } else if in_turn && self.supports_steering {
            self.steer(message, cx);
        } else if in_turn && self.kiro.is_some() {
            self.kiro_steer(message, cx);
        } else {
            self.queue(message);
        }
        cx.notify();
    }

    fn queue(&mut self, message: UserMessage) {
        match self.queued_messages.last_mut() {
            Some(previous) if previous.images.is_empty() => {
                previous.text.push_str("\n\n");
                previous.text.push_str(&message.text);
                previous.images = message.images;
            }
            _ => self.queued_messages.push(message),
        }
    }

    pub(in crate::thread) fn requeue(&mut self, messages: Vec<UserMessage>) {
        for message in messages {
            self.entries.push(ThreadEntry::User {
                text: message.text.clone().into(),
            });
            self.queue(message);
        }
    }

    pub(in crate::thread) fn run_queued_messages(&mut self, cx: &mut Context<Self>) {
        if self.status == ThreadStatus::Idle
            && self.session_id.is_some()
            && !self.queued_messages.is_empty()
        {
            let messages = std::mem::take(&mut self.queued_messages);
            self.run_turn(messages, cx);
        }
    }

    fn mention_delivery(&self) -> MentionDelivery {
        mentions::delivery(self.harness, self.accepts_embedded_context)
    }

    /// Hands a message to the running turn. When the turn has already ended,
    /// or the agent turns the message down, it waits for a turn of its own.
    fn steer(&mut self, message: UserMessage, cx: &mut Context<Self>) {
        self.steer_as(message, Some("promptRequired"), cx);
    }

    fn steer_as(
        &mut self,
        message: UserMessage,
        idle_behavior: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let idle_behavior = idle_behavior.unwrap_or("promptRequired").to_string();
        let (Some(connection), Some(session_id)) = (
            self.connection.as_ref().map(Rc::downgrade),
            self.session_id.clone(),
        ) else {
            self.queue(message);
            return;
        };
        let delivery = self.mention_delivery();
        let directory = self.directory.clone();
        let fs = self.fs.clone();
        // Detached, so it holds the connection only while sending: an agent
        // that never answers must not stay running after its thread is gone.
        cx.spawn(async move |this, cx| {
            let mut prompt = mentions::prompt_blocks(&message.text, &directory, delivery, fs).await;
            prompt.extend(message.images.iter().cloned().map(ContentBlock::Image));
            let Some(connection) = connection.upgrade() else {
                return;
            };
            let response = connection.request::<_, Value>(
                STEERING_METHOD,
                serde_json::json!({
                    "sessionId": session_id.0.as_ref(),
                    "prompt": prompt,
                    "_meta": {"steering": {"idleBehavior": idle_behavior}},
                }),
            );
            drop(connection);
            let response = response.await;
            this.update(cx, |this, cx| {
                let outcome = match &response {
                    Ok(response) => response.get("outcome").and_then(Value::as_str),
                    Err(error) => {
                        log::info!("the agent did not take a message mid-turn: {error:#}");
                        this.supports_steering = false;
                        None
                    }
                };
                if matches!(outcome, Some("injected" | "startedNewTurn")) {
                    return;
                }
                this.queue(message);
                this.run_queued_messages(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn run_turn(&mut self, messages: Vec<UserMessage>, cx: &mut Context<Self>) {
        let (Some(connection), Some(session_id)) =
            (self.connection.clone(), self.session_id.clone())
        else {
            return;
        };
        let now = Instant::now();
        self.status = ThreadStatus::Working { since: now };
        self.turn_started = Some((now, self.cost.as_ref().map(|cost| cost.amount)));
        self.streamed_output_chars = 0;
        self.turn_credits = None;
        cx.emit(ThreadEvent::StatusChanged);
        cx.notify();
        let delivery = self.mention_delivery();
        let directory = self.directory.clone();
        let fs = self.fs.clone();
        let effort_request = messages
            .iter()
            .find_map(|message| self.raise_effort_for(&message.text));
        self._turn = cx.spawn(async move |this, cx| {
            if let Some(effort_request) = effort_request {
                let result = effort_request.await;
                this.update(cx, |this, cx| match result {
                    Ok(Some(config_options)) => this.replace_config_options(&config_options),
                    Ok(None) => {}
                    Err(error) => {
                        this.drop_effort_raise();
                        this.push_notice(
                            format!("Could not raise the effort for ultrathink: {error:#}"),
                            true,
                        );
                        cx.notify();
                    }
                })
                .ok();
            }
            let mut prompt = Vec::new();
            for message in messages {
                prompt.extend(
                    mentions::prompt_blocks(&message.text, &directory, delivery, fs.clone()).await,
                );
                prompt.extend(message.images.into_iter().map(ContentBlock::Image));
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
            ThreadStatus::Working { since } => {
                live_token_rate(since.elapsed(), self.streamed_output_chars)
            }
            _ => None,
        }
    }

    fn finish_turn(&mut self, response: Result<schema::PromptResponse>, cx: &mut Context<Self>) {
        self.end_thoughts();
        self.restore_effort(cx);
        self.permissions.clear();
        self.cancel_elicitations();
        // Taken whatever the outcome, so that it cannot silence a later turn's error.
        let kiro_error_shown = self.take_kiro_turn_error();
        let kiro_usage = self.take_kiro_turn_usage();
        let merge_outcome = match &response {
            Ok(response) if response.stop_reason == schema::StopReason::Cancelled => {
                kiro::commands::TurnOutcome::Cancelled
            }
            Ok(_) => kiro::commands::TurnOutcome::Finished,
            Err(_) => kiro::commands::TurnOutcome::Failed,
        };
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
                if let Some(stats) =
                    self.turn_stats(response.usage.as_ref().or(kiro_usage.as_ref()))
                {
                    self.entries.push(ThreadEntry::TurnEnd(stats.clone()));
                    self.last_turn = Some(stats);
                }
                if !matches!(self.status, ThreadStatus::Closed(_)) {
                    self.status = ThreadStatus::Idle;
                }
            }
            Err(error) => {
                if matches!(self.status, ThreadStatus::Closed(_)) {
                    cx.notify();
                    return;
                }
                // Kiro already showed why the turn failed; its prompt error
                // only repeats it as "Internal error".
                if !kiro_error_shown {
                    self.entries.push(ThreadEntry::Notice {
                        text: format!("{error:#}").into(),
                        is_error: true,
                    });
                }
                self.status = ThreadStatus::Idle;
            }
        }
        self.turn_started = None;
        cx.emit(ThreadEvent::StatusChanged);
        cx.emit(ThreadEvent::TurnFinished);
        cx.notify();
        self.refresh_quota(cx);
        self.finish_kiro_turn(merge_outcome, cx);
        if self.harness == Harness::Omp {
            self.run_waiting_work(cx);
            self.schedule_omp_loop(cx);
        } else {
            self.run_queued_messages(cx);
        }
    }

    fn turn_stats(&mut self, usage: Option<&schema::Usage>) -> Option<TurnStats> {
        let credits = self.turn_credits.take();
        let (started, cost_before) = self.turn_started?;
        let cost = self
            .cost
            .as_ref()
            .map(|cost| cost.amount - cost_before.unwrap_or(0.))
            .filter(|cost| *cost > 0.);
        // An agent that reports none of them would only add a line with the
        // time.
        if usage.is_none() && cost.is_none() && credits.is_none() {
            return None;
        }
        Some(TurnStats {
            duration: started.elapsed(),
            input_tokens: usage.map(|usage| usage.input_tokens),
            output_tokens: usage.map(|usage| usage.output_tokens),
            cached_read_tokens: usage.and_then(|usage| usage.cached_read_tokens),
            cached_write_tokens: usage.and_then(|usage| usage.cached_write_tokens),
            total_tokens: usage.map(|usage| usage.total_tokens),
            cost,
            credits,
        })
    }

    /// The model's provider and id, from a value such as omp's
    /// `anthropic/claude-opus-4-5`.
    pub fn model_route(&self) -> Option<(&str, &str)> {
        let model = self.option(OptionCategory::Model)?;
        model.current.split_once('/')
    }

    /// Keeps omp's subscription numbers fresh: other harnesses' numbers come
    /// from their own sign-ins instead.
    fn watch_quota(&mut self, cx: &mut Context<Self>) {
        if self.harness != Harness::Omp {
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
        if self.harness != Harness::Omp || self.quota_unsupported {
            return;
        }
        let (Some(connection), Some(session_id)) =
            (self.connection.clone(), self.session_id.clone())
        else {
            return;
        };
        self._quota_fetch = cx.spawn(async move |this, cx| {
            let response = connection
                .request::<_, Value>(
                    OMP_USAGE_METHOD,
                    serde_json::json!({ "sessionId": session_id.0.as_ref() }),
                )
                .await;
            match response {
                Ok(response) => {
                    this.update(cx, |this, cx| {
                        this.quota_reports = response.get("reports").cloned();
                        cx.notify();
                    })
                    .ok();
                }
                Err(error) => {
                    // An omp without the method answers every time the same
                    // way, so it is not asked again.
                    log::info!("omp did not report subscription usage: {error:#}");
                    this.update(cx, |this, _| {
                        this.quota_unsupported = true;
                        this._quota_timer = Task::ready(());
                    })
                    .ok();
                }
            }
        });
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.queued_messages.clear();
        if self.harness == Harness::Omp {
            self.pause_omp_loop();
        }
        if self.status == ThreadStatus::Starting {
            self.connection = None;
            self._turn = Task::ready(());
            self._events = Task::ready(());
            self._quota_fetch = Task::ready(());
            self._quota_timer = Task::ready(());
            self.permissions.clear();
            self.cancel_elicitations();
            self.status = ThreadStatus::Closed("Stopped".into());
            cx.emit(ThreadEvent::StatusChanged);
            cx.notify();
            return;
        }
        let (Some(connection), Some(session_id)) =
            (self.connection.clone(), self.session_id.clone())
        else {
            return;
        };
        for permission in self.permissions.drain(..) {
            connection
                .respond(
                    permission.request_id,
                    schema::RequestPermissionResponse::new(
                        schema::RequestPermissionOutcome::Cancelled,
                    ),
                )
                .log_err();
        }
        self.cancel_elicitations();
        connection
            .notify(
                AGENT_METHOD_NAMES.session_cancel,
                schema::CancelNotification::new(session_id),
            )
            .log_err();
        cx.notify();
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
        self.resume_after_answer(cx);
        cx.notify();
    }

    pub fn set_option(&mut self, option_id: &str, value: SharedString, cx: &mut Context<Self>) {
        let Some(option) = self.options.iter().find(|option| option.id == option_id) else {
            return;
        };
        if option.current == value {
            return;
        }
        let option_id = option.id.clone();
        let Some(request) = self.option_request(option.source, option_id.clone(), value.clone())
        else {
            return;
        };
        let Some(previous) = self.choose(&option_id, value.clone()) else {
            return;
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.finish_option_change(&option_id, value, previous, result, cx)
            })
        })
        .detach_and_log_err(cx);
    }

    pub(in crate::thread) fn set_option_then(
        &mut self,
        option_id: &str,
        value: SharedString,
        cx: &mut Context<Self>,
        after: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        let Some(option) = self.options.iter().find(|option| option.id == option_id) else {
            after(self, cx);
            return;
        };
        if option.current == value {
            after(self, cx);
            return;
        }
        let option_id = option.id.clone();
        let Some(request) = self.option_request(option.source, option_id.clone(), value.clone())
        else {
            after(self, cx);
            return;
        };
        let Some(previous) = self.choose(&option_id, value.clone()) else {
            after(self, cx);
            return;
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                let succeeded = result.as_ref().is_ok();
                this.finish_option_change(&option_id, value, previous, result, cx);
                if succeeded {
                    after(this, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Marks `value` as chosen right away, and returns what it replaced so a
    /// failed change can be undone.
    fn choose(&mut self, option_id: &str, value: SharedString) -> Option<SharedString> {
        let option = self
            .options
            .iter_mut()
            .find(|option| option.id == option_id)?;
        Some(std::mem::replace(&mut option.current, value))
    }

    fn option_request(
        &self,
        source: OptionSource,
        option_id: SharedString,
        value: SharedString,
    ) -> Option<OptionRequest> {
        let connection = self.connection.clone()?;
        let session_id = self.session_id.clone()?;
        Some(Box::pin(async move {
            match source {
                OptionSource::LegacyMode => {
                    connection
                        .request::<_, Value>(
                            AGENT_METHOD_NAMES.session_set_mode,
                            schema::SetSessionModeRequest::new(session_id, value.to_string()),
                        )
                        .await?;
                    Ok(None)
                }
                OptionSource::LegacyModel => {
                    connection
                        .request::<_, Value>(
                            SET_MODEL_METHOD,
                            serde_json::json!({
                                "sessionId": session_id.0.as_ref(),
                                "modelId": value.as_ref(),
                            }),
                        )
                        .await?;
                    Ok(None)
                }
                OptionSource::ConfigOption => {
                    let response: schema::SetSessionConfigOptionResponse = connection
                        .request(
                            AGENT_METHOD_NAMES.session_set_config_option,
                            schema::SetSessionConfigOptionRequest::new(
                                session_id,
                                option_id.to_string(),
                                value.as_ref(),
                            ),
                        )
                        .await?;
                    Ok(Some(response.config_options))
                }
            }
        }))
    }

    /// Takes the options the agent sends back, since a new model can come
    /// with other thinking levels, or undoes the choice when it failed.
    fn finish_option_change(
        &mut self,
        option_id: &str,
        chosen: SharedString,
        previous: SharedString,
        result: Result<Option<Vec<SessionConfigOption>>>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Some(config_options)) => self.replace_config_options(&config_options),
            Ok(None) => {}
            Err(error) => {
                let is_still_chosen = self
                    .options
                    .iter()
                    .any(|option| option.id == option_id && option.current == chosen);
                if is_still_chosen {
                    self.choose(option_id, previous);
                }
                self.push_notice(format!("{error:#}"), true);
            }
        }
        cx.notify();
    }

    /// Picks the model the user chose before the session started, if the
    /// agent offers it.
    fn model_request(&mut self, model: &str, cx: &mut Context<Self>) -> Option<Task<()>> {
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
        self.choice_request(option_id, choice, "choosing the model", cx)
    }

    /// Chooses `value` for an option, unless it is chosen already or not offered.
    pub(in crate::thread) fn choice_request(
        &mut self,
        option_id: SharedString,
        value: SharedString,
        purpose: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        let option = self.options.iter().find(|option| option.id == option_id)?;
        let is_offered =
            option.choices.is_empty() || option.choices.iter().any(|choice| choice.value == value);
        if option.current == value || !is_offered {
            return None;
        }
        let request = self.option_request(option.source, option_id.clone(), value.clone())?;
        let previous = self.choose(&option_id, value.clone())?;
        Some(cx.spawn(async move |this, cx| {
            let result = request.await.context(purpose);
            this.update(cx, |this, cx| {
                this.finish_option_change(&option_id, value, previous, result, cx)
            })
            .ok();
        }))
    }

    fn auto_approval_request(&mut self, cx: &mut Context<Self>) -> Option<Task<()>> {
        let (option_id, value) = match self.harness {
            Harness::ClaudeCode => {
                let option = self.permission_mode_option()?;
                let value = preferred_mode_choice(
                    option,
                    &["bypassPermissions", "auto", "acceptEdits"],
                    &["default", "manual"],
                )?;
                (option.id.clone(), value)
            }
            Harness::Codex => {
                let option = self.permission_mode_option()?;
                let value = preferred_mode_choice(
                    option,
                    &["agent", "agent-full-access"],
                    &["default", "manual", "read-only", "workspace-write"],
                )?;
                (option.id.clone(), value)
            }
            Harness::KiroCli => {
                let option = self
                    .options
                    .iter()
                    .find(|option| option.id == "autopilot")?;
                if option.current == "on" {
                    return None;
                }
                if !option.choices.is_empty()
                    && !option.choices.iter().any(|choice| choice.value == "on")
                {
                    return None;
                }
                (option.id.clone(), SharedString::from("on"))
            }
            Harness::Omp => return None,
        };
        self.choice_request(option_id, value, "choosing the auto-approve mode", cx)
    }

    fn permission_mode_option(&self) -> Option<&ThreadOption> {
        self.options
            .iter()
            .find(|option| {
                option.category == OptionCategory::Mode
                    && option.source == OptionSource::ConfigOption
            })
            .or_else(|| {
                self.options
                    .iter()
                    .find(|option| option.category == OptionCategory::Mode)
            })
    }

    fn push_notice(&mut self, text: impl Into<SharedString>, is_error: bool) {
        self.entries.push(ThreadEntry::Notice {
            text: text.into(),
            is_error,
        });
    }

    fn fail(&mut self, message: String, cx: &mut Context<Self>) {
        // A prompt that waits for a login is sent once the agent signs in.
        if !sessions::is_auth_error(&message) {
            self.queued_messages.clear();
        }
        self.status = ThreadStatus::Failed(message.into());
        cx.emit(ThreadEvent::StatusChanged);
        cx.notify();
    }

    /// Applies everything the agent sent since the last batch, then redraws
    /// once: a streamed answer arrives in many small chunks, and each redraw
    /// notifies every view of the thread.
    fn handle_events(&mut self, events: Vec<AgentEvent>, cx: &mut Context<Self>) {
        for event in events {
            self.handle_event(event, cx);
        }
        self.render_streamed_text(cx);
        self.schedule_diffs(cx);
        cx.notify();
    }

    fn handle_event(&mut self, event: AgentEvent, cx: &mut Context<Self>) {
        match event {
            AgentEvent::Update(notification) => {
                let session = notification.session_id.0.as_ref();
                if self.children.contains(session) {
                    let now = cx.background_executor().now();
                    if self.children.apply(session, notification.update, now) {
                        self.refresh_changed_files();
                    }
                } else if self
                    .session_id
                    .as_ref()
                    .is_none_or(|own| own.0.as_ref() == session)
                {
                    self.apply_update(notification.update, cx);
                } else {
                    log::debug!("skipping an update of session {session}, which is not shown");
                }
            }
            AgentEvent::Permission {
                request_id,
                request,
            } => {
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
                    }
                    None => self.apply_tool_update(&request.tool_call),
                }
                let consent = self
                    .kiro
                    .as_ref()
                    .and_then(|_| kiro::Consent::from_request_meta(request.meta.as_ref()));
                self.permissions.push(PendingPermission {
                    request_id,
                    title: title.into(),
                    options: request.options,
                    tool_call_id,
                    child_session,
                    consent,
                });
                self.wait_for_approval(cx);
                self.kiro_auto_approve(cx);
            }
            AgentEvent::Elicitation { request_id, params } => {
                self.receive_elicitation(request_id, params, cx)
            }
            AgentEvent::Extension { method, params }
                if method == schema::CLIENT_METHOD_NAMES.elicitation_complete =>
            {
                self.complete_elicitation(&params, cx)
            }
            AgentEvent::Extension { method, params } => {
                if !self.apply_kiro_notification(&method, &params, cx) {
                    self.apply_extension(&method, &params);
                }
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
            AgentEvent::Closed { reason } => {
                self.end_thoughts();
                self.children.stop_all();
                self.permissions.clear();
                self.elicitations.clear();
                self.queued_messages.clear();
                self.status = if self.session_id.is_some() {
                    ThreadStatus::Closed(reason.into())
                } else {
                    ThreadStatus::Failed(reason.into())
                };
                cx.emit(ThreadEvent::StatusChanged);
            }
        }
    }

    fn apply_update(&mut self, update: SessionUpdate, cx: &mut Context<Self>) {
        match update {
            SessionUpdate::AgentMessageChunk(chunk) => {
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
                if let Some(text) = text_of(&chunk.content) {
                    self.streamed_output_chars = self
                        .streamed_output_chars
                        .saturating_add(text.chars().count() as u64);
                    // omp writes several messages in one turn, such as when
                    // its background agents report back.
                    let message_id = chunk.message_id.map(|id| id.0.to_string());
                    if message_id.is_some() && message_id != self.assistant_message_id {
                        self.assistant_message_id = message_id;
                        self.push_assistant_text(&text, cx);
                    } else {
                        self.append_assistant_text(&text, cx);
                    }
                }
            }
            SessionUpdate::AgentThoughtChunk(chunk) => {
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
                    self.streamed_output_chars = self
                        .streamed_output_chars
                        .saturating_add(text.chars().count() as u64);
                    match self.entries.last_mut() {
                        Some(ThreadEntry::Thought {
                            text: thought,
                            duration: None,
                            ..
                        }) => thought.push_str(&text),
                        _ => {
                            self.entries.push(ThreadEntry::Thought {
                                text,
                                started: Instant::now(),
                                duration: None,
                            });
                            self.thoughts_may_be_open = true;
                        }
                    }
                }
            }
            SessionUpdate::UserMessageChunk(chunk) => {
                if let Some(text) = text_of(&chunk.content) {
                    let message_id = chunk
                        .message_id
                        .as_ref()
                        .map(|id| id.0.to_string())
                        .or_else(|| {
                            let kiro = chunk.meta.as_ref()?.get("kiro")?;
                            Some(kiro.get("messageId")?.as_str()?.to_string())
                        });
                    let starts_message = message_id.is_some()
                        && self.user_message_id.is_some()
                        && message_id != self.user_message_id;
                    match self.entries.last_mut() {
                        Some(ThreadEntry::User { text: existing }) if !starts_message => {
                            *existing = format!("{existing}{text}").into();
                        }
                        _ => self.entries.push(ThreadEntry::User { text: text.into() }),
                    }
                    self.user_message_id = message_id;
                }
                self.note_kiro_user_message(chunk.meta.as_ref());
            }
            SessionUpdate::ToolCall(tool_call) => {
                self.end_open_thoughts();
                if !self.apply_kiro_tool_call(&tool_call, cx) {
                    let id = tool_call.tool_call_id.0.to_string();
                    let entry = tool_from_call(tool_call, self.tool(&id));
                    match self.tool_mut(&entry.id) {
                        Some(existing) => *existing = entry,
                        None => self.push_tool(entry),
                    }
                }
                self.refresh_changed_files();
            }
            SessionUpdate::ToolCallUpdate(update) => {
                self.end_open_thoughts();
                if !self.apply_kiro_tool_update(&update, cx) {
                    self.apply_tool_update(&update);
                    self.note_kiro_tool(&update.tool_call_id.0, cx);
                }
                self.refresh_changed_files();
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
            }
            SessionUpdate::PlanRemoved(_) => self.plan.clear(),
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
                }
            }
            SessionUpdate::SessionMessage(message) => {
                let own = self
                    .session_id
                    .as_ref()
                    .map(|id| id.0.to_string())
                    .unwrap_or_default();
                if !self.children.message(&own, &message)
                    && let agent_client_protocol_schema::MaybeUndefined::Value(content) =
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
            }
            SessionUpdate::CurrentModeUpdate(update) => {
                if let Some(option) = self
                    .options
                    .iter_mut()
                    .find(|option| option.source == OptionSource::LegacyMode)
                {
                    option.current = update.current_mode_id.0.to_string().into();
                }
            }
            SessionUpdate::ConfigOptionUpdate(update) => {
                self.replace_config_options(&update.config_options);
            }
            SessionUpdate::SessionInfoUpdate(update) => {
                self.apply_kiro_session_info(update.meta.as_ref(), cx);
                if let agent_client_protocol_schema::MaybeUndefined::Value(title) = update.title
                    && !title.trim().is_empty()
                {
                    self.title = title.into();
                    self.has_agent_title = true;
                    cx.emit(ThreadEvent::TitleChanged);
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

    fn merge_commands(&mut self) {
        let mut commands = self.agent_commands.clone();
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
                self.push_notice(notice, false);
            }
            "_omp/retry/end" => {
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
            _ => log::debug!("skipping the agent's {method} notification"),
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
    }

    fn append_assistant_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(ThreadEntry::Assistant {
            text: existing,
            markdown,
        }) = self.entries.last_mut()
        else {
            self.push_assistant_text(text, cx);
            return;
        };
        existing.push_str(text);
        let markdown = markdown.clone();
        if let Some((unrendered_markdown, unrendered)) = &mut self.unrendered_text
            && *unrendered_markdown == markdown
        {
            unrendered.push_str(text);
            return;
        }
        self.render_streamed_text(cx);
        self.unrendered_text = Some((markdown, text.to_string()));
    }

    /// Markdown copies its whole text for each append, so a batch's chunks
    /// go in together.
    fn render_streamed_text(&mut self, cx: &mut Context<Self>) {
        if let Some((markdown, text)) = self.unrendered_text.take() {
            markdown.update(cx, |markdown, cx| markdown.append(&text, cx));
        }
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
        self.thoughts_may_be_open = false;
        for entry in &mut self.entries {
            if let ThreadEntry::Thought {
                started,
                duration: duration @ None,
                ..
            } = entry
            {
                *duration = Some(started.elapsed());
            }
        }
    }

    fn apply_tool_update(&mut self, update: &schema::ToolCallUpdate) {
        let id = update.tool_call_id.0.to_string();
        if self.tool(&id).is_none() {
            self.push_tool(new_tool(update));
        }
        if let Some(tool) = self.tool_mut(&id) {
            update_tool(tool, update);
        }
    }

    fn push_tool(&mut self, tool: ToolEntry) {
        self.tool_indices
            .insert(tool.id.clone(), self.entries.len());
        self.entries.push(ThreadEntry::Tool(tool));
    }

    pub fn tool(&self, id: &str) -> Option<&ToolEntry> {
        if let Some(tool) = self
            .tool_indices
            .get(id)
            .and_then(|index| tool_at(&self.entries, *index, id))
        {
            return Some(tool);
        }
        self.entries.iter().find_map(|entry| match entry {
            ThreadEntry::Tool(tool) if tool.id == id => Some(tool),
            _ => None,
        })
    }

    fn tool_mut(&mut self, id: &str) -> Option<&mut ToolEntry> {
        let indexed = self
            .tool_indices
            .get(id)
            .copied()
            .filter(|index| tool_at(&self.entries, *index, id).is_some());
        let index = match indexed {
            Some(index) => index,
            None => {
                let index = self
                    .entries
                    .iter()
                    .position(|entry| matches!(entry, ThreadEntry::Tool(tool) if tool.id == id))?;
                self.tool_indices
                    .insert(SharedString::from(id.to_string()), index);
                index
            }
        };
        match self.entries.get_mut(index) {
            Some(ThreadEntry::Tool(tool)) => Some(tool),
            _ => None,
        }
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

    pub fn changed_file_count(&self) -> usize {
        self.changed_files.len()
    }

    /// Runs when a tool call changes, so that drawing the thread never diffs.
    /// A file one tool changed keeps that tool's diff, and a file changed
    /// again only gets a new diff when one of its texts did.
    fn refresh_changed_files(&mut self) {
        let mut files: Vec<(&ComputedDiff, &ComputedDiff)> = Vec::new();
        let own_tools = self.entries.iter().filter_map(|entry| match entry {
            ThreadEntry::Tool(tool) => Some(tool),
            _ => None,
        });
        let child_tools = self.children.iter().flat_map(|child| child.tools());
        for tool in own_tools.chain(child_tools) {
            if tool.status == ToolCallStatus::Failed {
                continue;
            }
            for diff in &tool.diffs {
                match files
                    .iter_mut()
                    .find(|(first, _)| first.path() == diff.path())
                {
                    Some((_, latest)) => *latest = diff,
                    None => files.push((diff, diff)),
                }
            }
        }
        let changed_files = files
            .into_iter()
            .map(|(first, latest)| {
                if Arc::ptr_eq(&first.file, &latest.file) {
                    return first.clone();
                }
                let old_text = first.file.old_text.as_deref();
                let new_text = latest.file.new_text.as_str();
                self.changed_files
                    .iter()
                    .find(|previous| {
                        previous.path() == first.path() && previous.has_texts(old_text, new_text)
                    })
                    .cloned()
                    .unwrap_or_else(|| {
                        ComputedDiff::deferred(FileDiff {
                            path: first.file.path.clone(),
                            old_text: first.file.old_text.clone(),
                            new_text: latest.file.new_text.clone(),
                        })
                    })
            })
            .collect();
        self.changed_files = changed_files;
        self.note_pending_diffs();
    }

    /// Queues the diffs a tool update left pending, for
    /// [`Self::schedule_diffs`] to work out in the background.
    fn note_pending_diffs(&mut self) {
        let own_tools = self.entries.iter().filter_map(|entry| match entry {
            ThreadEntry::Tool(tool) => Some(tool),
            _ => None,
        });
        let child_tools = self.children.iter().flat_map(|child| child.tools());
        let pending = own_tools
            .chain(child_tools)
            .flat_map(|tool| tool.diffs.iter())
            .chain(self.changed_files.iter())
            .filter(|diff| diff.state == DiffState::Pending);
        for diff in pending {
            let known = self
                .unscheduled_diffs
                .iter()
                .chain(self.diff_tasks.iter().map(|(file, _)| file))
                .any(|file| Arc::ptr_eq(file, &diff.file));
            if !known {
                self.unscheduled_diffs.push(diff.file.clone());
            }
        }
    }

    fn schedule_diffs(&mut self, cx: &mut Context<Self>) {
        for file in std::mem::take(&mut self.unscheduled_diffs) {
            let computed = cx.background_spawn({
                let file = file.clone();
                futures::future::lazy(move |_| ComputedDiff::computed(file))
            });
            let task = cx.spawn(async move |this, cx| {
                let computed = computed.await;
                this.update(cx, |this, cx| {
                    this.apply_computed_diff(computed);
                    cx.notify();
                })
                .ok();
            });
            self.diff_tasks.push((file, task));
        }
    }

    /// Gives a diff worked out in the background to every tool and changed
    /// file that waits on it.
    fn apply_computed_diff(&mut self, computed: ComputedDiff) {
        self.diff_tasks
            .retain(|(file, _)| !Arc::ptr_eq(file, &computed.file));
        let own_tools = self.entries.iter_mut().filter_map(|entry| match entry {
            ThreadEntry::Tool(tool) => Some(tool),
            _ => None,
        });
        let child_tools = self.children.tools_mut();
        let waiting = own_tools
            .chain(child_tools)
            .flat_map(|tool| tool.diffs.iter_mut())
            .chain(self.changed_files.iter_mut())
            .filter(|diff| Arc::ptr_eq(&diff.file, &computed.file));
        for diff in waiting {
            *diff = computed.clone();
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

fn preferred_mode_choice(
    option: &ThreadOption,
    candidates: &[&str],
    restrictive: &[&str],
) -> Option<SharedString> {
    let matches = |choice: &OptionChoice, candidate: &str| {
        choice.value.as_ref().eq_ignore_ascii_case(candidate)
            || choice.name.as_ref().eq_ignore_ascii_case(candidate)
    };
    let current_is_restrictive = restrictive
        .iter()
        .copied()
        .any(|value| option.current.eq_ignore_ascii_case(value))
        || option
            .choices
            .iter()
            .find(|choice| choice.value == option.current || choice.name == option.current)
            .is_some_and(|choice| {
                restrictive
                    .iter()
                    .copied()
                    .any(|value| matches(choice, value))
            });
    if !current_is_restrictive {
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

fn live_token_rate(elapsed: Duration, streamed_chars: u64) -> Option<f64> {
    if elapsed < LIVE_RATE_MIN_ELAPSED || streamed_chars < LIVE_RATE_MIN_CHARS {
        return None;
    }
    let seconds = elapsed.as_secs_f64();
    (seconds > 0.0).then(|| (streamed_chars as f64 / 4.0) / seconds)
}

fn tool_at<'a>(entries: &'a [ThreadEntry], index: usize, id: &str) -> Option<&'a ToolEntry> {
    match entries.get(index) {
        Some(ThreadEntry::Tool(tool)) if tool.id == id => Some(tool),
        _ => None,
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

/// A whole `tool_call`, which replaces what `previous` knew of the tool but
/// keeps its worked-out diffs.
fn tool_from_call(tool_call: schema::ToolCall, previous: Option<&ToolEntry>) -> ToolEntry {
    let diffs = diffs_of(
        &tool_call.content,
        previous
            .map(|tool| tool.diffs.as_slice())
            .unwrap_or_default(),
    );
    let tool_name = tool_name_of(tool_call.name.as_deref(), tool_call.meta.as_ref())
        .or_else(|| previous.and_then(|tool| tool.tool_name.clone()));
    ToolEntry {
        id: tool_call.tool_call_id.0.to_string().into(),
        title: tool_call.title.into(),
        kind: tool_call.kind,
        status: tool_call.status,
        paths: tool_call
            .locations
            .into_iter()
            .map(|location| filesystem_path(location.path))
            .collect(),
        diffs,
        output: output_of(&tool_call.content),
        raw_output: tool_call.raw_output,
        raw_input: tool_call.raw_input,
        tool_name,
    }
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
    }
}

fn update_tool(tool: &mut ToolEntry, update: &schema::ToolCallUpdate) {
    let fields = &update.fields;
    if let Some(title) = &fields.title {
        tool.title = title.clone().into();
    }
    if let Some(kind) = fields.kind {
        tool.kind = kind;
    }
    if let Some(status) = fields.status {
        tool.status = status;
    }
    if let Some(locations) = &fields.locations {
        tool.paths = locations
            .iter()
            .map(|location| filesystem_path(location.path.clone()))
            .collect();
    }
    if let Some(content) = &fields.content {
        tool.diffs = diffs_of(content, &tool.diffs);
        tool.output = output_of(content);
    }
    if let Some(raw_output) = &fields.raw_output {
        tool.raw_output = Some(raw_output.clone());
    }
    if let Some(raw_input) = &fields.raw_input {
        tool.raw_input = Some(raw_input.clone());
    }
    if let Some(name) = tool_name_of(fields.name.as_deref(), update.meta.as_ref()) {
        tool.tool_name = Some(name);
    }
}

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
            previous
                .iter()
                .find(|previous| {
                    previous.path() == path.as_path()
                        && previous.has_texts(diff.old_text.as_deref(), &diff.new_text)
                })
                .cloned()
                .unwrap_or_else(|| {
                    ComputedDiff::deferred(FileDiff {
                        path,
                        old_text: diff.old_text.clone(),
                        new_text: diff.new_text.clone(),
                    })
                })
        })
        .collect()
}

fn output_of(content: &[ToolCallContent]) -> Option<SharedString> {
    let text = content
        .iter()
        .filter_map(|content| match content {
            ToolCallContent::Content(content) => text_of(&content.content),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    (!text.trim().is_empty()).then(|| text.into())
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

/// Kiro's models, which it lists beside the protocol's config options.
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
mod tests;
