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

fn omp_tool(
    name: &str,
    status: ToolCallStatus,
    input: Value,
    raw_output: Option<Value>,
) -> ToolEntry {
    ToolEntry {
        id: "t".into(),
        title: "Title".into(),
        kind: agent_client_protocol_schema::v1::ToolKind::Other,
        status,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_output,
        raw_input: Some(input),
        tool_name: Some(name.to_string().into()),
    }
}

fn done(name: &str, input: Value, raw_output: Value) -> OmpTool {
    tool_view(&omp_tool(
        name,
        ToolCallStatus::Completed,
        input,
        Some(raw_output),
    ))
    .unwrap()
}

fn running(name: &str, input: Value) -> OmpTool {
    tool_view(&omp_tool(name, ToolCallStatus::InProgress, input, None)).unwrap()
}

fn label_and_summary(view: &OmpTool) -> (&str, Option<&str>) {
    (view.label.as_ref(), view.summary.as_deref())
}

fn lines(texts: &[(Option<u64>, &str)]) -> OmpToolBody {
    OmpToolBody::Lines(
        texts
            .iter()
            .map(|(number, text)| NumberedLine {
                number: *number,
                text: text.to_string().into(),
            })
            .collect(),
    )
}

#[test]
fn file_names_are_the_last_part_of_a_path() {
    let cases = [
        ("src/main.rs", "main.rs"),
        ("/abs/path/lib.rs", "lib.rs"),
        ("C:\\code\\app\\main.rs", "main.rs"),
        ("mixed/sep\\file.txt", "file.txt"),
        ("dir/", "dir"),
        ("dir///", "dir"),
        ("plain", "plain"),
        ("", ""),
        ("/", "/"),
        ("папка/файл.rs", "файл.rs"),
    ];
    for (path, name) in cases {
        assert_eq!(file_name(path), name, "{path}");
    }
}

#[test]
fn counts_take_the_singular_only_for_one() {
    assert_eq!(plural(0, "line", "lines"), "0 lines");
    assert_eq!(plural(1, "line", "lines"), "1 line");
    assert_eq!(plural(2, "line", "lines"), "2 lines");
    assert_eq!(plural(u64::MAX, "x", "xs"), format!("{} xs", u64::MAX));
}

#[test]
fn read_ranges_need_a_file_and_digits() {
    let cases = [
        ("a.rs:10", ("a.rs", Some("10"))),
        ("a.rs:10-20", ("a.rs", Some("10-20"))),
        ("a.rs:+5", ("a.rs", Some("+5"))),
        ("a.rs:", ("a.rs:", None)),
        (":10", (":10", None)),
        ("a.rs:x", ("a.rs:x", None)),
        ("a.rs:1:2", ("a.rs:1", Some("2"))),
        ("C:\\code\\a.rs", ("C:\\code\\a.rs", None)),
        ("", ("", None)),
        ("файл.rs:3", ("файл.rs", Some("3"))),
    ];
    for (path, expected) in cases {
        assert_eq!(split_range(path), expected, "{path}");
    }
}

#[test]
fn result_text_joins_text_blocks_and_drops_timing_notes() {
    let tool = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({"command": "ls"}),
        Some(json!({"content": [
            {"type": "text", "text": "a\n[took 1.2s]"},
            {"type": "image", "data": "x"},
            {"type": "text", "text": "b\n\n"}
        ]})),
    );
    assert_eq!(result_text(&tool).as_deref(), Some("a\nb"));
}

#[test]
fn result_text_keeps_lines_that_only_look_like_timing_notes() {
    let tool = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({}),
        Some(
            json!({"content": [{"type": "text", "text": "[took a break\n  [took 1s]\n[took 2s] extra"}]}),
        ),
    );
    assert_eq!(
        result_text(&tool).as_deref(),
        Some("[took a break\n  [took 1s]\n[took 2s] extra")
    );
}

#[test]
fn result_text_falls_back_to_the_shown_output() {
    let mut tool = omp_tool("bash", ToolCallStatus::Completed, json!({}), None);
    tool.output = Some("shown".into());
    assert_eq!(result_text(&tool).as_deref(), Some("shown"));
    tool.raw_output = Some(json!({"content": "not a list"}));
    assert_eq!(result_text(&tool).as_deref(), Some("shown"));
}

#[test]
fn result_text_that_is_only_timing_or_blank_is_none() {
    let tool = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({}),
        Some(json!({"content": [{"type": "text", "text": "[took 3ms]\n  \n"}]})),
    );
    assert_eq!(result_text(&tool), None);
    let empty = omp_tool("bash", ToolCallStatus::Completed, json!({}), None);
    assert_eq!(result_text(&empty), None);
}

#[test]
fn tools_without_a_name_or_input_read_as_any_agents() {
    let mut nameless = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({"command": "ls"}),
        None,
    );
    nameless.tool_name = None;
    assert_eq!(tool_view(&nameless), None);
    let no_command = omp_tool("bash", ToolCallStatus::Completed, json!({}), None);
    assert_eq!(tool_view(&no_command), None);
    let mut no_input = omp_tool("read", ToolCallStatus::Completed, json!({}), None);
    no_input.raw_input = None;
    assert_eq!(tool_view(&no_input), None);
}

#[test]
fn edit_and_task_read_as_any_agents() {
    for name in ["edit", "task", "lsp", "Bash", ""] {
        let tool = omp_tool(
            name,
            ToolCallStatus::Completed,
            json!({"command": "x", "path": "a"}),
            None,
        );
        assert_eq!(tool_view(&tool), None, "{name}");
    }
}

#[test]
fn bash_shows_the_first_line_of_its_command() {
    let view = running("bash", json!({"command": "  cargo test \\\n  --all  "}));
    assert_eq!(label_and_summary(&view), ("$ cargo test \\", None));
    assert_eq!(
        view.body,
        OmpToolBody::Command {
            command: "cargo test \\\n  --all".into(),
            output: None
        }
    );
}

#[test]
fn bash_with_an_empty_command_shows_the_prompt_alone() {
    let view = running("bash", json!({"command": "   "}));
    assert_eq!(view.label.as_ref(), "$ ");
}

#[test]
fn bash_says_how_long_it_took_once_done() {
    let took = |milliseconds: f64| {
        done(
            "bash",
            json!({"command": "ls"}),
            json!({"details": {"wallTimeMs": milliseconds}}),
        )
        .summary
        .map(|summary| summary.to_string())
    };
    assert_eq!(took(0.).as_deref(), Some("took 0ms"));
    assert_eq!(took(42.4).as_deref(), Some("took 42ms"));
    assert_eq!(took(999.).as_deref(), Some("took 999ms"));
    assert_eq!(took(1000.).as_deref(), Some("took 1.00s"));
    assert_eq!(took(12_346.).as_deref(), Some("took 12.35s"));
}

