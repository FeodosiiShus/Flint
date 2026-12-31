use std::{path::PathBuf, sync::Arc};

use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::{Value, json};
use workspace::AppState;

use super::*;
use crate::{
    ThreadView,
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
        {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "opencode-go/fake-large",
         "options": [
            {"value": "opencode-go/fake-large", "name": "Fake Large", "description": "opencode-go/fake-large"},
            {"value": "opencode-go/fake-small", "name": "Fake Small", "description": "opencode-go/fake-small"},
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

    let card = view.read_with(cx, |view, cx| {
        view.composer_area
            .read(cx)
            .elicitation_cards
            .first()
            .cloned()
    });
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
    view.read_with(cx, |view, cx| {
        assert!(view.composer_area.read(cx).elicitation_cards.is_empty())
    });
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
        .read_with(cx, |view, cx| {
            view.composer_area
                .read(cx)
                .elicitation_cards
                .first()
                .cloned()
        })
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
        view.timeline.update(cx, |timeline, cx| {
            for row in &tool_rows {
                timeline.toggle_entry(*row, cx);
            }
        });
    });
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let timeline = view.timeline.read(cx);
        assert!(
            tool_rows
                .iter()
                .all(|row| timeline.is_entry_expanded(*row, cx))
        );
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
        assert_eq!(labels, ["Planned 2 tasks", "Listed files"]);
    });
}

#[gpui::test]
async fn an_omp_role_button_names_the_provider_when_names_alike(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(
                id,
                json!({"sessionId": SESSION, "configOptions": [{
                    "id": "model", "name": "Model", "category": "model", "type": "select",
                    "currentValue": "opencode-go/fake-small",
                    "options": [
                        {"value": "opencode-go/fake-small", "name": "Fake Small",
                            "description": "opencode-go/fake-small"},
                        {"value": "openai/fake-small", "name": "Fake Small",
                            "description": "openai/fake-small"},
                    ],
                }]}),
            ),
            _ => {}
        }
    }));
    let (view, cx) = open(&launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, _| thread.set_omp_cli(Arc::new(StaticCli)));
        view.composer_area.update(cx, |composer_area, cx| {
            composer_area.open_omp_tab(OmpTab::Roles, cx)
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
    let button = cx
        .debug_bounds("omp-role-smol")
        .expect("the smol role has a model button");
    let provider = cx
        .debug_bounds("omp-role-smol-provider")
        .expect("alike model names show their provider");
    assert!(button.contains(&provider.center()));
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
        view.composer_area.update(cx, |composer_area, cx| {
            composer_area.open_omp_tab(OmpTab::Roles, cx)
        });
    });
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let config = thread
            .omp
            .config
            .as_ref()
            .expect("opening the panel reads omp's settings");
        assert_eq!(config.role("smol"), Some("opencode-go/fake-small"));
        assert_eq!(view.composer_area.read(cx).omp_tab, Some(OmpTab::Roles));
    });
    view.update(cx, |view, cx| {
        view.composer_area.update(cx, |composer_area, cx| {
            composer_area.open_omp_tab(OmpTab::Agents, cx)
        })
    });
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let config = thread.omp.config.as_ref().unwrap();
        let scout = &config.agents[0];
        assert_eq!(
            config.agent_model(scout).as_deref(),
            Some("opencode-go/fake-small")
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
            Some("modelRoles") => json!({"smol": "opencode-go/fake-small"}),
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

    fn open_terminal(
        &self,
        _: std::path::PathBuf,
        _: Vec<String>,
    ) -> futures::future::BoxFuture<'static, anyhow::Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

use crate::thread::omp::{self as omp_module, AgentSource, OmpConfig, TaskAgent};

#[test]
fn omp_roles_have_unique_ids() {
    let mut ids = omp_module::ROLES
        .iter()
        .map(|role| role.id)
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), omp_module::ROLES.len());
}

#[test]
fn omp_roles_have_non_empty_names() {
    assert!(
        omp_module::ROLES
            .iter()
            .all(|role| !role.name.is_empty() && !role.id.is_empty())
    );
}

#[test]
fn omp_chat_roles_come_before_non_chat_roles() {
    let flags = omp_module::ROLES
        .iter()
        .map(|role| role.chat)
        .collect::<Vec<_>>();
    let first_non_chat = flags.iter().position(|chat| !*chat).unwrap_or(flags.len());
    assert!(flags[..first_non_chat].iter().all(|chat| *chat));
    assert!(flags[first_non_chat..].iter().all(|chat| !*chat));
}

