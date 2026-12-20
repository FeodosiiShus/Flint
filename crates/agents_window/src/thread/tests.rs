use super::*;
use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
use gpui::TestAppContext;
use parking_lot::Mutex;
use serde_json::json;

fn config_options(model: &str) -> Value {
    json!([
        {
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": model,
            "options": [
                {"value": "auto", "name": "Auto"},
                {"value": "claude-sonnet-4.5", "name": "Claude Sonnet 4.5"},
            ],
        },
        {
            "id": "autopilot",
            "name": "Autopilot",
            "type": "select",
            "currentValue": "on",
            "options": [{"value": "on", "name": "On"}, {"value": "off", "name": "Off"}],
        },
    ])
}

/// Answers the session setup the way Kiro and omp do, and hands prompts to
/// `on_prompt`.
fn agent(
    on_prompt: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"promptCapabilities": {"image": true}}}),
            ),
            Some("session/new") => {
                agent.respond(
                    id,
                    json!({
                        "sessionId": "session-1",
                        "configOptions": config_options("auto"),
                        "modes": {
                            "currentModeId": "default",
                            "availableModes": [
                                {"id": "default", "name": "Default"},
                                {"id": "plan", "name": "Plan"},
                            ],
                        },
                    }),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "available_commands_update", "availableCommands": [
                        {"name": "compact", "description": "Summarize the conversation"},
                        {"name": "model", "description": "Pick a model", "input": {"hint": "model id"}},
                    ]}),
                );
            }
            Some("session/set_config_option") => {
                let value = message["params"]["value"].as_str().unwrap_or("auto");
                if value == "broken" {
                    agent.fail(id, "unknown model");
                } else {
                    agent.respond(id, json!({"configOptions": config_options(value)}));
                }
            }
            Some("session/set_mode") => agent.respond(id, json!({})),
            Some("session/prompt") => on_prompt(message, agent),
            _ => {}
        }
    }))
}

fn start(
    launcher: &Arc<FakeLauncher>,
    prompt: Option<&str>,
    model: Option<&str>,
    cx: &mut TestAppContext,
) -> Entity<AgentThread> {
    start_harness(Harness::KiroCli, launcher, prompt, model, cx)
}

fn start_harness(
    harness: Harness,
    launcher: &Arc<FakeLauncher>,
    prompt: Option<&str>,
    model: Option<&str>,
    cx: &mut TestAppContext,
) -> Entity<AgentThread> {
    let launcher = launcher.clone();
    cx.new(|cx| {
        AgentThread::start(
            StartOptions {
                harness,
                command: AgentCommand {
                    program: PathBuf::from("kiro-cli"),
                    arguments: vec!["acp".to_string()],
                    environment: Vec::new(),
                },
                directory: PathBuf::from("/code/app"),
                model: model.map(SharedString::from),
                client_version: "0.0.0".into(),
            },
            prompt.map(ToOwned::to_owned),
            launcher,
            None,
            cx,
        )
    })
}

fn summary(thread: &AgentThread) -> Vec<String> {
    thread
        .entries
        .iter()
        .map(|entry| match entry {
            ThreadEntry::User { text } => format!("user: {text}"),
            ThreadEntry::Assistant { text, .. } => format!("agent: {text}"),
            ThreadEntry::Thought { text, duration, .. } => {
                format!("thought: {text} (done: {})", duration.is_some())
            }
            ThreadEntry::Tool(tool) => format!(
                "tool: {} {:?} {:?} diffs={}",
                tool.title,
                tool.kind,
                tool.status,
                tool.diffs.len()
            ),
            ThreadEntry::Notice { text, is_error } => format!("notice: {text} (error: {is_error})"),
            ThreadEntry::TurnEnd(stats) => format!(
                "turn: in={:?} out={:?} cost={:?}",
                stats.input_tokens, stats.output_tokens, stats.cost
            ),
            ThreadEntry::Subagent(id) => format!("subagent: {id}"),
        })
        .collect()
}

fn streaming_turn(message: &Value, agent: &FakeAgentHandle) {
    let text = message["params"]["prompt"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "Reading "}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "the code"}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit-1", "title": "Edit currency.ts",
            "kind": "edit", "status": "in_progress",
            "locations": [{"path": "/code/app/currency.ts"}]}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "edit-1", "status": "completed",
            "content": [{"type": "diff", "path": "/code/app/currency.ts",
                "oldText": "a\nb\n", "newText": "a\nc\nd\n"}]}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "plan", "entries": [
            {"content": "Read", "priority": "high", "status": "completed"},
            {"content": "Edit", "priority": "high", "status": "in_progress"},
        ]}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Done: "}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "usage_update", "used": 40000, "size": 200000}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "session_info_update", "title": "Invoice currency"}),
    );
    agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
}

#[gpui::test]
async fn a_turn_streams_into_the_thread(cx: &mut TestAppContext) {
    let launcher = agent(streaming_turn);
    let thread = start(&launcher, Some("use each customer's currency"), None, cx);
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert_eq!(thread.title, "Invoice currency");
        assert_eq!(
            summary(thread),
            [
                "user: use each customer's currency",
                "thought: Reading the code (done: true)",
                "tool: Edit currency.ts Edit Completed diffs=1",
                "agent: Done: use each customer's currency",
            ]
        );
        assert_eq!(
            thread.plan,
            [
                PlanItem {
                    content: "Read".into(),
                    status: schema::PlanEntryStatus::Completed,
                },
                PlanItem {
                    content: "Edit".into(),
                    status: schema::PlanEntryStatus::InProgress,
                },
            ]
        );
        assert_eq!(thread.context.as_ref().map(ContextUsage::percent), Some(20));
        let changed = thread.changed_files();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].line_counts(), (2, 1));
        // Kiro's terminal commands follow the ones the agent lists.
        assert_eq!(
            thread
                .commands
                .iter()
                .take(2)
                .map(|command| command.name.to_string())
                .collect::<Vec<_>>(),
            ["compact", "model"]
        );
        assert_eq!(thread.commands[1].hint.as_deref(), Some("model id"));
        let model = thread
            .option(OptionCategory::Model)
            .expect("a model option");
        assert_eq!(model.current_name(), "Auto");
        let mode = thread.option(OptionCategory::Mode).expect("a mode option");
        assert_eq!(mode.source, OptionSource::LegacyMode);
        assert_eq!(mode.choices.len(), 2);
    });
    assert_eq!(
        launcher.agent().received_methods(),
        ["initialize", "session/new", "session/prompt"]
    );
    let (command, directory) = launcher.launched.lock()[0].clone();
    assert_eq!(command.program, PathBuf::from("kiro-cli"));
    assert_eq!(directory, PathBuf::from("/code/app"));
}