#[test]
fn bash_never_says_it_took_a_thousand_milliseconds() {
    let summary = done(
        "bash",
        json!({"command": "ls"}),
        json!({"details": {"wallTimeMs": 999.7}}),
    )
    .summary;
    assert_eq!(summary.as_deref(), Some("took 1.00s"));
}

#[test]
fn a_running_command_has_no_time_yet() {
    let tool = omp_tool(
        "bash",
        ToolCallStatus::InProgress,
        json!({"command": "ls"}),
        Some(json!({"details": {"wallTimeMs": 500}})),
    );
    assert_eq!(tool_view(&tool).unwrap().summary, None);
}

#[test]
fn bash_shows_a_failing_exit_code() {
    let view = done(
        "bash",
        json!({"command": "false"}),
        json!({"details": {"wallTimeMs": 5, "exitCode": 1}}),
    );
    assert_eq!(view.summary.as_deref(), Some("took 5ms · exit 1"));
    let signal = done(
        "bash",
        json!({"command": "x"}),
        json!({"details": {"exitCode": -9}}),
    );
    assert_eq!(signal.summary.as_deref(), Some("exit -9"));
    let success = done(
        "bash",
        json!({"command": "true"}),
        json!({"details": {"exitCode": 0}}),
    );
    assert_eq!(success.summary, None);
}

#[test]
fn bash_shows_its_output_without_timing_notes() {
    let view = done(
        "bash",
        json!({"command": "echo hi"}),
        json!({"content": [{"type": "text", "text": "hi\n[took 4ms]"}]}),
    );
    assert_eq!(
        view.body,
        OmpToolBody::Command {
            command: "echo hi".into(),
            output: Some("hi".into())
        }
    );
}

#[test]
fn a_failed_tool_shows_the_error_like_any_agent() {
    let tool = omp_tool(
        "bash",
        ToolCallStatus::Failed,
        json!({"command": "boom"}),
        Some(json!({"details": {"exitCode": 2}, "content": [{"type": "text", "text": "err"}]})),
    );
    let view = tool_view(&tool).unwrap();
    assert_eq!(view.label.as_ref(), "$ boom");
    assert_eq!(view.summary.as_deref(), Some("exit 2"));
    assert_eq!(view.body, OmpToolBody::Default);
}

#[test]
fn read_names_the_file_in_the_present_then_past_tense() {
    assert_eq!(
        running("read", json!({"path": "/a/b/c.rs"})).label.as_ref(),
        "Reading c.rs"
    );
    assert_eq!(
        done("read", json!({"path": "/a/b/c.rs"}), json!({}))
            .label
            .as_ref(),
        "Read c.rs"
    );
}

#[test]
fn read_names_the_range_in_the_path() {
    let view = running(
        "read",
        json!({"path": "src/lib.rs:10-20", "offset": 1, "limit": 2}),
    );
    assert_eq!(
        label_and_summary(&view),
        ("Reading lib.rs", Some("lines 10-20"))
    );
}

#[test]
fn read_names_the_range_from_offset_and_limit() {
    assert_eq!(
        running("read", json!({"path": "a.rs", "offset": 1, "limit": 1}))
            .summary
            .as_deref(),
        Some("lines 1-1")
    );
    assert_eq!(
        running("read", json!({"path": "a.rs", "offset": 30}))
            .summary
            .as_deref(),
        Some("from line 30")
    );
    assert_eq!(
        running("read", json!({"path": "a.rs", "limit": 30})).summary,
        None,
        "a limit without an offset names no range"
    );
    assert_eq!(
        running(
            "read",
            json!({"path": "a.rs", "offset": u64::MAX, "limit": 10})
        )
        .summary
        .as_deref(),
        Some(format!("lines {}-{}", u64::MAX, u64::MAX - 1).as_str()),
        "huge ranges saturate instead of overflowing"
    );
}

#[test]
fn read_falls_back_to_the_files_length() {
    let view = done(
        "read",
        json!({"path": "a.rs"}),
        json!({"details": {"totalLines": 1}}),
    );
    assert_eq!(view.summary.as_deref(), Some("1 line"));
    let longer = done(
        "read",
        json!({"path": "a.rs"}),
        json!({"details": {"totalLines": 250}}),
    );
    assert_eq!(longer.summary.as_deref(), Some("250 lines"));
}

#[test]
fn read_numbers_its_lines_from_the_given_numbers() {
    let view = done(
        "read",
        json!({"path": "a.rs"}),
        json!({"details": {"displayContent": {"text": "one\ntwo\nthree", "lineNumbers": [5, 9]}}}),
    );
    assert_eq!(
        view.body,
        lines(&[(Some(5), "one"), (Some(9), "two"), (None, "three")])
    );
}

#[test]
fn read_numbers_its_lines_from_the_start_line() {
    let view = done(
        "read",
        json!({"path": "a.rs"}),
        json!({"details": {"displayContent": {"text": "x\ny", "startLine": 41}}}),
    );
    assert_eq!(view.body, lines(&[(Some(41), "x"), (Some(42), "y")]));
}

#[test]
fn read_without_numbers_shows_bare_lines() {
    let view = done(
        "read",
        json!({"path": "a.rs"}),
        json!({"details": {"displayContent": {"text": "x"}}}),
    );
    assert_eq!(view.body, lines(&[(None, "x")]));
    let nothing = done("read", json!({"path": "a.rs"}), json!({"details": {}}));
    assert_eq!(nothing.body, OmpToolBody::Default);
}

#[test]
fn write_counts_and_numbers_the_lines_it_wrote() {
    let view = done(
        "write",
        json!({"path": "dir/new.txt", "content": "a\nb\n"}),
        json!({}),
    );
    assert_eq!(label_and_summary(&view), ("Wrote new.txt", Some("2 lines")));
    assert_eq!(view.body, lines(&[(Some(1), "a"), (Some(2), "b")]));
}

#[test]
fn write_of_an_empty_file_has_no_lines() {
    let view = running("write", json!({"path": "empty.txt", "content": ""}));
    assert_eq!(
        label_and_summary(&view),
        ("Writing empty.txt", Some("0 lines"))
    );
    assert_eq!(view.body, OmpToolBody::Lines(Vec::new()));
}

#[test]
fn write_without_content_shows_only_the_file() {
    let view = running("write", json!({"path": "a.txt"}));
    assert_eq!(label_and_summary(&view), ("Writing a.txt", None));
    assert_eq!(view.body, OmpToolBody::Default);
}

