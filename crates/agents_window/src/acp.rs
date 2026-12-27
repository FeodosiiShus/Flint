use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    rc::Rc,
    sync::{
        Arc, Weak,
        atomic::{AtomicU64, Ordering},
    },
    task::Poll,
    time::Duration,
};

use agent_client_protocol_schema::v1::{
    self as schema, AGENT_METHOD_NAMES, CLIENT_METHOD_NAMES, RequestPermissionRequest,
    SessionNotification,
};
use anyhow::{Context as _, Result, anyhow, bail};
use futures::{
    AsyncBufReadExt as _, AsyncRead, AsyncWriteExt as _, FutureExt as _, StreamExt as _,
    channel::{mpsc, oneshot},
    future::{BoxFuture, Either},
    io::BufReader,
    stream::BoxStream,
};
use gpui::{App, BackgroundExecutor, Task};
use parking_lot::Mutex;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::adapter_install::{Adapters, Package, UPDATE_DELAY};
use crate::thread::kiro::commands::{CliOutput, ProcessKiroCli};
use util::ResultExt as _;

/// The code of the error for something the agent does not have, such as a deleted session.
pub(crate) const RESOURCE_NOT_FOUND: i64 = -32002;

pub(crate) fn is_resource_not_found(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<RpcError>()
        .is_some_and(|error| error.code == RESOURCE_NOT_FOUND)
}

/// How many lines of the agent's stderr are kept to explain why it stopped.
const STDERR_LINES_KEPT: usize = 40;

/// How long the agent may take to answer a request before the request fails,
/// so that an agent that hangs does not leave what waits on it stuck forever.
/// A prompt and a message joining its turn wait as long as the turn lasts.
fn request_timeout(method: &str) -> Option<Duration> {
    let seconds = match method {
        "session/prompt" | "_session/steering" | "_session/steer" => return None,
        // The first prompt waits for the options chosen before it.
        "session/set_config_option"
        | "session/set_mode"
        | "session/set_model"
        | "session/list"
        | "session/delete"
        | "session/set_title"
        | "_kiro/session/rename"
        | "quota/status"
        | "_omp/usage" => 20,
        // Replaying or copying a long session takes a while.
        "session/load" | "session/resume" | "session/fork" => 120,
        // The user signs in in a browser meanwhile.
        "authenticate" => 600,
        // Kiro asks its model before it answers these.
        "_kiro/session/compact"
        | "_kiro/session/recap"
        | "_kiro/memory/import"
        | "_kiro/workflow/new"
        | "_kiro/workflow/invoke"
        | "_kiro/workflow/retry"
        | "_kiro/workflow/resume" => 600,
        _ => 60,
    };
    Some(Duration::from_secs(seconds))
}

/// The longest single timer of an [`expiry`].
const TIMER_STEP: Duration = Duration::from_secs(1);

/// Ends `limit` from now. A dropped timer stays with the scheduler until it is due, so this
/// waits in short steps and an abandoned one keeps memory only for a moment.
pub(crate) fn expiry(
    executor: &BackgroundExecutor,
    limit: Duration,
) -> impl Future<Output = ()> + Send + use<> {
    let executor = executor.clone();
    let deadline = executor.now() + limit;
    async move {
        loop {
            let left = deadline.saturating_duration_since(executor.now());
            if left.is_zero() {
                return;
            }
            executor.timer(left.min(TIMER_STEP)).await;
        }
    }
}

