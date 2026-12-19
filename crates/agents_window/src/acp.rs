use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use agent_client_protocol_schema::v1::{
    self as schema, AGENT_METHOD_NAMES, CLIENT_METHOD_NAMES, RequestPermissionRequest,
    SessionNotification,
};
use anyhow::{Context as _, Result, anyhow, bail};
use futures::{
    AsyncBufReadExt as _, AsyncWriteExt as _, StreamExt as _,
    channel::{mpsc, oneshot},
    io::BufReader,
    stream::BoxStream,
};
use gpui::{BackgroundExecutor, Task};
use parking_lot::Mutex;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use util::ResultExt as _;

/// How many lines of the agent's stderr are kept to explain why it stopped.
const STDERR_LINES_KEPT: usize = 40;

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
    /// A notification outside the protocol, such as Kiro's `_kiro.dev/…` and
    /// omp's `_omp/…` ones.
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
    Closed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for RpcError {}

type PendingResponses = HashMap<u64, oneshot::Sender<Result<Value, RpcError>>>;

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
    _keep_alive: Box<dyn std::any::Any + Send>,
    _reader: Task<()>,
}

impl AcpConnection {
    pub fn new(
        transport: AgentTransport,
        executor: &BackgroundExecutor,
    ) -> (Rc<Self>, mpsc::UnboundedReceiver<AgentEvent>) {
        let (events_sender, events) = mpsc::unbounded();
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
                    sender
                        .send(Err(RpcError {
                            code: -32000,
                            message: reason.clone(),
                        }))
                        .ok();
                }
                events_sender
                    .unbounded_send(AgentEvent::Closed { reason })
                    .ok();
            }
        });
        let connection = Rc::new(Self {
            outgoing: transport.outgoing,
            pending,
            next_id: AtomicU64::new(0),
            stderr: transport.stderr,
            _keep_alive: transport.keep_alive,
            _reader: reader,
        });
        (connection, events)
    }

    pub async fn request<Params: Serialize, Response: DeserializeOwned>(
        &self,
        method: &str,
        params: Params,
    ) -> Result<Response> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().insert(id, sender);
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if let Err(error) = self.send(message) {
            self.pending.lock().remove(&id);
            return Err(error);
        }
        let result = receiver
            .await
            .map_err(|_| anyhow!("{}", closed_reason(&self.stderr.lock())))?
            .map_err(anyhow::Error::from)
            .with_context(|| format!("{method} failed"))?;
        serde_json::from_value(result).with_context(|| format!("reading the {method} response"))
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

    fn send(&self, message: Value) -> Result<()> {
        self.outgoing
            .unbounded_send(message.to_string())
            .map_err(|_| anyhow!("{}", closed_reason(&self.stderr.lock())))
    }

    /// `client_meta` is what the agent reads from the client's capabilities
    /// beyond the protocol, such as the features Kiro's own terminal enables.
    pub async fn initialize(
        &self,
        client_version: String,
        client_meta: Option<serde_json::Map<String, Value>>,
    ) -> Result<schema::InitializeResponse> {
        let request =
            schema::InitializeRequest::new(agent_client_protocol_schema::ProtocolVersion::V1)
                .client_capabilities(client_capabilities().meta(client_meta))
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

fn handle_message(
    message: Value,
    pending: &Mutex<PendingResponses>,
    outgoing: &mpsc::UnboundedSender<String>,
    events: &mpsc::UnboundedSender<AgentEvent>,
) {
    let method = message.get("method").and_then(Value::as_str);
    let id = message.get("id").cloned().filter(|id| !id.is_null());
    match (method, id) {
        (Some(method), Some(id)) => {
            let params = message.get("params").cloned().unwrap_or(Value::Null);
            if method == CLIENT_METHOD_NAMES.session_request_permission {
                match serde_json::from_value::<RequestPermissionRequest>(params) {
                    Ok(request) => {
                        events
                            .unbounded_send(AgentEvent::Permission {
                                request_id: id,
                                request: Box::new(request),
                            })
                            .ok();
                    }
                    Err(error) => send_error(outgoing, id, -32602, &error.to_string()),
                }
            } else if method == CLIENT_METHOD_NAMES.elicitation_create {
                // Read as JSON: the form's schema is drawn from what it holds.
                events
                    .unbounded_send(AgentEvent::Elicitation {
                        request_id: id,
                        params,
                    })
                    .ok();
            } else if method.starts_with('_') {
                events
                    .unbounded_send(AgentEvent::ExtensionRequest {
                        request_id: id,
                        method: method.to_string(),
                        params,
                    })
                    .ok();
            } else {
                send_error(outgoing, id, -32601, &format!("{method} is not supported"));
            }
        }
        (Some(method), None) => {
            let params = message.get("params").cloned().unwrap_or(Value::Null);
            if method == CLIENT_METHOD_NAMES.session_update {
                match serde_json::from_value::<SessionNotification>(params) {
                    Ok(notification) => {
                        events
                            .unbounded_send(AgentEvent::Update(Box::new(notification)))
                            .ok();
                    }
                    // A newer agent may send updates this schema does not
                    // know yet; the rest of the session still works.
                    Err(error) => log::debug!("skipping an unknown session update: {error}"),
                }
            } else if method.starts_with('_') || method == CLIENT_METHOD_NAMES.elicitation_complete
            {
                events
                    .unbounded_send(AgentEvent::Extension {
                        method: method.to_string(),
                        params,
                    })
                    .ok();
            }
        }
        (None, Some(id)) => {
            let Some(id) = id.as_u64() else {
                return;
            };
            let Some(sender) = pending.lock().remove(&id) else {
                return;
            };
            let result = match message.get("error") {
                Some(error) => Err(RpcError {
                    code: error.get("code").and_then(Value::as_i64).unwrap_or(-32603),
                    message: error_message(error),
                }),
                None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
            };
            sender.send(result).ok();
        }
        (None, None) => {}
    }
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
    match details {
        Some(details) => format!("{message}: {details}"),
        None => message.to_string(),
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
pub trait AgentLauncher: Send + Sync {
    fn launch(
        &self,
        command: &AgentCommand,
        directory: &Path,
        executor: &BackgroundExecutor,
    ) -> Result<AgentTransport>;
}

pub struct ProcessLauncher;

impl AgentLauncher for ProcessLauncher {
    fn launch(
        &self,
        command: &AgentCommand,
        directory: &Path,
        executor: &BackgroundExecutor,
    ) -> Result<AgentTransport> {
        let mut process = util::command::new_command(&command.program);
        process
            .args(&command.arguments)
            .envs(command.environment.iter().cloned())
            .current_dir(directory)
            .stdin(util::command::Stdio::piped())
            .stdout(util::command::Stdio::piped())
            .stderr(util::command::Stdio::piped())
            .kill_on_drop(true);
        let mut child = process
            .spawn()
            .with_context(|| format!("starting {}", command.program.display()))?;
        let stdin = child.stdin.take().context("the agent has no stdin")?;
        let stdout = child.stdout.take().context("the agent has no stdout")?;
        let stderr_pipe = child.stderr.take().context("the agent has no stderr")?;

        let stderr = Arc::new(Mutex::new(Vec::new()));
        let stderr_task = executor.spawn({
            let stderr = stderr.clone();
            async move {
                let mut lines = BufReader::new(stderr_pipe).lines();
                while let Some(Ok(line)) = lines.next().await {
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
        let incoming = BufReader::new(stdout)
            .lines()
            .take_while(|line| futures::future::ready(line.is_ok()))
            .filter_map(|line| futures::future::ready(line.ok()))
            .boxed();
        Ok(AgentTransport {
            incoming,
            outgoing,
            keep_alive: Box::new((child, stderr_task, writer_task)),
            stderr,
        })
    }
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
pub(crate) mod tests;