#[test]
fn grep_quotes_its_pattern_and_scope() {
    assert_eq!(
        running("grep", json!({"pattern": "fn main"}))
            .label
            .as_ref(),
        "Searching for “fn main”"
    );
    assert_eq!(
        running("grep", json!({"pattern": "x", "path": "."}))
            .label
            .as_ref(),
        "Searching for “x”",
        "the working folder goes unsaid"
    );
    assert_eq!(
        done(
            "ast_grep",
            json!({"pattern": "x", "path": "src"}),
            json!({})
        )
        .label
        .as_ref(),
        "Searched for “x” in src"
    );
}

#[test]
fn grep_counts_matches_and_files() {
    let summary = |details: Value| {
        done("grep", json!({"pattern": "x"}), json!({"details": details}))
            .summary
            .map(|summary| summary.to_string())
    };
    assert_eq!(
        summary(json!({"matchCount": 0, "fileCount": 3})).as_deref(),
        Some("no matches")
    );
    assert_eq!(
        summary(json!({"matchCount": 1, "fileCount": 1})).as_deref(),
        Some("1 match in 1 file")
    );
    assert_eq!(
        summary(json!({"matchCount": 5, "fileCount": 2})).as_deref(),
        Some("5 matches in 2 files")
    );
    assert_eq!(
        summary(json!({"matchCount": 5})).as_deref(),
        Some("5 matches")
    );
    assert_eq!(summary(json!({"fileCount": 2})), None);
    assert_eq!(summary(json!({})), None);
}

#[test]
fn grep_shows_its_display_content_or_result() {
    let shown = done(
        "grep",
        json!({"pattern": "x"}),
        json!({"details": {"displayContent": "a.rs:1: x\nb.rs:2: x"}}),
    );
    assert_eq!(
        shown.body,
        lines(&[(None, "a.rs:1: x"), (None, "b.rs:2: x")])
    );
    let from_result = done(
        "grep",
        json!({"pattern": "x"}),
        json!({"content": [{"type": "text", "text": "c.rs:3: x"}]}),
    );
    assert_eq!(from_result.body, lines(&[(None, "c.rs:3: x")]));
    let nothing = done("grep", json!({"pattern": "x"}), json!({}));
    assert_eq!(nothing.body, OmpToolBody::Default);
}

#[test]
fn grep_needs_a_pattern() {
    let tool = omp_tool(
        "grep",
        ToolCallStatus::Completed,
        json!({"path": "src"}),
        None,
    );
    assert_eq!(tool_view(&tool), None);
}

#[test]
fn glob_lists_the_files_it_found() {
    let view = done(
        "glob",
        json!({"pattern": "**/*.rs"}),
        json!({"details": {"files": ["a.rs", 3, "b/c.rs"]}}),
    );
    assert_eq!(
        label_and_summary(&view),
        ("Found files matching **/*.rs", Some("2 files"))
    );
    assert_eq!(
        view.body,
        OmpToolBody::Files(vec!["a.rs".into(), "b/c.rs".into()])
    );
}

#[test]
fn glob_prefers_the_path_and_the_reported_count() {
    let view = done(
        "find",
        json!({"path": "src/**", "pattern": "ignored"}),
        json!({"details": {"files": ["a"], "fileCount": 1}}),
    );
    assert_eq!(
        label_and_summary(&view),
        ("Found files matching src/**", Some("1 file"))
    );
    let running_view = running("find", json!({"pattern": "*.md"}));
    assert_eq!(
        label_and_summary(&running_view),
        ("Finding files matching *.md", None)
    );
    assert_eq!(running_view.body, OmpToolBody::Default);
}

#[test]
fn glob_needs_a_path_or_pattern() {
    let tool = omp_tool("glob", ToolCallStatus::Completed, json!({}), None);
    assert_eq!(tool_view(&tool), None);
}

fn todo_output(phases: Value) -> Value {
    json!({"details": {"phases": phases}})
}

#[test]
fn todo_phases_read_every_status() {
    let phase = todo_phase(&json!({"name": "Build", "tasks": [
        {"content": "a", "status": "pending"},
        {"content": "b", "status": "in_progress"},
        {"content": "c", "status": "completed"},
        {"content": "d", "status": "done"},
        {"content": "e", "status": "abandoned"},
        {"content": "f", "status": "dropped"},
        {"content": "g", "status": "weird"},
        {"content": "h"},
        {"status": "completed"}
    ]}))
    .unwrap();
    assert_eq!(phase.name.as_ref(), "Build");
    assert_eq!(
        phase
            .tasks
            .iter()
            .map(|task| task.status)
            .collect::<Vec<_>>(),
        [
            TodoStatus::Pending,
            TodoStatus::InProgress,
            TodoStatus::Completed,
            TodoStatus::Completed,
            TodoStatus::Abandoned,
            TodoStatus::Abandoned,
            TodoStatus::Pending,
            TodoStatus::Pending,
        ]
    );
}

#[test]
fn todo_phases_need_a_name_and_tasks() {
    assert_eq!(todo_phase(&json!({"tasks": []})), None);
    assert_eq!(todo_phase(&json!({"name": "x"})), None);
    assert_eq!(todo_phase(&json!({"name": "x", "tasks": {}})), None);
    assert_eq!(
        todo_phase(&json!({"name": "x", "tasks": []})).map(|phase| phase.tasks.len()),
        Some(0)
    );
}

#[test]
fn todo_labels_follow_the_operation() {
    let label =
        |input: Value, phases: Value| done("todo", input, todo_output(phases)).label.to_string();
    let two_tasks = json!([{"name": "P", "tasks": [{"content": "a", "status": "completed"}, {"content": "b"}]}]);
    assert_eq!(
        label(json!({"op": "init"}), two_tasks.clone()),
        "Planned 2 tasks"
    );
    assert_eq!(
        label(json!({"op": "init"}), json!([])),
        "Updated the todo list"
    );
    assert_eq!(
        label(json!({"op": "start", "task": "a"}), two_tasks.clone()),
        "Started a"
    );
    assert_eq!(
        label(json!({"op": "done", "task": "a"}), two_tasks.clone()),
        "Finished a"
    );
    assert_eq!(
        label(json!({"op": "drop", "task": "a"}), two_tasks.clone()),
        "Dropped a"
    );
    assert_eq!(
        label(json!({"op": "rm", "task": "a"}), two_tasks.clone()),
        "Dropped a"
    );
    assert_eq!(
        label(json!({"op": "append"}), two_tasks.clone()),
        "Added to the todo list"
    );
    assert_eq!(
        label(json!({"op": "start"}), two_tasks.clone()),
        "Updated the todo list"
    );
    assert_eq!(label(json!({}), two_tasks), "Updated the todo list");
}

#[test]
fn todo_counts_what_is_done() {
    let view = done(
        "todo",
        json!({"op": "done", "task": "a"}),
        todo_output(json!([
            {"name": "One", "tasks": [{"content": "a", "status": "completed"}, {"content": "b"}]},
            {"name": "Two", "tasks": [{"content": "c", "status": "done"}]}
        ])),
    );
    assert_eq!(view.summary.as_deref(), Some("2/3 done"));
    assert!(matches!(&view.body, OmpToolBody::Todo(phases) if phases.len() == 2));
}