#[gpui::test]
async fn the_chosen_model_is_set_before_the_first_prompt(cx: &mut TestAppContext) {
    let launcher =
        agent(|message, agent| agent.respond(&message["id"], json!({"stopReason": "end_turn"})));
    let thread = start(&launcher, Some("hi"), Some("claude-sonnet-4.5"), cx);
    cx.run_until_parked();

    assert_eq!(
        launcher.agent().received_methods(),
        [
            "initialize",
            "session/new",
            "session/set_config_option",
            "session/prompt"
        ]
    );
    thread.read_with(cx, |thread, _| {
        let model = thread
            .option(OptionCategory::Model)
            .expect("a model option");
        assert_eq!(model.current, "claude-sonnet-4.5");
        assert_eq!(model.current_name(), "Claude Sonnet 4.5");
    });
}

#[gpui::test]
async fn approvals_pause_the_turn_until_answered(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        agent.ask(
            "permission-1",
            "session/request_permission",
            json!({
                "sessionId": "session-1",
                "toolCall": {"toolCallId": "run-1", "title": "pnpm test", "kind": "execute", "status": "pending"},
                "options": [
                    {"optionId": "allow", "name": "Allow once", "kind": "allow_once"},
                    {"optionId": "deny", "name": "Reject", "kind": "reject_once"},
                ],
            }),
        );
        // The turn ends once the client answers, which the script sees as a
        // message without a method.
        let _ = message;
    });
    let thread = start(&launcher, Some("run the tests"), None, cx);
    cx.run_until_parked();

    let request_id = thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::NeedsApproval);
        assert_eq!(thread.permissions.len(), 1);
        assert_eq!(thread.permissions[0].title, "pnpm test");
        assert_eq!(
            summary(thread),
            [
                "user: run the tests",
                "tool: pnpm test Execute Pending diffs=0"
            ]
        );
        thread.permissions[0].request_id.clone()
    });
    thread.update(cx, |thread, cx| {
        thread.answer_permission(&request_id, Some("allow".into()), cx)
    });
    cx.run_until_parked();

    let answer = launcher
        .agent()
        .received
        .lock()
        .iter()
        .find(|message| message["id"] == "permission-1")
        .cloned()
        .expect("the approval was answered");
    assert_eq!(
        answer["result"]["outcome"],
        json!({"outcome": "selected", "optionId": "allow"})
    );
    thread.read_with(cx, |thread, _| {
        assert!(thread.permissions.is_empty());
        assert!(matches!(thread.status, ThreadStatus::Working { .. }));
    });

    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    assert_eq!(
        launcher
            .agent()
            .received_methods()
            .last()
            .map(String::as_str),
        Some("session/cancel")
    );
}

#[gpui::test]
async fn cancelling_while_starting_closes_the_thread_without_sending(cx: &mut TestAppContext) {
    let pending_session = Arc::new(Mutex::new(None::<Value>));
    let launcher = Arc::new(FakeLauncher::new({
        let pending_session = pending_session.clone();
        move |message, agent| match method(message) {
            Some("initialize") => agent.respond(&message["id"], json!({"protocolVersion": 1})),
            Some("session/new") => *pending_session.lock() = Some(message["id"].clone()),
            _ => {}
        }
    }));
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("hello"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Starting);
        assert!(thread.session_id().is_none());
    });

    thread.update(cx, |thread, cx| thread.cancel(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Closed(_)));
        assert!(thread.session_id().is_none());
        assert!(thread.queued_prompt.is_none());
    });

    if let Some(session_new) = pending_session.lock().take() {
        launcher
            .agent()
            .respond(&session_new, json!({"sessionId": "session-1"}));
        cx.run_until_parked();
    }
    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Closed(_)));
        assert!(thread.session_id().is_none());
    });
    assert!(
        requests(&launcher, "session/prompt").is_empty(),
        "the queued prompt is not sent"
    );
}

#[gpui::test]
async fn messages_sent_during_a_turn_wait_for_it(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None::<Value>));
    let launcher = agent({
        let pending_turn = pending_turn.clone();
        move |message, _| {
            *pending_turn.lock() = Some(message["id"].clone());
        }
    });
    // Kiro hands such messages to the running turn instead.
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    thread.update(cx, |thread, cx| thread.send("third".into(), cx));
    cx.run_until_parked();
    assert_eq!(
        launcher
            .agent()
            .received_methods()
            .iter()
            .filter(|method| *method == "session/prompt")
            .count(),
        1
    );

    let first_turn = pending_turn.lock().take().expect("the first turn runs");
    launcher
        .agent()
        .respond(&first_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();

    let prompts = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/prompt"))
        .map(|message| message["params"]["prompt"][0]["text"].clone())
        .collect::<Vec<_>>();
    assert_eq!(prompts, [json!("first"), json!("second\n\nthird")]);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            summary(thread),
            ["user: first", "user: second", "user: third"]
        );
    });
}

#[gpui::test]
async fn options_change_through_the_agent_and_roll_back_on_failure(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start(&launcher, None, None, cx);
    cx.run_until_parked();

    thread.update(cx, |thread, cx| {
        thread.set_option("model", "claude-sonnet-4.5".into(), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|option| option.current.clone()),
            Some("claude-sonnet-4.5".into())
        );
    });

    thread.update(cx, |thread, cx| {
        thread.set_option("model", "broken".into(), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|option| option.current.clone()),
            Some("claude-sonnet-4.5".into())
        );
        assert!(matches!(
            thread.entries.last(),
            Some(ThreadEntry::Notice { is_error: true, .. })
        ));
    });

    thread.update(cx, |thread, cx| {
        thread.set_option("mode", "plan".into(), cx)
    });
    cx.run_until_parked();
    assert_eq!(
        launcher
            .agent()
            .received_methods()
            .last()
            .map(String::as_str),
        Some("session/set_mode")
    );
}

#[gpui::test]
async fn an_agent_that_exits_closes_the_thread(cx: &mut TestAppContext) {
    let launcher = agent(|_, agent| agent.exit());
    let thread = start(&launcher, Some("hello"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Closed(_)));
        assert!(!thread.status.is_running());
    });
}

