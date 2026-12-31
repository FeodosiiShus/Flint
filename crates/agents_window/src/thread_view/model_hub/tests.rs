use std::path::PathBuf;

use futures::future::BoxFuture;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use parking_lot::Mutex;
use serde_json::{Value, json};
use settings::KeymapFileLoadResult;
use workspace::AppState;

use super::*;
use crate::{
    acp::{
        AgentCommand,
        tests::{FakeLauncher, method},
    },
    thread::{
        StartOptions, ThreadEntry,
        omp::{OmpCli, catalog::parse_models},
    },
    thread_view::ThreadView,
    usage::{UsageEnvironment, UsageMonitor, UsageSources, tests::FakeCommands},
};

mod claude_chooser_commands;

const OPUS: &str = "anthropic/claude-opus-5";
const SONNET: &str = "anthropic/claude-sonnet-5";
const CODEX: &str = "openai-codex/gpt-5.6";
const KIMI: &str = "opencode-go/kimi-k2";
const UNOFFERED: &str = "openrouter/other";

fn init(cx: &mut TestAppContext) -> Arc<AppState> {
    cx.update(|cx| {
        let app_state = AppState::test(cx);
        editor::init(cx);
        AppState::set_global(app_state.clone(), cx);
        let bindings = match settings::KeymapFile::load(
            include_str!("../../../../../assets/keymaps/default-macos.json"),
            cx,
        ) {
            KeymapFileLoadResult::Success { key_bindings }
            | KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => key_bindings,
            KeymapFileLoadResult::JsonParseFailure { error } => {
                panic!("the default keymap does not parse: {error}")
            }
        };
        cx.bind_keys(bindings);
        app_state
    })
}

fn config_options(model: &str) -> Value {
    json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": model,
         "options": [
            {"value": SONNET, "name": "Claude Sonnet 5"},
            {"value": OPUS, "name": "Claude Opus 5"},
            {"value": CODEX, "name": "GPT-5.6"},
            {"value": KIMI, "name": "Kimi K2"},
            {"value": UNOFFERED, "name": "Other"},
         ]},
        {"id": "thinking", "name": "Thinking", "category": "thought_level", "type": "select",
         "currentValue": "high",
         "options": [{"value": "off", "name": "off"}, {"value": "low", "name": "low"},
            {"value": "high", "name": "high"}]},
    ])
}

fn agent(commands: &'static [&'static str]) -> Arc<FakeLauncher> {
    let model = Mutex::new(SONNET.to_string());
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => {
                agent.respond(
                    id,
                    json!({"sessionId": "session-1", "configOptions": config_options(SONNET)}),
                );
                let commands = commands
                    .iter()
                    .map(|name| json!({"name": name, "description": name}))
                    .collect::<Vec<_>>();
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "available_commands_update",
                        "availableCommands": commands}),
                );
            }
            Some("session/set_config_option") => {
                let mut model = model.lock();
                if message["params"]["configId"] == json!("model")
                    && let Some(value) = message["params"]["value"].as_str()
                {
                    *model = value.to_string();
                }
                agent.respond(id, json!({"configOptions": config_options(&model)}));
            }
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }))
}

fn omp_agent() -> Arc<FakeLauncher> {
    agent(&["model", "switch", "effort", "modelpreset", "flint-tree"])
}

fn efforts(selector: &str) -> Value {
    match selector {
        OPUS => json!(["low", "high", "max"]),
        KIMI => Value::Null,
        _ => json!(["low", "medium", "high"]),
    }
}

fn listing() -> Value {
    let model = |selector: &str, name: &str| {
        json!({"selector": selector, "name": name, "kind": "chat", "contextWindow": 1_000_000,
            "maxTokens": 128_000, "reasoning": true, "input": ["text", "image"],
            "cost": {"input": 4, "output": 20}, "thinking": efforts(selector)})
    };
    json!({"models": [
        model(OPUS, "Claude Opus 5"),
        model(SONNET, "Claude Sonnet 5"),
        model(CODEX, "GPT-5.6"),
        model(KIMI, "Kimi K2"),
        model(UNOFFERED, "Other"),
    ]})
}

/// A list whose models carry different facts: Opus first, Sonnet second.
fn listing_with_distinct_facts() -> Value {
    let model =
        |selector: &str, name: &str, context: u64, input: f64, output: f64, vision: bool| {
            json!({"selector": selector, "name": name, "kind": "chat", "contextWindow": context,
            "maxTokens": 4096, "reasoning": true,
            "input": if vision { json!(["text", "image"]) } else { json!(["text"]) },
            "cost": {"input": input, "output": output}, "thinking": efforts(selector)})
        };
    json!({"models": [
        model(OPUS, "Claude Opus 5", 2_000_000, 10., 30., false),
        model(SONNET, "Claude Sonnet 5", 500_000, 3., 15., true),
        model(CODEX, "GPT-5.6", 250_000, 1., 8., false),
        model(KIMI, "Kimi K2", 128_000, 0.5, 2., false),
    ]})
}