#[test]
fn an_empty_todo_list_has_no_summary_or_body() {
    let view = done("todo", json!({"op": "init"}), json!({}));
    assert_eq!(view.summary, None);
    assert_eq!(view.body, OmpToolBody::Default);
}

#[test]
fn ask_reads_the_answers_given() {
    let view = done(
        "ask",
        json!({}),
        json!({"details": {"answers": [
            {"name": "db", "answer": "pg"},
            {"question": "Flags?", "answer": ["a", "b"]},
            {"question": "On?", "answer": true},
            {"question": "Missing answer"},
            {"answer": "no question"},
            {"question": 5, "answer": "numeric question"}
        ]}}),
    );
    assert_eq!(view.label.as_ref(), "Asked you");
    assert_eq!(
        view.body,
        OmpToolBody::Answers(vec![
            Answer {
                question: "db".into(),
                answer: "pg".into()
            },
            Answer {
                question: "Flags?".into(),
                answer: "[\"a\",\"b\"]".into()
            },
            Answer {
                question: "On?".into(),
                answer: "true".into()
            },
        ])
    );
}

#[test]
fn ask_without_answers_shows_the_form_like_any_agent() {
    assert_eq!(running("ask", json!({})).label.as_ref(), "Asking you");
    assert_eq!(running("ask", json!({})).body, OmpToolBody::Default);
    let empty = done("ask", json!({}), json!({"details": {"answers": []}}));
    assert_eq!(empty.body, OmpToolBody::Default);
}

#[test]
fn web_search_lists_its_sources_and_provider() {
    let view = done(
        "web_search",
        json!({"query": "rust 2024"}),
        json!({"details": {"response": {"provider": "exa", "sources": [
            {"title": "Rust", "url": "https://rust-lang.org"},
            {"url": "https://untitled.example"},
            {"title": "No url"}
        ]}}}),
    );
    assert_eq!(
        label_and_summary(&view),
        ("Searched the web for “rust 2024”", Some("2 sources · exa"))
    );
    assert_eq!(
        view.body,
        OmpToolBody::Sources(vec![
            Source {
                title: "Rust".into(),
                url: "https://rust-lang.org".into()
            },
            Source {
                title: "".into(),
                url: "https://untitled.example".into()
            },
        ])
    );
}

#[test]
fn web_search_says_when_it_failed() {
    let view = done(
        "web_search",
        json!({"query": "x"}),
        json!({"details": {"error": "rate limited", "response": {"provider": "exa"}}}),
    );
    assert_eq!(view.summary.as_deref(), Some("failed"));
}

#[test]
fn web_search_without_a_provider_or_sources_has_no_summary() {
    let view = running("web_search", json!({"query": "x"}));
    assert_eq!(
        label_and_summary(&view),
        ("Searching the web for “x”", None)
    );
    assert_eq!(view.body, OmpToolBody::Default);
    let one = done(
        "web_search",
        json!({"query": "x"}),
        json!({"details": {"response": {"provider": "p", "sources": [{"url": "u"}]}}}),
    );
    assert_eq!(one.summary.as_deref(), Some("1 source · p"));
}

#[test]
fn a_failed_web_search_shows_no_sources() {
    let tool = omp_tool(
        "web_search",
        ToolCallStatus::Failed,
        json!({"query": "x"}),
        Some(json!({"details": {"response": {"sources": [{"url": "u"}]}}})),
    );
    assert_eq!(tool_view(&tool).unwrap().body, OmpToolBody::Default);
}

#[test]
fn fetch_names_the_url() {
    assert_eq!(
        running("fetch", json!({"url": "https://a.example/x?y=1"}))
            .label
            .as_ref(),
        "Fetching https://a.example/x?y=1"
    );
    assert_eq!(
        done("web_fetch", json!({"url": "https://a.example"}), json!({}))
            .label
            .as_ref(),
        "Fetched https://a.example"
    );
    let no_url = omp_tool("fetch", ToolCallStatus::Completed, json!({}), None);
    assert_eq!(tool_view(&no_url), None);
}

#[test]
fn pending_tools_read_in_the_present_tense() {
    let tool = omp_tool(
        "read",
        ToolCallStatus::Pending,
        json!({"path": "a.rs"}),
        None,
    );
    assert_eq!(tool_view(&tool).unwrap().label.as_ref(), "Reading a.rs");
}

#[test]
fn thinking_levels_split_off_only_when_omp_knows_them() {
    let cases = [
        ("a/b:off", ("a/b", Some("off"))),
        ("a/b:minimal", ("a/b", Some("minimal"))),
        ("a/b:xhigh", ("a/b", Some("xhigh"))),
        ("a/b:auto", ("a/b", Some("auto"))),
        ("a/b:HIGH", ("a/b:HIGH", None)),
        ("a/b:", ("a/b:", None)),
        ("a/b", ("a/b", None)),
        ("", ("", None)),
        (":high", ("", Some("high"))),
        ("ollama/qwen:7b:low", ("ollama/qwen:7b", Some("low"))),
    ];
    for (model, expected) in cases {
        assert_eq!(split_thinking(model), expected, "{model}");
    }
}

#[test]
fn roles_list_the_default_first_and_name_each_once() {
    assert_eq!(ROLES.first().map(|role| role.id), Some("default"));
    let mut ids = ROLES.iter().map(|role| role.id).collect::<Vec<_>>();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), ROLES.len());
    assert!(ROLES.iter().all(|role| !role.name.is_empty()));
}

fn agent(name: &str, models: &[&str]) -> TaskAgent {
    TaskAgent {
        name: name.to_string().into(),
        description: None,
        models: models
            .iter()
            .map(|model| model.to_string().into())
            .collect(),
        thinking: None,
        source: AgentSource::Bundled,
    }
}

fn config(roles: Value, overrides: Value) -> OmpConfig {
    OmpConfig {
        roles: roles.as_object().cloned().unwrap_or_default(),
        agent_models: overrides.as_object().cloned().unwrap_or_default(),
        ..OmpConfig::default()
    }
}

#[test]
fn an_agent_runs_on_its_override_first() {
    let config = config(json!({}), json!({"scout": "x/override"}));
    assert_eq!(
        config.agent_model(&agent("scout", &["y/file"])).as_deref(),
        Some("x/override")
    );
}

#[test]
fn an_agent_runs_on_the_first_model_its_file_names() {
    let config = config(json!({}), json!({}));
    assert_eq!(
        config
            .agent_model(&agent("a", &["y/one", "y/two"]))
            .as_deref(),
        Some("y/one")
    );
    assert_eq!(
        config.agent_model(&agent("a", &[])),
        None,
        "the session's model"
    );
}

