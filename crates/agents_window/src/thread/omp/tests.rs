use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Result, anyhow};
use futures::future::BoxFuture;
use gpui::{AppContext as _, Entity, SharedString, TestAppContext};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::{fixtures, *};
use crate::{
    acp::{
        AgentCommand,
        tests::{FakeAgentHandle, FakeLauncher, method},
    },
    harness::Harness,
    thread::{
        AgentThread, StartOptions, ThreadEntry, ThreadStatus,
        elicitation::{ElicitationResponse, FieldInput},
    },
};

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn session_id() -> String {
    fixture(fixtures::SESSION_NEW)["sessionId"]
        .as_str()
        .unwrap()
        .to_string()
}

/// An omp that answers setup with what omp 19.8.4 sent, and hands prompts and
/// every other message to `script`.
pub(crate) fn omp_agent(
    script: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE)),
            Some("session/new") => agent.respond(id, fixture(fixtures::SESSION_NEW)),
            _ => script(message, agent),
        }
    }))
}

pub(crate) fn start_omp(
    launcher: &Arc<FakeLauncher>,
    cx: &mut TestAppContext,
) -> Entity<AgentThread> {
    let launcher = launcher.clone();
    let thread = cx.new(|cx| {
        AgentThread::start(
            StartOptions {
                harness: Harness::Omp,
                command: AgentCommand {
                    program: PathBuf::from("omp"),
                    arguments: vec!["acp".to_string()],
                    environment: Vec::new(),
                },
                directory: PathBuf::from("/code/app"),
                model: None,
                client_version: "0.0.0".into(),
            },
            None,
            launcher,
            None,
            cx,
        )
    });
    cx.run_until_parked();
    thread
}

/// Sends the frames of a fixture as omp sent them, the `elicitation/create`
/// among them as a request with id `ask-1`.
fn replay(agent: &FakeAgentHandle, frames: &str) {
    let session = session_id();
    for frame in fixture(frames).as_array().unwrap() {
        match frame.get("elicitation") {
            Some(params) => {
                let mut params = params.clone();
                params["sessionId"] = json!(session);
                agent.ask("ask-1", "elicitation/create", params);
            }
            None => agent.update(&session, frame.clone()),
        }
    }
}

fn tool_views(thread: &AgentThread) -> Vec<(String, Option<String>)> {
    thread
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ThreadEntry::Tool(tool) => Some(tool_view(tool).map_or_else(
                || (format!("generic: {}", tool.title), None),
                |view| (view.label.to_string(), view.summary.map(|s| s.to_string())),
            )),
            _ => None,
        })
        .collect()
}

#[gpui::test]
async fn omps_tools_read_as_its_terminal_shows_them(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/prompt") {
            replay(agent, fixtures::TOOL_UPDATES);
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("go".into(), cx));
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(
            tool_views(thread),
            [
                ("$ echo hello && ls".into(), Some("took 1.24s".into())),
                ("Read README.md".into(), Some("4 lines".into())),
                ("Read README.md".into(), Some("lines 2-3".into())),
                ("Wrote notes.txt".into(), Some("2 lines".into())),
                ("generic: Edit readme".into(), None),
                (
                    "Searched for “hello”".into(),
                    Some("2 matches in 1 file".into())
                ),
                ("Found files matching *.md".into(), None),
                ("Updated the todo list".into(), None),
                (
                    "Searched the web for “rust gpui”".into(),
                    Some("failed".into())
                ),
                ("generic: Edit readme".into(), None),
                ("Found files matching *.md".into(), Some("1 file".into())),
                ("Updated the todo list".into(), None),
                ("Started Read code".into(), None),
                ("Asked you".into(), None),
                ("generic: Delegate".into(), None),
            ]
        );
        let tools = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Tool(tool) => Some(tool),
                _ => None,
            })
            .collect::<Vec<_>>();
        let bash = tool_view(tools[0]).unwrap();
        assert_eq!(
            bash.body,
            OmpToolBody::Command {
                command: "echo hello && ls".into(),
                output: Some("hello\nREADME.md".into()),
            }
        );
        let OmpToolBody::Lines(lines) = tool_view(tools[1]).unwrap().body else {
            panic!("read shows the file's lines");
        };
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[3].number, Some(4));
        assert_eq!(lines[3].text.as_ref(), "hello again");
        let OmpToolBody::Lines(hits) = tool_view(tools[5]).unwrap().body else {
            panic!("grep shows its hits");
        };
        assert_eq!(hits[1].text.as_ref(), "*1│hello world");
        assert_eq!(
            tool_view(tools[10]).unwrap().body,
            OmpToolBody::Files(vec!["README.md".into()])
        );
        // A failed call shows omp's error the way every agent's does.
        assert_eq!(tool_view(tools[6]).unwrap().body, OmpToolBody::Default);
        assert!(
            tools[6]
                .output
                .as_deref()
                .is_some_and(|output| output.contains("glob has no `i` argument"))
        );
        // The successful edit keeps its diff.
        assert_eq!(tools[9].diffs.len(), 1);

        // The ask waits on the user, as omp's terminal does.
        assert_eq!(thread.status, ThreadStatus::NeedsApproval);
        assert_eq!(thread.elicitations.len(), 1);
        let fields = thread.elicitations[0].fields();
        assert_eq!(fields.len(), 3);
        assert!(matches!(fields[0].input, FieldInput::Choice { .. }));
    });
}

