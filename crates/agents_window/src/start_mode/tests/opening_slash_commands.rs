use super::*;

use crate::{
    tests::window::{echo_agent, painted, sent_prompts},
    thread::{NoticeKind, ThreadEntry},
};

async fn start_with_opening_message(
    harness: Harness,
    launcher: Arc<FakeLauncher>,
    message: &str,
    app_state: Arc<workspace::AppState>,
    cx: &mut TestAppContext,
) -> (Entity<AgentsWindow>, VisualTestContext) {
    let (view, mut cx) = open_start_page(harness, launcher, &[], app_state, cx).await;
    click("start-session-card", &mut cx);
    cx.simulate_input(message);
    click("start-agent-session", &mut cx);
    cx.run_until_parked();
    (view, cx)
}

fn info_notice_containing(
    view: &Entity<AgentsWindow>,
    cx: &mut VisualTestContext,
    expected: &str,
) -> (usize, String) {
    view.read_with(cx, |view, cx| {
        let session = view.active_session().expect("a session is started");
        let thread = session.thread.read(cx);
        thread
            .entries
            .iter()
            .enumerate()
            .find_map(|(index, entry)| match entry {
                ThreadEntry::Notice {
                    text,
                    kind: NoticeKind::Info,
                } if text.contains(expected) => Some((index, text.to_string())),
                _ => None,
            })
            .unwrap_or_else(|| panic!("the notice with {expected:?} is in the timeline"))
    })
}

#[gpui::test]
async fn kiro_session_id_as_the_first_message_returns_the_session_id(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = echo_agent();
    let (view, mut cx) = start_with_opening_message(
        Harness::KiroCli,
        launcher.clone(),
        "/session-id",
        app_state,
        cx,
    )
    .await;

    let prompts = sent_prompts(&launcher);
    assert!(
        prompts.is_empty(),
        "/session-id was sent to the model: {prompts:?}"
    );
    let (notice_index, notice) = info_notice_containing(&view, &mut cx, "Session id: session-1");
    assert_eq!(notice, "Session id: session-1");
    assert!(
        painted(&mut cx, &format!("notice-text-{notice_index}")),
        "the notice is drawn"
    );
    view.read_with(&cx, |view, cx| {
        let session = view.active_session().expect("a session is started");
        let thread = session.thread.read(cx);
        assert!(
            !thread
                .entries
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::Assistant { .. })),
            "the model did not answer the command"
        );
    });
}

#[gpui::test]
async fn kiro_help_as_the_first_message_lists_the_commands(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = echo_agent();
    let (view, mut cx) =
        start_with_opening_message(Harness::KiroCli, launcher.clone(), "/help", app_state, cx)
            .await;

    let prompts = sent_prompts(&launcher);
    assert!(
        prompts.is_empty(),
        "/help was sent to the model: {prompts:?}"
    );
    let (notice_index, notice) = info_notice_containing(&view, &mut cx, "/help");
    assert!(
        notice.lines().any(|line| line.contains("/session-id")),
        "the command list names /session-id: {notice}"
    );
    assert!(
        notice
            .lines()
            .any(|line| line.contains("Show available commands")),
        "the command list describes /help: {notice}"
    );
    assert!(
        notice.lines().count() > 10,
        "the command list has the commands: {notice}"
    );
    assert!(
        painted(&mut cx, &format!("notice-text-{notice_index}")),
        "the command list is drawn"
    );
    view.read_with(&cx, |view, cx| {
        let session = view.active_session().expect("a session is started");
        let thread = session.thread.read(cx);
        assert!(
            !thread
                .entries
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::Assistant { .. })),
            "the model did not introduce itself"
        );
    });
}

#[gpui::test]
async fn omp_goal_as_the_first_message_offers_the_terminal(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = echo_agent();
    let message = "/goal All tests in tests/cart pass and the README describes the discount rules";
    let (view, mut cx) =
        start_with_opening_message(Harness::Omp, launcher.clone(), message, app_state, cx).await;

    let prompts = sent_prompts(&launcher);
    assert!(
        prompts.is_empty(),
        "/goal was sent to the model: {prompts:?}"
    );
    let (notice_index, _) =
        info_notice_containing(&view, &mut cx, "/goal runs only in omp's own terminal");
    assert!(
        painted(&mut cx, &format!("notice-text-{notice_index}")),
        "the notice is drawn"
    );
    assert!(
        painted(&mut cx, "omp-open-terminal"),
        "the button to open omp's terminal is drawn"
    );
    view.read_with(&cx, |view, cx| {
        let session = view.active_session().expect("a session is started");
        let thread = session.thread.read(cx);
        assert_eq!(thread.omp.wants_terminal.as_deref(), Some("goal"));
        assert_eq!(
            thread
                .entries
                .iter()
                .filter(|entry| matches!(
                    entry,
                    ThreadEntry::User { text } if text.as_ref() == message
                ))
                .count(),
            1,
            "the command is shown once"
        );
        assert!(
            !thread
                .entries
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::Assistant { .. })),
            "the model did not answer the command"
        );
    });
}