#[gpui::test]
async fn an_agent_that_fails_to_start_reports_why(cx: &mut TestAppContext) {
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        if method(message) == Some("initialize") {
            agent.fail(&message["id"], "Not logged in. Run kiro-cli login.");
        }
    }));
    let thread = start(&launcher, Some("hello"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| match &thread.status {
        ThreadStatus::Failed(reason) => assert!(reason.contains("kiro-cli login"), "{reason}"),
        other => panic!("expected a failure, got {other:?}"),
    });
}

/// Answers the way omp does: a `provider/id` model option, usage updates
/// with the session's cost, turn usage in the prompt response, and its
/// `_omp/usage` extension with subscription reports.
fn omp_agent(
    on_prompt: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(
                id,
                json!({
                    "sessionId": "session-1",
                    "configOptions": [{
                        "id": "model",
                        "name": "Model",
                        "category": "model",
                        "type": "select",
                        "currentValue": "openai-codex/gpt-6.3-astra",
                        "options": [
                            {"value": "openai-codex/gpt-6.3-astra", "name": "GPT-6.3 Astra"},
                            {"value": "anthropic/claude-opus-4-5", "name": "Claude Opus 4.5"},
                        ],
                    }],
                }),
            ),
            Some("_omp/usage") => agent.respond(
                id,
                json!({"reports": [{
                    "provider": "openai-codex",
                    "limits": [{
                        "id": "codex:5h",
                        "scope": {"provider": "openai-codex", "windowId": "5h"},
                        "amount": {"usedFraction": 0.09, "unit": "percent"},
                    }],
                }]}),
            ),
            Some("session/prompt") => on_prompt(message, agent),
            _ => {}
        }
    }))
}

#[gpui::test]
async fn omp_reports_cost_turn_usage_and_subscription(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "usage_update", "used": 21000, "size": 272000,
                "cost": {"amount": 0.21, "currency": "USD"}}),
        );
        agent.respond(
            &message["id"],
            json!({"stopReason": "end_turn", "usage": {
                "inputTokens": 18000, "outputTokens": 70, "cachedReadTokens": 18000,
                "totalTokens": 18070,
            }}),
        );
    });
    let thread = start_harness(Harness::Omp, &launcher, Some("explore"), None, cx);
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.model_route(),
            Some(("openai-codex", "gpt-6.3-astra"))
        );
        assert_eq!(
            thread.cost,
            Some(SessionCost {
                amount: 0.21,
                currency: "USD".into(),
            })
        );
        assert_eq!(
            thread.context,
            Some(ContextUsage {
                used: 21000,
                size: 272000,
            })
        );
        let turn = thread.last_turn.clone().expect("the turn's numbers");
        assert_eq!(turn.input_tokens, Some(18000));
        assert_eq!(turn.output_tokens, Some(70));
        assert_eq!(turn.cached_read_tokens, Some(18000));
        assert_eq!(turn.cost, Some(0.21));
        assert!(matches!(
            thread.entries.last(),
            Some(ThreadEntry::TurnEnd(_))
        ));
        let quota = crate::usage::omp_quota(
            thread.quota_reports.as_ref().expect("omp's reports"),
            "openai-codex",
            "gpt-6.3-astra",
            chrono::Utc::now(),
        )
        .expect("a quota for the model's provider");
        assert_eq!(quota.windows.len(), 1);
    });
    let methods = launcher.agent().received_methods();
    assert!(
        methods.iter().any(|method| method == "_omp/usage"),
        "{methods:?}"
    );
}

#[gpui::test]
async fn only_omp_is_asked_for_its_usage_extension(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}))
    });
    let thread = start(&launcher, Some("hello"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.quota_reports.is_none());
        assert!(thread.last_turn.is_none(), "no usage, no turn line");
    });
    assert!(
        !launcher
            .agent()
            .received_methods()
            .iter()
            .any(|method| method == "_omp/usage")
    );
}

#[gpui::test]
async fn omp_task_tools_show_their_subagents(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call", "toolCallId": "task-1", "title": "Explore",
                "kind": "other", "status": "in_progress"}),
        );
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "task-1",
                "rawOutput": {"content": [], "details": {"results": [], "totalDurationMs": 0,
                    "progress": [
                        {"index": 0, "id": "0-Scout", "agent": "scout", "status": "running",
                            "task": "Map the repo", "description": "Map the repository layout",
                            "currentTool": "read", "currentToolIntent": "Reading package.json",
                            "recentTools": [{"tool": "glob", "args": "**/*.json", "intent": "Finding manifests", "endMs": 1}],
                            "recentOutput": [], "toolCount": 3, "requests": 2, "tokens": 18000,
                            "contextTokens": 9000, "contextWindow": 200000, "cost": 0.03,
                            "durationMs": 4000, "resolvedModel": "anthropic/claude-haiku-4-5"},
                        {"index": 1, "id": "1-Review", "agent": "reviewer", "status": "pending",
                            "task": "Review the diff", "recentTools": [], "recentOutput": [],
                            "toolCount": 0, "requests": 0, "tokens": 0, "cost": 0, "durationMs": 0},
                    ]}}}),
        );
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start_harness(Harness::Omp, &launcher, Some("explore"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let subagents = thread.tool("task-1").expect("the task tool").subagents();
        assert_eq!(subagents.len(), 2);
        assert_eq!(subagents[0].agent, "scout");
        assert_eq!(subagents[0].task, "Map the repository layout");
        assert_eq!(subagents[0].status, SubagentStatus::Running);
        assert_eq!(
            subagents[0].activity.as_deref(),
            Some("Reading package.json")
        );
        assert_eq!(subagents[0].recent_tools, ["Finding manifests"]);
        assert_eq!(subagents[0].tool_count, 3);
        assert_eq!(subagents[0].tokens, 18000);
        assert_eq!(
            subagents[0].context.as_ref().map(ContextUsage::percent),
            Some(4)
        );
        assert_eq!(subagents[1].status, SubagentStatus::Pending);
    });
}