#[gpui::test]
async fn answering_omps_ask_sends_the_form_back(cx: &mut TestAppContext) {
    let answers = Arc::new(Mutex::new(Vec::new()));
    let launcher = omp_agent({
        let answers = answers.clone();
        move |message, agent| {
            if method(message) == Some("session/prompt") {
                replay(agent, fixtures::TOOL_UPDATES);
            } else if message.get("method").is_none() && message["id"] == json!("ask-1") {
                answers.lock().push(message.clone());
            }
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("go".into(), cx));
    cx.run_until_parked();

    thread.update(cx, |thread, cx| {
        let form = thread.elicitations[0].clone();
        let content = form
            .content(
                &[
                    crate::thread::elicitation::FieldValue::Choice(Some("sqlite".into())),
                    crate::thread::elicitation::FieldValue::MultiChoice(vec!["auth".into()]),
                    crate::thread::elicitation::FieldValue::Text("Demo".into()),
                ],
                &[String::new(), String::new(), String::new()],
            )
            .unwrap();
        thread.answer_elicitation(&form.request_id, ElicitationResponse::Accept(content), cx);
    });
    cx.run_until_parked();

    assert_eq!(
        answers.lock().as_slice(),
        [json!({"jsonrpc": "2.0", "id": "ask-1", "result": {
            "action": "accept",
            "content": {"db": "sqlite", "features": ["auth"], "title": "Demo"},
        }})]
    );
    thread.read_with(cx, |thread, _| {
        assert!(thread.elicitations.is_empty());
        assert!(matches!(thread.status, ThreadStatus::Working { .. }));
    });
}

#[gpui::test]
async fn stopping_the_turn_cancels_an_open_form(cx: &mut TestAppContext) {
    let answers = Arc::new(Mutex::new(Vec::new()));
    let launcher = omp_agent({
        let answers = answers.clone();
        move |message, agent| match method(message) {
            Some("session/prompt") => {
                agent.ask(
                    "plan-1",
                    "elicitation/create",
                    json!({"mode": "form", "sessionId": session_id(), "message": "Approve plan?",
                        "requestedSchema": {"type": "object", "properties": {"value": {"type": "string",
                            "enum": ["Approve and execute", "Refine plan"]}}, "required": ["value"]}}),
                );
            }
            Some("session/cancel") => answers.lock().push(json!("cancel")),
            None if message["id"] == json!("plan-1") => {
                answers.lock().push(message["result"].clone())
            }
            _ => {}
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("plan it".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.elicitations[0].single_pick().is_some());
    });
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    assert_eq!(
        answers.lock().as_slice(),
        [json!({"action": "cancel"}), json!("cancel")]
    );
    thread.read_with(cx, |thread, _| assert!(thread.elicitations.is_empty()));
}

#[gpui::test]
async fn a_form_flint_cannot_show_is_answered_with_an_error(cx: &mut TestAppContext) {
    let replies = Arc::new(Mutex::new(Vec::new()));
    let launcher = omp_agent({
        let replies = replies.clone();
        move |message, agent| match method(message) {
            Some("session/prompt") => agent.ask(
                "odd-1",
                "elicitation/create",
                json!({"mode": "form", "sessionId": session_id(), "message": "?",
                    "requestedSchema": {"properties": {"blob": {"type": "object"}}}}),
            ),
            None if message["id"] == json!("odd-1") => replies.lock().push(message.clone()),
            _ => {}
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("go".into(), cx));
    cx.run_until_parked();
    let replies = replies.lock();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0]["error"]["code"], json!(-32602));
    thread.read_with(cx, |thread, _| {
        assert!(thread.elicitations.is_empty());
        assert!(matches!(thread.status, ThreadStatus::Working { .. }));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, is_error: true } if text.contains("cannot show")
        )));
    });
}