struct HubCli {
    listing: Option<Value>,
    /// What omp's settings say now. Another session or omp's terminal may change it.
    roles: Mutex<Value>,
    fails_to_read: Mutex<bool>,
    fails_to_write: Mutex<bool>,
    /// `task.capEffortAtParent`, which only newer omp has.
    caps_at_parent: Mutex<bool>,
    written: Mutex<Vec<(String, Value)>>,
}

impl HubCli {
    fn new(listing: Option<Value>) -> Arc<Self> {
        Arc::new(Self {
            listing,
            roles: Mutex::new(json!({"default": SONNET, "task": format!("{SONNET}:low")})),
            fails_to_read: Mutex::default(),
            fails_to_write: Mutex::default(),
            caps_at_parent: Mutex::default(),
            written: Mutex::default(),
        })
    }

    fn saved_roles(&self) -> Vec<Value> {
        self.written
            .lock()
            .iter()
            .map(|(key, value)| {
                assert_eq!(key, "modelRoles");
                value.clone()
            })
            .collect()
    }
}

impl OmpCli for HubCli {
    fn run(&self, arguments: Vec<String>) -> BoxFuture<'static, anyhow::Result<String>> {
        let arguments = arguments.iter().map(String::as_str).collect::<Vec<_>>();
        let result = match arguments.as_slice() {
            ["models", "--json"] => self
                .listing
                .as_ref()
                .map(Value::to_string)
                .ok_or_else(|| anyhow::anyhow!("unknown command models")),
            ["config", "get", _, "--json"] if *self.fails_to_read.lock() => {
                Err(anyhow::anyhow!("the settings are locked"))
            }
            ["config", "get", key, "--json"] => {
                let value = match *key {
                    "modelRoles" => self.roles.lock().clone(),
                    "task.agentModelOverrides" => json!({}),
                    "task.capEffortAtParent" => json!(*self.caps_at_parent.lock()),
                    _ => json!([]),
                };
                Ok(json!({ "value": value }).to_string())
            }
            ["config", "set", ..] if *self.fails_to_write.lock() => {
                Err(anyhow::anyhow!("the settings are read-only"))
            }
            ["config", "set", key, value, "--json"] => {
                let value: Value = serde_json::from_str(value).unwrap_or(Value::Null);
                if *key == "modelRoles" {
                    *self.roles.lock() = value.clone();
                }
                self.written.lock().push((key.to_string(), value));
                Ok("{}".to_string())
            }
            _ => Ok("{}".to_string()),
        };
        Box::pin(async move { result })
    }

    fn read_agent_files(
        &self,
        directories: Vec<PathBuf>,
    ) -> BoxFuture<'static, Vec<(PathBuf, String, String)>> {
        let directory = directories.into_iter().next().unwrap_or_default();
        Box::pin(async move {
            ["scout:@smol", "task:@task"]
                .into_iter()
                .filter_map(|agent| agent.split_once(':'))
                .map(|(name, model)| {
                    (
                        directory.clone(),
                        format!("{name}.md"),
                        format!("---\nname: {name}\nmodel: \"{model}\"\n---\n"),
                    )
                })
                .collect()
        })
    }

    fn open_terminal(&self, _: PathBuf, _: Vec<String>) -> BoxFuture<'static, anyhow::Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

struct ChatWindow(Entity<ThreadView>, Option<Pixels>);

impl Render for ChatWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("AgentsWindow")
            .size_full()
            .when_some(self.1, |this, width| this.w(width))
            .child(self.0.clone())
    }
}

fn open<'a>(
    harness: Harness,
    launcher: &Arc<FakeLauncher>,
    cli: &Arc<HubCli>,
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    open_sized(harness, launcher, cli, app_state, cx, None)
}

