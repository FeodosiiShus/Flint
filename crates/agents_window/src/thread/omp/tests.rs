#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 10189 lines")
)]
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
        AgentThread, StartOptions, SubagentStatus, ThreadEntry, ThreadStatus, ToolFailure,
        elicitation::{ElicitationResponse, FieldInput},
    },
};

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

pub(crate) fn session_id() -> String {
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
                effort: None,
                mode: None,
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
async fn omps_context_meter_follows_a_compaction(cx: &mut TestAppContext) {
    let prompted = Mutex::new(0);
    let launcher = omp_agent(move |message, agent| {
        if method(message) != Some("session/prompt") {
            return;
        }
        let mut prompted = prompted.lock();
        *prompted += 1;
        let update = match *prompted {
            1 => json!({"sessionUpdate": "usage_update", "used": 50439, "size": 200000}),
            _ => json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text",
                "text": "Server compacted. Tokens: 50439 -> 27667 (saved 22772)."}}),
        };
        agent.update(&session_id(), update);
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start_omp(&launcher, cx);
    for message in ["go", "/compact"] {
        thread.update(cx, |thread, cx| thread.send(message.into(), cx));
        cx.run_until_parked();
    }
    thread.read_with(cx, |thread, _| {
        let context = thread.context.as_ref().expect("the context is known");
        assert_eq!((context.used, context.size), (27667, 200000));
    });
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
                ("$ echo hello +1 more".into(), Some("took 1.24s".into())),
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
async fn yolo_answers_tool_approvals_but_no_questions(cx: &mut TestAppContext) {
    let answers = Arc::new(Mutex::new(Vec::new()));
    let launcher = omp_agent({
        let answers = answers.clone();
        move |message, _| {
            if method(message).is_none() {
                answers.lock().push((
                    message["id"].as_str().unwrap_or_default().to_string(),
                    message["result"].clone(),
                ));
            }
        }
    });
    let thread = start_omp(&launcher, cx);
    let ask = |id: &str, message: &str, options: &[&str], cx: &mut TestAppContext| {
        launcher.agent().ask(
            id,
            "elicitation/create",
            json!({"mode": "form", "sessionId": session_id(), "message": message,
                "requestedSchema": {"type": "object", "properties": {"value": {"type": "string",
                    "enum": options}}, "required": ["value"]}}),
        );
        cx.run_until_parked();
    };
    let approval = "Allow tool: commit\nArguments:\n{\n  \"action\": \"commit\"\n}";
    let accepted = |id: &str, value: &str| {
        (
            id.to_string(),
            json!({"action": "accept", "content": {"value": value}}),
        )
    };

    ask("commit", approval, &["Approve", "Deny"], cx);
    ask(
        "write",
        "Allow tool: write",
        &[
            "Approve File",
            "Always Approve File",
            "Approve Once",
            "Deny",
        ],
        cx,
    );
    assert_eq!(
        std::mem::take(&mut *answers.lock()),
        [
            accepted("commit", "Approve"),
            accepted("write", "Approve Once")
        ]
    );

    ask(
        "plan",
        "Approve plan?",
        &["Approve and execute", "Refine plan"],
        cx,
    );
    ask("question", "Allow tool: which one?", &["bash", "write"], cx);
    ask("ratchet", "Record it?", &["Approve", "Deny"], cx);
    assert!(answers.lock().is_empty(), "these are for the user");
    thread.read_with(cx, |thread, _| assert_eq!(thread.elicitations.len(), 3));

    thread.update(cx, |thread, cx| {
        thread.set_option("mode", "default".into(), cx)
    });
    ask("asked", approval, &["Approve", "Deny"], cx);
    assert!(
        answers.lock().is_empty(),
        "the user is asked before commands"
    );
    thread.update(cx, |thread, cx| {
        thread.set_option("mode", "yolo".into(), cx)
    });
    cx.run_until_parked();
    assert_eq!(answers.lock().as_slice(), [accepted("asked", "Approve")]);
    thread.read_with(cx, |thread, _| assert_eq!(thread.elicitations.len(), 3));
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
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error } if text.contains("cannot show")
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
                ("Scanner", Some("opencode-go/fake-large")),
                ("Reader", Some("opencode-go/fake-large"))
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
        ..crate::tests::simple_tool()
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
                    "modelRoles": {"default": "opencode-go/fake-large", "smol": "opencode-go/fake-small", "slow": "otherco/other-pro:high"},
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

    fn open_terminal(&self, _: PathBuf, _: Vec<String>) -> BoxFuture<'static, anyhow::Result<()>> {
        Box::pin(async { Ok(()) })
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
        thread.set_agent_model("reviewer", Some("opencode-go/fake-small".into()), cx);
        thread.set_agent_enabled("scout", false, cx);
        thread.set_model_role("default", Some("opencode-go/fake-small:high".into()), cx);
    });
    cx.run_until_parked();

    let settings = cli.settings.lock().clone();
    assert_eq!(
        settings["modelRoles"],
        json!({"default": "opencode-go/fake-small:high", "smol": "otherco/other-pro:low"})
    );
    assert_eq!(
        settings["task.agentModelOverrides"],
        json!({"reviewer": "opencode-go/fake-small"})
    );
    assert_eq!(settings["task.disabledAgents"], json!(["scout"]));
    // Picking the default role switches this session too, without the level,
    // which the thinking option carries.
    assert_eq!(
        set_models.lock().as_slice(),
        [json!("opencode-go/fake-small")]
    );
    thread.read_with(cx, |thread, _| {
        let config = thread.omp.config.as_ref().unwrap();
        let reviewer = config
            .agents
            .iter()
            .find(|agent| agent.name == "reviewer")
            .unwrap();
        assert_eq!(
            config.agent_model(reviewer).as_deref(),
            Some("opencode-go/fake-small")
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
            Some("opencode-go/fake-small"),
            "what omp kept is shown again"
        );
    });
    let gets = cli
        .calls
        .lock()
        .iter()
        .filter(|call| call.get(1).map(String::as_str) == Some("get"))
        .count();
    assert_eq!(
        gets, 9,
        "all four settings were read twice, and the changed one before it was written"
    );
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
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info } if text.starts_with("Forked")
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
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error } if text.contains("Could not fork")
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

fn requests(launcher: &FakeLauncher, name: &str) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some(name))
        .map(|message| message["params"].clone())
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

#[gpui::test]
async fn a_woken_omp_uses_its_new_process_for_commands_models_and_extension(
    cx: &mut TestAppContext,
) {
    let config_options = fixture(fixtures::SESSION_NEW)["configOptions"].clone();
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        let config_options = config_options.clone();
        match method(message) {
            Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE)),
            Some("session/new") => {
                agent.respond(id, fixture(fixtures::SESSION_NEW));
                agent.update(
                    &session_id(),
                    json!({
                        "sessionUpdate": "available_commands_update",
                        "availableCommands": [
                            {"name": "server-command", "description": "Before"}
                        ]
                    }),
                );
            }
            Some("session/load") => {
                let session = message["params"]["sessionId"].as_str().unwrap_or_default();
                agent.update(
                    session,
                    json!({
                        "sessionUpdate": "available_commands_update",
                        "availableCommands": [
                            {"name": "new-command", "description": "From the new process"},
                            {"name": "flint-tree", "description": "tree"},
                            {"name": "flint-btw", "description": "btw"}
                        ]
                    }),
                );
                agent.respond(id, json!({"configOptions": config_options}));
            }
            Some("session/set_config_option") => {
                agent.respond(id, json!({"configOptions": config_options}));
            }
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            Some("_omp/usage") => agent.respond(id, json!({})),
            Some("session/close") => agent.respond(id, json!({})),
            _ => {}
        }
    }));
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, _| assert!(thread.hibernate()));
    thread.update(cx, |thread, cx| thread.wake(cx));
    cx.run_until_parked();

    assert_eq!(launcher.agents.lock().len(), 2);
    assert_eq!(requests(&launcher, "session/load").len(), 1);
    assert_eq!(requests(&launcher, "_omp/usage").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(thread.has_flint_extension());
        assert!(
            thread
                .commands
                .iter()
                .any(|command| command.name == "new-command")
        );
        assert!(
            !thread
                .commands
                .iter()
                .any(|command| command.name == "server-command")
        );
    });

    thread.update(cx, |thread, cx| {
        thread.set_option("model", "opencode-go/fake-small".into(), cx);
    });
    cx.run_until_parked();
    let changes = requests(&launcher, "session/set_config_option");
    assert_eq!(
        changes.last().map(|params| &params["value"]),
        Some(&json!("opencode-go/fake-small"))
    );
    thread.update(cx, |thread, cx| thread.send("/btw why?".into(), cx));
    cx.run_until_parked();
    let prompts = prompt_texts(&launcher);
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].starts_with("/flint-btw "));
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
            runs_in_flint || FLINT_CHOOSER_COMMANDS.contains(&command.name.as_ref()),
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
                effort: None,
                mode: None,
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
        thread.set_model_role("default", Some("opencode-go/fake-small".into()), cx);
        thread.set_agent_model("scout", Some("opencode-go/fake-small".into()), cx);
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
            ("default", "opencode-go/fake-large"),
            ("smol", "opencode-go/fake-small"),
        ]),
        agent_models: roles(&[("fixer", "@smol"), ("writer", "otherco/other-pro")]),
        disabled_agents: Vec::new(),
        agents: Vec::new(),
        caps_effort_at_parent: false,
    };
    assert_eq!(
        config
            .agent_model(&agent("scout", &["@missing", "openai/gpt-5"]))
            .as_deref(),
        Some("opencode-go/fake-large"),
        "a role omp does not know runs on the default role"
    );
    assert_eq!(
        config
            .agent_model(&agent("fixer", &["openai/gpt-5"]))
            .as_deref(),
        Some("opencode-go/fake-small"),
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
        roles: roles(&[("smol", "opencode-go/fake-small")]),
        ..config
    };
    assert_eq!(
        without_default.agent_model(&agent("scout", &["@slow"])),
        None,
        "neither the role nor a default: the session's model"
    );
    assert_eq!(
        split_thinking("opencode-go/fake:auto"),
        ("opencode-go/fake", Some("auto"))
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
        failure: None,
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: Default::default(),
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
    assert_eq!(label_and_summary(&view), ("$ cargo test --all", None));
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
fn a_failed_edit_without_a_file_says_that_it_failed() {
    let mut edit = omp_tool("edit", ToolCallStatus::Failed, json!({"input": "?"}), None);
    edit.title = "edit".into();
    assert_eq!(tool_view(&edit).unwrap().label.as_ref(), "Edit failed");

    edit.title = "Edit a.rs".into();
    assert!(tool_view(&edit).is_none(), "omp's own title is kept");

    edit.title = "edit".into();
    edit.status = ToolCallStatus::InProgress;
    assert!(tool_view(&edit).is_none());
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
    assert_eq!(
        view.body,
        OmpToolBody::Command {
            command: "boom".into(),
            output: Some("err".into())
        }
    );
}

#[test]
fn eval_is_named_after_its_title_and_shows_its_code() {
    let view = done(
        "eval",
        json!({"language": "py", "title": "Count lines\nof code", "code": "print(1)\n"}),
        json!({"content": [{"type": "text", "text": "1"}]}),
    );
    assert_eq!(
        label_and_summary(&view),
        ("Ran Count lines", Some("Python"))
    );
    assert_eq!(
        view.body,
        OmpToolBody::Command {
            command: "print(1)".into(),
            output: Some("1".into())
        }
    );
}

#[test]
fn eval_without_a_title_is_named_after_its_first_line() {
    let view = running(
        "eval",
        json!({"language": "js", "code": "\n  await read('a')\nreturn 1"}),
    );
    assert_eq!(
        label_and_summary(&view),
        ("Running await read('a')", Some("JavaScript"))
    );
    assert_eq!(
        tool_view(&omp_tool(
            "eval",
            ToolCallStatus::Completed,
            json!({}),
            None
        )),
        None
    );
}

#[test]
fn a_failed_eval_still_shows_its_code() {
    let tool = omp_tool(
        "eval",
        ToolCallStatus::Failed,
        json!({"code": "boom()"}),
        Some(json!({"content": [{"type": "text", "text": "NameError"}]})),
    );
    let view = tool_view(&tool).unwrap();
    assert_eq!(label_and_summary(&view), ("Ran boom()", None));
    assert_eq!(
        view.body,
        OmpToolBody::Command {
            command: "boom()".into(),
            output: Some("NameError".into())
        }
    );
}

#[test]
fn wait_says_whom_it_waited_for_and_what_came_of_it() {
    let job = |id: &str, status: &str| json!({"id": id, "label": id, "type": "task", "status": status, "durationMs": 7801});
    let waited = |jobs: Value| done("wait", json!({}), json!({"details": {"jobs": jobs}}));
    assert_eq!(
        label_and_summary(&waited(json!([
            job("Editor", "completed"),
            job("Reader", "running")
        ]))),
        ("Waited for Editor, Reader", Some("Editor finished"))
    );
    assert_eq!(
        label_and_summary(&waited(json!([job("Reader", "failed")]))),
        ("Waited for Reader", Some("Reader failed"))
    );
    assert_eq!(
        label_and_summary(&waited(json!([job("Reader", "cancelled")]))),
        ("Waited for Reader", Some("Reader cancelled"))
    );
    assert_eq!(
        label_and_summary(&waited(json!([
            job("A", "running"),
            job("B", "running"),
            job("C", "running"),
            job("D", "running"),
            job("E", "running")
        ]))),
        ("Waited for A, B, C and 2 more", Some("still running"))
    );
}

#[test]
fn a_running_wait_names_its_jobs_without_an_outcome() {
    let tool = omp_tool(
        "wait",
        ToolCallStatus::InProgress,
        json!({}),
        Some(json!({"details": {"jobs": [{"id": "bg_1", "type": "bash", "status": "running"}]}})),
    );
    let view = tool_view(&tool).unwrap();
    assert_eq!(label_and_summary(&view), ("Waiting for bg_1", None));
}

#[test]
fn a_wait_without_jobs_only_says_that_it_waits() {
    assert_eq!(running("wait", json!({})).label.as_ref(), "Waiting");
    assert_eq!(
        label_and_summary(&done("wait", json!({}), json!({"details": {"jobs": []}}))),
        ("Waited", None)
    );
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
            .filter(|command| !FLINT_CHOOSER_COMMANDS.contains(&command.name.as_ref()))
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
        kind: crate::thread::NoticeKind::Info,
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
fn omp_decorate_options_offers_yolo_beside_the_asking_mode() {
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
    assert_eq!(options[0].current_name().as_ref(), "Ask before commands");
    assert_eq!(options[0].choices[0].name.as_ref(), "Ask before commands");
    assert_eq!(
        options[0].choices[0].description.as_deref(),
        Some("Read and edit files, ask before running commands")
    );
    assert_eq!(options[0].choices[1].name.as_ref(), "Plan");
    assert_eq!(options[0].choices[1].value.as_ref(), "plan");
    assert_eq!(options[0].choices[2].name.as_ref(), "YOLO");
    decorate_options(&mut options);
    assert_eq!(options[0].choices[0].name.as_ref(), "Ask before commands");
}

#[gpui::test]
async fn omp_mode_names_its_choices_and_sends_protocol_values(cx: &mut TestAppContext) {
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
        assert_eq!(mode.current.as_ref(), "yolo");
        assert_eq!(mode.current_name().as_ref(), "YOLO");
        let default = mode
            .choices
            .iter()
            .find(|choice| choice.value == "default")
            .expect("the default choice");
        assert_eq!(default.name.as_ref(), "Ask before commands");
        assert_eq!(
            default.description.as_deref(),
            Some("Read and edit files, ask before running commands")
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
        assert_eq!(mode.current_name().as_ref(), "Ask before commands");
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
        assert_eq!(mode.current_name().as_ref(), "Ask before commands");
    });
}

#[gpui::test]
async fn probing_omp_model_is_unaffected_by_yolo_mode(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let option = crate::thread::probe_model_option(
        Harness::Omp,
        AgentCommand {
            program: PathBuf::from("omp"),
            arguments: vec!["--approval-mode=write".into(), "acp".into()],
            environment: Vec::new(),
        },
        PathBuf::from("/code/app"),
        None,
        "0.0.0".into(),
        launcher.clone(),
        &cx.executor(),
    )
    .await
    .expect("the probe answers")
    .expect("the model is listed")
    .models;
    assert_eq!(option.category, crate::thread::OptionCategory::Model);
    assert_eq!(option.current.as_ref(), "opencode-go/fake-large");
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
                    "resolvedModelIdentity": "opencode-go/fake-large",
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
        failure: None,
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: Default::default(),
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
    assert_eq!(
        subagents[0].model.as_deref(),
        Some("opencode-go/fake-large")
    );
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
        assert_eq!(
            subagents[0].model.as_deref(),
            Some("opencode-go/fake-large")
        );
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
        crate::thread::live_token_rate(std::time::Duration::from_secs(1), 0.),
        None
    );
    assert_eq!(
        crate::thread::live_token_rate(std::time::Duration::from_millis(249), 100.),
        None
    );
    assert_eq!(
        crate::thread::live_token_rate(std::time::Duration::from_secs(1), 0.75),
        None
    );
    assert_eq!(
        crate::thread::live_token_rate(std::time::Duration::from_secs(1), 100.),
        Some(100.0)
    );
    assert_eq!(
        crate::thread::live_token_rate(std::time::Duration::from_millis(250), 2.5),
        Some(10.0)
    );
    assert_eq!(
        crate::thread::live_token_rate(std::time::Duration::from_millis(250), 1.),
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
            }
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("first".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.live_tokens_per_second(), None);
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Hello!"}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.live_tokens_per_second(), Some(1.5));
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
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.live_tokens_per_second(),
            None,
            "nothing of the turn before counts"
        );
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
}

macro_rules! mt_label_case {
    ($name:ident, $tool:expr, $status:expr, $input:expr, $output:expr, $label:expr, $summary:expr) => {
        #[test]
        fn $name() {
            let tool = omp_tool($tool, $status, $input, $output);
            let view = tool_view(&tool).expect("a view");
            assert_eq!(view.label.as_ref(), $label);
            assert_eq!(view.summary.as_deref(), $summary);
        }
    };
}

macro_rules! mt_body_case {
    ($name:ident, $tool:expr, $status:expr, $input:expr, $output:expr, $body:expr) => {
        #[test]
        fn $name() {
            let tool = omp_tool($tool, $status, $input, $output);
            let view = tool_view(&tool).expect("a view");
            assert_eq!(view.body, $body);
        }
    };
}

macro_rules! mt_none_case {
    ($name:ident, $tool:expr, $status:expr, $input:expr, $output:expr) => {
        #[test]
        fn $name() {
            let tool = omp_tool($tool, $status, $input, $output);
            assert_eq!(tool_view(&tool), None);
        }
    };
}

