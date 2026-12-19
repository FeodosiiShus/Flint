use std::{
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

pub mod keywords;
pub mod mentions;

use mentions::MentionDelivery;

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
    let mut subagents: Vec<Subagent> = details
        .get("progress")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|progress| Subagent {
            id: identity(progress),
            agent: text(progress, "agent").unwrap_or_else(|| "agent".into()),
            task: text(progress, "description")
                .or_else(|| text(progress, "task"))
                .unwrap_or_default(),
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
                .filter_map(|tool| text(tool, "intent").or_else(|| text(tool, "tool")))
                .collect(),
            tool_count: number(progress, "toolCount").unwrap_or_default(),
            tokens: number(progress, "tokens").unwrap_or_default(),
            context: context(progress),
            cost: progress.get("cost").and_then(Value::as_f64),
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
                    task: text(result, "description")
                        .or_else(|| text(result, "task"))
                        .unwrap_or_default(),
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
        if let Some(cost) = result.pointer("/usage/cost/total").and_then(Value::as_f64) {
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

/// A file diff with its lines worked out once, when the agent sends the
/// texts. The transcript redraws on every streamed chunk, and diffing there
/// would redo the same work for every tool on every frame.
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedDiff {
    pub file: Arc<FileDiff>,
    pub lines: Arc<[DiffLine]>,
    pub added: usize,
    pub removed: usize,
}

impl ComputedDiff {
    pub fn new(file: FileDiff) -> Self {
        let lines: Arc<[DiffLine]> = file.lines().into();
        let (added, removed) = count_lines(&lines);
        Self {
            file: Arc::new(file),
            lines,
            added,
            removed,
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
}

pub struct StartOptions {
    pub harness: Harness,
    pub command: AgentCommand,
    pub directory: PathBuf,
    pub model: Option<SharedString>,
    pub client_version: String,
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
    pub status: ThreadStatus,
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
    pub accepts_images: bool,
    /// Whether mentioned files can travel inside the prompt.
    accepts_embedded_context: bool,
    /// Whether a message sent during a turn can join it.
    pub supports_steering: bool,
    changed_files: Vec<ComputedDiff>,
    queued_prompt: Option<String>,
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
            command,
            directory,
            model,
            client_version,
        } = options;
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
            status: ThreadStatus::Starting,
            entries: Vec::new(),
            plan: Vec::new(),
            options: Vec::new(),
            commands: Vec::new(),
            agent_commands: Vec::new(),
            extension_commands: Vec::new(),
            context: None,
            context_percent: None,
            credits: None,
            turn_credits: None,
            permissions: Vec::new(),
            accepts_images: false,
            accepts_embedded_context: false,
            supports_steering: false,
            changed_files: Vec::new(),
            queued_prompt: None,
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
            this.queued_prompt = Some(prompt);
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
            let mut events = events;
            while let Some(event) = events.next().await {
                if this
                    .update(cx, |this, cx| this.handle_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        this._turn = cx.spawn(async move |this, cx| {
            let session = async {
                let initialize = connection.initialize(client_version).await?;
                acp::ensure_supported_protocol(&initialize)?;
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
                anyhow::Ok((initialize, session, raw_session))
            }
            .await;
            let model_request = this.update(cx, |this, cx| match session {
                Ok((initialize, session, raw_session)) => {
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
                    this.status = ThreadStatus::Idle;
                    cx.emit(ThreadEvent::StatusChanged);
                    cx.notify();
                    this.watch_quota(cx);
                    model.and_then(|model| this.model_request(&model, cx))
                }
                Err(error) => {
                    this.fail(format!("{error:#}"), cx);
                    None
                }
            });
            let Ok(model_request) = model_request else {
                return;
            };
            if let Some(task) = model_request {
                task.await;
            }
            this.update(cx, |this, cx| {
                if let Some(prompt) = this.queued_prompt.take() {
                    this.run_turn(prompt, cx);
                }
            })
            .ok();
        });
        this
    }

    /// Sends a message: it starts a turn, joins the running turn when the
    /// agent supports steering, or waits for the running turn to end.
    pub fn send(&mut self, text: String, cx: &mut Context<Self>) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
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
        if self.status == ThreadStatus::Idle && self.session_id.is_some() {
            self.run_turn(text, cx);
        } else if in_turn && self.supports_steering {
            self.steer(text, cx);
        } else {
            self.queue(text);
        }
        cx.notify();
    }

    fn queue(&mut self, text: String) {
        self.queued_prompt = Some(match self.queued_prompt.take() {
            Some(queued) => format!("{queued}\n\n{text}"),
            None => text,
        });
    }

    fn mention_delivery(&self) -> MentionDelivery {
        mentions::delivery(self.harness, self.accepts_embedded_context)
    }

    /// Hands a message to the running turn. When the turn has already ended,
    /// or the agent turns the message down, it waits for a turn of its own.
    fn steer(&mut self, text: String, cx: &mut Context<Self>) {
        let (Some(connection), Some(session_id)) =
            (self.connection.clone(), self.session_id.clone())
        else {
            self.queue(text);
            return;
        };
        let delivery = self.mention_delivery();
        let directory = self.directory.clone();
        let fs = self.fs.clone();
        cx.spawn(async move |this, cx| {
            let prompt = mentions::prompt_blocks(&text, &directory, delivery, fs).await;
            let response = connection
                .request::<_, Value>(
                    STEERING_METHOD,
                    serde_json::json!({
                        "sessionId": session_id.0.as_ref(),
                        "prompt": prompt,
                        "_meta": {"steering": {"idleBehavior": "promptRequired"}},
                    }),
                )
                .await;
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
                this.queue(text);
                if this.status == ThreadStatus::Idle
                    && let Some(prompt) = this.queued_prompt.take()
                {
                    this.run_turn(prompt, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn run_turn(&mut self, text: String, cx: &mut Context<Self>) {
        let (Some(connection), Some(session_id)) =
            (self.connection.clone(), self.session_id.clone())
        else {
            return;
        };
        let now = Instant::now();
        self.status = ThreadStatus::Working { since: now };
        self.turn_started = Some((now, self.cost.as_ref().map(|cost| cost.amount)));
        self.turn_credits = None;
        cx.emit(ThreadEvent::StatusChanged);
        cx.notify();
        let delivery = self.mention_delivery();
        let directory = self.directory.clone();
        let fs = self.fs.clone();
        self._turn = cx.spawn(async move |this, cx| {
            let prompt = mentions::prompt_blocks(&text, &directory, delivery, fs).await;
            let request = schema::PromptRequest::new(session_id, prompt);
            let response: Result<schema::PromptResponse> = connection
                .request(AGENT_METHOD_NAMES.session_prompt, request)
                .await;
            this.update(cx, |this, cx| this.finish_turn(response, cx))
                .ok();
        });
    }

    fn finish_turn(&mut self, response: Result<schema::PromptResponse>, cx: &mut Context<Self>) {
        self.end_thoughts();
        self.permissions.clear();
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
                if let Some(stats) = self.turn_stats(response.usage.as_ref()) {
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
                self.entries.push(ThreadEntry::Notice {
                    text: format!("{error:#}").into(),
                    is_error: true,
                });
                self.status = ThreadStatus::Idle;
            }
        }
        self.turn_started = None;
        cx.emit(ThreadEvent::StatusChanged);
        cx.emit(ThreadEvent::TurnFinished);
        cx.notify();
        self.refresh_quota(cx);
        if self.status == ThreadStatus::Idle
            && let Some(prompt) = self.queued_prompt.take()
        {
            self.run_turn(prompt, cx);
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
        self.queued_prompt = None;
        let (Some(connection), Some(session_id)) = (&self.connection, &self.session_id) else {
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
        connection
            .notify(
                AGENT_METHOD_NAMES.session_cancel,
                schema::CancelNotification::new(session_id.clone()),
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
                schema::SelectedPermissionOutcome::new(option_id),
            ),
            None => schema::RequestPermissionOutcome::Cancelled,
        };
        if let Some(connection) = &self.connection {
            connection
                .respond(
                    permission.request_id,
                    schema::RequestPermissionResponse::new(outcome),
                )
                .log_err();
        }
        if self.permissions.is_empty() && self.status == ThreadStatus::NeedsApproval {
            self.status = ThreadStatus::Working {
                since: Instant::now(),
            };
            cx.emit(ThreadEvent::StatusChanged);
        }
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
        let Some(previous) = self.choose(&option_id, value) else {
            return;
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.finish_option_change(&option_id, previous, result, cx)
            })
        })
        .detach_and_log_err(cx);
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
    ) -> Option<LocalBoxFuture<'static, Result<Option<Vec<SessionConfigOption>>>>> {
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
        previous: SharedString,
        result: Result<Option<Vec<SessionConfigOption>>>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Some(config_options)) => self.replace_config_options(&config_options),
            Ok(None) => {}
            Err(error) => {
                self.choose(option_id, previous);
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
        if option.current == choice {
            return None;
        }
        let option_id = option.id.clone();
        let request = self.option_request(option.source, option_id.clone(), choice.clone())?;
        let previous = self.choose(&option_id, choice)?;
        Some(cx.spawn(async move |this, cx| {
            let result = request.await.context("choosing the model");
            this.update(cx, |this, cx| {
                this.finish_option_change(&option_id, previous, result, cx)
            })
            .ok();
        }))
    }

    fn push_notice(&mut self, text: impl Into<SharedString>, is_error: bool) {
        self.entries.push(ThreadEntry::Notice {
            text: text.into(),
            is_error,
        });
    }

    fn fail(&mut self, message: String, cx: &mut Context<Self>) {
        self.status = ThreadStatus::Failed(message.into());
        self.queued_prompt = None;
        cx.emit(ThreadEvent::StatusChanged);
        cx.notify();
    }

    fn handle_event(&mut self, event: AgentEvent, cx: &mut Context<Self>) {
        match event {
            AgentEvent::Update(notification) => self.apply_update(notification.update, cx),
            AgentEvent::Permission {
                request_id,
                request,
            } => {
                let title = request
                    .tool_call
                    .fields
                    .title
                    .clone()
                    .or_else(|| {
                        self.tool(&request.tool_call.tool_call_id.0)
                            .map(|tool| tool.title.to_string())
                    })
                    .unwrap_or_else(|| "The agent asks to continue".to_string());
                self.apply_tool_update(&request.tool_call);
                self.permissions.push(PendingPermission {
                    request_id,
                    title: title.into(),
                    options: request.options,
                });
                self.status = ThreadStatus::NeedsApproval;
                cx.emit(ThreadEvent::StatusChanged);
            }
            AgentEvent::Extension { method, params } => self.apply_extension(&method, &params),
            AgentEvent::Closed { reason } => {
                self.end_thoughts();
                self.permissions.clear();
                self.queued_prompt = None;
                self.status = if self.session_id.is_some() {
                    ThreadStatus::Closed(reason.into())
                } else {
                    ThreadStatus::Failed(reason.into())
                };
                cx.emit(ThreadEvent::StatusChanged);
            }
        }
        cx.notify();
    }

    fn apply_update(&mut self, update: SessionUpdate, cx: &mut Context<Self>) {
        match update {
            SessionUpdate::AgentMessageChunk(chunk) => {
                self.end_thoughts();
                if let Some(text) = text_of(&chunk.content) {
                    self.append_assistant_text(&text, cx);
                }
            }
            SessionUpdate::AgentThoughtChunk(chunk) => {
                if let Some(text) = text_of(&chunk.content) {
                    match self.entries.last_mut() {
                        Some(ThreadEntry::Thought {
                            text: thought,
                            duration: None,
                            ..
                        }) => thought.push_str(&text),
                        _ => self.entries.push(ThreadEntry::Thought {
                            text,
                            started: Instant::now(),
                            duration: None,
                        }),
                    }
                }
            }
            SessionUpdate::UserMessageChunk(chunk) => {
                if let Some(text) = text_of(&chunk.content) {
                    match self.entries.last_mut() {
                        Some(ThreadEntry::User { text: existing }) => {
                            *existing = format!("{existing}{text}").into();
                        }
                        _ => self.entries.push(ThreadEntry::User { text: text.into() }),
                    }
                }
            }
            SessionUpdate::ToolCall(tool_call) => {
                self.end_thoughts();
                let id: SharedString = tool_call.tool_call_id.0.to_string().into();
                let diffs = diffs_of(
                    &tool_call.content,
                    self.tool(&id)
                        .map(|tool| tool.diffs.as_slice())
                        .unwrap_or_default(),
                );
                let entry = ToolEntry {
                    id,
                    title: tool_call.title.into(),
                    kind: tool_call.kind,
                    status: tool_call.status,
                    paths: tool_call
                        .locations
                        .into_iter()
                        .map(|location| location.path)
                        .collect(),
                    diffs,
                    output: output_of(&tool_call.content),
                    raw_output: tool_call.raw_output,
                };
                match self.tool_mut(&entry.id) {
                    Some(existing) => *existing = entry,
                    None => self.entries.push(ThreadEntry::Tool(entry)),
                }
                self.refresh_changed_files();
            }
            SessionUpdate::ToolCallUpdate(update) => {
                self.end_thoughts();
                self.apply_tool_update(&update);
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
            SessionUpdate::AvailableCommandsUpdate(update) => {
                self.agent_commands = update
                    .available_commands
                    .into_iter()
                    .filter_map(|command| {
                        let hint = command.input.and_then(|input| match input {
                            schema::AvailableCommandInput::Unstructured(input) => Some(input.hint),
                            _ => None,
                        });
                        SlashCommand::from_agent(&command.name, command.description, hint)
                    })
                    .collect();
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
        self.commands = commands;
    }

    /// What agents send beyond the protocol: Kiro's commands, context and
    /// credits, and the progress of compaction and retries that the
    /// terminal shows.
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
            "_kiro.dev/commands/available" => {
                let Some(commands) = params.get("commands").and_then(Value::as_array) else {
                    log::debug!("Kiro listed its commands without a list");
                    return;
                };
                self.extension_commands = commands
                    .iter()
                    // Local commands only work in Kiro's own terminal.
                    .filter(|command| {
                        command.pointer("/meta/local").and_then(Value::as_bool) != Some(true)
                    })
                    .filter_map(|command| {
                        let description = command
                            .get("description")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        let hint = command
                            .pointer("/input/hint")
                            .or_else(|| command.pointer("/meta/hint"))
                            .and_then(Value::as_str);
                        SlashCommand::from_agent(
                            command.get("name")?.as_str()?,
                            description.to_string(),
                            hint.map(ToOwned::to_owned),
                        )
                    })
                    .collect();
                self.merge_commands();
            }
            "_kiro.dev/metadata" => {
                if let Some(percent) = params
                    .get("contextUsagePercentage")
                    .and_then(Value::as_f64)
                    .filter(|percent| percent.is_finite())
                {
                    self.context_percent = Some(percent.clamp(0., 100.));
                }
                let credits = params
                    .get("meteringUsage")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter(|usage| usage.get("unit").and_then(Value::as_str) == Some("credit"))
                    .filter_map(|usage| usage.get("value").and_then(Value::as_f64))
                    .filter(|credits| credits.is_finite() && *credits > 0.)
                    .sum::<f64>();
                if credits > 0. {
                    self.turn_credits = Some(self.turn_credits.unwrap_or(0.) + credits);
                    self.credits = Some(self.credits.unwrap_or(0.) + credits);
                }
            }
            "_kiro.dev/compaction/status" => {
                let status = params.get("status").and_then(|status| {
                    status
                        .as_str()
                        .or_else(|| status.get("type").and_then(Value::as_str))
                });
                match status {
                    Some("started") => self.push_notice("Compacting the conversation…", false),
                    Some("completed") => self.push_notice("Compacted the conversation.", false),
                    Some("failed") => self.push_notice(
                        match text("message").or_else(|| text("error")) {
                            Some(reason) => format!("Compacting failed: {reason}"),
                            None => "Compacting failed.".to_string(),
                        },
                        true,
                    ),
                    _ => {}
                }
            }
            "_kiro.dev/clear/status" => {
                if text("status") == Some("completed") {
                    self.push_notice("Cleared the conversation.", false);
                }
            }
            "_kiro.dev/agent/switched" => {
                let Some(agent) = text("agentName") else {
                    return;
                };
                if let Some(option) = self.options.iter_mut().find(|option| {
                    option.source == OptionSource::LegacyMode
                        && option.choices.iter().any(|choice| choice.value == agent)
                }) {
                    option.current = agent.to_string().into();
                }
                self.push_notice(format!("Switched to the {agent} agent."), false);
            }
            "_kiro.dev/mcp/server_init_failure" => {
                let server = text("serverName").unwrap_or("An");
                self.push_notice(
                    match text("error") {
                        Some(error) => format!("The {server} MCP server failed to start: {error}"),
                        None => format!("The {server} MCP server failed to start."),
                    },
                    true,
                );
            }
            "_kiro.dev/mcp/oauth_request" => {
                let server = text("serverName").unwrap_or("An");
                if let Some(url) = text("url") {
                    self.push_notice(
                        format!("The {server} MCP server asks you to sign in at {url}"),
                        false,
                    );
                }
            }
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
    }

    fn append_assistant_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(ThreadEntry::Assistant {
            text: existing,
            markdown,
        }) = self.entries.last_mut()
        {
            existing.push_str(text);
            markdown.update(cx, |markdown, cx| markdown.append(text, cx));
            return;
        }
        let language_registry = self.language_registry.clone();
        let source = SharedString::from(text.to_string());
        let markdown = cx.new(|cx| Markdown::new(source, language_registry, None, cx));
        self.entries.push(ThreadEntry::Assistant {
            text: text.to_string(),
            markdown,
        });
    }

    fn end_thoughts(&mut self) {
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
        let id: SharedString = update.tool_call_id.0.to_string().into();
        let fields = &update.fields;
        if self.tool(&id).is_none() {
            self.entries.push(ThreadEntry::Tool(ToolEntry {
                id: id.clone(),
                title: fields.title.clone().unwrap_or_default().into(),
                kind: fields.kind.unwrap_or(ToolKind::Other),
                status: fields.status.unwrap_or(ToolCallStatus::Pending),
                paths: Vec::new(),
                diffs: Vec::new(),
                output: None,
                raw_output: None,
            }));
        }
        let Some(tool) = self.tool_mut(&id) else {
            return;
        };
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
                .map(|location| location.path.clone())
                .collect();
        }
        if let Some(content) = &fields.content {
            tool.diffs = diffs_of(content, &tool.diffs);
            tool.output = output_of(content);
        }
        if let Some(raw_output) = &fields.raw_output {
            tool.raw_output = Some(raw_output.clone());
        }
    }

    pub fn tool(&self, id: &str) -> Option<&ToolEntry> {
        self.entries.iter().find_map(|entry| match entry {
            ThreadEntry::Tool(tool) if tool.id == id => Some(tool),
            _ => None,
        })
    }

    fn tool_mut(&mut self, id: &str) -> Option<&mut ToolEntry> {
        self.entries.iter_mut().find_map(|entry| match entry {
            ThreadEntry::Tool(tool) if tool.id == id => Some(tool),
            _ => None,
        })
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
        for entry in &self.entries {
            let ThreadEntry::Tool(tool) = entry else {
                continue;
            };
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
                        ComputedDiff::new(FileDiff {
                            path: first.file.path.clone(),
                            old_text: first.file.old_text.clone(),
                            new_text: latest.file.new_text.clone(),
                        })
                    })
            })
            .collect();
        self.changed_files = changed_files;
    }

    pub fn option(&self, category: OptionCategory) -> Option<&ThreadOption> {
        self.options
            .iter()
            .find(|option| option.category == category)
    }
}

fn text_of(content: &ContentBlock) -> Option<String> {
    match content {
        ContentBlock::Text(text) => Some(text.text.clone()),
        ContentBlock::ResourceLink(link) => Some(format!("[{}]({})", link.name, link.uri)),
        _ => None,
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
            previous
                .iter()
                .find(|previous| {
                    previous.path() == diff.path
                        && previous.has_texts(diff.old_text.as_deref(), &diff.new_text)
                })
                .cloned()
                .unwrap_or_else(|| {
                    ComputedDiff::new(FileDiff {
                        path: diff.path.clone(),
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
mod tests;