fn open_sized<'a>(
    harness: Harness,
    launcher: &Arc<FakeLauncher>,
    cli: &Arc<HubCli>,
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
    width: Option<Pixels>,
) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    let launcher = launcher.clone();
    let app_state = app_state.clone();
    let (chat, cx) = cx.add_window_view(move |window, cx| {
        let thread = cx.new(|cx| {
            AgentThread::start(
                StartOptions {
                    harness,
                    command: AgentCommand {
                        program: PathBuf::from("agent"),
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
        ChatWindow(
            cx.new(|cx| ThreadView::new(thread, None, false, usage, window, cx)),
            width,
        )
    });
    let view = chat.read_with(cx, |chat, _| chat.0.clone());
    view.update_in(cx, |view, window, cx| {
        view.thread
            .update(cx, |thread, _| thread.set_omp_cli(cli.clone()));
        window.focus(&view.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    (view, cx)
}

fn run_command(command: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(command);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

fn draw_next_frames(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
    }
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    draw(cx);
    let bounds = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn is_drawn(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    draw(cx);
    cx.debug_bounds(selector).is_some()
}

fn is_open(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |view, cx| {
        view.composer_area.read(cx).model_hub.is_some()
    })
}

fn read_hub<R>(
    view: &Entity<ThreadView>,
    cx: &mut VisualTestContext,
    read: impl FnOnce(&ModelHub, &App) -> R,
) -> R {
    view.read_with(cx, |view, cx| {
        let (hub, _) = view
            .composer_area
            .read(cx)
            .model_hub
            .as_ref()
            .expect("the card is open");
        read(hub.read(cx), cx)
    })
}

fn row_name(hub: &ModelHub, row: usize) -> String {
    hub.choice_at(row)
        .map_or_else(|| "inherit".to_string(), |choice| choice.value.to_string())
}

fn listed(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Vec<String> {
    read_hub(view, cx, |hub, _| {
        (0..hub.row_count()).map(|row| row_name(hub, row)).collect()
    })
}

fn selected(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> String {
    read_hub(view, cx, |hub, _| row_name(hub, hub.selected))
}

fn provider(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Option<&'static str> {
    read_hub(view, cx, |hub, _| hub.provider)
}

fn composer_text(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.composer.read(cx).text(cx))
}

fn composer_is_focused(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> bool {
    view.update_in(cx, |view, window, cx| {
        view.composer.focus_handle(cx).is_focused(window)
    })
}

fn params(launcher: &Arc<FakeLauncher>, name: &str) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some(name))
        .map(|message| message["params"].clone())
        .collect()
}

fn prompt_texts(launcher: &Arc<FakeLauncher>) -> Vec<String> {
    params(launcher, "session/prompt")
        .iter()
        .filter_map(|params| params["prompt"][0]["text"].as_str().map(ToOwned::to_owned))
        .collect()
}

fn switched_models(launcher: &Arc<FakeLauncher>) -> Vec<Value> {
    params(launcher, "session/set_config_option")
        .iter()
        .map(|params| params["value"].clone())
        .collect()
}

fn has_messages(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |view, cx| {
        view.thread
            .read(cx)
            .entries
            .iter()
            .any(|entry| matches!(entry, ThreadEntry::User { .. }))
    })
}

#[gpui::test]
async fn the_model_command_opens_the_card_and_sends_nothing(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for command in ["/model", "/models"] {
        let launcher = omp_agent();
        let cli = HubCli::new(Some(listing()));
        let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
        run_command(command, cx);

        assert!(is_open(&view, cx), "{command}");
        assert_eq!(composer_text(&view, cx), "");
        assert!(prompt_texts(&launcher).is_empty());
        assert!(!has_messages(&view, cx));
        assert_eq!(listed(&view, cx), [OPUS, SONNET, CODEX, KIMI]);
        assert_eq!(selected(&view, cx), SONNET);
        read_hub(&view, cx, |hub, _| {
            assert_eq!(
                hub.providers,
                [
                    ("Anthropic", 2),
                    ("OpenAI (ChatGPT)", 1),
                    ("OpenCode Go", 1)
                ]
            );
        });
        assert!(is_drawn("model-hub-current-anthropic/claude-sonnet-5", cx));
        assert!(!is_drawn("model-hub-current-anthropic/claude-opus-5", cx));
    }
}

#[gpui::test]
async fn the_model_command_taken_from_the_list_opens_the_card(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/mo", cx);

    assert!(is_open(&view, cx));
    assert_eq!(composer_text(&view, cx), "");
    assert!(prompt_texts(&launcher).is_empty());
}

#[gpui::test]
async fn the_card_fades_in_and_takes_keys_from_its_first_frame(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    cx.update(|_, cx| {
        ui::enable_surface_motion(true, cx);
        use gpui::UpdateGlobal as _;
        // The smooth caret runs on the real clock and would ask for frames after typing.
        settings::SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings
                    .editor
                    .cursor_animation
                    .get_or_insert_default()
                    .enabled = Some(false);
            });
        });
    });
    run_command("/model", cx);

    ui::assert_fades_in(cx, |cx| cx.simulate_keystrokes("right"));
    ui::let_real_time_animations_finish(cx);
    ui::assert_stands_still(cx);
    assert_eq!(provider(&view, cx), Some("Anthropic"));
}

#[gpui::test]
async fn typing_filters_and_arrows_change_the_provider(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);

    cx.simulate_keystrokes("right");
    assert_eq!(provider(&view, cx), Some("Anthropic"));
    assert_eq!(listed(&view, cx), [OPUS, SONNET]);
    cx.simulate_keystrokes("right");
    assert_eq!(listed(&view, cx), [CODEX]);
    cx.simulate_keystrokes("left left");
    assert_eq!(provider(&view, cx), None);
    cx.simulate_keystrokes("end");
    assert_eq!(selected(&view, cx), KIMI);
    cx.simulate_keystrokes("home down");
    assert_eq!(selected(&view, cx), SONNET);

    cx.simulate_input("kimi");
    cx.run_until_parked();
    assert_eq!(listed(&view, cx), [KIMI]);
    cx.simulate_keystrokes("left");
    cx.simulate_input("z");
    cx.run_until_parked();
    assert_eq!(provider(&view, cx), None, "the arrow moved the caret");
    read_hub(&view, cx, |hub, cx| assert_eq!(hub.query(cx), "kimzi"));

    click("model-hub-provider-OpenCode Go", cx);
    assert_eq!(provider(&view, cx), Some("OpenCode Go"));
}

#[gpui::test]
async fn enter_switches_the_main_model_and_saves_the_default_role(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    cx.simulate_input("opus");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert!(!is_open(&view, cx));
    assert!(composer_is_focused(&view, cx));
    assert_eq!(switched_models(&launcher), [json!(OPUS)]);
    assert_eq!(
        cli.saved_roles(),
        [json!({"default": OPUS, "task": format!("{SONNET}:low")})]
    );
}

#[gpui::test]
async fn a_choice_keeps_what_was_changed_elsewhere(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    *cli.roles.lock() = json!({"default": SONNET, "task": CODEX, "smol": KIMI});
    run_command("/model", cx);
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(
        selected(&view, cx),
        CODEX,
        "the card shows what omp's settings say now"
    );

    // Another session saves a model while the card is open.
    *cli.roles.lock() = json!({"default": SONNET, "task": CODEX, "smol": KIMI, "slow": OPUS});
    cx.simulate_keystrokes("tab");
    cx.simulate_input("opus");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        cli.saved_roles(),
        [json!({"default": OPUS, "task": CODEX, "smol": KIMI, "slow": OPUS})]
    );
}