mt_label_case!(
    bash_matrix_completed_time,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": "echo hi"}),
    Some(json!({"details": {"wallTimeMs": 1240.5}})),
    "$ echo hi",
    Some("took 1.24s")
);
mt_label_case!(
    bash_matrix_zero_time,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": "ls"}),
    Some(json!({"details": {"wallTimeMs": 0.0}})),
    "Listed files",
    Some("took 0ms")
);
mt_label_case!(
    bash_matrix_negative_time,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": "ls"}),
    Some(json!({"details": {"wallTimeMs": -1.0}})),
    "Listed files",
    Some("took -1ms")
);
mt_label_case!(
    bash_matrix_half_millisecond_rounds_up,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": "ls"}),
    Some(json!({"details": {"wallTimeMs": 0.5}})),
    "Listed files",
    Some("took 1ms")
);
mt_label_case!(
    bash_matrix_999_5_rounds_to_seconds,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": "ls"}),
    Some(json!({"details": {"wallTimeMs": 999.5}})),
    "Listed files",
    Some("took 1.00s")
);
mt_label_case!(
    bash_matrix_large_time,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": "ls"}),
    Some(json!({"details": {"wallTimeMs": 123456.7}})),
    "Listed files",
    Some("took 123.46s")
);
mt_label_case!(
    bash_matrix_string_time_ignored,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": "ls"}),
    Some(json!({"details": {"wallTimeMs": "100"}})),
    "Listed files",
    None
);
mt_label_case!(
    bash_matrix_exit_min,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": "x"}),
    Some(json!({"details": {"exitCode": i64::MIN}})),
    "$ x",
    Some("exit -9223372036854775808")
);
mt_label_case!(
    bash_matrix_time_then_exit,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": "x"}),
    Some(json!({"details": {"wallTimeMs": 5.0, "exitCode": 3}})),
    "$ x",
    Some("took 5ms · exit 3")
);
mt_label_case!(
    bash_matrix_exit_zero_omitted,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": "x"}),
    Some(json!({"details": {"exitCode": 0}})),
    "$ x",
    None
);
mt_label_case!(
    bash_matrix_multiline_first_line,
    "bash",
    ToolCallStatus::InProgress,
    json!({"command": "  first line\nsecond line  "}),
    None,
    "$ first line +1 more",
    None
);
mt_label_case!(
    bash_matrix_pending_hides_time,
    "bash",
    ToolCallStatus::Pending,
    json!({"command": "ls"}),
    Some(json!({"details": {"wallTimeMs": 500.0}})),
    "Listing files",
    None
);
mt_label_case!(
    bash_matrix_failed_keeps_time,
    "bash",
    ToolCallStatus::Failed,
    json!({"command": "x"}),
    Some(json!({"details": {"wallTimeMs": 500.0}})),
    "$ x",
    Some("took 500ms")
);
mt_label_case!(
    bash_matrix_unicode_command,
    "bash",
    ToolCallStatus::InProgress,
    json!({"command": "echo привет"}),
    None,
    "$ echo привет",
    None
);
mt_label_case!(
    read_matrix_pending,
    "read",
    ToolCallStatus::InProgress,
    json!({"path": "/a/b/c.rs"}),
    None,
    "Reading c.rs",
    None
);
mt_label_case!(
    read_matrix_completed,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "/a/b/c.rs"}),
    None,
    "Read c.rs",
    None
);
mt_label_case!(
    read_matrix_failed,
    "read",
    ToolCallStatus::Failed,
    json!({"path": "/a/b/c.rs"}),
    None,
    "Read c.rs",
    None
);
mt_label_case!(
    read_matrix_pending_range,
    "read",
    ToolCallStatus::Pending,
    json!({"path": "a.rs:1-2"}),
    None,
    "Reading a.rs",
    Some("lines 1-2")
);
mt_label_case!(
    read_matrix_offset_and_limit,
    "read",
    ToolCallStatus::InProgress,
    json!({"path": "a.rs", "offset": 5, "limit": 10}),
    None,
    "Reading a.rs",
    Some("lines 5-14")
);
mt_label_case!(
    read_matrix_offset_only,
    "read",
    ToolCallStatus::InProgress,
    json!({"path": "a.rs", "offset": 30}),
    None,
    "Reading a.rs",
    Some("from line 30")
);
mt_label_case!(
    read_matrix_limit_without_offset,
    "read",
    ToolCallStatus::InProgress,
    json!({"path": "a.rs", "limit": 30}),
    None,
    "Reading a.rs",
    None
);
mt_label_case!(
    read_matrix_zero_range,
    "read",
    ToolCallStatus::InProgress,
    json!({"path": "a.rs", "offset": 0, "limit": 0}),
    None,
    "Reading a.rs",
    Some("lines 0-0")
);
mt_label_case!(
    read_matrix_total_zero,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs"}),
    Some(json!({"details": {"totalLines": 0}})),
    "Read a.rs",
    Some("0 lines")
);
mt_label_case!(
    read_matrix_total_one,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs"}),
    Some(json!({"details": {"totalLines": 1}})),
    "Read a.rs",
    Some("1 line")
);
mt_label_case!(
    read_matrix_range_beats_total,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs:1-2"}),
    Some(json!({"details": {"totalLines": 100}})),
    "Read a.rs",
    Some("lines 1-2")
);
mt_label_case!(
    read_matrix_unicode_path_range,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "папка/файл.rs:3"}),
    None,
    "Read файл.rs",
    Some("lines 3")
);
mt_label_case!(
    read_matrix_negative_offset_ignored,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs", "offset": -5}),
    None,
    "Read a.rs",
    None
);
mt_label_case!(
    read_matrix_float_offset_ignored,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs", "offset": 2.5}),
    None,
    "Read a.rs",
    None
);
mt_label_case!(
    read_matrix_string_offset_ignored,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs", "offset": "3"}),
    None,
    "Read a.rs",
    None
);
mt_label_case!(
    write_matrix_pending,
    "write",
    ToolCallStatus::InProgress,
    json!({"path": "dir/out.txt", "content": "a\nb\n"}),
    None,
    "Writing out.txt",
    Some("2 lines")
);
mt_label_case!(
    write_matrix_completed,
    "write",
    ToolCallStatus::Completed,
    json!({"path": "dir/out.txt", "content": "a\nb\n"}),
    None,
    "Wrote out.txt",
    Some("2 lines")
);
mt_label_case!(
    write_matrix_failed,
    "write",
    ToolCallStatus::Failed,
    json!({"path": "dir/out.txt", "content": "a\nb\n"}),
    None,
    "Wrote out.txt",
    Some("2 lines")
);
mt_label_case!(
    write_matrix_crlf_count,
    "write",
    ToolCallStatus::Completed,
    json!({"path": "a.txt", "content": "a\r\nb\r\n"}),
    None,
    "Wrote a.txt",
    Some("2 lines")
);
mt_label_case!(
    write_matrix_unicode_lines,
    "write",
    ToolCallStatus::Completed,
    json!({"path": "a.txt", "content": "один\nдва\nтри"}),
    None,
    "Wrote a.txt",
    Some("3 lines")
);
mt_label_case!(
    write_matrix_trailing_slash,
    "write",
    ToolCallStatus::Completed,
    json!({"path": "folder/new.txt/", "content": "x"}),
    None,
    "Wrote new.txt",
    Some("1 line")
);
mt_label_case!(
    write_matrix_blank_line_counts,
    "write",
    ToolCallStatus::Completed,
    json!({"path": "a.txt", "content": "\n"}),
    None,
    "Wrote a.txt",
    Some("1 line")
);
mt_label_case!(
    write_matrix_three_lines_with_gap,
    "write",
    ToolCallStatus::Completed,
    json!({"path": "a.txt", "content": "a\n\nb"}),
    None,
    "Wrote a.txt",
    Some("3 lines")
);
mt_label_case!(
    grep_matrix_pending,
    "grep",
    ToolCallStatus::InProgress,
    json!({"pattern": "fn main"}),
    None,
    "Searching for “fn main”",
    None
);
mt_label_case!(
    grep_matrix_completed_scope,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x", "path": "src"}),
    None,
    "Searched for “x” in src",
    None
);
mt_label_case!(
    ast_grep_matrix_pending_scope,
    "ast_grep",
    ToolCallStatus::InProgress,
    json!({"pattern": "x", "path": "src"}),
    None,
    "Searching for “x” in src",
    None
);
mt_label_case!(
    ast_grep_matrix_completed_no_scope,
    "ast_grep",
    ToolCallStatus::Completed,
    json!({"pattern": "y"}),
    None,
    "Searched for “y”",
    None
);
mt_label_case!(
    grep_matrix_empty_path_is_scope,
    "grep",
    ToolCallStatus::InProgress,
    json!({"pattern": "x", "path": ""}),
    None,
    "Searching for “x” in ",
    None
);
mt_label_case!(
    grep_matrix_non_string_path_ignored,
    "grep",
    ToolCallStatus::InProgress,
    json!({"pattern": "x", "path": 5}),
    None,
    "Searching for “x”",
    None
);
mt_label_case!(
    grep_matrix_zero_match_count,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x"}),
    Some(json!({"details": {"matchCount": 0, "fileCount": 0}})),
    "Searched for “x”",
    Some("no matches")
);
mt_label_case!(
    grep_matrix_one_match_one_file,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x"}),
    Some(json!({"details": {"matchCount": 1, "fileCount": 1}})),
    "Searched for “x”",
    Some("1 match in 1 file")
);
mt_label_case!(
    grep_matrix_matches_without_files,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x"}),
    Some(json!({"details": {"matchCount": 3}})),
    "Searched for “x”",
    Some("3 matches")
);
mt_label_case!(
    grep_matrix_zero_matches_without_files,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x"}),
    Some(json!({"details": {"matchCount": 0}})),
    "Searched for “x”",
    Some("no matches")
);
mt_label_case!(
    grep_matrix_file_count_only,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x"}),
    Some(json!({"details": {"fileCount": 2}})),
    "Searched for “x”",
    None
);
mt_label_case!(
    grep_matrix_non_numeric_match_count,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x"}),
    Some(json!({"details": {"matchCount": "5"}})),
    "Searched for “x”",
    None
);
mt_label_case!(
    grep_matrix_zero_files_with_matches,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x"}),
    Some(json!({"details": {"matchCount": 2, "fileCount": 0}})),
    "Searched for “x”",
    Some("2 matches in 0 files")
);
mt_label_case!(
    grep_matrix_failed_keeps_summary,
    "grep",
    ToolCallStatus::Failed,
    json!({"pattern": "x"}),
    Some(json!({"details": {"matchCount": 2}})),
    "Searched for “x”",
    Some("2 matches")
);
mt_label_case!(
    glob_matrix_pending,
    "glob",
    ToolCallStatus::InProgress,
    json!({"pattern": "*.rs"}),
    None,
    "Finding files matching *.rs",
    None
);
mt_label_case!(
    glob_matrix_completed_without_details,
    "glob",
    ToolCallStatus::Completed,
    json!({"pattern": "*.rs"}),
    None,
    "Found files matching *.rs",
    None
);
mt_label_case!(
    find_matrix_path_wins_and_counts_files,
    "find",
    ToolCallStatus::Completed,
    json!({"path": "src/**", "pattern": "ignored"}),
    Some(json!({"details": {"files": ["a"]}})),
    "Found files matching src/**",
    Some("1 file")
);
mt_label_case!(
    glob_matrix_explicit_zero_count,
    "glob",
    ToolCallStatus::Completed,
    json!({"pattern": "*.rs"}),
    Some(json!({"details": {"files": ["a"], "fileCount": 0}})),
    "Found files matching *.rs",
    Some("0 files")
);
mt_label_case!(
    glob_matrix_invalid_count_falls_back,
    "glob",
    ToolCallStatus::Completed,
    json!({"pattern": "*.rs"}),
    Some(json!({"details": {"files": ["a", "b"], "fileCount": "3"}})),
    "Found files matching *.rs",
    Some("2 files")
);
mt_label_case!(
    glob_matrix_non_array_files,
    "glob",
    ToolCallStatus::Completed,
    json!({"pattern": "*.rs"}),
    Some(json!({"details": {"files": "a.rs"}})),
    "Found files matching *.rs",
    None
);
mt_label_case!(
    glob_matrix_empty_files_list,
    "glob",
    ToolCallStatus::Completed,
    json!({"pattern": "*.rs"}),
    Some(json!({"details": {"files": []}})),
    "Found files matching *.rs",
    Some("0 files")
);
mt_label_case!(
    todo_matrix_init_two_tasks,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "init"}),
    Some(
        json!({"details": {"phases": [{"name": "P", "tasks": [{"content": "a"}, {"content": "b"}]}]}})
    ),
    "Planned 2 tasks",
    Some("0/2 done")
);
mt_label_case!(
    todo_matrix_init_one_done,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "init"}),
    Some(
        json!({"details": {"phases": [{"name": "P", "tasks": [{"content": "a", "status": "completed"}]}]}})
    ),
    "Planned 1 task",
    Some("1/1 done")
);
mt_label_case!(
    todo_matrix_init_empty_phases,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "init"}),
    Some(json!({"details": {"phases": []}})),
    "Updated the todo list",
    None
);
mt_label_case!(
    todo_matrix_start,
    "todo",
    ToolCallStatus::InProgress,
    json!({"op": "start", "task": "Read"}),
    None,
    "Started Read",
    None
);
mt_label_case!(
    todo_matrix_done,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "done", "task": "Write"}),
    None,
    "Finished Write",
    None
);
mt_label_case!(
    todo_matrix_drop,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "drop", "task": "Old"}),
    None,
    "Dropped Old",
    None
);
mt_label_case!(
    todo_matrix_rm,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "rm", "task": "Old"}),
    None,
    "Dropped Old",
    None
);
mt_label_case!(
    todo_matrix_append,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "append"}),
    None,
    "Added to the todo list",
    None
);
mt_label_case!(
    todo_matrix_unknown_op,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "sync"}),
    None,
    "Updated the todo list",
    None
);
mt_label_case!(
    todo_matrix_non_string_op,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": 5}),
    None,
    "Updated the todo list",
    None
);
mt_label_case!(
    todo_matrix_start_without_task,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "start"}),
    None,
    "Updated the todo list",
    None
);
mt_label_case!(
    todo_matrix_start_numeric_task,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "start", "task": 7}),
    None,
    "Updated the todo list",
    None
);
mt_label_case!(
    todo_matrix_counts_only_completed,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "done"}),
    Some(
        json!({"details": {"phases": [{"name": "P", "tasks": [{"content": "a", "status": "completed"}, {"content": "b", "status": "done"}, {"content": "c", "status": "in_progress"}, {"content": "d", "status": "abandoned"}]}]}})
    ),
    "Updated the todo list",
    Some("2/4 done")
);
mt_label_case!(
    ask_matrix_pending,
    "ask",
    ToolCallStatus::Pending,
    json!({}),
    None,
    "Asking you",
    None
);
mt_label_case!(
    ask_matrix_completed,
    "ask",
    ToolCallStatus::Completed,
    json!({}),
    None,
    "Asked you",
    None
);
mt_label_case!(
    ask_matrix_failed,
    "ask",
    ToolCallStatus::Failed,
    json!({}),
    None,
    "Asked you",
    None
);
mt_label_case!(
    web_search_matrix_pending,
    "web_search",
    ToolCallStatus::InProgress,
    json!({"query": "rust"}),
    None,
    "Searching the web for “rust”",
    None
);
mt_label_case!(
    web_search_matrix_two_sources,
    "web_search",
    ToolCallStatus::Completed,
    json!({"query": "rust"}),
    Some(
        json!({"details": {"response": {"provider": "exa", "sources": [{"title": "A", "url": "u1"}, {"title": "B", "url": "u2"}]}}})
    ),
    "Searched the web for “rust”",
    Some("2 sources · exa")
);
mt_label_case!(
    web_search_matrix_zero_sources,
    "web_search",
    ToolCallStatus::Completed,
    json!({"query": "x"}),
    Some(json!({"details": {"response": {"provider": "p", "sources": []}}})),
    "Searched the web for “x”",
    Some("0 sources · p")
);
mt_label_case!(
    web_search_matrix_one_source,
    "web_search",
    ToolCallStatus::Completed,
    json!({"query": "x"}),
    Some(json!({"details": {"response": {"provider": "p", "sources": [{"url": "u"}]}}})),
    "Searched the web for “x”",
    Some("1 source · p")
);
mt_label_case!(
    web_search_matrix_provider_non_string,
    "web_search",
    ToolCallStatus::Completed,
    json!({"query": "x"}),
    Some(json!({"details": {"response": {"provider": 5}}})),
    "Searched the web for “x”",
    None
);
mt_label_case!(
    web_search_matrix_error_summary,
    "web_search",
    ToolCallStatus::Completed,
    json!({"query": "x"}),
    Some(json!({"details": {"error": "rate limited", "response": {"provider": "p"}}})),
    "Searched the web for “x”",
    Some("failed")
);
mt_label_case!(
    web_search_matrix_pending_error_summary,
    "web_search",
    ToolCallStatus::InProgress,
    json!({"query": "x"}),
    Some(json!({"details": {"error": "down"}})),
    "Searching the web for “x”",
    Some("failed")
);
mt_label_case!(
    web_search_matrix_failed_status_without_error,
    "web_search",
    ToolCallStatus::Failed,
    json!({"query": "x"}),
    None,
    "Searched the web for “x”",
    None
);
mt_label_case!(
    web_search_matrix_null_error_key_is_failure,
    "web_search",
    ToolCallStatus::Completed,
    json!({"query": "x"}),
    Some(json!({"details": {"error": null, "response": {"provider": "p"}}})),
    "Searched the web for “x”",
    Some("0 sources · p")
);
mt_label_case!(
    fetch_matrix_pending,
    "fetch",
    ToolCallStatus::InProgress,
    json!({"url": "https://a.example/x?y=1"}),
    None,
    "Fetching https://a.example/x?y=1",
    None
);
mt_label_case!(
    fetch_matrix_completed,
    "fetch",
    ToolCallStatus::Completed,
    json!({"url": "https://a.example"}),
    None,
    "Fetched https://a.example",
    None
);
mt_label_case!(
    web_fetch_matrix_pending,
    "web_fetch",
    ToolCallStatus::Pending,
    json!({"url": "https://b.example"}),
    None,
    "Fetching https://b.example",
    None
);
mt_label_case!(
    web_fetch_matrix_completed,
    "web_fetch",
    ToolCallStatus::Completed,
    json!({"url": "https://b.example"}),
    None,
    "Fetched https://b.example",
    None
);
mt_label_case!(
    fetch_matrix_failed_uses_past_tense,
    "fetch",
    ToolCallStatus::Failed,
    json!({"url": "https://c.example"}),
    None,
    "Fetched https://c.example",
    None
);
mt_label_case!(
    fetch_matrix_empty_url,
    "fetch",
    ToolCallStatus::Completed,
    json!({"url": ""}),
    None,
    "Fetched ",
    None
);
mt_label_case!(
    fetch_matrix_unicode_url,
    "fetch",
    ToolCallStatus::Completed,
    json!({"url": "https://пример.рф/путь"}),
    None,
    "Fetched https://пример.рф/путь",
    None
);

mt_body_case!(
    bash_matrix_body_command_and_result,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": "  echo hi\nsecond  "}),
    Some(json!({"content": [{"type": "text", "text": "out\n[took 5ms]\nmore"}]})),
    OmpToolBody::Command {
        command: "echo hi\nsecond".into(),
        output: Some("out\nmore".into())
    }
);
mt_body_case!(
    bash_matrix_body_timing_only_output,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": "ls"}),
    Some(json!({"content": [{"type": "text", "text": "[took 3ms]"}]})),
    OmpToolBody::Command {
        command: "ls".into(),
        output: None
    }
);
mt_body_case!(
    bash_matrix_body_failed_keeps_command_and_error,
    "bash",
    ToolCallStatus::Failed,
    json!({"command": "ls"}),
    Some(json!({"content": [{"type": "text", "text": "err"}]})),
    OmpToolBody::Command {
        command: "ls".into(),
        output: Some("err".into())
    }
);
mt_body_case!(
    bash_matrix_body_pending_keeps_early_output,
    "bash",
    ToolCallStatus::Pending,
    json!({"command": "ls"}),
    Some(json!({"content": [{"type": "text", "text": "early"}]})),
    OmpToolBody::Command {
        command: "ls".into(),
        output: Some("early".into())
    }
);
mt_body_case!(
    read_matrix_body_numbers,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs"}),
    Some(
        json!({"details": {"displayContent": {"text": "one\ntwo\nthree", "lineNumbers": [5, 9]}}})
    ),
    lines(&[(Some(5), "one"), (Some(9), "two"), (None, "three")])
);
mt_body_case!(
    read_matrix_body_start_line_zero,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs"}),
    Some(json!({"details": {"displayContent": {"text": "a\nb", "startLine": 0}}})),
    lines(&[(Some(0), "a"), (Some(1), "b")])
);
mt_body_case!(
    read_matrix_body_empty_text,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs"}),
    Some(json!({"details": {"displayContent": {"text": ""}}})),
    OmpToolBody::Lines(Vec::new())
);
mt_body_case!(
    read_matrix_body_trailing_newline,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs"}),
    Some(json!({"details": {"displayContent": {"text": "a\n"}}})),
    lines(&[(None, "a")])
);
mt_body_case!(
    read_matrix_body_non_array_numbers_use_start,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs"}),
    Some(
        json!({"details": {"displayContent": {"text": "x\ny", "lineNumbers": "5", "startLine": 7}}})
    ),
    lines(&[(Some(7), "x"), (Some(8), "y")])
);
mt_body_case!(
    read_matrix_body_negative_numbers_fall_through,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs"}),
    Some(json!({"details": {"displayContent": {"text": "a\nb\nc", "lineNumbers": [-1, "2", 3]}}})),
    lines(&[(None, "a"), (None, "b"), (Some(3), "c")])
);
mt_body_case!(
    read_matrix_body_partial_numbers_then_start,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs"}),
    Some(
        json!({"details": {"displayContent": {"text": "a\nb\nc", "lineNumbers": [5, 9], "startLine": 40}}})
    ),
    lines(&[(Some(5), "a"), (Some(9), "b"), (Some(42), "c")])
);
mt_body_case!(
    read_matrix_body_non_object_display,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs"}),
    Some(json!({"details": {"displayContent": "text"}})),
    OmpToolBody::Default
);
mt_body_case!(
    read_matrix_body_numeric_text,
    "read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs"}),
    Some(json!({"details": {"displayContent": {"text": 5}}})),
    OmpToolBody::Default
);
mt_body_case!(
    read_matrix_body_failed_default,
    "read",
    ToolCallStatus::Failed,
    json!({"path": "a.rs"}),
    Some(json!({"details": {"displayContent": {"text": "a"}}})),
    OmpToolBody::Default
);
mt_body_case!(
    write_matrix_body_empty_content,
    "write",
    ToolCallStatus::Completed,
    json!({"path": "a.txt", "content": ""}),
    None,
    OmpToolBody::Lines(Vec::new())
);
mt_body_case!(
    write_matrix_body_missing_content,
    "write",
    ToolCallStatus::Completed,
    json!({"path": "a.txt"}),
    None,
    OmpToolBody::Default
);
mt_body_case!(
    write_matrix_body_unicode_lines,
    "write",
    ToolCallStatus::Completed,
    json!({"path": "a.txt", "content": "один\nдва"}),
    None,
    lines(&[(Some(1), "один"), (Some(2), "два")])
);
mt_body_case!(
    write_matrix_body_crlf_lines,
    "write",
    ToolCallStatus::Completed,
    json!({"path": "a.txt", "content": "a\r\nb"}),
    None,
    lines(&[(Some(1), "a"), (Some(2), "b")])
);
mt_body_case!(
    write_matrix_body_single_line,
    "write",
    ToolCallStatus::InProgress,
    json!({"path": "a.txt", "content": "solo"}),
    None,
    lines(&[(Some(1), "solo")])
);
mt_body_case!(
    write_matrix_body_failed_default,
    "write",
    ToolCallStatus::Failed,
    json!({"path": "a.txt", "content": "x"}),
    None,
    OmpToolBody::Default
);
mt_body_case!(
    grep_matrix_body_display_lines,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x"}),
    Some(json!({"details": {"displayContent": "a.rs:1: x\nb.rs:2: x"}})),
    lines(&[(None, "a.rs:1: x"), (None, "b.rs:2: x")])
);
mt_body_case!(
    grep_matrix_body_empty_display,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x"}),
    Some(json!({"details": {"displayContent": ""}})),
    OmpToolBody::Lines(Vec::new())
);
mt_body_case!(
    grep_matrix_body_result_fallback,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x"}),
    Some(json!({"content": [{"type": "text", "text": "c.rs:3: x\n[took 1s]"}]})),
    lines(&[(None, "c.rs:3: x")])
);
mt_body_case!(
    grep_matrix_body_non_string_display_falls_back,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x"}),
    Some(json!({"details": {"displayContent": 5}, "content": [{"type": "text", "text": "hit"}]})),
    lines(&[(None, "hit")])
);
mt_body_case!(
    grep_matrix_body_missing_content,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x"}),
    None,
    OmpToolBody::Default
);
mt_body_case!(
    grep_matrix_body_failed_default,
    "grep",
    ToolCallStatus::Failed,
    json!({"pattern": "x"}),
    Some(json!({"details": {"displayContent": "hit"}})),
    OmpToolBody::Default
);
mt_body_case!(
    ast_grep_matrix_body_result,
    "ast_grep",
    ToolCallStatus::Completed,
    json!({"pattern": "x"}),
    Some(json!({"content": [{"type": "text", "text": "src/a.rs:1: x"}]})),
    lines(&[(None, "src/a.rs:1: x")])
);
mt_body_case!(
    glob_matrix_body_filters_non_strings,
    "glob",
    ToolCallStatus::Completed,
    json!({"pattern": "*.rs"}),
    Some(json!({"details": {"files": ["a.rs", 3, "b.rs", null]}})),
    OmpToolBody::Files(vec!["a.rs".into(), "b.rs".into()])
);
mt_body_case!(
    glob_matrix_body_non_array,
    "glob",
    ToolCallStatus::Completed,
    json!({"pattern": "*.rs"}),
    Some(json!({"details": {"files": "a.rs"}})),
    OmpToolBody::Default
);
mt_body_case!(
    glob_matrix_body_empty_files,
    "glob",
    ToolCallStatus::Completed,
    json!({"pattern": "*.rs"}),
    Some(json!({"details": {"files": []}})),
    OmpToolBody::Files(Vec::new())
);
mt_body_case!(
    glob_matrix_body_failed_default,
    "glob",
    ToolCallStatus::Failed,
    json!({"pattern": "*.rs"}),
    Some(json!({"details": {"files": ["a.rs"]}})),
    OmpToolBody::Default
);
mt_body_case!(
    todo_matrix_body_phases,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "init"}),
    Some(todo_output(
        json!([{"name": "P", "tasks": [{"content": "a", "status": "in_progress"}, {"content": "b", "status": "done"}]}])
    )),
    OmpToolBody::Todo(vec![TodoPhase {
        name: "P".into(),
        tasks: vec![
            TodoTask {
                content: "a".into(),
                status: TodoStatus::InProgress
            },
            TodoTask {
                content: "b".into(),
                status: TodoStatus::Completed
            }
        ]
    }])
);
mt_body_case!(
    todo_matrix_body_invalid_phases_default,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "init"}),
    Some(todo_output(json!([{"name": "P"}]))),
    OmpToolBody::Default
);
mt_body_case!(
    todo_matrix_body_keeps_valid_phase,
    "todo",
    ToolCallStatus::Completed,
    json!({"op": "init"}),
    Some(todo_output(
        json!([{"name": "Good", "tasks": [{"content": "a"}]}, {"tasks": []}])
    )),
    OmpToolBody::Todo(vec![TodoPhase {
        name: "Good".into(),
        tasks: vec![TodoTask {
            content: "a".into(),
            status: TodoStatus::Pending
        }]
    }])
);
mt_body_case!(
    todo_matrix_body_failed_default,
    "todo",
    ToolCallStatus::Failed,
    json!({"op": "init"}),
    Some(todo_output(
        json!([{"name": "P", "tasks": [{"content": "a"}]}])
    )),
    OmpToolBody::Default
);
mt_body_case!(
    ask_matrix_body_answers_other_types,
    "ask",
    ToolCallStatus::Completed,
    json!({}),
    Some(
        json!({"details": {"answers": [{"question": "N?", "answer": 42}, {"question": "F?", "answer": 1.5}, {"question": "Z?", "answer": null}, {"question": "O?", "answer": {"a": 1}}]}})
    ),
    OmpToolBody::Answers(vec![
        Answer {
            question: "N?".into(),
            answer: "42".into()
        },
        Answer {
            question: "F?".into(),
            answer: "1.5".into()
        },
        Answer {
            question: "Z?".into(),
            answer: "null".into()
        },
        Answer {
            question: "O?".into(),
            answer: "{\"a\":1}".into()
        }
    ])
);
mt_body_case!(
    ask_matrix_body_empty_answers,
    "ask",
    ToolCallStatus::Completed,
    json!({}),
    Some(json!({"details": {"answers": []}})),
    OmpToolBody::Default
);
mt_body_case!(
    ask_matrix_body_non_array_answers,
    "ask",
    ToolCallStatus::Completed,
    json!({}),
    Some(json!({"details": {"answers": {"question": "Q", "answer": "A"}}})),
    OmpToolBody::Default
);
mt_body_case!(
    ask_matrix_body_failed_default,
    "ask",
    ToolCallStatus::Failed,
    json!({}),
    Some(json!({"details": {"answers": [{"question": "Q", "answer": "A"}]}})),
    OmpToolBody::Default
);
mt_body_case!(
    web_search_matrix_body_sources,
    "web_search",
    ToolCallStatus::Completed,
    json!({"query": "x"}),
    Some(
        json!({"details": {"response": {"provider": "p", "sources": [{"title": "T", "url": "u"}, {"url": "v"}]}}})
    ),
    OmpToolBody::Sources(vec![
        Source {
            title: "T".into(),
            url: "u".into()
        },
        Source {
            title: "".into(),
            url: "v".into()
        }
    ])
);
mt_body_case!(
    web_search_matrix_body_title_non_string,
    "web_search",
    ToolCallStatus::Completed,
    json!({"query": "x"}),
    Some(json!({"details": {"response": {"sources": [{"title": 5, "url": "u"}]}}})),
    OmpToolBody::Sources(vec![Source {
        title: "".into(),
        url: "u".into()
    }])
);
mt_body_case!(
    web_search_matrix_body_missing_url_dropped,
    "web_search",
    ToolCallStatus::Completed,
    json!({"query": "x"}),
    Some(
        json!({"details": {"response": {"sources": [{"title": "No url"}, {"title": "Ok", "url": "u"}]}}})
    ),
    OmpToolBody::Sources(vec![Source {
        title: "Ok".into(),
        url: "u".into()
    }])
);
mt_body_case!(
    web_search_matrix_body_failed_default,
    "web_search",
    ToolCallStatus::Failed,
    json!({"query": "x"}),
    Some(json!({"details": {"response": {"sources": [{"url": "u"}]}}})),
    OmpToolBody::Default
);
mt_body_case!(
    web_search_matrix_body_sources_non_array,
    "web_search",
    ToolCallStatus::Completed,
    json!({"query": "x"}),
    Some(json!({"details": {"response": {"sources": "u"}}})),
    OmpToolBody::Default
);
mt_body_case!(
    fetch_matrix_body_default,
    "fetch",
    ToolCallStatus::Completed,
    json!({"url": "https://a.example"}),
    Some(json!({"content": [{"type": "text", "text": "body"}]})),
    OmpToolBody::Default
);

