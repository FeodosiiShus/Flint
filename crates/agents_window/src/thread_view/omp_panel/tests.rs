use std::{path::PathBuf, sync::Arc};

use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::{Value, json};
use workspace::AppState;

use super::*;
use crate::{
    acp::{
        AgentCommand,
        tests::{FakeLauncher, method},
    },
    thread::{StartOptions, ThreadEntry, elicitation::FieldValue},
    usage::{UsageEnvironment, UsageMonitor, UsageSources, tests::FakeCommands},
};

const SESSION: &str = "omp-session";

fn init(cx: &mut TestAppContext) -> Arc<AppState> {
    cx.update(|cx| {
        let app_state = AppState::test(cx);
        editor::init(cx);
        AppState::set_global(app_state.clone(), cx);
        app_state
    })
}

fn omp_models() -> Value {
    json!([
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "default",
         "options": [{"value": "default", "name": "Default"}, {"value": "plan", "name": "Plan"}]},
        {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "fakeco/fake-large",
         "options": [
            {"value": "fakeco/fake-large", "name": "Fake Large", "description": "fakeco/fake-large"},
            {"value": "fakeco/fake-small", "name": "Fake Small", "description": "fakeco/fake-small"},
         ]},
    ])
}

/// An omp that runs `on_prompt` for each prompt and records every message.
fn omp(
    on_prompt: impl Fn(&Value, &crate::acp::tests::FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1, "agentCapabilities": {
                "loadSession": true, "sessionCapabilities": {"list": {}, "fork": {}, "close": {}}}})),
            Some("session/new") => agent.respond(id, json!({"sessionId": SESSION, "configOptions": omp_models()})),
            Some("session/prompt") => on_prompt(message, agent),
            _ => {}
        }
    }))
}

fn open<'a>(
    launcher: &Arc<FakeLauncher>,
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    let launcher = launcher.clone();
    let app_state = app_state.clone();
    let (view, cx) = cx.add_window_view(move |window, cx| {
        let thread = cx.new(|cx| {
            AgentThread::start(
                StartOptions {
                    harness: Harness::Omp,
                    command: AgentCommand {
                        program: PathBuf::from("omp"),
                        arguments: vec!["acp".into()],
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
        let usage = cx.new(|cx| {
            UsageMonitor::new(
                UsageSources::new(
                    app_state.client.http_client(),
                    app_state.fs.clone(),
                    FakeCommands::new([]),
                    UsageEnvironment {
                        home: PathBuf::from("/home/nobody"),
                        claude_config_dir: None,
                        codex_home: None,
                        data_home: None,
                        use_keychain: false,
                    },
                ),
                cx,
            )
        });
        ThreadView::new(thread, None, false, usage, window, cx)
    });
    cx.run_until_parked();
    (view, cx)
}

fn answers(launcher: &Arc<FakeLauncher>, request_id: &str) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| message.get("method").is_none() && message["id"] == json!(request_id))
        .map(|message| message["result"].clone())
        .collect()
}

#[gpui::test]
async fn an_ask_form_is_answered_in_its_card(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp(|_, agent| {
        agent.ask(
            "ask-1",
            "elicitation/create",
            json!({"mode": "form", "sessionId": SESSION, "message": "Fill in the form", "requestedSchema": {
                "type": "object", "properties": {
                    "db": {"type": "string", "title": "Which database?", "default": "pg",
                        "oneOf": [{"const": "pg", "title": "Postgres"}, {"const": "sqlite", "title": "SQLite"}]},
                    "db__other": {"type": "string", "title": "Which database? — Other", "description": "Your own answer instead"},
                    "title": {"type": "string", "title": "Project name", "description": "my app", "minLength": 2},
                }}}),
        );
    });
    let (view, cx) = open(&launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.send("go".into(), cx))
    });
    cx.run_until_parked();

    let card = view.read_with(cx, |view, _| view.elicitation_cards.first().cloned());
    let card = card.expect("the form shows as a card");
    card.update_in(cx, |card, window, cx| {
        card.pick(0, "sqlite", cx);
        assert_eq!(card.values[0], FieldValue::Choice(Some("sqlite".into())));
        let title = card.text_editors[1]
            .clone()
            .expect("a text field has an editor");
        title.update(cx, |editor, cx| editor.set_text("x", window, cx));
        card.submit(cx);
        assert_eq!(
            card.error.as_deref(),
            Some("Project name needs at least 2 characters")
        );
        title.update(cx, |editor, cx| editor.set_text("Demo", window, cx));
        card.submit(cx);
    });
    cx.run_until_parked();
    assert_eq!(
        answers(&launcher, "ask-1"),
        [json!({"action": "accept", "content": {"db": "sqlite", "title": "Demo"}})]
    );
    view.read_with(cx, |view, _| assert!(view.elicitation_cards.is_empty()));
}