#[gpui::test]
async fn nothing_is_saved_over_settings_that_cannot_be_read(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    *cli.fails_to_read.lock() = true;
    cx.simulate_input("opus");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(cli.saved_roles(), Vec::<Value>::new());
    view.read_with(cx, |view, cx| {
        let error = view.thread.read(cx).omp.error.clone().unwrap_or_default();
        assert!(error.contains("the settings are locked"), "{error}");
    });
}

#[gpui::test]
async fn the_subagents_tab_writes_only_the_task_role(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    cx.simulate_input("opus");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert!(!is_open(&view, cx));
    assert!(switched_models(&launcher).is_empty());
    assert_eq!(
        cli.saved_roles(),
        [json!({"default": SONNET, "task": format!("{OPUS}:low")})]
    );
}

#[gpui::test]
async fn subagents_can_follow_the_main_model_again(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    cx.simulate_keystrokes("tab");
    assert_eq!(listed(&view, cx), ["inherit", OPUS, SONNET, CODEX, KIMI]);
    assert_eq!(selected(&view, cx), SONNET);
    cx.simulate_keystrokes("home enter");
    cx.run_until_parked();

    assert!(!is_open(&view, cx));
    assert_eq!(
        cli.saved_roles(),
        [json!({"default": SONNET, "task": "@default:low"})]
    );

    run_command("/model", cx);
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(selected(&view, cx), "inherit");
    assert!(is_drawn("model-hub-current-inherit", cx));
    assert!(is_drawn("model-hub-effort-low", cx));
}

fn open_subagents(cx: &mut VisualTestContext) {
    run_command("/model", cx);
    click("model-hub-tab-subagents", cx);
}

fn choose_effort(current: &'static str, entry: &'static str, cx: &mut VisualTestContext) {
    click(current, cx);
    draw_next_frames(cx);
    click(entry, cx);
}

