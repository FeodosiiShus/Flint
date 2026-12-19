use std::{
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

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
    pub diffs: Vec<FileDiff>,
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
    pub model: Option<SharedString>,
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
            model: text(progress, "resolvedModel"),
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
        if let Some(model) = text(result, "resolvedModel") {
            subagent.model = Some(model);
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

    pub fn line_counts(&self) -> (usize, usize) {
        let lines = self.lines();
        let added = lines
            .iter()
            .filter(|line| matches!(line, DiffLine::Added(_)))
            .count();
        let removed = lines
            .iter()
            .filter(|line| matches!(line, DiffLine::Removed(_)))
            .count();
        (added, removed)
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
    /// The agent's legacy `session/set_mode` modes, which have no config id.
    pub is_legacy_mode: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionChoice {
    pub value: SharedString,
    pub name: SharedString,
    pub description: Option<SharedString>,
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
    pub commands: Vec<SlashCommand>,
    pub context: Option<ContextUsage>,
    pub permissions: Vec<PendingPermission>,
    pub accepts_images: bool,
    queued_prompt: Option<String>,
    connection: Option<Rc<AcpConnection>>,
    session_id: Option<schema::SessionId>,
    language_registry: Option<Arc<LanguageRegistry>>,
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
            context: None,
            permissions: Vec::new(),
            accepts_images: false,
            queued_prompt: None,
            connection: None,
            session_id: None,
            language_registry,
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
                let session: schema::NewSessionResponse = connection
                    .request(
                        AGENT_METHOD_NAMES.session_new,
                        schema::NewSessionRequest::new(directory),
                    )
                    .await?;
                anyhow::Ok((initialize, session))
            }
            .await;
            let model_request = this.update(cx, |this, cx| match session {
                Ok((initialize, session)) => {
                    this.accepts_images = initialize.agent_capabilities.prompt_capabilities.image;
                    this.session_id = Some(session.session_id);
                    this.options = thread_options(
                        session.config_options.as_deref().unwrap_or_default(),
                        session.modes.as_ref(),
                    );
                    this.status = ThreadStatus::Idle;
                    cx.emit(ThreadEvent::StatusChanged);
                    cx.notify();
                    this.watch_quota(cx);
                    model.and_then(|model| this.model_request(&model))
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
                task.await.log_err();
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

    /// Sends a message, or keeps it for when the running turn ends.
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
        if self.status == ThreadStatus::Idle && self.session_id.is_some() {
            self.run_turn(text, cx);
        } else {
            let queued = match self.queued_prompt.take() {
                Some(queued) => format!("{queued}\n\n{text}"),
                None => text,
            };
            self.queued_prompt = Some(queued);
        }
        cx.notify();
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
        cx.emit(ThreadEvent::StatusChanged);
        cx.notify();
        self._turn = cx.spawn(async move |this, cx| {
            let request = schema::PromptRequest::new(
                session_id,
                vec![ContentBlock::Text(schema::TextContent::new(text))],
            );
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

    fn turn_stats(&self, usage: Option<&schema::Usage>) -> Option<TurnStats> {
        let (started, cost_before) = self.turn_started?;
        let cost = self
            .cost
            .as_ref()
            .map(|cost| cost.amount - cost_before.unwrap_or(0.))
            .filter(|cost| *cost > 0.);
        // An agent that reports neither would only add a line with the time.
        if usage.is_none() && cost.is_none() {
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
        let Some(option) = self
            .options
            .iter_mut()
            .find(|option| option.id == option_id)
        else {
            return;
        };
        if option.current == value {
            return;
        }
        let previous = std::mem::replace(&mut option.current, value.clone());
        let is_legacy_mode = option.is_legacy_mode;
        let (Some(connection), Some(session_id)) =
            (self.connection.clone(), self.session_id.clone())
        else {
            return;
        };
        let option_id = SharedString::from(option_id.to_string());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = if is_legacy_mode {
                connection
                    .request::<_, Value>(
                        AGENT_METHOD_NAMES.session_set_mode,
                        schema::SetSessionModeRequest::new(session_id, value.to_string()),
                    )
                    .await
                    .map(|_| None)
            } else {
                connection
                    .request::<_, schema::SetSessionConfigOptionResponse>(
                        AGENT_METHOD_NAMES.session_set_config_option,
                        schema::SetSessionConfigOptionRequest::new(
                            session_id,
                            option_id.to_string(),
                            value.to_string().as_str(),
                        ),
                    )
                    .await
                    .map(|response| Some(response.config_options))
            };
            this.update(cx, |this, cx| {
                match result {
                    Ok(Some(config_options)) => {
                        this.replace_config_options(&config_options);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        if let Some(option) = this
                            .options
                            .iter_mut()
                            .find(|option| option.id == option_id)
                        {
                            option.current = previous;
                        }
                        this.entries.push(ThreadEntry::Notice {
                            text: format!("{error:#}").into(),
                            is_error: true,
                        });
                    }
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
    }

    /// Picks the model the user chose in the composer, if the agent offers it.
    fn model_request(&mut self, model: &str) -> Option<LocalBoxFuture<'static, Result<()>>> {
        let option = self
            .options
            .iter_mut()
            .find(|option| option.category == OptionCategory::Model && !option.is_legacy_mode)?;
        let choice = option
            .choices
            .iter()
            .find(|choice| choice.value == model || choice.name == model)?
            .value
            .clone();
        if option.current == choice {
            return None;
        }
        option.current = choice.clone();
        let option_id = option.id.to_string();
        let connection = self.connection.clone()?;
        let session_id = self.session_id.clone()?;
        Some(Box::pin(async move {
            connection
                .request::<_, Value>(
                    AGENT_METHOD_NAMES.session_set_config_option,
                    schema::SetSessionConfigOptionRequest::new(
                        session_id,
                        option_id,
                        choice.to_string().as_str(),
                    ),
                )
                .await
                .context("choosing the model")?;
            Ok(())
        }))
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
                let entry = ToolEntry {
                    id: tool_call.tool_call_id.0.to_string().into(),
                    title: tool_call.title.into(),
                    kind: tool_call.kind,
                    status: tool_call.status,
                    paths: tool_call
                        .locations
                        .into_iter()
                        .map(|location| location.path)
                        .collect(),
                    diffs: diffs_of(&tool_call.content),
                    output: output_of(&tool_call.content),
                    raw_output: tool_call.raw_output,
                };
                match self.tool_mut(&entry.id) {
                    Some(existing) => *existing = entry,
                    None => self.entries.push(ThreadEntry::Tool(entry)),
                }
            }
            SessionUpdate::ToolCallUpdate(update) => {
                self.end_thoughts();
                self.apply_tool_update(&update);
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
                self.commands = update
                    .available_commands
                    .into_iter()
                    .map(|command| SlashCommand {
                        name: command.name.trim_start_matches('/').to_string().into(),
                        description: command.description.into(),
                        hint: command.input.and_then(|input| match input {
                            schema::AvailableCommandInput::Unstructured(input) => {
                                Some(input.hint.into())
                            }
                            _ => None,
                        }),
                    })
                    .collect();
            }
            SessionUpdate::CurrentModeUpdate(update) => {
                if let Some(option) = self.options.iter_mut().find(|option| option.is_legacy_mode) {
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
                self.entries.push(ThreadEntry::Notice {
                    text: text.into(),
                    is_error: matches!(notice.severity, schema::NoticeSeverity::Error),
                });
            }
            _ => {}
        }
    }

    fn replace_config_options(&mut self, config_options: &[SessionConfigOption]) {
        let legacy_modes = self
            .options
            .iter()
            .filter(|option| option.is_legacy_mode)
            .cloned()
            .collect::<Vec<_>>();
        self.options = thread_options(config_options, None);
        if !self
            .options
            .iter()
            .any(|option| option.category == OptionCategory::Mode)
        {
            self.options.extend(legacy_modes);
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
            tool.diffs = diffs_of(content);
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
    pub fn changed_files(&self) -> Vec<FileDiff> {
        let mut files: Vec<FileDiff> = Vec::new();
        for entry in &self.entries {
            let ThreadEntry::Tool(tool) = entry else {
                continue;
            };
            if tool.status == ToolCallStatus::Failed {
                continue;
            }
            for diff in &tool.diffs {
                match files.iter_mut().find(|file| file.path == diff.path) {
                    Some(file) => file.new_text = diff.new_text.clone(),
                    None => files.push(diff.clone()),
                }
            }
        }
        files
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

fn diffs_of(content: &[ToolCallContent]) -> Vec<FileDiff> {
    content
        .iter()
        .filter_map(|content| match content {
            ToolCallContent::Diff(diff) => Some(FileDiff {
                path: diff.path.clone(),
                old_text: diff.old_text.clone(),
                new_text: diff.new_text.clone(),
            }),
            _ => None,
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
            let choices = match &select.options {
                SessionConfigSelectOptions::Ungrouped(choices) => choices.clone(),
                SessionConfigSelectOptions::Grouped(groups) => groups
                    .iter()
                    .flat_map(|group| group.options.clone())
                    .collect(),
                _ => Vec::new(),
            };
            Some(ThreadOption {
                id: option.id.0.to_string().into(),
                name: option.name.clone().into(),
                category: match &option.category {
                    Some(SessionConfigOptionCategory::Model) => OptionCategory::Model,
                    Some(SessionConfigOptionCategory::Mode) => OptionCategory::Mode,
                    Some(SessionConfigOptionCategory::ThoughtLevel) => OptionCategory::Thinking,
                    _ => OptionCategory::Other,
                },
                current: select.current_value.0.to_string().into(),
                choices: choices
                    .into_iter()
                    .map(|choice| OptionChoice {
                        value: choice.value.0.to_string().into(),
                        name: choice.name.into(),
                        description: choice.description.map(Into::into),
                    })
                    .collect(),
                is_legacy_mode: false,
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
                })
                .collect(),
            is_legacy_mode: true,
        });
    }
    options
}

#[cfg(test)]
mod tests;
