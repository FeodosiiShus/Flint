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
    open_with_conversation_in(PathBuf::from("/"), code_window, cx)
}

pub fn open_with_conversation_in(
    directory: PathBuf,
    code_window: AnyWindowHandle,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    open_with(
        Arc::new(ConversationLauncher),
        "Fix the sum and run the tests",
        Vec::new(),
        directory,
        code_window,
        cx,
    )
}

fn open_with(
    launcher: Arc<dyn AgentLauncher>,
    prompt: &str,
    arguments: Vec<String>,
    directory: PathBuf,
    code_window: AnyWindowHandle,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    open_agents_window(Vec::new(), Some(code_window), cx);
    let agents_window = agents_window_handle(cx).context("the agents window did not open")?;
    agents_window.update(cx, |this, window, cx| {
        this.services.launcher = launcher;
        let harness = Harness::Omp;
        let thread = this.start_thread(
            StartOptions {
                harness,
                command: AgentCommand {
                    program: PathBuf::from(harness.program()),
                    arguments,
                    environment: Vec::new(),
                },
                directory: directory.clone(),
                model: None,
                effort: None,
                mode: None,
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

/// An agent that gives its session a title, sends `updates` and keeps working.
struct DesignLauncher {
    session: &'static str,
    title: &'static str,
    /// Notifications of the session, and requests of the agent, which have a `method`.
    updates: Vec<Value>,
    ends_turn: bool,
}

impl AgentLauncher for DesignLauncher {
    fn launch(
        &self,
        _: &AgentCommand,
        _: &Path,
        executor: &BackgroundExecutor,
    ) -> anyhow::Result<AgentTransport> {
        let (to_client, incoming) = mpsc::unbounded::<String>();
        let (outgoing, mut from_client) = mpsc::unbounded::<String>();
        let session = self.session;
        let ends_turn = self.ends_turn;
        let updates =
            std::iter::once(json!({"sessionUpdate": "session_info_update", "title": self.title}))
                .chain(self.updates.iter().cloned())
                .collect::<Vec<_>>();
        let agent = executor.spawn(async move {
            while let Some(line) = from_client.next().await {
                let Some(message) = serde_json::from_str::<Value>(&line).log_err() else {
                    continue;
                };
                let answer = |result: Value| {
                    json!({"jsonrpc": "2.0", "id": message["id"], "result": result})
                };
                let replies = match message["method"].as_str() {
                    Some("initialize") => vec![answer(json!({"protocolVersion": 1}))],
                    Some("session/new") => vec![answer(json!({"sessionId": session}))],
                    Some("session/prompt") => updates
                        .iter()
                        .map(|update| {
                            if update.get("method").is_some() {
                                return update.clone();
                            }
                            json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {"sessionId": session, "update": update},
                            })
                        })
                        .chain(ends_turn.then(|| answer(json!({"stopReason": "end_turn"}))))
                        .collect(),
                    _ => Vec::new(),
                };
                for reply in replies {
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

fn says(text: &str) -> Value {
    json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}})
}

fn runs(id: &str, title: &str, kind: &str, status: &str) -> Value {
    json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": title,
        "kind": kind, "status": status})
}

fn design_conversation() -> Vec<Value> {
    vec![
        runs("1", "git status", "execute", "completed"),
        runs("2", "gh pr view 40", "execute", "completed"),
        says(
            "The macOS build is queued for `127bf4fda5`. I put the workflow back and look at \
             how the local compile ended.",
        ),
        runs("3", "Read build.log", "read", "completed"),
        runs("4", "tail build.log", "execute", "completed"),
        says(
            "The local macOS build passed without errors, and the tree of the pull request is \
             the same as the merge commit. While the Ubuntu checks run on the final commit, I \
             prepare a draft worktree for the three updates that are left.",
        ),
        runs("5", "git worktree add", "execute", "completed"),
        runs("6", "cargo update", "execute", "completed"),
        says(
            "I change the versions in the draft worktree only: `cocoa`, `core-graphics` and \
             `core-text` go together with the new revision of `zed-font-kit`, and `mach2` gets \
             a check of its own.",
        ),
        json!({"sessionUpdate": "tool_call", "toolCallId": "7", "title": "Edit Cargo.toml",
            "kind": "edit", "status": "completed", "locations": [{"path": "Cargo.toml"}],
            "content": [{"type": "diff", "path": "/project/Cargo.toml",
                "oldText": "cocoa = \"=0.26.0\"\ncore-graphics = \"=0.24.0\"\ncore-text = \"=21.0.0\"\n",
                "newText": "cocoa = \"=0.26.1\"\ncore-graphics = \"=0.25.0\"\ncore-text = \"=22.0.0\"\n"}]}),
        runs("8", "cargo check", "execute", "in_progress"),
    ]
}

impl AgentsWindow {
    /// The design pictures show every agent as installed, so none of them is faded.
    fn find_every_harness(&mut self, cx: &mut Context<Self>) {
        // A search still running would replace what is set here.
        self._detect_harnesses = Task::ready(());
        self.installed = Harness::ALL
            .iter()
            .map(|harness| {
                let command = AgentCommand {
                    program: PathBuf::from(harness.program()),
                    arguments: Vec::new(),
                    environment: Vec::new(),
                };
                (*harness, Some(command))
            })
            .collect();
        self.harnesses_detected = true;
        self.harnesses_searched_at = Some(cx.background_executor().now());
        cx.notify();
    }
}

/// Opens the Agents window with the sessions and the conversation of its design pictures
/// (`design/conversation.webp`), with made-up data.
pub fn open_design_conversation(
    code_window: AnyWindowHandle,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    open_agents_window(Vec::new(), Some(code_window), cx);
    let agents_window = agents_window_handle(cx).context("the agents window did not open")?;
    agents_window.update(cx, |this, _, cx| this.find_every_harness(cx))?;
    let prompt = "See what else in the repo we can prepare and update\n\
        https://github.com/example/project/pull/40";
    let sessions = [
        (Harness::Omp, "/project", "Pull latest main", "pull"),
        (Harness::Omp, "/project", "Fix agents window issues", "fix"),
        (Harness::Omp, "/project", "Review repo updates", prompt),
        (
            Harness::Omp,
            "/project",
            "Agents window redesign",
            "redesign",
        ),
        (
            Harness::KiroCli,
            "/another project",
            "General coding assistance",
            "help",
        ),
    ];
    let mut review = None;
    for (harness, directory, title, message) in sessions {
        let is_review = message == prompt;
        let launcher = Arc::new(DesignLauncher {
            session: title,
            title,
            updates: if is_review {
                design_conversation()
            } else {
                Vec::new()
            },
            ends_turn: false,
        });
        let id = agents_window.update(cx, |this, window, cx| {
            this.services.launcher = launcher;
            let directory = PathBuf::from(directory);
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
                    mode: None,
                    client_version: String::new(),
                },
                Some(message.to_string()),
                cx,
            );
            let id = ThreadId::new();
            this.insert_session(
                id,
                SessionHistory::new(),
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
            id
        })?;
        if is_review {
            review = Some(id);
        }
    }
    agents_window.update(cx, |this, window, cx| {
        this.activate_session(review, window, cx)
    })?;
    Ok(agents_window.into())
}

/// Opens the Agents window on one made-up session of omp that has sent `updates`, for the
/// pictures of the parts of the design sheets.
pub fn open_design_parts(
    updates: Vec<Value>,
    ends_turn: bool,
    code_window: AnyWindowHandle,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    open_with(
        Arc::new(DesignLauncher {
            session: "parts",
            title: "Review repo updates",
            updates,
            ends_turn,
        }),
        "See what else we can prepare",
        // Without this omp runs every command unasked, and no question would show.
        vec!["--approval-mode=write".into()],
        PathBuf::from("/"),
        code_window,
        cx,
    )
}