#[gpui::test]
async fn each_message_of_a_turn_gets_its_own_entry(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/prompt") {
            replay(agent, fixtures::TASK_UPDATES);
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("go".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let messages = thread
            .entries
            .iter()
            .filter(|entry| matches!(entry, ThreadEntry::Assistant { .. }))
            .count();
        let message_ids = fixture(fixtures::TASK_UPDATES)
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|update| update.get("messageId").and_then(Value::as_str))
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        assert_eq!(messages, message_ids);
        let task = thread
            .entries
            .iter()
            .find_map(|entry| match entry {
                ThreadEntry::Tool(tool) if tool.tool_name.as_deref() == Some("task") => Some(tool),
                _ => None,
            })
            .unwrap();
        let subagents = task.subagents();
        assert_eq!(
            subagents
                .iter()
                .map(|subagent| (subagent.id.as_ref(), subagent.model.as_deref()))
                .collect::<Vec<_>>(),
            [
                ("Scanner", Some("fakeco/fake-large")),
                ("Reader", Some("fakeco/fake-large"))
            ]
        );
        let todo = thread
            .entries
            .iter()
            .find_map(|entry| match entry {
                ThreadEntry::Tool(tool) if tool.tool_name.as_deref() == Some("todo") => Some(tool),
                _ => None,
            })
            .unwrap();
        let view = tool_view(todo).unwrap();
        assert_eq!(view.label.as_ref(), "Planned 3 tasks");
        assert_eq!(view.summary.as_deref(), Some("0/3 done"));
        let OmpToolBody::Todo(phases) = view.body else {
            panic!("todo shows its phases");
        };
        assert_eq!(phases[0].tasks[0].status, TodoStatus::InProgress);
        assert_eq!(phases[1].name.as_ref(), "Ship");
    });
}

#[test]
fn read_ranges_and_answers() {
    assert_eq!(
        split_range("src/main.rs:10-20"),
        ("src/main.rs", Some("10-20"))
    );
    assert_eq!(split_range("C:/code/main.rs"), ("C:/code/main.rs", None));
    assert_eq!(split_range("notes.txt"), ("notes.txt", None));
    let ask = ToolEntry {
        id: "a".into(),
        title: "Ask".into(),
        kind: agent_client_protocol_schema::v1::ToolKind::Other,
        status: ToolCallStatus::Completed,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_output: Some(json!({"details": {"answers": [
            {"name": "db", "question": "Which database?", "answer": "SQLite"},
            {"name": "n", "question": "How many?", "answer": 3}
        ]}})),
        raw_input: Some(json!({"html": "<form></form>"})),
        tool_name: Some("ask".into()),
    };
    assert_eq!(
        tool_view(&ask).unwrap().body,
        OmpToolBody::Answers(vec![
            Answer {
                question: "Which database?".into(),
                answer: "SQLite".into()
            },
            Answer {
                question: "How many?".into(),
                answer: "3".into()
            },
        ])
    );
    let unknown = ToolEntry {
        tool_name: Some("lsp".into()),
        ..ask.clone()
    };
    assert_eq!(tool_view(&unknown), None);
    let read_offset = ToolEntry {
        tool_name: Some("read".into()),
        raw_input: Some(json!({"path": "/code/app/src/lib.rs", "offset": 5, "limit": 10})),
        raw_output: None,
        status: ToolCallStatus::InProgress,
        ..ask
    };
    let view = tool_view(&read_offset).unwrap();
    assert_eq!(view.label.as_ref(), "Reading lib.rs");
    assert_eq!(view.summary.as_deref(), Some("lines 5-14"));
}

/// The front matter of omp 19.8.4's bundled `scout`, as `omp agents unpack`
/// writes it.
const SCOUT: &str = "---\nname: scout\ndescription: \"Fast scout for exploratory codebase research, rapid code analysis, and broad pattern searches; returns compressed context for handoff.\"\ntools:\n  - read\n  - find\n  - grep\n  - glob\n  - ast_grep\n  - web_search\nmodel:\n  - \"@smol\"\nthinkingLevel: medium\noutput:\n  properties:\n    summary:\n      metadata:\n        description: Brief summary of findings and conclusions\n      type: string\n---\n\nScout.\n";
const REVIEWER: &str = "---\nname: reviewer\ndescription: Code review specialist for quality/security analysis\ntools:\n  - read\nspawns:\n  - scout\nmodel:\n  - \"@slow\"\n---\n";
const PROJECT_SCOUT: &str = "---\nname: scout\nmodel: openai/gpt-5-mini\n---\n";

/// An omp command line that answers `config get` with `settings` and
/// remembers every call.
struct FakeOmpCli {
    settings: Mutex<serde_json::Map<String, Value>>,
    calls: Mutex<Vec<Vec<String>>>,
    fail_writes: bool,
    agent_files: Vec<(PathBuf, String, String)>,
}

