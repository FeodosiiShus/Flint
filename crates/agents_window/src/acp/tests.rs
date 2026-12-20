use super::*;
use gpui::TestAppContext;

type Script = dyn Fn(&Value, &FakeAgentHandle) + Send + Sync;

/// What an agent in a test can do: answer the client and send it messages.
#[derive(Clone)]
pub(crate) struct FakeAgentHandle {
    to_client: mpsc::UnboundedSender<String>,
    pub(crate) received: Arc<Mutex<Vec<Value>>>,
}

impl FakeAgentHandle {
    pub(crate) fn respond(&self, id: &Value, result: Value) {
        self.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    pub(crate) fn fail(&self, id: &Value, message: &str) {
        self.send(
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": message}}),
        );
    }

    pub(crate) fn update(&self, session_id: &str, update: Value) {
        self.send(json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"sessionId": session_id, "update": update},
        }));
    }

    pub(crate) fn ask(&self, id: &str, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
    }

    pub(crate) fn send(&self, message: Value) {
        self.to_client.unbounded_send(message.to_string()).ok();
    }

    /// Ends the agent, as if its process exited.
    pub(crate) fn exit(&self) {
        self.to_client.close_channel();
    }

    pub(crate) fn received_methods(&self) -> Vec<String> {
        self.received
            .lock()
            .iter()
            .filter_map(|message| message.get("method").and_then(Value::as_str))
            .map(ToOwned::to_owned)
            .collect()
    }
}

/// Starts agents that run a script in memory instead of a process.
pub(crate) struct FakeLauncher {
    script: Arc<Script>,
    pub(crate) launched: Mutex<Vec<(AgentCommand, PathBuf)>>,
    pub(crate) agents: Mutex<Vec<FakeAgentHandle>>,
    pub(crate) stderr: Vec<String>,
    pub(crate) home: PathBuf,
}

impl FakeLauncher {
    pub(crate) fn new(script: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static) -> Self {
        Self {
            script: Arc::new(script),
            launched: Mutex::new(Vec::new()),
            agents: Mutex::new(Vec::new()),
            stderr: Vec::new(),
            home: PathBuf::from("/nonexistent/agents-window-test-home"),
        }
    }

    pub(crate) fn agent(&self) -> FakeAgentHandle {
        self.agents
            .lock()
            .last()
            .cloned()
            .expect("an agent was launched")
    }
}

impl AgentLauncher for FakeLauncher {
    fn home_directory(&self) -> PathBuf {
        self.home.clone()
    }

    fn launch(
        &self,
        command: &AgentCommand,
        directory: &Path,
        executor: &BackgroundExecutor,
    ) -> Result<AgentTransport> {
        self.launched
            .lock()
            .push((command.clone(), directory.to_path_buf()));
        let (to_client, incoming) = mpsc::unbounded::<String>();
        let (outgoing, mut from_client) = mpsc::unbounded::<String>();
        let handle = FakeAgentHandle {
            to_client,
            received: Arc::new(Mutex::new(Vec::new())),
        };
        self.agents.lock().push(handle.clone());
        let script = self.script.clone();
        let agent = executor.spawn({
            async move {
                while let Some(line) = from_client.next().await {
                    let Ok(message) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    handle.received.lock().push(message.clone());
                    script(&message, &handle);
                }
            }
        });
        Ok(AgentTransport {
            incoming: incoming.boxed(),
            outgoing,
            keep_alive: Box::new(agent),
            stderr: Arc::new(Mutex::new(self.stderr.clone())),
        })
    }
}

pub(crate) fn method(message: &Value) -> Option<&str> {
    message.get("method").and_then(Value::as_str)
}

fn connect(
    launcher: &FakeLauncher,
    cx: &mut TestAppContext,
) -> (Rc<AcpConnection>, mpsc::UnboundedReceiver<AgentEvent>) {
    let command = AgentCommand {
        program: PathBuf::from("agent"),
        arguments: Vec::new(),
        environment: Vec::new(),
    };
    let transport = launcher
        .launch(&command, Path::new("/code"), &cx.executor())
        .expect("the fake agent starts");
    AcpConnection::new(transport, &cx.executor())
}