#[test]
fn an_agents_role_is_read_through_the_roles() {
    let config = config(json!({"smol": "x/small", "default": "x/large"}), json!({}));
    assert_eq!(
        config.agent_model(&agent("a", &["@smol"])).as_deref(),
        Some("x/small")
    );
    assert_eq!(
        config.agent_model(&agent("a", &["@slow"])).as_deref(),
        Some("x/large"),
        "an unset role falls back to the default"
    );
    let no_default = self::config(json!({}), json!({}));
    assert_eq!(no_default.agent_model(&agent("a", &["@slow"])), None);
}

#[test]
fn an_override_may_name_a_role_too() {
    let config = config(json!({"slow": "x/pro"}), json!({"a": "@slow"}));
    assert_eq!(
        config.agent_model(&agent("a", &["y/file"])).as_deref(),
        Some("x/pro")
    );
}

#[test]
fn settings_that_are_not_text_are_unset() {
    let config = config(json!({"default": 5}), json!({"a": ["x"]}));
    assert_eq!(config.role("default"), None);
    assert_eq!(config.agent_override("a"), None);
    assert_eq!(config.role("missing"), None);
}

#[test]
fn config_values_are_read_from_omps_json() {
    assert_eq!(
        config_value("{\"key\": \"k\", \"value\": {\"a\": 1}}").unwrap(),
        json!({"a": 1})
    );
    assert_eq!(config_value("  {\"key\": \"k\"}\n").unwrap(), Value::Null);
    assert_eq!(config_value("{\"value\": null}").unwrap(), Value::Null);
    assert!(config_value("").is_err());
    assert!(config_value("Error: no such key").is_err());
}

#[test]
fn extensions_need_an_id_a_name_and_a_provider() {
    let extensions = parse_extensions(&json!({"extensions": [
        {"id": "a", "name": "A", "source": {"provider": "p"}},
        {"name": "No id", "source": {"provider": "p"}},
        {"id": "b", "source": {"provider": "p"}},
        {"id": "c", "name": "C"},
        {"id": "d", "name": "D", "source": {}},
        {"id": "  ", "name": "Blank id", "source": {"provider": "p"}}
    ]}));
    assert_eq!(
        extensions
            .iter()
            .map(|extension| extension.id.as_ref())
            .collect::<Vec<_>>(),
        ["a"]
    );
}

#[test]
fn extensions_read_their_display_name_and_defaults() {
    let extensions = parse_extensions(&json!({"extensions": [
        {"id": " x ", "name": "plain", "displayName": " Shown ", "kind": "skill",
         "description": " Does things ", "state": "disabled",
         "source": {"provider": "claude", "providerName": "Claude Code"}},
        {"id": "y", "name": "y-name", "displayName": "  ", "source": {"provider": "omp"}}
    ]}));
    assert_eq!(
        extensions[0],
        OmpExtension {
            id: "x".into(),
            kind: "skill".into(),
            name: "Shown".into(),
            description: Some("Does things".into()),
            provider: "claude".into(),
            provider_name: "Claude Code".into(),
            state: "disabled".into(),
        }
    );
    assert_eq!(extensions[1].name.as_ref(), "y-name");
    assert_eq!(extensions[1].kind.as_ref(), "");
    assert_eq!(extensions[1].provider_name.as_ref(), "omp");
    assert_eq!(extensions[1].state.as_ref(), "active");
    assert_eq!(extensions[1].description, None);
}

#[test]
fn a_response_without_extensions_lists_none() {
    assert!(parse_extensions(&json!({})).is_empty());
    assert!(parse_extensions(&json!({"extensions": {}})).is_empty());
    assert!(parse_extensions(&json!(null)).is_empty());
    assert!(parse_extensions(&json!({"extensions": [1, "x", null]})).is_empty());
}

#[test]
fn agent_files_need_front_matter_and_a_name() {
    assert_eq!(parse_agent_file("", AgentSource::User), None);
    assert_eq!(parse_agent_file("name: x", AgentSource::User), None);
    assert_eq!(
        parse_agent_file("---\nname:\n---\n", AgentSource::User),
        None
    );
    assert_eq!(
        parse_agent_file("---\nname: \"\"\n---\n", AgentSource::User),
        None
    );
    assert!(parse_agent_file("  ---  \nname: x\n---", AgentSource::User).is_some());
}

#[test]
fn agent_files_keep_their_source() {
    for source in [
        AgentSource::Bundled,
        AgentSource::User,
        AgentSource::Project,
    ] {
        assert_eq!(
            parse_agent_file("---\nname: x\n---\n", source).map(|agent| agent.source),
            Some(source)
        );
    }
}