impl FakeOmpCli {
    fn new(fail_writes: bool, project_agents: bool) -> Arc<Self> {
        let bundled = std::env::temp_dir().join("flint-omp-agents");
        let mut agent_files = vec![
            (
                bundled.clone(),
                "reviewer.md".to_string(),
                REVIEWER.to_string(),
            ),
            (bundled, "scout.md".to_string(), SCOUT.to_string()),
        ];
        if project_agents {
            agent_files.push((
                PathBuf::from("/code/app/.omp/agents"),
                "scout.md".to_string(),
                PROJECT_SCOUT.to_string(),
            ));
        }
        Arc::new(Self {
            settings: Mutex::new(
                json!({
                    "modelRoles": {"default": "fakeco/fake-large", "smol": "fakeco/fake-small", "slow": "otherco/other-pro:high"},
                    "task.agentModelOverrides": {},
                    "task.disabledAgents": [],
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
            calls: Mutex::new(Vec::new()),
            fail_writes,
            agent_files,
        })
    }
}

impl OmpCli for FakeOmpCli {
    fn run(&self, arguments: Vec<String>) -> BoxFuture<'static, Result<String>> {
        self.calls.lock().push(arguments.clone());
        let result = match arguments
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["config", "get", key, "--json"] => Ok(json!({
                "key": key,
                "value": self.settings.lock().get(*key).cloned().unwrap_or(Value::Null),
            })
            .to_string()),
            ["config", "set", _, _, "--json"] if self.fail_writes => {
                Err(anyhow!("Error: Invalid record JSON"))
            }
            ["config", "set", key, value, "--json"] => {
                let value: Value = serde_json::from_str(value).unwrap();
                self.settings.lock().insert(key.to_string(), value.clone());
                Ok(json!({"key": key, "value": value}).to_string())
            }
            ["agents", "unpack", ..] => Ok("{}".to_string()),
            other => Err(anyhow!("unexpected omp call {other:?}")),
        };
        Box::pin(async move { result })
    }

    fn read_agent_files(
        &self,
        directories: Vec<PathBuf>,
    ) -> BoxFuture<'static, Vec<(PathBuf, String, String)>> {
        let files = self
            .agent_files
            .iter()
            .filter(|(directory, _, _)| directories.contains(directory))
            .cloned()
            .collect();
        Box::pin(async move { files })
    }
}

fn thread_with_cli(
    cli: &Arc<FakeOmpCli>,
    launcher: &Arc<FakeLauncher>,
    cx: &mut TestAppContext,
) -> Entity<AgentThread> {
    let thread = start_omp(launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.set_omp_cli(cli.clone());
        thread.refresh_omp_config(cx);
    });
    cx.run_until_parked();
    thread
}

#[gpui::test]
async fn roles_and_agents_come_from_omps_settings(cx: &mut TestAppContext) {
    let set_models = Arc::new(Mutex::new(Vec::new()));
    let launcher = omp_agent({
        let set_models = set_models.clone();
        move |message, agent| {
            if method(message) == Some("session/set_config_option") {
                set_models.lock().push(message["params"]["value"].clone());
                agent.respond(
                    &message["id"],
                    json!({"configOptions": fixture(fixtures::SESSION_NEW)["configOptions"]}),
                );
            }
        }
    });
    let cli = FakeOmpCli::new(false, true);
    let thread = thread_with_cli(&cli, &launcher, cx);

    thread.read_with(cx, |thread, _| {
        let config = thread.omp.config.as_ref().unwrap();
        assert_eq!(config.role("slow"), Some("otherco/other-pro:high"));
        assert_eq!(
            config
                .agents
                .iter()
                .map(|agent| (agent.name.as_ref(), agent.source, config.agent_model(agent)))
                .collect::<Vec<_>>(),
            [
                (
                    "reviewer",
                    AgentSource::Bundled,
                    Some("otherco/other-pro:high".to_string())
                ),
                // The project's scout stands in for the bundled one.
                (
                    "scout",
                    AgentSource::Project,
                    Some("openai/gpt-5-mini".to_string())
                ),
            ]
        );
    });

    thread.update(cx, |thread, cx| {
        thread.set_model_role("smol", Some("otherco/other-pro:low".into()), cx);
        thread.set_model_role("slow", None, cx);
        thread.set_agent_model("reviewer", Some("fakeco/fake-small".into()), cx);
        thread.set_agent_enabled("scout", false, cx);
        thread.set_model_role("default", Some("fakeco/fake-small:high".into()), cx);
    });
    cx.run_until_parked();

    let settings = cli.settings.lock().clone();
    assert_eq!(
        settings["modelRoles"],
        json!({"default": "fakeco/fake-small:high", "smol": "otherco/other-pro:low"})
    );
    assert_eq!(
        settings["task.agentModelOverrides"],
        json!({"reviewer": "fakeco/fake-small"})
    );
    assert_eq!(settings["task.disabledAgents"], json!(["scout"]));
    // Picking the default role switches this session too, without the level,
    // which the thinking option carries.
    assert_eq!(set_models.lock().as_slice(), [json!("fakeco/fake-small")]);
    thread.read_with(cx, |thread, _| {
        let config = thread.omp.config.as_ref().unwrap();
        let reviewer = config
            .agents
            .iter()
            .find(|agent| agent.name == "reviewer")
            .unwrap();
        assert_eq!(
            config.agent_model(reviewer).as_deref(),
            Some("fakeco/fake-small")
        );
    });
}