mt_none_case!(
    bash_matrix_missing_command,
    "bash",
    ToolCallStatus::Completed,
    json!({}),
    None
);
mt_none_case!(
    bash_matrix_null_command,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": null}),
    None
);
mt_none_case!(
    bash_matrix_numeric_command,
    "bash",
    ToolCallStatus::Completed,
    json!({"command": 5}),
    None
);
mt_none_case!(
    read_matrix_missing_path,
    "read",
    ToolCallStatus::Completed,
    json!({}),
    None
);
mt_none_case!(
    read_matrix_null_path,
    "read",
    ToolCallStatus::Completed,
    json!({"path": null}),
    None
);
mt_none_case!(
    write_matrix_missing_path,
    "write",
    ToolCallStatus::Completed,
    json!({"content": "x"}),
    None
);
mt_none_case!(
    grep_matrix_missing_pattern,
    "grep",
    ToolCallStatus::Completed,
    json!({"path": "src"}),
    None
);
mt_none_case!(
    grep_matrix_null_pattern,
    "grep",
    ToolCallStatus::Completed,
    json!({"pattern": null}),
    None
);
mt_none_case!(
    ast_grep_matrix_missing_pattern,
    "ast_grep",
    ToolCallStatus::Completed,
    json!({"path": "src"}),
    None
);
mt_none_case!(
    glob_matrix_missing_path_and_pattern,
    "glob",
    ToolCallStatus::Completed,
    json!({}),
    None
);
mt_none_case!(
    find_matrix_missing_path_and_pattern,
    "find",
    ToolCallStatus::Completed,
    json!({}),
    None
);
mt_none_case!(
    web_search_matrix_missing_query,
    "web_search",
    ToolCallStatus::Completed,
    json!({}),
    None
);
mt_none_case!(
    web_search_matrix_numeric_query,
    "web_search",
    ToolCallStatus::Completed,
    json!({"query": 5}),
    None
);
mt_none_case!(
    fetch_matrix_missing_url,
    "fetch",
    ToolCallStatus::Completed,
    json!({}),
    None
);
mt_none_case!(
    web_fetch_matrix_null_url,
    "web_fetch",
    ToolCallStatus::Completed,
    json!({"url": null}),
    None
);
mt_none_case!(
    read_matrix_uppercase_name_unknown,
    "Read",
    ToolCallStatus::Completed,
    json!({"path": "a.rs"}),
    None
);
mt_none_case!(
    bash_matrix_padded_name_unknown,
    " bash",
    ToolCallStatus::Completed,
    json!({"command": "ls"}),
    None
);

#[test]
fn tool_matrix_missing_name_or_input_reads_as_any_agents() {
    let tool = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({"command": "ls"}),
        None,
    );
    let mut no_name = tool.clone();
    no_name.tool_name = None;
    assert_eq!(tool_view(&no_name), None);
    let mut no_input = tool;
    no_input.raw_input = None;
    assert_eq!(tool_view(&no_input), None);
    let mut empty_name = omp_tool(
        "",
        ToolCallStatus::Completed,
        json!({"command": "ls"}),
        None,
    );
    assert_eq!(tool_view(&empty_name), None);
    empty_name.tool_name = Some("bash".into());
    assert!(tool_view(&empty_name).is_some());
}

#[test]
fn tool_matrix_malformed_details_are_ignored() {
    let list_output = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({"command": "ls"}),
        Some(json!([])),
    );
    let view = tool_view(&list_output).unwrap();
    assert_eq!(view.summary, None);
    assert_eq!(
        view.body,
        OmpToolBody::Command {
            command: "ls".into(),
            output: None
        }
    );
    let string_details = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({"command": "ls"}),
        Some(json!({"details": "oops"})),
    );
    assert_eq!(tool_view(&string_details).unwrap().summary, None);
    let null_details = omp_tool(
        "read",
        ToolCallStatus::Completed,
        json!({"path": "a.rs"}),
        Some(json!({"details": null})),
    );
    assert_eq!(tool_view(&null_details).unwrap().body, OmpToolBody::Default);
    let negative_total = omp_tool(
        "read",
        ToolCallStatus::Completed,
        json!({"path": "a.rs"}),
        Some(json!({"details": {"totalLines": -4}})),
    );
    assert_eq!(tool_view(&negative_total).unwrap().summary, None);
}

#[test]
fn tool_matrix_bash_uses_shown_output_when_result_is_missing() {
    let mut tool = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({"command": "ls"}),
        None,
    );
    tool.output = Some("shown".into());
    let view = tool_view(&tool).unwrap();
    assert_eq!(
        view.body,
        OmpToolBody::Command {
            command: "ls".into(),
            output: Some("shown".into())
        }
    );
}

#[test]
fn tool_matrix_ask_reads_question_fallbacks() {
    let view = done(
        "ask",
        json!({}),
        json!({"details": {"answers": [
            {"question": "", "name": "ignored", "answer": "empty question"},
            {"question": null, "name": "fallback", "answer": "dropped"},
            {"name": "only name", "answer": "named"},
            {"name": "", "answer": "empty name"},
            {"question": 7, "name": "bad", "answer": "dropped"}
        ]}}),
    );
    assert_eq!(
        view.body,
        OmpToolBody::Answers(vec![
            Answer {
                question: "".into(),
                answer: "empty question".into()
            },
            Answer {
                question: "only name".into(),
                answer: "named".into()
            },
            Answer {
                question: "".into(),
                answer: "empty name".into()
            },
        ])
    );
}

#[test]
fn tool_matrix_todo_phase_needs_string_name_and_tasks_array() {
    assert_eq!(
        todo_phase(&json!({"name": "", "tasks": []})).map(|phase| phase.name.to_string()),
        Some(String::new())
    );
    assert_eq!(todo_phase(&json!({"name": 5, "tasks": []})), None);
    assert_eq!(todo_phase(&json!({"name": "x", "tasks": "nope"})), None);
    let phase = todo_phase(
        &json!({"name": "x", "tasks": [{"content": 5, "status": "completed"}, {"content": "ok"}]}),
    )
    .unwrap();
    assert_eq!(phase.tasks.len(), 1);
    assert_eq!(phase.tasks[0].content.as_ref(), "ok");
    assert_eq!(phase.tasks[0].status, TodoStatus::Pending);
}

#[test]
fn agent_file_rejects_empty_document() {
    assert_eq!(parse_agent_file("", AgentSource::User), None);
}

#[test]
fn agent_file_rejects_missing_opening_delimiter() {
    assert_eq!(parse_agent_file("name: x\n---\n", AgentSource::User), None);
}

#[test]
fn agent_file_accepts_padded_opening_delimiter() {
    assert_eq!(
        parse_agent_file("  ---  \nname: x\n---\n", AgentSource::User)
            .map(|agent| agent.name.as_ref().to_string()),
        Some("x".to_string())
    );
}

#[test]
fn agent_file_rejects_blank_line_before_opening_delimiter() {
    assert_eq!(
        parse_agent_file("\n---\nname: x\n---\n", AgentSource::User),
        None
    );
}

#[test]
fn agent_file_accepts_missing_closing_delimiter() {
    let agent = parse_agent_file("---\nname: x\n", AgentSource::User).unwrap();
    assert_eq!(agent.name.as_ref(), "x");
    assert!(agent.models.is_empty());
}