#[test]
fn agent_file_values_are_unquoted() {
    let agent = parse_agent_file(
        "---\nname: 'single'\ndescription: \"double: with colon\"\nthinkingLevel: high\n---\n",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(agent.name.as_ref(), "single");
    assert_eq!(agent.description.as_deref(), Some("double: with colon"));
    assert_eq!(agent.thinking.as_deref(), Some("high"));
}

#[test]
fn agent_file_quotes_must_match_to_be_removed() {
    let agent = parse_agent_file("---\nname: \"half\n---\n", AgentSource::User).unwrap();
    assert_eq!(agent.name.as_ref(), "\"half");
}

#[test]
fn agent_files_read_only_the_front_matter() {
    let agent = parse_agent_file(
        "---\nname: x\n---\ndescription: in the body\nmodel: body/model\n",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(agent.description, None);
    assert!(agent.models.is_empty());
}

#[test]
fn agent_files_take_windows_line_endings() {
    let agent = parse_agent_file(
        "---\r\nname: win\r\nmodel: a/b\r\n---\r\n",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(agent.name.as_ref(), "win");
    assert_eq!(agent.models, vec![SharedString::from("a/b")]);
}

#[test]
fn agent_file_models_may_be_one_a_list_or_inline() {
    let models = |text: &str| {
        parse_agent_file(text, AgentSource::User)
            .unwrap()
            .models
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(models("---\nname: x\nmodel: a/b\n---"), ["a/b"]);
    assert_eq!(models("---\nname: x\nmodel: a/b, c/d\n---"), ["a/b", "c/d"]);
    assert_eq!(
        models("---\nname: x\nmodel: ['a/b', \"c/d\", ]\n---"),
        ["a/b", "c/d"]
    );
    assert_eq!(models("---\nname: x\nmodel: []\n---"), Vec::<String>::new());
    assert_eq!(
        models("---\nname: x\nmodel:\n  - a/b\n  - \"@smol\"\n---"),
        ["a/b", "@smol"]
    );
    assert_eq!(models("---\nname: x\n---"), Vec::<String>::new());
}

#[test]
fn agent_file_lists_may_sit_at_the_left_margin() {
    let agent = parse_agent_file(
        "---\nname: x\nmodel:\n- a/b\n- \"@smol\"\nthinkingLevel: low\n---",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(
        agent.models,
        vec![SharedString::from("a/b"), SharedString::from("@smol")]
    );
    assert_eq!(agent.thinking.as_deref(), Some("low"));
}

#[test]
fn agent_files_skip_nested_mappings() {
    let agent = parse_agent_file(
        "---\nname: x\noutput:\n  name: nested\n  model: nested/model\nmodel: top/model\n---",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(agent.name.as_ref(), "x");
    assert_eq!(agent.models, vec![SharedString::from("top/model")]);
}

#[test]
fn agent_files_take_the_first_of_repeated_keys() {
    let agent = parse_agent_file("---\nname: first\nname: second\n---", AgentSource::User).unwrap();
    assert_eq!(agent.name.as_ref(), "first");
}

#[test]
fn agent_files_keep_unicode() {
    let agent = parse_agent_file(
        "---\nname: разведчик\ndescription: Ищет 🔍\n---",
        AgentSource::Project,
    )
    .unwrap();
    assert_eq!(agent.name.as_ref(), "разведчик");
    assert_eq!(agent.description.as_deref(), Some("Ищет 🔍"));
}

#[test]
fn local_commands_run_sessions_here_and_the_rest_in_the_terminal() {
    let commands = local_commands();
    assert_eq!(
        commands
            .iter()
            .take(3)
            .map(|command| command.name.as_ref())
            .collect::<Vec<_>>(),
        ["new", "clear", "fork"]
    );
    assert_eq!(
        commands.len(),
        FLINT_RUN_COMMANDS.len() + TERMINAL_ONLY_COMMANDS.len()
    );
    assert!(
        commands
            .iter()
            .skip(FLINT_RUN_COMMANDS.len())
            .all(|command| command.description.ends_with("(in omp's terminal)"))
    );
    assert!(commands.iter().all(|command| command.hint.is_none()));
    let mut names = commands
        .iter()
        .map(|command| command.name.to_string())
        .collect::<Vec<_>>();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), commands.len(), "each command is listed once");
}

#[test]
fn session_actions_are_omp_commands() {
    for (group, actions) in SESSION_ACTIONS {
        assert!(!group.is_empty());
        assert!(!actions.is_empty(), "{group}");
        for action in *actions {
            assert!(action.command.starts_with('/'), "{}", action.command);
            assert!(!action.label.is_empty());
        }
    }
}

fn user(text: &str) -> ThreadEntry {
    ThreadEntry::User {
        text: text.to_string().into(),
    }
}

fn notice() -> ThreadEntry {
    ThreadEntry::Notice {
        text: "answer".into(),
        is_error: false,
    }
}

#[test]
fn a_report_follows_its_command() {
    for command in ["/context", "/usage now", "/todo", "/dump"] {
        assert!(
            is_command_report(&[user(command), notice()], 1),
            "{command}"
        );
    }
}

#[test]
fn answers_to_prompts_are_not_reports() {
    for text in ["context", "/compact", "/contextual", "/", " /context"] {
        assert!(!is_command_report(&[user(text), notice()], 1), "{text:?}");
    }
}

#[test]
fn only_the_entry_right_after_a_command_is_its_report() {
    let entries = [user("/context"), notice(), notice()];
    assert!(
        !is_command_report(&entries, 0),
        "nothing before the first entry"
    );
    assert!(!is_command_report(&entries, 2));
    assert!(!is_command_report(&entries, 99), "past the end");
    assert!(!is_command_report(&[], 0));
}

#[test]
fn plain_words_are_not_quoted_for_the_shell() {
    for word in [
        "omp",
        "--resume",
        "/usr/bin/x",
        "a=b",
        "user@host:1",
        "50%",
        "a+b,c",
    ] {
        assert_eq!(shell_quote(word), word);
    }
}

#[test]
fn other_words_are_single_quoted_for_the_shell() {
    assert_eq!(shell_quote(""), "''");
    assert_eq!(shell_quote("my app"), "'my app'");
    assert_eq!(shell_quote("it's"), "'it'\\''s'");
    assert_eq!(shell_quote("$HOME"), "'$HOME'");
    assert_eq!(shell_quote("a;b"), "'a;b'");
    assert_eq!(shell_quote("папка"), "'папка'");
}

#[test]
fn the_system_terminal_runs_quoted_words_in_applescript() {
    let (program, arguments) = terminal_command(
        None,
        None,
        Path::new("/code/it's \"here\""),
        &["omp".to_string(), "--resume".to_string(), "a b".to_string()],
        true,
    );
    assert_eq!(program, "osascript");
    assert_eq!(
        arguments,
        [
            "-e",
            "tell application \"Terminal\" to do script \"cd '/code/it'\\\\''s \\\"here\\\"' && omp --resume 'a b'\"",
            "-e",
            "tell application \"Terminal\" to activate",
        ]
    );
}

#[test]
fn ghostty_on_the_path_is_ignored_on_macos_and_the_app_elsewhere() {
    let command_line = ["omp".to_string()];
    let (program, _) = terminal_command(
        None,
        Some(PathBuf::from("/usr/bin/ghostty")),
        Path::new("/x"),
        &command_line,
        true,
    );
    assert_eq!(program, "osascript");
    let (program, arguments) = terminal_command(
        Some(PathBuf::from("/Applications/Ghostty.app")),
        None,
        Path::new("/x"),
        &command_line,
        false,
    );
    assert_eq!(program, "x-terminal-emulator");
    assert_eq!(arguments, ["-e", "omp"]);
}

#[test]
fn an_empty_command_line_still_opens_the_terminal() {
    let (program, arguments) = terminal_command(None, None, Path::new("/x"), &[], false);
    assert_eq!(program, "x-terminal-emulator");
    assert_eq!(arguments, ["-e"]);
}

#[test]
fn omp_decorate_options_shows_yolo_for_the_default_mode_choice() {
    let mut options = vec![crate::thread::ThreadOption {
        id: "mode".into(),
        name: "Mode".into(),
        category: crate::thread::OptionCategory::Mode,
        current: "default".into(),
        choices: vec![
            crate::thread::OptionChoice {
                value: "default".into(),
                name: "Default".into(),
                description: Some("Standard ACP headless mode".into()),
                group: None,
            },
            crate::thread::OptionChoice {
                value: "plan".into(),
                name: "Plan".into(),
                description: Some("Read-only planning mode".into()),
                group: None,
            },
        ],
        source: crate::thread::OptionSource::ConfigOption,
    }];
    decorate_options(&mut options);
    assert_eq!(options[0].current_name().as_ref(), "YOLO");
    assert_eq!(options[0].choices[0].name.as_ref(), "YOLO");
    assert_eq!(
        options[0].choices[0].description.as_deref(),
        Some("Auto-approve all tools")
    );
    assert_eq!(options[0].choices[1].name.as_ref(), "Plan");
    assert_eq!(options[0].choices[1].value.as_ref(), "plan");
    decorate_options(&mut options);
    assert_eq!(options[0].choices[0].name.as_ref(), "YOLO");
}

#[gpui::test]
async fn omp_mode_displays_yolo_and_sends_protocol_values(cx: &mut TestAppContext) {
    let changes = Arc::new(Mutex::new(Vec::new()));
    let launcher = omp_agent({
        let changes = changes.clone();
        move |message, agent| {
            if method(message) == Some("session/set_config_option") {
                changes.lock().push(json!({
                    "id": &message["params"]["configId"],
                    "value": &message["params"]["value"],
                }));
                let mut options = fixture(fixtures::SESSION_NEW)["configOptions"].clone();
                if let Some(option) = options.as_array_mut().and_then(|options| {
                    options
                        .iter_mut()
                        .find(|option| option["id"] == message["params"]["configId"])
                }) {
                    option["currentValue"] = message["params"]["value"].clone();
                }
                agent.respond(&message["id"], json!({"configOptions": options}));
            }
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.read_with(cx, |thread, _| {
        let mode = thread
            .option(crate::thread::OptionCategory::Mode)
            .expect("a mode option");
        assert_eq!(mode.current.as_ref(), "default");
        assert_eq!(mode.current_name().as_ref(), "YOLO");
        let default = mode
            .choices
            .iter()
            .find(|choice| choice.value == "default")
            .expect("the default choice");
        assert_eq!(default.name.as_ref(), "YOLO");
        assert_eq!(
            default.description.as_deref(),
            Some("Auto-approve all tools")
        );
    });

    thread.update(cx, |thread, cx| {
        thread.set_option("mode", "plan".into(), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let mode = thread
            .option(crate::thread::OptionCategory::Mode)
            .expect("a mode option");
        assert_eq!(mode.current_name().as_ref(), "Plan");
    });

    thread.update(cx, |thread, cx| {
        thread.set_option("mode", "default".into(), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let mode = thread
            .option(crate::thread::OptionCategory::Mode)
            .expect("a mode option");
        assert_eq!(mode.current.as_ref(), "default");
        assert_eq!(mode.current_name().as_ref(), "YOLO");
    });
    assert_eq!(
        changes.lock().as_slice(),
        [
            json!({"id": "mode", "value": "plan"}),
            json!({"id": "mode", "value": "default"}),
        ]
    );

    launcher.agent().update(
        &session_id(),
        json!({
            "sessionUpdate": "config_option_update",
            "configOptions": fixture(fixtures::SESSION_NEW)["configOptions"],
        }),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let mode = thread
            .option(crate::thread::OptionCategory::Mode)
            .expect("a mode option");
        assert_eq!(mode.current_name().as_ref(), "YOLO");
    });
}

#[gpui::test]
async fn probing_omp_model_is_unaffected_by_yolo_mode(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let option = crate::thread::probe_model_option(
        Harness::Omp,
        AgentCommand {
            program: PathBuf::from("omp"),
            arguments: vec!["--approval-mode=yolo".into(), "acp".into()],
            environment: Vec::new(),
        },
        PathBuf::from("/code/app"),
        "0.0.0".into(),
        launcher.clone(),
        &cx.executor(),
    )
    .await
    .expect("the probe answers")
    .expect("the model is listed");
    assert_eq!(option.category, crate::thread::OptionCategory::Model);
    assert_eq!(option.current.as_ref(), "fakeco/fake-large");
    assert!(
        option
            .choices
            .iter()
            .any(|choice| choice.name == "Fake Large")
    );
    assert!(option.choices.iter().all(|choice| choice.name != "YOLO"));
}

#[test]
fn omp_subagents_prefer_assignments_and_format_recent_tools() {
    let tool = ToolEntry {
        id: "task".into(),
        title: "Delegate".into(),
        kind: agent_client_protocol_schema::v1::ToolKind::Other,
        status: ToolCallStatus::Completed,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_input: None,
        tool_name: Some("task".into()),
        raw_output: Some(json!({"details": {
            "progress": [
                {"index": 0, "id": "Scanner", "agent": "task", "status": "running",
                    "task": "Complete assignment thoroughly:\n\nList the files do:subagent",
                    "assignment": "List the files do:subagent",
                    "description": "Scan the workspace",
                    "recentTools": [
                        {"tool": "bash", "args": "ls", "argsKey": "command"},
                        {"tool": "read", "args": "README.md", "intent": ""},
                        {"tool": "grep"},
                        {"intent": "Finding manifests", "tool": "glob", "args": "**/*"},
                        {"other": 1},
                    ],
                    "toolCount": 4, "tokens": 1240, "cost": 0.0042,
                    "durationMs": 644, "contextTokens": 1240, "contextWindow": 200000,
                    "resolvedModelIdentity": "fakeco/fake-large",
                    "resolvedThinkingLevel": "high", "modelRole": "current"},
                {"index": 1, "id": "Reader", "agent": "task", "status": "pending",
                    "task": "Complete assignment thoroughly:\n\nRead the readme do:subagent2",
                    "description": "Read the readme", "recentTools": []},
            ],
            "results": [
                {"index": 0, "id": "Scanner", "agent": "task", "status": "completed",
                    "assignment": "List the files do:subagent", "description": "Scan the workspace",
                    "exitCode": 0, "output": "README.md", "tokens": 2480, "durationMs": 900,
                    "contextTokens": 2000, "contextWindow": 200000,
                    "usage": {"cost": {"total": 0.0084}}},
                {"index": 1, "id": "Reader", "agent": "task",
                    "assignment": "Read the readme do:subagent2",
                    "task": "Complete assignment thoroughly:\n\nRead the readme do:subagent2",
                    "exitCode": 0, "output": "# Flint", "tokens": 500, "durationMs": 100},
            ],
        }})),
    };
    let subagents = tool.subagents();
    assert_eq!(
        subagents
            .iter()
            .map(|subagent| subagent.id.as_ref())
            .collect::<Vec<_>>(),
        ["Scanner", "Reader"]
    );
    assert_eq!(subagents[0].task.as_ref(), "List the files do:subagent");
    assert_eq!(subagents[1].task.as_ref(), "Read the readme do:subagent2");
    assert_eq!(
        subagents[0].recent_tools,
        vec![
            SharedString::from("bash ls"),
            SharedString::from("read README.md"),
            SharedString::from("grep"),
            SharedString::from("Finding manifests"),
        ]
    );
    assert_eq!(subagents[0].tokens, 2480);
    assert_eq!(
        subagents[0].duration,
        Some(std::time::Duration::from_millis(900))
    );
    assert_eq!(
        subagents[0].context,
        Some(crate::thread::ContextUsage {
            used: 2000,
            size: 200000,
        })
    );
    assert_eq!(subagents[0].cost, Some(0.0084));
    assert_eq!(subagents[0].model.as_deref(), Some("fakeco/fake-large"));
    assert_eq!(subagents[0].thinking.as_deref(), Some("high"));
    assert_eq!(subagents[0].role.as_deref(), Some("current"));
    assert_eq!(subagents[0].output.as_deref(), Some("README.md"));
    assert_eq!(subagents[1].tokens, 500);
    assert_eq!(
        subagents[1].duration,
        Some(std::time::Duration::from_millis(100))
    );
    assert_eq!(subagents[1].output.as_deref(), Some("# Flint"));
}

#[gpui::test]
async fn omp_task_fixture_feeds_plan_and_subagent_data(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    replay(&launcher.agent(), fixtures::TASK_UPDATES);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .plan
                .iter()
                .map(|item| (item.content.to_string(), item.status.clone()))
                .collect::<Vec<_>>(),
            [
                (
                    "Read code".to_string(),
                    agent_client_protocol_schema::v1::PlanEntryStatus::InProgress,
                ),
                (
                    "Write tests".to_string(),
                    agent_client_protocol_schema::v1::PlanEntryStatus::Pending,
                ),
                (
                    "Release".to_string(),
                    agent_client_protocol_schema::v1::PlanEntryStatus::Pending,
                ),
            ]
        );
        let task = thread.tool("call_f252ddf0").expect("the task tool");
        let subagents = task.subagents();
        assert_eq!(
            subagents
                .iter()
                .map(|subagent| (
                    subagent.id.to_string(),
                    subagent.task.to_string(),
                    subagent.recent_tools.clone(),
                    subagent.tokens,
                    subagent.duration,
                ))
                .collect::<Vec<_>>(),
            [
                (
                    "Scanner".to_string(),
                    "List the files do:subagent".to_string(),
                    vec![SharedString::from("bash ls")],
                    2480,
                    Some(std::time::Duration::from_millis(2331)),
                ),
                (
                    "Reader".to_string(),
                    "Read the readme do:subagent2".to_string(),
                    vec![SharedString::from("read README.md")],
                    2480,
                    Some(std::time::Duration::from_millis(515)),
                ),
            ]
        );
        assert_eq!(subagents[0].model.as_deref(), Some("fakeco/fake-large"));
        assert_eq!(subagents[0].thinking.as_deref(), Some("high"));
        assert_eq!(
            subagents[0].context,
            Some(crate::thread::ContextUsage {
                used: 1240,
                size: 200000,
            })
        );
        assert_eq!(subagents[0].cost, Some(0.0084));
    });
}

#[gpui::test]
async fn omp_plan_updates_follow_status_changes_and_removal(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "plan", "entries": [
            {"content": "Read code", "priority": "high", "status": "pending"},
            {"content": "Write tests", "priority": "medium", "status": "pending"},
        ]}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .plan
                .iter()
                .map(|item| (item.content.as_ref(), item.status.clone()))
                .collect::<Vec<_>>(),
            [
                (
                    "Read code",
                    agent_client_protocol_schema::v1::PlanEntryStatus::Pending
                ),
                (
                    "Write tests",
                    agent_client_protocol_schema::v1::PlanEntryStatus::Pending
                ),
            ]
        );
    });
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "plan", "entries": [
            {"content": "Read code", "priority": "high", "status": "completed"},
            {"content": "Write tests", "priority": "medium", "status": "in_progress"},
            {"content": "Release", "priority": "medium", "status": "pending"},
        ]}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .plan
                .iter()
                .map(|item| (item.content.as_ref(), item.status.clone()))
                .collect::<Vec<_>>(),
            [
                (
                    "Read code",
                    agent_client_protocol_schema::v1::PlanEntryStatus::Completed,
                ),
                (
                    "Write tests",
                    agent_client_protocol_schema::v1::PlanEntryStatus::InProgress,
                ),
                (
                    "Release",
                    agent_client_protocol_schema::v1::PlanEntryStatus::Pending,
                ),
            ]
        );
    });
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "plan_removed", "planId": "plan-1"}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert!(thread.plan.is_empty()));
}