#[test]
fn omp_default_role_is_first_and_chat() {
    let role = &omp_module::ROLES[0];
    assert_eq!(role.id, "default");
    assert_eq!(role.name, "Default");
    assert!(role.chat);
}

#[test]
fn omp_roles_include_smol_and_slow_names() {
    let smol = omp_module::ROLES
        .iter()
        .find(|role| role.id == "smol")
        .expect("smol");
    let slow = omp_module::ROLES
        .iter()
        .find(|role| role.id == "slow")
        .expect("slow");
    assert_eq!(smol.name, "Fast");
    assert_eq!(slow.name, "Thinking");
}

#[test]
fn omp_thinking_levels_are_the_expected_set() {
    assert_eq!(
        omp_module::ROLE_THINKING_LEVELS,
        ["off", "minimal", "low", "medium", "high", "xhigh"].as_slice()
    );
}

#[test]
fn model_without_a_known_level_stays_whole() {
    assert_eq!(
        omp_module::split_thinking("anthropic/claude-sonnet"),
        ("anthropic/claude-sonnet", None)
    );
    assert_eq!(
        omp_module::split_thinking("provider/model:turbo"),
        ("provider/model:turbo", None)
    );
    assert_eq!(omp_module::split_thinking("p/m:HIGH"), ("p/m:HIGH", None));
}

#[test]
fn model_level_follows_the_last_colon() {
    assert_eq!(
        omp_module::split_thinking("anthropic/claude-sonnet:low"),
        ("anthropic/claude-sonnet", Some("low"))
    );
    assert_eq!(
        omp_module::split_thinking("openai/gpt:auto"),
        ("openai/gpt", Some("auto"))
    );
    assert_eq!(
        omp_module::split_thinking("provider:model:high"),
        ("provider:model", Some("high"))
    );
}

fn task_agent(name: &str, models: &[&str]) -> TaskAgent {
    TaskAgent {
        name: name.to_string().into(),
        description: None,
        models: models
            .iter()
            .map(|model| (*model).to_string().into())
            .collect(),
        thinking: None,
        source: AgentSource::Bundled,
    }
}

#[test]
fn omp_config_role_reads_string_values() {
    let config = OmpConfig {
        roles: json!({"smol": "p/small", "slow": 5})
            .as_object()
            .cloned()
            .unwrap_or_default(),
        ..OmpConfig::default()
    };
    assert_eq!(config.role("smol"), Some("p/small"));
    assert_eq!(config.role("slow"), None);
    assert_eq!(config.role("missing"), None);
}

#[test]
fn omp_config_agent_override_reads_string_values() {
    let config = OmpConfig {
        agent_models: json!({"scout": "p/scout"})
            .as_object()
            .cloned()
            .unwrap_or_default(),
        ..OmpConfig::default()
    };
    assert_eq!(config.agent_override("scout"), Some("p/scout"));
    assert_eq!(config.agent_override("other"), None);
}

#[test]
fn omp_agent_model_uses_override_before_file_model() {
    let config = OmpConfig {
        agent_models: json!({"scout": "p/override"})
            .as_object()
            .cloned()
            .unwrap_or_default(),
        ..OmpConfig::default()
    };
    let agent = task_agent("scout", &["p/file"]);
    assert_eq!(config.agent_model(&agent).as_deref(), Some("p/override"));
}

#[test]
fn omp_agent_model_uses_first_file_model() {
    let config = OmpConfig::default();
    let agent = task_agent("scout", &["p/first", "p/second"]);
    assert_eq!(config.agent_model(&agent).as_deref(), Some("p/first"));
}

#[test]
fn omp_agent_model_resolves_roles() {
    for case @ (input, expected) in [("smol", "p/small"), ("default", "p/default")] {
        let config = OmpConfig {
            roles: json!({input: expected})
                .as_object()
                .cloned()
                .unwrap_or_default(),
            ..OmpConfig::default()
        };
        let agent = task_agent("scout", &["@smol"]);
        assert_eq!(
            config.agent_model(&agent).as_deref(),
            Some(expected),
            "{case:?}"
        );
    }
}

#[test]
fn omp_agent_model_returns_none_without_model() {
    let config = OmpConfig::default();
    let agent = task_agent("scout", &[]);
    assert_eq!(config.agent_model(&agent), None);
}