#[test]
fn agent_file_closing_delimiter_may_be_padded() {
    let agent = parse_agent_file(
        "---\nname: x\n  ---  \ndescription: in body\n",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(agent.description, None);
}

#[test]
fn agent_file_ignores_body_duplicate_name() {
    let agent = parse_agent_file(
        "---\nname: front\n---\nname: body\nmodel: body/model\n",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(agent.name.as_ref(), "front");
    assert!(agent.models.is_empty());
}

#[test]
fn agent_file_delimiter_alone_has_no_name() {
    assert_eq!(parse_agent_file("---", AgentSource::User), None);
    assert_eq!(parse_agent_file("---\n---", AgentSource::User), None);
}

#[test]
fn agent_file_trims_name_value() {
    let agent = parse_agent_file("---\nname:   spaced   \n---", AgentSource::User).unwrap();
    assert_eq!(agent.name.as_ref(), "spaced");
}

#[test]
fn agent_file_keeps_spaces_inside_quoted_name() {
    let agent = parse_agent_file("---\nname: \" x \"\n---", AgentSource::User).unwrap();
    assert_eq!(agent.name.as_ref(), " x ");
}

#[test]
fn agent_file_unquotes_single_quoted_name() {
    let agent = parse_agent_file("---\nname: 'x'\n---", AgentSource::User).unwrap();
    assert_eq!(agent.name.as_ref(), "x");
}

#[test]
fn agent_file_keeps_mismatched_quotes() {
    for (raw, expected) in [
        ("\"half", "\"half"),
        ("'half", "'half"),
        ("\"half'", "\"half'"),
        ("'half\"", "'half\""),
    ] {
        let agent = parse_agent_file(&format!("---\nname: {raw}\n---"), AgentSource::User).unwrap();
        assert_eq!(agent.name.as_ref(), expected);
    }
}

#[test]
fn agent_file_description_may_contain_colons() {
    let agent =
        parse_agent_file("---\nname: x\ndescription: a: b: c\n---", AgentSource::User).unwrap();
    assert_eq!(agent.description.as_deref(), Some("a: b: c"));
}

#[test]
fn agent_file_empty_description_is_none() {
    let agent = parse_agent_file("---\nname: x\ndescription: \n---", AgentSource::User).unwrap();
    assert_eq!(agent.description, None);
    let quoted =
        parse_agent_file("---\nname: x\ndescription: \"\"\n---", AgentSource::User).unwrap();
    assert_eq!(quoted.description, None);
}

#[test]
fn agent_file_empty_thinking_is_none() {
    let agent =
        parse_agent_file("---\nname: x\nthinkingLevel: \"\"\n---", AgentSource::User).unwrap();
    assert_eq!(agent.thinking, None);
    assert!(agent.models.is_empty());
}

#[test]
fn agent_file_reads_thinking_level() {
    let agent =
        parse_agent_file("---\nname: x\nthinkingLevel: xhigh\n---", AgentSource::User).unwrap();
    assert_eq!(agent.thinking.as_deref(), Some("xhigh"));
}

#[test]
fn agent_file_ignores_unknown_keys() {
    let agent = parse_agent_file(
        "---\nname: x\ntools:\n  - read\nspawns:\n  - scout\ncolor: blue\n---",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(agent.name.as_ref(), "x");
    assert!(agent.models.is_empty());
    assert_eq!(agent.description, None);
}

#[test]
fn agent_file_ignores_empty_key_lines() {
    let agent = parse_agent_file("---\n: orphan\nname: x\n---", AgentSource::User).unwrap();
    assert_eq!(agent.name.as_ref(), "x");
}

#[test]
fn agent_file_skips_indented_nested_keys() {
    let agent = parse_agent_file(
        "---\nmeta:\n  name: nested\nname: top\n  description: nested\n---",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(agent.name.as_ref(), "top");
    assert_eq!(agent.description, None);
}

#[test]
fn agent_file_ignores_list_item_before_any_key() {
    let agent = parse_agent_file("---\n- stray\nname: x\n---", AgentSource::User).unwrap();
    assert_eq!(agent.name.as_ref(), "x");
    assert!(agent.models.is_empty());
}

#[test]
fn agent_file_block_models_unquote_items() {
    let agent = parse_agent_file(
        "---\nname: x\nmodel:\n  - 'a/b'\n  - \"@smol\"\n---",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(
        agent
            .models
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["a/b", "@smol"]
    );
}

#[test]
fn agent_file_inline_models_strip_brackets() {
    let agent = parse_agent_file(
        "---\nname: x\nmodel: [a/b, \"c/d\"]\n---",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(
        agent
            .models
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["a/b", "c/d"]
    );
}

#[test]
fn agent_file_inline_models_drop_empty_entries() {
    let agent =
        parse_agent_file("---\nname: x\nmodel: [a/b, , c/d,]\n---", AgentSource::User).unwrap();
    assert_eq!(
        agent
            .models
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["a/b", "c/d"]
    );
}

#[test]
fn agent_file_inline_models_empty_list_is_empty() {
    let agent = parse_agent_file("---\nname: x\nmodel: []\n---", AgentSource::User).unwrap();
    assert!(agent.models.is_empty());
}

#[test]
fn agent_file_block_list_after_model_value_uses_value() {
    let agent = parse_agent_file(
        "---\nname: x\nmodel: top/model\n  - nested/model\n---",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(
        agent
            .models
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["top/model"]
    );
}

#[test]
fn agent_file_block_list_under_other_key_is_not_a_model() {
    let agent = parse_agent_file(
        "---\nname: x\ntools:\n  - read\nmodel: a/b\n---",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(
        agent
            .models
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["a/b"]
    );
}

#[test]
fn agent_file_first_repeated_model_wins() {
    let agent = parse_agent_file(
        "---\nname: x\nmodel: first/m\nmodel: second/m\n---",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(
        agent
            .models
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["first/m"]
    );
}

#[test]
fn agent_file_first_repeated_description_wins() {
    let agent = parse_agent_file(
        "---\nname: x\ndescription: first\ndescription: second\n---",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(agent.description.as_deref(), Some("first"));
}

#[test]
fn agent_file_unicode_description_and_models() {
    let agent = parse_agent_file(
        "---\nname: разведчик\ndescription: Ищет 🔍\nmodel: [\"провайдер/модель\"]\n---",
        AgentSource::Project,
    )
    .unwrap();
    assert_eq!(agent.name.as_ref(), "разведчик");
    assert_eq!(agent.description.as_deref(), Some("Ищет 🔍"));
    assert_eq!(
        agent
            .models
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["провайдер/модель"]
    );
}

#[test]
fn agent_file_windows_newlines_read_all_fields() {
    let agent = parse_agent_file(
        "---\r\nname: win\r\ndescription: line\r\nthinkingLevel: low\r\nmodel: a/b\r\n---\r\n",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(agent.name.as_ref(), "win");
    assert_eq!(agent.description.as_deref(), Some("line"));
    assert_eq!(agent.thinking.as_deref(), Some("low"));
    assert_eq!(
        agent
            .models
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["a/b"]
    );
}

#[test]
fn agent_file_tab_indented_nested_key_skipped() {
    let agent = parse_agent_file(
        "---\nmeta:\n\tname: nested\nname: top\n---",
        AgentSource::User,
    )
    .unwrap();
    assert_eq!(agent.name.as_ref(), "top");
}

#[test]
fn agent_file_empty_quoted_name_is_missing() {
    assert_eq!(
        parse_agent_file("---\nname: \"\"\n---", AgentSource::User),
        None
    );
    assert_eq!(
        parse_agent_file("---\nname: ''\n---", AgentSource::User),
        None
    );
    assert_eq!(
        parse_agent_file("---\nname:    \n---", AgentSource::User),
        None
    );
}

#[test]
fn agent_file_line_without_colon_is_ignored() {
    let agent = parse_agent_file("---\njunk line\nname: x\n---", AgentSource::User).unwrap();
    assert_eq!(agent.name.as_ref(), "x");
}

#[test]
fn split_thinking_reads_off_level() {
    assert_eq!(split_thinking("a/b:off"), ("a/b", Some("off")));
}

#[test]
fn split_thinking_reads_minimal_level() {
    assert_eq!(split_thinking("a/b:minimal"), ("a/b", Some("minimal")));
}

#[test]
fn split_thinking_reads_low_level() {
    assert_eq!(split_thinking("a/b:low"), ("a/b", Some("low")));
}

#[test]
fn split_thinking_reads_medium_level() {
    assert_eq!(split_thinking("a/b:medium"), ("a/b", Some("medium")));
}

#[test]
fn split_thinking_reads_high_level() {
    assert_eq!(split_thinking("a/b:high"), ("a/b", Some("high")));
}

#[test]
fn split_thinking_reads_xhigh_level() {
    assert_eq!(split_thinking("a/b:xhigh"), ("a/b", Some("xhigh")));
}

#[test]
fn split_thinking_reads_auto_level() {
    assert_eq!(split_thinking("a/b:auto"), ("a/b", Some("auto")));
}

#[test]
fn split_thinking_keeps_unknown_level() {
    assert_eq!(split_thinking("a/b:turbo"), ("a/b:turbo", None));
}

#[test]
fn split_thinking_is_case_sensitive() {
    assert_eq!(split_thinking("a/b:High"), ("a/b:High", None));
    assert_eq!(split_thinking("a/b:AUTO"), ("a/b:AUTO", None));
}

#[test]
fn split_thinking_empty_level_stays() {
    assert_eq!(split_thinking("a/b:"), ("a/b:", None));
}

#[test]
fn split_thinking_without_colon_stays() {
    assert_eq!(split_thinking("plain"), ("plain", None));
    assert_eq!(split_thinking(""), ("", None));
}

#[test]
fn split_thinking_splits_only_the_last_colon() {
    assert_eq!(
        split_thinking("ollama/qwen:7b:low"),
        ("ollama/qwen:7b", Some("low"))
    );
    assert_eq!(
        split_thinking("ollama/qwen:low:7b"),
        ("ollama/qwen:low:7b", None)
    );
}

#[test]
fn split_thinking_requires_no_spaces_around_level() {
    assert_eq!(split_thinking("a/b:low "), ("a/b:low ", None));
    assert_eq!(split_thinking("a/b: low"), ("a/b: low", None));
}

#[test]
fn extensions_ignore_non_object_response() {
    assert!(parse_extensions(&json!([])).is_empty());
    assert!(parse_extensions(&json!("extensions")).is_empty());
    assert!(parse_extensions(&json!(5)).is_empty());
    assert!(parse_extensions(&json!({"extensions": "none"})).is_empty());
}

#[test]
fn extensions_skip_non_object_entries() {
    let extensions = parse_extensions(&json!({"extensions": [
        "text",
        null,
        {"id": "ok", "name": "Ok", "source": {"provider": "p"}}
    ]}));
    assert_eq!(extensions.len(), 1);
    assert_eq!(extensions[0].id.as_ref(), "ok");
}

#[test]
fn extensions_require_id() {
    let extensions = parse_extensions(&json!({"extensions": [
        {"name": "A", "source": {"provider": "p"}},
        {"id": 5, "name": "B", "source": {"provider": "p"}}
    ]}));
    assert!(extensions.is_empty());
}

#[test]
fn extensions_trim_text_fields() {
    let extensions = parse_extensions(&json!({"extensions": [{
        "id": " id ", "kind": " rule ", "name": " name ",
        "description": " desc ", "state": " shadowed ",
        "source": {"provider": "p", "providerName": " P "}
    }]}));
    assert_eq!(extensions[0].id.as_ref(), "id");
    assert_eq!(extensions[0].kind.as_ref(), "rule");
    assert_eq!(extensions[0].name.as_ref(), "name");
    assert_eq!(extensions[0].description.as_deref(), Some("desc"));
    assert_eq!(extensions[0].state.as_ref(), "shadowed");
    assert_eq!(extensions[0].provider_name.as_ref(), " P ");
}

#[test]
fn extensions_display_name_wins_over_name() {
    let extensions = parse_extensions(&json!({"extensions": [{
        "id": "a", "name": "plain", "displayName": "Shown",
        "source": {"provider": "p"}
    }]}));
    assert_eq!(extensions[0].name.as_ref(), "Shown");
}

#[test]
fn extensions_blank_display_name_falls_back_to_name() {
    let extensions = parse_extensions(&json!({"extensions": [{
        "id": "a", "name": "plain", "displayName": "   ",
        "source": {"provider": "p"}
    }]}));
    assert_eq!(extensions[0].name.as_ref(), "plain");
}

#[test]
fn extensions_require_name_or_display_name() {
    assert!(
        parse_extensions(&json!({"extensions": [
            {"id": "a", "source": {"provider": "p"}},
            {"id": "b", "name": "  ", "displayName": "", "source": {"provider": "p"}}
        ]}))
        .is_empty()
    );
}

#[test]
fn extensions_optional_description_and_kind() {
    let extensions = parse_extensions(&json!({"extensions": [
        {"id": "a", "name": "A", "description": 5, "kind": 5, "source": {"provider": "p"}},
        {"id": "b", "name": "B", "description": "  ", "kind": "  ", "source": {"provider": "p"}}
    ]}));
    assert_eq!(extensions[0].description, None);
    assert_eq!(extensions[0].kind.as_ref(), "");
    assert_eq!(extensions[1].description, None);
    assert_eq!(extensions[1].kind.as_ref(), "");
}

#[test]
fn extensions_require_source_provider() {
    let extensions = parse_extensions(&json!({"extensions": [
        {"id": "a", "name": "A"},
        {"id": "b", "name": "B", "source": {}},
        {"id": "c", "name": "C", "source": {"provider": 5}},
        {"id": "d", "name": "D", "source": "p"}
    ]}));
    assert!(extensions.is_empty());
}

#[test]
fn extensions_provider_name_falls_back_to_provider() {
    let extensions = parse_extensions(&json!({"extensions": [{
        "id": "a", "name": "A", "source": {"provider": "claude"}
    }]}));
    assert_eq!(extensions[0].provider.as_ref(), "claude");
    assert_eq!(extensions[0].provider_name.as_ref(), "claude");
}

#[test]
fn extensions_provider_name_uses_source_name() {
    let extensions = parse_extensions(&json!({"extensions": [{
        "id": "a", "name": "A", "source": {"provider": "claude", "providerName": "Claude Code"}
    }]}));
    assert_eq!(extensions[0].provider_name.as_ref(), "Claude Code");
}

#[test]
fn extensions_provider_name_non_string_falls_back() {
    let extensions = parse_extensions(&json!({"extensions": [{
        "id": "a", "name": "A", "source": {"provider": "omp", "providerName": 5}
    }]}));
    assert_eq!(extensions[0].provider_name.as_ref(), "omp");
}

#[test]
fn extensions_state_defaults_to_active() {
    let extensions = parse_extensions(&json!({"extensions": [
        {"id": "a", "name": "A", "source": {"provider": "p"}},
        {"id": "b", "name": "B", "state": "", "source": {"provider": "p"}},
        {"id": "c", "name": "C", "state": 5, "source": {"provider": "p"}}
    ]}));
    assert!(
        extensions
            .iter()
            .all(|extension| extension.state == "active")
    );
}

#[test]
fn extensions_state_keeps_disabled() {
    let extensions = parse_extensions(&json!({"extensions": [{
        "id": "a", "name": "A", "state": "disabled", "source": {"provider": "p"}
    }]}));
    assert_eq!(extensions[0].state.as_ref(), "disabled");
}

#[test]
fn extensions_keep_unicode_and_order() {
    let extensions = parse_extensions(&json!({"extensions": [
        {"id": "п1", "name": "Правило", "description": "Описание 🧭", "source": {"provider": "p"}},
        {"id": "п2", "name": "Второе", "source": {"provider": "p"}}
    ]}));
    assert_eq!(
        extensions
            .iter()
            .map(|extension| (extension.id.as_ref(), extension.name.as_ref()))
            .collect::<Vec<_>>(),
        [("п1", "Правило"), ("п2", "Второе")]
    );
    assert_eq!(extensions[0].description.as_deref(), Some("Описание 🧭"));
}

#[test]
fn config_value_reads_strings_and_numbers() {
    assert_eq!(config_value(r#"{"value": "text"}"#).unwrap(), json!("text"));
    assert_eq!(config_value(r#"{"value": 42}"#).unwrap(), json!(42));
    assert_eq!(config_value(r#"{"value": -1.5}"#).unwrap(), json!(-1.5));
}

#[test]
fn config_value_reads_booleans_arrays_and_objects() {
    assert_eq!(config_value(r#"{"value": true}"#).unwrap(), json!(true));
    assert_eq!(
        config_value(r#"{"value": [1, "a"]}"#).unwrap(),
        json!([1, "a"])
    );
    assert_eq!(
        config_value(r#"{"value": {"nested": 1}}"#).unwrap(),
        json!({"nested": 1})
    );
}

#[test]
fn config_value_reads_null() {
    assert_eq!(config_value(r#"{"value": null}"#).unwrap(), Value::Null);
    assert_eq!(config_value(r#"{"key": "k"}"#).unwrap(), Value::Null);
}

#[test]
fn config_value_non_object_outputs_are_null() {
    assert_eq!(config_value("[]").unwrap(), Value::Null);
    assert_eq!(config_value("\"text\"").unwrap(), Value::Null);
    assert_eq!(config_value("5").unwrap(), Value::Null);
}

#[test]
fn config_value_trims_whitespace() {
    assert_eq!(
        config_value("\n  {\"value\": \"x\"}  \n").unwrap(),
        json!("x")
    );
}

#[test]
fn config_value_rejects_invalid_json() {
    assert!(config_value("").is_err());
    assert!(config_value("not json").is_err());
    assert!(config_value("{").is_err());
    assert!(config_value("{\"value\": }").is_err());
}

#[test]
fn config_value_ignores_extra_keys() {
    assert_eq!(
        config_value(r#"{"key": "k", "value": "v", "extra": true}"#).unwrap(),
        json!("v")
    );
}

#[test]
fn omp_config_reads_role_text() {
    let config = config(json!({"slow": "p/m"}), json!({}));
    assert_eq!(config.role("slow"), Some("p/m"));
    assert_eq!(config.role("missing"), None);
}

#[test]
fn omp_config_role_non_text_is_none() {
    for value in [
        json!(null),
        json!(5),
        json!(true),
        json!(["p/m"]),
        json!({"id": "p/m"}),
    ] {
        let config = config(json!({"slow": value}), json!({}));
        assert_eq!(config.role("slow"), None);
    }
}

#[test]
fn omp_config_reads_agent_override_text() {
    let config = config(json!({}), json!({"scout": "p/m"}));
    assert_eq!(config.agent_override("scout"), Some("p/m"));
    assert_eq!(config.agent_override("missing"), None);
}

#[test]
fn omp_config_agent_override_non_text_is_none() {
    for value in [json!(null), json!(5), json!(true), json!(["p/m"])] {
        let config = config(json!({}), json!({"scout": value}));
        assert_eq!(config.agent_override("scout"), None);
    }
}

#[test]
fn omp_config_agent_model_prefers_override() {
    let config = config(json!({"default": "d/m"}), json!({"scout": "override/m"}));
    assert_eq!(
        config.agent_model(&agent("scout", &["file/m"])).as_deref(),
        Some("override/m")
    );
}

#[test]
fn omp_config_agent_model_reads_first_file_model() {
    let config = config(json!({}), json!({}));
    assert_eq!(
        config
            .agent_model(&agent("scout", &["first/m", "second/m"]))
            .as_deref(),
        Some("first/m")
    );
}

#[test]
fn omp_config_agent_model_reads_at_role() {
    let config = config(json!({"smol": "small/m", "default": "large/m"}), json!({}));
    assert_eq!(
        config.agent_model(&agent("scout", &["@smol"])).as_deref(),
        Some("small/m")
    );
}

#[test]
fn omp_config_agent_model_missing_role_falls_back_to_default() {
    let config = config(json!({"default": "large/m"}), json!({}));
    assert_eq!(
        config
            .agent_model(&agent("scout", &["@missing"]))
            .as_deref(),
        Some("large/m")
    );
}

#[test]
fn omp_config_agent_model_without_role_or_default_is_none() {
    let config = config(json!({"smol": "small/m"}), json!({}));
    assert_eq!(config.agent_model(&agent("scout", &["@slow"])), None);
    assert_eq!(config.agent_model(&agent("scout", &[])), None);
}

#[test]
fn omp_config_agent_model_override_role_resolves() {
    let config = config(json!({"smol": "small/m"}), json!({"scout": "@smol"}));
    assert_eq!(
        config.agent_model(&agent("scout", &["file/m"])).as_deref(),
        Some("small/m")
    );
}

#[test]
fn omp_config_agent_model_empty_values_stay_empty() {
    let config = config(json!({}), json!({}));
    assert_eq!(
        config.agent_model(&agent("scout", &[""])).as_deref(),
        Some("")
    );
    let config = self::config(json!({}), json!({"scout": ""}));
    assert_eq!(
        config.agent_model(&agent("scout", &["file/m"])).as_deref(),
        Some("")
    );
}

#[test]
fn omp_config_agent_model_ignores_thinking_suffix() {
    let config = config(json!({}), json!({}));
    assert_eq!(
        config
            .agent_model(&agent("scout", &["provider/model:high"]))
            .as_deref(),
        Some("provider/model:high")
    );
}

#[test]
fn parse_command_reads_names_and_arguments() {
    assert_eq!(parse_command("/foo"), Some(("foo", "")));
    assert_eq!(parse_command("/foo bar"), Some(("foo", "bar")));
    assert_eq!(parse_command("/foo bar baz"), Some(("foo", "bar baz")));
    assert_eq!(parse_command("/foo   bar  "), Some(("foo", "bar")));
}

#[test]
fn parse_command_accepts_colon_separator() {
    assert_eq!(parse_command("/foo:bar"), Some(("foo", "bar")));
    assert_eq!(parse_command("/foo: bar"), Some(("foo", "bar")));
    assert_eq!(parse_command("/foo:"), Some(("foo", "")));
    assert_eq!(parse_command("/foo::bar"), Some(("foo", ":bar")));
}

#[test]
fn parse_command_keeps_inner_colons_in_arguments() {
    assert_eq!(parse_command("/foo:bar:baz"), Some(("foo", "bar:baz")));
    assert_eq!(parse_command("/foo :bar"), Some(("foo", ":bar")));
}

#[test]
fn parse_command_trims_around_command() {
    assert_eq!(parse_command("  /foo  "), Some(("foo", "")));
    assert_eq!(parse_command("\t/foo bar\n"), Some(("foo", "bar")));
}

#[test]
fn parse_command_whitespace_ends_name() {
    assert_eq!(parse_command("/foo\tbar"), Some(("foo", "bar")));
    assert_eq!(parse_command("/foo\nbar"), Some(("foo", "bar")));
    assert_eq!(parse_command("/foo\r\nbar"), Some(("foo", "bar")));
}

#[test]
fn parse_command_rejects_missing_slash() {
    assert_eq!(parse_command("foo bar"), None);
    assert_eq!(parse_command(""), None);
    assert_eq!(parse_command("   "), None);
}

#[test]
fn parse_command_rejects_empty_name() {
    assert_eq!(parse_command("/"), None);
    assert_eq!(parse_command("/ foo"), None);
    assert_eq!(parse_command("/:bar"), None);
    assert_eq!(parse_command("/\tbar"), None);
}

#[test]
fn parse_command_keeps_double_slash_as_name() {
    assert_eq!(parse_command("//foo"), Some(("/foo", "")));
    assert_eq!(parse_command("//foo bar"), Some(("/foo", "bar")));
}

#[test]
fn parse_command_allows_punctuation_in_names() {
    assert_eq!(
        parse_command("/foo.bar-baz_1 arg"),
        Some(("foo.bar-baz_1", "arg"))
    );
    assert_eq!(parse_command("/привет мир"), Some(("привет", "мир")));
}

#[test]
fn canonical_name_maps_providers_to_setup() {
    assert_eq!(canonical_name("providers"), "setup");
}

#[test]
fn canonical_name_maps_status_to_extensions() {
    assert_eq!(canonical_name("status"), "extensions");
}

#[test]
fn canonical_name_maps_subagents_to_hub() {
    assert_eq!(canonical_name("subagents"), "hub");
}

#[test]
fn canonical_name_maps_rewind_to_branch() {
    assert_eq!(canonical_name("rewind"), "branch");
}

#[test]
fn canonical_name_maps_q_to_quit() {
    assert_eq!(canonical_name("q"), "quit");
}

#[test]
fn canonical_name_leaves_unknown_names_alone() {
    assert_eq!(canonical_name("tree"), "tree");
    assert_eq!(canonical_name(""), "");
    assert_eq!(canonical_name("setup"), "setup");
    assert_eq!(canonical_name("Providers"), "Providers");
}

#[test]
fn local_commands_start_with_flint_run_commands_in_order() {
    let commands = local_commands();
    let names = commands
        .iter()
        .take(FLINT_RUN_COMMANDS.len())
        .map(|command| command.name.as_ref())
        .collect::<Vec<_>>();
    let expected = FLINT_RUN_COMMANDS
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>();
    assert_eq!(names, expected);
}

#[test]
fn local_commands_clear_description_matches() {
    let commands = local_commands();
    let clear = commands
        .iter()
        .find(|command| command.name == "clear")
        .unwrap();
    assert_eq!(
        clear.description.as_ref(),
        "Clear the conversation context in place, keeping the session"
    );
}

#[test]
fn local_commands_fork_description_matches() {
    let commands = local_commands();
    let fork = commands
        .iter()
        .find(|command| command.name == "fork")
        .unwrap();
    assert_eq!(
        fork.description.as_ref(),
        "Fork the session into a copy and go on in it"
    );
}

#[test]
fn local_commands_terminal_commands_are_suffixed() {
    let commands = local_commands();
    assert!(
        commands
            .iter()
            .skip(FLINT_RUN_COMMANDS.len())
            .filter(|command| !FLINT_CHOOSER_COMMANDS.contains(&command.name.as_ref()))
            .all(|command| command.description.ends_with("(in omp's terminal)"))
    );
    assert!(
        commands
            .iter()
            .take(FLINT_RUN_COMMANDS.len())
            .all(|command| !command.description.ends_with("(in omp's terminal)"))
    );
}

#[test]
fn local_commands_have_no_hints() {
    assert!(
        local_commands()
            .iter()
            .all(|command| command.hint.is_none())
    );
}

#[test]
fn local_commands_have_unique_names() {
    let mut names = local_commands()
        .iter()
        .map(|command| command.name.to_string())
        .collect::<Vec<_>>();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), local_commands().len());
}

#[test]
fn local_commands_exclude_command_aliases() {
    let names = local_commands()
        .iter()
        .map(|command| command.name.to_string())
        .collect::<Vec<_>>();
    for alias in ["providers", "status", "subagents", "rewind", "q"] {
        assert!(!names.iter().any(|name| name == alias), "{alias}");
    }
}

#[test]
fn terminal_only_commands_have_descriptions() {
    assert!(
        TERMINAL_ONLY_COMMANDS
            .iter()
            .all(|(name, description)| !name.is_empty() && !description.is_empty())
    );
}

#[test]
fn terminal_only_commands_include_settings() {
    let settings = TERMINAL_ONLY_COMMANDS
        .iter()
        .find(|(name, _)| *name == "settings")
        .unwrap();
    assert_eq!(settings.1, "Open omp's settings");
}

#[test]
fn terminal_only_commands_include_cleanse() {
    let cleanse = TERMINAL_ONLY_COMMANDS
        .iter()
        .find(|(name, _)| *name == "cleanse")
        .unwrap();
    assert_eq!(cleanse.1, "Fix the project's diagnostics with subagents");
}

#[test]
fn flint_run_commands_include_schedule() {
    let schedule = FLINT_RUN_COMMANDS
        .iter()
        .find(|(name, _)| *name == "schedule")
        .unwrap();
    assert_eq!(schedule.1, "Send a prompt later");
}

#[test]
fn session_action_groups_are_named_in_order() {
    let groups = SESSION_ACTIONS
        .iter()
        .map(|(group, _)| *group)
        .collect::<Vec<_>>();
    assert_eq!(groups, ["Conversation", "Session", "Model", "Workspace"]);
}

#[test]
fn session_action_commands_are_unique() {
    let mut commands = SESSION_ACTIONS
        .iter()
        .flat_map(|(_, actions)| actions.iter().map(|action| action.command))
        .collect::<Vec<_>>();
    let total = commands.len();
    commands.sort();
    commands.dedup();
    assert_eq!(commands.len(), total);
}

#[test]
fn session_action_labels_are_unique() {
    let mut labels = SESSION_ACTIONS
        .iter()
        .flat_map(|(_, actions)| actions.iter().map(|action| action.label))
        .collect::<Vec<_>>();
    let total = labels.len();
    labels.sort();
    labels.dedup();
    assert_eq!(labels.len(), total);
}

#[test]
fn session_action_conversation_contains_compact() {
    let conversation = SESSION_ACTIONS[0].1;
    assert!(
        conversation
            .iter()
            .any(|action| action.label == "Compact" && action.command == "/compact")
    );
}

#[test]
fn session_action_workspace_contains_mcp_list() {
    let workspace = SESSION_ACTIONS[3].1;
    assert!(
        workspace
            .iter()
            .any(|action| action.label == "MCP servers" && action.command == "/mcp list")
    );
}

#[test]
fn report_commands_have_no_duplicates() {
    let mut names = REPORT_COMMANDS.to_vec();
    let total = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), total);
}

#[test]
fn command_report_detects_report_commands() {
    for command in REPORT_COMMANDS {
        let entries = [user(&format!("/{command}")), notice()];
        assert!(is_command_report(&entries, 1), "/{command}");
        let entries = [user(&format!("/{command} argument")), notice()];
        assert!(is_command_report(&entries, 1), "/{command} argument");
    }
}

#[test]
fn command_report_rejects_non_report_commands() {
    for command in [
        "compact", "retry", "new", "clear", "fork", "tree", "help", "docs", "loop",
    ] {
        let entries = [user(&format!("/{command}")), notice()];
        assert!(!is_command_report(&entries, 1), "/{command}");
    }
}

#[test]
fn command_report_is_case_sensitive() {
    let entries = [user("/Context"), notice()];
    assert!(!is_command_report(&entries, 1));
}

#[test]
fn command_report_rejects_colon_suffix() {
    let entries = [user("/context:"), notice()];
    assert!(!is_command_report(&entries, 1));
}

#[test]
fn command_report_accepts_newline_arguments() {
    let entries = [user("/context\nmore text"), notice()];
    assert!(is_command_report(&entries, 1));
}

#[test]
fn command_report_accepts_space_after_slash() {
    let entries = [user("/ context"), notice()];
    assert!(is_command_report(&entries, 1));
}

#[test]
fn command_report_requires_a_preceding_user_entry() {
    assert!(!is_command_report(&[notice(), notice()], 1));
    assert!(!is_command_report(&[user("/context"), notice()], 0));
    assert!(!is_command_report(&[], 0));
    assert!(!is_command_report(&[user("/context"), notice()], 2));
}

#[test]
fn command_report_can_appear_more_than_once() {
    let entries = [
        user("/context"),
        notice(),
        user("/todo"),
        notice(),
        user("answer"),
        notice(),
    ];
    assert!(is_command_report(&entries, 1));
    assert!(is_command_report(&entries, 3));
    assert!(!is_command_report(&entries, 5));
}

#[test]
fn terminal_command_macos_without_ghostty_uses_osascript() {
    let (program, arguments) =
        terminal_command(None, None, Path::new("/code"), &["omp".into()], true);
    assert_eq!(program, "osascript");
    assert_eq!(arguments.len(), 4);
    assert_eq!(arguments[0], "-e");
    assert_eq!(arguments[2], "-e");
    assert_eq!(arguments[3], "tell application \"Terminal\" to activate");
}

#[test]
fn terminal_command_macos_ghostty_uses_open() {
    let (program, arguments) = terminal_command(
        Some(PathBuf::from("/Applications/Ghostty.app")),
        None,
        Path::new("/code"),
        &["omp".into()],
        true,
    );
    assert_eq!(program, "open");
    assert_eq!(
        arguments,
        [
            "-na",
            "/Applications/Ghostty.app",
            "--args",
            "--working-directory=/code",
            "-e",
            "omp",
        ]
    );
}

#[test]
fn terminal_command_macos_ignores_ghostty_on_path() {
    let (program, _) = terminal_command(
        None,
        Some(PathBuf::from("/usr/local/bin/ghostty")),
        Path::new("/code"),
        &["omp".into()],
        true,
    );
    assert_eq!(program, "osascript");
}

#[test]
fn terminal_command_linux_uses_ghostty_on_path() {
    let (program, arguments) = terminal_command(
        None,
        Some(PathBuf::from("/usr/local/bin/ghostty")),
        Path::new("/code"),
        &["omp".into()],
        false,
    );
    assert_eq!(program, "/usr/local/bin/ghostty");
    assert_eq!(arguments, ["--working-directory=/code", "-e", "omp"]);
}

#[test]
fn terminal_command_linux_without_ghostty_uses_xterminal() {
    let (program, arguments) =
        terminal_command(None, None, Path::new("/code"), &["omp".into()], false);
    assert_eq!(program, "x-terminal-emulator");
    assert_eq!(arguments, ["-e", "omp"]);
}

#[test]
fn terminal_command_linux_ignores_ghostty_app_bundle() {
    let (program, arguments) = terminal_command(
        Some(PathBuf::from("/Applications/Ghostty.app")),
        None,
        Path::new("/code"),
        &["omp".into()],
        false,
    );
    assert_eq!(program, "x-terminal-emulator");
    assert_eq!(arguments, ["-e", "omp"]);
}

#[test]
fn terminal_command_macos_ghostty_with_empty_command_line() {
    let (_, arguments) = terminal_command(
        Some(PathBuf::from("/Applications/Ghostty.app")),
        None,
        Path::new("/code"),
        &[],
        true,
    );
    assert_eq!(
        arguments,
        [
            "-na",
            "/Applications/Ghostty.app",
            "--args",
            "--working-directory=/code",
            "-e",
        ]
    );
}

#[test]
fn terminal_command_linux_ghostty_with_empty_command_line() {
    let (_, arguments) = terminal_command(
        None,
        Some(PathBuf::from("/usr/bin/ghostty")),
        Path::new("/code"),
        &[],
        false,
    );
    assert_eq!(arguments, ["--working-directory=/code", "-e"]);
}

#[test]
fn terminal_command_macos_script_quotes_directory_with_spaces() {
    let (_, arguments) =
        terminal_command(None, None, Path::new("/code/my app"), &["omp".into()], true);
    assert_eq!(
        arguments[1],
        "tell application \"Terminal\" to do script \"cd '/code/my app' && omp\""
    );
}

#[test]
fn terminal_command_macos_script_escapes_double_quotes() {
    let (_, arguments) = terminal_command(
        None,
        None,
        Path::new("/code/\"quoted\""),
        &["omp".into()],
        true,
    );
    assert_eq!(
        arguments[1],
        "tell application \"Terminal\" to do script \"cd '/code/\\\"quoted\\\"' && omp\""
    );
}

#[test]
fn terminal_command_macos_script_escapes_backslashes() {
    let (_, arguments) = terminal_command(
        None,
        None,
        Path::new("/code/back\\slash"),
        &["omp".into()],
        true,
    );
    assert_eq!(
        arguments[1],
        "tell application \"Terminal\" to do script \"cd '/code/back\\\\slash' && omp\""
    );
}

#[test]
fn terminal_command_macos_script_quotes_command_words() {
    let (_, arguments) = terminal_command(
        None,
        None,
        Path::new("/code"),
        &["omp".into(), "--resume".into(), "a b".into()],
        true,
    );
    assert_eq!(
        arguments[1],
        "tell application \"Terminal\" to do script \"cd /code && omp --resume 'a b'\""
    );
}

#[test]
fn terminal_command_macos_script_escapes_single_quotes() {
    let (_, arguments) =
        terminal_command(None, None, Path::new("/code/it's"), &["omp".into()], true);
    assert_eq!(
        arguments[1],
        "tell application \"Terminal\" to do script \"cd '/code/it'\\\\''s' && omp\""
    );
}

#[test]
fn terminal_command_linux_keeps_unicode_directory() {
    let (_, arguments) = terminal_command(
        None,
        Some(PathBuf::from("/usr/bin/ghostty")),
        Path::new("/code/папка"),
        &["omp".into()],
        false,
    );
    assert_eq!(arguments[0], "--working-directory=/code/папка");
}

#[test]
fn terminal_command_macos_ghostty_app_with_spaces() {
    let (_, arguments) = terminal_command(
        Some(PathBuf::from("/Applications/My Terminal.app")),
        None,
        Path::new("/code"),
        &["omp".into()],
        true,
    );
    assert_eq!(arguments[1], "/Applications/My Terminal.app");
}

#[test]
fn terminal_command_macos_empty_command_line_still_has_cd() {
    let (_, arguments) = terminal_command(None, None, Path::new("/code"), &[], true);
    assert_eq!(
        arguments[1],
        "tell application \"Terminal\" to do script \"cd /code && \""
    );
}

fn decorated_option(
    id: &str,
    category: crate::thread::OptionCategory,
    choices: &[(&str, &str)],
) -> crate::thread::ThreadOption {
    crate::thread::ThreadOption {
        id: id.into(),
        name: "Option".into(),
        category,
        current: "default".into(),
        choices: choices
            .iter()
            .map(|(value, name)| crate::thread::OptionChoice {
                value: (*value).into(),
                name: (*name).into(),
                description: None,
                group: None,
            })
            .collect(),
        source: crate::thread::OptionSource::ConfigOption,
    }
}

#[test]
fn decorate_options_renames_default_choice() {
    let mut options = vec![decorated_option(
        "mode",
        crate::thread::OptionCategory::Mode,
        &[("default", "Default"), ("plan", "Plan")],
    )];
    decorate_options(&mut options);
    assert_eq!(options[0].choices[0].name.as_ref(), "Ask before commands");
}

#[test]
fn decorate_options_describes_the_asking_choice() {
    let mut options = vec![decorated_option(
        "mode",
        crate::thread::OptionCategory::Mode,
        &[("default", "Default")],
    )];
    decorate_options(&mut options);
    assert_eq!(
        options[0].choices[0].description.as_deref(),
        Some("Read and edit files, ask before running commands")
    );
}

#[test]
fn decorate_options_leaves_other_choices_alone() {
    let mut options = vec![decorated_option(
        "mode",
        crate::thread::OptionCategory::Mode,
        &[
            ("default", "Default"),
            ("plan", "Plan"),
            ("accept", "Accept"),
        ],
    )];
    decorate_options(&mut options);
    assert_eq!(options[0].choices[1].name.as_ref(), "Plan");
    assert_eq!(options[0].choices[1].description, None);
    assert_eq!(options[0].choices[2].name.as_ref(), "Accept");
}

#[test]
fn decorate_options_skips_unrelated_options() {
    let mut options = vec![decorated_option(
        "model",
        crate::thread::OptionCategory::Model,
        &[("default", "Default")],
    )];
    decorate_options(&mut options);
    assert_eq!(options[0].choices[0].name.as_ref(), "Default");
    assert_eq!(options[0].choices[0].description, None);
}

#[test]
fn decorate_options_matches_id_even_with_other_category() {
    let mut options = vec![decorated_option(
        "mode",
        crate::thread::OptionCategory::Other,
        &[("default", "Default")],
    )];
    decorate_options(&mut options);
    assert_eq!(options[0].choices[0].name.as_ref(), "Ask before commands");
}

#[test]
fn decorate_options_matches_mode_category_with_other_id() {
    let mut options = vec![decorated_option(
        "approval",
        crate::thread::OptionCategory::Mode,
        &[("default", "Default")],
    )];
    decorate_options(&mut options);
    assert_eq!(options[0].choices[0].name.as_ref(), "Ask before commands");
}

#[test]
fn decorate_options_rewrites_every_default_choice() {
    let mut options = vec![decorated_option(
        "mode",
        crate::thread::OptionCategory::Mode,
        &[
            ("default", "Default"),
            ("other", "Other"),
            ("default", "Default"),
        ],
    )];
    decorate_options(&mut options);
    assert_eq!(options[0].choices[0].name.as_ref(), "Ask before commands");
    assert_eq!(options[0].choices[2].name.as_ref(), "Ask before commands");
}

#[test]
fn decorate_options_handles_choices_without_default() {
    let mut options = vec![decorated_option(
        "mode",
        crate::thread::OptionCategory::Mode,
        &[("plan", "Plan")],
    )];
    decorate_options(&mut options);
    assert_eq!(options[0].choices[0].name.as_ref(), "Plan");
    assert_eq!(options[0].choices[0].description, None);
}

#[test]
fn decorate_options_preserves_value() {
    let mut options = vec![decorated_option(
        "mode",
        crate::thread::OptionCategory::Mode,
        &[("default", "Default")],
    )];
    decorate_options(&mut options);
    assert_eq!(options[0].choices[0].value.as_ref(), "default");
    assert_eq!(options[0].current.as_ref(), "default");
}

#[test]
fn decorate_options_is_idempotent() {
    let mut options = vec![decorated_option(
        "mode",
        crate::thread::OptionCategory::Mode,
        &[("default", "Default")],
    )];
    decorate_options(&mut options);
    let once = options[0].clone();
    decorate_options(&mut options);
    assert_eq!(options[0], once);
}

#[test]
fn decorate_options_is_case_sensitive() {
    let mut options = vec![decorated_option(
        "mode",
        crate::thread::OptionCategory::Mode,
        &[("Default", "Default")],
    )];
    decorate_options(&mut options);
    assert_eq!(options[0].choices[0].name.as_ref(), "Default");
}

#[test]
fn decorate_options_handles_empty_collections() {
    let mut empty: Vec<crate::thread::ThreadOption> = Vec::new();
    decorate_options(&mut empty);
    let mut no_choices = vec![decorated_option(
        "mode",
        crate::thread::OptionCategory::Mode,
        &[],
    )];
    decorate_options(&mut no_choices);
    assert!(no_choices[0].choices.is_empty());
}

#[test]
fn result_text_missing_outputs_are_none() {
    let tool = omp_tool("bash", ToolCallStatus::Completed, json!({}), None);
    assert_eq!(result_text(&tool), None);
    let empty_blocks = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({}),
        Some(json!({"content": []})),
    );
    assert_eq!(result_text(&empty_blocks), None);
    let blank_blocks = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({}),
        Some(json!({"content": [{"type": "text", "text": "  \n \n"}]})),
    );
    assert_eq!(result_text(&blank_blocks), None);
}

#[test]
fn result_text_keeps_block_order_and_ignores_non_text_blocks() {
    let tool = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({}),
        Some(json!({"content": [
            {"type": "image", "data": "x"},
            {"type": "text", "text": "first"},
            {"text": 5},
            {"type": "text", "text": "second"}
        ]})),
    );
    assert_eq!(result_text(&tool).as_deref(), Some("first\nsecond"));
}

#[test]
fn result_text_trims_only_trailing_whitespace() {
    let tool = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({}),
        Some(json!({"content": [{"type": "text", "text": "  kept\n\t\n  "}]})),
    );
    assert_eq!(result_text(&tool).as_deref(), Some("  kept"));
}

#[test]
fn split_range_matrix_edge_cases() {
    assert_eq!(split_range("a.rs:+5"), ("a.rs", Some("+5")));
    assert_eq!(split_range("a.rs:1+2"), ("a.rs", Some("1+2")));
    assert_eq!(split_range("a.rs:1x"), ("a.rs:1x", None));
    assert_eq!(split_range("a.rs:"), ("a.rs:", None));
    assert_eq!(split_range(":10"), (":10", None));
    assert_eq!(split_range(""), ("", None));
}

#[test]
fn file_name_matrix_edge_cases() {
    assert_eq!(file_name("a/b/"), "b");
    assert_eq!(file_name("a/b///"), "b");
    assert_eq!(file_name("\\windows\\file.txt"), "file.txt");
    assert_eq!(file_name("no_sep.txt"), "no_sep.txt");
    assert_eq!(file_name("/"), "/");
}

#[test]
fn plural_matrix_edge_cases() {
    assert_eq!(plural(0, "item", "items"), "0 items");
    assert_eq!(plural(1, "item", "items"), "1 item");
    assert_eq!(plural(2, "item", "items"), "2 items");
    assert_eq!(
        plural(u64::MAX, "one", "many"),
        format!("{} many", u64::MAX)
    );
}

#[test]
fn mention_reads_a_plain_path_and_range() {
    let text = "see @src/lib.rs now";
    let found = crate::thread::mentions::mentions(text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "src/lib.rs");
    assert_eq!(&text[found[0].range.clone()], "@src/lib.rs");
}

#[test]
fn mention_reads_a_double_quoted_path() {
    let text = "see @\"my notes.md\" now";
    let found = crate::thread::mentions::mentions(text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "my notes.md");
    assert_eq!(&text[found[0].range.clone()], "@\"my notes.md\"");
}

#[test]
fn mention_reads_a_single_quoted_path() {
    let text = "@'my notes.md'";
    let found = crate::thread::mentions::mentions(text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "my notes.md");
    assert_eq!(found[0].range.start, 0);
    assert_eq!(found[0].range.end, text.len());
}

#[test]
fn mention_reads_several_paths_in_order() {
    let found = crate::thread::mentions::mentions("@a @b/c @d.txt");
    assert_eq!(
        found
            .iter()
            .map(|mention| mention.path.as_str())
            .collect::<Vec<_>>(),
        ["a", "b/c", "d.txt"]
    );
}

#[test]
fn mention_ignores_at_inside_a_word() {
    assert!(crate::thread::mentions::mentions("mail me@example.com").is_empty());
}

#[test]
fn mention_allows_an_opening_bracket() {
    let text = "(@a)";
    let found = crate::thread::mentions::mentions(text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "a");
    assert_eq!(&text[found[0].range.clone()], "@a");
}

#[test]
fn mention_trims_trailing_sentence_punctuation() {
    for (text, path) in [
        ("see @a.rs.", "a.rs"),
        ("maybe @a.rs,", "a.rs"),
        ("why @a.rs?", "a.rs"),
        ("done @a.rs;", "a.rs"),
        ("call @a.rs!", "a.rs"),
        ("list @a.rs:", "a.rs"),
    ] {
        let found = crate::thread::mentions::mentions(text);
        assert_eq!(found.len(), 1, "{text}");
        assert_eq!(found[0].path, path, "{text}");
    }
}

#[test]
fn mention_stops_at_another_at_sign() {
    let found = crate::thread::mentions::mentions("@a@b");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "a");
}

#[test]
fn mention_skips_empty_paths() {
    assert!(crate::thread::mentions::mentions("@ rest").is_empty());
    assert!(crate::thread::mentions::mentions("@").is_empty());
    assert!(crate::thread::mentions::mentions("@\"\"").is_empty());
    assert!(crate::thread::mentions::mentions("@''").is_empty());
}

#[test]
fn mention_skips_unterminated_quotes() {
    assert!(crate::thread::mentions::mentions("@\"unterminated").is_empty());
    assert!(crate::thread::mentions::mentions("@'unterminated").is_empty());
}

#[test]
fn mention_reads_unicode_paths() {
    let text = "@папка/файл.rs";
    let found = crate::thread::mentions::mentions(text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "папка/файл.rs");
    assert_eq!(&text[found[0].range.clone()], "@папка/файл.rs");
}

#[test]
fn mention_reads_a_dotfile() {
    let found = crate::thread::mentions::mentions("@.gitignore");
    assert_eq!(found[0].path, ".gitignore");
}

#[test]
fn mention_quoted_path_can_contain_an_at() {
    let text = "see @\"a@b.md\" now";
    let found = crate::thread::mentions::mentions(text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "a@b.md");
}

#[test]
fn mention_works_after_newlines() {
    let found = crate::thread::mentions::mentions("@a\n@b");
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].path, "a");
    assert_eq!(found[1].path, "b");
}

#[test]
fn mention_keeps_trailing_slash_in_unquoted_path() {
    let found = crate::thread::mentions::mentions("@src/");
    assert_eq!(found[0].path, "src/");
}

#[test]
fn mention_quoted_path_keeps_sentence_punctuation() {
    let found = crate::thread::mentions::mentions("@\"a.md.\"");
    assert_eq!(found[0].path, "a.md.");
}

#[test]
fn mention_reports_repeated_paths_separately() {
    let found = crate::thread::mentions::mentions("@a @a");
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].path, found[1].path);
}

#[test]
fn mention_allows_markup_opening_characters() {
    for (text, path) in [
        ("<@a>", "a"),
        ("'@a'", "a"),
        ("`@a`", "a"),
        ("[@a]", "a"),
        ("{@a}", "a"),
        ("\"@a\"", "a"),
    ] {
        let found = crate::thread::mentions::mentions(text);
        assert_eq!(found.len(), 1, "{text}");
        assert_eq!(found[0].path, path, "{text}");
    }
}

#[test]
fn mention_query_reads_the_word_before_the_cursor() {
    assert_eq!(
        crate::thread::mentions::query_at("@fx", 3, '@'),
        Some((0..3, "fx".to_string()))
    );
    assert_eq!(
        crate::thread::mentions::query_at("hello @src/ma", 13, '@'),
        Some((6..13, "src/ma".to_string()))
    );
}

#[test]
fn mention_query_extends_range_to_word_end() {
    assert_eq!(
        crate::thread::mentions::query_at("@foo bar", 4, '@'),
        Some((0..4, "foo".to_string()))
    );
    assert_eq!(
        crate::thread::mentions::query_at("a @ @b", 5, '@'),
        Some((4..6, "".to_string()))
    );
}

#[test]
fn mention_query_skips_opening_characters() {
    assert_eq!(
        crate::thread::mentions::query_at("(@a", 3, '@'),
        Some((1..3, "a".to_string()))
    );
    assert_eq!(
        crate::thread::mentions::query_at("  @a", 4, '@'),
        Some((2..4, "a".to_string()))
    );
}

#[test]
fn mention_query_rejects_missing_sigil_and_double_sigil() {
    assert_eq!(crate::thread::mentions::query_at("text", 4, '@'), None);
    assert_eq!(crate::thread::mentions::query_at("@a@b", 3, '@'), None);
    assert_eq!(crate::thread::mentions::query_at("@a", 2, '#'), None);
    assert_eq!(crate::thread::mentions::query_at("foo", 1, '@'), None);
    assert_eq!(crate::thread::mentions::query_at("@foo", 0, '@'), None);
}

#[test]
fn mention_query_rejects_invalid_cursors() {
    assert_eq!(crate::thread::mentions::query_at("@a", 3, '@'), None);
    assert_eq!(crate::thread::mentions::query_at("@é", 2, '@'), None);
    assert_eq!(crate::thread::mentions::query_at("", 0, '@'), None);
}

#[test]
fn mention_query_handles_empty_query_and_other_sigils() {
    assert_eq!(
        crate::thread::mentions::query_at("@", 1, '@'),
        Some((0..1, "".to_string()))
    );
    assert_eq!(
        crate::thread::mentions::query_at("@foo", 4, '@'),
        Some((0..4, "foo".to_string()))
    );
    assert_eq!(
        crate::thread::mentions::query_at("#foo", 4, '#'),
        Some((0..4, "foo".to_string()))
    );
}

#[test]
fn mention_query_stops_at_newline() {
    assert_eq!(
        crate::thread::mentions::query_at("hello @a\nnext", 8, '@'),
        Some((6..8, "a".to_string()))
    );
}

#[test]
fn mention_text_quotes_only_when_needed() {
    assert_eq!(
        crate::thread::mentions::mention_text("src/main.rs"),
        "@src/main.rs "
    );
    assert_eq!(
        crate::thread::mentions::mention_text("my notes.md"),
        "@\"my notes.md\" "
    );
    assert_eq!(
        crate::thread::mentions::mention_text("icon@2x.png"),
        "@\"icon@2x.png\" "
    );
}

#[test]
fn mention_text_quotes_trailing_punctuation() {
    assert_eq!(
        crate::thread::mentions::mention_text("notes."),
        "@\"notes.\" "
    );
    assert_eq!(crate::thread::mentions::mention_text("a)"), "@\"a)\" ");
    assert_eq!(crate::thread::mentions::mention_text("a`"), "@\"a`\" ");
    assert_eq!(crate::thread::mentions::mention_text("a\""), "@'a\"' ");
}

#[test]
fn mention_text_quotes_newlines_and_unicode() {
    assert_eq!(crate::thread::mentions::mention_text("a\nb"), "@\"a\nb\" ");
    assert_eq!(
        crate::thread::mentions::mention_text("папка/файл.md"),
        "@папка/файл.md "
    );
}

#[test]
fn mention_text_uses_single_quotes_when_path_has_double_quote() {
    assert_eq!(
        crate::thread::mentions::mention_text("a \"b.txt"),
        "@'a \"b.txt' "
    );
    assert_eq!(
        crate::thread::mentions::mention_text("it's \"x\""),
        "@'it's \"x\"' "
    );
}

#[test]
fn mention_text_keeps_apostrophe_bare() {
    assert_eq!(
        crate::thread::mentions::mention_text("it's.txt"),
        "@it's.txt "
    );
    assert_eq!(
        crate::thread::mentions::mention_text("a'b c"),
        "@\"a'b c\" "
    );
}

#[test]
fn mention_delivery_is_in_text_for_omp() {
    assert_eq!(
        crate::thread::mentions::delivery(Harness::Omp, false),
        crate::thread::mentions::MentionDelivery::InText
    );
    assert_eq!(
        crate::thread::mentions::delivery(Harness::Omp, true),
        crate::thread::mentions::MentionDelivery::InText
    );
}

#[test]
fn mention_delivery_embeds_or_links_for_other_harnesses() {
    for harness in [Harness::ClaudeCode, Harness::Codex, Harness::KiroCli] {
        assert_eq!(
            crate::thread::mentions::delivery(harness, true),
            crate::thread::mentions::MentionDelivery::Embedded
        );
        assert_eq!(
            crate::thread::mentions::delivery(harness, false),
            crate::thread::mentions::MentionDelivery::Linked
        );
    }
}

fn keyword_words(harness: Harness, text: &str) -> Vec<String> {
    let letters = crate::thread::keywords::keyword_letters(harness, text);
    let mut words: Vec<String> = Vec::new();
    let mut last_end = None;
    for letter in letters {
        let piece = &text[letter.range.clone()];
        match words.last_mut() {
            Some(word) if last_end == Some(letter.range.start) => word.push_str(piece),
            _ => words.push(piece.to_string()),
        }
        last_end = Some(letter.range.end);
    }
    words
}

#[test]
fn keyword_omp_highlights_each_magic_word() {
    for word in [
        "ultrathink",
        "chillax",
        "orchestrate",
        "workflowz",
        "jevify",
    ] {
        assert_eq!(
            keyword_words(Harness::Omp, word),
            [word.to_string()],
            "{word}"
        );
    }
}

#[test]
fn keyword_omp_highlights_words_in_text_order() {
    let text = "ultrathink then chillax and orchestrate workflowz jevify";
    assert_eq!(
        keyword_words(Harness::Omp, text),
        [
            "ultrathink",
            "chillax",
            "orchestrate",
            "workflowz",
            "jevify"
        ]
    );
}

#[test]
fn keyword_omp_rejects_uppercase_words() {
    assert!(keyword_words(Harness::Omp, "ULTRATHINK").is_empty());
    assert!(keyword_words(Harness::Omp, "Ultrathink").is_empty());
}

#[test]
fn keyword_omp_rejects_identifier_attachments() {
    assert!(keyword_words(Harness::Omp, "xultrathink").is_empty());
    assert!(keyword_words(Harness::Omp, "ultrathinking").is_empty());
    assert!(keyword_words(Harness::Omp, "foo_ultrathink").is_empty());
    assert!(keyword_words(Harness::Omp, "ultrathink_foo").is_empty());
}

#[test]
fn keyword_omp_allows_sentence_punctuation() {
    assert_eq!(keyword_words(Harness::Omp, "ultrathink."), ["ultrathink"]);
    assert_eq!(keyword_words(Harness::Omp, "ultrathink,"), ["ultrathink"]);
    assert_eq!(keyword_words(Harness::Omp, "ultrathink!"), ["ultrathink"]);
}

#[test]
fn keyword_omp_rejects_file_extensions_and_paths() {
    assert!(keyword_words(Harness::Omp, "ultrathink.rs").is_empty());
    assert!(keyword_words(Harness::Omp, "/ultrathink").is_empty());
    assert!(keyword_words(Harness::Omp, "./ultrathink").is_empty());
    assert!(keyword_words(Harness::Omp, "src\\ultrathink").is_empty());
}

#[test]
fn keyword_omp_rejects_hyphen_joins() {
    assert!(keyword_words(Harness::Omp, "a-ultrathink").is_empty());
    assert!(keyword_words(Harness::Omp, "ultrathink-now").is_empty());
}

#[test]
fn keyword_omp_allows_parentheses() {
    assert_eq!(keyword_words(Harness::Omp, "(ultrathink)"), ["ultrathink"]);
    assert_eq!(keyword_words(Harness::Omp, "workflowz?"), ["workflowz"]);
}

#[test]
fn keyword_omp_ignores_inline_code() {
    assert!(keyword_words(Harness::Omp, "`ultrathink`").is_empty());
    assert_eq!(
        keyword_words(Harness::Omp, "keep `ultrathink` chillax"),
        ["chillax"]
    );
}

#[test]
fn keyword_omp_ignores_fenced_code() {
    assert!(keyword_words(Harness::Omp, "```\nultrathink\n```").is_empty());
    assert!(keyword_words(Harness::Omp, "~~~\norchestrate\n~~~").is_empty());
}

#[test]
fn keyword_omp_ignores_markup() {
    assert!(keyword_words(Harness::Omp, "<div>ultrathink</div>").is_empty());
    assert!(keyword_words(Harness::Omp, "<!-- ultrathink -->").is_empty());
    assert!(keyword_words(Harness::Omp, "<b>workflowz</b>").is_empty());
}

#[test]
fn keyword_omp_keeps_words_between_code_spans() {
    assert_eq!(
        keyword_words(Harness::Omp, "ultrathink `code` chillax"),
        ["ultrathink", "chillax"]
    );
}

#[test]
fn keyword_omp_handles_repeated_words() {
    assert_eq!(
        keyword_words(Harness::Omp, "ultrathink and ultrathink"),
        ["ultrathink", "ultrathink"]
    );
}

#[test]
fn keyword_omp_empty_text_has_none() {
    assert!(crate::thread::keywords::keyword_letters(Harness::Omp, "").is_empty());
    assert!(crate::thread::keywords::keyword_letters(Harness::Omp, "plain words").is_empty());
}

#[test]
fn keyword_omp_emits_one_letter_per_character() {
    let letters = crate::thread::keywords::keyword_letters(Harness::Omp, "ultrathink");
    assert_eq!(letters.len(), "ultrathink".len());
    assert_eq!(letters.first().unwrap().range.start, 0);
    assert_eq!(letters.last().unwrap().range.end, "ultrathink".len());
    assert!(letters.iter().all(|letter| letter.stop < 70));
}

#[test]
fn keyword_claude_reads_magic_words_in_any_case() {
    assert_eq!(
        keyword_words(Harness::ClaudeCode, "UlTrAtHiNk"),
        ["UlTrAtHiNk"]
    );
    assert_eq!(
        keyword_words(Harness::ClaudeCode, "ULTRACODE"),
        ["ULTRACODE"]
    );
}

#[test]
fn keyword_claude_rejects_embedded_words() {
    assert!(keyword_words(Harness::ClaudeCode, "xultrathink").is_empty());
    assert!(keyword_words(Harness::ClaudeCode, "ultracoder").is_empty());
}

#[test]
fn keyword_omp_does_not_highlight_claude_only_word() {
    assert!(keyword_words(Harness::Omp, "ultracode").is_empty());
}

#[test]
fn keyword_has_keywords_only_for_omp_and_claude() {
    assert!(crate::thread::keywords::has_keywords(Harness::Omp));
    assert!(crate::thread::keywords::has_keywords(Harness::ClaudeCode));
    assert!(!crate::thread::keywords::has_keywords(Harness::Codex));
    assert!(!crate::thread::keywords::has_keywords(Harness::KiroCli));
}

#[test]
fn keyword_claude_matches_inside_code_spans() {
    assert_eq!(
        keyword_words(Harness::ClaudeCode, "`ultrathink`"),
        ["ultrathink"]
    );
}

fn task_with_details(details: Value) -> ToolEntry {
    omp_tool(
        "task",
        ToolCallStatus::Completed,
        json!({}),
        Some(json!({"details": details})),
    )
}

#[test]
fn subagent_empty_details_list_none() {
    assert!(task_with_details(json!({})).subagents().is_empty());
    assert!(
        task_with_details(json!({"progress": {}}))
            .subagents()
            .is_empty()
    );
    assert!(
        task_with_details(json!({"progress": [], "results": "x"}))
            .subagents()
            .is_empty()
    );
}

#[test]
fn subagent_reads_progress_fields() {
    let subagents = task_with_details(json!({"progress": [{
        "index": 0, "id": "Scanner", "agent": "task", "status": "running",
        "assignment": "List files", "description": "ignored", "task": "ignored",
        "currentToolIntent": "reading", "lastIntent": "old", "currentTool": "read",
        "recentTools": [
            {"tool": "bash", "args": "ls"},
            {"tool": "read", "args": "README.md", "intent": ""},
            {"intent": "Planning", "tool": "glob"},
            {"tool": "grep"},
            {"args": "missing tool"}
        ],
        "toolCount": 4, "tokens": 120, "contextTokens": 50, "contextWindow": 1000,
        "cost": 0.25, "durationMs": 640,
        "resolvedModelIdentity": "opencode-go/fake-large", "resolvedThinkingLevel": "high",
        "modelRole": "smol", "resolvedModelIsFallback": true
    }]}))
    .subagents();
    assert_eq!(subagents.len(), 1);
    let subagent = &subagents[0];
    assert_eq!(subagent.id.as_ref(), "Scanner");
    assert_eq!(subagent.agent.as_ref(), "task");
    assert_eq!(subagent.task.as_ref(), "List files");
    assert_eq!(subagent.status, crate::thread::SubagentStatus::Running);
    assert_eq!(subagent.activity.as_deref(), Some("reading"));
    assert_eq!(
        subagent.recent_tools,
        vec![
            SharedString::from("bash ls"),
            SharedString::from("read README.md"),
            SharedString::from("Planning"),
            SharedString::from("grep"),
        ]
    );
    assert_eq!(subagent.tool_count, 4);
    assert_eq!(subagent.tokens, 120);
    assert_eq!(
        subagent.context,
        Some(crate::thread::ContextUsage {
            used: 50,
            size: 1000
        })
    );
    assert_eq!(subagent.cost, Some(0.25));
    assert_eq!(
        subagent.duration,
        Some(std::time::Duration::from_millis(640))
    );
    assert_eq!(subagent.model.as_deref(), Some("opencode-go/fake-large"));
    assert_eq!(subagent.thinking.as_deref(), Some("high"));
    assert_eq!(subagent.role.as_deref(), Some("smol"));
    assert!(subagent.model_is_fallback);
    assert_eq!(subagent.output, None);
}

#[test]
fn subagent_progress_statuses_map() {
    let statuses = task_with_details(json!({"progress": [
        {"id": "a", "status": "running"},
        {"id": "b", "status": "completed"},
        {"id": "c", "status": "failed"},
        {"id": "d", "status": "aborted"},
        {"id": "e", "status": "weird"},
        {"id": "f"}
    ]}))
    .subagents()
    .into_iter()
    .map(|subagent| subagent.status)
    .collect::<Vec<_>>();
    assert_eq!(
        statuses,
        [
            crate::thread::SubagentStatus::Running,
            crate::thread::SubagentStatus::Completed,
            crate::thread::SubagentStatus::Failed,
            crate::thread::SubagentStatus::Aborted,
            crate::thread::SubagentStatus::Pending,
            crate::thread::SubagentStatus::Pending,
        ]
    );
}

#[test]
fn subagent_progress_defaults_and_identity() {
    let subagents = task_with_details(json!({"progress": [
        {"index": 7},
        {"id": " named ", "index": 2},
        {"id": "   ", "index": 3}
    ]}))
    .subagents();
    assert_eq!(subagents[0].id.as_ref(), "7");
    assert_eq!(subagents[0].agent.as_ref(), "agent");
    assert_eq!(subagents[0].task.as_ref(), "");
    assert_eq!(subagents[0].activity, None);
    assert!(subagents[0].recent_tools.is_empty());
    assert_eq!(subagents[0].tokens, 0);
    assert_eq!(subagents[0].context, None);
    assert_eq!(subagents[0].cost, None);
    assert_eq!(subagents[0].model, None);
    assert_eq!(subagents[1].id.as_ref(), "named");
    assert_eq!(subagents[2].id.as_ref(), "3");
}

#[test]
fn subagent_task_field_priority() {
    let subagents = task_with_details(json!({"progress": [
        {"id": "a", "assignment": " assigned ", "description": "desc", "task": "task"},
        {"id": "b", "assignment": "  ", "description": " desc ", "task": "task"},
        {"id": "c", "task": " task "}
    ]}))
    .subagents();
    assert_eq!(subagents[0].task.as_ref(), "assigned");
    assert_eq!(subagents[1].task.as_ref(), "desc");
    assert_eq!(subagents[2].task.as_ref(), "task");
}

#[test]
fn subagent_activity_field_priority() {
    let subagents = task_with_details(json!({"progress": [
        {"id": "a", "currentToolIntent": "now", "lastIntent": "before", "currentTool": "bash"},
        {"id": "b", "lastIntent": "before", "currentTool": "bash"},
        {"id": "c", "currentTool": " bash "}
    ]}))
    .subagents();
    assert_eq!(subagents[0].activity.as_deref(), Some("now"));
    assert_eq!(subagents[1].activity.as_deref(), Some("before"));
    assert_eq!(subagents[2].activity.as_deref(), Some("bash"));
}

#[test]
fn subagent_recent_tools_formatting() {
    let subagents = task_with_details(json!({"progress": [{
        "id": "a",
        "recentTools": [
            {"tool": "bash", "args": "ls"},
            {"tool": "grep"},
            {"intent": "Planning", "tool": "glob", "args": "**/*"},
            {"tool": "read", "args": "  a.rs  "},
            {"tool": "  "},
            {"args": "no tool"},
            "text"
        ]
    }]}))
    .subagents();
    assert_eq!(
        subagents[0].recent_tools,
        vec![
            SharedString::from("bash ls"),
            SharedString::from("grep"),
            SharedString::from("Planning"),
            SharedString::from("read a.rs"),
        ]
    );
}

#[test]
fn subagent_context_requires_tokens_and_positive_window() {
    let subagents = task_with_details(json!({"progress": [
        {"id": "a", "contextTokens": 5, "contextWindow": 0},
        {"id": "b", "contextTokens": 5},
        {"id": "c", "contextWindow": 10},
        {"id": "d", "contextTokens": 5, "contextWindow": 10}
    ]}))
    .subagents();
    assert_eq!(subagents[0].context, None);
    assert_eq!(subagents[1].context, None);
    assert_eq!(subagents[2].context, None);
    assert_eq!(
        subagents[3].context,
        Some(crate::thread::ContextUsage { used: 5, size: 10 })
    );
}

#[test]
fn subagent_model_prefers_identity_and_falls_back() {
    let subagents = task_with_details(json!({"progress": [
        {"id": "a", "resolvedModelIdentity": "id/m", "resolvedModel": "fallback/m"},
        {"id": "b", "resolvedModel": "fallback/m"},
        {"id": "c", "resolvedModelIdentity": "  ", "resolvedModel": "fallback/m"}
    ]}))
    .subagents();
    assert_eq!(subagents[0].model.as_deref(), Some("id/m"));
    assert_eq!(subagents[1].model.as_deref(), Some("fallback/m"));
    assert_eq!(subagents[2].model.as_deref(), Some("fallback/m"));
}

#[test]
fn subagent_cost_prefers_direct_progress_cost() {
    let subagents = task_with_details(json!({"progress": [
        {"id": "a", "cost": 0.5, "usage": {"cost": {"total": 0.9}}},
        {"id": "b", "usage": {"cost": {"total": 0.9}}},
        {"id": "c", "cost": 0.0}
    ]}))
    .subagents();
    assert_eq!(subagents[0].cost, Some(0.5));
    assert_eq!(subagents[1].cost, Some(0.9));
    assert_eq!(subagents[2].cost, Some(0.0));
}

#[test]
fn subagent_result_updates_progress_entry() {
    let subagents = task_with_details(json!({
        "progress": [{
            "index": 0, "id": "Scanner", "agent": "task", "status": "running",
            "assignment": "old", "description": "desc", "tokens": 10, "durationMs": 100,
            "resolvedModelIdentity": "old/m", "modelRole": "slow"
        }],
        "results": [{
            "index": 0, "id": "Scanner", "agent": "task", "status": "running",
            "assignment": " new ", "exitCode": 0, "output": " final ",
            "tokens": 20, "durationMs": 200,
            "resolvedModelIdentity": "new/m", "resolvedThinkingLevel": "low",
            "modelRole": "smol", "resolvedModelIsFallback": false,
            "contextTokens": 70, "contextWindow": 1000,
            "usage": {"cost": {"total": 0.4}}
        }]
    }))
    .subagents();
    assert_eq!(subagents.len(), 1);
    let subagent = &subagents[0];
    assert_eq!(subagent.status, crate::thread::SubagentStatus::Completed);
    assert_eq!(subagent.task.as_ref(), "new");
    assert_eq!(subagent.output.as_deref(), Some("final"));
    assert_eq!(subagent.tokens, 20);
    assert_eq!(
        subagent.duration,
        Some(std::time::Duration::from_millis(200))
    );
    assert_eq!(subagent.model.as_deref(), Some("new/m"));
    assert_eq!(subagent.thinking.as_deref(), Some("low"));
    assert_eq!(subagent.role.as_deref(), Some("smol"));
    assert!(!subagent.model_is_fallback);
    assert_eq!(
        subagent.context,
        Some(crate::thread::ContextUsage {
            used: 70,
            size: 1000
        })
    );
    assert_eq!(subagent.cost, Some(0.4));
}

#[test]
fn subagent_result_adds_missing_entry() {
    let subagents = task_with_details(json!({
        "progress": [{"id": "other", "tokens": 1}],
        "results": [{
            "id": "solo", "agent": "code", "assignment": "do it",
            "exitCode": 0, "output": "ok", "tokens": 3, "durationMs": 4,
            "lastIntent": "reading"
        }]
    }))
    .subagents();
    assert_eq!(subagents.len(), 2);
    let solo = &subagents[1];
    assert_eq!(solo.id.as_ref(), "solo");
    assert_eq!(solo.agent.as_ref(), "code");
    assert_eq!(solo.task.as_ref(), "do it");
    assert_eq!(solo.status, crate::thread::SubagentStatus::Completed);
    assert_eq!(solo.activity.as_deref(), Some("reading"));
    assert_eq!(solo.tokens, 3);
    assert_eq!(solo.duration, Some(std::time::Duration::from_millis(4)));
    assert_eq!(solo.output.as_deref(), Some("ok"));
}

#[test]
fn subagent_result_status_failure_cases() {
    let subagents = task_with_details(json!({"results": [
        {"id": "a", "error": "boom"},
        {"id": "b", "error": 5, "exitCode": 2, "output": "bad"},
        {"id": "c", "exitCode": 1},
        {"id": "d", "exitCode": 0},
        {"id": "e", "error": null, "exitCode": 0}
    ]}))
    .subagents();
    assert_eq!(subagents[0].status, crate::thread::SubagentStatus::Failed);
    assert_eq!(subagents[0].output.as_deref(), Some("boom"));
    assert_eq!(subagents[1].status, crate::thread::SubagentStatus::Failed);
    assert_eq!(subagents[1].output.as_deref(), Some("bad"));
    assert_eq!(subagents[2].status, crate::thread::SubagentStatus::Failed);
    assert_eq!(
        subagents[3].status,
        crate::thread::SubagentStatus::Completed
    );
    assert_eq!(
        subagents[4].status,
        crate::thread::SubagentStatus::Completed
    );
}

#[test]
fn subagent_result_abort_wins_over_failure() {
    let subagents = task_with_details(json!({"results": [{
        "id": "a", "aborted": true, "error": "stopped", "exitCode": 1
    }]}))
    .subagents();
    assert_eq!(subagents[0].status, crate::thread::SubagentStatus::Aborted);
    assert_eq!(subagents[0].output.as_deref(), Some("stopped"));
}

#[test]
fn subagent_result_matches_by_index_identity() {
    let subagents = task_with_details(json!({
        "progress": [{"index": 0, "agent": "task", "tokens": 5}],
        "results": [{"index": 0, "exitCode": 0, "output": "done"}]
    }))
    .subagents();
    assert_eq!(subagents.len(), 1);
    assert_eq!(subagents[0].tokens, 5);
    assert_eq!(subagents[0].output.as_deref(), Some("done"));
}

#[test]
fn subagent_result_identity_falls_back_to_index() {
    let subagents =
        task_with_details(json!({"results": [{"index": 4, "exitCode": 0}]})).subagents();
    assert_eq!(subagents.len(), 1);
    assert_eq!(subagents[0].id.as_ref(), "4");
}

#[test]
fn subagent_result_output_falls_back_to_error_string() {
    let subagents = task_with_details(json!({"results": [
        {"id": "a", "output": 5, "error": "err"},
        {"id": "b", "output": "   ", "error": "  "},
        {"id": "c", "output": null}
    ]}))
    .subagents();
    assert_eq!(subagents[0].output.as_deref(), Some("err"));
    assert_eq!(subagents[1].output, None);
    assert_eq!(subagents[2].output, None);
}

#[test]
fn subagent_result_preserves_progress_fields_when_result_omits_them() {
    let subagents = task_with_details(json!({
        "progress": [{
            "id": "a", "agent": "task", "assignment": "work", "tokens": 7,
            "durationMs": 70, "resolvedModelIdentity": "p/m", "resolvedThinkingLevel": "high",
            "modelRole": "slow", "contextTokens": 3, "contextWindow": 100, "cost": 0.2
        }],
        "results": [{"id": "a", "exitCode": 0}]
    }))
    .subagents();
    let subagent = &subagents[0];
    assert_eq!(subagent.task.as_ref(), "work");
    assert_eq!(subagent.status, crate::thread::SubagentStatus::Completed);
    assert_eq!(subagent.tokens, 7);
    assert_eq!(
        subagent.duration,
        Some(std::time::Duration::from_millis(70))
    );
    assert_eq!(subagent.model.as_deref(), Some("p/m"));
    assert_eq!(subagent.thinking.as_deref(), Some("high"));
    assert_eq!(subagent.role.as_deref(), Some("slow"));
    assert_eq!(
        subagent.context,
        Some(crate::thread::ContextUsage { used: 3, size: 100 })
    );
    assert_eq!(subagent.cost, Some(0.2));
}

#[test]
fn subagent_result_assignment_replaces_task() {
    let subagents = task_with_details(json!({
        "progress": [{"id": "a", "assignment": "old", "description": "desc"}],
        "results": [{"id": "a", "assignment": "new", "exitCode": 0}]
    }))
    .subagents();
    assert_eq!(subagents[0].task.as_ref(), "new");
    let subagents = task_with_details(json!({
        "progress": [{"id": "a"}],
        "results": [{"id": "a", "description": "from result", "exitCode": 0}]
    }))
    .subagents();
    assert_eq!(subagents[0].task.as_ref(), "from result");
}

#[test]
fn subagent_result_cost_prefers_usage_total() {
    let subagents = task_with_details(json!({"results": [
        {"id": "a", "usage": {"cost": {"total": 0.8}}, "cost": 0.3},
        {"id": "b", "cost": 0.3}
    ]}))
    .subagents();
    assert_eq!(subagents[0].cost, Some(0.8));
    assert_eq!(subagents[1].cost, Some(0.3));
}

fn prompt_answering_omp() -> Arc<FakeLauncher> {
    omp_agent(|message, agent| match method(message) {
        Some("session/prompt") => agent.respond(&message["id"], json!({"stopReason": "end_turn"})),
        Some("session/close") => agent.respond(&message["id"], json!({})),
        _ => {}
    })
}

fn add_flint_commands(launcher: &Arc<FakeLauncher>, cx: &mut TestAppContext) {
    launcher.agent().update(
        &session_id(),
        json!({
            "sessionUpdate": "available_commands_update",
            "availableCommands": [
                {"name": "flint-tree", "description": "tree"},
                {"name": "flint-navigate", "description": "navigate"},
                {"name": "flint-clear", "description": "clear"},
                {"name": "flint-btw", "description": "btw"}
            ]
        }),
    );
    cx.run_until_parked();
}

fn flint_answer_script(answer: Value) -> Arc<FakeLauncher> {
    omp_agent(move |message, agent| {
        if method(message) != Some("session/prompt") {
            return;
        }
        let text = message["params"]["prompt"][0]["text"]
            .as_str()
            .unwrap_or_default();
        if let Some(rest) = text.strip_prefix("/flint-") {
            if let Some((_, arguments)) = rest.split_once(' ') {
                if let Ok(arguments) = serde_json::from_str::<Value>(arguments) {
                    if let Some(out) = arguments.get("out").and_then(Value::as_str) {
                        std::fs::write(out, answer.to_string()).unwrap();
                    }
                }
            }
        }
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    })
}

#[gpui::test]
async fn omp_matrix_alias_providers_leads_to_setup_terminal(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/providers".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.omp.wants_terminal.as_deref(), Some("setup"));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text.contains("/setup runs only in omp's own terminal")
        )));
    });
}

#[gpui::test]
async fn omp_matrix_alias_status_leads_to_extensions_terminal(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/status".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.omp.wants_terminal.as_deref(), Some("extensions"));
    });
}

#[gpui::test]
async fn omp_matrix_alias_subagents_leads_to_hub_terminal(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/subagents".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.omp.wants_terminal.as_deref(), Some("hub"));
    });
}

#[gpui::test]
async fn omp_matrix_alias_rewind_without_extension_leads_to_branch_terminal(
    cx: &mut TestAppContext,
) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/rewind".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.omp.wants_terminal.as_deref(), Some("branch"));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, .. } if text.contains("/branch runs only")
        )));
    });
}

