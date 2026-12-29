use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use gpui::TestAppContext;
use serde_json::{Value, json};

use crate::{
    AGENT_IDLE_TIMEOUT,
    acp::tests::{FakeAgentHandle, FakeLauncher, method},
    harness::Harness,
    saved_sessions_tests::{agent, app, open, restart, row, say},
    sidebar::tests::TestWindow,
    tests::window::add_session,
    thread::ThreadEntry,
    thread_store::ThreadId,
};

const CLAUDE_SESSION: &str = include_str!("../../fixtures/claude_session.json");
const REMOTE_CONTROL_TITLE: &str = "Remote Control connected";
const REMOTE_CONTROL_DESCRIPTION: &str = "Continue this session from claude.ai/code";
const DISCONNECTED_TITLE: &str = "Remote Control disconnected";
const DISCONNECTED_DESCRIPTION: &str = "Control from claude.ai/code ended";
const ERROR_TITLE: &str = "Remote Control failed";
const ERROR_DESCRIPTION: &str = "Could not connect to claude.ai/code";

#[derive(Clone, Copy, Default)]
struct RemoteControlScript {
    on_session_new: bool,
    on_prompt: bool,
    on_load: bool,
    duplicate_on_prompt: bool,
    error_on_prompt: bool,
    error_on_load: bool,
}

fn claude_launcher_with_remote_control(script: RemoteControlScript) -> Arc<FakeLauncher> {
    let fixture: Value = serde_json::from_str(CLAUDE_SESSION).expect("the Claude fixture is JSON");
    let new_session = fixture["session/new"].clone();
    let sessions = Arc::new(AtomicUsize::new(0));
    agent(Harness::ClaudeCode, move |message, agent| {
        match method(message) {
            Some("session/new") => {
                let mut answer = new_session.clone();
                let count = sessions.fetch_add(1, Ordering::Relaxed) + 1;
                if count > 1 {
                    answer["sessionId"] = json!(format!("another-{count}"));
                }
                let session_id = answer["sessionId"].as_str().unwrap_or_default().to_string();
                agent.respond(&message["id"], answer);
                if script.on_session_new {
                    send_remote_control_notice(agent, &session_id);
                }
                true
            }
            Some("session/prompt") => {
                let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
                let text = message["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or_default();
                if text == "another" {
                    send_remote_control_ended_notice(agent, session_id);
                } else if script.error_on_prompt {
                    send_error_notice(agent, session_id);
                } else if script.on_prompt {
                    send_remote_control_notice(agent, session_id);
                    if script.duplicate_on_prompt {
                        send_remote_control_notice(agent, session_id);
                    }
                }
                say(agent, session_id, "agent_message_chunk", "It builds again.");
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
                true
            }
            Some("session/load") => {
                let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
                say(agent, session_id, "user_message_chunk", "fix the build");
                say(agent, session_id, "agent_message_chunk", "It builds again.");
                if script.on_load {
                    send_remote_control_notice(agent, session_id);
                }
                if script.error_on_load {
                    send_error_notice(agent, session_id);
                }
                let mut answer = new_session.clone();
                if let Some(answer) = answer.as_object_mut() {
                    answer.remove("sessionId");
                }
                agent.respond(&message["id"], answer);
                true
            }
            _ => false,
        }
    })
}

fn send_remote_control_notice(agent: &FakeAgentHandle, session_id: &str) {
    send_notice(
        agent,
        session_id,
        "info",
        REMOTE_CONTROL_TITLE,
        REMOTE_CONTROL_DESCRIPTION,
    );
}

fn send_remote_control_ended_notice(agent: &FakeAgentHandle, session_id: &str) {
    send_notice(
        agent,
        session_id,
        "info",
        DISCONNECTED_TITLE,
        DISCONNECTED_DESCRIPTION,
    );
}

fn send_error_notice(agent: &FakeAgentHandle, session_id: &str) {
    send_notice(agent, session_id, "error", ERROR_TITLE, ERROR_DESCRIPTION);
}

fn send_notice(
    agent: &FakeAgentHandle,
    session_id: &str,
    severity: &str,
    title: &str,
    description: &str,
) {
    agent.update(
        session_id,
        json!({
            "sessionUpdate": "notice",
            "severity": severity,
            "title": title,
            "description": description,
        }),
    );
}

fn conversation_line(entry: &ThreadEntry) -> Option<String> {
    match entry {
        ThreadEntry::User { text } => Some(format!("user: {text}")),
        ThreadEntry::Assistant { text, .. } => Some(format!("agent: {text}")),
        ThreadEntry::Notice { text, .. } => Some(format!("notice: {text}")),
        ThreadEntry::Thought { .. }
        | ThreadEntry::Tool(_)
        | ThreadEntry::TurnEnd(_)
        | ThreadEntry::Subagent(_) => None,
    }
}

fn conversation_with_notices(window: &TestWindow, id: ThreadId) -> Vec<String> {
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.session(id).expect("the session exists");
        session
            .thread
            .read(cx)
            .shown_entries()
            .iter()
            .filter_map(conversation_line)
            .collect()
    })
}