#[gpui::test]
async fn requests_get_their_own_responses(cx: &mut TestAppContext) {
    let launcher = FakeLauncher::new(|message, agent| {
        match method(message) {
        Some("initialize") => agent.respond(
            &message["id"],
            json!({"protocolVersion": 1, "agentCapabilities": {"promptCapabilities": {"image": true}}}),
        ),
        Some("echo") => agent.respond(&message["id"], message["params"].clone()),
        Some("broken") => agent.fail(&message["id"], "no such thing"),
        _ => {}
    }
    });
    let (connection, _events) = connect(&launcher, cx);

    let initialize = connection.initialize("1.2.3".into(), None).await.unwrap();
    ensure_supported_protocol(&initialize).unwrap();
    assert!(initialize.agent_capabilities.prompt_capabilities.image);
    let sent = launcher.agent().received.lock()[0].clone();
    assert_eq!(sent["params"]["clientInfo"]["name"], "flint");
    assert_eq!(sent["params"]["clientInfo"]["version"], "1.2.3");
    assert_eq!(
        sent["params"]["clientCapabilities"]["fs"],
        json!({"readTextFile": false, "writeTextFile": false})
    );

    let (first, second) = futures::join!(
        connection.request::<_, Value>("echo", json!({"n": 1})),
        connection.request::<_, Value>("echo", json!({"n": 2})),
    );
    assert_eq!(first.unwrap(), json!({"n": 1}));
    assert_eq!(second.unwrap(), json!({"n": 2}));

    let error = connection
        .request::<_, Value>("broken", json!({}))
        .await
        .unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "broken failed: no such thing (-32000)"
    );
}

#[gpui::test]
async fn agent_requests_reach_the_window_or_are_refused(cx: &mut TestAppContext) {
    let launcher = FakeLauncher::new(|_, _| {});
    let (_connection, mut events) = connect(&launcher, cx);
    let agent = launcher.agent();

    agent.ask(
        "permission-1",
        "session/request_permission",
        json!({
            "sessionId": "s",
            "toolCall": {"toolCallId": "t1", "title": "Run tests"},
            "options": [{"optionId": "yes", "name": "Allow", "kind": "allow_once"}],
        }),
    );
    agent.ask(
        "read-1",
        "fs/read_text_file",
        json!({"sessionId": "s", "path": "/etc/hosts"}),
    );
    agent.send(json!({"jsonrpc": "2.0", "method": "session/update", "params": {
        "sessionId": "s",
        "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "hi"}},
    }}));
    cx.run_until_parked();

    match events.next().await {
        Some(AgentEvent::Permission {
            request_id,
            request,
        }) => {
            assert_eq!(request_id, json!("permission-1"));
            assert_eq!(request.options.len(), 1);
        }
        other => panic!("expected a permission request, got {other:?}"),
    }
    assert!(matches!(events.next().await, Some(AgentEvent::Update(_))));
    let refusal = agent
        .received
        .lock()
        .iter()
        .find(|message| message["id"] == "read-1")
        .cloned()
        .expect("the client answered the file read");
    assert_eq!(refusal["error"]["code"], -32601);
}

#[gpui::test]
async fn an_exiting_agent_fails_what_waits_on_it(cx: &mut TestAppContext) {
    let mut launcher = FakeLauncher::new(|message, agent| {
        if method(message) == Some("session/prompt") {
            agent.exit();
        }
    });
    launcher.stderr = vec!["Error: not logged in".into(), "Run kiro-cli login".into()];
    let (connection, mut events) = connect(&launcher, cx);

    let error = connection
        .request::<_, Value>("session/prompt", json!({}))
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("Run kiro-cli login"),
        "{error:#}"
    );
    match events.next().await {
        Some(AgentEvent::Closed { reason }) => assert_eq!(
            reason,
            "The agent stopped:\nError: not logged in\nRun kiro-cli login"
        ),
        other => panic!("expected the agent to close, got {other:?}"),
    }
    assert!(connection.notify("session/cancel", json!({})).is_err());
}

