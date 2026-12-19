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
}

impl FakeLauncher {
    pub(crate) fn new(script: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static) -> Self {
        Self {
            script: Arc::new(script),
            launched: Mutex::new(Vec::new()),
            agents: Mutex::new(Vec::new()),
            stderr: Vec::new(),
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