/// A message from the agent that the window has to act on.
#[derive(Debug)]
pub enum AgentEvent {
    Update(Box<SessionNotification>),
    Permission {
        request_id: Value,
        request: Box<RequestPermissionRequest>,
    },
    /// `elicitation/create`: the agent asks the user to fill in a form, as
    /// omp's `ask` tool and plan approval do.
    Elicitation {
        request_id: Value,
        params: Value,
    },
    /// A notification that is not a session update: one outside the protocol,
    /// such as Kiro's `_kiro.dev/…` and omp's `_omp/…` ones, or one about the
    /// account.
    Extension {
        method: String,
        params: Value,
    },
    /// A request outside the protocol, such as Kiro's `_kiro/openExternalUrl`.
    /// Whoever handles the event answers it, with an error when it cannot.
    ExtensionRequest {
        request_id: Value,
        method: String,
        params: Value,
    },
    /// `$/cancel_request`: the agent no longer waits for an answer to one of
    /// its requests, such as a permission its turn moved past.
    RequestCancelled {
        request_id: Value,
    },
    Closed {
        reason: String,
    },
}

const METHOD_NOT_FOUND: i64 = -32601;
const QUOTA_EXCEEDED: i64 = -32003;
/// ACP's code for a request that was cancelled.
pub const REQUEST_CANCELLED: i64 = -32800;
const CANCEL_REQUEST_METHOD: &str = "$/cancel_request";

#[derive(Debug, Clone, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    /// What the agent says about the limit it hit, with ACP's code for that.
    pub quota_exceeded: Option<schema::QuotaExceededErrorData>,
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for RpcError {}

/// Whether a request failed because the agent has no such method, which will
/// not change while it runs. Some agents say so only in words: Kiro answers
/// an unknown extension method with an internal error.
pub fn is_method_missing(error: &anyhow::Error) -> bool {
    error.downcast_ref::<RpcError>().is_some_and(|error| {
        error.code == METHOD_NOT_FOUND || {
            let message = error.message.to_ascii_lowercase();
            message.contains("method not found")
                || message.contains("has no persistence classification")
        }
    })
}

type ResponseSender = oneshot::Sender<Result<Value, RpcError>>;
type PendingResponses = HashMap<u64, ResponseSender>;

/// How far the events are applied, for the responses that wait for the events
/// before them: the end of a turn must not overtake the turn's last words.
#[derive(Default)]
struct EventProgress {
    sent: usize,
    applied: usize,
    /// Whether responses wait at all, which they do for [`EventBatches`].
    is_ordered: bool,
    waiting: VecDeque<(usize, ResponseSender, Result<Value, RpcError>)>,
}

impl EventProgress {
    fn respond(&mut self, sender: ResponseSender, response: Result<Value, RpcError>) {
        self.waiting.push_back((self.sent, sender, response));
        self.release();
    }

    fn release(&mut self) {
        while let Some((_, sender, response)) = self
            .waiting
            .pop_front_if(|(sent, ..)| !self.is_ordered || *sent <= self.applied)
        {
            // Nobody waits any more for a request that timed out.
            sender.send(response).ok();
        }
    }
}

/// The sending end of [`AgentEvents`].
struct EventSender {
    events: mpsc::UnboundedSender<AgentEvent>,
    progress: Arc<Mutex<EventProgress>>,
}

impl EventSender {
    fn send(&self, event: AgentEvent) {
        self.progress.lock().sent += 1;
        // Without a receiver, as in a probe, the events are of no interest.
        self.events.unbounded_send(event).ok();
    }

    fn respond(&self, sender: ResponseSender, response: Result<Value, RpcError>) {
        self.progress.lock().respond(sender, response);
    }
}

fn event_channel() -> (EventSender, AgentEvents) {
    let (sender, events) = mpsc::unbounded();
    let progress = Arc::new(Mutex::new(EventProgress::default()));
    let sender = EventSender {
        events: sender,
        progress: progress.clone(),
    };
    (sender, AgentEvents { events, progress })
}

/// What the agent sends on its own, in order.
pub struct AgentEvents {
    events: mpsc::UnboundedReceiver<AgentEvent>,
    progress: Arc<Mutex<EventProgress>>,
}

impl futures::Stream for AgentEvents {
    type Item = AgentEvent;