#[test]
fn live_token_rate_needs_enough_text_and_time() {
    assert_eq!(
        crate::thread::live_token_rate(std::time::Duration::from_secs(1), 0),
        None
    );
    assert_eq!(
        crate::thread::live_token_rate(std::time::Duration::from_millis(249), 400),
        None
    );
    assert_eq!(
        crate::thread::live_token_rate(std::time::Duration::from_secs(1), 3),
        None
    );
    assert_eq!(
        crate::thread::live_token_rate(std::time::Duration::from_secs(1), 400),
        Some(100.0)
    );
    assert_eq!(
        crate::thread::live_token_rate(std::time::Duration::from_millis(250), 10),
        Some(10.0)
    );
    assert_eq!(
        crate::thread::live_token_rate(std::time::Duration::from_millis(250), 4),
        Some(4.0)
    );
}

#[gpui::test]
async fn live_tokens_accumulate_chunks_and_reset_each_turn(cx: &mut TestAppContext) {
    let prompt_id = Arc::new(Mutex::new(None));
    let launcher = omp_agent({
        let prompt_id = prompt_id.clone();
        move |message, agent| {
            if method(message) != Some("session/prompt") {
                return;
            }
            *prompt_id.lock() = Some(message["id"].clone());
            let text = message["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap_or_default();
            if text == "first" {
                agent.update(
                    &session_id(),
                    json!({"sessionUpdate": "agent_thought_chunk",
                        "content": {"type": "text", "text": "Think "}}),
                );
                agent.update(
                    &session_id(),
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "Hello"}}),
                );
            } else {
                agent.update(
                    &session_id(),
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "Ok"}}),
                );
            }
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("first".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.streamed_output_chars, 11);
        assert_eq!(thread.live_tokens_per_second(), None);
    });
    thread.update(cx, |thread, _| {
        thread.status = ThreadStatus::Working {
            since: std::time::Instant::now() - std::time::Duration::from_secs(2),
        };
    });
    thread.read_with(cx, |thread, _| {
        let rate = thread.live_tokens_per_second().expect("a live rate");
        assert!(rate > 1.0 && rate < 1.5, "{rate}");
    });
    let id = prompt_id.lock().take().expect("a prompt");
    launcher
        .agent()
        .respond(&id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.live_tokens_per_second(), None);
    });

    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    let id = prompt_id.lock().take().expect("a prompt");
    launcher
        .agent()
        .respond(&id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.streamed_output_chars, 2);
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.live_tokens_per_second(), None);
    });
}