#[gpui::test]
async fn log_lines_on_stdout_are_skipped(cx: &mut TestAppContext) {
    let launcher = FakeLauncher::new(|message, agent| {
        agent.send(json!("not a message"));
        agent.to_client.unbounded_send("INFO starting".into()).ok();
        agent.respond(&message["id"], json!("ok"));
    });
    let (connection, _events) = connect(&launcher, cx);
    let response: Value = connection.request("ping", json!({})).await.unwrap();
    assert_eq!(response, json!("ok"));
}

fn assert_error_messages(cases: &[(Value, &str)]) {
    for (error, expected) in cases {
        assert_eq!(error_message(error), *expected, "{error}");
    }
}

#[test]
fn a_plain_error_message_is_kept() {
    assert_error_messages(&[
        (json!({"message": "Internal error"}), "Internal error"),
        (json!({"message": "x", "data": null}), "x"),
        (json!({"message": "x", "data": "a plain string"}), "x"),
    ]);
}

#[test]
fn error_details_follow_the_message() {
    assert_error_messages(&[
        (
            json!({"message": "Internal error", "data": {"details": "token expired"}}),
            "Internal error: token expired",
        ),
        (
            json!({"message": "Internal error", "data": {"message": "quota reached"}}),
            "Internal error: quota reached",
        ),
    ]);
}

#[test]
fn data_details_win_over_data_message() {
    assert_error_messages(&[(
        json!({"message": "x", "data": {"details": "first", "message": "second"}}),
        "x: first",
    )]);
}

#[test]
fn error_text_is_trimmed() {
    assert_error_messages(&[(
        json!({"message": "  spaced  ", "data": {"details": "  why  "}}),
        "spaced: why",
    )]);
}

#[test]
fn details_that_repeat_the_message_or_say_nothing_are_left_out() {
    assert_error_messages(&[
        (
            json!({"message": "same", "data": {"details": "same"}}),
            "same",
        ),
        (
            json!({"message": "same", "data": {"details": " same "}}),
            "same",
        ),
        (json!({"message": "x", "data": {"details": "   "}}), "x"),
        (json!({"message": "x", "data": {"details": 42}}), "x"),
    ]);
}

#[test]
fn a_missing_or_empty_message_reads_as_an_error_of_the_agent() {
    assert_error_messages(&[
        (json!({}), "the agent reported an error"),
        (json!({"message": ""}), "the agent reported an error"),
        (json!({"message": "   "}), "the agent reported an error"),
        (json!({"message": 7}), "the agent reported an error"),
        (
            json!({"data": {"details": "only details"}}),
            "the agent reported an error: only details",
        ),
    ]);
}

#[test]
fn error_messages_keep_unicode() {
    assert_error_messages(&[(
        json!({"message": "Ошибка", "data": {"details": "нет доступа 🔒"}}),
        "Ошибка: нет доступа 🔒",
    )]);
}

#[test]
fn a_long_error_message_is_kept_whole() {
    let details = "d".repeat(10_000);
    let message = error_message(&json!({"message": "m", "data": {"details": details}}));
    assert_eq!(message.len(), 10_003);
}

fn stderr(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| line.to_string()).collect()
}

#[test]
fn an_agent_that_said_nothing_just_stopped() {
    assert_eq!(closed_reason(&[]), "The agent stopped.");
    assert_eq!(
        closed_reason(&stderr(&["", "  ", "\t"])),
        "The agent stopped."
    );
}

#[test]
fn the_closed_reason_quotes_one_line() {
    assert_eq!(
        closed_reason(&stderr(&["only"])),
        "The agent stopped:\nonly"
    );
}

#[test]
fn the_closed_reason_quotes_the_last_three_lines() {
    assert_eq!(
        closed_reason(&stderr(&["one", "two", "three", "four", "five"])),
        "The agent stopped:\nthree\nfour\nfive"
    );
}

