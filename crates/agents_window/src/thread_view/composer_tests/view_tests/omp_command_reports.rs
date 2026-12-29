use gpui::{Modifiers, px};
use serde_json::json;

use super::*;

const CHANGELOG_URL: &str = "https://github.com/example/repo/pull/24500";

fn reporting_omp(replies: Vec<(&'static str, String)>) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"embeddedContext": true}}}),
            ),
            Some("session/new") => {
                agent.respond(id, json!({"sessionId": "session-1", "configOptions": []}))
            }
            Some("session/prompt") => {
                let prompt = message["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .trim();
                if let Some((_, reply)) = replies.iter().find(|(command, _)| *command == prompt) {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "agent_message_chunk",
                            "content": {"type": "text", "text": reply}}),
                    );
                }
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
            _ => {}
        }
    }))
}

fn send_report_command(cx: &mut VisualTestContext, command: &str) {
    cx.simulate_input(command);
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
}

#[gpui::test]
async fn omp_changelog_renders_markdown_with_clickable_links(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let source = "## [19.8.16]\n\n### Added\n\n[#24500](https://github.com/example/repo/pull/24500) Faster startup\n\n- One change\n- Another change";
    let launcher = reporting_omp(vec![("/changelog", source.to_string())]);
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send_report_command(cx, "/changelog");

    assert_bounds(
        cx,
        &format!(
            "markdown-heading-{}",
            source.find("## ").expect("the changelog heading")
        ),
    );
    assert_bounds(
        cx,
        &format!(
            "markdown-heading-{}",
            source.find("### ").expect("the added heading")
        ),
    );
    assert_eq!(cx.debug_bounds_with_prefix("markdown-list-item-").len(), 2);
    assert_eq!(
        cx.debug_bounds_with_prefix("markdown-list-marker-").len(),
        2
    );
    assert!(!has_bounds(cx, "thread-output"));

    let paragraph = assert_bounds(
        cx,
        &format!(
            "markdown-paragraph-{}",
            source.find("[#24500]").expect("the link paragraph")
        ),
    );
    let link = gpui::point(paragraph.left() + px(8.), paragraph.top() + px(11.));
    cx.simulate_click(link, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "MENU_ITEM-Open in Browser");
    click_at(cx, "MENU_ITEM-Open in Browser");
    draw(cx);
    assert_eq!(cx.opened_url().as_deref(), Some(CHANGELOG_URL));
}

#[gpui::test]
async fn omp_todo_renders_markdown_checkboxes(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let source = "# Implement\n\n- [x] Read the code\n- [ ] Write the tests";
    let launcher = reporting_omp(vec![("/todo", source.to_string())]);
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send_report_command(cx, "/todo");

    assert_bounds(
        cx,
        &format!(
            "markdown-heading-{}",
            source.find("# ").expect("the todo heading")
        ),
    );
    assert_eq!(cx.debug_bounds_with_prefix("markdown-list-item-").len(), 2);
    assert_eq!(
        cx.debug_bounds_with_prefix("markdown-list-marker-").len(),
        0,
        "task items show checkboxes, not bullet markers"
    );
    assert!(!has_bounds(cx, "thread-output"));
}

#[gpui::test]
async fn omp_usage_stays_an_output_block_without_its_code_fence(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let body = "Context window: 200000 tokens (5% used)\nSystem prompt: 2,859 tokens";
    let source = format!("```text\n{body}\n```\n");
    let launcher = reporting_omp(vec![("/usage", source)]);
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send_report_command(cx, "/usage");

    assert_bounds(cx, "thread-output");
    assert_bounds(cx, "output-text");
    click_copy(cx, "copy-report-");
    assert_eq!(copied(cx).as_deref(), Some(body));
}

#[gpui::test]
async fn omp_context_stays_a_plain_output_block(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let body = "Context window: 200000 tokens (5% used)\n  System prompt    [░░░░] 1%  2859 tokens";
    let launcher = reporting_omp(vec![("/context", body.to_string())]);
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send_report_command(cx, "/context");

    assert_bounds(cx, "thread-output");
    assert_bounds(cx, "output-text");
    click_copy(cx, "copy-report-");
    assert_eq!(copied(cx).as_deref(), Some(body));
}
