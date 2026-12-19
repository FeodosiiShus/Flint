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
        assert_eq!(
            thread
                .commands
                .iter()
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
        assert!(mode.is_legacy_mode);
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
async fn messages_sent_during_a_turn_wait_for_it(cx: &mut TestAppContext) {
    let pending_turn = Arc::new(Mutex::new(None::<Value>));
    let launcher = agent({
        let pending_turn = pending_turn.clone();
        move |message, _| {
            *pending_turn.lock() = Some(message["id"].clone());
        }
    });
    let thread = start(&launcher, Some("first"), None, cx);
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