#[test]
fn blank_stderr_lines_do_not_count_toward_the_three_kept() {
    assert_eq!(
        closed_reason(&stderr(&["one", "", "two", "  ", "three", ""])),
        "The agent stopped:\none\ntwo\nthree"
    );
}

#[test]
fn the_closed_reason_keeps_unicode() {
    assert_eq!(
        closed_reason(&stderr(&["паника: 💥"])),
        "The agent stopped:\nпаника: 💥"
    );
}

#[test]
fn rpc_errors_show_their_code() {
    let error = RpcError {
        code: -32601,
        message: "nope".into(),
    };
    assert_eq!(error.to_string(), "nope (-32601)");
    let empty = RpcError {
        code: 0,
        message: String::new(),
    };
    assert_eq!(empty.to_string(), " (0)");
}

#[test]
fn only_protocol_version_one_is_spoken() {
    let response = |version: u64| {
        serde_json::from_value::<schema::InitializeResponse>(json!({"protocolVersion": version}))
            .unwrap()
    };
    assert!(ensure_supported_protocol(&response(1)).is_ok());
    for version in [0, 2, 99] {
        let error = ensure_supported_protocol(&response(version)).unwrap_err();
        assert!(
            error.to_string().contains("Flint speaks version 1"),
            "{error}"
        );
    }
}

#[test]
fn the_client_offers_forms_notices_and_subagents_but_no_files() {
    let capabilities = serde_json::to_value(client_capabilities()).unwrap();
    assert_eq!(
        capabilities["fs"],
        json!({"readTextFile": false, "writeTextFile": false})
    );
    assert!(
        capabilities["elicitation"]["form"].is_object(),
        "{capabilities}"
    );
    assert!(
        capabilities["elicitation"]["url"].is_object(),
        "{capabilities}"
    );
    assert!(capabilities["subagents"].is_object(), "{capabilities}");
    assert!(
        capabilities["session"]["notices"].is_object(),
        "{capabilities}"
    );
    assert_ne!(capabilities["terminal"], json!(true));
}

struct Routing {
    pending: Mutex<PendingResponses>,
    outgoing: mpsc::UnboundedSender<String>,
    sent: mpsc::UnboundedReceiver<String>,
    events_sender: mpsc::UnboundedSender<AgentEvent>,
    events: mpsc::UnboundedReceiver<AgentEvent>,
}

impl Routing {
    fn new() -> Self {
        let (outgoing, sent) = mpsc::unbounded();
        let (events_sender, events) = mpsc::unbounded();
        Self {
            pending: Mutex::new(PendingResponses::default()),
            outgoing,
            sent,
            events_sender,
            events,
        }
    }

    fn handle(&self, message: Value) {
        handle_message(message, &self.pending, &self.outgoing, &self.events_sender);
    }

    fn wait_for(&self, id: u64) -> oneshot::Receiver<Result<Value, RpcError>> {
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().insert(id, sender);
        receiver
    }

    fn sent(&mut self) -> Vec<Value> {
        let mut sent = Vec::new();
        while let Ok(line) = self.sent.try_recv() {
            sent.push(serde_json::from_str(&line).unwrap());
        }
        sent
    }

    fn events(&mut self) -> Vec<AgentEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        events
    }
}

#[test]
fn responses_reach_the_request_with_their_id() {
    let routing = Routing::new();
    let mut first = routing.wait_for(1);
    let mut second = routing.wait_for(2);
    routing.handle(json!({"jsonrpc": "2.0", "id": 2, "result": {"n": 2}}));
    routing.handle(json!({"jsonrpc": "2.0", "id": 1}));
    assert_eq!(second.try_recv().unwrap(), Some(Ok(json!({"n": 2}))));
    assert_eq!(
        first.try_recv().unwrap(),
        Some(Ok(Value::Null)),
        "a response without a result reads as null"
    );
    assert!(routing.pending.lock().is_empty());
}