#[test]
fn parse_agent_file_reads_front_matter_fields() {
    let agent = omp_module::parse_agent_file(
        "---\nname: scout\ndescription: Maps code\nmodel: anthropic/claude:high\nthinkingLevel: high\n---\nbody",
        AgentSource::User,
    )
    .expect("an agent");
    assert_eq!(agent.name.as_ref(), "scout");
    assert_eq!(agent.description.as_deref(), Some("Maps code"));
    assert_eq!(agent.models.len(), 1);
    assert_eq!(agent.models[0].as_ref(), "anthropic/claude:high");
    assert_eq!(agent.thinking.as_deref(), Some("high"));
    assert_eq!(agent.source, AgentSource::User);
}

#[test]
fn parse_agent_file_requires_fence_and_name() {
    assert!(omp_module::parse_agent_file("name: scout\n", AgentSource::Bundled).is_none());
    assert!(
        omp_module::parse_agent_file("---\ndescription: x\n---\n", AgentSource::Bundled).is_none()
    );
}

#[test]
fn parse_agent_file_unquotes_string_fields() {
    let agent = omp_module::parse_agent_file(
        "---\nname: \"scout\"\ndescription: 'quoted text'\n---\n",
        AgentSource::Project,
    )
    .expect("an agent");
    assert_eq!(agent.name.as_ref(), "scout");
    assert_eq!(agent.description.as_deref(), Some("quoted text"));
}

#[test]
fn parse_agent_file_reads_model_lists() {
    for (document, first, second) in [
        (
            "---\nname: scout\nmodel:\n  - \"@smol\"\n  - provider/model\n---\n",
            "@smol",
            "provider/model",
        ),
        (
            "---\nname: scout\nmodel: [\"p/a\", 'p/b']\n---\n",
            "p/a",
            "p/b",
        ),
    ] {
        let agent = omp_module::parse_agent_file(document, AgentSource::Bundled).expect("an agent");
        let models = agent
            .models
            .iter()
            .map(|model| model.as_ref())
            .collect::<Vec<_>>();
        assert_eq!(models, [first, second], "{first:?}");
    }
}

#[test]
fn parse_agent_file_empty_model_lists_no_models() {
    let agent =
        omp_module::parse_agent_file("---\nname: scout\nmodel: []\n---\n", AgentSource::Bundled)
            .expect("an agent");
    assert!(agent.models.is_empty());
}

#[test]
fn parse_agent_file_ignores_lines_after_closing_fence() {
    let agent = omp_module::parse_agent_file(
        "---\nname: scout\n---\ndescription: ignored",
        AgentSource::Bundled,
    )
    .expect("an agent");
    assert_eq!(agent.description, None);
}

#[test]
fn parse_extensions_reads_required_and_optional_fields() {
    let extensions = omp_module::parse_extensions(&json!({"extensions": [{
        "id": "  ext-1  ",
        "kind": "skill",
        "displayName": "Deploy",
        "description": "  Ships it  ",
        "state": "disabled",
        "source": {"provider": "user", "providerName": "User"}
    }]}));
    assert_eq!(extensions.len(), 1);
    let extension = &extensions[0];
    assert_eq!(extension.id.as_ref(), "ext-1");
    assert_eq!(extension.kind.as_ref(), "skill");
    assert_eq!(extension.name.as_ref(), "Deploy");
    assert_eq!(extension.description.as_deref(), Some("Ships it"));
    assert_eq!(extension.provider.as_ref(), "user");
    assert_eq!(extension.provider_name.as_ref(), "User");
    assert_eq!(extension.state.as_ref(), "disabled");
}

#[test]
fn parse_extensions_defaults_name_provider_name_and_state() {
    let extensions = omp_module::parse_extensions(&json!({"extensions": [{
        "id": "x",
        "name": "Raw Name",
        "source": {"provider": "project"}
    }]}));
    assert_eq!(extensions.len(), 1);
    assert_eq!(extensions[0].name.as_ref(), "Raw Name");
    assert_eq!(extensions[0].provider_name.as_ref(), "project");
    assert_eq!(extensions[0].state.as_ref(), "active");
    assert_eq!(extensions[0].kind.as_ref(), "");
}

#[test]
fn parse_extensions_skips_incomplete_entries() {
    let extensions = omp_module::parse_extensions(&json!({"extensions": [
        {"id": "x", "name": "X"},
        {"id": "y", "name": "Y", "source": {}},
        {"name": "Z", "source": {"provider": "p"}}
    ]}));
    assert!(extensions.is_empty());
}

#[test]
fn parse_extensions_handles_missing_array() {
    assert!(omp_module::parse_extensions(&json!({})).is_empty());
    assert!(omp_module::parse_extensions(&json!({"extensions": "x"})).is_empty());
}