#[gpui::test]
async fn a_click_sets_the_effort_of_subagents_and_keeps_their_model(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    {
        let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
        run_command("/model", cx);
        assert!(!is_drawn("model-hub-effort-low", cx), "the main tab");
        click("model-hub-tab-subagents", cx);
        choose_effort("model-hub-effort-low", "MENU_ITEM-high", cx);

        assert!(is_open(&view, cx));
        assert!(is_drawn("model-hub-effort-high", cx));
        assert_eq!(
            cli.saved_roles(),
            [json!({"default": SONNET, "task": format!("{SONNET}:high")})]
        );
        assert!(switched_models(&launcher).is_empty());
    }

    let launcher = omp_agent();
    let (_view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    open_subagents(cx);
    assert!(is_drawn("model-hub-effort-high", cx), "a new session");
    choose_effort("model-hub-effort-high", "MENU_ITEM-Agent's default", cx);
    assert_eq!(
        cli.saved_roles().last(),
        Some(&json!({"default": SONNET, "task": SONNET}))
    );
    assert!(is_drawn("model-hub-effort-Agent's default", cx));
}

#[gpui::test]
async fn the_keyboard_sets_the_effort_of_subagents(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    cx.simulate_keystrokes("tab");
    draw_next_frames(cx);
    cx.simulate_keystrokes("cmd-e");
    draw_next_frames(cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(is_open(&view, cx), "escape closes only the menu");
    assert!(cli.saved_roles().is_empty());

    cx.simulate_keystrokes("cmd-e");
    draw_next_frames(cx);
    cx.simulate_keystrokes("end up enter");
    cx.run_until_parked();
    assert!(is_open(&view, cx));
    assert_eq!(
        cli.saved_roles(),
        [json!({"default": SONNET, "task": format!("{SONNET}:medium")})]
    );
}

#[gpui::test]
async fn only_the_efforts_of_the_model_are_offered(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    *cli.roles.lock() = json!({"default": SONNET, "task": OPUS});
    let (_view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    open_subagents(cx);
    click("model-hub-effort-Agent's default", cx);
    draw_next_frames(cx);
    for entry in ["MENU_ITEM-Off", "MENU_ITEM-Auto", "MENU_ITEM-max"] {
        assert!(is_drawn(entry, cx), "{entry}");
    }
    assert!(!is_drawn("MENU_ITEM-medium", cx));
    cx.simulate_keystrokes("escape escape");
    cx.run_until_parked();

    *cli.roles.lock() = json!({"default": SONNET, "task": KIMI});
    open_subagents(cx);
    assert!(!is_drawn("model-hub-effort-Agent's default", cx));
}

#[gpui::test]
async fn subagents_that_follow_the_main_model_can_have_their_own_effort(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    *cli.roles.lock() = json!({"default": format!("{OPUS}:low")});
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    open_subagents(cx);
    choose_effort("model-hub-effort-Agent's default", "MENU_ITEM-max", cx);
    assert_eq!(
        cli.saved_roles(),
        [json!({"default": format!("{OPUS}:low"), "task": "@default:max"})]
    );
    assert_eq!(selected(&view, cx), "inherit");

    cx.simulate_input("sonnet");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        cli.saved_roles().last(),
        Some(&json!({"default": format!("{OPUS}:low"), "task": format!("{SONNET}:max")}))
    );
}

#[gpui::test]
async fn no_effort_is_offered_without_a_main_model_to_follow(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    *cli.roles.lock() = json!({});
    let (_view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    open_subagents(cx);
    assert!(is_drawn("model-hub-effort-needs-main-model", cx));
    assert!(!is_drawn("model-hub-effort-Agent's default", cx));
}

#[gpui::test]
async fn an_effort_that_cannot_be_saved_is_reported(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    *cli.fails_to_write.lock() = true;
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    open_subagents(cx);
    choose_effort("model-hub-effort-low", "MENU_ITEM-high", cx);

    assert!(is_drawn("model-hub-error", cx));
    assert!(is_drawn("model-hub-effort-low", cx), "what omp keeps");
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.thread.read(cx).omp.error.as_deref(),
            Some("Could not save modelRoles: the settings are read-only")
        );
    });
}

#[gpui::test]
async fn agents_with_their_own_model_lead_to_the_task_agents_tab(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    assert!(!is_drawn("model-hub-agents-apart", cx));
    click("model-hub-tab-subagents", cx);
    assert!(is_drawn("model-hub-agents-apart", cx));
    click("model-hub-task-agents", cx);

    assert!(!is_open(&view, cx));
    view.read_with(cx, |view, cx| {
        assert_eq!(view.composer_area.read(cx).omp_tab, Some(OmpTab::Agents));
    });
}

#[gpui::test]
async fn escape_keeps_the_draft_and_returns_the_focus(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    cx.simulate_input("draft");
    crate::thread_view::composer_tests::press_composer_menu(cx, "Models…");
    draw_next_frames(cx);
    assert!(is_open(&view, cx));
    cx.simulate_input("op");
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    assert!(!is_open(&view, cx));
    assert_eq!(composer_text(&view, cx), "draft");
    assert!(composer_is_focused(&view, cx));
    assert!(cli.saved_roles().is_empty());
}