#[gpui::test]
async fn a_setting_omp_refuses_is_shown_and_read_again(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let cli = FakeOmpCli::new(true, false);
    let thread = thread_with_cli(&cli, &launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.set_model_role("smol", Some("broken".into()), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.omp.error.as_deref(),
            Some("Could not save modelRoles: Error: Invalid record JSON")
        );
        assert_eq!(
            thread.omp.config.as_ref().unwrap().role("smol"),
            Some("fakeco/fake-small"),
            "what omp kept is shown again"
        );
    });
    let gets = cli
        .calls
        .lock()
        .iter()
        .filter(|call| call.get(1).map(String::as_str) == Some("get"))
        .count();
    assert_eq!(gets, 6, "the settings were read twice");
}

#[gpui::test]
async fn forking_goes_on_in_the_copy(cx: &mut TestAppContext) {
    let forks = Arc::new(Mutex::new(Vec::new()));
    let launcher = omp_agent({
        let forks = forks.clone();
        move |message, agent| match method(message) {
            Some("session/fork") => {
                forks.lock().push(message["params"].clone());
                agent.respond(&message["id"], fixture(fixtures::SESSION_FORK));
            }
            Some("session/prompt") => {
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}))
            }
            _ => {}
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/fork".into(), cx));
    cx.run_until_parked();
    assert_eq!(
        forks.lock().as_slice(),
        [json!({"sessionId": session_id(), "cwd": "/code/app", "mcpServers": []})]
    );
    let fork_id = fixture(fixtures::SESSION_FORK)["sessionId"]
        .as_str()
        .unwrap()
        .to_string();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.session_id(), Some(fork_id.as_str()));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, is_error: false } if text.starts_with("Forked")
        )));
    });
    thread.update(cx, |thread, cx| thread.send("next".into(), cx));
    cx.run_until_parked();
    let prompt_session = launcher
        .agent()
        .received
        .lock()
        .iter()
        .rev()
        .find(|message| method(message) == Some("session/prompt"))
        .map(|message| message["params"]["sessionId"].clone());
    assert_eq!(prompt_session, Some(json!(fork_id)));
}

#[gpui::test]
async fn a_failed_fork_keeps_the_session(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/fork") {
            agent.fail(&message["id"], "Session not found");
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.fork_session(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.session_id(), Some(session_id().as_str()));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, is_error: true } if text.contains("Could not fork")
        )));
    });
}

#[gpui::test]
async fn terminal_only_commands_lead_to_omps_terminal(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| match method(message) {
        Some("session/close") => agent.respond(&message["id"], json!({})),
        Some("session/load") => {
            agent.update(
                &session_id(),
                json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Done in the terminal"}}),
            );
            agent.respond(&message["id"], fixture(fixtures::SESSION_NEW));
        }
        _ => {}
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| {
        assert!(thread.commands.iter().any(|command| command.name == "tree"));
        assert!(thread.commands.iter().any(|command| command.name == "fork"));
        thread.send("/tree".into(), cx);
    });
    cx.run_until_parked();
    let prompts = launcher
        .agent()
        .received_methods()
        .into_iter()
        .filter(|method| method == "session/prompt")
        .count();
    assert_eq!(prompts, 0, "omp's ACP server cannot run /tree");
    let command_line = thread.update(cx, |thread, cx| {
        assert_eq!(thread.omp.wants_terminal.as_deref(), Some("tree"));
        thread.continue_in_terminal(cx)
    });
    assert_eq!(
        command_line,
        Some(vec![
            "omp".to_string(),
            "--resume".to_string(),
            session_id()
        ])
    );
    cx.run_until_parked();
    assert!(
        launcher
            .agent()
            .received_methods()
            .contains(&"session/close".to_string())
    );
    thread.update(cx, |thread, cx| {
        assert!(thread.omp.in_terminal);
        thread.pick_up_from_terminal(cx);
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.in_terminal);
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Assistant { text, .. } if text == "Done in the terminal"
        )));
    });
}

#[test]
fn the_terminal_opens_with_omp_resuming_the_session() {
    let command_line = vec![
        "omp".to_string(),
        "--resume".to_string(),
        "01a2".to_string(),
    ];
    let directory = Path::new("/code/my app");
    assert_eq!(
        terminal_command(
            None,
            Some(PathBuf::from("/usr/bin/ghostty")),
            directory,
            &command_line,
            false
        ),
        (
            "/usr/bin/ghostty".to_string(),
            vec![
                "--working-directory=/code/my app",
                "-e",
                "omp",
                "--resume",
                "01a2"
            ]
            .into_iter()
            .map(String::from)
            .collect()
        )
    );
    assert_eq!(
        terminal_command(None, None, directory, &command_line, false).1,
        ["-e", "omp", "--resume", "01a2"]
    );
    assert_eq!(
        terminal_command(
            Some(PathBuf::from("/Applications/Ghostty.app")),
            None,
            directory,
            &command_line,
            true
        ),
        (
            "open".to_string(),
            vec![
                "-na",
                "/Applications/Ghostty.app",
                "--args",
                "--working-directory=/code/my app",
                "-e",
                "omp",
                "--resume",
                "01a2"
            ]
            .into_iter()
            .map(String::from)
            .collect()
        )
    );
    let (program, arguments) = terminal_command(None, None, directory, &command_line, true);
    assert_eq!(program, "osascript");
    assert_eq!(
        arguments[1],
        "tell application \"Terminal\" to do script \"cd '/code/my app' && omp --resume 01a2\""
    );
}

