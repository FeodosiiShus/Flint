use acp::AgentTransport;
use futures::{StreamExt as _, channel::mpsc, stream};
use gpui::BackgroundExecutor;
use serde_json::{Value, json};

use super::*;

const SESSION_ID: &str = "session-1";
const ANSWER: &str = "The function subtracted its arguments. `add(2, 3)` returns `5` now.\n\n\
    ```rust\nfn add(a: i64, b: i64) -> i64 {\n    a + b\n}\n```\n\n\
    | Input | Before | After |\n|---|---|---|\n| 2, 3 | -1 | 5 |\n| 0, 7 | -7 | 7 |\n\n\
    - The tests pass\n- Nothing else changed\n";

struct SilentLauncher;

impl AgentLauncher for SilentLauncher {
    fn launch(
        &self,
        _: &AgentCommand,
        _: &Path,
        _: &BackgroundExecutor,
    ) -> anyhow::Result<AgentTransport> {
        let (outgoing, received) = mpsc::unbounded();
        Ok(AgentTransport {
            incoming: stream::pending().boxed(),
            outgoing,
            keep_alive: Box::new(received),
            stderr: Arc::default(),
        })
    }

    fn home_directory(&self) -> PathBuf {
        PathBuf::from("/nonexistent")
    }
}

struct ConversationLauncher;

impl AgentLauncher for ConversationLauncher {
    fn launch(
        &self,
        _: &AgentCommand,
        _: &Path,
        executor: &BackgroundExecutor,
    ) -> anyhow::Result<AgentTransport> {
        let (to_client, incoming) = mpsc::unbounded::<String>();
        let (outgoing, mut from_client) = mpsc::unbounded::<String>();
        let agent = executor.spawn(async move {
            while let Some(line) = from_client.next().await {
                let Some(message) = serde_json::from_str::<Value>(&line).log_err() else {
                    continue;
                };
                for reply in replies_to(&message) {
                    to_client.unbounded_send(reply.to_string()).log_err();
                }
            }
        });
        Ok(AgentTransport {
            incoming: incoming.boxed(),
            outgoing,
            keep_alive: Box::new(agent),
            stderr: Arc::default(),
        })
    }

    fn home_directory(&self) -> PathBuf {
        PathBuf::from("/nonexistent")
    }
}

fn replies_to(message: &Value) -> Vec<Value> {
    let answer = |result: Value| json!({"jsonrpc": "2.0", "id": message["id"], "result": result});
    match message["method"].as_str() {
        Some("initialize") => vec![answer(json!({"protocolVersion": 1}))],
        Some("session/new") => vec![answer(json!({"sessionId": SESSION_ID}))],
        Some("session/prompt") => conversation()
            .into_iter()
            .map(|update| {
                json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {"sessionId": SESSION_ID, "update": update},
                })
            })
            .chain([answer(json!({"stopReason": "end_turn"}))])
            .collect(),
        _ => Vec::new(),
    }
}

fn conversation() -> Vec<Value> {
    vec![
        json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "The test expects a sum, so I read the function first."}}),
        json!({"sessionUpdate": "tool_call", "toolCallId": "read", "title": "Read src/sum.rs",
            "kind": "read", "status": "completed", "locations": [{"path": "src/sum.rs"}]}),
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit src/sum.rs",
            "kind": "edit", "status": "completed", "locations": [{"path": "src/sum.rs"}],
            "content": [{"type": "diff", "path": "/src/sum.rs",
                "oldText": "fn add(a: i64, b: i64) -> i64 {\n    a - b\n}\n",
                "newText": "fn add(a: i64, b: i64) -> i64 {\n    a + b\n}\n"}]}),
        json!({"sessionUpdate": "tool_call", "toolCallId": "run", "title": "cargo test",
            "kind": "execute", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text",
                "text": "running 2 tests\ntest adds ... ok\ntest adds_zero ... ok\n"}}]}),
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": ANSWER}}),
    ]
}

pub fn open_with_working_agent(
    code_window: AnyWindowHandle,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    open_with(Arc::new(SilentLauncher), "work", code_window, cx)
}

pub fn open_with_conversation(
    code_window: AnyWindowHandle,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    open_with(
        Arc::new(ConversationLauncher),
        "Fix the sum and run the tests",
        code_window,
        cx,
    )
}

fn open_with(
    launcher: Arc<dyn AgentLauncher>,
    prompt: &str,
    code_window: AnyWindowHandle,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    open_agents_window(Vec::new(), Some(code_window), cx);
    let agents_window = agents_window_handle(cx).context("the agents window did not open")?;
    agents_window.update(cx, |this, window, cx| {
        this.services.launcher = launcher;
        let harness = Harness::Omp;
        let directory = PathBuf::from("/");
        let thread = this.start_thread(
            StartOptions {
                harness,
                command: AgentCommand {
                    program: PathBuf::from(harness.program()),
                    arguments: Vec::new(),
                    environment: Vec::new(),
                },
                directory: directory.clone(),
                model: None,
                effort: None,
                client_version: String::new(),
            },
            Some(prompt.to_string()),
            cx,
        );
        this.add_session(
            NewAgentSession {
                harness,
                project: directory.clone(),
                directory,
                branch: Some("main".into()),
                is_linked_worktree: false,
                thread,
            },
            window,
            cx,
        );
    })?;
    Ok(agents_window.into())
}