#[gpui::test]
async fn a_model_command_with_arguments_goes_to_omp(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for command in ["/model opus", "/switch"] {
        let launcher = omp_agent();
        let cli = HubCli::new(Some(listing()));
        let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
        run_command(command, cx);

        assert!(!is_open(&view, cx));
        assert_eq!(prompt_texts(&launcher), [command]);
    }
}

#[gpui::test]
async fn a_failed_listing_shows_the_sessions_models_and_says_why(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(None);
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);

    assert_eq!(listed(&view, cx), [SONNET, OPUS, CODEX, KIMI]);
    assert!(is_drawn("model-hub-error", cx));
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.thread.read(cx).omp.catalog_error.as_deref(),
            Some("Could not list omp's models: unknown command models")
        );
    });
}

#[gpui::test]
async fn a_long_problem_stays_in_the_hub_at_every_width(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(None);
    let (_view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    for width in [560., 720., 1512.] {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        draw_next_frames(cx);
        let problem = cx
            .debug_bounds("model-hub-error")
            .expect("the problem is shown");
        assert!(
            problem.left() >= px(0.) && problem.right() <= px(width),
            "cut off at {width}: {problem:?}"
        );
    }
}

fn mini_max_listing() -> Value {
    json!({"models": [{
        "selector": "opencode-go/minimax-m3.1-flash",
        "name": "MiniMax M3.1 Flash",
        "kind": "chat",
        "contextWindow": 1_000_000,
        "maxTokens": 128_000,
        "reasoning": true,
        "input": ["text"],
        "cost": {"input": 0.15, "output": 0.3},
        "thinking": ["low"],
    }]})
}

fn assert_price_and_name(cx: &mut VisualTestContext, at: &str) {
    let hub = cx.debug_bounds("model-hub").expect("the card is drawn");
    let row = cx
        .debug_bounds("model-hub-model-opencode-go/minimax-m3.1-flash")
        .expect("the model row is drawn");
    let (price, name_width) = cx.update(|window, cx| {
        let scale = f64::from(window.scale_factor());
        let mut price = None;
        let mut name_width = None;
        for node in window.read_accessibility_tree(cx) {
            let Some(text) = node.value() else {
                continue;
            };
            let Some(bounds) = node.bounds() else {
                continue;
            };
            if text == "MiniMax M3.1 Flash" {
                name_width = Some(px(((bounds.x1 - bounds.x0) / scale) as f32));
            }
            if text.starts_with('$') && text.contains(" / $") {
                price = Some((
                    px((bounds.x0 / scale) as f32),
                    px((bounds.x1 / scale) as f32),
                ));
            }
        }
        (price, name_width)
    });
    let (price_left, price_right) = price.expect("the model row shows its price");
    let name_width = name_width.expect("the model row shows its name");
    let content_right = row.right() - px(8.);
    assert!(
        price_left >= row.left() + px(8.) && price_right <= content_right,
        "the price is cut off {at}: {price_left:?}..{price_right:?} in {row:?}"
    );
    assert!(
        price_right <= hub.right() - px(14.),
        "the price leaves the card {at}: {price_left:?}..{price_right:?} in {hub:?}"
    );
    assert!(
        name_width >= px(96.),
        "the name is not recognisable {at}: {name_width:?}"
    );
}

#[gpui::test]
async fn the_in_out_prices_stay_in_the_hub_at_a_narrow_width(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(mini_max_listing()));
    let (_view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    for width in [360., 440., 517.] {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        draw_next_frames(cx);
        assert_price_and_name(cx, &format!("at {width}"));
    }
}

#[gpui::test]
async fn the_in_out_prices_stay_whole_in_a_narrow_conversation_in_a_wide_window(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(mini_max_listing()));
    let (_view, cx) = open_sized(
        Harness::Omp,
        &launcher,
        &cli,
        &app_state,
        cx,
        Some(px(360.)),
    );
    run_command("/model", cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    draw_next_frames(cx);
    assert_price_and_name(cx, "in a 1200 px window with a 360 px conversation");
}

#[gpui::test]
async fn other_choosers_open_from_their_commands(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    let tab = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.composer_area.read(cx).omp_tab)
    };

    run_command("/agents", cx);
    assert_eq!(tab(&view, cx), Some(OmpTab::Agents));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    run_command("/extensions", cx);
    assert_eq!(tab(&view, cx), Some(OmpTab::Extensions));
    assert!(prompt_texts(&launcher).is_empty());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    run_command("/effort", cx);
    draw_next_frames(cx);
    assert!(is_drawn("MENU_ITEM-low", cx));
    assert!(prompt_texts(&launcher).is_empty());
    assert_eq!(composer_text(&view, cx), "");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    run_command("/tree", cx);
    assert_eq!(tab(&view, cx), Some(OmpTab::Tree));
    assert!(!has_messages(&view, cx));
}

