//! Lets the benchmarks of `performance_checks` drive a whole agents window. Everything is as in
//! the app, except that the agent is a script instead of a program.

use anyhow::Result;
use async_trait::async_trait;
use chrono::Duration as Age;
use futures::{StreamExt as _, channel::mpsc};
use gpui::BackgroundExecutor;
use serde_json::{Value, json};

use super::*;
use acp::{AgentEvent, AgentTransport};
use thread::{
    ChangesState, ComputedDiff, FileDiff, FolderChangeSet, ThreadEntry, changed_files::CommitTarget,
};
use thread_view::composer::ComposerEvent;

const SESSION_ID: &str = "session";
/// The prompt the scripted agent works on until the session is closed.
const LONG_TASK: &str = "Work on it";
const FILES_IN_CONVERSATION: usize = 20;
const STORED_PROJECTS: usize = 20;
const FOLDER: &str = "/code/app";
const LONG_FILE: &str = "/code/app/src/long.rs";
const LONG_FILE_LINES: usize = 40_000;
const ANSWER: &str = "The function subtracted its arguments. `add(2, 3)` returns `5` now.\n\n\
    ```rust\nfn add(a: i64, b: i64) -> i64 {\n    a + b\n}\n```\n\n\
    | Input | Before | After |\n|---|---|---|\n| 2, 3 | -1 | 5 |\n| 0, 7 | -7 | 7 |\n\n\
    - The **tests** pass\n- Nothing else changed\n\n";

/// An agent that answers its prompts with a conversation of so many steps.
struct ScriptedLauncher {
    steps: usize,
}

impl AgentLauncher for ScriptedLauncher {
    fn launch(
        &self,
        _: &AgentCommand,
        _: &Path,
        executor: &BackgroundExecutor,
    ) -> Result<AgentTransport> {
        let (to_client, incoming) = mpsc::unbounded::<String>();
        let (outgoing, mut from_client) = mpsc::unbounded::<String>();
        let steps = self.steps;
        let agent = executor.spawn(async move {
            while let Some(line) = from_client.next().await {
                let Some(message) = serde_json::from_str::<Value>(&line).log_err() else {
                    continue;
                };
                for reply in replies_to(&message, steps) {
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

struct NoCommands;

#[async_trait]
impl CommandRunner for NoCommands {
    async fn run(&self, program: &str, _: &[&str], _: std::time::Duration) -> Result<String> {
        anyhow::bail!("{program} is not installed")
    }
}

fn replies_to(message: &Value, steps: usize) -> Vec<Value> {
    let answer = |result: Value| json!({"jsonrpc": "2.0", "id": message["id"], "result": result});
    match message["method"].as_str() {
        Some("initialize") => vec![answer(json!({"protocolVersion": 1}))],
        Some("session/new") => vec![answer(json!({"sessionId": SESSION_ID}))],
        Some("session/prompt") if message["params"]["prompt"][0]["text"] == LONG_TASK => Vec::new(),
        Some("session/prompt") => (0..steps)
            .flat_map(step)
            .map(session_update)
            .chain([answer(json!({"stopReason": "end_turn"}))])
            .collect(),
        _ => Vec::new(),
    }
}

fn session_update(update: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": "session/update",
        "params": {"sessionId": SESSION_ID, "update": update}})
}

fn step(index: usize) -> [Value; 5] {
    let path = format!("{FOLDER}/src/file_{}.rs", index % FILES_IN_CONVERSATION);
    [
        json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text",
            "text": format!("Step {index} needs the sum, so I read the function first.")}}),
        json!({"sessionUpdate": "tool_call", "toolCallId": format!("read-{index}"),
            "title": format!("Read {path}"), "kind": "read", "status": "completed",
            "locations": [{"path": &path}]}),
        edit(&path, index),
        json!({"sessionUpdate": "tool_call", "toolCallId": format!("run-{index}"),
            "title": "cargo test", "kind": "execute", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text",
                "text": "running 2 tests\ntest adds ... ok\ntest adds_zero ... ok\n".repeat(5)}}]}),
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": ANSWER}}),
    ]
}

fn edit_parts(index: usize) -> (String, String) {
    let body = (0..20)
        .map(|line| format!("    let value_{index}_{line} = compute({line});\n"))
        .collect::<String>();
    let new_text = format!("{body}    changed_{index}();\n");
    (body, new_text)
}

fn edit_update(path: &str, index: usize, old_text: &str, new_text: &str) -> Value {
    json!({"sessionUpdate": "tool_call", "toolCallId": format!("edit-{index}"),
        "title": format!("Edit {path}"), "kind": "edit", "status": "completed",
        "locations": [{"path": path}],
        "content": [{"type": "diff", "path": path, "oldText": old_text,
            "newText": new_text}]})
}

fn edit(path: &str, index: usize) -> Value {
    let (old_text, new_text) = edit_parts(index);
    edit_update(path, index, &old_text, &new_text)
}

/// An agents window with sessions whose agents have finished their first turn.
pub struct AgentsScenario {
    window: WindowHandle<AgentsWindow>,
    edits: usize,
    changes: Vec<ComputedDiff>,
    versions: Vec<usize>,
}