#[gpui::test]
async fn omp_matrix_alias_q_shows_quit_notice(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/q".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.omp.wants_terminal, None);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text == "/quit quits omp's terminal. Close the session in the sidebar to stop it here."
        )));
    });
}

#[gpui::test]
async fn omp_matrix_exit_shows_exit_notice(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/exit".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text == "/exit quits omp's terminal. Close the session in the sidebar to stop it here."
        )));
    });
}

#[gpui::test]
async fn omp_matrix_restart_shows_restart_notice(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/restart".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text == "/restart restarts omp's terminal. This session keeps running; close it and pick it up with /resume to start omp afresh."
        )));
    });
}

#[gpui::test]
async fn omp_matrix_resume_asks_for_the_list(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/resume".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text == "Pick the session to resume from /resume's list."
        )));
    });
}

#[gpui::test]
async fn omp_matrix_terminal_settings_asks_for_terminal(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/settings".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.omp.wants_terminal.as_deref(), Some("settings"));
    });
}

#[gpui::test]
async fn omp_matrix_unknown_command_goes_to_omp(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/unknown".into(), cx));
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["/unknown"]);
    thread.read_with(cx, |thread, _| assert_eq!(thread.omp.wants_terminal, None));
}

#[gpui::test]
async fn omp_matrix_server_listed_alias_blocks_local_handling(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "available_commands_update",
            "availableCommands": [{"name": "q", "description": "quit"}]}),
    );
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("/q".into(), cx));
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["/q"]);
    thread.read_with(cx, |thread, _| assert_eq!(thread.omp.wants_terminal, None));
}