    fn poll_next(
        mut self: Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> Poll<Option<AgentEvent>> {
        self.events.poll_next_unpin(context)
    }
}

impl AgentEvents {
    /// Hands the events out in batches of up to `limit`. From then on a
    /// response waits until the events before it are applied.
    pub fn into_batches(self, limit: usize) -> EventBatches {
        self.progress.lock().is_ordered = true;
        EventBatches {
            events: self,
            limit,
            taken: 0,
        }
    }
}

pub struct EventBatches {
    events: AgentEvents,
    limit: usize,
    taken: usize,
}

impl EventBatches {
    /// The events that arrived since the last batch, which counts as applied
    /// now.
    pub async fn next(&mut self) -> Option<Vec<AgentEvent>> {
        {
            let mut progress = self.events.progress.lock();
            progress.applied += std::mem::take(&mut self.taken);
            progress.release();
        }
        let batch = self.events.by_ref().ready_chunks(self.limit).next().await?;
        self.taken = batch.len();
        Some(batch)
    }
}

impl Drop for EventBatches {
    fn drop(&mut self) {
        let mut progress = self.events.progress.lock();
        progress.is_ordered = false;
        progress.release();
    }
}

/// Lines in and out of an agent, whatever carries them.
pub struct AgentTransport {
    pub incoming: BoxStream<'static, String>,
    pub outgoing: mpsc::UnboundedSender<String>,
    /// Holds what has to live as long as the connection, such as the process.
    pub keep_alive: Box<dyn std::any::Any + Send>,
    pub stderr: Arc<Mutex<Vec<String>>>,
}

/// A JSON-RPC 2.0 connection to an agent that speaks the Agent Client
/// Protocol, one JSON message per line.
pub struct AcpConnection {
    outgoing: mpsc::UnboundedSender<String>,
    pending: Arc<Mutex<PendingResponses>>,
    next_id: AtomicU64,
    stderr: Arc<Mutex<Vec<String>>>,
    executor: BackgroundExecutor,
    _keep_alive: Box<dyn std::any::Any + Send>,
    _reader: Task<()>,
}

impl AcpConnection {
    pub fn new(
        transport: AgentTransport,
        executor: &BackgroundExecutor,
    ) -> (Rc<Self>, AgentEvents) {
        let (events_sender, events) = event_channel();
        let pending = Arc::new(Mutex::new(PendingResponses::default()));
        let reader = executor.spawn({
            let pending = pending.clone();
            let outgoing = transport.outgoing.clone();
            let stderr = transport.stderr.clone();
            let mut incoming = transport.incoming;
            async move {
                while let Some(line) = incoming.next().await {
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    match serde_json::from_str::<Value>(line) {
                        Ok(message) => handle_message(message, &pending, &outgoing, &events_sender),
                        // Agents sometimes print log lines on stdout; they
                        // are not messages, so they are skipped.
                        Err(error) => log::debug!("agent printed a non-JSON line: {error}"),
                    }
                }
                let reason = closed_reason(&stderr.lock());
                // Closed before failing the waiting requests, so that a request
                // made from here on fails to send instead of waiting forever.
                outgoing.close_channel();
                for (_, sender) in pending.lock().drain() {
                    let error = RpcError {
                        code: -32000,
                        message: reason.clone(),
                        quota_exceeded: None,
                    };
                    events_sender.respond(sender, Err(error));
                }
                events_sender.send(AgentEvent::Closed { reason });
            }
        });
        let connection = Rc::new(Self {
            outgoing: transport.outgoing,
            pending,
            next_id: AtomicU64::new(0),
            stderr: transport.stderr,
            executor: executor.clone(),
            _keep_alive: transport.keep_alive,
            _reader: reader,
        });
        (connection, events)
    }