#[gpui::test]
async fn plan_approval_answers_with_one_click(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp(|_, agent| {
        agent.ask(
            "plan-1",
            "elicitation/create",
            json!({"mode": "form", "sessionId": SESSION, "message": "Approve plan \"Cache\" and start implementation?",
                "requestedSchema": {"type": "object", "properties": {"value": {"type": "string",
                    "enum": ["Approve and execute", "Refine plan"]}}, "required": ["value"]}}),
        );
    });
    let (view, cx) = open(&launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.send("plan".into(), cx))
    });
    cx.run_until_parked();
    let card = view
        .read_with(cx, |view, _| view.elicitation_cards.first().cloned())
        .expect("the approval shows as a card");
    let bounds = cx
        .debug_bounds("elicitation-pick-0")
        .expect("each option is a button");
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        answers(&launcher, "plan-1"),
        [json!({"action": "accept", "content": {"value": "Approve and execute"}})]
    );
    drop(card);
}

#[gpui::test]
async fn omps_tools_draw_their_own_bodies(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp(|message, agent| {
        agent.update(SESSION, json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "name": "todo", "title": "todo",
            "kind": "think", "status": "completed", "rawInput": {"op": "init"},
            "rawOutput": {"details": {"op": "init", "phases": [{"name": "Build", "tasks": [
                {"content": "Read code", "status": "in_progress"}, {"content": "Ship", "status": "abandoned"}]}]}}}));
        agent.update(SESSION, json!({"sessionUpdate": "tool_call", "toolCallId": "t2", "name": "bash", "title": "$ ls",
            "kind": "execute", "status": "completed", "rawInput": {"command": "ls"},
            "rawOutput": {"content": [{"type": "text", "text": "README.md\n\n[took 12ms]"}], "details": {"wallTimeMs": 12.0}}}));
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let (view, cx) = open(&launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.send("go".into(), cx))
    });
    cx.run_until_parked();
    let tool_rows = view.read_with(cx, |view, cx| {
        view.thread
            .read(cx)
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| matches!(entry, ThreadEntry::Tool(_)))
            .map(|(index, _)| index)
            .collect::<Vec<_>>()
    });
    assert_eq!(tool_rows.len(), 2);
    view.update(cx, |view, cx| {
        for row in &tool_rows {
            view.toggle_entry(*row, cx);
        }
    });
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert_eq!(view.expanded_entries.len(), 2);
        let labels = view
            .thread
            .read(cx)
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Tool(tool) => crate::thread::omp::tool_view(tool),
                _ => None,
            })
            .map(|tool| tool.label.to_string())
            .collect::<Vec<_>>();
        assert_eq!(labels, ["Planned 2 tasks", "$ ls"]);
    });
}

#[gpui::test]
async fn the_omp_menu_opens_roles_from_omps_settings(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher =
        omp(|message, agent| agent.respond(&message["id"], json!({"stopReason": "end_turn"})));
    let (view, cx) = open(&launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, _| thread.set_omp_cli(Arc::new(StaticCli)));
        view.open_omp_tab(OmpTab::Roles, cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let config = thread
            .omp
            .config
            .as_ref()
            .expect("opening the panel reads omp's settings");
        assert_eq!(config.role("smol"), Some("fakeco/fake-small"));
        assert_eq!(view.omp_tab, Some(OmpTab::Roles));
    });
    view.update(cx, |view, cx| view.open_omp_tab(OmpTab::Agents, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let config = thread.omp.config.as_ref().unwrap();
        let scout = &config.agents[0];
        assert_eq!(
            config.agent_model(scout).as_deref(),
            Some("fakeco/fake-small")
        );
    });
}

struct StaticCli;

impl crate::thread::omp::OmpCli for StaticCli {
    fn run(
        &self,
        arguments: Vec<String>,
    ) -> futures::future::BoxFuture<'static, anyhow::Result<String>> {
        let value = match arguments.get(2).map(String::as_str) {
            Some("modelRoles") => json!({"smol": "fakeco/fake-small"}),
            Some("task.agentModelOverrides") => json!({}),
            Some("task.disabledAgents") => json!([]),
            _ => Value::Null,
        };
        Box::pin(async move { Ok(json!({"value": value}).to_string()) })
    }

    fn read_agent_files(
        &self,
        directories: Vec<PathBuf>,
    ) -> futures::future::BoxFuture<'static, Vec<(PathBuf, String, String)>> {
        let directory = directories.into_iter().next().unwrap_or_default();
        Box::pin(async move {
            vec![(
                directory,
                "scout.md".into(),
                "---\nname: scout\nmodel: \"@smol\"\n---\n".into(),
            )]
        })
    }
}