fn opening_view_options() -> Value {
    json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "opus",
         "options": [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "vibe",
         "options": [{"value": "vibe", "name": "Default"}, {"value": "plan", "name": "Plan"}]},
        {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "low",
         "options": [{"value": "low", "name": "Low"}, {"value": "high", "name": "High"}]},
    ])
}

fn update_config_options(options: Value, message: &Value) -> Value {
    let mut changed = options;
    if let Some(option) = changed.as_array_mut().and_then(|options| {
        options
            .iter_mut()
            .find(|option| option["id"] == message["params"]["configId"])
    }) {
        option["currentValue"] = message["params"]["value"].clone();
    }
    changed
}

fn opening_view_agent() -> Arc<FakeLauncher> {
    let options = opening_view_options();
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(
                id,
                json!({"sessionId": "session-1", "configOptions": options.clone()}),
            ),
            Some("session/set_config_option") => agent.respond(
                id,
                json!({"configOptions": update_config_options(options.clone(), message)}),
            ),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            Some("_omp/extensions") => agent.respond(
                id,
                json!({"extensions": [{"id": "rule-1", "kind": "rule", "name": "Style",
                    "source": {"provider": "cursor", "providerName": "Cursor"}}]}),
            ),
            _ => {}
        }
    }))
}

fn holding_session_agent() -> Arc<FakeLauncher> {
    let options = opening_view_options();
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/set_config_option") => agent.respond(
                id,
                json!({"configOptions": update_config_options(options.clone(), message)}),
            ),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            Some("_omp/extensions") => agent.respond(
                id,
                json!({"extensions": [{"id": "rule-1", "kind": "rule", "name": "Style",
                    "source": {"provider": "cursor", "providerName": "Cursor"}}]}),
            ),
            _ => {}
        }
    }))
}

fn answer_session_new(launcher: &Arc<FakeLauncher>, config_options: Value) {
    let agent = launcher.agent();
    let id = agent
        .received
        .lock()
        .iter()
        .find(|message| method(message) == Some("session/new"))
        .map(|message| message["id"].clone())
        .expect("session/new was requested");
    agent.respond(
        &id,
        json!({"sessionId": "session-1", "configOptions": config_options}),
    );
}

fn send_follow_up(view: &Entity<AgentsWindow>, cx: &mut VisualTestContext, text: &str) {
    let session_view = view.read_with(cx, |view, _| {
        view.active_session()
            .expect("a session is shown")
            .view
            .clone()
    });
    session_view.update_in(cx, |thread_view, window, cx| {
        thread_view
            .composer()
            .update(cx, |editor, cx| editor.set_text(text, window, cx));
        thread_view.composer_area.update(cx, |composer_area, cx| {
            composer_area.send_or_accept_suggestion(window, cx);
        });
    });
    cx.run_until_parked();
}

fn settle_opening_view(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(400));
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
    }
    draw(cx);
}

#[gpui::test]
async fn a_message_queued_behind_an_opening_command_is_sent_after_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = holding_session_agent();
    let (view, mut cx) = start_with_opening_message(
        Harness::KiroCli,
        launcher.clone(),
        "/session-id",
        app_state,
        cx,
    )
    .await;

    send_follow_up(&view, &mut cx, "follow up");
    assert!(
        sent_prompts(&launcher).is_empty(),
        "the follow-up waits for the opening command"
    );

    answer_session_new(&launcher, json!([]));
    cx.run_until_parked();
    assert_eq!(
        sent_prompts(&launcher),
        [json!([{"type": "text", "text": "follow up"}])]
    );
    let (notice_index, notice) = info_notice_containing(&view, &mut cx, "Session id: session-1");
    assert_eq!(notice, "Session id: session-1");
    assert!(painted(&mut cx, &format!("notice-text-{notice_index}")));
}

#[gpui::test]
async fn a_message_queued_behind_an_opening_view_command_is_sent_after_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = holding_session_agent();
    let (view, mut cx) = start_with_opening_message(
        Harness::ClaudeCode,
        launcher.clone(),
        "/model",
        app_state,
        cx,
    )
    .await;

    send_follow_up(&view, &mut cx, "follow up");
    assert!(
        sent_prompts(&launcher).is_empty(),
        "the follow-up waits for the opening view command"
    );

    answer_session_new(&launcher, opening_view_options());
    cx.run_until_parked();
    cx.run_until_parked();
    assert_eq!(
        sent_prompts(&launcher),
        [json!([{"type": "text", "text": "follow up"}])]
    );
    settle_opening_view(&mut cx);
    assert!(
        painted(&mut cx, "model-choice-opus"),
        "the model menu opens before the follow-up is sent"
    );
}