    /// Sends the request at once. The answer it waits for does not hold the
    /// connection, so a task that is left waiting for it does not keep the
    /// agent running once the thread is gone.
    pub fn request<Params: Serialize, Response: DeserializeOwned>(
        &self,
        method: &str,
        params: Params,
    ) -> impl Future<Output = Result<Response>> + use<Params, Response> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().insert(id, sender);
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let sent = self.send(message);
        if sent.is_err() {
            self.pending.lock().remove(&id);
        }
        let timeout =
            request_timeout(method).map(|limit| (limit, Box::pin(expiry(&self.executor, limit))));
        let pending = Arc::downgrade(&self.pending);
        let stderr = self.stderr.clone();
        let method = method.to_string();
        async move {
            sent?;
            let response = match timeout {
                None => receiver.await,
                Some((limit, timer)) => match futures::future::select(receiver, timer).await {
                    Either::Left((response, _)) => response,
                    Either::Right(_) => {
                        forget_request(&pending, id);
                        bail!(
                            "The agent did not answer {method} within {} seconds.",
                            limit.as_secs()
                        );
                    }
                },
            };
            let result = response
                .map_err(|_| anyhow!("{}", closed_reason(&stderr.lock())))?
                .map_err(anyhow::Error::from)
                .with_context(|| format!("{method} failed"))?;
            serde_json::from_value(result).with_context(|| format!("reading the {method} response"))
        }
    }