#[test]
fn finished_subagents_take_their_results() {
    let tool = ToolEntry {
        id: "task-1".into(),
        title: "Explore".into(),
        kind: ToolKind::Other,
        status: ToolCallStatus::Completed,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_input: None,
        tool_name: None,
        raw_output: Some(json!({"details": {
            "progress": [{"index": 0, "id": "0-Scout", "agent": "scout", "status": "running",
                "task": "Map", "toolCount": 3, "tokens": 100}],
            "results": [
                {"index": 0, "id": "0-Scout", "agent": "scout", "task": "Map", "exitCode": 0,
                    "output": "## Layout\n- apps/", "tokens": 2000, "durationMs": 9000},
                {"index": 1, "id": "1-Fix", "agent": "fixer", "task": "Fix", "exitCode": 1,
                    "output": "", "error": "tests failed", "tokens": 10, "durationMs": 100},
                {"index": 2, "id": "2-Stop", "agent": "fixer", "task": "Stop", "exitCode": 0,
                    "output": "", "aborted": true, "tokens": 0, "durationMs": 10},
            ],
        }})),
    };
    let subagents = tool.subagents();
    assert_eq!(
        subagents
            .iter()
            .map(|subagent| (subagent.agent.to_string(), subagent.status))
            .collect::<Vec<_>>(),
        [
            ("scout".to_string(), SubagentStatus::Completed),
            ("fixer".to_string(), SubagentStatus::Failed),
            ("fixer".to_string(), SubagentStatus::Aborted),
        ]
    );
    assert_eq!(subagents[0].output.as_deref(), Some("## Layout\n- apps/"));
    assert_eq!(subagents[0].tokens, 2000);
    assert_eq!(subagents[0].tool_count, 3);
    assert_eq!(subagents[1].output.as_deref(), Some("tests failed"));
    assert!(
        ToolEntry {
            raw_output: Some(json!({"content": "plain"})),
            ..tool
        }
        .subagents()
        .is_empty()
    );
}

#[gpui::test]
async fn sessions_are_named_by_the_agent_or_the_first_message(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        if message["params"]["prompt"][0]["text"] == "second" {
            agent.update(
                "session-1",
                json!({"sessionUpdate": "session_info_update", "title": "Explore the repo"}),
            );
        }
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start(&launcher, None, None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert_eq!(thread.title, UNTITLED));

    thread.update(cx, |thread, cx| {
        thread.send("\n how do I run it?\nlocally".into(), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert_eq!(thread.title, "how do I run it?"));

    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert_eq!(thread.title, "Explore the repo"));
}

#[gpui::test]
async fn an_empty_todo_list_clears_the_plan(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "plan", "entries": [
                {"content": "Read", "priority": "high", "status": "completed"},
            ]}),
        );
        agent.update("session-1", json!({"sessionUpdate": "plan", "entries": []}));
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start(&launcher, Some("go"), None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| assert!(thread.plan.is_empty()));
}

/// An agent whose `initialize` and `session/new` answers are given, and that
/// hands every other request to `on_request`.
fn scripted_agent(
    initialize: Value,
    session: Value,
    on_request: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, initialize.clone()),
            Some("session/new") => agent.respond(id, session.clone()),
            _ => on_request(message, agent),
        }
    }))
}

fn requests(launcher: &Arc<FakeLauncher>, name: &str) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some(name))
        .cloned()
        .collect()
}

fn command_names(thread: &AgentThread) -> Vec<String> {
    thread
        .commands
        .iter()
        .map(|command| command.name.to_string())
        .collect()
}

#[gpui::test]
async fn flint_offers_to_show_notices(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    start(&launcher, None, None, cx);
    cx.run_until_parked();
    let initialize = requests(&launcher, "initialize");
    let capabilities = &initialize[0]["params"]["clientCapabilities"];
    assert_eq!(capabilities["session"]["notices"], json!({}));
    assert_eq!(capabilities["fs"]["readTextFile"], json!(false));
    assert!(
        capabilities
            .get("terminal")
            .is_none_or(|terminal| terminal == false)
    );
}

#[gpui::test]
async fn omp_models_are_grouped_by_provider(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_harness(Harness::Omp, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let model = thread
            .option(OptionCategory::Model)
            .expect("a model option");
        assert_eq!(model.source, OptionSource::ConfigOption);
        assert_eq!(
            model
                .choices
                .iter()
                .map(|choice| choice.group.as_deref())
                .collect::<Vec<_>>(),
            [Some("openai-codex"), Some("anthropic")]
        );
    });
}

#[test]
fn only_routed_models_take_their_provider_as_group() {
    let choice = |value: &str, group: Option<&str>| OptionChoice {
        value: value.to_string().into(),
        name: value.to_string().into(),
        description: None,
        group: group.map(|group| group.to_string().into()),
    };
    let mixed = with_provider_groups(vec![
        choice("default", None),
        choice("vendor/advanced", None),
    ]);
    assert!(mixed.iter().all(|choice| choice.group.is_none()));
    let grouped_by_agent =
        with_provider_groups(vec![choice("a/b", Some("Fast")), choice("c/d", None)]);
    assert_eq!(grouped_by_agent[0].group.as_deref(), Some("Fast"));
    assert_eq!(grouped_by_agent[1].group, None);
    let broken = with_provider_groups(vec![choice("/id", None), choice("provider/", None)]);
    assert!(broken.iter().all(|choice| choice.group.is_none()));
}

#[gpui::test]
async fn grouped_choices_keep_the_agents_groups(cx: &mut TestAppContext) {
    let launcher = scripted_agent(
        json!({"protocolVersion": 1}),
        json!({
            "sessionId": "session-1",
            "configOptions": [{
                "id": "mode",
                "name": "Approval",
                "category": "mode",
                "type": "select",
                "currentValue": "auto",
                "options": [
                    {"group": "sandbox", "name": "Sandbox Modes", "options": [
                        {"value": "read-only", "name": "Read Only"},
                        {"value": "auto", "name": "Auto"},
                    ]},
                    {"group": "profiles", "name": "Permission Profiles", "options": [
                        {"value": "full", "name": "Full Access"},
                    ]},
                ],
            }],
        }),
        |_, _| {},
    );
    let thread = start_harness(Harness::Codex, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let mode = thread.option(OptionCategory::Mode).expect("a mode option");
        assert_eq!(mode.current_name(), "Auto");
        assert_eq!(
            mode.choices
                .iter()
                .map(|choice| (
                    choice.name.to_string(),
                    choice.group.as_deref().map(String::from)
                ))
                .collect::<Vec<_>>(),
            [
                ("Read Only".to_string(), Some("Sandbox Modes".to_string())),
                ("Auto".to_string(), Some("Sandbox Modes".to_string())),
                (
                    "Full Access".to_string(),
                    Some("Permission Profiles".to_string())
                ),
            ]
        );
    });
}

