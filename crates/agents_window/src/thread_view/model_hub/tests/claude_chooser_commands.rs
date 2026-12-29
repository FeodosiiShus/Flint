use super::*;

const CLAUDE_SESSION: &str = include_str!("../../../thread/fixtures/claude_session.json");

fn claude_code_agent(commands: &'static [&'static str]) -> Arc<FakeLauncher> {
    let fixture: Value = serde_json::from_str(CLAUDE_SESSION).expect("the fixture is JSON");
    let initialize = fixture["initialize"].clone();
    let session = fixture["session/new"].clone();
    let options = Mutex::new(session["configOptions"].clone());
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, initialize.clone()),
            Some("session/new") => {
                agent.respond(id, session.clone());
                let available = commands
                    .iter()
                    .map(|name| json!({"name": name, "description": name}))
                    .collect::<Vec<_>>();
                agent.update(
                    "session-1",
                    json!({
                        "sessionUpdate": "available_commands_update",
                        "availableCommands": available,
                    }),
                );
            }
            Some("session/prompt") => {
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
            Some("session/set_config_option") => {
                let mut options = options.lock();
                if let Some(option) = options.as_array_mut().and_then(|options| {
                    options
                        .iter_mut()
                        .find(|option| option["id"] == message["params"]["configId"])
                }) {
                    option["currentValue"] = message["params"]["value"].clone();
                }
                agent.respond(id, json!({"configOptions": options.clone()}));
            }
            _ => {}
        }
    }))
}

#[gpui::test]
async fn model_without_a_value_opens_the_model_menu_in_claude_code(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for command in ["/model", "/model  "] {
        let launcher = claude_code_agent(&["model", "effort"]);
        let cli = HubCli::new(None);
        let (view, cx) = open(Harness::ClaudeCode, &launcher, &cli, &app_state, cx);
        run_command(command, cx);
        draw_next_frames(cx);

        assert!(
            is_drawn("model-choice-opus", cx),
            "{command} opens Flint's model menu"
        );
        assert!(is_drawn("model-choice-sonnet", cx));
        assert!(
            !is_drawn("MENU_ITEM-High", cx),
            "{command} opens only the model menu"
        );
        assert!(!is_open(&view, cx));
        assert!(
            prompt_texts(&launcher).is_empty(),
            "{command} does not reach Claude Code"
        );
        assert_eq!(composer_text(&view, cx), "");
    }
}

#[gpui::test]
async fn effort_without_a_value_opens_the_effort_menu_in_claude_code(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for command in ["/effort", "/effort  "] {
        let launcher = claude_code_agent(&["model", "effort"]);
        let cli = HubCli::new(None);
        let (view, cx) = open(Harness::ClaudeCode, &launcher, &cli, &app_state, cx);
        run_command(command, cx);
        draw_next_frames(cx);

        assert!(
            is_drawn("MENU_ITEM-High", cx),
            "{command} opens Flint's effort menu"
        );
        assert!(is_drawn("MENU_ITEM-Max", cx));
        assert!(
            !is_drawn("model-choice-opus", cx),
            "{command} opens only the effort menu"
        );
        assert!(
            prompt_texts(&launcher).is_empty(),
            "{command} does not reach Claude Code"
        );
        assert_eq!(composer_text(&view, cx), "");
    }
}

#[gpui::test]
async fn model_and_effort_with_a_value_still_go_to_claude_code(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for (command, menu_entry) in [
        ("/model opus", "model-choice-opus"),
        ("/effort high", "MENU_ITEM-High"),
    ] {
        let launcher = claude_code_agent(&["model", "effort"]);
        let cli = HubCli::new(None);
        let (view, cx) = open(Harness::ClaudeCode, &launcher, &cli, &app_state, cx);
        run_command(command, cx);
        draw_next_frames(cx);

        assert_eq!(prompt_texts(&launcher), [command]);
        assert!(!is_drawn(menu_entry, cx), "{command} opens no menu");
        assert_eq!(composer_text(&view, cx), "");
    }
}