    pub fn notify<Params: Serialize>(&self, method: &str, params: Params) -> Result<()> {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    pub fn respond<Result: Serialize>(
        &self,
        request_id: Value,
        result: Result,
    ) -> anyhow::Result<()> {
        self.send(json!({"jsonrpc": "2.0", "id": request_id, "result": result}))
    }

    /// Answers a request from the agent with a JSON-RPC error.
    pub fn respond_error(&self, request_id: Value, code: i64, message: &str) -> Result<()> {
        self.send(json!({
            "jsonrpc": "2.0",
            "id": request_id,
            "error": {"code": code, "message": message},
        }))
    }

    /// Whether the agent is gone. Requests that waited on it then fail before
    /// [`AgentEvent::Closed`] is handled.
    pub fn is_closed(&self) -> bool {
        self.outgoing.is_closed()
    }

    fn send(&self, message: Value) -> Result<()> {
        self.outgoing
            .unbounded_send(message.to_string())
            .map_err(|_| anyhow!("{}", closed_reason(&self.stderr.lock())))
    }

    /// `client_meta` is what the agent reads from the client's capabilities
    /// beyond the protocol, such as the features Kiro's own terminal enables.
    /// `terminal_sign_in` asks for the sign-ins that run in a terminal.
    pub async fn initialize(
        &self,
        client_version: String,
        client_meta: Option<serde_json::Map<String, Value>>,
        terminal_sign_in: bool,
    ) -> Result<schema::InitializeResponse> {
        let mut meta = client_meta.unwrap_or_default();
        meta.insert("terminal_output_delta".to_string(), Value::Bool(true));
        let request =
            schema::InitializeRequest::new(agent_client_protocol_schema::ProtocolVersion::V1)
                .client_capabilities(
                    client_capabilities()
                        .auth(schema::AuthCapabilities::new().terminal(terminal_sign_in))
                        .meta(Some(meta)),
                )
                .client_info(schema::Implementation::new("flint", client_version).title("Flint"));
        self.request(AGENT_METHOD_NAMES.initialize, request).await
    }
}

/// The agents run their own tools: Flint only shows what they report, so it
/// offers no file system or terminal of its own. It does show notices, which
/// Claude Code and Codex otherwise write into the transcript as bold text,
/// and answers forms: omp offers its `ask` tool and plan approval only to
/// clients that do, and Claude Code its AskUserQuestion tool. It takes
/// subagents as child sessions, without which Claude Code mixes a subagent's
/// words into its own and Codex shows none of them.
pub(crate) fn client_capabilities() -> schema::ClientCapabilities {
    schema::ClientCapabilities::new()
        .fs(schema::FileSystemCapabilities::new()
            .read_text_file(false)
            .write_text_file(false))
        .session(
            schema::ClientSessionCapabilities::new().notices(schema::NoticeCapabilities::new()),
        )
        .elicitation(
            schema::ElicitationCapabilities::new()
                .form(schema::ElicitationFormCapabilities::new())
                .url(schema::ElicitationUrlCapabilities::new()),
        )
        .subagents(schema::SubagentCapabilities::new())
}

fn forget_request(pending: &Weak<Mutex<PendingResponses>>, id: u64) {
    if let Some(pending) = pending.upgrade() {
        pending.lock().remove(&id);
    }
}

fn take_params(message: &mut Value) -> Value {
    message
        .get_mut("params")
        .map(Value::take)
        .unwrap_or(Value::Null)
}

fn handle_message(
    mut message: Value,
    pending: &Mutex<PendingResponses>,
    outgoing: &mpsc::UnboundedSender<String>,
    events: &EventSender,
) {
    let method = message
        .get_mut("method")
        .map(Value::take)
        .and_then(|method| match method {
            Value::String(method) => Some(method),
            _ => None,
        });
    let id = message
        .get_mut("id")
        .map(Value::take)
        .filter(|id| !id.is_null());
    match (method, id) {
        (Some(method), Some(id)) => {
            let params = take_params(&mut message);
            if method == CLIENT_METHOD_NAMES.session_request_permission {
                match serde_json::from_value::<RequestPermissionRequest>(params) {
                    Ok(request) => {
                        events.send(AgentEvent::Permission {
                            request_id: id,
                            request: Box::new(request),
                        });
                    }
                    Err(error) => send_error(outgoing, id, -32602, &error.to_string()),
                }
            } else if method == CLIENT_METHOD_NAMES.elicitation_create {
                // Read as JSON: the form's schema is drawn from what it holds.
                events.send(AgentEvent::Elicitation {
                    request_id: id,
                    params,
                });
            } else if method.starts_with('_') {
                events.send(AgentEvent::ExtensionRequest {
                    request_id: id,
                    method,
                    params,
                });
            } else {
                send_error(outgoing, id, -32601, &format!("{method} is not supported"));
            }
        }
        (Some(method), None) => {
            let params = take_params(&mut message);
            if method == CLIENT_METHOD_NAMES.session_update {
                match serde_json::from_value::<SessionNotification>(params) {
                    Ok(notification) => {
                        events.send(AgentEvent::Update(Box::new(notification)));
                    }
                    // A newer agent may send updates this schema does not
                    // know yet; the rest of the session still works.
                    Err(error) => log::debug!("skipping an unknown session update: {error}"),
                }
            } else if method == CANCEL_REQUEST_METHOD {
                if let Some(request_id) = params.get("requestId") {
                    events.send(AgentEvent::RequestCancelled {
                        request_id: request_id.clone(),
                    });
                }
            } else if method.starts_with('_')
                || method == CLIENT_METHOD_NAMES.elicitation_complete
                || method == CLIENT_METHOD_NAMES.quota_status_update
            {
                events.send(AgentEvent::Extension { method, params });
            }
        }
        (None, Some(id)) => {
            // Flint sends numbers; some agents echo them back as strings.
            let Some(id) = id
                .as_u64()
                .or_else(|| id.as_str().and_then(|id| id.parse().ok()))
            else {
                return;
            };
            let Some(sender) = pending.lock().remove(&id) else {
                return;
            };
            let result = match message.get("error") {
                Some(error) => {
                    let code = error_code(error);
                    Err(RpcError {
                        code,
                        message: error_message(error),
                        quota_exceeded: (code == QUOTA_EXCEEDED).then(|| {
                            error
                                .get("data")
                                .and_then(|data| serde_json::from_value(data.clone()).ok())
                                .unwrap_or_default()
                        }),
                    })
                }
                None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
            };
            events.respond(sender, result);
        }
        (None, None) => {}
    }
}

const AUTH_REQUIRED: i64 = -32000;
const INTERNAL_ERROR: i64 = -32603;
/// The one model error of Kiro's that a sign-in solves.
const KIRO_SIGNED_OUT: &str = "ModelRegistryUnauthenticatedError";

/// An error's code. Kiro reports every model error with ACP's code for a
/// missing login, and tells them apart in `data`.
fn error_code(error: &Value) -> i64 {
    let code = error
        .get("code")
        .and_then(Value::as_i64)
        .unwrap_or(INTERNAL_ERROR);
    let is_model_error = error
        .pointer("/data/retryErrorType")
        .is_some_and(Value::is_string);
    if code == AUTH_REQUIRED && is_model_error && !is_kiro_signed_out(error) {
        INTERNAL_ERROR
    } else {
        code
    }
}

fn is_kiro_signed_out(error: &Value) -> bool {
    error.pointer("/data/errorType").and_then(Value::as_str) == Some(KIRO_SIGNED_OUT)
}

/// An error's message, with the details agents such as Kiro put in `data`
/// when the message alone is only "Internal error".
fn error_message(error: &Value) -> String {
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .unwrap_or("the agent reported an error");
    let details = error
        .pointer("/data/details")
        .or_else(|| error.pointer("/data/message"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|details| !details.is_empty() && *details != message);
    let message = match details {
        Some(details) => format!("{message}: {details}"),
        None => message.to_string(),
    };
    let message = crate::thread::printed(&message).unwrap_or(message);
    if is_kiro_signed_out(error) {
        format!("Authentication required: {message}")
    } else {
        message
    }
}

fn send_error(outgoing: &mpsc::UnboundedSender<String>, id: Value, code: i64, message: &str) {
    outgoing
        .unbounded_send(
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
                .to_string(),
        )
        .ok();
}

fn closed_reason(stderr: &[String]) -> String {
    let last_lines = stderr
        .iter()
        .rev()
        .filter(|line| !line.trim().is_empty())
        .take(3)
        .collect::<Vec<_>>();
    if last_lines.is_empty() {
        "The agent stopped.".to_string()
    } else {
        let lines = last_lines
            .into_iter()
            .rev()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        format!("The agent stopped:\n{lines}")
    }
}

/// The program and arguments that start a harness as an ACP agent.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentCommand {
    pub program: PathBuf,
    pub arguments: Vec<String>,
    pub environment: Vec<(String, String)>,
}

/// Starts agents as processes. Tests replace it with agents that run in
/// memory.
/// How far an agent got after it was launched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartOutcome {
    Failed,
    Answered,
    OpenedSession,
}