#[gpui::test]
async fn omp_matrix_btw_without_extension_leads_to_terminal(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/btw why".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.omp.wants_terminal.as_deref(), Some("btw"));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info } if text.contains("/btw runs only")
        )));
    });
}

#[gpui::test]
async fn omp_matrix_btw_with_extension_requires_question(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.read_with(cx, |thread, _| assert!(thread.has_flint_extension()));
    thread.update(cx, |thread, cx| thread.send("/btw".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info } if text == "Usage: /btw <question>"
        )));
    });
}

#[gpui::test]
async fn omp_matrix_btw_with_extension_answers_question(cx: &mut TestAppContext) {
    let launcher = flint_answer_script(json!({"answer": "42"}));
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/btw meaning?".into(), cx));
    cx.run_until_parked();
    let prompts = prompt_texts(&launcher);
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].starts_with("/flint-btw "));
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Assistant { text, .. } if text == "42"
        )));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text == "Side answer: it stays out of the conversation."
        )));
    });
}

#[gpui::test]
async fn omp_matrix_btw_with_extension_error_notice(cx: &mut TestAppContext) {
    let launcher = flint_answer_script(json!({"error": "model down"}));
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/btw why".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text == "/btw failed: model down"
        )));
    });
}

#[gpui::test]
async fn omp_matrix_btw_while_running_is_deferred(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("work".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("/btw later".into(), cx));
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["work"]);
    thread.read_with(cx, |thread, _| {
        assert!(thread.status.is_running());
        assert_eq!(thread.omp.extension.deferred, ["/btw later"]);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text == "The side question waits for the turn to end."
        )));
    });
}

#[gpui::test]
async fn omp_matrix_clear_with_extension_while_running_waits(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("work".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("/clear".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/new"), 1);
    thread.read_with(cx, |thread, _| {
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text == "Wait for the current response to finish or abort it before resetting the context."
        )));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::User { text } if text == "work"
        )));
    });
}

#[gpui::test]
async fn omp_matrix_clear_extension_success_singular(cx: &mut TestAppContext) {
    let launcher =
        flint_answer_script(json!({"dropped": 1, "tree": {"leafId": "leaf", "entries": []}}));
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("hello".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("/clear".into(), cx));
    cx.run_until_parked();
    let prompts = prompt_texts(&launcher);
    assert_eq!(prompts.len(), 2);
    assert!(prompts[1].starts_with("/flint-clear "));
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(
            thread
                .omp
                .extension
                .tree
                .as_ref()
                .and_then(|tree| tree.leaf_id.as_deref()),
            Some("leaf")
        );
        assert_eq!(thread.entries.len(), 1);
        assert!(matches!(
            &thread.entries[0],
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text == "Context reset — 1 message dropped; session continues."
        ));
    });
}

#[gpui::test]
async fn omp_matrix_clear_extension_success_plural(cx: &mut TestAppContext) {
    let launcher = flint_answer_script(json!({"dropped": 2}));
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/clear".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(matches!(
            thread.entries.last(),
            Some(ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info })
                if text == "Context reset — 2 messages dropped; session continues."
        ));
    });
}

#[gpui::test]
async fn omp_matrix_clear_extension_error_notice(cx: &mut TestAppContext) {
    let launcher = flint_answer_script(json!({"error": "nope"}));
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/clear".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text == "Could not clear the context: nope"
        )));
    });
}

#[gpui::test]
async fn omp_matrix_tree_refresh_success(cx: &mut TestAppContext) {
    let launcher = flint_answer_script(json!({
        "leafId": "leaf-9",
        "entries": [{"id": "e", "depth": 0, "kind": "user", "text": "hi", "label": null, "onPath": true}]
    }));
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| thread.refresh_omp_tree(cx));
    cx.run_until_parked();
    let prompts = prompt_texts(&launcher);
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].starts_with("/flint-tree "));
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.extension.tree_loading);
        assert_eq!(thread.omp.extension.tree_error, None);
        let tree = thread.omp.extension.tree.as_ref().unwrap();
        assert_eq!(tree.leaf_id.as_deref(), Some("leaf-9"));
        assert_eq!(tree.entries.len(), 1);
    });
}

#[gpui::test]
async fn omp_matrix_tree_refresh_error(cx: &mut TestAppContext) {
    let launcher = flint_answer_script(json!({"error": "bad tree"}));
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| thread.refresh_omp_tree(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.extension.tree_loading);
        assert_eq!(
            thread.omp.extension.tree_error.as_deref(),
            Some("Could not read the session tree: bad tree")
        );
        assert!(thread.omp.extension.tree.is_none());
    });
}

#[gpui::test]
async fn omp_matrix_tree_refresh_without_extension_does_nothing(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.refresh_omp_tree(cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.extension.tree_loading);
        assert!(thread.omp.extension.tree.is_none());
    });
}

#[gpui::test]
async fn omp_matrix_tree_refresh_while_working_does_nothing(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("work".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.refresh_omp_tree(cx));
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["work"]);
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.extension.tree_loading);
    });
}

#[gpui::test]
async fn omp_matrix_tree_refresh_keeps_loading_until_answer(cx: &mut TestAppContext) {
    let captured = Arc::new(Mutex::new(None::<(Value, String)>));
    let script_captured = captured.clone();
    let launcher = omp_agent(move |message, _agent| {
        if method(message) == Some("session/prompt") {
            let text = message["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap_or_default();
            if let Some(rest) = text.strip_prefix("/flint-tree ") {
                let arguments: Value = serde_json::from_str(rest).unwrap();
                let out = arguments["out"].as_str().unwrap().to_string();
                *script_captured.lock() = Some((message["id"].clone(), out));
            }
        }
    });
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| thread.refresh_omp_tree(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.omp.extension.tree_loading);
        assert!(matches!(thread.status, ThreadStatus::Working { .. }));
    });
    let (id, out) = captured.lock().clone().unwrap();
    std::fs::write(&out, r#"{"leafId": "late", "entries": []}"#).unwrap();
    launcher
        .agent()
        .respond(&id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.extension.tree_loading);
        assert_eq!(
            thread
                .omp
                .extension
                .tree
                .as_ref()
                .and_then(|tree| tree.leaf_id.as_deref()),
            Some("late")
        );
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
}

#[gpui::test]
async fn omp_matrix_navigate_cancelled_changes_nothing(cx: &mut TestAppContext) {
    let launcher = flint_answer_script(json!({
        "cancelled": true,
        "editorText": "ignored",
        "tree": {"leafId": "ignored", "entries": []}
    }));
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.navigate_omp_tree("entry-id".into(), true, cx);
    });
    cx.run_until_parked();
    let prompts = prompt_texts(&launcher);
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].starts_with("/flint-navigate "));
    assert!(prompts[0].contains("\"id\":\"entry-id\""));
    assert!(prompts[0].contains("\"summarize\":true"));
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.omp.extension.composer_text, None);
        assert!(thread.omp.extension.tree.is_none());
        assert_eq!(thread.omp.extension.tree_error, None);
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
}

#[gpui::test]
async fn omp_matrix_navigate_success_replays_session(cx: &mut TestAppContext) {
    let launcher = omp_agent(move |message, agent| match method(message) {
        Some("session/prompt") => {
            let text = message["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap_or_default();
            if let Some(rest) = text.strip_prefix("/flint-navigate ") {
                let arguments: Value = serde_json::from_str(rest).unwrap();
                let out = arguments["out"].as_str().unwrap();
                std::fs::write(
                    out,
                    json!({
                        "cancelled": false,
                        "editorText": "put back",
                        "tree": {"leafId": "new-leaf", "entries": []}
                    })
                    .to_string(),
                )
                .unwrap();
            }
            agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
        }
        Some("session/load") => {
            agent.update(
                &session_id(),
                json!({"sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "Replayed"}}),
            );
            agent.respond(&message["id"], fixture(fixtures::SESSION_NEW));
        }
        _ => {}
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.navigate_omp_tree("entry".into(), false, cx);
    });
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/load"), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.omp.extension.composer_text.as_deref(),
            Some("put back")
        );
        assert_eq!(
            thread
                .omp
                .extension
                .tree
                .as_ref()
                .and_then(|tree| tree.leaf_id.as_deref()),
            Some("new-leaf")
        );
        assert_eq!(thread.omp.extension.tree_error, None);
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Assistant { text, .. } if text == "Replayed"
        )));
    });
}

#[gpui::test]
async fn omp_matrix_navigate_error_sets_tree_error(cx: &mut TestAppContext) {
    let launcher = flint_answer_script(json!({"error": "gone"}));
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.navigate_omp_tree("entry".into(), false, cx);
    });
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/load"), 0);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.omp.extension.tree_error.as_deref(),
            Some("Could not go there: gone")
        );
        assert_eq!(thread.omp.extension.composer_text, None);
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
}

#[gpui::test]
async fn omp_matrix_extension_listing_error_sets_error(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("_omp/extensions") {
            agent.fail(&message["id"], "no dashboard");
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.refresh_omp_extensions(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let error = thread.omp.error.as_deref().expect("an error");
        assert!(
            error.starts_with("Could not list omp's extensions:"),
            "{error}"
        );
        assert!(error.contains("no dashboard"), "{error}");
        assert!(thread.omp.extensions.is_none());
    });
}

#[gpui::test]
async fn omp_matrix_extension_toggle_error_sets_error(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| match method(message) {
        Some("_omp/extensions") => agent.respond(&message["id"], fixture(fixtures::EXTENSIONS)),
        Some("_omp/extensions/toggle") => agent.fail(&message["id"], "cannot toggle"),
        _ => {}
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.toggle_omp_provider("builtin-defaults", false, cx);
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let error = thread.omp.error.as_deref().expect("an error");
        assert!(
            error.starts_with("Could not switch builtin-defaults:"),
            "{error}"
        );
        assert!(error.contains("cannot toggle"), "{error}");
        assert_eq!(thread.omp.extensions.as_ref().map(Vec::len), Some(2));
    });
}

#[gpui::test]
async fn omp_matrix_compaction_notices_follow_notifications(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    let agent = launcher.agent();
    for params in [
        json!({"sessionId": session_id()}),
        json!({"sessionId": session_id()}),
        json!({"sessionId": session_id(), "skipped": true}),
        json!({"sessionId": session_id(), "aborted": true}),
    ] {
        agent.send(json!({"jsonrpc": "2.0", "method": "_omp/compaction/start", "params": params}));
        agent.send(json!({"jsonrpc": "2.0", "method": "_omp/compaction/end", "params": params}));
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let notices = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Notice { text, kind } if !kind.is_error() => Some(text.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            notices,
            [
                "Compacting the conversation…",
                "Compacted the conversation.",
                "Compacting the conversation…",
                "Compacted the conversation.",
                "Compacting the conversation…",
                "Compacting the conversation…",
                "Compacting stopped.",
            ]
        );
        assert!(
            thread.entries.iter().all(|entry| !matches!(
                entry,
                ThreadEntry::Notice {
                    kind: crate::thread::NoticeKind::Compacting,
                    ..
                }
            )),
            "no compacting notice keeps spinning after it ended"
        );
    });
}

