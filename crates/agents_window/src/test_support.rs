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
                "text": "Finished `dev` profile [unoptimized + debuginfo] target(s) in 2m 54s\n\
                    0 errors, 1 future-incompat warning"}}]}),
        )
    };
    let edit = || {
        update(json!({"sessionUpdate": "tool_call", "toolCallId": "edit",
            "title": "Edit Cargo.toml", "kind": "edit", "status": "completed",
            "locations": [{"path": "/project/Cargo.toml"}],
            "content": [{"type": "diff", "path": "/project/Cargo.toml",
                "oldText": "[workspace.dependencies]\ncocoa = \"=0.26.0\"\n\
                    core-graphics = \"=0.24.0\"\ncore-text = \"=21.0.0\"\n",
                "newText": "[workspace.dependencies]\ncocoa = \"=0.26.1\"\n\
                    core-graphics = \"=0.25.0\"\ncore-text = \"=22.0.0\"\n"}]}))
    };
    match message["method"].as_str() {
        Some("initialize") => vec![answer(json!({"protocolVersion": 1,
            "agentCapabilities": {"promptCapabilities": {"image": true},
                "sessionCapabilities": {"list": {}}}}))],
        Some("session/new") => {
            let option = |id: &str, category: &str, value: &str, name: &str| {
                json!({"id": id, "name": id, "category": category, "type": "select",
                    "currentValue": value,
                    "options": [{"value": value, "name": name}, {"value": "other", "name": "Other"}]})
            };
            vec![answer(json!({"sessionId": SESSION_ID, "configOptions": [
                option("mode", "mode", "yolo", "YOLO"),
                option("model", "model", "opus", "Opus 5.6"),
                option("effort", "thought_level", "max", "Max")]}))]
        }
        Some("session/prompt") if message.to_string().contains("Push") => vec![
            tool("run", "cargo check -p gpui --tests", "execute", "completed"),
            tool("read", "Read 3.log", "read", "completed"),
            update(
                json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text",
                "text": "The macOS compile finished cleanly in about three minutes"}}),
            ),
            tool(
                "search",
                "Searched for core-graphics",
                "search",
                "completed",
            ),
            text("The build passed. I run the three checks again."),
            tool("check-1", "cargo fmt", "execute", "completed"),
            tool("check-2", "cargo clippy", "execute", "failed"),
            tool("check-3", "cargo test", "execute", "completed"),
            text("The branch is ready."),
            update(json!({"sessionUpdate": "plan", "entries": [
                {"content": "List the open pull requests", "priority": "medium",
                    "status": "completed"},
                {"content": "Read diffs, reviews and CI", "priority": "medium",
                    "status": "in_progress"},
                {"content": "Estimate the work for each", "priority": "medium",
                    "status": "pending"}]})),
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
        Some("session/prompt") if message.to_string().contains("Idle") => vec![
            text("Nothing runs now."),
            answer(json!({"stopReason": "end_turn"})),
        ],
        Some("session/prompt") => vec![
            update(json!({"sessionUpdate": "usage_update", "used": 76000, "size": 200000})),
            tool("run-1", "git status", "execute", "completed"),
            tool("run-2", "git log", "execute", "completed"),
            text(
                "The macOS build is queued for `127bf4fda5`. I put the workflow back and look \
                 at how the local compile ended.",
            ),
            tool("read", "Read 3.log", "read", "completed"),
            tool("run-3", "cargo check", "execute", "completed"),
            text(
                "The local macOS build passed without errors, and the tree of the pull request \
                 is the same as the merge commit. While the Ubuntu checks run on the final \
                 commit, I prepare a draft worktree for the three updates that are left.",
            ),
            tool("run-4", "git worktree add", "execute", "completed"),
            tool("run-5", "git switch", "execute", "completed"),
            text(
                "I change the versions in the draft worktree only: `cocoa`, `core-graphics` \
                 and `core-text` go together with the new revision of `zed-font-kit`, and \
                 `mach2` gets a check of its own.",
            ),
            edit(),
            tool("run-6", "cargo check", "execute", "in_progress"),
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
        PathBuf::from("/project"),
        code_window,
        cx,
    )
}

/// One more row for the sidebar, of a session whose turn still runs or has ended.
pub fn add_design_session(
    title: &str,
    running: bool,
    code_window: AnyWindowHandle,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    let launcher: Arc<dyn AgentLauncher> = if running {
        Arc::new(SilentLauncher)
    } else {
        Arc::new(ConversationLauncher {
            replies: replies_to,
        })
    };
    open_with(
        launcher,
        title,
        Vec::new(),
        PathBuf::from("/project"),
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
        PathBuf::from("/"),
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
        PathBuf::from("/"),
        code_window,
        cx,
    )
}

fn open_with(
    launcher: Arc<dyn AgentLauncher>,
    prompt: &str,
    pictures: Vec<Arc<Image>>,
    directory: PathBuf,
    code_window: AnyWindowHandle,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    open_agents_window(Vec::new(), Some(code_window), cx);
    let agents_window = agents_window_handle(cx).context("the agents window did not open")?;
    agents_window.update(cx, |this, window, cx| {
        this.services.launcher = launcher;
        // omp starts in its YOLO mode, which answers questions for permission itself.
        let harness = if prompt.contains("Push") {
            Harness::ClaudeCode
        } else {
            Harness::Omp
        };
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
            pictures.is_empty().then(|| prompt.to_string()),
            cx,
        );
        if !pictures.is_empty() {
            thread.update(cx, |thread, cx| {
                thread.attach_images(pictures);
                thread.send(prompt.to_string(), cx);
            });
        }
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