pub trait AgentLauncher: Send + Sync {
    fn launch(
        &self,
        command: &AgentCommand,
        directory: &Path,
        executor: &BackgroundExecutor,
    ) -> Result<AgentTransport>;

    /// Whether `command` first has to be made into the one that is launched.
    fn resolves(&self, _command: &AgentCommand) -> bool {
        false
    }

    /// The command to launch in the place of `command`.
    fn resolve(
        &self,
        command: AgentCommand,
        _executor: &BackgroundExecutor,
    ) -> BoxFuture<'static, Result<AgentCommand>> {
        futures::future::ready(Ok(command)).boxed()
    }

    /// Told how the start of `command` went, for which `program` was launched.
    fn note_start(
        &self,
        _command: AgentCommand,
        _program: PathBuf,
        _outcome: StartOutcome,
        _executor: &BackgroundExecutor,
    ) -> BoxFuture<'static, ()> {
        futures::future::ready(()).boxed()
    }

    /// Runs a command of the agent's program to its end. Tests offer none
    /// unless they need one.
    fn run(
        &self,
        command: &AgentCommand,
        _directory: &Path,
        _limit: Duration,
        _executor: &BackgroundExecutor,
    ) -> BoxFuture<'static, Result<CliOutput>> {
        futures::future::ready(Err(anyhow!("cannot run {}", command.program.display()))).boxed()
    }

    /// The home folder whose harness settings the agents read, so tests
    /// never see the settings of whoever runs them.
    fn home_directory(&self) -> PathBuf;
}