async fn check_omp_view_command(
    command: &str,
    shown: &'static str,
    hidden: Option<&'static str>,
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = holding_session_agent();
    let (view, mut cx) =
        start_with_opening_message(Harness::Omp, launcher.clone(), command, app_state, cx).await;
    let thread = view.read_with(&cx, |view, _| {
        view.active_session()
            .expect("a session is shown")
            .thread
            .clone()
    });
    thread.update(&mut cx, |thread, _| thread.omp.cli = None);
    answer_session_new(&launcher, opening_view_options());
    cx.run_until_parked();
    cx.run_until_parked();

    assert!(
        sent_prompts(&launcher).is_empty(),
        "{command} was sent to the model"
    );
    settle_opening_view(&mut cx);
    assert!(painted(&mut cx, shown), "{command} shows {shown}");
    if let Some(hidden) = hidden {
        assert!(!painted(&mut cx, hidden), "{command} shows {hidden}");
    }
    view.read_with(&cx, |view, cx| {
        let thread = view
            .active_session()
            .expect("a session is started")
            .thread
            .read(cx);
        assert!(
            thread.omp.wants_terminal.is_none(),
            "{command} goes to the terminal"
        );
    });
}

#[gpui::test]
async fn omp_model_from_the_start_page_opens_the_model_hub(cx: &mut TestAppContext) {
    check_omp_view_command("/model", "model-hub", Some("MENU_ITEM-Low"), cx).await;
}

#[gpui::test]
async fn omp_effort_from_the_start_page_opens_the_effort_menu(cx: &mut TestAppContext) {
    check_omp_view_command("/effort", "MENU_ITEM-Low", Some("model-hub"), cx).await;
}

#[gpui::test]
async fn omp_agents_from_the_start_page_opens_the_agents_tab(cx: &mut TestAppContext) {
    check_omp_view_command("/agents", "omp-panel-body", Some("omp-provider-0"), cx).await;
}

#[gpui::test]
async fn omp_extensions_from_the_start_page_opens_the_extensions_tab(cx: &mut TestAppContext) {
    check_omp_view_command("/extensions", "omp-provider-0", None, cx).await;
}

async fn check_claude_view_command(
    command: &str,
    shown: &'static str,
    hidden: &'static str,
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = opening_view_agent();
    let (view, mut cx) = start_with_opening_message(
        Harness::ClaudeCode,
        launcher.clone(),
        command,
        app_state,
        cx,
    )
    .await;

    assert!(
        sent_prompts(&launcher).is_empty(),
        "{command} was sent to the model"
    );
    settle_opening_view(&mut cx);
    assert!(painted(&mut cx, shown), "{command} shows {shown}");
    assert!(!painted(&mut cx, hidden), "{command} shows {hidden}");
    view.read_with(&cx, |view, cx| {
        let thread = view
            .active_session()
            .expect("a session is started")
            .thread
            .read(cx);
        assert!(
            !thread
                .entries
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::Assistant { .. })),
            "{command} was answered by the model"
        );
    });
}

#[gpui::test]
async fn claude_model_from_the_start_page_opens_the_model_menu(cx: &mut TestAppContext) {
    check_claude_view_command("/model", "model-choice-opus", "MENU_ITEM-Low", cx).await;
}

#[gpui::test]
async fn claude_effort_from_the_start_page_opens_the_effort_menu(cx: &mut TestAppContext) {
    check_claude_view_command("/effort", "MENU_ITEM-Low", "model-choice-opus", cx).await;
}

#[gpui::test]
async fn claude_clear_from_the_start_page_starts_a_new_conversation(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = opening_view_agent();
    let (view, cx) = start_with_opening_message(
        Harness::ClaudeCode,
        launcher.clone(),
        "/clear",
        app_state,
        cx,
    )
    .await;
    cx.run_until_parked();

    assert!(
        sent_prompts(&launcher).is_empty(),
        "/clear was sent to the model"
    );
    let sessions = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/new"))
        .count();
    assert_eq!(sessions, 2, "the command starts a new conversation");
    view.read_with(&cx, |view, cx| {
        let thread = view
            .active_session()
            .expect("a session is started")
            .thread
            .read(cx);
        assert!(
            !thread
                .entries
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::User { .. })),
            "the command is not shown as a message"
        );
    });
}

#[gpui::test]
async fn kiro_plan_as_the_first_message_keeps_an_attached_picture(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = opening_view_agent();
    let (view, mut cx) =
        open_start_page(Harness::KiroCli, launcher.clone(), &[], app_state, cx).await;
    click("start-session-card", &mut cx);
    cx.simulate_input("/plan fix this");
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        b"png".to_vec(),
    )));
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    click("start-agent-session", &mut cx);
    cx.run_until_parked();
    cx.run_until_parked();

    let prompts = sent_prompts(&launcher);
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    let blocks = prompts[0].as_array().expect("prompt blocks");
    assert!(
        blocks.iter().any(|block| block["type"] == "image"),
        "the picture goes with /plan: {blocks:?}"
    );
    view.read_with(&cx, |view, cx| {
        let thread = view
            .active_session()
            .expect("a session is started")
            .thread
            .read(cx);
        assert!(
            !thread.entries.iter().any(|entry| matches!(
                entry,
                ThreadEntry::Notice { text, .. }
                    if text.contains("Images do not go with this command")
            )),
            "the picture is not left out"
        );
    });
}