#[test]
fn error_responses_keep_their_code_or_read_as_internal() {
    let routing = Routing::new();
    let mut coded = routing.wait_for(3);
    let mut uncoded = routing.wait_for(4);
    let mut odd_code = routing.wait_for(5);
    routing
        .handle(json!({"id": 3, "error": {"code": -32000, "message": "Authentication required"}}));
    routing.handle(json!({"id": 4, "error": {"message": "no code"}}));
    routing.handle(json!({"id": 5, "error": {"code": "E1", "message": "string code"}}));
    assert_eq!(
        coded.try_recv().unwrap(),
        Some(Err(RpcError {
            code: -32000,
            message: "Authentication required".into()
        }))
    );
    assert_eq!(
        uncoded.try_recv().unwrap(),
        Some(Err(RpcError {
            code: -32603,
            message: "no code".into()
        }))
    );
    assert_eq!(
        odd_code.try_recv().unwrap(),
        Some(Err(RpcError {
            code: -32603,
            message: "string code".into()
        }))
    );
}

#[test]
fn responses_to_unknown_or_foreign_ids_are_dropped() {
    let mut routing = Routing::new();
    let mut waiting = routing.wait_for(7);
    for message in [
        json!({"id": 8, "result": 1}),
        json!({"id": "seven", "result": 1}),
        json!({"id": " 7", "result": 1}),
        json!({"id": -7, "result": 1}),
        json!({"id": 7.5, "result": 1}),
        json!({"id": {"nested": 7}, "result": 1}),
        json!({"result": 1}),
        json!({}),
        json!(null),
        json!([1, 2, 3]),
        json!("text"),
    ] {
        routing.handle(message);
    }
    assert_eq!(waiting.try_recv().unwrap(), None, "still waiting");
    assert!(routing.sent().is_empty());
    assert!(routing.events().is_empty());
    routing.handle(json!({"id": 7, "result": "late"}));
    assert_eq!(waiting.try_recv().unwrap(), Some(Ok(json!("late"))));
    routing.handle(json!({"id": 7, "result": "twice"}));
    assert!(routing.pending.lock().is_empty());
}

#[test]
fn unknown_agent_requests_are_refused_as_unsupported() {
    let mut routing = Routing::new();
    routing.handle(json!({"id": 1, "method": "terminal/create", "params": {}}));
    routing.handle(json!({"id": "x", "method": "fs/write_text_file"}));
    let sent = routing.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["id"], 1);
    assert_eq!(sent[0]["error"]["code"], -32601);
    assert_eq!(
        sent[0]["error"]["message"],
        "terminal/create is not supported"
    );
    assert_eq!(sent[1]["id"], "x");
    assert_eq!(sent[1]["jsonrpc"], "2.0");
    assert!(routing.events().is_empty());
}

#[test]
fn a_permission_request_flint_cannot_read_is_answered_with_invalid_params() {
    let mut routing = Routing::new();
    routing.handle(
        json!({"id": 9, "method": "session/request_permission", "params": {"nonsense": true}}),
    );
    routing.handle(json!({"id": 10, "method": "session/request_permission"}));
    let sent = routing.sent();
    assert_eq!(
        sent.iter()
            .map(|message| message["id"].clone())
            .collect::<Vec<_>>(),
        [json!(9), json!(10)]
    );
    assert!(
        sent.iter()
            .all(|message| message["error"]["code"] == -32602)
    );
    assert!(routing.events().is_empty());
}

#[test]
fn forms_and_extension_requests_reach_the_window() {
    let mut routing = Routing::new();
    routing.handle(json!({"id": 1, "method": "elicitation/create", "params": {"mode": "form"}}));
    routing.handle(json!({"id": 2, "method": "elicitation/create"}));
    routing.handle(
        json!({"id": "k", "method": "_kiro/openExternalUrl", "params": {"url": "https://x"}}),
    );
    let events = routing.events();
    assert_eq!(events.len(), 3, "{events:?}");
    assert!(
        matches!(&events[0], AgentEvent::Elicitation { request_id, params }
        if *request_id == json!(1) && params["mode"] == "form")
    );
    assert!(
        matches!(&events[1], AgentEvent::Elicitation { request_id, params }
        if *request_id == json!(2) && params.is_null())
    );
    assert!(
        matches!(&events[2], AgentEvent::ExtensionRequest { request_id, method, params }
        if *request_id == json!("k") && method == "_kiro/openExternalUrl" && params["url"] == "https://x")
    );
    assert!(routing.sent().is_empty());
}