/// Answers the way Kiro does: models in the legacy `models` list, agents as
/// modes, and commands through its `_kiro.dev` extension.
fn kiro_agent(
    on_request: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    scripted_agent(
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true,
            "promptCapabilities": {"image": true, "audio": false, "embeddedContext": false}}}),
        json!({
            "sessionId": "session-1",
            "modes": {"currentModeId": "kiro_default", "availableModes": [
                {"id": "kiro_default", "name": "kiro_default"},
                {"id": "reviewer", "name": "reviewer", "description": "Reviews diffs"},
            ]},
            "models": {"currentModelId": "auto", "availableModels": [
                {"modelId": "auto", "name": "Auto", "description": "Picks for you"},
                {"modelId": "claude-sonnet-5", "name": "Claude Sonnet 5"},
                {"modelId": "claude-opus-5", "name": ""},
                {"name": "No id"},
            ]},
        }),
        on_request,
    )
}

#[gpui::test]
async fn kiro_models_come_from_its_legacy_list(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("session/set_model") => {
                if message["params"]["modelId"] == "claude-opus-5" {
                    agent.fail(id, "This model is not available on your plan");
                } else {
                    agent.respond(id, json!({}));
                }
            }
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    });
    let thread = start(&launcher, Some("hi"), Some("Claude Sonnet 5"), cx);
    cx.run_until_parked();

    assert_eq!(
        launcher.agent().received_methods(),
        [
            "initialize",
            "session/new",
            "session/set_model",
            "session/prompt"
        ]
    );
    assert_eq!(
        requests(&launcher, "session/set_model")[0]["params"],
        json!({"sessionId": "session-1", "modelId": "claude-sonnet-5"})
    );
    thread.read_with(cx, |thread, _| {
        let model = thread.option(OptionCategory::Model).expect("Kiro's models");
        assert_eq!(model.source, OptionSource::LegacyModel);
        assert_eq!(model.current_name(), "Claude Sonnet 5");
        assert_eq!(
            model
                .choices
                .iter()
                .map(|choice| choice.name.to_string())
                .collect::<Vec<_>>(),
            ["Auto", "Claude Sonnet 5", "claude-opus-5"],
            "a model without a name shows its id, and one without an id is left out"
        );
        assert_eq!(
            model.choices[0].description.as_deref(),
            Some("Picks for you")
        );
        let mode = thread.option(OptionCategory::Mode).expect("Kiro's agents");
        assert_eq!(mode.source, OptionSource::LegacyMode);
    });

    thread.update(cx, |thread, cx| {
        thread.set_option("model", "claude-opus-5".into(), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let model = thread.option(OptionCategory::Model).expect("Kiro's models");
        assert_eq!(
            model.current, "claude-sonnet-5",
            "the failed change is undone"
        );
        assert!(matches!(
            thread.entries.last(),
            Some(ThreadEntry::Notice { text, is_error: true }) if text.contains("not available")
        ));
    });
}

#[test]
fn a_session_without_usable_legacy_models_has_none() {
    assert!(legacy_models(&json!({"sessionId": "s"})).is_none());
    assert!(
        legacy_models(&json!({"models": {"currentModelId": "a", "availableModels": []}})).is_none()
    );
    assert!(legacy_models(&json!({"models": {"availableModels": [{"modelId": "a"}]}})).is_none());
    assert!(
        legacy_models(&json!({"models": {"currentModelId": "a", "availableModels": "a"}}))
            .is_none()
    );
}

/// Config options where each model brings its own thinking levels, as
/// Claude Code's and Codex's do.
fn options_with_thinking(model: &str) -> Value {
    let levels = if model == "opus" {
        json!([{"value": "low", "name": "Low"}, {"value": "max", "name": "Max"}])
    } else {
        json!([{"value": "low", "name": "Low"}, {"value": "high", "name": "High"}])
    };
    json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": model, "options": [
                {"value": "sonnet", "name": "Sonnet"}, {"value": "opus", "name": "Opus"}]},
        {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
            "currentValue": "low", "options": levels},
    ])
}

#[gpui::test]
async fn the_start_model_brings_its_own_thinking_levels(cx: &mut TestAppContext) {
    let launcher = scripted_agent(
        json!({"protocolVersion": 1}),
        json!({"sessionId": "session-1", "configOptions": options_with_thinking("sonnet")}),
        |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("session/set_config_option") => agent.respond(
                    id,
                    json!({"configOptions": options_with_thinking(
                        message["params"]["value"].as_str().unwrap_or_default()
                    )}),
                ),
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        },
    );
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("hi"), Some("opus"), cx);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let thinking = thread.option(OptionCategory::Thinking).expect("effort");
        assert_eq!(
            thinking
                .choices
                .iter()
                .map(|choice| choice.value.to_string())
                .collect::<Vec<_>>(),
            ["low", "max"]
        );
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.clone()),
            Some("opus".into())
        );
    });
}

#[gpui::test]
async fn a_start_model_the_agent_turns_down_is_undone(cx: &mut TestAppContext) {
    let launcher =
        agent(|message, agent| agent.respond(&message["id"], json!({"stopReason": "end_turn"})));
    let thread = start(&launcher, Some("hi"), Some("broken"), cx);
    cx.run_until_parked();
    assert!(
        requests(&launcher, "session/set_config_option").is_empty(),
        "a model the agent does not list is not asked for"
    );

    let launcher = scripted_agent(
        json!({"protocolVersion": 1}),
        json!({"sessionId": "session-1", "configOptions": options_with_thinking("sonnet")}),
        |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("session/set_config_option") => agent.fail(id, "opus is overloaded"),
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        },
    );
    let rejected = start(&launcher, Some("hi"), Some("opus"), cx);
    cx.run_until_parked();
    rejected.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.clone()),
            Some("sonnet".into())
        );
        assert!(
            summary(thread)
                .iter()
                .any(|line| line.contains("choosing the model")
                    && line.contains("opus is overloaded")
                    && line.ends_with("(error: true)"))
        );
    });
    assert_eq!(
        requests(&launcher, "session/prompt").len(),
        1,
        "the prompt still runs"
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .option(OptionCategory::Model)
                .map(|model| model.current.clone()),
            Some("auto".into())
        );
    });
}

/// An agent that advertises steering and keeps its first turn open until
/// the test ends it.
fn steering_agent(
    outcome: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
    pending_turn: Arc<Mutex<Option<Value>>>,
) -> Arc<FakeLauncher> {
    scripted_agent(
        json!({"protocolVersion": 1, "_meta": {"steering": {"supported": true}}}),
        json!({"sessionId": "session-1"}),
        move |message, agent| match method(message) {
            Some("session/prompt") => {
                let mut pending_turn = pending_turn.lock();
                if pending_turn.is_none() {
                    *pending_turn = Some(message["id"].clone());
                } else {
                    agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
                }
            }
            Some("_session/steering") => outcome(message, agent),
            _ => {}
        },
    )
}

