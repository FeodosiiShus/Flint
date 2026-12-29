use super::*;

#[gpui::test]
async fn omp_approval_card_shows_the_command_once(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for command in ["git status --short", "npm test", "node --test"] {
        let launcher = Arc::new(FakeLauncher::new(
            move |message: &Value, agent: &FakeAgentHandle| {
                let id = &message["id"];
                match method(message) {
                    Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                    Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                    Some("session/prompt") => {
                        let title = format!("$ {command}");
                        let call = json!({
                            "toolCallId": "bash",
                            "title": title.as_str(),
                            "kind": "execute",
                            "status": "pending",
                            "rawInput": {"command": command},
                            "content": [{
                                "type": "content",
                                "content": {"type": "text", "text": title.as_str()}
                            }],
                        });
                        let mut update = call.clone();
                        update["sessionUpdate"] = "tool_call".into();
                        update["name"] = "bash".into();
                        agent.update("session-1", update);
                        agent.ask(
                            "ask-1",
                            "session/request_permission",
                            json!({
                                "sessionId": "session-1",
                                "toolCall": call,
                                "options": [
                                    {"optionId": "yes", "name": "Allow once", "kind": "allow_once"},
                                    {"optionId": "no", "name": "Reject", "kind": "reject_once"}
                                ]
                            }),
                        );
                    }
                    _ => {}
                }
            },
        ));
        let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
        ask_before_commands(&view, cx);
        cx.simulate_input("go");
        cx.simulate_keystrokes("enter");
        draw(cx);
        draw(cx);
        assert_bounds(cx, "permission-option-0-0");
        let shown = cx.debug_bounds_with_prefix("command-text").len()
            + cx.debug_bounds_with_prefix("output-text").len();
        assert_eq!(
            shown, 1,
            "{command}: the approval card shows the command once"
        );
    }
}