#[test]
fn decorate_options_renames_the_default_mode() {
    let mut options = vec![ThreadOption {
        id: "mode".into(),
        name: "Mode".into(),
        category: OptionCategory::Mode,
        current: "default".into(),
        choices: vec![
            crate::thread::OptionChoice {
                value: "default".into(),
                name: "Default".into(),
                description: None,
                group: None,
            },
            crate::thread::OptionChoice {
                value: "plan".into(),
                name: "Plan".into(),
                description: None,
                group: None,
            },
        ],
        source: crate::thread::OptionSource::ConfigOption,
    }];
    omp_module::decorate_options(&mut options);
    assert_eq!(options[0].choices[0].name.as_ref(), "Ask before commands");
    assert_eq!(
        options[0].choices[0].description.as_deref(),
        Some("Read and edit files, ask before running commands")
    );
    assert_eq!(options[0].choices[1].name.as_ref(), "Plan");
}

#[test]
fn decorate_options_leaves_model_options_untouched() {
    let mut options = vec![ThreadOption {
        id: "model".into(),
        name: "Model".into(),
        category: OptionCategory::Model,
        current: "default".into(),
        choices: vec![crate::thread::OptionChoice {
            value: "default".into(),
            name: "Default".into(),
            description: None,
            group: None,
        }],
        source: crate::thread::OptionSource::ConfigOption,
    }];
    omp_module::decorate_options(&mut options);
    assert_eq!(options[0].choices[0].name.as_ref(), "Default");
    assert_eq!(options[0].choices[0].description, None);
}

#[test]
fn omp_parse_command_reads_space_and_colon_separators() {
    assert_eq!(
        omp_module::parse_command("/model haiku"),
        Some(("model", "haiku"))
    );
    assert_eq!(
        omp_module::parse_command("/model:haiku"),
        Some(("model", "haiku"))
    );
}

#[test]
fn omp_parse_command_trims_and_requires_name() {
    assert_eq!(
        omp_module::parse_command("  /effort   high  "),
        Some(("effort", "high"))
    );
    assert_eq!(omp_module::parse_command("/"), None);
    assert_eq!(omp_module::parse_command("/   "), None);
    assert_eq!(omp_module::parse_command("model"), None);
}

#[test]
fn omp_parse_command_keeps_colons_in_arguments() {
    assert_eq!(
        omp_module::parse_command("/model p/m:high"),
        Some(("model", "p/m:high"))
    );
}

#[test]
fn omp_local_commands_include_session_and_terminal_commands() {
    let commands = omp_module::local_commands();
    let names = commands
        .iter()
        .map(|command| command.name.as_ref())
        .collect::<Vec<_>>();
    assert!(names.contains(&"new"));
    assert!(names.contains(&"clear"));
    assert!(names.contains(&"fork"));
    assert!(names.contains(&"settings"));
    assert!(names.contains(&"login"));
    assert_eq!(commands.len(), 39);
}

#[test]
fn omp_local_commands_mark_terminal_only_ones() {
    let commands = omp_module::local_commands();
    let settings = commands
        .iter()
        .find(|command| command.name.as_ref() == "settings")
        .expect("settings");
    assert_eq!(
        settings.description.as_ref(),
        "Open omp's settings (in omp's terminal)"
    );
    let new = commands
        .iter()
        .find(|command| command.name.as_ref() == "new")
        .expect("new");
    assert_eq!(new.description.as_ref(), "Start a new session");
}

#[test]
fn is_command_report_recognizes_report_commands() {
    let entries = vec![ThreadEntry::User {
        text: "/context show".into(),
    }];
    assert!(omp_module::is_command_report(&entries, 1));
}

#[test]
fn is_command_report_ignores_non_report_commands() {
    let entries = vec![
        ThreadEntry::User {
            text: "/compact".into(),
        },
        ThreadEntry::User {
            text: "/Context".into(),
        },
    ];
    assert!(!omp_module::is_command_report(&entries, 1));
    assert!(!omp_module::is_command_report(&entries, 2));
}