/// The agents running now. Quitting does not wait for everything that holds
/// an agent to let go of it, so whatever is left is stopped on quit, or the
/// agents would outlive Flint.
#[derive(Clone, Default)]
pub struct AgentProcesses(Arc<Mutex<Vec<Weak<Mutex<util::process::Child>>>>>);

impl gpui::Global for AgentProcesses {}

impl AgentProcesses {
    fn track(&self, child: &Arc<Mutex<util::process::Child>>) {
        let mut processes = self.0.lock();
        processes.retain(|process| process.strong_count() > 0);
        processes.push(Arc::downgrade(child));
    }

    pub fn kill_all(&self) {
        for process in self.0.lock().drain(..) {
            if let Some(process) = process.upgrade() {
                process.lock().kill().log_err();
            }
        }
    }

    pub fn kill_on_quit(&self, cx: &App) {
        let processes = self.clone();
        cx.on_app_quit(move |_| {
            processes.kill_all();
            futures::future::ready(())
        })
        .detach();
    }
}

/// An agent started in a process group of its own and stopped with all of
/// it: an npx adapter runs node, which runs the harness's CLI and its MCP
/// servers, and those outlive an agent that is killed alone.
struct AgentProcess(Arc<Mutex<util::process::Child>>);

impl Drop for AgentProcess {
    fn drop(&mut self) {
        self.0.lock().kill().log_err();
    }
}

pub struct ProcessLauncher {
    processes: AgentProcesses,
    adapters: Option<Arc<Adapters>>,
}

impl ProcessLauncher {
    /// Without `adapters`, `npx` runs the ones that are not installed.
    pub(crate) fn new(processes: AgentProcesses, adapters: Option<Arc<Adapters>>) -> Self {
        Self {
            processes,
            adapters,
        }
    }
}

impl AgentLauncher for ProcessLauncher {
    fn resolves(&self, command: &AgentCommand) -> bool {
        self.adapters.is_some() && Package::of(command).is_some()
    }