impl AgentsScenario {
    /// Opens the window. The agents of its sessions answer their first prompt in `steps` steps.
    pub fn open(app_state: Arc<AppState>, steps: usize, cx: &mut App) -> Result<Self> {
        let launcher = Arc::new(ScriptedLauncher { steps });
        let services = AgentsServices {
            commands: Arc::new(NoCommands),
            launcher,
            usage_environment: UsageEnvironment {
                home: PathBuf::from("/nonexistent"),
                claude_config_dir: None,
                codex_home: None,
                data_home: None,
                use_keychain: false,
            },
            search_path: Some(std::ffi::OsString::new()),
            git_binary: None,
        };
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::centered(size(px(1400.), px(900.)), cx)),
                ..Default::default()
            },
            |window, cx| {
                cx.new(|cx| AgentsWindow::new(app_state, services, Vec::new(), window, cx))
            },
        )?;
        window.update(cx, |_, window, _| window.activate_window())?;
        Ok(Self {
            window,
            edits: steps,
            changes: Vec::new(),
            versions: Vec::new(),
        })
    }

    /// Adds sessions of earlier runs, whose agents are not running.
    pub fn store_sessions(&self, count: usize, cx: &mut App) -> Result<()> {
        self.window.update(cx, |this, _, cx| {
            let now = Utc::now();
            this.store.update(cx, |store, cx| {
                for index in 0..count {
                    let project: Arc<Path> = Path::new(&format!(
                        "/code/company/project-{}",
                        index % STORED_PROJECTS
                    ))
                    .into();
                    let time = now - Age::minutes((index * 7919 % 100_000) as i64);
                    store.save(
                        ThreadMetadata {
                            id: ThreadId::new(),
                            session_id: format!("stored-{index}").into(),
                            harness: Harness::ClaudeCode,
                            title: Some(format!("Stored session {index}").into()),
                            title_override: None,
                            directory: project.to_path_buf(),
                            project,
                            branch: None,
                            is_linked_worktree: false,
                            created_at: time,
                            interacted_at: time,
                            archived: false,
                            choices: Vec::new(),
                            lines_added: index,
                            lines_removed: 0,
                            draft: None,
                        },
                        cx,
                    );
                }
            })
        })
    }

    fn put_change(&mut self, diff: ComputedDiff) {
        if let Some(index) = self
            .changes
            .iter()
            .position(|change| change.path() == diff.path())
        {
            self.changes[index] = diff;
            self.versions[index] += 1;
        } else {
            self.changes.push(diff);
            self.versions.push(1);
        }
    }

    fn folder_changes(&self) -> FolderChangeSet {
        let has_uncommitted_changes = !self.changes.is_empty();
        FolderChangeSet {
            diffs: self.changes.clone(),
            versions: self.versions.clone(),
            state: ChangesState::Read,
            commit_target: CommitTarget {
                state: ChangesState::Read,
                has_uncommitted_changes,
            },
        }
    }

    /// Starts a session and shows it.
    pub fn add_session(&self, cx: &mut App) -> Result<()> {
        self.window.update(cx, |this, window, cx| {
            let harness = Harness::Codex;
            let directory = PathBuf::from(FOLDER);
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
                Some("Fix the sum".to_string()),
                cx,
            );
            this.add_session(
                NewAgentSession {
                    harness,
                    project: directory.clone(),
                    directory,
                    branch: None,
                    is_linked_worktree: false,
                    thread,
                },
                window,
                cx,
            );
        })
    }

    pub fn show_session(&self, index: usize, cx: &mut App) -> Result<()> {
        self.window.update(cx, |this, window, cx| {
            let id = this.sessions.get(index).map(|session| session.id);
            this.activate_session(id, window, cx);
        })
    }

    /// Closes the shown session and forgets it.
    pub fn delete_shown_session(&self, cx: &mut App) -> Result<()> {
        self.window.update(cx, |this, window, cx| {
            if let Some(id) = this.active_session {
                this.remove_session(id, window, cx);
                this.store.update(cx, |store, cx| store.delete(id, cx));
            }
        })
    }

    /// Gives the agent of the shown session work that does not end.
    pub fn start_turn(&self, cx: &mut App) -> Result<()> {
        self.update_shown_thread(cx, |thread, cx| thread.send(LONG_TASK.to_string(), cx))
    }

    /// Has the agent of the shown session add `text` to its answer.
    pub fn stream(&self, text: &str, cx: &mut App) -> Result<()> {
        let update = json!({"sessionId": SESSION_ID, "update": {
            "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}});
        let event = AgentEvent::Update(Box::new(serde_json::from_value(update)?));
        self.update_shown_thread(cx, |thread, cx| {
            thread.handle_events(vec![event], cx);
        })
    }

    /// Has the agent of the shown session edit one of the files it edited before.
    pub fn edit_file(&mut self, cx: &mut App) -> Result<()> {
        let index = self.edits;
        let path = format!("{FOLDER}/src/file_{}.rs", index % FILES_IN_CONVERSATION);
        self.edits += 1;
        let (old_text, new_text) = edit_parts(index);
        let update = json!({"sessionId": SESSION_ID, "update":
            edit_update(&path, index, &old_text, &new_text)});
        self.put_change(ComputedDiff::new(FileDiff {
            path: PathBuf::from(&path),
            old_text: Some(old_text),
            new_text,
        }));
        let event = AgentEvent::Update(Box::new(serde_json::from_value(update)?));
        let changes = self.folder_changes();
        self.update_shown_changes(cx, event, changes)
    }

    /// Has the agent of the shown session change a line near each end of a long file. The other
    /// lines are all different, or with `is_repetitive` all the same.
    pub fn edit_long_file(&mut self, is_repetitive: bool, cx: &mut App) -> Result<()> {
        let line = |index: usize| match is_repetitive {
            true => "    }\n".to_string(),
            false => format!("    value_{index}();\n"),
        };
        let old_text = (0..LONG_FILE_LINES).map(line).collect::<String>();
        let new_text = (0..LONG_FILE_LINES)
            .map(|index| match index {
                10 => "    changed_first();\n".to_string(),
                _ if index == LONG_FILE_LINES - 10 => "    changed_last();\n".to_string(),
                _ => line(index),
            })
            .collect::<String>();
        let update = json!({"sessionId": SESSION_ID, "update": {
            "sessionUpdate": "tool_call", "toolCallId": "edit-long", "title": "Edit long.rs",
            "kind": "edit", "status": "completed", "locations": [{"path": LONG_FILE}],
            "content": [{"type": "diff", "path": LONG_FILE,
                "oldText": old_text.as_str(), "newText": new_text.as_str()}]}});
        self.put_change(ComputedDiff::new(FileDiff {
            path: PathBuf::from(LONG_FILE),
            old_text: Some(old_text),
            new_text,
        }));
        let event = AgentEvent::Update(Box::new(serde_json::from_value(update)?));
        let changes = self.folder_changes();
        self.update_shown_changes(cx, event, changes)
    }

    /// Opens the diff of the long file in the review.
    pub fn show_long_diff(&self, cx: &mut App) -> Result<()> {
        self.window.update(cx, |this, _, cx| {
            if let Some(session) = this.active_session() {
                let composer_area = session.view.read(cx).composer_area.clone();
                composer_area.update(cx, |_, cx| {
                    cx.emit(ComposerEvent::ShowChanges(Some(PathBuf::from(LONG_FILE))));
                });
            }
        })
    }

    pub fn type_in_composer(&self, text: &str, cx: &mut App) -> Result<()> {
        self.window.update(cx, |this, window, cx| {
            if let Some(session) = this.active_session() {
                let composer = session
                    .view
                    .read(cx)
                    .composer_area
                    .read(cx)
                    .composer()
                    .clone();
                composer.update(cx, |composer, cx| composer.handle_input(text, window, cx));
            }
        })
    }

    pub fn scroll(&self, distance: Pixels, cx: &mut App) -> Result<()> {
        self.window.update(cx, |this, _, cx| {
            if let Some(session) = this.active_session() {
                let timeline = session.view.read(cx).timeline.clone();
                timeline.update(cx, |timeline, cx| {
                    timeline.list.scroll_by(distance);
                    cx.notify();
                });
            }
        })
    }

    pub fn close(self, cx: &mut App) -> Result<()> {
        self.window
            .update(cx, |_, window, _| window.remove_window())
    }

    /// The rows of the shown conversation, the bytes of its answers and the changed files, to
    /// check that a scenario did all of its work.
    pub fn shown_work(&self, cx: &App) -> Result<(usize, usize, usize)> {
        self.window.read_with(cx, |this, cx| {
            let Some(session) = this.active_session() else {
                return (0, 0, 0);
            };
            let thread = session.thread.read(cx);
            let answer_bytes = thread
                .entries
                .iter()
                .map(|entry| match entry {
                    ThreadEntry::Assistant { markdown, .. } => markdown.read(cx).source().len(),
                    _ => 0,
                })
                .sum();
            (
                thread.entries.len(),
                answer_bytes,
                thread.changed_file_count(),
            )
        })
    }

    fn update_shown_changes(
        &self,
        cx: &mut App,
        event: AgentEvent,
        changes: FolderChangeSet,
    ) -> Result<()> {
        self.window.update(cx, |this, _, cx| {
            let Some(id) = this.active_session else {
                return;
            };
            if let Some(session) = this.session_mut(id) {
                let folder = session.directory.clone();
                session.followed.leave_unread(folder);
            }
            if let Some(session) = this.active_session() {
                session.thread.clone().update(cx, move |thread, cx| {
                    thread.handle_events(vec![event], cx);
                    thread.set_folder_changes(changes, cx);
                });
            }
        })
    }

    fn update_shown_thread(
        &self,
        cx: &mut App,
        update: impl FnOnce(&mut AgentThread, &mut Context<AgentThread>),
    ) -> Result<()> {
        self.window.update(cx, |this, _, cx| {
            if let Some(session) = this.active_session() {
                session.thread.clone().update(cx, update);
            }
        })
    }
}