#[gpui::test]
async fn a_role_picker_puts_a_refused_model_last(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp(|_, _| {});
    cx.update(|cx| {
        crate::thread::omp::unavailable::mark_rejected(
            cx,
            "opencode-go/fake-large".into(),
            "HTTP 400: Model fake-large isn't included in OpenCode Go".into(),
        )
    });
    let (view, cx) = open(&launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, _| thread.set_omp_cli(Arc::new(StaticCli)));
        view.composer_area.update(cx, |composer_area, cx| {
            composer_area.open_omp_tab(OmpTab::Roles, cx)
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();

    let button = cx
        .debug_bounds("omp-role-smol")
        .expect("the smol role has a model button");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
    }

    let large = cx
        .debug_bounds("model-choice-opencode-go/fake-large")
        .expect("the refused model is listed");
    let small = cx
        .debug_bounds("model-choice-opencode-go/fake-small")
        .expect("the working model is listed");
    assert!(
        small.origin.y < large.origin.y,
        "the refused model stands below the working one"
    );
    assert!(
        cx.debug_bounds(
            "model-detail-opencode-go/fake-large: · not available — \
             HTTP 400: Model fake-large isn't included in OpenCode Go"
        )
        .is_some(),
        "its row says it is not available, with the provider's reason"
    );

    let role = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.thread
                .read(cx)
                .omp
                .config
                .as_ref()
                .and_then(|config| config.role("smol").map(ToOwned::to_owned))
        })
    };
    let settle = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        for _ in 0..2 {
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                window.simulate_next_frame(cx);
            });
            cx.run_until_parked();
        }
    };
    assert_eq!(role(cx).as_deref(), Some("opencode-go/fake-small"));

    // The row the picker starts on can be chosen: confirming at once keeps
    // the role on the working model and closes the picker.
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(role(cx).as_deref(), Some("opencode-go/fake-small"));
    assert!(
        cx.debug_bounds("model-choice-opencode-go/fake-small")
            .is_none(),
        "confirming the working model closes the picker"
    );

    // Clicking the refused row changes no role and leaves the picker open.
    let button = cx
        .debug_bounds("omp-role-smol")
        .expect("the smol role has a model button");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    settle(cx);
    let large = cx
        .debug_bounds("model-choice-opencode-go/fake-large")
        .expect("the refused model is listed again");
    cx.simulate_click(large.center(), gpui::Modifiers::none());
    settle(cx);
    assert_eq!(
        role(cx).as_deref(),
        Some("opencode-go/fake-small"),
        "clicking the refused model leaves the role unchanged"
    );
    assert!(
        cx.debug_bounds("model-choice-opencode-go/fake-large")
            .is_some(),
        "clicking it keeps the picker open"
    );

    // A search that only finds the refused model confirms nothing.
    cx.simulate_input("fake-large");
    settle(cx);
    assert!(
        cx.debug_bounds("model-choice-opencode-go/fake-large")
            .is_some(),
        "the search leaves the refused model's row"
    );
    assert!(
        cx.debug_bounds("model-choice-opencode-go/fake-small")
            .is_none(),
        "and no working row"
    );
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(
        role(cx).as_deref(),
        Some("opencode-go/fake-small"),
        "confirming a search of only the refused model changes nothing"
    );
    assert!(
        cx.debug_bounds("model-choice-opencode-go/fake-large")
            .is_some(),
        "and keeps the picker open"
    );

    // The working model can still be chosen, by searching for it.
    cx.simulate_keystrokes("ctrl-u");
    cx.run_until_parked();
    cx.simulate_input("fake");
    settle(cx);
    let small = cx
        .debug_bounds("model-choice-opencode-go/fake-small")
        .expect("the working model is listed again");
    let large = cx
        .debug_bounds("model-choice-opencode-go/fake-large")
        .expect("the refused model is listed behind it");
    assert!(
        small.origin.y < large.origin.y,
        "in a search the refused model stands behind the working one"
    );
    cx.simulate_click(small.center(), gpui::Modifiers::none());
    settle(cx);
    assert_eq!(role(cx).as_deref(), Some("opencode-go/fake-small"));

    // Escape closes the picker as always.
    let button = cx
        .debug_bounds("omp-role-smol")
        .expect("the smol role has a model button");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    settle(cx);
    assert!(
        cx.debug_bounds("model-choice-opencode-go/fake-small")
            .is_some()
    );
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(
        cx.debug_bounds("model-choice-opencode-go/fake-small")
            .is_none(),
        "Escape closes the picker"
    );
}

#[test]
fn is_command_report_requires_a_user_entry_before() {
    let entries = vec![ThreadEntry::Notice {
        text: "hello".into(),
        kind: crate::thread::NoticeKind::Info,
    }];
    assert!(!omp_module::is_command_report(&entries, 1));
    assert!(!omp_module::is_command_report(&entries, 0));
    assert!(!omp_module::is_command_report(&[], 0));
}