#[gpui::test]
async fn the_model_command_of_another_agent_opens_its_model_menu(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(&[]);
    let cli = HubCli::new(None);
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    draw_next_frames(cx);

    assert!(is_drawn("model-choice-anthropic/claude-opus-5", cx));
    assert!(!is_open(&view, cx));
    assert!(prompt_texts(&launcher).is_empty());
    assert_eq!(composer_text(&view, cx), "");
}

#[gpui::test]
async fn an_agents_own_model_command_with_a_value_is_sent_to_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(&["model"]);
    let cli = HubCli::new(None);
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &cli, &app_state, cx);
    run_command("/model opus", cx);

    assert_eq!(prompt_texts(&launcher), ["/model opus"]);
}

#[test]
fn omps_model_list_is_read_with_unknown_and_missing_keys() {
    let models = parse_models(
        &json!({"models": [
            {"provider": "anthropic", "id": "claude-bare", "surprise": {"nested": true}},
            {"selector": "openai/gpt", "name": "GPT", "kind": "chat", "contextWindow": 200_000,
             "maxTokens": null, "reasoning": false, "input": ["text"],
             "cost": {"input": 0.2, "output": 1.2}},
            {"selector": "opencode-go/free", "pricingStatus": "unknown",
             "cost": {"input": 0, "output": 0}},
            {"selector": "openai/painter", "kind": "image"},
            {"selector": "openrouter/other"},
            {"name": "no selector"},
        ]})
        .to_string(),
    )
    .expect("a list");

    let selectors = models
        .iter()
        .map(|model| model.selector.as_ref())
        .collect::<Vec<_>>();
    assert_eq!(
        selectors,
        ["anthropic/claude-bare", "openai/gpt", "opencode-go/free"]
    );
    assert_eq!(models[0].name.as_ref(), "claude-bare");
    assert_eq!(models[0].provider, "Anthropic");
    assert_eq!(models[0].context_window, None);
    assert_eq!(models[0].input_price, None);
    assert_eq!(models[1].context_window, Some(200_000));
    assert_eq!(models[1].max_tokens, None);
    assert_eq!(models[1].vision, Some(false));
    assert_eq!(models[1].output_price, Some(1.2));
    assert_eq!(models[2].input_price, None);
    assert!(parse_models("{}").is_err());
    assert!(parse_models("not json").is_err());
}

#[gpui::test]
async fn an_effort_above_the_threads_says_that_omp_caps_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    *cli.roles.lock() = json!({"default": SONNET, "task": format!("{OPUS}:low")});
    *cli.caps_at_parent.lock() = true;
    let (_view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    open_subagents(cx);
    assert!(
        !is_drawn("model-hub-effort-capped", cx),
        "below the thread's"
    );
    choose_effort("model-hub-effort-low", "MENU_ITEM-max", cx);
    assert!(is_drawn("model-hub-effort-capped", cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    *cli.caps_at_parent.lock() = false;
    open_subagents(cx);
    assert!(is_drawn("model-hub-effort-max", cx));
    assert!(!is_drawn("model-hub-effort-capped", cx), "the cap is off");
}

#[gpui::test]
async fn model_roles_name_the_main_model_that_subagents_follow(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    *cli.roles.lock() = json!({"default": SONNET, "task": "@default:high"});
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    view.update(cx, |view, cx| {
        view.composer_area
            .update(cx, |area, cx| area.open_omp_tab(OmpTab::Roles, cx))
    });
    cx.run_until_parked();

    assert!(is_drawn("omp-role-task-follows-main", cx));
}

#[gpui::test]
async fn a_model_the_provider_rejects_cannot_be_chosen_in_the_card(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    cx.update(|cx| {
        crate::thread::omp::unavailable::mark_rejected(
            cx,
            OPUS.into(),
            "HTTP 400: Model claude-opus-5 isn't included in Anthropic".into(),
        )
    });
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    draw(cx);

    let opus_row = cx
        .debug_bounds("model-hub-model-anthropic/claude-opus-5")
        .expect("the card lists the refused model");
    let kimi_row = cx
        .debug_bounds("model-hub-model-opencode-go/kimi-k2")
        .expect("the card lists a working model");
    assert!(
        kimi_row.origin.y < opus_row.origin.y,
        "the refused model stands below the models that work"
    );
    assert!(
        cx.debug_bounds(
            "model-hub-detail-anthropic/claude-opus-5: · not available — \
             HTTP 400: Model claude-opus-5 isn't included in Anthropic"
        )
        .is_some(),
        "its row says it is not available, with the provider's reason"
    );

    click("model-hub-model-anthropic/claude-opus-5", cx);
    assert!(
        is_open(&view, cx),
        "choosing it by click keeps the card open"
    );
    assert!(switched_models(&launcher).is_empty());
    assert!(cli.saved_roles().is_empty());

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(is_open(&view, cx), "Enter on it keeps the card open");
    assert!(switched_models(&launcher).is_empty());
    assert!(cli.saved_roles().is_empty());

    cx.simulate_input("opus");
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds("model-hub-model-anthropic/claude-opus-5")
            .is_some(),
        "the search leaves the refused model's row"
    );
    assert_eq!(
        listed(&view, cx),
        [SONNET, OPUS],
        "the search keeps both rows, the refused one last"
    );
    assert_eq!(
        selected(&view, cx),
        SONNET,
        "the search selects a row that can be chosen"
    );
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_eq!(selected(&view, cx), OPUS);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        is_open(&view, cx),
        "Enter in the search keeps the card open"
    );
    assert!(switched_models(&launcher).is_empty());
    assert!(cli.saved_roles().is_empty());

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_open(&view, cx));
}