#[test]
fn agent_files_and_role_levels() {
    let scout = parse_agent_file(SCOUT, AgentSource::Bundled).unwrap();
    assert_eq!(scout.name.as_ref(), "scout");
    assert_eq!(scout.models, vec![SharedString::from("@smol")]);
    assert_eq!(scout.thinking.as_deref(), Some("medium"));
    assert!(scout.description.unwrap().starts_with("Fast scout"));
    let inline = parse_agent_file(
        "---\nname: x\nmodel: [\"@slow\", openai/gpt-5]\n---\n",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(
        inline.models,
        vec![SharedString::from("@slow"), "openai/gpt-5".into()]
    );
    assert_eq!(parse_agent_file("no front matter", AgentSource::User), None);
    assert_eq!(
        parse_agent_file("---\ndescription: nameless\n---\n", AgentSource::User),
        None
    );
    assert_eq!(
        split_thinking("otherco/other-pro:high"),
        ("otherco/other-pro", Some("high"))
    );
    assert_eq!(
        split_thinking("ollama/llama3:8b"),
        ("ollama/llama3:8b", None)
    );
}

#[gpui::test]
async fn a_url_form_closes_when_the_agent_says_it_is_done(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/prompt") {
            agent.ask(
                "url-1",
                "elicitation/create",
                json!({"mode": "url", "sessionId": session_id(), "elicitationId": "sign-in",
                    "url": "https://example.com/device", "message": "Sign in to the MCP server"}),
            );
            agent.send(json!({"jsonrpc": "2.0", "method": "elicitation/complete", "params": {"elicitationId": "sign-in"}}));
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("go".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.elicitations.is_empty());
        assert!(matches!(thread.status, ThreadStatus::Working { .. }));
    });
}

#[gpui::test]
async fn builtin_command_reports_are_told_apart_from_answers(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/prompt") {
            let text = message["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let reply = if text == "/context" {
                "Context window: 200000 tokens (5% used)\n  System prompt    [░░░░] 1%  2859 tokens"
            } else {
                "An answer"
            };
            agent.update(
                &session_id(),
                json!({"sessionUpdate": "agent_message_chunk", "messageId": text,
                "content": {"type": "text", "text": reply}}),
            );
            agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/context".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("explain".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let reports = thread
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| matches!(entry, ThreadEntry::Assistant { .. }))
            .map(|(index, _)| is_command_report(&thread.entries, index))
            .collect::<Vec<_>>();
        assert_eq!(reports, [true, false]);
    });
}

#[gpui::test]
async fn flint_offers_omp_forms_so_ask_and_plan_approval_work(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    start_omp(&launcher, cx);
    let initialize = launcher
        .agent()
        .received
        .lock()
        .iter()
        .find(|message| method(message) == Some("initialize"))
        .cloned()
        .unwrap();
    // omp's AskTool.createIf and plan approval need `elicitation.form`;
    // MCP sign-ins and Codex's device login need `elicitation.url`.
    assert_eq!(
        initialize["params"]["clientCapabilities"]["elicitation"],
        json!({"form": {}, "url": {}})
    );
}