#[gpui::test]
async fn omp_matrix_compaction_error_wins(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    launcher.agent().send(json!({
        "jsonrpc": "2.0", "method": "_omp/compaction/end",
        "params": {"sessionId": session_id(), "errorMessage": "  boom  ", "aborted": true}
    }));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text == "Compacting failed: boom"
        )));
    });
}

#[gpui::test]
async fn omp_matrix_retry_notices_follow_notifications(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    let agent = launcher.agent();
    let notifications = [
        (
            "_omp/retry/start",
            json!({"sessionId": session_id(), "attempt": 2, "maxAttempts": 5, "delayMs": 1500, "errorMessage": "rate limited"}),
        ),
        (
            "_omp/retry/start",
            json!({"sessionId": session_id(), "attempt": 1}),
        ),
        (
            "_omp/retry/end",
            json!({"sessionId": session_id(), "success": false, "finalError": " gave up "}),
        ),
        (
            "_omp/retry/end",
            json!({"sessionId": session_id(), "success": false}),
        ),
        (
            "_omp/retry/end",
            json!({"sessionId": session_id(), "success": true}),
        ),
        ("_omp/retry/end", json!({"sessionId": session_id()})),
    ];
    for (method_name, params) in notifications {
        agent.send(json!({"jsonrpc": "2.0", "method": method_name, "params": params}));
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let notices = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Notice { text, kind } => Some((text.to_string(), kind.is_error())),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            notices,
            [
                (
                    "Retrying (2/5) in 2s after: rate limited".to_string(),
                    false
                ),
                ("Retrying".to_string(), false),
                ("Retrying failed: gave up".to_string(), true),
                ("Retrying failed.".to_string(), true),
            ]
        );
    });
}

#[gpui::test]
async fn omp_matrix_extension_notifications_ignore_other_sessions(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    let agent = launcher.agent();
    agent.send(json!({"jsonrpc": "2.0", "method": "_omp/compaction/start",
        "params": {"sessionId": "another-session"}}));
    agent.send(json!({"jsonrpc": "2.0", "method": "_omp/compaction/start",
        "params": "not an object"}));
    agent.send(json!({"jsonrpc": "2.0", "method": "_omp/unknown",
        "params": {"sessionId": session_id()}}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(
            thread
                .entries
                .iter()
                .all(|entry| !matches!(entry, ThreadEntry::Notice { .. }))
        );
    });
}

#[gpui::test]
async fn omp_matrix_usage_update_sets_context(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "usage_update", "used": 1000, "size": 2000}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let context = thread.context.clone().expect("context usage");
        assert_eq!((context.used, context.size), (1000, 2000));
        assert_eq!(context.percent(), 50);
    });
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "usage_update", "used": 2500, "size": 2000}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let context = thread.context.clone().expect("context usage");
        assert_eq!((context.used, context.size), (2500, 2000));
        assert_eq!(context.percent(), 100);
    });
}

#[gpui::test]
async fn omp_matrix_turn_usage_fills_turn_stats(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/prompt") {
            agent.respond(
                &message["id"],
                json!({"stopReason": "end_turn", "usage": {
                    "inputTokens": 10, "outputTokens": 20, "cachedReadTokens": 3,
                    "cachedWriteTokens": 4, "totalTokens": 30
                }}),
            );
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("go".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let stats = thread.last_turn.as_ref().expect("turn stats");
        assert_eq!(stats.input_tokens, Some(10));
        assert_eq!(stats.output_tokens, Some(20));
        assert_eq!(stats.cached_read_tokens, Some(3));
        assert_eq!(stats.cached_write_tokens, Some(4));
        assert_eq!(stats.total_tokens, Some(30));
        assert_eq!(stats.cost, None);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::TurnEnd(turn) if turn == stats
        )));
    });
}

#[gpui::test]
async fn omp_matrix_session_info_update_sets_title(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "session_info_update", "title": "Named session"}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.title.as_ref(), "Named session");
    });
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "session_info_update", "title": "   "}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.title.as_ref(), "Named session");
    });
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "session_info_update", "title": "Second"}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.title.as_ref(), "Second");
    });
}

#[gpui::test]
async fn omp_matrix_loop_command_states(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/loop 3".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert!(thread.omp.scheduling.loop_enabled);
        assert_eq!(
            thread.omp.scheduling.loop_status().as_deref(),
            Some("Loop waiting for a prompt · 3 of 3 iterations remaining")
        );
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info } if text == "Loop mode enabled."
        )));
    });
    thread.update(cx, |thread, cx| thread.send("/loop".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.scheduling.loop_enabled);
        assert_eq!(thread.omp.scheduling.loop_status(), None);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info } if text == "Loop mode disabled."
        )));
    });
}

#[gpui::test]
async fn omp_matrix_loop_invalid_arguments_are_error_notices(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/loop 0".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.scheduling.loop_enabled);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text == "Loop count must be a positive integer."
        )));
    });
}

#[gpui::test]
async fn omp_matrix_loop_with_prompt_sends_and_keeps_running(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/loop 2 go".into(), cx));
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["go"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.omp.scheduling.loop_prompt.as_deref(), Some("go"));
        assert_eq!(
            thread.omp.scheduling.loop_status().as_deref(),
            Some("Loop running · 2 of 2 iterations remaining")
        );
    });
}

#[gpui::test]
async fn omp_matrix_loop_replaces_prompt_while_enabled(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/loop 2 first".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("/loop second".into(), cx));
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["first", "second"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.omp.scheduling.loop_prompt.as_deref(), Some("second"));
    });
}

#[gpui::test]
async fn omp_matrix_loop_condition_success_repeats_prompt(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let script_calls = calls.clone();
    let runner: crate::thread::omp::scheduling::ConditionRunner = Arc::new(
        move |command: &str,
              directory: &Path|
              -> Result<crate::thread::omp::scheduling::ConditionExit> {
            script_calls
                .lock()
                .push((command.to_string(), directory.to_path_buf()));
            Ok(crate::thread::omp::scheduling::ConditionExit::Exited {
                code: Some(0),
                output: String::new(),
            })
        },
    );
    thread.update(cx, |thread, _| {
        thread.omp.scheduling.condition_runner = runner;
    });
    thread.update(cx, |thread, cx| {
        thread.send("/loop --while true go".into(), cx)
    });
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["go"]);
    cx.executor().advance_clock(scheduling::LOOP_DELAY);
    cx.run_until_parked();
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["go", "go"]);
    let recorded = calls.lock().clone();
    assert_eq!(
        recorded,
        vec![("true".to_string(), PathBuf::from("/code/app"))]
    );
}

#[gpui::test]
async fn omp_matrix_loop_condition_failure_disables_loop(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    let runner: crate::thread::omp::scheduling::ConditionRunner = Arc::new(
        |_: &str, _: &Path| -> Result<crate::thread::omp::scheduling::ConditionExit> {
            Err(anyhow!("boom"))
        },
    );
    thread.update(cx, |thread, _| {
        thread.omp.scheduling.condition_runner = runner;
    });
    thread.update(cx, |thread, cx| {
        thread.send("/loop --while true go".into(), cx)
    });
    cx.run_until_parked();
    cx.executor().advance_clock(scheduling::LOOP_DELAY);
    cx.run_until_parked();
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.scheduling.loop_enabled);
        assert_eq!(thread.omp.scheduling.loop_status(), None);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text == "Loop condition `true` could not run: boom. Loop mode disabled."
        )));
    });
}

#[gpui::test]
async fn omp_matrix_queue_usage_and_idle_send(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/queue".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text == "Usage: /queue <message> (or start a prompt with -> / =>)"
        )));
    });
    thread.update(cx, |thread, cx| thread.send("/queue  hello  ".into(), cx));
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["hello"]);
}

#[gpui::test]
async fn omp_matrix_queue_while_working_waits_for_turn(cx: &mut TestAppContext) {
    let work_id = Arc::new(Mutex::new(None::<Value>));
    let script_work_id = work_id.clone();
    let launcher = omp_agent(move |message, agent| match method(message) {
        Some("session/prompt") => {
            let text = message["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if text == "work" {
                *script_work_id.lock() = Some(message["id"].clone());
            } else {
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
            }
        }
        Some("_session/steering") => {
            agent.respond(&message["id"], json!({"outcome": "promptRequired"}));
        }
        _ => {}
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("work".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("/queue later".into(), cx));
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["work"]);
    assert!(requests(&launcher, "_session/steering").is_empty());
    thread.read_with(cx, |thread, _| {
        assert!(thread.status.is_running());
        assert_eq!(super::super::tests::queued_texts(thread), ["later"]);
        assert!(!thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::User { text } if text == "later"
        )));
    });
    let id = work_id.lock().clone().expect("the work prompt");
    launcher
        .agent()
        .respond(&id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["work", "later"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle)
    });
}

#[gpui::test]
async fn omp_reports_on_background_jobs_are_not_the_users_words(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("work".into(), cx));
    cx.run_until_parked();
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text",
            "text": "Background job sleep-4 finished after 15.0s: sleep 15"}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let written = thread
            .entries
            .iter()
            .filter(|entry| matches!(entry, ThreadEntry::User { .. }))
            .count();
        assert_eq!(written, 1);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text == "Background job sleep-4 finished after 15.0s: sleep 15"
        )));
    });
}

#[gpui::test]
async fn omp_background_command_survives_stop_and_waits_before_the_next_answer(
    cx: &mut TestAppContext,
) {
    let first_prompt = Arc::new(Mutex::new(None::<Value>));
    let second_prompt = Arc::new(Mutex::new(None::<Value>));
    let launcher = omp_agent({
        let first = first_prompt;
        let second = second_prompt.clone();
        move |message, agent| {
            let session = session_id();
            match method(message) {
                Some("session/prompt") => {
                    let text = message["params"]["prompt"][0]["text"]
                        .as_str()
                        .unwrap_or_default();
                    if text == "run sleep 47" {
                        *first.lock() = Some(message["id"].clone());
                        agent.update(
                            &session,
                            json!({"sessionUpdate": "tool_call", "toolCallId": "toolu_A",
                                "name": "bash", "title": "$ sleep 47", "kind": "execute",
                                "status": "in_progress",
                                "rawInput": {"command": "sleep 47"}}),
                        );
                    } else if text == "say only the word fine" {
                        *second.lock() = Some(message["id"].clone());
                        agent.update(
                            &session,
                            json!({"sessionUpdate": "agent_message_chunk",
                                "content": {"type": "text", "text": "fine"}}),
                        );
                    }
                }
                Some("session/cancel") => {
                    agent.update(
                        &session,
                        json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_A",
                            "_meta": {"terminal_exit": {"terminal_id": "T",
                                "exit_code": null, "signal": null}}}),
                    );
                    if let Some(id) = first.lock().take() {
                        agent.respond(&id, json!({"stopReason": "cancelled"}));
                    }
                }
                _ => {}
            }
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("run sleep 47".into(), cx));
    cx.run_until_parked();
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_A",
            "status": "completed",
            "rawOutput": {
                "content": [{"type": "text", "text":
                    "[backgrounded as sleep-1 (incoming message), deadline 60s total; result arrives as follow-up; never poll]"}],
                "details": {"async": {"state": "running", "jobId": "sleep-1",
                    "type": "bash"}}}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("toolu_A").expect("the command");
        assert_eq!(tool.status, ToolCallStatus::Completed);
        assert!(tool.background, "the command runs in the background");
        assert!(thread.has_background_work());
        assert!(
            thread
                .background_work_label()
                .is_some_and(|label| label.contains("sleep 47"))
        );
    });
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        let tool = thread.tool("toolu_A").expect("the command");
        assert_eq!(tool.status, ToolCallStatus::Completed);
        assert!(tool.background, "Stop ends only the answer");
        assert!(thread.has_background_work());
        assert!(
            thread
                .background_work_label()
                .is_some_and(|label| label.contains("sleep 47")),
            "the thread names the command that runs on"
        );
    });
    thread.update(cx, |thread, cx| {
        thread.send("say only the word fine".into(), cx)
    });
    cx.run_until_parked();
    assert!(second_prompt.lock().is_some());
    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Working { .. }));
        assert!(thread.is_waiting_for_background());
        assert!(
            thread
                .background_work_label()
                .is_some_and(|label| label.contains("sleep 47")),
            "the answer waits for the command"
        );
    });
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_A",
            "status": "in_progress",
            "rawOutput": {
                "content": [{"type": "text", "text": ""}],
                "details": {"async": {"state": "running", "jobId": "sleep-1",
                    "type": "bash"}}}}),
    );
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_A",
            "status": "completed",
            "rawOutput": {
                "content": [{"type": "text",
                    "text": "(no output, exit code 0)\n\n[took 47.05s]"}],
                "details": {"timeoutSeconds": 60, "wallTimeMs": 47046.6}}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let tool = thread.tool("toolu_A").expect("the command");
        assert!(!tool.background);
        assert!(!thread.has_background_work());
    });
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "user_message_chunk",
            "content": {"type": "text",
                "text": "Background job sleep-1 finished after 47.0s: sleep 47"}}),
    );
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text",
                "text": "The `sleep 47` job finished with exit code 0 after 47.05s."}}),
    );
    cx.run_until_parked();
    let id = second_prompt.lock().take().expect("the second prompt");
    launcher
        .agent()
        .respond(&id, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(!thread.has_background_work());
        assert!(!thread.is_waiting_for_background());
    });
}

#[gpui::test]
async fn stopping_omp_background_work_sends_jobs_kill_all(cx: &mut TestAppContext) {
    let prompt_id = Arc::new(Mutex::new(None::<Value>));
    let launcher = omp_agent(move |message, agent| {
        let session = session_id();
        match method(message) {
            Some("session/prompt") => {
                let text = message["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or_default();
                if text == "run sleep 47" {
                    *prompt_id.lock() = Some(message["id"].clone());
                    agent.update(
                        &session,
                        json!({"sessionUpdate": "tool_call", "toolCallId": "toolu_A",
                                "name": "bash", "title": "$ sleep 47", "kind": "execute",
                                "status": "in_progress",
                                "rawInput": {"command": "sleep 47"}}),
                    );
                } else if text == "/jobs kill all" {
                    agent.update(
                            &session,
                            json!({"sessionUpdate": "agent_message_chunk",
                                "content": {"type": "text", "text": "Cancelled 1 background job."}}),
                        );
                    agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
                }
            }
            Some("session/cancel") => {
                if let Some(id) = prompt_id.lock().take() {
                    agent.respond(&id, json!({"stopReason": "cancelled"}));
                }
            }
            _ => {}
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("run sleep 47".into(), cx));
    cx.run_until_parked();
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_A",
            "status": "completed",
            "rawOutput": {"details": {"async": {"state": "running", "jobId": "sleep-1",
                "type": "bash"}}}}),
    );
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(thread.has_background_work());
        assert!(thread.can_stop_background_work());
    });
    thread.update(cx, |thread, cx| thread.stop_background_work(cx));
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["run sleep 47", "/jobs kill all"]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(!thread.has_background_work());
        assert!(
            thread.last_turn_stopped(),
            "no notification says it finished"
        );
        let tool = thread.tool("toolu_A").expect("the command");
        assert_eq!(tool.status, ToolCallStatus::Failed);
        assert_eq!(tool.failure, Some(ToolFailure::Cancelled));
        assert!(!thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Assistant { text, .. } if text.contains("Cancelled")
        )));
    });
}

#[gpui::test]
async fn omp_matrix_follow_up_when_idle_sends_directly(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send_follow_up("hi".into(), cx));
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["hi"]);
    thread.read_with(cx, |thread, _| {
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::User { text } if text == "hi"
        )));
    });
}

#[gpui::test]
async fn omp_matrix_in_terminal_ignores_send(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, _| thread.omp.in_terminal = true);
    thread.update(cx, |thread, cx| thread.send("hello".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| assert!(thread.entries.is_empty()));
}

#[gpui::test]
async fn omp_matrix_continue_in_terminal_refuses_while_running(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("work".into(), cx));
    cx.run_until_parked();
    let line = thread.update(cx, |thread, cx| thread.continue_in_terminal(cx));
    assert_eq!(line, None);
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.in_terminal);
        assert_eq!(thread.omp.wants_terminal, None);
    });
    assert_eq!(count_requests(&launcher, "session/close"), 0);
}

#[gpui::test]
async fn omp_matrix_continue_in_terminal_marks_and_closes(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/close") {
            agent.respond(&message["id"], json!({}));
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, _| {
        thread.omp.wants_terminal = Some("tree".into());
    });
    let line = thread.update(cx, |thread, cx| thread.continue_in_terminal(cx));
    assert_eq!(
        line,
        Some(vec![
            "omp".to_string(),
            "--resume".to_string(),
            session_id()
        ])
    );
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/close"), 1);
    thread.read_with(cx, |thread, _| {
        assert!(thread.omp.in_terminal);
        assert_eq!(thread.omp.wants_terminal, None);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text.starts_with("Continued in omp's terminal.")
        )));
    });
}

#[gpui::test]
async fn omp_matrix_pick_up_from_terminal_replays_session(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/load") {
            agent.update(
                &session_id(),
                json!({"sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "Welcome back"}}),
            );
            agent.respond(&message["id"], fixture(fixtures::SESSION_NEW));
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, _| thread.omp.in_terminal = true);
    thread.update(cx, |thread, cx| thread.pick_up_from_terminal(cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/load"), 1);
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.in_terminal);
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Assistant { text, .. } if text == "Welcome back"
        )));
    });
}

#[gpui::test]
async fn omp_matrix_pick_up_from_terminal_keeps_state_when_resume_unavailable(
    cx: &mut TestAppContext,
) {
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({
                    "protocolVersion": 1,
                    "agentInfo": {"name": "omp", "title": "omp", "version": "19.8.4"},
                    "agentCapabilities": {"loadSession": false, "sessionCapabilities": {}}
                }),
            ),
            Some("session/new") => agent.respond(id, fixture(fixtures::SESSION_NEW)),
            _ => {}
        }
    }));
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, _| {
        thread.omp.in_terminal = true;
        thread.entries.push(ThreadEntry::User {
            text: "before".into(),
        });
        thread.cost = Some(crate::thread::SessionCost {
            amount: 1.23,
            currency: "USD".into(),
        });
        thread.credits = Some(4.5);
    });
    thread.update(cx, |thread, cx| thread.pick_up_from_terminal(cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/load"), 0);
    assert_eq!(count_requests(&launcher, "session/resume"), 0);
    thread.read_with(cx, |thread, _| {
        assert!(thread.omp.in_terminal);
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.cost.as_ref().map(|cost| cost.amount), Some(1.23));
        assert_eq!(thread.credits, Some(4.5));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::User { text } if text == "before"
        )));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text.contains("cannot resume sessions")
        )));
    });
}

#[gpui::test]
async fn omp_matrix_fork_while_running_refuses(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("work".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.fork_session(cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/fork"), 0);
    thread.read_with(cx, |thread, _| {
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Info }
                if text == "Stop the running turn before forking the session."
        )));
    });
}

#[gpui::test]
async fn omp_matrix_fork_missing_session_id_is_error_notice(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/fork") {
            agent.respond(&message["id"], json!({}));
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.fork_session(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.session_id(), Some(session_id().as_str()));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text.starts_with("Could not fork the session:")
                    && text.contains("the fork has no session id")
        )));
    });
}

#[gpui::test]
async fn omp_matrix_fork_invalid_config_options_is_error_notice(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/fork") {
            agent.respond(
                &message["id"],
                json!({"sessionId": "new-id", "configOptions": "bad"}),
            );
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.fork_session(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.session_id(), Some(session_id().as_str()));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text.starts_with("Could not fork the session: reading the fork's options")
        )));
    });
}

#[gpui::test]
async fn omp_matrix_config_set_agent_enabled_reenables(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let cli = FakeOmpCli::new(false, false);
    let thread = thread_with_cli(&cli, &launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.set_agent_enabled("scout", false, cx)
    });
    cx.run_until_parked();
    let disabled = cli.settings.lock().clone();
    assert_eq!(disabled["task.disabledAgents"], json!(["scout"]));
    thread.update(cx, |thread, cx| thread.set_agent_enabled("scout", true, cx));
    cx.run_until_parked();
    let enabled = cli.settings.lock().clone();
    assert_eq!(enabled["task.disabledAgents"], json!([]));
    thread.read_with(cx, |thread, _| {
        assert!(
            thread
                .omp
                .config
                .as_ref()
                .unwrap()
                .disabled_agents
                .is_empty()
        );
    });
}

#[gpui::test]
async fn omp_matrix_config_refresh_without_config_is_noop(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.set_model_role("default", Some("p/m".into()), cx);
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.omp.config.is_none());
        assert_eq!(thread.omp.error, None);
    });
    assert_eq!(count_requests(&launcher, "session/set_config_option"), 0);
}

struct FailingOmpCli;

impl OmpCli for FailingOmpCli {
    fn run(&self, _arguments: Vec<String>) -> BoxFuture<'static, Result<String>> {
        Box::pin(async { Err::<String, _>(anyhow!("boom")) })
    }

    fn read_agent_files(
        &self,
        _directories: Vec<PathBuf>,
    ) -> BoxFuture<'static, Vec<(PathBuf, String, String)>> {
        Box::pin(async { Vec::<(PathBuf, String, String)>::new() })
    }

    fn open_terminal(&self, _: PathBuf, _: Vec<String>) -> BoxFuture<'static, anyhow::Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

#[gpui::test]
async fn omp_matrix_config_refresh_failure_sets_error(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.set_omp_cli(Arc::new(FailingOmpCli));
        thread.refresh_omp_config(cx);
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.loading);
        assert!(thread.omp.config.is_none());
        assert_eq!(
            thread.omp.error.as_deref(),
            Some("Could not read omp's settings: boom")
        );
    });
}

#[gpui::test]
async fn omp_matrix_config_refresh_clears_error(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let cli = FakeOmpCli::new(false, false);
    let thread = thread_with_cli(&cli, &launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.omp.error = Some("stale".into());
        thread.refresh_omp_config(cx);
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.loading);
        assert_eq!(thread.omp.error, None);
        assert!(thread.omp.config.is_some());
    });
}

#[gpui::test]
async fn omp_matrix_run_command_sends_prompt(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.run_omp_command("/compact", cx));
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["/compact"]);
}

#[gpui::test]
async fn omp_matrix_clear_without_extension_starts_new_conversation(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("hello".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("/clear".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/new"), 2);
    assert_eq!(prompt_texts(&launcher), ["hello"]);
    thread.read_with(cx, |thread, _| assert!(thread.entries.is_empty()));
}

#[gpui::test]
async fn omp_matrix_tree_without_extension_leads_to_terminal(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("/tree".into(), cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/prompt"), 0);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.omp.wants_terminal.as_deref(), Some("tree"));
    });
}

#[gpui::test]
async fn omp_matrix_pick_up_from_terminal_while_running_keeps_in_terminal_state(
    cx: &mut TestAppContext,
) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("work".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, _| {
        thread.omp.in_terminal = true;
        thread.cost = Some(crate::thread::SessionCost {
            amount: 2.0,
            currency: "USD".into(),
        });
        thread.credits = Some(7.0);
        thread.entries.push(ThreadEntry::User {
            text: "before".into(),
        });
    });
    thread.update(cx, |thread, cx| thread.pick_up_from_terminal(cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/load"), 0);
    assert_eq!(count_requests(&launcher, "session/resume"), 0);
    thread.read_with(cx, |thread, _| {
        assert!(thread.omp.in_terminal);
        assert!(thread.status.is_running());
        assert_eq!(thread.cost.as_ref().map(|cost| cost.amount), Some(2.0));
        assert_eq!(thread.credits, Some(7.0));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::User { text } if text == "before"
        )));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text.contains("cannot resume sessions")
        )));
    });
}

#[gpui::test]
async fn omp_matrix_pick_up_from_terminal_success_clears_in_terminal_and_resets_cost_and_credits(
    cx: &mut TestAppContext,
) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/load") {
            agent.update(
                &session_id(),
                json!({"sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "Welcome back"}}),
            );
            agent.respond(&message["id"], fixture(fixtures::SESSION_NEW));
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, _| {
        thread.omp.in_terminal = true;
        thread.cost = Some(crate::thread::SessionCost {
            amount: 1.5,
            currency: "USD".into(),
        });
        thread.credits = Some(3.0);
    });
    thread.update(cx, |thread, cx| thread.pick_up_from_terminal(cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/load"), 1);
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.in_terminal);
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.cost, None);
        assert_eq!(thread.credits, None);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Assistant { text, .. } if text == "Welcome back"
        )));
    });
}