fn remote_control_notice_line() -> String {
    format!("notice: {REMOTE_CONTROL_TITLE}: {REMOTE_CONTROL_DESCRIPTION}")
}

fn error_notice_line() -> String {
    format!("notice: {ERROR_TITLE}: {ERROR_DESCRIPTION}")
}

fn fix_the_build_and_notice() -> Vec<String> {
    vec![
        "user: fix the build".to_string(),
        remote_control_notice_line(),
        "agent: It builds again.".to_string(),
    ]
}

fn rendered_notice_selectors(window: &mut TestWindow) -> Vec<String> {
    window.draw();
    window
        .cx
        .debug_bounds_with_prefix("notice-text-")
        .into_iter()
        .map(|(selector, _)| selector)
        .collect()
}

#[gpui::test]
async fn waking_a_claude_session_keeps_one_remote_control_notice(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = claude_launcher_with_remote_control(RemoteControlScript {
        on_session_new: true,
        on_prompt: false,
        on_load: true,
        ..RemoteControlScript::default()
    });
    let mut window = open(app_state, launcher.clone(), cx);
    let first = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    let second = add_session(&window.view, Harness::ClaudeCode, "second", &mut window.cx);
    window.cx.run_until_parked();
    let before = conversation_with_notices(&window, first);
    assert_eq!(before, fix_the_build_and_notice());
    assert_eq!(
        rendered_notice_selectors(&mut window),
        vec!["notice-text-1".to_string()]
    );

    window
        .cx
        .executor()
        .advance_clock(AGENT_IDLE_TIMEOUT + Duration::from_secs(1));
    window.cx.run_until_parked();
    window.draw();
    assert!(!launcher.agents.lock()[0].is_alive());
    window.click(&row(first));
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(conversation_with_notices(&window, first), before);
    assert_eq!(
        rendered_notice_selectors(&mut window),
        vec!["notice-text-1".to_string()]
    );

    window.click(&row(second));
    window
        .cx
        .executor()
        .advance_clock(AGENT_IDLE_TIMEOUT + Duration::from_secs(1));
    window.cx.run_until_parked();
    window.draw();
    assert!(!launcher.agents.lock()[2].is_alive());
    window.click(&row(first));
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(conversation_with_notices(&window, first), before);
    assert_eq!(
        rendered_notice_selectors(&mut window),
        vec!["notice-text-1".to_string()]
    );
}