#[gpui::test]
async fn extensions_list_and_switch_by_provider(cx: &mut TestAppContext) {
    let disabled = Arc::new(Mutex::new(false));
    let toggles = Arc::new(Mutex::new(Vec::new()));
    let launcher = omp_agent({
        let toggles = toggles.clone();
        move |message, agent| match method(message) {
            Some("_omp/extensions") => {
                let mut response = fixture(fixtures::EXTENSIONS);
                if *disabled.lock() {
                    for extension in response["extensions"].as_array_mut().unwrap() {
                        extension["state"] = json!("disabled");
                    }
                }
                agent.respond(&message["id"], response);
            }
            Some("_omp/extensions/toggle") => {
                toggles.lock().push(message["params"].clone());
                *disabled.lock() = message["params"]["enabled"] == json!(false);
                agent.respond(&message["id"], json!({"enabled": !*disabled.lock()}));
            }
            _ => {}
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.refresh_omp_extensions(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let extensions = thread.omp.extensions.as_ref().unwrap();
        assert_eq!(extensions.len(), 2);
        assert_eq!(extensions[0].kind.as_ref(), "rule");
        assert_eq!(extensions[0].provider_name.as_ref(), "Builtin Defaults");
        assert_eq!(extensions[0].state.as_ref(), "active");
    });
    thread.update(cx, |thread, cx| {
        thread.toggle_omp_provider("builtin-defaults", false, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        toggles.lock().as_slice(),
        [json!({"providerId": "builtin-defaults", "enabled": false})]
    );
    thread.read_with(cx, |thread, _| {
        assert!(
            thread
                .omp
                .extensions
                .as_ref()
                .unwrap()
                .iter()
                .all(|extension| extension.state == "disabled"),
            "the list is read again after the switch"
        );
    });
}

#[gpui::test]
async fn omps_past_sessions_list_for_resume(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/list") {
            agent.respond(&message["id"], fixture(fixtures::SESSION_LIST));
        }
    });
    let thread = start_omp(&launcher, cx);
    let sessions = thread.update(cx, |thread, cx| {
        assert!(thread.can_resume());
        thread.list_sessions(cx)
    });
    let sessions = sessions.await.unwrap();
    let listed = fixture(fixtures::SESSION_LIST)["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|session| session["sessionId"] != json!(session_id()))
        .count();
    assert_eq!(sessions.len(), listed);
    assert!(
        sessions
            .iter()
            .all(|session| session.cwd == Path::new("/code/app"))
    );
}

fn prompt_texts(launcher: &Arc<FakeLauncher>) -> Vec<String> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/prompt"))
        .map(|message| {
            message["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

fn count_requests(launcher: &Arc<FakeLauncher>, name: &str) -> usize {
    launcher
        .agent()
        .received_methods()
        .into_iter()
        .filter(|method| method == name)
        .count()
}

#[test]
fn omps_local_commands_are_listed_once_and_apart_from_its_reports() {
    let names = FLINT_RUN_COMMANDS
        .iter()
        .chain(TERMINAL_ONLY_COMMANDS)
        .map(|(name, _)| *name)
        .collect::<Vec<_>>();
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(
        unique.len(),
        names.len(),
        "a name is listed twice: {names:?}"
    );
    for name in &names {
        assert!(
            !REPORT_COMMANDS.contains(name),
            "/{name} cannot both run in Flint and be omp's report"
        );
        assert!(!name.starts_with('/') && !name.contains(char::is_whitespace));
    }
    let commands = local_commands();
    assert_eq!(commands.len(), names.len());
    for command in &commands {
        let runs_in_flint = FLINT_RUN_COMMANDS
            .iter()
            .any(|(name, _)| command.name == *name);
        assert_eq!(
            !command.description.ends_with("(in omp's terminal)"),
            runs_in_flint,
            "{}",
            command.name
        );
    }
}

#[gpui::test]
async fn new_and_clear_start_a_fresh_omp_session(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| match method(message) {
        Some("session/prompt") => agent.respond(&message["id"], json!({"stopReason": "end_turn"})),
        Some("session/close") => agent.respond(&message["id"], json!({})),
        _ => {}
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("hello".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("/new".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/new"), 2);
    thread.read_with(cx, |thread, _| {
        assert!(thread.entries.is_empty(), "the transcript starts over");
        assert_eq!(thread.status, ThreadStatus::Idle);
    });

    thread.update(cx, |thread, cx| thread.send("again".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.send("  /clear everything  ".into(), cx)
    });
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/new"), 3);
    thread.read_with(cx, |thread, _| assert!(thread.entries.is_empty()));

    thread.update(cx, |thread, cx| thread.send("/newer".into(), cx));
    cx.run_until_parked();
    assert_eq!(
        prompt_texts(&launcher),
        ["hello", "again", "/newer"],
        "only the exact names are Flint's"
    );
    assert_eq!(count_requests(&launcher, "session/new"), 3);
}

#[gpui::test]
async fn omps_session_commands_wait_for_the_turn(cx: &mut TestAppContext) {
    // The turn never ends.
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("work".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        assert!(thread.status.is_running());
        thread.send("/fork".into(), cx);
        thread.send("/new".into(), cx);
    });
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/fork"), 0);
    assert_eq!(count_requests(&launcher, "session/new"), 1);
    assert_eq!(prompt_texts(&launcher), ["work"]);
    thread.read_with(cx, |thread, _| {
        let notices = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Notice { text, .. } => Some(text.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            notices,
            [
                "Stop the running turn before forking the session.",
                "Stop the running turn before starting a new conversation."
            ]
        );
        assert_eq!(thread.session_id(), Some(session_id().as_str()));
    });
}

#[gpui::test]
async fn a_command_omps_server_lists_goes_to_omp(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/prompt") {
            agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
        }
    });
    let thread = start_omp(&launcher, cx);
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "available_commands_update", "availableCommands": [
            {"name": "tree", "description": "omp's own tree"},
        ]}),
    );
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        let tree = thread
            .commands
            .iter()
            .filter(|command| command.name == "tree")
            .collect::<Vec<_>>();
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].description.as_ref(), "omp's own tree");
        thread.send("/tree".into(), cx);
    });
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["/tree"]);
    thread.read_with(cx, |thread, _| assert_eq!(thread.omp.wants_terminal, None));
}