#[gpui::test]
async fn omp_matrix_pick_up_from_terminal_failure_restores_cost_credits_and_keeps_in_terminal(
    cx: &mut TestAppContext,
) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/load") {
            agent.fail(&message["id"], "load broke");
        }
    });
    let thread = start_omp(&launcher, cx);
    let original_session_id = session_id();
    thread.update(cx, |thread, _| {
        thread.omp.in_terminal = true;
        thread.cost = Some(crate::thread::SessionCost {
            amount: 9.0,
            currency: "USD".into(),
        });
        thread.credits = Some(11.0);
        thread.entries.push(ThreadEntry::User {
            text: "kept".into(),
        });
    });
    thread.update(cx, |thread, cx| thread.pick_up_from_terminal(cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/load"), 1);
    thread.read_with(cx, |thread, _| {
        assert!(thread.omp.in_terminal);
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.cost.as_ref().map(|cost| cost.amount), Some(9.0));
        assert_eq!(thread.credits, Some(11.0));
        assert_eq!(thread.session_id(), Some(original_session_id.as_str()));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::User { text } if text == "kept"
        )));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text.contains("Could not resume the session:") && text.contains("load broke")
        )));
    });
}

#[gpui::test]
async fn omp_matrix_new_conversation_resets_cost_and_credits_on_success(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, _| {
        thread.cost = Some(crate::thread::SessionCost {
            amount: 3.5,
            currency: "USD".into(),
        });
        thread.credits = Some(6.0);
        thread
            .entries
            .push(ThreadEntry::User { text: "old".into() });
    });
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/new"), 2);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.cost, None);
        assert_eq!(thread.credits, None);
        assert!(thread.entries.is_empty());
    });
}

#[gpui::test]
async fn omp_matrix_new_conversation_failure_restores_cost_credits_and_transcript(
    cx: &mut TestAppContext,
) {
    let new_calls = Arc::new(Mutex::new(0usize));
    let launcher = Arc::new(FakeLauncher::new({
        move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE)),
                Some("session/new") => {
                    let mut calls = new_calls.lock();
                    *calls += 1;
                    if *calls == 1 {
                        agent.respond(id, fixture(fixtures::SESSION_NEW));
                    } else {
                        agent.fail(id, "nope");
                    }
                }
                Some("session/close") => agent.respond(id, json!({})),
                _ => {}
            }
        }
    }));
    let thread = start_omp(&launcher, cx);
    let original_session_id = session_id();
    thread.update(cx, |thread, _| {
        thread.cost = Some(crate::thread::SessionCost {
            amount: 4.0,
            currency: "USD".into(),
        });
        thread.credits = Some(8.0);
        thread.entries.push(ThreadEntry::User {
            text: "keep me".into(),
        });
    });
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.cost.as_ref().map(|cost| cost.amount), Some(4.0));
        assert_eq!(thread.credits, Some(8.0));
        assert_eq!(thread.session_id(), Some(original_session_id.as_str()));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::User { text } if text == "keep me"
        )));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text.contains("Could not start a new conversation:") && text.contains("nope")
        )));
    });
}

#[gpui::test]
async fn omp_matrix_resume_session_failure_restores_cost_credits_and_transcript(
    cx: &mut TestAppContext,
) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/load") {
            agent.fail(&message["id"], "resume broke");
        }
    });
    let thread = start_omp(&launcher, cx);
    let original_session_id = session_id();
    thread.update(cx, |thread, _| {
        thread.cost = Some(crate::thread::SessionCost {
            amount: 5.0,
            currency: "USD".into(),
        });
        thread.credits = Some(9.0);
        thread.entries.push(ThreadEntry::User {
            text: "old entry".into(),
        });
    });
    thread.update(cx, |thread, cx| {
        thread.resume_session(
            crate::thread::sessions::PastSession {
                id: "01a28ffe-4674-7751-afe0-fea3fe8c963a".into(),
                cwd: PathBuf::from("/code/app"),
                title: Some("Old".into()),
                updated_at: None,
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/load"), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.cost.as_ref().map(|cost| cost.amount), Some(5.0));
        assert_eq!(thread.credits, Some(9.0));
        assert_eq!(thread.session_id(), Some(original_session_id.as_str()));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::User { text } if text == "old entry"
        )));
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text.contains("Could not resume the session:") && text.contains("resume broke")
        )));
    });
}

#[gpui::test]
async fn omp_matrix_resume_session_success_resets_cost_and_credits(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/load") {
            agent.respond(&message["id"], fixture(fixtures::SESSION_NEW));
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, _| {
        thread.cost = Some(crate::thread::SessionCost {
            amount: 1.0,
            currency: "USD".into(),
        });
        thread.credits = Some(2.0);
    });
    thread.update(cx, |thread, cx| {
        thread.resume_session(
            crate::thread::sessions::PastSession {
                id: "01a28ffe-4674-7751-afe0-fea3fe8c963a".into(),
                cwd: PathBuf::from("/code/app"),
                title: Some("Old".into()),
                updated_at: None,
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(count_requests(&launcher, "session/load"), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.cost, None);
        assert_eq!(thread.credits, None);
        assert!(!thread.omp.in_terminal);
    });
}

#[gpui::test]
async fn omp_matrix_startup_model_is_applied_for_omp(cx: &mut TestAppContext) {
    let set_config_requests = Arc::new(Mutex::new(Vec::new()));
    let launcher = Arc::new(FakeLauncher::new({
        let set_config_requests = set_config_requests.clone();
        move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE)),
                Some("session/new") => agent.respond(id, fixture(fixtures::SESSION_NEW)),
                Some("session/set_config_option") => {
                    let config_id = message["params"]["configId"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                    let value = message["params"]["value"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                    set_config_requests
                        .lock()
                        .push((config_id.clone(), value.clone()));
                    let mut options = fixture(fixtures::SESSION_NEW)["configOptions"].clone();
                    if let Some(model) = options
                        .as_array_mut()
                        .and_then(|opts| opts.iter_mut().find(|option| option["id"] == config_id))
                    {
                        model["currentValue"] = json!(value);
                    }
                    agent.respond(id, json!({"configOptions": options}));
                }
                _ => {}
            }
        }
    }));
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
                model: Some("opencode-go/fake-small".into()),
                effort: None,
                mode: None,
                client_version: "0.0.0".into(),
            },
            None,
            launcher,
            None,
            cx,
        )
    });
    cx.run_until_parked();
    let set_config_requests = set_config_requests.lock().clone();
    assert_eq!(
        set_config_requests,
        vec![("model".to_string(), "opencode-go/fake-small".to_string())]
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        let model = thread
            .options
            .iter()
            .find(|option| option.category == crate::thread::OptionCategory::Model)
            .expect("model option");
        assert_eq!(model.current.as_ref(), "opencode-go/fake-small");
    });
}

mod deep_omp_regression;

#[gpui::test]
async fn one_failed_usage_request_does_not_end_the_quota(cx: &mut TestAppContext) {
    let answers = Arc::new(Mutex::new(vec![
        Ok(json!({"reports": [{"provider": "one"}]})),
        Err("omp is busy"),
        Ok(json!({"reports": [{"provider": "three"}]})),
    ]));
    let launcher = omp_agent({
        let answers = answers.clone();
        move |message, agent| {
            if method(message) == Some("_omp/usage") {
                match answers.lock().remove(0) {
                    Ok(answer) => agent.respond(&message["id"], answer),
                    Err(error) => agent.fail(&message["id"], error),
                }
            }
        }
    });
    let thread = start_omp(&launcher, cx);
    let provider = |cx: &mut TestAppContext| {
        thread.read_with(cx, |thread, _| {
            thread.quota_reports.as_ref().unwrap()[0]["provider"].clone()
        })
    };
    assert_eq!(provider(cx), "one");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(120));
    cx.run_until_parked();
    assert_eq!(provider(cx), "one", "the last good numbers stay");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(120));
    cx.run_until_parked();
    assert_eq!(provider(cx), "three");
}

/// An omp with Flint's extension whose answers to its commands wait for the
/// returned function.
fn held_flint_answers(answer: Value) -> (Arc<FakeLauncher>, impl Fn(&FakeLauncher)) {
    let held = Arc::new(Mutex::new(None));
    let launcher = omp_agent({
        let held = held.clone();
        move |message, _| {
            let text = message["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap_or_default();
            if method(message) == Some("session/prompt") && text.starts_with("/flint-") {
                *held.lock() = Some(message.clone());
            }
        }
    });
    (launcher, move |launcher: &FakeLauncher| {
        let message = held.lock().take().unwrap();
        let text = message["params"]["prompt"][0]["text"].as_str().unwrap();
        let (_, arguments) = text.split_once(' ').unwrap();
        let arguments: Value = serde_json::from_str(arguments).unwrap();
        std::fs::write(arguments["out"].as_str().unwrap(), answer.to_string()).unwrap();
        launcher
            .agent()
            .respond(&message["id"], json!({"stopReason": "end_turn"}));
    })
}

#[gpui::test]
async fn a_message_typed_while_omp_clears_its_context_is_kept(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (launcher, answer) = held_flint_answers(json!({"dropped": 2}));
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.send("/clear".into(), cx);
        thread.send("what next?".into(), cx);
    });
    cx.run_until_parked();
    answer(&launcher);
    cx.run_until_parked();
    let prompts = requests(&launcher, "session/prompt");
    assert_eq!(
        prompts.last().unwrap()["prompt"][0]["text"],
        "what next?",
        "{prompts:?}"
    );
    thread.read_with(cx, |thread, _| {
        assert!(
            thread
                .entries
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::User { text } if text == "what next?")),
            "the message shows below the cleared transcript"
        );
        assert!(matches!(thread.status, ThreadStatus::Working { .. }));
    });
}

#[gpui::test]
async fn stopping_drops_the_commands_that_waited(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.send("build".into(), cx);
        thread.send("/btw how long?".into(), cx);
    });
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.cancel(cx);
    });
    cx.run_until_parked();
    let id = launcher
        .agent()
        .received
        .lock()
        .iter()
        .find(|message| method(message) == Some("session/prompt"))
        .unwrap()["id"]
        .clone();
    launcher
        .agent()
        .respond(&id, json!({"stopReason": "cancelled"}));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle)
    });

    thread.update(cx, |thread, cx| {
        thread.send("/btw how long?".into(), cx);
        thread.cancel(cx);
    });
    cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "session/prompt").len(),
        1,
        "a command stopped before it was sent is not sent"
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle)
    });
}

#[gpui::test]
async fn an_omp_that_ends_while_it_reads_its_tree_is_not_reading_any_more(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| thread.refresh_omp_tree(cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    launcher.agent().exit();
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Closed(_)));
        assert!(!thread.omp.extension.tree_loading);
    });
}

#[gpui::test]
async fn omp_is_starting_while_it_forks_and_a_message_waits_for_the_copy(cx: &mut TestAppContext) {
    let held = Arc::new(Mutex::new(None));
    let launcher = omp_agent({
        let held = held.clone();
        move |message, _| {
            if method(message) == Some("session/fork") {
                *held.lock() = Some(message["id"].clone());
            }
        }
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.fork_session(cx);
        assert_eq!(thread.status, ThreadStatus::Starting);
        thread.send("in the copy".into(), cx);
    });
    cx.run_until_parked();
    assert!(requests(&launcher, "session/prompt").is_empty());
    let id = held.lock().take().unwrap();
    launcher.agent().respond(&id, json!({"sessionId": "copy"}));
    cx.run_until_parked();
    let prompts = requests(&launcher, "session/prompt");
    assert_eq!(prompts[0]["sessionId"], "copy");
    assert_eq!(prompts[0]["prompt"][0]["text"], "in the copy");
}

/// An omp whose settings are written one by one, as slowly as asked.
struct SlowOmpCli {
    writes: Mutex<Vec<(String, futures::channel::oneshot::Sender<()>)>>,
}

impl OmpCli for SlowOmpCli {
    fn run(&self, arguments: Vec<String>) -> BoxFuture<'static, Result<String>> {
        match arguments.get(1).map(String::as_str) {
            Some("set") => {
                let (sender, receiver) = futures::channel::oneshot::channel();
                self.writes.lock().push((arguments[3].clone(), sender));
                Box::pin(async move {
                    receiver.await?;
                    Ok("{}".to_string())
                })
            }
            _ => Box::pin(futures::future::ready(Ok(json!({"value": {}}).to_string()))),
        }
    }

    fn read_agent_files(
        &self,
        _directories: Vec<PathBuf>,
    ) -> BoxFuture<'static, Vec<(PathBuf, String, String)>> {
        Box::pin(futures::future::ready(Vec::new()))
    }

    fn open_terminal(&self, _: PathBuf, _: Vec<String>) -> BoxFuture<'static, anyhow::Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

#[gpui::test]
async fn omp_settings_are_written_in_the_order_they_were_chosen(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    let cli = Arc::new(SlowOmpCli {
        writes: Mutex::new(Vec::new()),
    });
    thread.update(cx, |thread, _| {
        thread.set_omp_cli(cli.clone());
        thread.omp.config = Some(OmpConfig::default());
    });
    for models in [&["a/one"][..], &["a/two", "a/three"]] {
        thread.update(cx, |thread, cx| {
            for model in models {
                thread.set_model_role("smol", Some(model.to_string()), cx);
            }
        });
        cx.run_until_parked();
    }
    let (first, done) = cli.writes.lock().remove(0);
    assert_eq!(first, json!({"smol": "a/one"}).to_string());
    assert!(cli.writes.lock().is_empty(), "one write at a time");
    done.send(()).unwrap();
    cx.run_until_parked();
    let (last, done) = cli.writes.lock().remove(0);
    assert_eq!(last, json!({"smol": "a/three"}).to_string());
    done.send(()).unwrap();
    cx.run_until_parked();
    assert!(cli.writes.lock().is_empty());
}

#[gpui::test]
async fn a_schedule_follows_a_thread_and_keeps_its_next_id(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.send("/schedule 10m first".into(), cx)
    });
    cx.run_until_parked();
    let schedule = thread.update(cx, |thread, cx| thread.take_schedule(cx));
    assert_eq!(schedule.len(), 1);
    assert_eq!(schedule[0].text, "first");
    assert_eq!(schedule[0].id, 1);
    assert!(
        thread
            .update(cx, |thread, cx| thread.take_schedule(cx))
            .is_empty()
    );
    let next = start_omp(&launcher, cx);
    next.update(cx, |thread, cx| thread.inherit_schedule(schedule, cx));
    cx.run_until_parked();
    next.update(cx, |thread, cx| {
        thread.send("/schedule 10m second".into(), cx)
    });
    cx.run_until_parked();
    let all = next.update(cx, |thread, cx| thread.take_schedule(cx));
    assert_eq!(
        all.iter()
            .map(|prompt| prompt.text.as_str())
            .collect::<Vec<_>>(),
        ["first", "second"]
    );
    assert_eq!(
        all.iter().map(|prompt| prompt.id).collect::<Vec<_>>(),
        [1, 2]
    );
}

#[gpui::test]
async fn an_omp_overwrite_counts_against_the_text_it_replaced(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) != Some("session/prompt") {
            return;
        }
        for (id, path, details) in [
            (
                "kept",
                "/code/app/kept.rs",
                json!({"resolvedPath": "/code/app/kept.rs", "flintBefore": "a\nb\nc\n"}),
            ),
            (
                "unknown",
                "/code/app/unknown.rs",
                json!({"resolvedPath": "/code/app/unknown.rs"}),
            ),
        ] {
            agent.update(
                &session_id(),
                json!({"sessionUpdate": "tool_call", "toolCallId": id, "name": "write",
                    "title": "Write", "kind": "edit", "status": "pending",
                    "rawInput": {"path": path, "content": "x\n"}}),
            );
            agent.update(
                &session_id(),
                json!({"sessionUpdate": "tool_call_update", "toolCallId": id,
                    "status": "completed", "rawOutput": {"details": details}}),
            );
        }
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("overwrite".into(), cx));
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        let changed = thread
            .changed_files()
            .iter()
            .map(|file| (file.path.clone(), file.old_text.clone()))
            .collect::<Vec<_>>();
        assert_eq!(
            changed,
            [(
                PathBuf::from("/code/app/kept.rs"),
                Some("a\nb\nc\n".to_string())
            )],
            "a write whose earlier text is unknown claims no new file"
        );
        let diff = &thread.changed_diffs()[0];
        assert_eq!((diff.added, diff.removed), (1, 3));
    });
}

#[gpui::test]
async fn an_omp_edit_that_failed_in_part_counts_what_it_applied(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) != Some("session/prompt") {
            return;
        }
        for (id, path, details) in [
            (
                "part",
                "/code/app/part.rs",
                json!({"rejected": "Operation 2 makes no change."}),
            ),
            (
                "none",
                "/code/app/none.rs",
                json!({"errorKind": "no-match"}),
            ),
        ] {
            agent.update(
                &session_id(),
                json!({"sessionUpdate": "tool_call", "toolCallId": id, "name": "edit",
                    "title": "Edit", "kind": "edit", "status": "pending"}),
            );
            agent.update(
                &session_id(),
                json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "failed",
                    "content": [{"type": "diff", "path": path, "oldText": "old\n", "newText": "new\n"}],
                    "rawOutput": {"details": details}}),
            );
        }
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("edit".into(), cx));
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .changed_files()
                .iter()
                .map(|file| file.path.clone())
                .collect::<Vec<_>>(),
            [PathBuf::from("/code/app/part.rs")]
        );
        assert_eq!(thread.changed_file_writes().collect::<Vec<_>>(), [1]);
    });
}

#[gpui::test]
async fn nothing_of_a_replayed_omp_session_runs_in_the_background(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) != Some("session/load") {
            return;
        }
        agent.update(
            &session_id(),
            json!({"sessionUpdate": "tool_call", "toolCallId": "bash", "name": "bash",
                "title": "$ sleep 47", "kind": "execute", "status": "completed",
                "rawInput": {"command": "sleep 47"},
                "rawOutput": {"details": {"async": {"state": "running", "jobId": "sleep-1",
                    "type": "bash"}}}}),
        );
        agent.respond(&message["id"], fixture(fixtures::SESSION_NEW));
    });
    let thread = restore_omp(launcher, cx);

    thread.read_with(cx, |thread, _| {
        assert!(!thread.has_background_work());
        let tool = thread.tool("bash").expect("the command was replayed");
        assert_eq!(tool.status, ToolCallStatus::Completed);
        assert_eq!(tool.failure, None, "nothing says that it was stopped");
    });
}

#[gpui::test]
async fn an_omp_task_is_in_the_background_until_its_last_subagent_ended(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    let started = ["One", "Two"]
        .map(|id| json!({"id": id, "agent": "task", "status": "running", "durationMs": 0}));
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "tool_call", "toolCallId": "task", "name": "task",
            "title": "task", "kind": "other", "status": "completed",
            "rawOutput": {"details": {"progress": started, "results": [],
                "async": {"state": "running", "jobId": "One", "jobIds": ["One", "Two"]}}}}),
    );
    let background = |report: &str, cx: &mut TestAppContext| {
        launcher.agent().update(
            &session_id(),
            json!({"sessionUpdate": "user_message_chunk",
                "content": {"type": "text", "text": report}}),
        );
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            thread.tool("task").expect("the task").background
        })
    };
    assert!(background("Background job One finished after 3s: One", cx));
    assert!(!background("Background job Two finished after 4s: Two", cx));
}

#[gpui::test]
async fn a_replayed_omp_session_knows_how_its_subagents_ended(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) != Some("session/load") {
            return;
        }
        let started = ["Waited", "Reported", "Cancelled", "Lost"]
            .map(|id| json!({"id": id, "agent": "task", "status": "pending", "durationMs": 0}));
        agent.update(
            &session_id(),
            json!({"sessionUpdate": "tool_call", "toolCallId": "task", "name": "task",
                "title": "task", "kind": "other", "status": "completed",
                "rawOutput": {"details": {"progress": started, "results": [],
                    "async": {"state": "running", "jobId": "Waited",
                        "jobIds": ["Waited", "Reported", "Cancelled", "Lost"]}}}}),
        );
        agent.update(
            &session_id(),
            json!({"sessionUpdate": "tool_call", "toolCallId": "wait", "name": "wait",
                "title": "wait", "kind": "other", "status": "pending"}),
        );
        agent.update(
            &session_id(),
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "wait",
            "status": "completed", "rawOutput": {"details": {"op": "wait", "jobs": [
                {"id": "Waited", "type": "task", "status": "completed", "durationMs": 15876},
                {"id": "Lost", "type": "task", "status": "running", "durationMs": 9000},
                {"id": "Reported", "type": "bash", "status": "completed", "durationMs": 1},
            ]}}}),
        );
        agent.update(
            &session_id(),
            json!({"sessionUpdate": "user_message_chunk", "messageId": "report",
                "content": {"type": "text", "text":
                    "Background job Reported failed after 3s: Reported\n\
                     Background job Cancelled was cancelled after 4s: Cancelled"}}),
        );
        agent.respond(&message["id"], fixture(fixtures::SESSION_NEW));
    });
    let thread = restore_omp(launcher, cx);

    thread.read_with(cx, |thread, _| {
        let subagents = thread
            .tool("task")
            .expect("the task was replayed")
            .subagents();
        assert_eq!(
            subagents
                .iter()
                .map(|subagent| (subagent.id.as_ref(), subagent.status, subagent.duration))
                .collect::<Vec<_>>(),
            [
                (
                    "Waited",
                    SubagentStatus::Completed,
                    Some(Duration::from_millis(15876))
                ),
                ("Reported", SubagentStatus::Failed, None),
                ("Cancelled", SubagentStatus::Aborted, None),
                ("Lost", SubagentStatus::Aborted, None),
            ]
        );
    });
}

fn restore_omp(launcher: Arc<FakeLauncher>, cx: &mut TestAppContext) -> Entity<AgentThread> {
    let thread = cx.new(|cx| {
        AgentThread::restore(
            StartOptions {
                harness: Harness::Omp,
                command: AgentCommand {
                    program: PathBuf::from("omp"),
                    arguments: vec!["acp".to_string()],
                    environment: Vec::new(),
                },
                directory: PathBuf::from("/code/app"),
                model: None,
                effort: None,
                mode: None,
                client_version: "0.0.0".into(),
            },
            crate::thread::sessions::PastSession {
                id: session_id().into(),
                cwd: PathBuf::from("/code/app"),
                title: Some("replayed".into()),
                updated_at: None,
            },
            launcher,
            None,
            cx,
        )
    });
    cx.run_until_parked();
    thread
}

#[gpui::test]
async fn a_replayed_omp_job_report_stays_a_notice(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) != Some("session/load") {
            return;
        }
        agent.update(
            &session_id(),
            json!({"sessionUpdate": "tool_call", "toolCallId": "sleep", "name": "bash",
                "title": "sleep 12", "kind": "execute", "status": "completed",
                "rawOutput": {"details": {"async": {"state": "running", "jobId": "sleep-1"}}}}),
        );
        for (id, text) in [
            (
                "report",
                "Background job sleep-1 finished after 12s: sleep 12",
            ),
            ("typed", "Background job nine is stuck, why?"),
        ] {
            agent.update(
                &session_id(),
                json!({"sessionUpdate": "user_message_chunk", "messageId": id,
                    "content": {"type": "text", "text": text}}),
            );
        }
        agent.respond(&message["id"], fixture(fixtures::SESSION_NEW));
    });
    let thread = restore_omp(launcher, cx);

    thread.read_with(cx, |thread, _| {
        let messages = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::User { text } => Some(format!("user: {text}")),
                ThreadEntry::Notice { text, .. } => Some(format!("notice: {text}")),
                ThreadEntry::Tool(_)
                | ThreadEntry::Assistant { .. }
                | ThreadEntry::Thought { .. }
                | ThreadEntry::Subagent(_)
                | ThreadEntry::TurnEnd(_) => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            messages,
            [
                "notice: Background job sleep-1 finished after 12s: sleep 12",
                "user: Background job nine is stuck, why?",
            ]
        );
    });
}

#[gpui::test]
async fn a_scheduled_prompt_waits_while_the_session_is_in_the_terminal(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.send("/schedule 10m check the build".into(), cx)
    });
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        assert!(thread.continue_in_terminal(cx).is_some());
        thread.omp.scheduling.scheduled[0].due = chrono::Utc::now() - chrono::Duration::seconds(1);
    });

    cx.executor()
        .advance_clock(std::time::Duration::from_secs(11 * 60));
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .omp
                .scheduling
                .scheduled
                .iter()
                .map(|prompt| prompt.text.as_str())
                .collect::<Vec<_>>(),
            ["check the build"],
            "the prompt cannot be sent from here, so it stays scheduled"
        );
    });
}