#[gpui::test]
async fn messages_during_a_turn_join_it_when_the_agent_steers(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        |message, agent| agent.respond(&message["id"], json!({"outcome": "injected"})),
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::ClaudeCode, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.send("also check the tests".into(), cx)
    });
    cx.run_until_parked();

    let steers = requests(&launcher, "_session/steering");
    assert_eq!(steers.len(), 1);
    assert_eq!(
        steers[0]["params"],
        json!({
            "sessionId": "session-1",
            "prompt": [{"type": "text", "text": "also check the tests"}],
            "_meta": {"steering": {"idleBehavior": "promptRequired"}},
        })
    );
    let first_turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher
        .agent()
        .respond(&first_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "session/prompt").len(),
        1,
        "the steered message needs no turn of its own"
    );
    thread.read_with(cx, |thread, _| {
        assert!(thread.supports_steering);
        assert_eq!(
            summary(thread),
            ["user: first", "user: also check the tests"]
        );
    });
}

#[gpui::test]
async fn a_steer_the_agent_turns_down_gets_its_own_turn(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        |message, agent| {
            agent.respond(
                &message["id"],
                json!({"outcome": "promptRequired", "reason": "noRunningTurn"}),
            )
        },
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::Codex, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);

    let first_turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher
        .agent()
        .respond(&first_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    let prompts = requests(&launcher, "session/prompt");
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[1]["params"]["prompt"][0]["text"], "second");
    thread.read_with(cx, |thread, _| assert!(thread.supports_steering));
}

#[gpui::test]
async fn a_failing_steer_falls_back_to_waiting(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None));
    let launcher = steering_agent(
        |message, agent| agent.fail(&message["id"], "Method not found"),
        pending_turn.clone(),
    );
    let thread = start_harness(Harness::Omp, &launcher, Some("first"), None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("second".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.supports_steering, "it is not tried again");
    });
    thread.update(cx, |thread, cx| thread.send("third".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "_session/steering").len(), 1);

    let first_turn = pending_turn.lock().clone().expect("the first turn runs");
    launcher
        .agent()
        .respond(&first_turn, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    let prompts = requests(&launcher, "session/prompt");
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[1]["params"]["prompt"][0]["text"], "second\n\nthird");
}

#[gpui::test]
async fn steering_needs_a_clear_yes_from_the_agent(cx: &mut TestAppContext) {
    for meta in [
        json!({"steering": {"supported": "true"}}),
        json!({"steering": true}),
        json!({"steering": null}),
        json!({"other": {"supported": true}}),
    ] {
        let launcher = scripted_agent(
            json!({"protocolVersion": 1, "_meta": meta}),
            json!({"sessionId": "session-1"}),
            |_, _| {},
        );
        let thread = start(&launcher, Some("first"), None, cx);
        cx.run_until_parked();
        thread.update(cx, |thread, cx| thread.send("second".into(), cx));
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| assert!(!thread.supports_steering, "{meta}"));
        assert!(
            requests(&launcher, "_session/steering").is_empty(),
            "{meta}: the message waits for the turn"
        );
        assert_eq!(requests(&launcher, "session/prompt").len(), 1, "{meta}");
    }
}

fn diff_update(
    tool: &str,
    status: &str,
    path: &str,
    old_text: Option<&str>,
    new_text: &str,
) -> Value {
    json!({"sessionUpdate": "tool_call_update", "toolCallId": tool, "status": status,
        "content": [{"type": "diff", "path": path, "oldText": old_text, "newText": new_text}]})
}

fn tool_diff(thread: &AgentThread, tool: &str) -> ComputedDiff {
    thread
        .tool(tool)
        .and_then(|tool| tool.diffs.first().cloned())
        .expect("the tool's diff")
}

#[gpui::test]
async fn diffs_are_worked_out_once_when_the_agent_sends_them(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start(&launcher, None, None, cx);
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        diff_update(
            "edit-1",
            "in_progress",
            "/code/app/a.ts",
            Some("a\nb\n"),
            "a\nc\n",
        ),
    );
    cx.run_until_parked();
    let first = thread.read_with(cx, |thread, _| {
        let diff = tool_diff(thread, "edit-1");
        assert_eq!((diff.added, diff.removed), (1, 1));
        assert_eq!(diff.lines.len(), 4, "a hunk header and three lines");
        assert_eq!(thread.changed_file_count(), 1);
        assert!(
            Arc::ptr_eq(&thread.changed_diffs()[0].lines, &diff.lines),
            "a file one tool changed shares that tool's lines"
        );
        diff
    });

    // Agents send the whole content again with each update, and stream text
    // in between; none of it diffs the file again.
    agent.update(
        "session-1",
        diff_update(
            "edit-1",
            "completed",
            "/code/app/a.ts",
            Some("a\nb\n"),
            "a\nc\n",
        ),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Done"}}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let diff = tool_diff(thread, "edit-1");
        assert_eq!(
            thread.tool("edit-1").map(|tool| tool.status),
            Some(ToolCallStatus::Completed)
        );
        assert!(Arc::ptr_eq(&diff.lines, &first.lines));
        assert!(Arc::ptr_eq(&thread.changed_diffs()[0].lines, &first.lines));
    });

    // A second edit of the file is diffed from the first text to the latest.
    agent.update(
        "session-1",
        diff_update(
            "edit-2",
            "completed",
            "/code/app/a.ts",
            Some("a\nc\n"),
            "a\nc\nd\ne\n",
        ),
    );
    cx.run_until_parked();
    let merged = thread.read_with(cx, |thread, _| {
        assert_eq!(thread.changed_file_count(), 1);
        let merged = thread.changed_diffs()[0].clone();
        assert_eq!(merged.file.old_text.as_deref(), Some("a\nb\n"));
        assert_eq!(merged.file.new_text, "a\nc\nd\ne\n");
        assert_eq!((merged.added, merged.removed), (3, 1));
        assert_eq!(thread.changed_files()[0], *merged.file);
        merged
    });
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "edit-2", "title": "Edited a.ts"}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(
            Arc::ptr_eq(&thread.changed_diffs()[0].lines, &merged.lines),
            "an update that leaves the texts alone keeps the merged diff"
        );
    });

    // New text means a new diff, and a failed edit no longer counts.
    agent.update(
        "session-1",
        diff_update(
            "edit-2",
            "failed",
            "/code/app/a.ts",
            Some("a\nc\n"),
            "a\nx\n",
        ),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            (
                tool_diff(thread, "edit-2").added,
                tool_diff(thread, "edit-2").removed
            ),
            (1, 1)
        );
        assert!(Arc::ptr_eq(&thread.changed_diffs()[0].lines, &first.lines));
    });
}

