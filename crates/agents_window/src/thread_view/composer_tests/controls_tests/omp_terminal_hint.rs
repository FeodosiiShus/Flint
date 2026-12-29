use super::*;

fn terminal_hint_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "loadSession": true,
                    "sessionCapabilities": {"fork": {}, "close": {}}}}),
            ),
            Some("session/new") => agent.respond(
                id,
                json!({"sessionId": "session-1", "configOptions": omp_models()}),
            ),
            Some("session/fork") => agent.respond(
                id,
                json!({"sessionId": "session-fork", "configOptions": omp_models()}),
            ),
            Some("session/load") => agent.respond(id, json!({"configOptions": omp_models()})),
            Some("session/close") => agent.respond(id, json!({})),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            Some(name) if name.starts_with("_omp/") => agent.respond(id, json!({})),
            _ => {}
        }
    }))
}

fn flint_clear_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => {
                agent.respond(
                    id,
                    json!({"sessionId": "session-1", "configOptions": omp_models()}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "available_commands_update", "availableCommands": [
                        {"name": "flint-clear", "description": "clear"}]}),
                );
            }
            Some("session/close") => agent.respond(id, json!({})),
            Some("session/prompt") => {
                let text = message["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or_default();
                if let Some(rest) = text.strip_prefix("/flint-clear ")
                    && let Ok(arguments) = serde_json::from_str::<Value>(rest)
                    && let Some(out) = arguments.get("out").and_then(Value::as_str)
                {
                    assert!(std::fs::write(out, json!({"dropped": 0}).to_string()).is_ok());
                }
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
            _ => {}
        }
    }))
}

fn send_terminal_hint_command(cx: &mut VisualTestContext, command: &str) {
    cx.simulate_input(command);
    cx.simulate_keystrokes("escape enter");
    cx.run_until_parked();
}

#[gpui::test]
async fn the_terminal_hint_goes_away_with_the_next_message(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = terminal_hint_agent();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);

    send_terminal_hint_command(cx, "/settings");
    draw(cx);
    assert_bounds(cx, "omp-open-terminal");

    cx.simulate_input("carry on");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "omp-open-terminal"));
    view.read_with(cx, |view, cx| {
        assert_eq!(view.thread.read(cx).omp.wants_terminal, None);
    });
    assert_eq!(
        prompts(&launcher)
            .last()
            .and_then(|prompt| prompt[0]["text"].as_str()),
        Some("carry on")
    );
}

#[gpui::test]
async fn the_terminal_hint_does_not_carry_into_clear_new_or_fork(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for command in ["/clear", "/new", "/fork"] {
        let launcher = terminal_hint_agent();
        let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);

        send_terminal_hint_command(cx, "/settings");
        draw(cx);
        assert_bounds(cx, "omp-open-terminal");

        send_terminal_hint_command(cx, command);
        draw(cx);
        view.read_with(cx, |view, cx| {
            assert_eq!(view.thread.read(cx).omp.wants_terminal, None, "{command}");
        });
        assert!(!has_bounds(cx, "omp-open-terminal"), "{command}");
        if command == "/fork" {
            assert_eq!(requests(&launcher, "session/fork").len(), 1, "{command}");
        } else {
            assert_eq!(requests(&launcher, "session/new").len(), 2, "{command}");
        }
    }
}

#[gpui::test]
async fn the_terminal_hint_goes_away_when_omps_clear_empties_the_context(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = flint_clear_agent();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);

    send_terminal_hint_command(cx, "/settings");
    draw(cx);
    assert_bounds(cx, "omp-open-terminal");

    send_terminal_hint_command(cx, "/clear");
    draw(cx);
    assert!(!has_bounds(cx, "omp-open-terminal"));
    view.read_with(cx, |view, cx| {
        assert_eq!(view.thread.read(cx).omp.wants_terminal, None);
    });
    assert!(
        notices(&view, cx)
            .iter()
            .any(|text| text.contains("Context reset")),
        "omp cleared the context"
    );
}

#[gpui::test]
async fn the_terminal_notice_names_the_plus_menu(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = terminal_hint_agent();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);

    send_terminal_hint_command(cx, "/settings");
    let notice = notices(&view, cx)
        .into_iter()
        .find(|text| text.contains("/settings runs only in omp's own terminal"))
        .expect("the terminal-only command explains itself");
    assert!(notice.contains("More omp commands"), "{notice}");
    assert!(notice.contains("+ menu"), "{notice}");
    assert!(!notice.contains('⋯'), "{notice}");

    open_composer_menu(cx);
    draw(cx);
    open_more_commands(cx);
    assert_bounds(cx, "MENU_ITEM-Continue in omp's terminal…");
    cx.simulate_keystrokes("escape");
    draw(cx);
}

fn assert_omp_terminal_hint_apart(
    cx: &mut VisualTestContext,
    button_selector: &str,
    edits_width: gpui::Pixels,
    width: f32,
) {
    let composer = assert_bounds(cx, "thread-composer");
    let edits = assert_bounds(cx, "thread-edits-header");
    let button = assert_bounds(cx, button_selector);
    assert_eq!(
        edits.size.width, edits_width,
        "the changed lines stay whole at {width}: {edits:?}"
    );
    assert!(
        edits.right() + px(8.) <= button.left(),
        "the button touches the changed lines at {width}: {edits:?} and {button:?}"
    );
    assert!(
        button.left() >= composer.left() && button.right() <= composer.right(),
        "cut off at {width}: {button:?} in {composer:?}"
    );
}

#[gpui::test]
async fn the_terminal_hint_keeps_the_changed_lines_counter_apart(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, view, cx) = open_omp(&app_state, cx);
    send_terminal_hint_command(cx, "/settings");
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.set_changed_texts(&[("/code/app/a.rs", None, "one\ntwo\n")], cx);
        });
    });
    cx.run_until_parked();

    cx.simulate_resize(gpui::size(px(1512.), px(800.)));
    settle_motion(cx);
    draw(cx);
    let edits_width = assert_bounds(cx, "thread-edits-header").size.width;
    for width in [560., 440.] {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        settle_motion(cx);
        draw(cx);
        assert_omp_terminal_hint_apart(cx, "omp-open-terminal", edits_width, width);
    }

    click_at(cx, "omp-open-terminal");
    for width in [560., 440.] {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        settle_motion(cx);
        draw(cx);
        assert_omp_terminal_hint_apart(cx, "omp-pick-up", edits_width, width);
    }
}