#[gpui::test]
async fn other_harnesses_leave_omps_commands_to_their_agent(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/prompt") {
            agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
        }
    });
    let thread = cx.new(|cx| {
        AgentThread::start(
            StartOptions {
                harness: Harness::Codex,
                command: AgentCommand {
                    program: PathBuf::from("codex-acp"),
                    arguments: Vec::new(),
                    environment: Vec::new(),
                },
                directory: PathBuf::from("/code/app"),
                model: None,
                client_version: "0.0.0".into(),
            },
            None,
            launcher.clone(),
            None,
            cx,
        )
    });
    cx.run_until_parked();
    for command in ["/tree", "/fork", "/settings"] {
        thread.update(cx, |thread, cx| thread.send(command.into(), cx));
        cx.run_until_parked();
    }
    assert_eq!(prompt_texts(&launcher), ["/tree", "/fork", "/settings"]);
    assert_eq!(count_requests(&launcher, "session/fork"), 0);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.omp.wants_terminal, None);
        assert!(!thread.commands.iter().any(|command| command.name == "tree"));
    });
}

#[gpui::test]
async fn roles_wait_for_omps_settings_to_load(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let cli = FakeOmpCli::new(false, false);
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.set_omp_cli(cli.clone());
        thread.set_model_role("default", Some("fakeco/fake-small".into()), cx);
        thread.set_agent_model("scout", Some("fakeco/fake-small".into()), cx);
        thread.set_agent_enabled("scout", false, cx);
    });
    cx.run_until_parked();
    assert!(
        cli.calls.lock().is_empty(),
        "nothing is written over settings Flint has not read"
    );
    assert_eq!(count_requests(&launcher, "session/set_config_option"), 0);
}

#[gpui::test]
async fn the_default_role_without_a_session_model_is_only_saved(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let cli = FakeOmpCli::new(false, false);
    let thread = thread_with_cli(&cli, &launcher, cx);
    thread.update(cx, |thread, cx| {
        thread
            .options
            .retain(|option| option.category != crate::thread::OptionCategory::Model);
        thread.set_model_role("default", Some("otherco/other-pro:high".into()), cx);
        thread.set_agent_model("scout", Some("otherco/other-pro".into()), cx);
    });
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.set_agent_model("scout", None, cx));
    cx.run_until_parked();
    let settings = cli.settings.lock().clone();
    assert_eq!(
        settings["modelRoles"]["default"],
        json!("otherco/other-pro:high")
    );
    assert_eq!(
        settings["task.agentModelOverrides"],
        json!({}),
        "a cleared override is removed, not kept empty"
    );
    assert_eq!(count_requests(&launcher, "session/set_config_option"), 0);
}

#[test]
fn agent_models_read_roles_through_and_fall_back() {
    let agent = |name: &str, models: &[&str]| TaskAgent {
        name: name.to_string().into(),
        description: None,
        models: models
            .iter()
            .map(|model| SharedString::from(model.to_string()))
            .collect(),
        thinking: None,
        source: AgentSource::User,
    };
    let roles = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(role, model)| (role.to_string(), json!(model)))
            .collect::<serde_json::Map<_, _>>()
    };
    let config = OmpConfig {
        roles: roles(&[
            ("default", "fakeco/fake-large"),
            ("smol", "fakeco/fake-small"),
        ]),
        agent_models: roles(&[("fixer", "@smol"), ("writer", "otherco/other-pro")]),
        disabled_agents: Vec::new(),
        agents: Vec::new(),
    };
    assert_eq!(
        config
            .agent_model(&agent("scout", &["@missing", "openai/gpt-5"]))
            .as_deref(),
        Some("fakeco/fake-large"),
        "a role omp does not know runs on the default role"
    );
    assert_eq!(
        config
            .agent_model(&agent("fixer", &["openai/gpt-5"]))
            .as_deref(),
        Some("fakeco/fake-small"),
        "the override wins and is read through its role"
    );
    assert_eq!(
        config.agent_model(&agent("writer", &["@smol"])).as_deref(),
        Some("otherco/other-pro")
    );
    assert_eq!(
        config.agent_model(&agent("plain", &[])),
        None,
        "no model means the session's own"
    );
    assert_eq!(
        config
            .agent_model(&agent("local", &["ollama/llama3:8b"]))
            .as_deref(),
        Some("ollama/llama3:8b")
    );

    let without_default = OmpConfig {
        roles: roles(&[("smol", "fakeco/fake-small")]),
        ..config
    };
    assert_eq!(
        without_default.agent_model(&agent("scout", &["@slow"])),
        None,
        "neither the role nor a default: the session's model"
    );
    assert_eq!(
        split_thinking("fakeco/fake:auto"),
        ("fakeco/fake", Some("auto"))
    );
    assert_eq!(split_thinking("no-provider"), ("no-provider", None));
    assert_eq!(split_thinking(""), ("", None));
}