#[gpui::test]
async fn the_card_shows_each_models_own_facts_when_a_refused_one_moves(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing_with_distinct_facts()));
    cx.update(|cx| {
        crate::thread::omp::unavailable::mark_rejected(
            cx,
            OPUS.into(),
            "HTTP 400: Model claude-opus-5 isn't included in Anthropic".into(),
        )
    });
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    draw(cx);

    // The session is on Sonnet, so the refused Opus stands behind it; Sonnet
    // is selected and its own facts — not the ones at its old position — show.
    assert_eq!(selected(&view, cx), SONNET);
    let details = read_hub(&view, cx, |hub, _| hub.details());
    assert!(
        details.contains("500K context"),
        "Sonnet's context is shown: {details}"
    );
    assert!(
        details.contains("$3 in, $15 out"),
        "Sonnet's prices are shown: {details}"
    );
    assert!(
        details.contains("vision"),
        "Sonnet's image input is shown: {details}"
    );
    assert!(
        !details.contains("2M context") && !details.contains("$10 in, $30 out"),
        "Opus's facts are not shown for Sonnet: {details}"
    );
    assert_eq!(
        read_hub(&view, cx, |hub, _| hub
            .catalog_model_for(OPUS)
            .map(|model| model.context_window)),
        Some(Some(2_000_000)),
        "Opus keeps its own facts"
    );
    assert_eq!(
        read_hub(&view, cx, |hub, _| hub
            .catalog_model_for(SONNET)
            .map(|model| model.context_window)),
        Some(Some(500_000)),
        "Sonnet keeps its own facts"
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_open(&view, cx));
}

#[gpui::test]
async fn a_search_that_only_finds_a_refused_model_cannot_choose_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    cx.update(|cx| {
        crate::thread::omp::unavailable::mark_rejected(
            cx,
            KIMI.into(),
            "HTTP 400: Model kimi-k2 isn't included in OpenCode Go".into(),
        )
    });
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    draw(cx);

    cx.simulate_input("kimi");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(listed(&view, cx), [KIMI], "only the refused model matches");
    assert_eq!(
        selected(&view, cx),
        KIMI,
        "Enter would target the refused row"
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(is_open(&view, cx), "Enter on it keeps the card open");
    assert!(switched_models(&launcher).is_empty());
    assert!(cli.saved_roles().is_empty());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_open(&view, cx), "Escape still closes the card");
}

#[gpui::test]
async fn the_subagents_tab_puts_a_refused_main_model_last(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = omp_agent();
    let cli = HubCli::new(Some(listing()));
    *cli.roles.lock() = json!({"default": SONNET, "task": format!("{OPUS}:low")});
    cx.update(|cx| {
        crate::thread::omp::unavailable::mark_rejected(
            cx,
            SONNET.into(),
            "HTTP 400: Model claude-sonnet-5 isn't included in Anthropic".into(),
        )
    });
    let (view, cx) = open(Harness::Omp, &launcher, &cli, &app_state, cx);
    run_command("/model", cx);
    draw(cx);
    assert_eq!(
        listed(&view, cx),
        [OPUS, SONNET, CODEX, KIMI],
        "in the main tab the session's own refused model keeps its place"
    );

    click("model-hub-tab-subagents", cx);
    assert_eq!(
        listed(&view, cx),
        ["inherit", OPUS, CODEX, KIMI, SONNET],
        "for subagents the refused main model is behind the working ones"
    );
    assert_eq!(selected(&view, cx), OPUS);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_open(&view, cx));
}