#[test]
fn notifications_reach_the_window_or_are_skipped() {
    let mut routing = Routing::new();
    routing.handle(json!({"method": "session/update", "params": {
        "sessionId": "s",
        "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "hi"}},
    }}));
    routing.handle(json!({"method": "session/update", "params": {"sessionId": "s", "update": {"sessionUpdate": "from_the_future"}}}));
    routing.handle(json!({"method": "session/update"}));
    routing.handle(json!({"method": "_omp/compaction/start", "params": {"sessionId": "s"}}));
    routing.handle(json!({"method": "_kiro.dev/metadata"}));
    routing.handle(json!({"method": "elicitation/complete", "params": {"elicitationId": "e"}}));
    routing.handle(json!({"method": "session/cancel", "params": {}}));
    routing.handle(json!({"id": null, "method": "_omp/retry/end", "params": {}}));
    let events = routing.events();
    let summary = events
        .iter()
        .map(|event| match event {
            AgentEvent::Update(_) => "update".to_string(),
            AgentEvent::Extension { method, params } => format!("{method} {params}"),
            other => format!("{other:?}"),
        })
        .collect::<Vec<_>>();
    assert_eq!(
        summary,
        [
            "update",
            "_omp/compaction/start {\"sessionId\":\"s\"}",
            "_kiro.dev/metadata null",
            "elicitation/complete {\"elicitationId\":\"e\"}",
            "_omp/retry/end {}",
        ]
    );
    assert!(
        routing.sent().is_empty(),
        "notifications are never answered"
    );
}

#[test]
fn a_closed_window_does_not_stop_routing() {
    let mut routing = Routing::new();
    routing.events.close();
    routing.handle(json!({"id": 1, "method": "elicitation/create", "params": {}}));
    routing.handle(json!({"method": "_omp/x", "params": {}}));
    let mut waiting = routing.wait_for(2);
    routing.handle(json!({"id": 2, "result": true}));
    assert_eq!(waiting.try_recv().unwrap(), Some(Ok(json!(true))));
    assert!(routing.sent().is_empty());
}

#[gpui::test]
async fn requests_fail_once_the_agent_is_gone(cx: &mut TestAppContext) {
    let launcher = FakeLauncher::new(|_, agent| agent.exit());
    let (connection, mut events) = connect(&launcher, cx);
    let error = connection
        .request::<_, Value>("anything", json!({}))
        .await
        .unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "anything failed: The agent stopped. (-32000)"
    );
    assert!(matches!(
        events.next().await,
        Some(AgentEvent::Closed { .. })
    ));
    let after = connection
        .request::<_, Value>("again", json!({}))
        .await
        .unwrap_err();
    assert_eq!(after.to_string(), "The agent stopped.");
    assert!(connection.respond(json!(1), json!({})).is_err());
    assert!(connection.respond_error(json!(1), -1, "x").is_err());
}

#[gpui::test]
async fn ids_count_up_and_responses_are_read_into_their_type(cx: &mut TestAppContext) {
    let launcher = FakeLauncher::new(|message, agent| match method(message) {
        Some("number") => agent.respond(&message["id"], json!(5)),
        Some("text") => agent.respond(&message["id"], json!("five")),
        _ => {}
    });
    let (connection, _events) = connect(&launcher, cx);
    let number: u32 = connection.request("number", json!(null)).await.unwrap();
    assert_eq!(number, 5);
    let wrong_type = connection
        .request::<_, u32>("text", json!(null))
        .await
        .unwrap_err();
    assert_eq!(wrong_type.to_string(), "reading the text response");
    connection.notify("note", json!({"a": 1})).unwrap();
    connection
        .respond(json!("agent-1"), json!({"ok": true}))
        .unwrap();
    connection
        .respond_error(json!("agent-2"), -32602, "bad")
        .unwrap();
    cx.run_until_parked();
    let received = launcher.agent().received.lock().clone();
    assert_eq!(
        received
            .iter()
            .map(|message| message.get("id").cloned().unwrap_or(Value::Null))
            .collect::<Vec<_>>(),
        [
            json!(0),
            json!(1),
            Value::Null,
            json!("agent-1"),
            json!("agent-2")
        ]
    );
    assert!(received.iter().all(|message| message["jsonrpc"] == "2.0"));
    assert_eq!(received[2]["params"], json!({"a": 1}));
    assert_eq!(received[3]["result"], json!({"ok": true}));
    assert_eq!(
        received[4]["error"],
        json!({"code": -32602, "message": "bad"})
    );
}