#[gpui::test]
async fn omp_progress_shows_in_the_transcript(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, None, None, cx);
    cx.run_until_parked();
    let agent = launcher.agent();
    let notify = |method: &str, params: Value| {
        agent.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    };
    notify(
        "_omp/compaction/start",
        json!({"sessionId": "session-1", "reason": "threshold"}),
    );
    notify(
        "_omp/compaction/end",
        json!({"sessionId": "session-1", "aborted": false, "skipped": false}),
    );
    notify(
        "_omp/compaction/end",
        json!({"sessionId": "session-1", "skipped": true}),
    );
    notify(
        "_omp/compaction/end",
        json!({"sessionId": "session-1", "errorMessage": "model refused"}),
    );
    notify(
        "_omp/retry/start",
        json!({"sessionId": "session-1", "attempt": 2, "maxAttempts": 5, "delayMs": 1500,
            "errorMessage": "overloaded"}),
    );
    notify(
        "_omp/retry/end",
        json!({"sessionId": "session-1", "success": true}),
    );
    notify(
        "_omp/retry/end",
        json!({"sessionId": "session-1", "success": false, "finalError": "still overloaded"}),
    );
    // Malformed, unknown, or about another session: nothing happens.
    notify(
        "_omp/compaction/start",
        json!({"sessionId": "another-session"}),
    );
    notify("_vendor/unknown", json!({"sessionId": "session-1"}));
    notify("_omp/retry/start", Value::Null);
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(
            summary(thread),
            [
                "notice: Compacting the conversation… (error: false)",
                "notice: Compacted the conversation. (error: false)",
                "notice: Compacting failed: model refused (error: true)",
                "notice: Retrying (2/5) in 2s after: overloaded (error: false)",
                "notice: Retrying failed: still overloaded (error: true)",
            ]
        );
        assert_eq!(thread.context_percent, None);
    });
}

#[gpui::test]
async fn commands_without_names_are_left_out(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::Codex, &launcher, None, None, cx);
    cx.run_until_parked();
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "available_commands_update", "availableCommands": [
            {"name": "review", "description": "Review changes", "input": {"hint": "  "}},
            {"name": "$frontend-design", "description": "Skill", "input": null},
            {"name": " / ", "description": "Nothing"},
        ]}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            command_names(thread),
            ["review", "$frontend-design", "new", "diff"]
        );
        assert_eq!(thread.commands[0].hint, None, "a blank hint is no hint");
        assert_eq!(thread.commands[0].invocation(), "/review");
        assert_eq!(thread.commands[1].invocation(), "$frontend-design");
    });
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "available_commands_update", "availableCommands": []}),
    );
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(command_names(thread), ["new", "diff"], "Flint's own stay")
    });
}

#[gpui::test]
async fn mentioned_files_reach_each_agent_its_own_way(cx: &mut TestAppContext) {
    let app_state = cx.update(|cx| {
        let app_state = workspace::AppState::test(cx);
        workspace::AppState::set_global(app_state.clone(), cx);
        app_state
    });
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"src": {"main.rs": "fn main() {}"}}))
        .await;
    let prompt_of = |harness: Harness, embedded_context: bool, cx: &mut TestAppContext| {
        let launcher = scripted_agent(
            json!({"protocolVersion": 1, "agentCapabilities": {
                "promptCapabilities": {"embeddedContext": embedded_context}}}),
            json!({"sessionId": "session-1"}),
            |message, agent| {
                if method(message) == Some("session/prompt") {
                    agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
                }
            },
        );
        let thread = start_harness(
            harness,
            &launcher,
            Some("explain @src/main.rs and @nope.rs"),
            None,
            cx,
        );
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            assert_eq!(thread.status, ThreadStatus::Idle)
        });
        requests(&launcher, "session/prompt")[0]["params"]["prompt"].clone()
    };

    let text = json!({"type": "text", "text": "explain @src/main.rs and @nope.rs"});
    assert_eq!(prompt_of(Harness::Omp, true, cx), json!([text]));
    assert_eq!(
        prompt_of(Harness::ClaudeCode, true, cx),
        json!([text, {"type": "resource", "resource": {
            "uri": "file:///code/app/src/main.rs", "text": "fn main() {}"}}])
    );
    assert_eq!(
        prompt_of(Harness::KiroCli, false, cx),
        json!([text, {"type": "resource_link", "name": "main.rs",
            "uri": "file:///code/app/src/main.rs", "title": "src/main.rs", "size": 12}])
    );
}

#[test]
fn subagents_say_which_model_they_ran_on() {
    let tool = ToolEntry {
        id: "task-1".into(),
        title: "Explore".into(),
        kind: ToolKind::Other,
        status: ToolCallStatus::InProgress,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_input: None,
        tool_name: None,
        raw_output: Some(json!({"details": {
            "progress": [
                {"index": 0, "id": "0-Scout", "agent": "scout", "status": "running",
                    "resolvedModel": "anthropic/claude-haiku-4-5:low",
                    "resolvedModelIdentity": "anthropic/claude-haiku-4-5",
                    "resolvedThinkingLevel": "low", "modelRole": "smol"},
                {"index": 1, "id": "1-Fix", "agent": "fixer", "status": "running",
                    "resolvedModel": "openai/gpt-6", "resolvedModelIsFallback": true},
                {"index": 2, "id": "2-Plain", "agent": "plain", "status": "pending"},
            ],
            "results": [
                {"index": 1, "id": "1-Fix", "agent": "fixer", "exitCode": 0, "output": "done",
                    "resolvedModelIdentity": "openai/gpt-6.1", "resolvedThinkingLevel": "high",
                    "resolvedModelIsFallback": false},
            ],
        }})),
    };
    let subagents = tool.subagents();
    assert_eq!(
        subagents[0].model.as_deref(),
        Some("anthropic/claude-haiku-4-5")
    );
    assert_eq!(subagents[0].thinking.as_deref(), Some("low"));
    assert_eq!(subagents[0].role.as_deref(), Some("smol"));
    assert!(!subagents[0].model_is_fallback);
    assert_eq!(subagents[1].model.as_deref(), Some("openai/gpt-6.1"));
    assert_eq!(subagents[1].thinking.as_deref(), Some("high"));
    assert!(
        !subagents[1].model_is_fallback,
        "the result has the last word"
    );
    assert_eq!(subagents[2].model, None);
    assert_eq!(subagents[2].role, None);
}