    fn resolve(
        &self,
        command: AgentCommand,
        executor: &BackgroundExecutor,
    ) -> BoxFuture<'static, Result<AgentCommand>> {
        let Some(adapters) = self.adapters.clone().filter(|_| self.resolves(&command)) else {
            return futures::future::ready(Ok(command)).boxed();
        };
        let executor = executor.clone();
        async move {
            let Some(installed) = adapters.installed_command(&command) else {
                return Ok(command);
            };
            executor
                .spawn({
                    let executor = executor.clone();
                    async move {
                        adapters
                            .update(&command, UPDATE_DELAY, &executor)
                            .await
                            .context("updating an adapter")
                            .log_err();
                    }
                })
                .detach();
            Ok(installed)
        }
        .boxed()
    }

    fn note_start(
        &self,
        command: AgentCommand,
        program: PathBuf,
        outcome: StartOutcome,
        executor: &BackgroundExecutor,
    ) -> BoxFuture<'static, ()> {
        let Some(adapters) = self.adapters.clone().filter(|_| self.resolves(&command)) else {
            return futures::future::ready(()).boxed();
        };
        let executor = executor.clone();
        async move {
            adapters
                .note_start(&command, &program, outcome, &executor)
                .await
                .context("keeping an adapter installed")
                .log_err();
        }
        .boxed()
    }

    fn run(
        &self,
        command: &AgentCommand,
        directory: &Path,
        limit: Duration,
        executor: &BackgroundExecutor,
    ) -> BoxFuture<'static, Result<CliOutput>> {
        ProcessKiroCli::new(command, directory, executor.clone())
            .run_within(&command.arguments, limit)
    }

    fn home_directory(&self) -> PathBuf {
        util::paths::home_dir().clone()
    }

    fn launch(
        &self,
        command: &AgentCommand,
        directory: &Path,
        executor: &BackgroundExecutor,
    ) -> Result<AgentTransport> {
        let held_version = match &self.adapters {
            Some(adapters) => adapters.hold(&command.program)?,
            None => None,
        };
        let mut process = util::command::new_std_command(&command.program);
        process
            .args(&command.arguments)
            .envs(command.environment.iter().cloned())
            .current_dir(directory);
        let mut child = util::process::Child::spawn(
            process,
            std::process::Stdio::piped(),
            std::process::Stdio::piped(),
            std::process::Stdio::piped(),
        )
        .map_err(|error| {
            // The system reports a missing folder as if the program was missing.
            if directory.is_dir() {
                error.context(format!("starting {}", command.program.display()))
            } else {
                anyhow!(crate::thread::folder_is_gone(directory))
            }
        })?;
        let stdin = child.stdin.take().context("the agent has no stdin")?;
        let stdout = child.stdout.take().context("the agent has no stdout")?;
        let stderr_pipe = child.stderr.take().context("the agent has no stderr")?;
        let child = Arc::new(Mutex::new(child));
        self.processes.track(&child);
        let process = AgentProcess(child);

        let stderr = Arc::new(Mutex::new(Vec::new()));
        // Read to the end whatever the agent prints: a pipe nobody reads
        // fills up, and the agent then stops in the middle of a write.
        let stderr_task = executor.spawn({
            let stderr = stderr.clone();
            async move {
                let mut lines = lossy_lines(stderr_pipe);
                while let Some(line) = lines.next().await {
                    log::debug!("agent stderr: {line}");
                    let mut kept = stderr.lock();
                    kept.push(line);
                    if kept.len() > STDERR_LINES_KEPT {
                        kept.remove(0);
                    }
                }
            }
        });
        let (outgoing, mut outgoing_lines) = mpsc::unbounded::<String>();
        let writer_task = executor.spawn(async move {
            let mut stdin = stdin;
            while let Some(mut line) = outgoing_lines.next().await {
                line.push('\n');
                if let Err(error) = stdin.write_all(line.as_bytes()).await {
                    log::warn!("writing to the agent failed: {error}");
                    break;
                }
                stdin.flush().await.log_err();
            }
        });
        Ok(AgentTransport {
            incoming: lossy_lines(stdout),
            outgoing,
            keep_alive: Box::new((process, stderr_task, writer_task, held_version)),
            stderr,
        })
    }
}

/// The lines of a pipe, without their line ends. Bytes that are not UTF-8
/// read as replacement characters instead of ending the stream, which would
/// stop reading from an agent that still runs.
fn lossy_lines(reader: impl AsyncRead + Unpin + Send + 'static) -> BoxStream<'static, String> {
    futures::stream::unfold(BufReader::new(reader), |mut reader| async move {
        let mut line = Vec::new();
        match reader.read_until(b'\n', &mut line).await {
            Ok(0) => None,
            Ok(_) => {
                let text = String::from_utf8_lossy(&line)
                    .trim_end_matches(['\n', '\r'])
                    .to_string();
                Some((text, reader))
            }
            Err(error) => {
                log::warn!("reading from the agent failed: {error}");
                None
            }
        }
    })
    .boxed()
}

pub fn ensure_supported_protocol(response: &schema::InitializeResponse) -> Result<()> {
    if response.protocol_version != agent_client_protocol_schema::ProtocolVersion::V1 {
        bail!(
            "the agent speaks protocol version {}, and Flint speaks version 1",
            response.protocol_version
        );
    }
    Ok(())
}

#[cfg(test)]
mod process_tests;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod timer_tests;