#[gpui::test]
async fn blank_and_padded_lines_are_read_as_messages(cx: &mut TestAppContext) {
    let launcher = FakeLauncher::new(|message, agent| {
        agent.to_client.unbounded_send(String::new()).ok();
        agent.to_client.unbounded_send("   \t ".into()).ok();
        agent
            .to_client
            .unbounded_send(format!(
                "   {}   ",
                json!({"jsonrpc": "2.0", "id": message["id"], "result": "padded"})
            ))
            .ok();
    });
    let (connection, _events) = connect(&launcher, cx);
    let response: Value = connection.request("ping", json!({})).await.unwrap();
    assert_eq!(response, json!("padded"));
}

#[test]
fn a_response_that_quotes_its_id_reaches_its_request() {
    let routing = Routing::new();
    let mut waiting = routing.wait_for(7);
    routing.handle(json!({"jsonrpc": "2.0", "id": "7", "result": "quoted"}));
    assert_eq!(waiting.try_recv().unwrap(), Some(Ok(json!("quoted"))));
    assert!(routing.pending.lock().is_empty());
}

#[test]
fn only_starting_listing_and_loading_sessions_have_a_time_limit() {
    let limits = [
        "initialize",
        "session/new",
        "session/load",
        "session/resume",
        "session/list",
        "_omp/usage",
        "session/prompt",
        "session/set_mode",
        "session/close",
        "authenticate",
        "_session/steering",
    ]
    .map(|method| (method, request_timeout(method).map(|limit| limit.as_secs())));
    assert_eq!(
        limits,
        [
            ("initialize", Some(60)),
            ("session/new", Some(60)),
            ("session/load", Some(120)),
            ("session/resume", Some(120)),
            ("session/list", Some(20)),
            ("_omp/usage", Some(20)),
            ("session/prompt", None),
            ("session/set_mode", None),
            ("session/close", None),
            ("authenticate", None),
            ("_session/steering", None),
        ]
    );
}

#[gpui::test]
async fn a_request_the_agent_never_answers_fails_at_its_time_limit(cx: &mut TestAppContext) {
    let launcher = FakeLauncher::new(|_, _| {});
    let (connection, _events) = connect(&launcher, cx);
    let initialize = cx
        .executor()
        .spawn(connection.request::<_, Value>("initialize", json!({})));
    cx.executor().advance_clock(Duration::from_secs(59));
    cx.run_until_parked();
    assert_eq!(connection.pending.lock().len(), 1, "still waiting");

    cx.executor().advance_clock(Duration::from_secs(1));
    let error = initialize.await.unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "The agent did not answer initialize within 60 seconds."
    );
    assert!(
        connection.pending.lock().is_empty(),
        "a late answer finds nothing to reach"
    );
}

#[gpui::test]
async fn a_request_outlives_its_connection_and_fails_with_it(cx: &mut TestAppContext) {
    let launcher = FakeLauncher::new(|_, _| {});
    let (connection, _events) = connect(&launcher, cx);
    let response = connection.request::<_, Value>("session/prompt", json!({}));
    let weak_connection = Rc::downgrade(&connection);
    drop(connection);
    assert!(
        weak_connection.upgrade().is_none(),
        "waiting for an answer does not hold the connection"
    );
    let error = response.await.unwrap_err();
    assert_eq!(format!("{error:#}"), "The agent stopped.");
}
