use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui::{AppContext as _, TestAppContext};
use serde_json::json;

use super::{
    AgentCommand,
    tests::{FakeLauncher, method},
};
use crate::{
    harness::Harness,
    thread::{AgentThread, StartOptions, ThreadStatus},
};

/// A dropped timer stays with the scheduler until it is due, so a long one keeps memory long
/// after its session was deleted.
#[gpui::test]
fn a_deleted_session_leaves_no_long_timer(cx: &mut TestAppContext) {
    let launcher = Arc::new(FakeLauncher::new(|message, agent| match method(message) {
        Some("initialize") => agent.respond(&message["id"], json!({"protocolVersion": 1})),
        Some("session/new") => agent.respond(&message["id"], json!({"sessionId": "session-1"})),
        _ => {}
    }));
    let options = StartOptions {
        harness: Harness::Codex,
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
    };
    let thread = cx.new(|cx| AgentThread::start(options, None, launcher, None, cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(matches!(thread.status, ThreadStatus::Idle));
    });

    drop(thread);
    cx.update(|_| {});
    cx.run_until_parked();
    let deleted = cx.executor().now();
    while cx.dispatcher.scheduler().advance_clock_to_next_timer() {
        cx.run_until_parked();
        let kept_for = cx.executor().now() - deleted;
        assert!(
            kept_for <= Duration::from_secs(1),
            "a timer of the deleted session is still due after {kept_for:?}"
        );
    }
}