fn set_config_values(launcher: &Arc<FakeLauncher>) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/set_config_option"))
        .map(|message| message["params"]["value"].clone())
        .collect()
}

#[gpui::test]
async fn a_start_model_is_matched_by_id_or_name_and_otherwise_left_alone(cx: &mut TestAppContext) {
    let answer = |message: &Value, agent: &FakeAgentHandle| {
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}))
    };
    let current_model = |thread: &Entity<AgentThread>, cx: &mut TestAppContext| {
        thread.read_with(cx, |thread, _| {
            thread
                .option(OptionCategory::Model)
                .map(|option| option.current.to_string())
        })
    };

    let launcher = agent(answer);
    let thread = start_harness(
        Harness::Codex,
        &launcher,
        Some("hi"),
        Some("Claude Sonnet 4.5"),
        cx,
    );
    cx.run_until_parked();
    assert_eq!(set_config_values(&launcher), [json!("claude-sonnet-4.5")]);
    assert_eq!(
        current_model(&thread, cx).as_deref(),
        Some("claude-sonnet-4.5")
    );

    let launcher = agent(answer);
    let thread = start_harness(
        Harness::Codex,
        &launcher,
        Some("hi"),
        Some("retired-model"),
        cx,
    );
    cx.run_until_parked();
    assert!(
        set_config_values(&launcher).is_empty(),
        "a model the agent no longer offers is not asked for"
    );
    assert_eq!(current_model(&thread, cx).as_deref(), Some("auto"));
    assert_eq!(
        launcher
            .agent()
            .received_methods()
            .last()
            .map(String::as_str),
        Some("session/prompt"),
        "the prompt still goes out"
    );

    let launcher = agent(answer);
    let thread = start_harness(Harness::Codex, &launcher, Some("hi"), Some("auto"), cx);
    cx.run_until_parked();
    assert!(set_config_values(&launcher).is_empty(), "already the model");
    assert_eq!(current_model(&thread, cx).as_deref(), Some("auto"));
}

#[gpui::test]
async fn options_change_only_on_a_live_session_and_for_new_values(cx: &mut TestAppContext) {
    let launcher = agent(|_, _| {});
    let thread = start_harness(Harness::Codex, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.set_option("model", "auto".into(), cx);
        thread.set_option("no-such-option", "claude-sonnet-4.5".into(), cx);
    });
    cx.run_until_parked();
    assert!(set_config_values(&launcher).is_empty());

    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.fail(id, "the folder is gone"),
            _ => {}
        }
    }));
    let thread = start_harness(
        Harness::Codex,
        &launcher,
        None,
        Some("claude-sonnet-4.5"),
        cx,
    );
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        assert!(matches!(thread.status, ThreadStatus::Failed(_)));
        assert!(thread.option(OptionCategory::Model).is_none());
        thread.set_option("model", "claude-sonnet-4.5".into(), cx);
        thread.send("hello".into(), cx);
    });
    cx.run_until_parked();
    assert_eq!(
        launcher.agent().received_methods(),
        ["initialize", "session/new"],
        "without a session nothing reaches the agent"
    );
}

fn probe_command() -> AgentCommand {
    AgentCommand {
        program: PathBuf::from("kiro-cli"),
        arguments: vec!["acp".to_string()],
        environment: Vec::new(),
    }
}

#[gpui::test]
async fn probing_reads_the_models_without_opening_a_session(cx: &mut TestAppContext) {
    let launcher = agent(|message, agent| {
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let option = probe_model_option(
        Harness::KiroCli,
        probe_command(),
        PathBuf::from("/code/app"),
        "0.0.0".into(),
        launcher.clone(),
        &cx.executor(),
    )
    .await
    .expect("the probe answers")
    .expect("the models are listed");
    assert_eq!(option.source, OptionSource::ConfigOption);
    assert_eq!(option.current, "auto");
    assert_eq!(
        option
            .choices
            .iter()
            .map(|choice| choice.name.to_string())
            .collect::<Vec<_>>(),
        ["Auto", "Claude Sonnet 4.5"]
    );
    assert_eq!(
        launcher.agent().received_methods(),
        ["initialize", "session/new"],
        "probing does not start a turn"
    );
}

#[gpui::test]
async fn probing_reads_kiro_legacy_models(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let option = probe_model_option(
        Harness::KiroCli,
        probe_command(),
        PathBuf::from("/code/app"),
        "0.0.0".into(),
        launcher.clone(),
        &cx.executor(),
    )
    .await
    .expect("the probe answers")
    .expect("the models are listed");
    assert_eq!(option.source, OptionSource::LegacyModel);
    assert_eq!(option.current, "auto");
    assert_eq!(
        option
            .choices
            .iter()
            .map(|choice| choice.name.to_string())
            .collect::<Vec<_>>(),
        ["Auto", "Claude Sonnet 5", "claude-opus-5"]
    );
}

#[gpui::test]
async fn probing_decorates_kiro_models_with_their_rates(cx: &mut TestAppContext) {
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(
                id,
                json!({
                    "sessionId": "session-1",
                    "configOptions": [{
                        "id": "model",
                        "name": "Model",
                        "category": "model",
                        "type": "select",
                        "currentValue": "auto",
                        "options": [
                            {
                                "value": "auto",
                                "name": "Auto",
                                "description": "Picks one",
                                "_meta": {"kiro": {"rateMultiplier": 2, "rateUnit": "credits"}},
                            },
                            {
                                "value": "sonnet",
                                "name": "Sonnet",
                                "_meta": {"kiro": {"rateMultiplier": 0.5}},
                            },
                        ],
                    }],
                }),
            ),
            _ => {}
        }
    }));
    let option = probe_model_option(
        Harness::KiroCli,
        probe_command(),
        PathBuf::from("/code/app"),
        "0.0.0".into(),
        launcher.clone(),
        &cx.executor(),
    )
    .await
    .expect("the probe answers")
    .expect("the models are listed");
    assert_eq!(
        option.choices[0].description.as_deref(),
        Some("Picks one · 2× credits")
    );
    assert_eq!(
        option.choices[1].description.as_deref(),
        Some("0.5× credits")
    );
}

#[gpui::test]
async fn a_failed_probe_reports_the_error(cx: &mut TestAppContext) {
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.fail(id, "no models here"),
            _ => {}
        }
    }));
    let result = probe_model_option(
        Harness::Codex,
        probe_command(),
        PathBuf::from("/code/app"),
        "0.0.0".into(),
        launcher.clone(),
        &cx.executor(),
    )
    .await;
    assert!(result.is_err());
}