#[gpui::test]
async fn reopening_a_saved_claude_session_keeps_its_remote_control_notice_in_place(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let script = RemoteControlScript {
        on_session_new: true,
        on_prompt: false,
        on_load: true,
        ..RemoteControlScript::default()
    };
    let mut window = open(app_state, claude_launcher_with_remote_control(script), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();
    let before = conversation_with_notices(&window, id);
    assert_eq!(before, fix_the_build_and_notice());
    assert_eq!(
        rendered_notice_selectors(&mut window),
        vec!["notice-text-1".to_string()]
    );

    let mut window = restart(window, claude_launcher_with_remote_control(script));
    window.click(&row(id));
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(conversation_with_notices(&window, id), before);
    assert_eq!(
        rendered_notice_selectors(&mut window),
        vec!["notice-text-1".to_string()]
    );

    let mut window = restart(window, claude_launcher_with_remote_control(script));
    window.click(&row(id));
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(conversation_with_notices(&window, id), before);
    assert_eq!(
        rendered_notice_selectors(&mut window),
        vec!["notice-text-1".to_string()]
    );
}

#[gpui::test]
async fn opening_an_older_claude_session_keeps_its_answer_last(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(
        app_state,
        claude_launcher_with_remote_control(RemoteControlScript::default()),
        cx,
    );
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();
    let before = conversation_with_notices(&window, id);
    assert_eq!(before, ["user: fix the build", "agent: It builds again."]);
    assert!(rendered_notice_selectors(&mut window).is_empty());

    let mut window = restart(
        window,
        claude_launcher_with_remote_control(RemoteControlScript {
            on_load: true,
            ..RemoteControlScript::default()
        }),
    );
    window.click(&row(id));
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(conversation_with_notices(&window, id), before);
    assert!(rendered_notice_selectors(&mut window).is_empty());

    window.type_text_in_prompt("another");
    window.press("enter");
    window.cx.run_until_parked();
    window.draw();
    let after = conversation_with_notices(&window, id);
    assert!(
        after.contains(&format!(
            "notice: {DISCONNECTED_TITLE}: {DISCONNECTED_DESCRIPTION}"
        )),
        "{after:?}"
    );
    assert_eq!(
        after.last().map(String::as_str),
        Some("agent: It builds again.")
    );
}

#[gpui::test]
async fn a_repeated_remote_control_notice_in_a_running_claude_session_is_shown_once(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let launcher = claude_launcher_with_remote_control(RemoteControlScript {
        on_prompt: true,
        duplicate_on_prompt: true,
        ..RemoteControlScript::default()
    });
    let mut window = open(app_state, launcher, cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();
    assert_eq!(
        conversation_with_notices(&window, id),
        fix_the_build_and_notice()
    );
    assert_eq!(
        rendered_notice_selectors(&mut window),
        vec!["notice-text-1".to_string()]
    );

    window.type_text_in_prompt("another");
    window.press("enter");
    window.cx.run_until_parked();
    window.draw();
    let with_other = conversation_with_notices(&window, id);
    assert!(
        with_other.contains(&format!(
            "notice: {DISCONNECTED_TITLE}: {DISCONNECTED_DESCRIPTION}"
        )),
        "{with_other:?}"
    );
    assert_eq!(
        with_other.last().map(String::as_str),
        Some("agent: It builds again.")
    );
}

#[gpui::test]
async fn a_status_notice_repeats_in_a_later_claude_turn(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = claude_launcher_with_remote_control(RemoteControlScript {
        on_prompt: true,
        ..RemoteControlScript::default()
    });
    let mut window = open(app_state, launcher, cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();
    assert_eq!(
        conversation_with_notices(&window, id),
        fix_the_build_and_notice()
    );

    window.type_text_in_prompt("again");
    window.press("enter");
    window.cx.run_until_parked();
    window.draw();
    let repeated = conversation_with_notices(&window, id);
    let notice = remote_control_notice_line();
    assert_eq!(
        repeated
            .iter()
            .filter(|line| line.as_str() == notice.as_str())
            .count(),
        2,
        "{repeated:?}"
    );
    assert_eq!(
        repeated.last().map(String::as_str),
        Some("agent: It builds again.")
    );
    assert_eq!(rendered_notice_selectors(&mut window).len(), 2);
}

#[gpui::test]
async fn repeated_error_notices_in_later_claude_turns_are_shown(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = claude_launcher_with_remote_control(RemoteControlScript {
        error_on_prompt: true,
        ..RemoteControlScript::default()
    });
    let mut window = open(app_state, launcher, cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();
    let error = error_notice_line();
    let first = conversation_with_notices(&window, id);
    assert_eq!(
        first
            .iter()
            .filter(|line| line.as_str() == error.as_str())
            .count(),
        1,
        "{first:?}"
    );

    window.type_text_in_prompt("again");
    window.press("enter");
    window.cx.run_until_parked();
    window.draw();
    let repeated = conversation_with_notices(&window, id);
    assert_eq!(
        repeated
            .iter()
            .filter(|line| line.as_str() == error.as_str())
            .count(),
        2,
        "{repeated:?}"
    );
    assert_eq!(
        repeated.last().map(String::as_str),
        Some("agent: It builds again.")
    );
    assert_eq!(rendered_notice_selectors(&mut window).len(), 2);
}

#[gpui::test]
async fn an_idle_error_notice_in_a_resumed_claude_session_is_shown(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(
        app_state,
        claude_launcher_with_remote_control(RemoteControlScript::default()),
        cx,
    );
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();
    let before = conversation_with_notices(&window, id);

    let launcher = claude_launcher_with_remote_control(RemoteControlScript {
        on_load: true,
        ..RemoteControlScript::default()
    });
    let mut window = restart(window, launcher.clone());
    window.click(&row(id));
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(conversation_with_notices(&window, id), before);

    send_error_notice(&launcher.agent(), "session-1");
    window.cx.run_until_parked();
    window.draw();
    let error = error_notice_line();
    let after = conversation_with_notices(&window, id);
    assert_eq!(after.last().map(String::as_str), Some(error.as_str()));
    assert_eq!(
        rendered_notice_selectors(&mut window),
        vec!["notice-text-2".to_string()]
    );
}

#[gpui::test]
async fn an_error_notice_while_reopening_a_claude_session_is_shown(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(
        app_state,
        claude_launcher_with_remote_control(RemoteControlScript::default()),
        cx,
    );
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.cx.run_until_parked();

    let launcher = claude_launcher_with_remote_control(RemoteControlScript {
        error_on_load: true,
        ..RemoteControlScript::default()
    });
    let mut window = restart(window, launcher);
    window.click(&row(id));
    window.cx.run_until_parked();
    window.draw();
    let error = error_notice_line();
    let after = conversation_with_notices(&window, id);
    assert!(after.contains(&error), "{after:?}");
    assert_eq!(after.last().map(String::as_str), Some(error.as_str()));
    assert_eq!(
        rendered_notice_selectors(&mut window),
        vec!["notice-text-2".to_string()]
    );
}

#[gpui::test]
async fn reopening_a_claude_session_does_not_restore_a_transient_compacting_notice(
    cx: &mut TestAppContext,
) {
    let thread = super::start(Harness::ClaudeCode, "fix the build", cx);
    thread.update(cx, |thread, _| thread.push_compacting_notice());
    assert_eq!(
        super::reopen(Harness::ClaudeCode, &thread, &["fix the build"], cx),
        ["user: fix the build"]
    );

    let thread = super::start(Harness::ClaudeCode, "fix the build", cx);
    thread.update(cx, |thread, _| {
        thread.push_compacting_notice();
        thread.end_compacting_notices();
    });
    assert_eq!(
        super::reopen(Harness::ClaudeCode, &thread, &["fix the build"], cx),
        ["user: fix the build"]
    );
}
