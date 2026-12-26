use acp::AgentTransport;
use futures::{StreamExt as _, channel::mpsc, stream};
use gpui::{BackgroundExecutor, Image};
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

struct ConversationLauncher {
    replies: fn(&Value) -> Vec<Value>,
}

impl AgentLauncher for ConversationLauncher {
    fn launch(
        &self,
        _: &AgentCommand,
        _: &Path,
        executor: &BackgroundExecutor,
    ) -> anyhow::Result<AgentTransport> {
        let (to_client, incoming) = mpsc::unbounded::<String>();
        let (outgoing, mut from_client) = mpsc::unbounded::<String>();
        let replies = self.replies;
        let agent = executor.spawn(async move {
            while let Some(line) = from_client.next().await {
                let Some(message) = serde_json::from_str::<Value>(&line).log_err() else {
                    continue;
                };
                for reply in replies(&message) {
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

fn design_replies_to(message: &Value) -> Vec<Value> {
    let answer = |result: Value| json!({"jsonrpc": "2.0", "id": message["id"], "result": result});
    let update = |update: Value| {
        json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": SESSION_ID, "update": update}})
    };
    let text = |text: &str| {
        update(json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": text}}))
    };
    let tool = |id: &str, title: &str, kind: &str, status: &str| {
        update(
            json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": title,
            "kind": kind, "status": status, "rawInput": {"command": title},
            "content": [{"type": "content", "content": {"type": "text",
                "text": "Finished `dev` profile [unoptimized + debuginfo] target(s) in 2m 54s\n0 errors"}}]}),
        )
    };
    match message["method"].as_str() {
        Some("initialize") => vec![answer(json!({"protocolVersion": 1,
            "agentCapabilities": {"promptCapabilities": {"image": true}}}))],
        Some("session/new") => vec![answer(json!({"sessionId": SESSION_ID}))],
        Some("session/prompt") if message.to_string().contains("Push") => vec![
            text("The branch is ready."),
            json!({"jsonrpc": "2.0", "id": "ask-1", "method": "session/request_permission",
            "params": {"sessionId": SESSION_ID,
                "toolCall": {"toolCallId": "push", "title": "git push origin main",
                    "kind": "execute", "status": "pending",
                    "rawInput": {"command": "git push origin main"}},
                "options": [
                    {"optionId": "once", "name": "Allow once", "kind": "allow_once"},
                    {"optionId": "always", "name": "Always allow", "kind": "allow_always"},
                    {"optionId": "no", "name": "Deny", "kind": "reject_once"}
                ]}}),
        ],
        Some("session/prompt") => vec![
            tool("run-1", "git status", "execute", "completed"),
            tool("read-1", "Read 3.log", "read", "completed"),
            tool(
                "search-1",
                "Searched for core-graphics",
                "search",
                "completed",
            ),
            text(
                "The macOS build is queued for `127bf4fda5`. I put the workflow back and look \
                 at how the local compile ended. See https://github.com/example/project/pull/40",
            ),
            tool("run-2", "cargo fmt", "execute", "completed"),
            tool("run-3", "cargo clippy", "execute", "failed"),
            text("I change the versions in the draft worktree only: `cocoa` and `core-text`."),
            update(
                json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit Cargo.toml",
                "kind": "edit", "status": "completed", "locations": [{"path": "Cargo.toml"}],
                "content": [{"type": "diff", "path": "/Cargo.toml",
                    "oldText": "[workspace.dependencies]\ncocoa = \"=0.26.0\"\n",
                    "newText": "[workspace.dependencies]\ncocoa = \"=0.26.1\"\n"}]}),
            ),
            update(json!({"sessionUpdate": "plan", "entries": [
                {"content": "List the open pull requests", "priority": "medium", "status": "completed"},
                {"content": "Read diffs, reviews and CI", "priority": "medium", "status": "in_progress"},
                {"content": "Estimate the work for each", "priority": "medium", "status": "pending"}]})),
            tool("run-4", "cargo check", "execute", "in_progress"),
        ],
        _ => Vec::new(),
    }
}

/// A conversation in the states of the approved pictures, for the pixel tests: a turn that keeps
/// running after a message with pictures, or, with `Push` in `prompt`, one that asks for permission.
pub fn open_with_design_conversation(
    prompt: &str,
    pictures: Vec<Arc<Image>>,
    code_window: AnyWindowHandle,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    open_with(
        Arc::new(ConversationLauncher {
            replies: design_replies_to,
        }),
        prompt,
        pictures,
        code_window,
        cx,
    )
}

pub fn open_with_working_agent(
    code_window: AnyWindowHandle,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    open_with(
        Arc::new(SilentLauncher),
        "work",
        Vec::new(),
        code_window,
        cx,
    )
}

pub fn open_with_conversation(
    code_window: AnyWindowHandle,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    open_with(
        Arc::new(ConversationLauncher {
            replies: replies_to,
        }),
        "Fix the sum and run the tests",
        Vec::new(),
        code_window,
        cx,
    )
}

fn open_with(
    launcher: Arc<dyn AgentLauncher>,
    prompt: &str,
    pictures: Vec<Arc<Image>>,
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
        thread.update(cx, |thread, _| thread.attach_images(pictures));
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
