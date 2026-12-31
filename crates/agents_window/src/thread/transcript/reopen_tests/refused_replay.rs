//! A refused step that the agent replays, in the words its adapter uses on a replay.

use gpui::TestAppContext;
use serde_json::json;

use super::*;
use crate::{acp::tests::FakeLauncher, thread::ToolFailure};

#[gpui::test]
async fn a_loaded_step_replayed_in_a_code_block_still_says_it_was_refused(cx: &mut TestAppContext) {
    // The adapter puts an error's text into a code block and refuses with its own words
    // when it replays a session, so the result starts with ``` and neither text Flint
    // knew matches. A real error that only mentions those words is not a refusal.
    let refused = "```\nUser refused permission to run tool\n```";
    let mentioned =
        "```\nсборка упала: error: User refused permission to run tool 🚀\n```\nThe build failed.";
    let launcher: Arc<FakeLauncher> = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match crate::acp::tests::method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            _ => {}
        }
    }));
    let thread = cx.new(|cx| {
        AgentThread::start(
            StartOptions {
                harness: Harness::ClaudeCode,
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
            launcher.clone(),
            None,
            cx,
        )
    });
    cx.run_until_parked();
    for (id, text) in [("edit", refused), ("run", mentioned)] {
        launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": id, "kind": "edit",
                "status": "failed", "content": [
                    {"type": "content", "content": {"type": "text", "text": text}}]}),
        );
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let refused = thread.tool("edit").unwrap();
        assert_eq!(refused.failure, Some(ToolFailure::Denied));
        assert_eq!(refused.output, None);
        let mentioned = thread.tool("run").unwrap();
        assert_eq!(mentioned.failure, None);
    });
}
