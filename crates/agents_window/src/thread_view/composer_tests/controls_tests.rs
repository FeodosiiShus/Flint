//! Every control of the conversation, used the way a person does: by clicking it or by its key.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 6375 lines")
)]

use std::collections::HashMap;

use agent_client_protocol_schema::v1::PermissionOptionId;
use futures::future::BoxFuture;
use gpui::{Modifiers, UpdateGlobal as _};
use parking_lot::Mutex;
use settings::{ThemeColorsContent, ThemeStyleContent};

use super::{
    view_tests::{
        answer, copied, edit_tool, open_popover, opened_editor, queued_messages, read_tool,
        sent_messages, show_inspector, two_running_subagents, user,
    },
    *,
};
use crate::{
    acp::tests::FakeAgentHandle,
    inspector::Inspector,
    thread::{ThreadStatus, omp::OmpCli},
    thread_view::{
        attachments::PastedImage,
        elicitation_card::{ApprovalDetails, ArgumentValue, ElicitationSubject},
        omp_panel::OmpTab,
    },
};

pub(super) fn requests(launcher: &Arc<FakeLauncher>, name: &str) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some(name))
        .map(|message| message["params"].clone())
        .collect()
}

fn answers_to(launcher: &Arc<FakeLauncher>, id: &str) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| message["id"] == json!(id) && method(message).is_none())
        .map(|message| message["result"].clone())
        .collect()
}

fn idle_agent() -> Arc<FakeLauncher> {
    agent(json!([]), json!([]))
}

pub(super) fn right_click(cx: &mut VisualTestContext, selector: &str) {
    draw(cx);
    let position = assert_bounds(cx, selector).center();
    right_click_at(cx, position);
}

pub(super) fn right_click_at(cx: &mut VisualTestContext, position: gpui::Point<gpui::Pixels>) {
    cx.simulate_event(gpui::MouseDownEvent {
        button: gpui::MouseButton::Right,
        position,
        modifiers: Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    });
    cx.simulate_event(gpui::MouseUpEvent {
        button: gpui::MouseButton::Right,
        position,
        modifiers: Modifiers::none(),
        click_count: 1,
    });
    cx.run_until_parked();
    draw(cx);
}

/// Clicks beside the text of the transcript, which takes the focus from the composer.
fn focus_transcript(cx: &mut VisualTestContext) {
    draw(cx);
    let timeline = assert_bounds(cx, "thread-timeline");
    cx.simulate_click(
        timeline.left_center() + gpui::point(px(3.), px(0.)),
        Modifiers::none(),
    );
    draw(cx);
}

// Permissions

fn permission_options() -> Value {
    json!([
        {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
        {"optionId": "always", "name": "Always Allow", "kind": "allow_always"},
        {"optionId": "no", "name": "Reject", "kind": "reject_once"},
    ])
}

/// An agent that asks for approval of a command on every prompt.
fn careful_agent(meta: Value) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => {
                let mut request = json!({
                    "sessionId": "session-1",
                    "toolCall": {"toolCallId": "danger", "title": "rm -rf target",
                        "kind": "execute", "status": "pending"},
                    "options": permission_options(),
                });
                if !meta.is_null() {
                    request["_meta"] = meta.clone();
                }
                agent.ask("ask-1", "session/request_permission", request);
            }
            _ => {}
        }
    }))
}

fn chosen(launcher: &Arc<FakeLauncher>) -> Vec<Value> {
    answers_to(launcher, "ask-1")
        .into_iter()
        .map(|result| result["outcome"]["optionId"].clone())
        .collect()
}

#[gpui::test]
async fn permission_buttons_answer_inside_the_tool_card(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for (button, option) in [(0, "yes"), (1, "always"), (2, "no")] {
        let launcher = careful_agent(Value::Null);
        let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
        cx.simulate_input("go");
        cx.simulate_keystrokes("enter");
        draw(cx);
        let card = assert_bounds(cx, "thread-tool-1");
        let selector = format!("permission-option-0-{button}");
        assert!(card.contains(&assert_bounds(cx, &selector).center()));
        assert!(
            !has_bounds(cx, "permission-card-0"),
            "a card in sight needs no copy above the composer"
        );
        click_at(cx, &selector);
        assert_eq!(chosen(&launcher), [json!(option)]);
        draw(cx);
        assert!(!has_bounds(cx, &selector));
        view.read_with(cx, |view, cx| {
            assert!(view.thread.read(cx).permissions.is_empty())
        });
    }
}

#[gpui::test]
async fn permission_keys_answer_from_the_composer(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for (keys, option) in [
        ("cmd-y", "yes"),
        ("cmd-alt-y", "always"),
        ("cmd-alt-z", "no"),
    ] {
        let launcher = careful_agent(Value::Null);
        let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
        cx.simulate_input("go");
        cx.simulate_keystrokes("enter");
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        assert_eq!(chosen(&launcher), [json!(option)], "{keys}");
    }
}

#[gpui::test]
async fn permission_keys_answer_from_the_transcript(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = careful_agent(Value::Null);
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    focus_transcript(cx);
    cx.simulate_keystrokes("cmd-y");
    cx.run_until_parked();
    assert_eq!(chosen(&launcher), [json!("yes")]);
}

/// An agent that asks for these permissions, each with its id, the kind of its tool and its
/// options, on the first prompt, and takes messages into the running turn.
fn asking_permission(requests: Vec<(&'static str, &'static str, Value)>) -> Arc<FakeLauncher> {
    let has_asked = Mutex::new(false);
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "_meta": {"steering": {"supported": true}}}),
            ),
            Some("session/new") => {
                agent.respond(id, json!({"sessionId": "session-1"}));
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "available_commands_update",
                        "availableCommands": named_commands(&["compact"])}),
                );
            }
            Some("session/prompt") if !std::mem::replace(&mut *has_asked.lock(), true) => {
                for (request_id, kind, options) in &requests {
                    agent.ask(
                        request_id,
                        "session/request_permission",
                        json!({
                            "sessionId": "session-1",
                            "toolCall": {"toolCallId": format!("tool-{request_id}"),
                                "title": "rm -rf target", "kind": kind, "status": "pending"},
                            "options": options,
                        }),
                    );
                }
            }
            Some("_session/steering") => agent.respond(id, json!({"outcome": "injected"})),
            Some("_session/steer") => agent.respond(id, json!({"queued": true})),
            _ => {}
        }
    }))
}

#[gpui::test]
async fn an_approval_key_answers_only_the_request_that_shows_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = asking_permission(vec![
        (
            "ask-1",
            "execute",
            json!([
                {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                {"optionId": "no", "name": "Reject", "kind": "reject_once"},
            ]),
        ),
        ("ask-2", "execute", permission_options()),
    ]);
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["go"]);
    let pending = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.thread.read(cx).permissions.len())
    };
    assert_eq!(pending(&view, cx), 2);

    cx.simulate_keystrokes("cmd-alt-y");
    cx.run_until_parked();
    assert_eq!(answers_to(&launcher, "ask-1"), Vec::<Value>::new());
    assert_eq!(
        answers_to(&launcher, "ask-2"),
        Vec::<Value>::new(),
        "the card of this request shows no key"
    );

    cx.simulate_keystrokes("cmd-y");
    cx.run_until_parked();
    assert_eq!(chosen(&launcher), [json!("yes")]);
    cx.simulate_keystrokes("cmd-alt-y");
    cx.run_until_parked();
    assert_eq!(
        answers_to(&launcher, "ask-2")[0]["outcome"]["optionId"],
        json!("always"),
        "the next request has the keys once the first is answered"
    );
}

#[gpui::test]
async fn a_request_that_starts_with_no_shows_its_refusal_first(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = asking_permission(vec![(
        "ask-1",
        "execute",
        json!([
            {"optionId": "no", "name": "No", "kind": "reject_once"},
            {"optionId": "yes", "name": "Yes", "kind": "allow_once"},
        ]),
    )]);
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["go"]);
    draw(cx);
    let refusing = assert_bounds(cx, "permission-option-0-0");
    let accepting = assert_bounds(cx, "permission-option-0-1");
    assert!(refusing.right() < accepting.left());
    cx.simulate_keystrokes("cmd-y");
    cx.run_until_parked();
    assert_eq!(chosen(&launcher), [json!("yes")]);
}

#[gpui::test]
async fn a_permission_scrolled_out_of_sight_floats_and_leads_back(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = careful_agent(Value::Null);
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let long = answer(&"A paragraph of the answer.\n\n".repeat(80), cx);
    push_entries(&view, cx, vec![user("before"), long]);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    draw(cx);
    draw(cx);
    assert!(!has_bounds(cx, "permission-card-0"));

    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(0, cx))
    });
    draw(cx);
    draw(cx);
    let card = assert_bounds(cx, "permission-card-0");
    let composer = assert_bounds(cx, "thread-composer");
    assert!(card.bottom() <= composer.top());

    click_at(cx, "show-permission-0");
    draw(cx);
    draw(cx);
    assert!(!has_bounds(cx, "permission-card-0"));
    let answer = assert_bounds(cx, "permission-option-0-0");
    assert!(answer.bottom() <= assert_bounds(cx, "thread-composer").top());

    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(0, cx))
    });
    draw(cx);
    draw(cx);
    click_at(cx, "permission-option-0-2");
    assert_eq!(chosen(&launcher), [json!("no")]);
}

#[gpui::test]
async fn the_consent_scope_goes_with_an_always_answer(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = careful_agent(json!({"kiro": {"consent": {
        "capability": "shell", "resource": "rm -rf target", "persistableConsent": true}}}));
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.set_trust_all_tools(false, cx))
    });
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    click_at(cx, "kiro-consent-scope-0");
    let always = view.read_with(cx, |view, cx| {
        let permission = &view.thread.read(cx).permissions[0];
        permission
            .options
            .iter()
            .position(|option| option.option_id == PermissionOptionId::new("always"))
            .expect("the option is offered")
    });
    click_at(cx, &format!("permission-option-0-{always}"));
    let answer = &answers_to(&launcher, "ask-1")[0];
    assert_eq!(answer["outcome"]["optionId"], json!("always"));
    assert_eq!(
        answer["_meta"]["kiro"]["consent"]["scope"],
        json!("workspace"),
        "{answer}"
    );
}

// The activity bar

fn plan(items: &[(&str, PlanEntryStatus)]) -> Vec<PlanItem> {
    items
        .iter()
        .map(|(content, status)| PlanItem {
            content: content.to_string().into(),
            status: status.clone(),
        })
        .collect()
}

/// The agent writes 60 lines to each of `names`.
fn change_files(launcher: &Arc<FakeLauncher>, names: &[&str], cx: &mut VisualTestContext) {
    for name in names {
        launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "tool_call", "toolCallId": name, "title": format!("Edit {name}"),
                "kind": "edit", "status": "completed", "content": [{"type": "diff",
                    "path": format!("/code/app/{name}"), "oldText": null, "newText": "line\n".repeat(60)}]}),
        );
    }
    cx.run_until_parked();
}

#[gpui::test]
async fn the_activity_bar_opens_and_closes_its_parts(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = careful_agent(Value::Null);
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-activity"),
        "there is nothing to say"
    );

    set_plan(
        &view,
        cx,
        plan(&[
            ("Read", PlanEntryStatus::Completed),
            ("Write", PlanEntryStatus::InProgress),
        ]),
    );
    change_files(&launcher, &["a.rs", "b.rs"], cx);
    cx.simulate_input("first");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("then this");
    cx.simulate_keystrokes("enter");
    draw(cx);

    let bar = assert_bounds(cx, "thread-activity");
    let plan = assert_bounds(cx, "thread-plan");
    assert!(plan.left() >= bar.left() && plan.right() <= bar.right());
    assert!(plan.top() >= bar.top() && plan.bottom() <= bar.bottom());
    let strip = assert_bounds(cx, "thread-strip");
    let edits = assert_bounds(cx, "thread-edits");
    assert!(edits.left() >= strip.left() && edits.right() <= strip.right());
    assert!(edits.top() >= strip.top() && edits.bottom() <= strip.bottom());
    let composer = assert_bounds(cx, "thread-composer");
    let queue = assert_bounds(cx, "thread-queue");
    assert!(queue.left() >= composer.left() && queue.right() <= composer.right());
    assert!(queue.top() >= composer.top() && queue.bottom() <= strip.top());
    assert!(!has_bounds(cx, "thread-queue-header"));
    assert_bounds(cx, "thread-queue-item-0");
    // The second message refused what the agent asked for, so the plan doesn't make room anymore.
    assert_eq!(chosen(&launcher), [json!("no")]);
    for (header, row, is_open) in [
        ("thread-plan-header", "thread-plan-item-1", true),
        ("thread-edits-header", "thread-edit-1", false),
    ] {
        assert_eq!(has_bounds(cx, row), is_open, "{row}");
        for step in [!is_open, is_open] {
            // The bar stands on the composer, so a header moves as the rows under it come and go.
            let position = assert_bounds(cx, header).left_center() + gpui::point(px(12.), px(0.));
            cx.simulate_click(position, Modifiers::none());
            draw(cx);
            assert_eq!(has_bounds(cx, row), step, "{row}");
        }
    }
}

/// An agent that takes images and works on a prompt until the test ends the turn.
pub(super) fn busy_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"image": true}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            _ => {}
        }
    }))
}

fn end_turn(launcher: &Arc<FakeLauncher>, reason: &str, cx: &mut VisualTestContext) {
    let prompt = launcher
        .agent()
        .received
        .lock()
        .iter()
        .rev()
        .find(|message| method(message) == Some("session/prompt"))
        .map(|message| message["id"].clone())
        .expect("a turn runs");
    launcher
        .agent()
        .respond(&prompt, json!({"stopReason": reason}));
    cx.run_until_parked();
}

pub(super) fn type_and_send(cx: &mut VisualTestContext, texts: &[&str]) {
    for text in texts {
        cx.simulate_input(text);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }
}

fn paste_image(cx: &mut VisualTestContext, bytes: &[u8]) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        bytes.to_vec(),
    )));
    cx.simulate_keystrokes("cmd-v");
}

/// Of each prompt the agent got, the text and the data of its images.
fn sent_prompts(launcher: &Arc<FakeLauncher>) -> Vec<(String, Vec<String>)> {
    let part = |block: &Value, key: &str| block[key].as_str().map(str::to_string);
    prompts(launcher)
        .iter()
        .map(|prompt| {
            let blocks = prompt.as_array().expect("the prompt has blocks");
            (
                blocks
                    .iter()
                    .filter_map(|block| part(block, "text"))
                    .collect(),
                blocks
                    .iter()
                    .filter_map(|block| part(block, "data"))
                    .collect(),
            )
        })
        .collect()
}

#[gpui::test]
async fn queued_messages_are_changed_and_removed(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first", "second", "third", "fourth"]);
    assert_eq!(queued_messages(&view, cx), ["second", "third", "fourth"]);

    click_at(cx, "thread-queue-remove-0");
    assert_eq!(queued_messages(&view, cx), ["third", "fourth"]);
    draw(cx);
    assert!(!has_bounds(cx, "thread-queue-item-2"));

    click_at(cx, "thread-queue-change-0");
    draw(cx);
    assert_bounds(cx, "thread-queue-edit-0");
    cx.simulate_input(" changed");
    assert_eq!(composer_text(&view, cx), "", "the row has the focus");
    cx.simulate_keystrokes("enter");
    assert_eq!(queued_messages(&view, cx), ["third changed", "fourth"]);
    draw(cx);
    assert!(!has_bounds(cx, "thread-queue-edit-0"));
    cx.simulate_input("a draft");
    assert_eq!(composer_text(&view, cx), "a draft", "the focus is back");

    click_at(cx, "thread-queue-change-1");
    draw(cx);
    cx.simulate_input(" not this");
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!has_bounds(cx, "thread-queue-edit-1"));
    assert_eq!(queued_messages(&view, cx), ["third changed", "fourth"]);
    assert!(
        requests(&launcher, "session/cancel").is_empty(),
        "escape ends the change and not the turn"
    );

    click_at(cx, "thread-queue-change-1");
    draw(cx);
    cx.simulate_input(" too");
    click_at(cx, "thread-queue-edit-save");
    assert_eq!(queued_messages(&view, cx), ["third changed", "fourth too"]);
    click_at(cx, "thread-queue-change-1");
    draw(cx);
    cx.simulate_input(" not this");
    click_at(cx, "thread-queue-edit-cancel");
    assert_eq!(queued_messages(&view, cx), ["third changed", "fourth too"]);

    click_at(cx, "thread-queue-change-0");
    draw(cx);
    cx.simulate_input(" once more");
    click_at(cx, "thread-queue-change-1");
    draw(cx);
    assert_eq!(
        queued_messages(&view, cx),
        ["third changed once more", "fourth too"],
        "going on to another message keeps the change"
    );
    cx.simulate_keystrokes("escape");

    click_at(cx, "thread-queue-change-0");
    draw(cx);
    end_turn(&launcher, "end_turn", cx);
    assert_eq!(prompts(&launcher).len(), 1, "it waits while it is changed");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        sent_messages(&view, cx),
        ["first", "third changed once more"]
    );
    assert_eq!(composer_text(&view, cx), "a draft");
}

#[gpui::test]
async fn a_queued_message_is_sent_now(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first", "second"]);
    cx.simulate_input("third ");
    paste_image(cx, b"shot");
    cx.simulate_keystrokes("enter");
    send_now(cx, "thread-queue-item-1");
    assert_eq!(requests(&launcher, "session/cancel").len(), 1);
    end_turn(&launcher, "cancelled", cx);
    assert_eq!(queued_messages(&view, cx), ["second"]);
    end_turn(&launcher, "end_turn", cx);
    let plain = |text: &str| (text.to_string(), Vec::new());
    assert_eq!(
        sent_prompts(&launcher),
        [
            plain("first"),
            ("third [Image #1]".to_string(), vec!["c2hvdA==".to_string()]),
            plain("second")
        ]
    );
    draw(cx);
    assert!(!has_bounds(cx, "thread-queue"), "nothing waits any more");
}

#[gpui::test]
async fn a_screenshot_goes_once_with_its_own_message(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first"]);
    cx.simulate_input("see ");
    paste_image(cx, b"one");
    cx.simulate_keystrokes("enter");
    type_and_send(cx, &["without"]);
    cx.simulate_input("draft ");
    paste_image(cx, b"two");

    click_at(cx, "thread-queue-change-0");
    draw(cx);
    cx.simulate_input(" please");
    cx.simulate_keystrokes("enter");

    end_turn(&launcher, "end_turn", cx);
    end_turn(&launcher, "end_turn", cx);
    end_turn(&launcher, "end_turn", cx);
    assert_eq!(composer_text(&view, cx), "draft [Image #1] ");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let plain = |text: &str| (text.to_string(), Vec::new());
    assert_eq!(
        sent_prompts(&launcher),
        [
            plain("first"),
            (
                "see [Image #1] please".to_string(),
                vec!["b25l".to_string()]
            ),
            plain("without"),
            ("draft [Image #1]".to_string(), vec!["dHdv".to_string()]),
        ]
    );
}

#[gpui::test]
async fn a_queued_message_that_grows_keeps_the_composer_in_the_window(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first", "second"]);
    cx.simulate_keystrokes("cmd-.");
    end_turn(&launcher, "cancelled", cx);
    click_at(cx, "thread-queue-change-0");
    draw(cx);
    let footer = assert_bounds(cx, "session-footer");
    let edit = assert_bounds(cx, "thread-queue-edit-0");

    for _ in 0..3 {
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_input("more");
    }
    draw(cx);
    assert!(assert_bounds(cx, "thread-queue-edit-0").size.height > edit.size.height);
    assert_eq!(
        assert_bounds(cx, "session-footer"),
        footer,
        "the bar grows upwards"
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(queued_messages(&view, cx), ["second\nmore\nmore\nmore"]);
    draw(cx);
    assert_eq!(assert_bounds(cx, "session-footer"), footer);
}

#[gpui::test]
async fn a_picture_taken_out_of_a_waiting_message_does_not_go_with_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first"]);
    cx.simulate_input("see ");
    paste_image(cx, b"one");
    paste_image(cx, b"two");
    cx.simulate_keystrokes("enter");
    paste_image(cx, b"three");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        queued_messages(&view, cx),
        ["see [Image #1] [Image #2]", "[Image #1]"]
    );

    click_at(cx, "thread-queue-change-0");
    draw(cx);
    // The last picture's marker goes as a whole; the space left behind is trimmed.
    cx.simulate_keystrokes("backspace");
    cx.simulate_keystrokes("enter");
    assert_eq!(queued_messages(&view, cx), ["see [Image #1]", "[Image #1]"]);
    click_at(cx, "thread-queue-change-1");
    draw(cx);
    cx.simulate_keystrokes("cmd-a backspace enter");
    let waiting = queued_messages(&view, cx);

    end_turn(&launcher, "end_turn", cx);
    end_turn(&launcher, "end_turn", cx);
    assert_eq!(
        sent_prompts(&launcher),
        [
            ("first".to_string(), Vec::new()),
            ("see [Image #1]".to_string(), vec!["b25l".to_string()]),
        ]
    );
    assert_eq!(waiting, ["see [Image #1]"], "nothing was left of the other");
}

#[gpui::test]
async fn a_picture_pasted_into_a_waiting_message_goes_with_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first"]);
    cx.simulate_input("see ");
    paste_image(cx, b"one");
    cx.simulate_keystrokes("enter");
    type_and_send(cx, &["third"]);
    cx.simulate_input("draft ");
    paste_image(cx, b"draft");

    click_at(cx, "thread-queue-change-0");
    draw(cx);
    cx.simulate_input(" and ");
    paste_image(cx, b"two");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        queued_messages(&view, cx),
        ["see [Image #1] and [Image #2]", "third"]
    );
    click_at(cx, "thread-queue-change-1");
    draw(cx);
    paste_image(cx, b"not this");
    cx.simulate_keystrokes("escape");
    assert_eq!(
        queued_messages(&view, cx),
        ["see [Image #1] and [Image #2]", "third"]
    );

    for _ in 0..3 {
        end_turn(&launcher, "end_turn", cx);
    }
    assert_eq!(composer_text(&view, cx), "draft [Image #1] ");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        sent_prompts(&launcher),
        [
            ("first".to_string(), Vec::new()),
            (
                "see [Image #1] and [Image #2]".to_string(),
                vec!["b25l".to_string(), "dHdv".to_string()]
            ),
            ("third".to_string(), Vec::new()),
            ("draft [Image #1]".to_string(), vec!["ZHJhZnQ=".to_string()]),
        ]
    );
}

#[gpui::test]
async fn the_pictures_of_a_waiting_message_show_while_it_is_changed(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first"]);
    cx.simulate_input("see ");
    paste_image(cx, b"one");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));

    click_at(cx, "thread-queue-change-0");
    draw(cx);
    let edit = assert_bounds(cx, "thread-queue-edit-0");
    assert!(edit.contains(&assert_bounds(cx, "attached-image-1").center()));
    click_at(cx, "remove-attached-image-1");
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
    cx.simulate_input("nothing");
    cx.simulate_keystrokes("enter");
    assert_eq!(queued_messages(&view, cx), ["see nothing"]);

    end_turn(&launcher, "end_turn", cx);
    assert_eq!(
        sent_prompts(&launcher).last(),
        Some(&("see nothing".to_string(), Vec::new()))
    );
}

#[gpui::test]
async fn waiting_messages_are_put_in_another_order(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first", "second"]);
    draw(cx);
    assert_bounds(cx, "thread-queue-item-0");
    assert!(
        !has_bounds(cx, "thread-queue-up-0") && !has_bounds(cx, "thread-queue-down-0"),
        "one message has no other place"
    );

    type_and_send(cx, &["third", "fourth"]);
    click_at(cx, "thread-queue-down-0");
    assert_eq!(queued_messages(&view, cx), ["third", "second", "fourth"]);
    click_at(cx, "thread-queue-up-2");
    assert_eq!(queued_messages(&view, cx), ["third", "fourth", "second"]);
    click_at(cx, "thread-queue-up-0");
    click_at(cx, "thread-queue-down-2");
    assert_eq!(
        queued_messages(&view, cx),
        ["third", "fourth", "second"],
        "there is nothing before the first and after the last"
    );

    for _ in 0..3 {
        end_turn(&launcher, "end_turn", cx);
    }
    assert_eq!(
        sent_messages(&view, cx),
        ["first", "third", "fourth", "second"]
    );
}

#[gpui::test]
async fn a_message_moved_before_the_one_being_changed_goes_out(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first", "second", "third"]);
    click_at(cx, "thread-queue-change-0");
    end_turn(&launcher, "end_turn", cx);
    assert_eq!(sent_messages(&view, cx), ["first"]);

    click_at(cx, "thread-queue-up-1");
    assert_eq!(sent_messages(&view, cx), ["first", "third"]);
    draw(cx);
    assert_bounds(cx, "thread-queue-edit-0");
    cx.simulate_input(" changed");
    cx.simulate_keystrokes("enter");
    assert_eq!(queued_messages(&view, cx), ["second changed"]);
}

/// Presses and releases a key: a button with the focus is clicked when it is released.
fn press_and_release(cx: &mut VisualTestContext, key: &str) {
    let keystroke = gpui::Keystroke::parse(key).expect("a key");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    draw(cx);
}

#[gpui::test]
async fn waiting_messages_are_moved_with_the_keyboard(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first", "second", "third", "fourth"]);
    focus_transcript(cx);

    // The first message cannot go up, so the first button is the one that moves it down.
    cx.simulate_keystrokes("tab");
    draw(cx);
    press_and_release(cx, "enter");
    assert_eq!(queued_messages(&view, cx), ["third", "second", "fourth"]);
    press_and_release(cx, "space");
    assert_eq!(
        queued_messages(&view, cx),
        ["third", "fourth", "second"],
        "the focus stays on the message"
    );
    cx.simulate_keystrokes("shift-tab");
    draw(cx);
    press_and_release(cx, "enter");
    assert_eq!(queued_messages(&view, cx), ["third", "second", "fourth"]);
}

#[gpui::test]
async fn folding_the_waiting_messages_ends_the_change_of_one(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first", "second"]);
    click_at(cx, "thread-queue-change-0");
    draw(cx);
    cx.simulate_input(" changed");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-queue-item-0");

    cx.simulate_input("a draft");
    assert_eq!(composer_text(&view, cx), "a draft", "the keys are not lost");
    assert_eq!(queued_messages(&view, cx), ["second changed"]);
    end_turn(&launcher, "end_turn", cx);
    assert_eq!(sent_messages(&view, cx), ["first", "second changed"]);
}

fn notices(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |view, cx| {
        view.thread
            .read(cx)
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Notice { text, .. } => Some(text.to_string()),
                _ => None,
            })
            .collect()
    })
}

#[gpui::test]
async fn an_image_with_a_command_does_not_go_with_a_later_message(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for (harness, command) in [
        (Harness::Omp, "/btw what is wrong "),
        (Harness::KiroCli, "/rename Broken "),
    ] {
        let launcher = busy_agent();
        let (view, cx) = open(harness, &launcher, &app_state, cx);
        cx.simulate_input(command);
        paste_image(cx, b"shot");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(prompts(&launcher).is_empty(), "{command} is no message");
        type_and_send(cx, &["now run the tests"]);
        assert_eq!(
            sent_prompts(&launcher),
            [("now run the tests".to_string(), Vec::new())]
        );
        assert!(
            notices(&view, cx)
                .iter()
                .any(|notice| notice == "Images do not go with this command, so it left them out."),
            "{command} says that it left the image out"
        );
    }
}

#[gpui::test]
async fn an_image_goes_with_the_message_omp_queues(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    type_and_send(cx, &["first"]);
    cx.simulate_input("/queue look at this ");
    paste_image(cx, b"shot");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(queued_messages(&view, cx), ["look at this [Image #1]"]);
    type_and_send(cx, &["without"]);
    assert_eq!(notices(&view, cx), Vec::<String>::new());

    end_turn(&launcher, "end_turn", cx);
    end_turn(&launcher, "end_turn", cx);
    let plain = |text: &str| (text.to_string(), Vec::new());
    assert_eq!(
        sent_prompts(&launcher),
        [
            plain("first"),
            (
                "look at this [Image #1]".to_string(),
                vec!["c2hvdA==".to_string()]
            ),
            plain("without"),
        ]
    );
}

#[gpui::test]
async fn an_image_goes_with_what_kiro_is_to_plan(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let modes = |current: &Value| {
        json!([{"id": "mode", "name": "Agent", "category": "mode", "type": "select",
            "currentValue": current,
            "options": [{"value": "vibe", "name": "Default"}, {"value": "plan", "name": "Plan"}]}])
    };
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"image": true}}}),
            ),
            Some("session/new") => agent.respond(
                id,
                json!({"sessionId": "session-1", "configOptions": modes(&json!("vibe"))}),
            ),
            Some("session/set_config_option") => agent.respond(
                id,
                json!({"configOptions": modes(&message["params"]["value"])}),
            ),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }));
    let (_, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_input("/plan a page like ");
    paste_image(cx, b"shot");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    type_and_send(cx, &["without"]);
    assert_eq!(
        sent_prompts(&launcher),
        [
            (
                "a page like [Image #1]".to_string(),
                vec!["c2hvdA==".to_string()]
            ),
            ("without".to_string(), Vec::new()),
        ]
    );
}

fn shown_inspector(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Entity<Inspector> {
    view.read_with(cx, |view, _| view.inspector.clone())
        .expect("the review panel is open")
}

#[gpui::test]
async fn changed_files_open_in_the_review_panel(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1600.), px(900.)));
    change_files(&launcher, &["a.rs", "b.rs"], cx);
    click_at(cx, "review-changes");
    draw(cx);
    assert_bounds(cx, "inspector-change-card-0");
    click_at(cx, "inspector-change-0");
    draw(cx);
    assert!(!has_bounds(cx, "inspector-change-diff-0"));
    click_at(cx, "inspector-change-1");
    draw(cx);
    assert!(!has_bounds(cx, "inspector-change-diff-1"));

    let header = assert_bounds(cx, "thread-edits-header");
    cx.simulate_click(
        header.left_center() + gpui::point(px(12.), px(0.)),
        Modifiers::none(),
    );
    click_at(cx, "thread-edit-1");
    draw(cx);
    let inspector = shown_inspector(&view, cx);
    assert_bounds(cx, "inspector-change-diff-1");
    inspector.read_with(cx, |inspector, _| assert_eq!(inspector.active_file(), None));
    let list = assert_bounds(cx, "inspector-changes");
    let card = assert_bounds(cx, "inspector-change-card-1");
    assert!(
        card.top() - list.top() < px(20.),
        "the clicked file is at the top"
    );
}

#[gpui::test]
async fn the_review_panel_reads_files_again_once_an_allowed_edit_is_written(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree("/code/app", json!({"src": {"main.rs": "old\n"}}))
        .await;
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.ask(
                "ask-1",
                "session/request_permission",
                json!({
                    "sessionId": "session-1",
                    "toolCall": {"toolCallId": "edit", "title": "Edit", "kind": "edit",
                        "status": "pending", "content": [
                            {"type": "diff", "path": "/code/app/src/main.rs",
                                "oldText": "old\n", "newText": "new\n"},
                            {"type": "diff", "path": "/code/app/src/new.rs",
                                "oldText": null, "newText": "created\n"}]},
                    "options": permission_options(),
                }),
            ),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1600.), px(900.)));
    show_inspector(&view, cx);
    click_at(cx, "inspector-tree-src");
    click_at(cx, "inspector-tree-main.rs");
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    type_and_send(cx, &["go"]);
    draw(cx);
    assert!(!has_bounds(cx, "inspector-tree-new.rs"));

    click_at(cx, "permission-option-0-0");
    fs.insert_tree(
        "/code/app",
        json!({"src": {"main.rs": "new\n", "new.rs": "created\n"}}),
    )
    .await;
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "edit", "status": "completed"}),
    );
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-tree-new.rs");
    let inspector = shown_inspector(&view, cx);
    assert_eq!(
        inspector.read_with(cx, |inspector, cx| inspector.active_file_text(cx)),
        Some("new\n".to_string())
    );
}

// The end of a turn

#[gpui::test]
async fn a_turns_footer_copies_its_answer_and_leads_to_its_prompt(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let long = answer(&"Some text.\n\n".repeat(80), cx);
    let last = answer("The last word.", cx);
    let first = answer("The first answer.", cx);
    push_entries(
        &view,
        cx,
        vec![
            user("one"),
            first,
            user("two"),
            long,
            read_tool(0, ToolCallStatus::Completed),
            last,
        ],
    );
    draw(cx);
    click_at(cx, "copy-turn-6");
    let text = copied(cx).expect("the answer is copied");
    assert!(text.starts_with("Some text.") && text.ends_with("\n\nThe last word."));
    assert!(!text.contains("The first answer."));

    click_at(cx, "scroll-to-prompt-6");
    assert_eq!(scroll_top(&view, cx), (2, px(0.)));

    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.follow_end(cx))
    });
    click_at(cx, "scroll-to-top-6");
    assert_eq!(scroll_top(&view, cx), (0, px(0.)));
}

#[gpui::test]
async fn the_transcript_does_not_jump_when_the_font_size_changes(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let entries = (0..6)
        .flat_map(|index| {
            [
                user(&format!("prompt {index}")),
                answer(&"Some text.\n\n".repeat(30), cx),
            ]
        })
        .collect();
    push_entries(&view, cx, entries);
    draw(cx);
    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(2, cx));
    });
    draw(cx);
    draw(cx);

    cx.update(|_, cx| theme_settings::adjust_ui_font_size(cx, |size| size + px(4.)));
    draw(cx);
    draw(cx);
    let top_row = assert_bounds(cx, "timeline-row-2");
    let timeline = assert_bounds(cx, "thread-timeline");
    scroll_wheel(cx, timeline.center(), 0., 10.);
    draw(cx);
    let moved = assert_bounds(cx, "timeline-row-2");
    assert_eq!(
        moved.top(),
        top_row.top() + px(10.),
        "the row at the top moved by 10 px"
    );
}

#[gpui::test]
async fn keys_scroll_the_transcript(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let entries = (0..6)
        .flat_map(|index| {
            [
                user(&format!("prompt {index}")),
                answer(&"Some text.\n\n".repeat(30), cx),
            ]
        })
        .collect();
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);
    let is_at_end = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.timeline.read(cx).list.is_following_tail()
        })
    };
    assert!(is_at_end(&view, cx));

    cx.simulate_keystrokes("pageup");
    draw(cx);
    assert!(!is_at_end(&view, cx), "the composer hands its page keys on");
    cx.simulate_keystrokes("pagedown");
    draw(cx);
    assert!(is_at_end(&view, cx), "the end is followed again");

    focus_transcript(cx);
    cx.simulate_keystrokes("home");
    draw(cx);
    assert_eq!(scroll_top(&view, cx), (0, px(0.)));
    cx.simulate_keystrokes("down");
    draw(cx);
    let after_lines = scroll_top(&view, cx);
    assert!(after_lines > (0, px(0.)));
    cx.simulate_keystrokes("pagedown");
    draw(cx);
    assert!(scroll_top(&view, cx) > after_lines);
    cx.simulate_keystrokes("pageup up");
    draw(cx);
    assert_eq!(scroll_top(&view, cx), (0, px(0.)));

    cx.simulate_keystrokes("shift-pagedown shift-pagedown");
    draw(cx);
    assert_eq!(scroll_top(&view, cx), (4, px(0.)));
    cx.simulate_keystrokes("shift-pageup");
    draw(cx);
    assert_eq!(scroll_top(&view, cx), (2, px(0.)));
    cx.simulate_keystrokes("end");
    draw(cx);
    assert!(is_at_end(&view, cx));

    view.update_in(cx, |view, window, cx| {
        window.focus(&view.composer.focus_handle(cx), cx)
    });
    draw(cx);
    cx.simulate_keystrokes("ctrl-home");
    draw(cx);
    assert_eq!(scroll_top(&view, cx), (0, px(0.)));
    cx.simulate_keystrokes("ctrl-end");
    draw(cx);
    assert!(is_at_end(&view, cx));
}

#[gpui::test]
async fn the_scrollbar_drags_the_transcript(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let long = answer(&"Some text.\n\n".repeat(200), cx);
    push_entries(&view, cx, vec![user("one"), long]);
    draw(cx);
    draw(cx);
    let before = scroll_top(&view, cx);
    let track = assert_bounds(cx, "thread-scrollbar");
    cx.simulate_mouse_move(track.center(), None, Modifiers::none());
    draw(cx);
    let start = gpui::point(track.center().x, track.bottom() - px(8.));
    let end = gpui::point(start.x, track.top() + px(8.));
    cx.simulate_mouse_down(start, gpui::MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, Some(gpui::MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, gpui::MouseButton::Left, Modifiers::none());
    draw(cx);
    assert!(scroll_top(&view, cx) < before);

    cx.simulate_mouse_down(end, gpui::MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(start, Some(gpui::MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(start, gpui::MouseButton::Left, Modifiers::none());
    draw(cx);
    view.read_with(cx, |view, cx| {
        assert!(
            view.timeline.read(cx).list.is_following_tail(),
            "the end of the scrollbar is the end of the transcript"
        )
    });
}

#[gpui::test]
async fn the_rows_menu_copies_and_scrolls(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let mut shell = tool_entry(
        "shell",
        "ls",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        None,
        None,
    );
    shell.output = Some("a.rs\nb.rs".into());
    let last = answer("There are **two**.", cx);
    push_entries(
        &view,
        cx,
        vec![user("list the files"), ThreadEntry::Tool(shell), last],
    );
    right_click(cx, "timeline-row-content-2");
    click_at(cx, "MENU_ITEM-Copy Message");
    assert_eq!(copied(cx).as_deref(), Some("There are **two**."));

    right_click(cx, "timeline-row-content-1");
    click_at(cx, "MENU_ITEM-Copy Output");
    assert_eq!(copied(cx).as_deref(), Some("a.rs\nb.rs"));

    right_click(cx, "timeline-row-content-0");
    click_at(cx, "MENU_ITEM-Copy Conversation as Markdown");
    let conversation = copied(cx).expect("the conversation is copied");
    let position = |text: &str| conversation.find(text).expect("it is all there");
    assert!(position("list the files") < position("There are **two**."));

    let selected = answer("Selected".repeat(3).as_str(), cx);
    push_entries(&view, cx, vec![selected]);
    draw(cx);
    let text = assert_bounds(cx, "timeline-row-content-3");
    let on_the_word = gpui::point(text.left() + px(24.), text.center().y);
    for click_count in 1..=2 {
        cx.simulate_event(gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position: on_the_word,
            modifiers: Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(gpui::MouseUpEvent {
            button: gpui::MouseButton::Left,
            position: on_the_word,
            modifiers: Modifiers::none(),
            click_count,
        });
    }
    right_click_at(cx, on_the_word);
    click_at(cx, "MENU_ITEM-Copy Selection");
    assert_eq!(copied(cx).as_deref(), Some("SelectedSelectedSelected"));

    let long = answer(&"Some text.\n\n".repeat(80), cx);
    push_entries(&view, cx, vec![long]);
    draw(cx);
    right_click(cx, "thread-island");
    click_at(cx, "MENU_ITEM-Scroll to Top");
    assert_eq!(scroll_top(&view, cx), (0, px(0.)));
    right_click(cx, "timeline-row-content-0");
    click_at(cx, "MENU_ITEM-Scroll to Bottom");
    view.read_with(cx, |view, cx| {
        assert!(view.timeline.read(cx).list.is_following_tail())
    });

    let edit = edit_tool("edit-diff", "/code/app/a.rs", 2);
    push_entries(&view, cx, vec![edit]);
    draw(cx);
    right_click(cx, "timeline-row-content-5");
    click_at(cx, "MENU_ITEM-Copy Output");
    let diff = copied(cx).expect("the diff is copied");
    assert!(diff.contains("+line 0\n+line 1\n"), "{diff}");

    let no_body = read_tool(99, ToolCallStatus::Completed);
    push_entries(&view, cx, vec![no_body]);
    draw(cx);
    right_click(cx, "timeline-row-content-6");
    assert!(
        !has_bounds(cx, "MENU_ITEM-Copy Output"),
        "a tool with no body offers no Copy Output"
    );
}

// Typing, selecting and finding in the transcript

fn composer_has_focus(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> bool {
    view.update_in(cx, |view, window, cx| {
        view.composer.focus_handle(cx).is_focused(window)
    })
}

/// Clicks `count` times on the start of the last line of what `selector` shows.
fn click_text(cx: &mut VisualTestContext, selector: &str, count: usize) {
    draw(cx);
    let text = assert_bounds(cx, selector);
    let position = gpui::point(text.left() + px(24.), text.bottom() - px(11.));
    for click_count in 1..=count {
        cx.simulate_event(gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position,
            modifiers: Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(gpui::MouseUpEvent {
            button: gpui::MouseButton::Left,
            position,
            modifiers: Modifiers::none(),
            click_count,
        });
    }
    cx.run_until_parked();
    draw(cx);
}

/// Drags from the first letter to the last of what `selector` shows.
fn drag_over(cx: &mut VisualTestContext, selector: &str) {
    draw(cx);
    let text = assert_bounds(cx, selector);
    let start = text.origin + gpui::point(px(0.), px(2.));
    let end = text.bottom_right() - gpui::point(px(1.), px(2.));
    cx.simulate_mouse_down(start, gpui::MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, Some(gpui::MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, gpui::MouseButton::Left, Modifiers::none());
    draw(cx);
}

#[gpui::test]
async fn typing_in_the_transcript_goes_to_the_message_field(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::Omp, &idle_agent(), &app_state, cx);
    let said = answer(&"Selected".repeat(3), cx);
    push_entries(&view, cx, vec![user("one"), said, two_running_subagents()]);

    focus_transcript(cx);
    assert!(!composer_has_focus(&view, cx));
    cx.simulate_keystrokes("enter");
    assert_eq!(
        composer_text(&view, cx),
        "",
        "only what has a letter is text"
    );
    cx.simulate_input("go on");
    assert_eq!(composer_text(&view, cx), "go on");
    assert!(composer_has_focus(&view, cx));

    click_text(cx, "timeline-row-content-1", 2);
    assert!(!composer_has_focus(&view, cx));
    cx.simulate_keystrokes("cmd-c");
    assert_eq!(
        copied(cx).as_deref(),
        Some("SelectedSelectedSelected"),
        "a selection is still copied"
    );
    assert_eq!(composer_text(&view, cx), "go on");
    cx.simulate_input(" now");
    assert_eq!(composer_text(&view, cx), "go on now");
    assert!(composer_has_focus(&view, cx));

    click_at(cx, "thread-subagent-row-Scanner");
    draw(cx);
    assert!(!composer_has_focus(&view, cx));
    cx.simulate_input("!");
    assert_eq!(composer_text(&view, cx), "go on now!");
    draw(cx);
    assert_bounds(cx, "subagent-view");
}

#[gpui::test]
async fn pasting_in_the_transcript_goes_to_the_message_field(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &busy_agent(), &app_state, cx);
    let said = answer(&"Selected".repeat(3), cx);
    push_entries(&view, cx, vec![user("one"), said]);

    focus_transcript(cx);
    cx.write_to_clipboard(ClipboardItem::new_string("pasted".to_string()));
    cx.simulate_keystrokes("cmd-v");
    assert_eq!(composer_text(&view, cx), "pasted");
    assert!(composer_has_focus(&view, cx));

    clear(&view, cx);
    click_text(cx, "timeline-row-content-1", 1);
    assert!(!composer_has_focus(&view, cx));
    paste_image(cx, b"png");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "[Image #1] ");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
    assert!(composer_has_focus(&view, cx));
}

#[gpui::test]
async fn own_messages_commands_and_output_are_selected_with_the_mouse(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let mut shell = tool_entry(
        "shell",
        "ls --sort=size --reverse",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        Some(json!({"command": "ls --sort=size --reverse"})),
        None,
    );
    shell.output = Some("a.rs\nb.rs".into());
    push_entries(
        &view,
        cx,
        vec![user(&"Selected".repeat(3)), ThreadEntry::Tool(shell)],
    );
    click_at(cx, "thread-tool-header-1");

    for (selector, expected) in [
        ("message-text-0", "SelectedSelectedSelected"),
        ("command-text", "ls --sort=size --reverse"),
        ("output-text", "a.rs\nb.rs"),
    ] {
        drag_over(cx, selector);
        cx.simulate_keystrokes("cmd-c");
        assert_eq!(copied(cx).as_deref(), Some(expected), "{selector}");
        assert!(
            has_bounds(cx, "thread-tool-body-1"),
            "the step stays open under {selector}"
        );
    }

    click_text(cx, "message-text-0", 2);
    let text = assert_bounds(cx, "message-text-0");
    right_click_at(cx, text.origin + gpui::point(px(24.), px(14.)));
    click_at(cx, "MENU_ITEM-Copy Selection");
    assert_eq!(copied(cx).as_deref(), Some("SelectedSelectedSelected"));

    click_at(cx, "thread-tool-header-1");
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-tool-body-1"),
        "a click on its line still closes the step"
    );
}

#[gpui::test]
async fn a_sent_picture_stays_above_its_message(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("why is ");
    paste_image(cx, b"png");
    paste_image(cx, b"another");
    cx.simulate_input("red?");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
    let text = assert_bounds(cx, "message-text-0");
    let first = assert_bounds(cx, "sent-image-0-1");
    let second = assert_bounds(cx, "sent-image-0-2");
    assert!(first.bottom() <= text.top() && first.right() <= second.left());

    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Because it failed."}}),
    );
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "timeline-row-content-1");
    assert_bounds(cx, "sent-image-0-1");
}

#[gpui::test]
async fn a_picture_sent_before_the_conversation_was_reopened_stays_above_its_message(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let entries = vec![user("why is this red?"), answer("Because it failed.", cx)];
    push_entries(&view, cx, entries);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.entries.set_user_images(
                0,
                vec![Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    b"png".to_vec(),
                ))],
            );
            cx.notify();
        })
    });
    draw(cx);
    let picture = assert_bounds(cx, "sent-image-0-1");
    assert!(picture.bottom() <= assert_bounds(cx, "message-text-0").top());
}

#[gpui::test]
async fn a_long_message_is_folded_until_it_is_opened(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let long = "a line of the log\n".repeat(80);
    push_entries(&view, cx, vec![user(&long), user("a short one")]);
    draw(cx);
    let folded = assert_bounds(cx, "timeline-row-content-0").size.height;
    assert!(folded < px(300.), "{folded:?}");
    assert!(!has_bounds(cx, "show-more-1"));

    right_click(cx, "timeline-row-content-0");
    click_at(cx, "MENU_ITEM-Copy Message");
    assert_eq!(copied(cx).as_deref(), Some(long.as_str()));

    click_at(cx, "show-more-0");
    draw(cx);
    let opened = assert_bounds(cx, "timeline-row-content-0");
    assert!(opened.size.height > px(1200.), "{opened:?}");
    assert_eq!(
        scroll_top(&view, cx),
        (0, px(0.)),
        "what was opened stays where it is"
    );

    let timeline = assert_bounds(cx, "thread-timeline");
    scroll_wheel(cx, timeline.center(), 0., -5000.);
    click_at(cx, "show-less-0");
    draw(cx);
    assert_eq!(
        assert_bounds(cx, "timeline-row-content-0").size.height,
        folded,
        "the message is still in sight"
    );
}

#[gpui::test]
async fn a_message_sent_twice_is_opened_on_its_own(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let long = "a line of the log\n".repeat(80);
    push_entries(&view, cx, vec![user(&long), user(&long)]);
    draw(cx);
    let folded = assert_bounds(cx, "timeline-row-content-0").size.height;
    click_at(cx, "show-more-1");
    draw(cx);
    assert_eq!(
        assert_bounds(cx, "timeline-row-content-0").size.height,
        folded
    );
    assert_bounds(cx, "show-more-0");
    let opened = assert_bounds(cx, "timeline-row-content-1").size.height;
    assert!(opened > px(1200.), "{opened:?}");
}

/// `2/3` as the find bar says it: the match the user is at, and how many there are.
fn find_count(cx: &mut VisualTestContext) -> Option<String> {
    draw(cx);
    draw(cx);
    cx.debug_bounds_with_prefix("thread-find-count-")
        .into_iter()
        .map(|(name, _)| name.trim_start_matches("thread-find-count-").to_string())
        .next()
}

/// Gives the marks of the matches colours that nothing else has.
fn colour_matches(cx: &mut TestAppContext) {
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.theme.experimental_theme_overrides = Some(ThemeStyleContent {
                    colors: ThemeColorsContent {
                        search_match_background: Some("#00ff00ff".into()),
                        search_active_match_background: Some("#ff0000ff".into()),
                        ..Default::default()
                    },
                    ..Default::default()
                });
            });
        });
    });
}

/// Where the marks of the matches are painted, those of the active one last.
fn painted_matches(
    cx: &mut VisualTestContext,
) -> (
    Vec<gpui::Bounds<gpui::Pixels>>,
    Vec<gpui::Bounds<gpui::Pixels>>,
) {
    cx.update(|window, cx| {
        let colors = cx.theme().colors();
        let scale = window.scale_factor();
        let quads = window.painted_quads();
        let painted_in = |color: gpui::Hsla| {
            quads
                .iter()
                .filter(|quad| quad.background.as_solid() == Some(color))
                .map(|quad| quad.bounds.map(|side| px(side.as_f32() / scale)))
                .collect::<Vec<_>>()
        };
        (
            painted_in(colors.search_match_background),
            painted_in(colors.search_active_match_background),
        )
    })
}

fn assert_match_in_sight(cx: &mut VisualTestContext, context: &str) {
    let (_, active) = painted_matches(cx);
    let [found] = active.as_slice() else {
        panic!("{context}: one match is the active one: {active:?}");
    };
    let timeline = assert_bounds(cx, "thread-timeline");
    let composer = assert_bounds(cx, "thread-composer");
    assert!(
        found.top() >= timeline.top() && found.bottom() <= composer.top(),
        "{context}: {found:?} between {:?} and {:?}",
        timeline.top(),
        composer.top()
    );
}

#[gpui::test]
async fn find_goes_through_the_matches_of_the_conversation(cx: &mut TestAppContext) {
    let app_state = init(cx);
    colour_matches(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let filler = |cx: &mut VisualTestContext| answer(&"Some text.\n\n".repeat(80), cx);
    let entries = vec![
        user("Check the build"),
        filler(cx),
        user("And the BUILD again"),
        filler(cx),
        answer("The build is green.", cx),
    ];
    push_entries(&view, cx, entries);
    draw(cx);
    draw(cx);

    cx.simulate_keystrokes("cmd-f");
    draw(cx);
    assert_bounds(cx, "thread-find");
    assert_eq!(find_count(cx), None, "nothing is looked for yet");
    cx.simulate_input("build");
    assert_eq!(composer_text(&view, cx), "");
    assert_eq!(
        find_count(cx).as_deref(),
        Some("3/3"),
        "it starts at what is in sight"
    );
    assert_match_in_sight(cx, "3");

    for (keys, count) in [
        ("enter", "1/3"),
        ("enter", "2/3"),
        ("shift-enter", "1/3"),
        ("shift-enter", "3/3"),
        ("cmd-g", "1/3"),
        ("cmd-shift-g", "3/3"),
    ] {
        cx.simulate_keystrokes(keys);
        assert_eq!(find_count(cx).as_deref(), Some(count), "{keys}");
        assert_match_in_sight(cx, count);
    }
    click_at(cx, "thread-find-next");
    assert_eq!(find_count(cx).as_deref(), Some("1/3"));
    click_at(cx, "thread-find-previous");
    assert_eq!(find_count(cx).as_deref(), Some("3/3"));

    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("nowhere");
    assert_eq!(
        find_count(cx).as_deref(),
        Some("0/0"),
        "the key selects what was looked for, and typing replaces it"
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(find_count(cx).as_deref(), Some("0/0"));

    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("green");
    assert_eq!(find_count(cx).as_deref(), Some("1/1"));
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!has_bounds(cx, "thread-find"));
    assert_eq!(painted_matches(cx), (Vec::new(), Vec::new()));
    assert!(composer_has_focus(&view, cx));
    assert!(
        requests(&launcher, "session/cancel").is_empty(),
        "escape closes the bar and stops nothing"
    );

    focus_transcript(cx);
    cx.simulate_keystrokes("cmd-f");
    draw(cx);
    assert_bounds(cx, "thread-find");
    click_at(cx, "thread-find-close");
    draw(cx);
    assert!(!has_bounds(cx, "thread-find"));
    assert!(!composer_has_focus(&view, cx));
    cx.simulate_keystrokes("home");
    draw(cx);
    assert_eq!(
        scroll_top(&view, cx),
        (0, px(0.)),
        "the transcript has the keyboard again"
    );
}

#[gpui::test]
async fn find_reads_the_messages_as_they_show(cx: &mut TestAppContext) {
    let app_state = init(cx);
    colour_matches(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let mut shell = tool_entry(
        "shell",
        "Run the build",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        None,
        None,
    );
    shell.output = Some("the build failed".into());
    let mut plan = tool_entry(
        "plan",
        "Plan",
        ToolKind::SwitchMode,
        ToolCallStatus::Completed,
        None,
        None,
        None,
    );
    plan.output = Some("Repair **the build**.".into());
    let entries = vec![
        user("Is it the user’s fault?"),
        answer(
            "Check **the build** on [the page](https://example.com/target).",
            cx,
        ),
        ThreadEntry::Thought {
            text: "The build is broken.".to_string(),
            started: Instant::now(),
            duration: Some(Duration::from_secs(1)),
        },
        ThreadEntry::Tool(shell),
        ThreadEntry::Tool(plan),
    ];
    push_entries(&view, cx, entries);
    draw(cx);

    for (query, count) in [
        ("check  THE build", "1/1"),
        ("user's fault", "1/1"),
        ("target", "0/0"),
        ("the build", "1/2"),
    ] {
        cx.simulate_keystrokes("cmd-f");
        cx.simulate_input(query);
        assert_eq!(find_count(cx).as_deref(), Some(count), "{query}");
    }
    cx.simulate_keystrokes("enter");
    assert_eq!(find_count(cx).as_deref(), Some("2/2"));
    assert_match_in_sight(cx, "the plan opens to show its match");
}

#[gpui::test]
async fn find_brings_a_match_deep_in_a_message_into_sight(cx: &mut TestAppContext) {
    let app_state = init(cx);
    colour_matches(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let lines = "a line of the log\n".repeat(80);
    let paragraphs = "Some text.\n\n".repeat(80);
    let entries = vec![
        user(&format!("{lines}a needle\n{lines}")),
        answer(&format!("{paragraphs}A needle.\n\n{paragraphs}"), cx),
    ];
    push_entries(&view, cx, entries);
    draw(cx);
    assert_eq!(painted_rows(cx).first(), Some(&1), "the end is in sight");

    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("needle");
    assert_eq!(find_count(cx).as_deref(), Some("2/2"));
    assert_match_in_sight(cx, "in the answer");
    cx.simulate_keystrokes("enter");
    assert_eq!(find_count(cx).as_deref(), Some("1/2"));
    assert_match_in_sight(cx, "in the message that was folded");
}

#[gpui::test]
async fn find_follows_what_the_agent_writes(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    push_entries(&view, cx, vec![user("one word")]);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("word");
    assert_eq!(find_count(cx).as_deref(), Some("1/1"));

    let more = answer("Another word, and a last word.", cx);
    push_entries(&view, cx, vec![more]);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(
        find_count(cx).as_deref(),
        Some("1/3"),
        "the match the user is at stays the active one"
    );
}

#[gpui::test]
async fn an_open_find_bar_draws_nothing_while_nothing_changes(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    push_entries(&view, cx, vec![user("one word and another word")]);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("word");
    assert_eq!(find_count(cx).as_deref(), Some("1/2"));
    let let_time_pass = |cx: &mut VisualTestContext| {
        for _ in 0..20 {
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
        }
    };
    let renders =
        |cx: &mut VisualTestContext| view.read_with(cx, |view, cx| view.timeline.read(cx).renders);
    let_time_pass(cx);
    let before = renders(cx);
    let_time_pass(cx);
    assert_eq!(renders(cx), before);
    assert_eq!(find_count(cx).as_deref(), Some("1/2"));
}

// Tool calls, notices and failures

#[gpui::test]
async fn a_tools_file_opens_in_the_editor(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let edit = edit_tool("edit", "/code/app/a.rs", 2);
    push_entries(&view, cx, vec![edit]);
    let windows = cx.windows().len();
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"a.rs": "one\n", "b.rs": "two\n"}))
        .await;
    click_at(cx, "thread-tool-location-0");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), windows + 1);
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-tool-body-0"),
        "the name of the file does not open the card as well"
    );

    let mut edit = edit_tool("two", "/code/app/a.rs", 2);
    let other = edit_tool("other", "/code/app/b.rs", 2);
    if let (ThreadEntry::Tool(edit), ThreadEntry::Tool(other)) = (&mut edit, other) {
        edit.diffs.extend(other.diffs);
    }
    push_entries(&view, cx, vec![edit]);
    click_at(cx, "thread-steps-0");
    click_at(cx, "thread-tool-header-1");
    draw(cx);
    let name = cx
        .debug_bounds_with_prefix("tool-two-")
        .into_iter()
        .map(|(name, _)| name)
        .rfind(|name| name.ends_with("-file"))
        .expect("the body names its files");
    click_at(cx, &name);
    let editor_window = cx
        .windows()
        .into_iter()
        .find_map(|window| window.downcast::<workspace::MultiWorkspace>())
        .expect("the editor is open");
    let title = editor_window
        .update(cx, |multi_workspace, _, cx| {
            let workspace = multi_workspace.workspace().read(cx);
            let item = workspace.active_item(cx).expect("a file is open");
            item.tab_content_text(0, cx).to_string()
        })
        .expect("the window is open");
    assert_eq!(title, "/code/app/b.rs");
}

#[gpui::test]
async fn a_steps_file_opens_at_the_line_the_agent_sent(cx: &mut TestAppContext) {
    let app_state = init(cx);
    cx.update(|cx| workspace::init(app_state.clone(), cx));
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"a.rs": "one\ntwo\nthree\nfour\n"}))
        .await;
    let launcher = idle_agent();
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "read", "title": "Read a.rs",
            "kind": "read", "status": "completed",
            "locations": [{"path": "/code/app/a.rs", "line": 2}]}),
    );
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "read",
            "locations": [{"path": "/code/app/a.rs", "line": 3}]}),
    );
    cx.run_until_parked();
    click_at(cx, "thread-tool-location-0");
    assert_eq!(opened_editor(cx), ("a.rs".to_string(), 2), "the third line");
}

#[gpui::test]
async fn a_permission_card_for_an_edit_names_the_file_before_it_is_allowed(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.ask(
                "ask-1",
                "session/request_permission",
                json!({
                    "sessionId": "session-1",
                    "toolCall": {"toolCallId": "edit", "title": "Edit files", "kind": "edit",
                        "status": "pending", "content": [
                            {"type": "diff", "path": "/code/app/src/main.rs",
                                "oldText": "old\n", "newText": "new\n"}]},
                    "options": permission_options(),
                }),
            ),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let long = answer(&"A paragraph of the answer.\n\n".repeat(80), cx);
    push_entries(&view, cx, vec![user("before"), long]);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    draw(cx);
    draw(cx);
    assert!(!has_bounds(cx, "permission-card-0"));
    assert_bounds(cx, "tool-edit-0-file");

    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(0, cx))
    });
    draw(cx);
    draw(cx);
    let card = assert_bounds(cx, "permission-card-0");
    let path = assert_bounds(cx, "permission-\"ask-1\"-0-file");
    assert!(card.contains(&path.center()));
}

#[gpui::test]
async fn a_permission_card_for_a_described_command_shows_the_command(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.ask(
                "ask-1",
                "session/request_permission",
                json!({
                    "sessionId": "session-1",
                    "toolCall": {"toolCallId": "run", "title": "rm -rf target",
                        "kind": "execute", "status": "pending", "content": [
                            {"type": "content", "content":
                                {"type": "text", "text": "Remove the build"}}]},
                    "options": permission_options(),
                }),
            ),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let long = answer(&"A paragraph of the answer.\n\n".repeat(80), cx);
    push_entries(&view, cx, vec![user("before"), long]);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    draw(cx);
    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(0, cx))
    });
    draw(cx);
    draw(cx);
    let card = assert_bounds(cx, "permission-card-0");
    assert!(card.contains(&assert_bounds(cx, "permission-title-0").center()));
    assert_bounds(cx, "permission-details-0");
}

#[gpui::test]
async fn an_expanded_edit_card_leaves_out_redundant_output(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let mut repeated = edit_tool("repeat", "/code/app/a.rs", 2);
    if let ThreadEntry::Tool(tool) = &mut repeated {
        tool.output = Some("[a.rs]\n1:line 0\n2:line 1".into());
    }
    let mut succeeded = edit_tool("success", "/code/app/b.rs", 2);
    if let ThreadEntry::Tool(tool) = &mut succeeded {
        tool.output = Some("Replaced text in /code/app/b.rs".into());
    }
    push_entries(&view, cx, vec![repeated, succeeded]);
    draw(cx);
    click_at(cx, "thread-steps-0");
    draw(cx);
    click_at(cx, "thread-tool-header-0");
    draw(cx);
    assert_bounds(cx, "diff-card");
    assert!(
        !has_bounds(cx, "thread-output"),
        "the diff already shows the new content"
    );
    click_at(cx, "thread-tool-header-1");
    draw(cx);
    assert_bounds(cx, "diff-card");
    assert!(
        !has_bounds(cx, "thread-output"),
        "the diff already says the edit succeeded"
    );
}

#[gpui::test]
async fn an_edit_card_leaves_out_the_numbered_lines_around_the_edit(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let edit = |id: &str, output: &str| {
        let mut entry = edit_tool(id, "/code/app/sum.py", 0);
        if let ThreadEntry::Tool(tool) = &mut entry {
            tool.diffs = vec![crate::thread::ComputedDiff::new(crate::thread::FileDiff {
                path: PathBuf::from("/code/app/sum.py"),
                old_text: Some("def add(a, b):\n    return a - b\n\nprint(add(1, 2))\n".into()),
                new_text: "def add(a, b):\n    return a + b\n\nprint(add(1, 2))\n".into(),
            })];
            tool.output = Some(output.to_string().into());
        }
        entry
    };
    push_entries(
        &view,
        cx,
        vec![
            edit(
                "around",
                "[src/sum.py]\n1:def add(a, b):\n2:    return a + b",
            ),
            edit("other", "[src/sum.py]\n1:def add(a, b):\n2:   return a + b"),
        ],
    );
    draw(cx);
    click_at(cx, "thread-steps-0");
    draw(cx);
    click_at(cx, "thread-tool-header-0");
    draw(cx);
    assert_bounds(cx, "diff-card");
    assert!(!has_bounds(cx, "thread-output"));
    click_at(cx, "thread-tool-header-0");
    click_at(cx, "thread-tool-header-1");
    draw(cx);
    assert_bounds(cx, "thread-output");
}

fn click_first_line(cx: &mut VisualTestContext, selector: &str) {
    draw(cx);
    let bounds = assert_bounds(cx, selector);
    cx.simulate_click(
        bounds.origin + gpui::point(px(10.), px(10.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
}

#[gpui::test]
async fn an_answer_keeps_the_line_breaks_of_the_agent(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let flat = answer("1 2 3 4", cx);
    let lines = answer("1\n2\n3\n4", cx);
    push_entries(&view, cx, vec![flat, lines]);
    draw(cx);
    let flat = assert_bounds(cx, "timeline-row-content-0");
    let lines = assert_bounds(cx, "timeline-row-content-1");
    assert!(
        lines.size.height > flat.size.height + px(30.),
        "{lines:?} against {flat:?}"
    );
}

#[gpui::test]
async fn a_long_notice_wraps_inside_its_row(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let notice = |text: String| ThreadEntry::Notice {
        text: text.into(),
        is_error: false,
    };
    push_entries(
        &view,
        cx,
        vec![
            notice("Short".into()),
            notice("a long explanation ".repeat(60)),
        ],
    );
    draw(cx);
    let short = assert_bounds(cx, "notice-text-0");
    let long = assert_bounds(cx, "notice-text-1");
    let row = assert_bounds(cx, "timeline-row-content-1");
    assert!(long.right() <= row.right(), "{long:?} in {row:?}");
    assert!(long.size.height > short.size.height * 1.5, "{long:?}");
}

/// A click on a web link asks first.
fn open_from_menu(cx: &mut VisualTestContext) {
    draw(cx);
    assert_eq!(cx.opened_url(), None);
    click_at(cx, "MENU_ITEM-Open in Browser");
}

#[gpui::test]
async fn a_plan_in_a_tool_card_is_read_as_markdown(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    let mut plan = tool_entry(
        "plan",
        "Approve Plan",
        ToolKind::SwitchMode,
        ToolCallStatus::Completed,
        None,
        None,
        None,
    );
    plan.output = Some("[The plan](https://example.com/plan)\n\n- add `mul`".into());
    push_entries(&view, cx, vec![ThreadEntry::Tool(plan)]);
    click_at(cx, "thread-tool-header-0");
    click_first_line(cx, "thread-plan-0");
    open_from_menu(cx);
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/plan"));
    assert!(!has_bounds(cx, "thread-output"));
}

#[gpui::test]
async fn a_refused_plan_stays_in_its_card(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let plan = "[The plan](https://example.com/plan)\n\n- add `mul`";
    let refusal = "The user doesn't want to proceed with this tool use.";
    for update in [
        json!({"sessionUpdate": "tool_call", "toolCallId": "plan", "title": "Approve Plan",
            "kind": "switch_mode", "status": "pending", "rawInput": {}, "content": []}),
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "plan",
            "rawInput": {"plan": plan},
            "content": [{"type": "content", "content": {"type": "text", "text": plan}}]}),
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "plan", "status": "failed",
            "rawOutput": refusal,
            "content": [{"type": "content", "content": {"type": "text", "text": refusal}}]}),
    ] {
        launcher.agent().update("session-1", update);
    }
    cx.run_until_parked();
    draw(cx);
    if !has_bounds(cx, "thread-plan-0") {
        click_at(cx, "thread-tool-header-0");
    }
    click_first_line(cx, "thread-plan-0");
    open_from_menu(cx);
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/plan"));
}

#[gpui::test]
async fn an_opened_subagent_shows_its_task_once_and_its_reply(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::Omp, &idle_agent(), &app_state, cx);
    let task = tool_entry(
        "task",
        "task",
        ToolKind::Other,
        ToolCallStatus::Completed,
        Some("task"),
        None,
        Some(json!({"details": {
            "progress": [{"index": 0, "id": "Reader", "agent": "scout", "status": "completed",
                "assignment": "# Target\nREADME.md\n# Change\nNone"}],
            "results": [{"index": 0, "id": "Reader",
                "output": "[The report](https://example.com/report)"}]
        }})),
    );
    push_entries(&view, cx, vec![ThreadEntry::Tool(task)]);
    draw(cx);
    let line = assert_bounds(cx, "thread-tool-0");
    assert!(line.size.height < px(40.), "one line: {line:?}");

    click_at(cx, "thread-tool-header-0");
    draw(cx);
    assert!(!has_bounds(cx, "thread-tool-0"), "the view took its place");
    assert_bounds(cx, "thread-child-task-Reader");
    click_first_line(cx, "thread-child-report-text-Reader");
    open_from_menu(cx);
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://example.com/report")
    );
}

#[gpui::test]
async fn a_child_sessions_messages_and_thoughts_are_markdown(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "title": "Scanner", "state": {"background": [], "state": "running"}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "**Looking**"}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "[The spec](https://example.com/spec)"}}),
    );
    cx.run_until_parked();
    click_at(cx, "thread-child-0-child-1");
    draw(cx);
    assert_bounds(cx, "thread-child-said-child-1-Thought(0)");
    click_first_line(cx, "thread-child-said-child-1-Message(1)");
    open_from_menu(cx);
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/spec"));
}

#[gpui::test]
async fn the_context_ring_has_a_track_that_shows_on_light_themes(cx: &mut TestAppContext) {
    init(cx);
    cx.update(|cx| {
        let colors = cx.theme().colors();
        assert_eq!(super::composer::context_ring_track(cx), colors.border);
        assert_ne!(
            super::composer::context_ring_track(cx),
            colors.border_variant
        );
    });
}

#[gpui::test]
async fn failures_can_be_copied_and_retried(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        if method(message) == Some("initialize") {
            agent.fail(&message["id"], "no such agent");
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let reason = view.read_with(cx, |view, cx| match &view.thread.read(cx).status {
        ThreadStatus::Failed(reason) => reason.to_string(),
        status => panic!("the session should have failed, but is {status:?}"),
    });
    let retried = std::rc::Rc::new(std::cell::Cell::new(false));
    cx.update(|_, cx| {
        let retried = retried.clone();
        cx.on_action(move |_: &crate::RetrySession, _| retried.set(true));
    });
    click_at(cx, "copy-failure");
    assert_eq!(copied(cx), Some(reason));
    click_at(cx, "retry-session");
    assert!(retried.get());
}

#[gpui::test]
async fn an_error_notice_can_be_copied(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    push_entries(
        &view,
        cx,
        vec![ThreadEntry::Notice {
            text: "It went wrong".into(),
            is_error: true,
        }],
    );
    draw(cx);
    let button = assert_bounds(cx, "copy-notice-0");
    cx.simulate_mouse_move(button.center(), None, Modifiers::none());
    click_at(cx, "copy-notice-0");
    assert_eq!(copied(cx).as_deref(), Some("It went wrong"));
}

#[gpui::test]
async fn a_running_subagent_can_be_stopped(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.update(
                "session-1",
                json!({"sessionUpdate": "subagent_update", "sessionId": "child-1", "title": "Scout",
                    "capabilities": {"cancel": {}}, "state": {"background": [], "state": "running"}}),
            ),
            _ => {}
        }
    }));
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    draw(cx);
    click_at(cx, "thread-subagent-row-child-1");
    click_at(cx, "stop-subagent-child-1");
    let cancelled = requests(&launcher, "session/cancel");
    assert_eq!(cancelled, [json!({"sessionId": "child-1"})]);
}

// The composer

fn session_options() -> Value {
    json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "opus",
         "options": [{"value": "opus", "name": "Opus"}, {"value": "haiku", "name": "Haiku"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "ask",
         "options": [{"value": "ask", "name": "Ask"}, {"value": "code", "name": "Code"}]},
        {"id": "effort", "name": "Thinking", "category": "thought_level", "type": "select",
         "currentValue": "low",
         "options": [{"value": "low", "name": "Low"}, {"value": "high", "name": "High"}]},
    ])
}

#[gpui::test]
async fn the_model_list_scrolls_to_a_current_model_far_down(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let options = (0..60)
        .map(|index| {
            json!({
                "value": format!("anthropic/model-{index}"),
                "name": format!("Model {index}"),
            })
        })
        .collect::<Vec<_>>();
    let launcher = agent(
        json!([]),
        json!([{
            "id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": "anthropic/model-55", "options": options,
        }]),
    );
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    open_popover(cx, "thread-model-picker");
    draw(cx);
    assert_bounds(cx, "model-choice-anthropic/model-55");
}

#[gpui::test]
async fn the_mode_and_thinking_menus_switch_the_session(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), session_options());
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    for (trigger, item, option, value) in [
        ("thread-option-mode", "Code", "mode", "code"),
        ("thread-option-effort", "High", "effort", "high"),
    ] {
        open_popover(cx, trigger);
        click_at(cx, &format!("MENU_ITEM-{item}"));
        let request = requests(&launcher, "session/set_config_option")
            .pop()
            .expect("the agent is asked");
        assert_eq!(request["configId"], json!(option));
        assert_eq!(request["value"], json!(value));
    }
}

#[gpui::test]
async fn the_model_menu_opens_from_its_button(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), session_options());
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    open_popover(cx, "thread-model-picker");
    cx.simulate_input("haiku");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "", "the list has the focus");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let request = requests(&launcher, "session/set_config_option")
        .pop()
        .expect("the agent is asked");
    assert_eq!(request["value"], json!("haiku"));
}

#[gpui::test]
async fn a_suggestion_is_taken_with_a_click(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(
        json!([{"name": "compact", "description": "Summarize"}, {"name": "review", "description": "Look"}]),
        json!([]),
    );
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("/rev");
    click_at(cx, "suggestion-0");
    assert_eq!(composer_text(&view, cx), "/review ");
}

#[gpui::test]
async fn the_suggestions_appear_without_motion_while_typing(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(
        json!([{"name": "compact", "description": "Summarize"}, {"name": "review", "description": "Look"}]),
        json!([]),
    );
    let (_, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.update(|_, cx| {
        ui::enable_surface_motion(true, cx);
        // The smooth caret runs on the real clock and draws a trail while it moves.
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings
                    .editor
                    .cursor_animation
                    .get_or_insert_default()
                    .enabled = Some(false);
            });
        });
    });
    cx.simulate_input("/");
    // Only the list and its surface: the caret under it comes and goes with the real clock.
    let list_quads = |cx: &mut VisualTestContext| {
        draw(cx);
        let surface = assert_bounds(cx, "composer-suggestion-list").dilate(px(6.));
        cx.update(|window, _| {
            let surface = surface.scale(window.scale_factor());
            window
                .painted_quads()
                .iter()
                .filter(|quad| {
                    surface.contains(&quad.bounds.origin)
                        && surface.contains(&quad.bounds.bottom_right())
                })
                .count()
        })
    };
    let first = list_quads(cx);
    assert!(first > 0, "the list is drawn");
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    assert_eq!(
        list_quads(cx),
        first,
        "the whole list is there from its first frame"
    );
}

#[gpui::test]
async fn the_suggestions_stay_where_the_wheel_scrolled_them(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let commands = (0..20)
        .map(|index| json!({"name": format!("command-{index:02}"), "description": "Run it"}))
        .collect::<Vec<_>>();
    let launcher = agent(json!(commands), json!([]));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("/");
    draw(cx);
    let first = assert_bounds(cx, "suggestion-0");
    scroll_wheel(cx, first.center(), 0., -first.size.height.as_f32() * 5.);
    draw(cx);
    draw(cx);
    assert!(!has_bounds(cx, "suggestion-0"), "the list stays scrolled");
    assert_bounds(cx, "suggestion-8");
}

#[gpui::test]
async fn the_last_suggestion_is_in_full_view(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let commands = (0..5)
        .map(|index| json!({"name": format!("command-{index}"), "description": "Run it"}))
        .collect::<Vec<_>>();
    let launcher = agent(json!(commands), json!([]));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("/command-");
    cx.run_until_parked();
    draw(cx);
    let list = assert_bounds(cx, "composer-suggestion-list");
    let first = assert_bounds(cx, "suggestion-0");
    let last = assert_bounds(cx, "suggestion-4");
    assert!(
        first.top() >= list.top() && last.bottom() <= list.bottom(),
        "{first:?} and {last:?} in {list:?}"
    );
}

#[gpui::test]
async fn enter_sends_a_command_typed_in_full_and_tab_completes_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let commands = json!([{"name": "context", "description": "Show the context"}]);
    {
        let launcher = agent(commands.clone(), json!([]));
        let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
        cx.simulate_input("/context");
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        assert_eq!(composer_text(&view, cx), "/context ");
        assert!(prompts(&launcher).is_empty());
    }

    let launcher = agent(commands, json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("/context");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "/context"}])]
    );
    assert_eq!(composer_text(&view, cx), "");
}

#[gpui::test]
async fn images_are_attached_from_disk(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"promptCapabilities": {"image": true}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }));
    app_state
        .fs
        .as_fake()
        .insert_tree(
            "/shots",
            json!({"one.png": "png", "two.jpg": "jpeg", "notes.txt": "notes"}),
        )
        .await;
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("Look at ");
    press_composer_menu(cx, "Attach files…");
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && options.multiple && !options.directories);
        Some(vec![
            "/shots/one.png".into(),
            "/shots/two.jpg".into(),
            "/shots/notes.txt".into(),
        ])
    });
    cx.run_until_parked();
    assert_eq!(
        composer_text(&view, cx),
        "Look at [Image #1] [Image #2] @/shots/notes.txt "
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let sent = prompts(&launcher);
    let blocks = sent[0].as_array().expect("the prompt has blocks");
    let types = blocks
        .iter()
        .filter(|block| block["type"] == "image")
        .map(|block| block["mimeType"].clone())
        .collect::<Vec<_>>();
    assert_eq!(types, [json!("image/png"), json!("image/jpeg")]);
    assert!(
        blocks
            .iter()
            .any(|block| block["type"] == "resource_link"
                && block["uri"] == "file:///shots/notes.txt"),
        "the other file is linked: {blocks:?}"
    );

    press_composer_menu(cx, "Attach files…");
    cx.simulate_path_prompt_response(|_| {
        Some(vec!["/shots/missing.txt".into(), "/shots/one.png".into()])
    });
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "[Image #1] ");
    assert!(cx.has_pending_prompt(), "the reason is shown");
}

#[gpui::test]
async fn agents_without_images_get_a_picked_picture_mentioned(cx: &mut TestAppContext) {
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree("/shots", json!({"one.png": "png"}))
        .await;
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    press_composer_menu(cx, "Attach files…");
    cx.simulate_path_prompt_response(|_| Some(vec!["/shots/one.png".into()]));
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "@/shots/one.png ");
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
}

#[gpui::test]
async fn the_context_ring_tells_its_numbers(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    draw(cx);
    assert!(!has_bounds(cx, "context-usage"));
    let composer = assert_bounds(cx, "thread-composer");
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "usage_update", "used": 9000, "size": 100000}),
    );
    cx.run_until_parked();
    draw(cx);
    let ring = assert_bounds(cx, "context-usage");
    assert!(assert_bounds(cx, "thread-composer").contains(&ring.center()));
    assert_eq!(
        assert_bounds(cx, "thread-composer").size.height,
        composer.size.height,
        "the ring takes no height of its own"
    );
    let usage = view.read_with(cx, |view, cx| view.composer_area.read(cx).context_usage(cx));
    assert_eq!(
        usage,
        Some((9., "Context: 9K of 100K tokens (9%)".to_string()))
    );
}

#[gpui::test]
async fn cmd_period_stops_the_turn(cx: &mut TestAppContext) {
    let app_state = init(cx);
    {
        let launcher = careful_agent(Value::Null);
        let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
        cx.simulate_input("go");
        cx.simulate_keystrokes("enter");
        cx.simulate_keystrokes("cmd-.");
        cx.run_until_parked();
        assert_eq!(requests(&launcher, "session/cancel").len(), 1);
    }

    let launcher = careful_agent(Value::Null);
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    focus_transcript(cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/cancel").len(), 1);
}

#[gpui::test]
async fn stop_shows_at_once_while_kiro_has_not_started(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "_meta": {"kiro": {"extensionMethods": []}}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            _ => {}
        }
    }));
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "footer-status");
    assert!(!has_bounds(cx, "footer-stopping"));

    cx.simulate_keystrokes("cmd-.");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "footer-stopping");
    assert!(requests(&launcher, "session/cancel").is_empty());

    cx.simulate_keystrokes("cmd-.");
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/cancel").len(), 1);
}

#[gpui::test]
async fn closing_the_history_returns_to_the_message_field(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(&view, cx, vec![user("old")]);
    open_composer_menu(cx);
    open_popover(cx, "MENU_ITEM-New conversation");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_input("next");
    assert_eq!(composer_text(&view, cx), "next");
}

#[gpui::test]
async fn the_history_button_starts_a_new_conversation(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(&view, cx, vec![user("old")]);
    open_composer_menu(cx);
    open_popover(cx, "MENU_ITEM-New conversation");
    view.read_with(cx, |view, cx| {
        assert!(view.composer_area.read(cx).history_menu.is_deployed())
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/new").len(), 2);
    view.read_with(cx, |view, cx| {
        assert!(view.thread.read(cx).entries.is_empty())
    });
}

fn talking_agent(commands: Value, config_options: Value) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => {
                agent.respond(
                    id,
                    json!({"sessionId": "session-1", "configOptions": config_options}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "available_commands_update",
                        "availableCommands": commands}),
                );
            }
            _ => {}
        }
    }))
}

fn named_commands(names: &[&str]) -> Value {
    names
        .iter()
        .map(|name| json!({"name": name, "description": "Run it"}))
        .collect()
}

#[gpui::test]
async fn a_narrow_window_gives_the_review_panel_the_whole_conversation(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(px(600.), px(700.)));
    push_entries(
        &view,
        cx,
        (0..60)
            .map(|index| user(&format!("message {index}")))
            .collect(),
    );
    draw(cx);
    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(10, cx));
    });
    draw(cx);
    let scrolled = scroll_top(&view, cx);
    let composer_has_focus = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, cx| {
            view.composer().focus_handle(cx).is_focused(window)
        })
    };
    assert!(composer_has_focus(&view, cx));

    for closes_with_button in [false, true] {
        cx.simulate_keystrokes("cmd-shift-r");
        draw(cx);
        draw(cx);
        assert!(!has_bounds(cx, "thread-island"), "the panel covers it");
        let panel = assert_bounds(cx, "agents-inspector");
        assert!(panel.size.width > px(590.), "{panel:?}");
        assert!(!composer_has_focus(&view, cx));
        if closes_with_button {
            click_at(cx, "inspector-close");
        } else {
            cx.simulate_keystrokes("cmd-shift-r");
        }
        draw(cx);
        assert_bounds(cx, "thread-island");
        assert_eq!(scroll_top(&view, cx), scrolled);
        assert!(composer_has_focus(&view, cx));
    }

    cx.simulate_keystrokes("cmd-shift-r");
    draw(cx);
    cx.simulate_resize(gpui::size(px(1400.), px(700.)));
    draw(cx);
    draw(cx);
    let panel = assert_bounds(cx, "agents-inspector");
    let conversation = assert_bounds(cx, "thread-island");
    assert!(conversation.right() <= panel.left(), "side by side again");
    assert!(!has_bounds(cx, "inspector-close"));
    assert!(composer_has_focus(&view, cx));
}

#[gpui::test]
async fn a_narrow_composer_shrinks_its_drop_downs_and_keeps_the_footer_on_one_line(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let option = |id: &str, category: &str, name: &str| {
        json!({"id": id, "name": id, "category": category, "type": "select",
            "currentValue": "first",
            "options": [{"value": "first", "name": name}, {"value": "other", "name": "Other"}]})
    };
    let options = json!([
        option("model", "model", "Luna five point six"),
        option("mode", "mode", "Bypass permissions"),
        option("effort", "thought_level", "Extra high effort"),
        option("tier", "other", "Standard tier"),
        option("style", "other", "Default style"),
    ]);
    let launcher = agent(json!([]), options);
    let (view, cx) = open(Harness::Codex, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(400.), px(700.)));
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.credits = Some(1234.5);
            thread.cost = Some(crate::thread::SessionCost {
                amount: 123.45,
                currency: "USD".into(),
            });
            thread.last_turn = Some(TurnStats {
                duration: Duration::from_secs(1),
                output_tokens: Some(19_300),
                ..TurnStats::default()
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    let composer = assert_bounds(cx, "thread-composer");
    let picker = assert_bounds(cx, "thread-model-picker");
    for selector in [
        "thread-option-mode",
        "thread-option-effort",
        "thread-option-tier",
        "thread-option-style",
    ] {
        let option = assert_bounds(cx, selector);
        assert_eq!(option.top(), picker.top(), "{selector} stays on one line");
        assert!(option.right() <= composer.right(), "{selector}: {option:?}");
    }
    let footer = assert_bounds(cx, "session-footer");
    assert_eq!(footer.size.height, px(30.), "one line: {footer:?}");
    let folder = assert_bounds(cx, "footer-folder");
    assert!(folder.right() <= footer.right(), "{folder:?} in {footer:?}");
    let branch = assert_bounds(cx, "footer-branch");
    assert!(branch.right() <= footer.right(), "{branch:?} in {footer:?}");
    assert!(!has_bounds(cx, "footer-credits"), "not on the line");
}

#[gpui::test]
async fn narrow_activity_rows_keep_their_buttons_and_cut_their_text(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(280.), px(700.)));
    change_files(&launcher, &["a.rs"], cx);
    type_and_send(
        cx,
        &["first", "a queued message that is far too long for the row"],
    );
    draw(cx);
    draw(cx);
    let composer = assert_bounds(cx, "thread-composer");
    for selector in ["review-changes", "thread-queue-remove-0"] {
        let button = assert_bounds(cx, selector);
        assert!(button.right() <= composer.right(), "{selector}: {button:?}");
    }
    let text = assert_bounds(cx, "thread-queue-text-0");
    assert!(text.size.width >= px(40.), "{text:?}");
}

#[gpui::test]
async fn the_suggestions_cover_the_queued_messages_without_cutting_them(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let commands = named_commands(&[
        "one", "two", "three", "four", "five", "six", "seven", "eight",
    ]);
    let launcher = talking_agent(commands, json!([]));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(900.), px(600.)));
    change_files(&launcher, &["a.rs"], cx);
    type_and_send(cx, &["first", "second", "third"]);
    draw(cx);
    draw(cx);
    let row = assert_bounds(cx, "thread-queue-item-1");
    cx.simulate_input("/");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    let list = assert_bounds(cx, "composer-suggestion-list");
    assert!(list.bottom() <= assert_bounds(cx, "thread-composer").top());
    assert_eq!(assert_bounds(cx, "thread-queue-item-1"), row);
}

#[gpui::test]
async fn a_finished_plan_shows_only_in_the_turn_that_finished_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::Omp, &idle_agent(), &app_state, cx);
    let set_status = |status: ThreadStatus, cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            view.thread.update(cx, |thread, cx| {
                thread.status = status;
                cx.notify();
            });
        });
        cx.run_until_parked();
        draw(cx);
    };
    let working = || ThreadStatus::Working {
        since: Instant::now(),
    };
    set_status(working(), cx);
    set_plan(&view, cx, plan(&[("Read", PlanEntryStatus::InProgress)]));
    set_plan(&view, cx, plan(&[("Read", PlanEntryStatus::Completed)]));
    draw(cx);
    assert_bounds(cx, "thread-plan");
    set_status(ThreadStatus::Idle, cx);
    assert!(!has_bounds(cx, "thread-plan"));
    set_status(working(), cx);
    assert!(!has_bounds(cx, "thread-plan"), "it was finished before");
}

#[gpui::test]
async fn enter_sends_an_unknown_command_as_typed(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let commands = named_commands(&["aws-billing-and-cost-management", "context", "aws-cost"]);
    {
        let launcher = agent(commands.clone(), json!([]));
        let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
        cx.simulate_input("/cost");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(
            prompts(&launcher),
            [json!([{"type": "text", "text": "/cost"}])]
        );
        cx.simulate_input("/cost");
        cx.simulate_keystrokes("tab");
        assert_eq!(
            composer_text(&view, cx),
            "/aws-billing-and-cost-management "
        );
    }

    let launcher = agent(commands, json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("/cost");
    cx.run_until_parked();
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "/aws-cost ");
    assert!(prompts(&launcher).is_empty());
}

#[gpui::test]
async fn codex_offers_its_skills_in_the_middle_of_a_message(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(named_commands(&["$aws-amplify", "review"]), json!([]));
    let (view, cx) = open(Harness::Codex, &launcher, &app_state, cx);
    cx.simulate_input("use $aws-a");
    cx.run_until_parked();
    assert_eq!(suggested(&view, cx), ["$aws-amplify"]);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "use $aws-amplify ");
    assert!(prompts(&launcher).is_empty());
}

#[gpui::test]
async fn a_taken_suggestion_is_part_of_the_editors_history(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(named_commands(&["review"]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("/rev");
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.composer().update(cx, |editor, cx| {
            editor.buffer().update(cx, |buffer, cx| {
                buffer.finalize_last_transaction(cx);
                if let Some(buffer) = buffer.as_singleton() {
                    buffer.update(cx, |buffer, _| {
                        buffer.set_group_interval(Duration::from_secs(600))
                    });
                }
            });
        });
    });
    cx.simulate_keystrokes("tab");
    cx.simulate_input("x");
    view.update(cx, |view, cx| {
        view.composer().update(cx, |editor, cx| {
            assert_eq!(editor.text(cx), "/review x");
            let transaction = editor
                .buffer()
                .read(cx)
                .last_transaction_id(cx)
                .expect("the text was typed");
            assert!(
                editor.modify_transaction_selection_history(transaction, |_| {}),
                "the editor knows the transaction the typing joined"
            );
        });
    });
}

#[gpui::test]
async fn headings_in_a_subagents_task_are_as_small_as_its_text(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::Omp, &idle_agent(), &app_state, cx);
    let words = "word ".repeat(150);
    let task = |id: &str, assignment: String| {
        ThreadEntry::Tool(tool_entry(
            id,
            "task",
            ToolKind::Other,
            ToolCallStatus::Completed,
            Some("task"),
            None,
            Some(
                json!({"details": {"progress": [{"index": 0, "id": id, "agent": "scout",
                "status": "completed", "assignment": assignment}]}}),
            ),
        ))
    };
    push_entries(
        &view,
        cx,
        vec![
            task("Plain", words.clone()),
            task("Heading", format!("# {words}")),
        ],
    );
    click_at(cx, "thread-tool-header-0");
    draw(cx);
    let plain = assert_bounds(cx, "thread-child-task-Plain");
    click_at(cx, "subagent-back");
    click_at(cx, "thread-tool-header-1");
    draw(cx);
    let heading = assert_bounds(cx, "thread-child-task-Heading");
    assert!(
        heading.size.height < plain.size.height * 1.5,
        "{heading:?} against {plain:?}"
    );
}

#[gpui::test]
async fn a_child_sessions_reply_is_markdown(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "title": "Greeter", "state": {"background": [], "state": "running"}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "session_message", "messageId": "m1",
            "senderSessionId": "child-1", "recipientSessionId": "session-1",
            "content": [{"type": "text", "text": "[hello](https://example.com/hello)"}]}),
    );
    cx.run_until_parked();
    click_at(cx, "thread-child-0-child-1");
    click_first_line(cx, "thread-child-report-text-child-1");
    open_from_menu(cx);
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://example.com/hello")
    );
}

#[gpui::test]
async fn an_approval_takes_the_room_of_a_covering_panel(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(600.), px(700.)));
    draw(cx);
    cx.simulate_keystrokes("cmd-shift-r");
    draw(cx);
    draw(cx);
    assert!(!has_bounds(cx, "thread-island"));

    launcher.agent().ask(
        "ask-1",
        "session/request_permission",
        json!({"sessionId": "session-1",
            "toolCall": {"toolCallId": "danger", "title": "rm -rf target",
                "kind": "execute", "status": "pending"},
            "options": permission_options()}),
    );
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert_bounds(cx, "thread-island");
    assert!(!has_bounds(cx, "agents-inspector"));
    cx.simulate_keystrokes("cmd-y");
    cx.run_until_parked();
    assert_eq!(chosen(&launcher), [json!("yes")]);
    draw(cx);
    draw(cx);
    assert_bounds(cx, "agents-inspector");
    assert!(!has_bounds(cx, "thread-island"), "the panel is back");
    view.update_in(cx, |view, _, _| assert!(view.review_open));
}

#[gpui::test]
async fn closing_a_covering_panel_opened_from_outside_gives_the_composer_the_focus(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(px(600.), px(700.)));
    draw(cx);
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle, cx);
        view.show_panel(window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert!(!has_bounds(cx, "thread-island"));
    click_at(cx, "inspector-close");
    draw(cx);
    view.update_in(cx, |view, window, cx| {
        assert!(view.composer().focus_handle(cx).is_focused(window));
    });
}

#[gpui::test]
async fn a_child_sessions_task_is_markdown(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "title": "Scanner", "state": {"background": [], "state": "running"}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "session_message", "messageId": "m1",
            "senderSessionId": "session-1", "recipientSessionId": "child-1",
            "content": [{"type": "text", "text": "[The task](https://example.com/task)"}]}),
    );
    cx.run_until_parked();
    click_at(cx, "thread-child-0-child-1");
    click_first_line(cx, "thread-child-task-text-child-1");
    open_from_menu(cx);
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/task"));
}

fn listing_agent(
    listing: impl Fn(&Value, &FakeAgentHandle) + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "loadSession": true, "sessionCapabilities": {"list": {}}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/list") => listing(id, agent),
            Some("session/load") => agent.respond(id, json!({})),
            _ => {}
        }
    }))
}

#[gpui::test]
async fn sessions_that_arrive_after_the_history_opens_are_drawn(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = listing_agent(|id, agent| {
        agent.respond(
            id,
            json!({"sessions": [
                {"sessionId": "old-1", "cwd": "/code/app", "title": "Fix the build"},
                {"sessionId": "old-2", "cwd": "/code/app", "title": "Write the docs"}]}),
        )
    });
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    open_composer_menu(cx);
    // By keyboard: a pointer left on the menu would pick the row that opens under it.
    cx.simulate_keystrokes("up enter");
    for _ in 0..2 {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
    }
    draw(cx);
    assert_bounds(cx, "session-row-0");
    assert_bounds(cx, "session-row-1");
    assert_bounds(cx, "session-row-2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let loads = requests(&launcher, "session/load");
    assert_eq!(loads.len(), 1);
    assert_eq!(loads[0]["sessionId"], json!("old-1"));
}

#[gpui::test]
async fn the_history_says_that_it_loads_and_why_listing_failed(cx: &mut TestAppContext) {
    let app_state = init(cx);
    {
        let launcher = listing_agent(|_, _| {});
        let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
        open_composer_menu(cx);
        open_popover(cx, "MENU_ITEM-Past conversations");
        cx.executor().advance_clock(ui::LOADING_SHOW_DELAY);
        cx.run_until_parked();
        draw(cx);
        assert_bounds(cx, "session-row-0");
        assert_bounds(cx, "session-list-loading");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(requests(&launcher, "session/new").len(), 2);
    }

    let launcher = listing_agent(|id, agent| agent.fail(id, "the store is locked"));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    open_composer_menu(cx);
    open_popover(cx, "MENU_ITEM-Past conversations");
    draw(cx);
    assert_bounds(cx, "session-row-0");
    assert_bounds(cx, "session-list-error");
    assert!(!has_bounds(cx, "session-list-loading"));
}

/// The next answer to what is typed after `@`.
fn find_files(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(MENTION_SEARCH_DELAY);
    cx.run_until_parked();
}

async fn add_files_to_mention(app_state: &Arc<AppState>) {
    app_state
        .fs
        .as_fake()
        .insert_tree(
            "/code/app",
            json!({"src": {"main.rs": "", "main_window.rs": "", "lib.rs": ""}}),
        )
        .await;
}

#[gpui::test]
async fn enter_waits_for_the_files_that_are_searched_for(cx: &mut TestAppContext) {
    let app_state = init(cx);
    add_files_to_mention(&app_state).await;
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);

    cx.simulate_input("explain @lib");
    cx.simulate_keystrokes("enter");
    assert_eq!(prompts(&launcher), Vec::<Value>::new());
    assert_eq!(composer_text(&view, cx), "explain @lib");
    find_files(cx);
    assert_eq!(composer_text(&view, cx), "explain @src/lib.rs ");
    assert_eq!(prompts(&launcher), Vec::<Value>::new());

    cx.simulate_input("and @main_w");
    cx.simulate_keystrokes("tab");
    assert_eq!(composer_text(&view, cx), "explain @src/lib.rs and @main_w");
    find_files(cx);
    assert_eq!(
        composer_text(&view, cx),
        "explain @src/lib.rs and @src/main_window.rs "
    );
}

#[gpui::test]
async fn enter_never_takes_a_file_found_for_an_older_search(cx: &mut TestAppContext) {
    let app_state = init(cx);
    add_files_to_mention(&app_state).await;
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    for key in ["enter", "tab"] {
        clear(&view, cx);
        cx.simulate_input("explain @main.rs");
        find_files(cx);
        assert_eq!(suggested(&view, cx)[0], "@src/main.rs");
        cx.simulate_keystrokes("backspace backspace backspace");
        cx.simulate_input("_w");
        cx.simulate_keystrokes(key);
        assert_eq!(composer_text(&view, cx), "explain @main_w", "{key}");
        find_files(cx);
        assert_eq!(
            composer_text(&view, cx),
            "explain @src/main_window.rs ",
            "{key}"
        );
    }
    assert_eq!(prompts(&launcher), Vec::<Value>::new());
}

#[gpui::test]
async fn enter_sends_once_no_file_has_the_name_that_was_typed(cx: &mut TestAppContext) {
    let app_state = init(cx);
    add_files_to_mention(&app_state).await;
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("ask @nobody");
    cx.simulate_keystrokes("enter");
    assert_eq!(prompts(&launcher), Vec::<Value>::new());
    find_files(cx);
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "ask @nobody"}])]
    );
    assert_eq!(composer_text(&view, cx), "");

    cx.simulate_input("ask @nobody");
    cx.simulate_keystrokes("enter");
    cx.simulate_input(" else");
    find_files(cx);
    assert_eq!(composer_text(&view, cx), "ask @nobody else");
    assert_eq!(prompts(&launcher).len(), 1, "the user went on writing");
}

#[gpui::test]
async fn escape_stops_the_agent_when_no_list_is_in_sight(cx: &mut TestAppContext) {
    let app_state = init(cx);
    add_files_to_mention(&app_state).await;
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first"]);
    cx.simulate_input("explain @main");
    find_files(cx);
    draw(cx);
    assert_bounds(cx, "suggestion-0");
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!has_bounds(cx, "suggestion-0"));
    assert!(requests(&launcher, "session/cancel").is_empty());

    clear(&view, cx);
    cx.simulate_input("ask @nobody");
    find_files(cx);
    draw(cx);
    assert!(!has_bounds(cx, "suggestion-0"));
    cx.simulate_keystrokes("escape");
    assert_eq!(requests(&launcher, "session/cancel").len(), 1);
    assert_eq!(composer_text(&view, cx), "ask @nobody");
}

#[gpui::test]
async fn a_slash_before_the_text_lists_the_commands(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(named_commands(&["review", "compact"]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("fix the tests");
    cx.simulate_keystrokes("cmd-left");
    cx.simulate_input("/");
    assert_eq!(
        suggested(&view, cx).first().map(String::as_str),
        Some("/review")
    );
    cx.simulate_input("re");
    assert_eq!(suggested(&view, cx), ["/review"]);
    cx.simulate_keystrokes("enter");
    assert_eq!(composer_text(&view, cx), "/review fix the tests");
    assert!(prompts(&launcher).is_empty());

    // Within a command that is complete there is nothing to choose.
    cx.simulate_keystrokes("left left left");
    assert!(suggested(&view, cx).is_empty());
    cx.simulate_keystrokes("enter");
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "/review fix the tests"}])]
    );

    cx.simulate_input("/re the tests");
    assert!(suggested(&view, cx).is_empty());
    cx.simulate_keystrokes("cmd-left right right right tab");
    assert_eq!(composer_text(&view, cx), "/review the tests");
}

#[gpui::test]
async fn a_command_chosen_inside_its_word_replaces_the_whole_word(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(named_commands(&["review-changes"]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("review the tests");
    cx.simulate_keystrokes("cmd-left");
    cx.simulate_input("/");
    cx.simulate_keystrokes("right right right right");
    assert_eq!(suggested(&view, cx), ["/review-changes"]);
    cx.simulate_keystrokes("tab");
    assert_eq!(composer_text(&view, cx), "/review-changes the tests");

    clear(&view, cx);
    cx.simulate_input("/rev the tests");
    cx.simulate_keystrokes("cmd-left right right right");
    assert_eq!(suggested(&view, cx), ["/review-changes"]);
    cx.simulate_keystrokes("tab");
    assert_eq!(composer_text(&view, cx), "/review-changes the tests");
}

fn hold(cx: &mut VisualTestContext, key: &str) {
    for _ in 0..2 {
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: gpui::Keystroke::parse(key).expect("a key"),
            is_held: true,
            prefer_character_input: false,
        });
    }
}

#[gpui::test]
async fn enter_that_is_held_down_sends_nothing(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = talking_agent(named_commands(&["review"]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("/rev");
    cx.simulate_keystrokes("enter");
    hold(cx, "enter");
    assert_eq!(composer_text(&view, cx), "/review ");
    assert!(prompts(&launcher).is_empty());
    cx.simulate_keystrokes("enter");
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "/review"}])],
        "pressed again, it sends"
    );

    type_and_send(cx, &["second"]);
    cx.simulate_input("a draft");
    click_at(cx, "thread-queue-change-0");
    draw(cx);
    cx.simulate_keystrokes("enter");
    hold(cx, "enter");
    assert_eq!(composer_text(&view, cx), "a draft");
    assert_eq!(queued_messages(&view, cx), ["second"]);
}

/// The arrow button says that the message goes out now; a message that waits has another one.
fn button_sends_now(cx: &mut VisualTestContext) -> bool {
    draw(cx);
    has_bounds(cx, "ICON-ArrowUp")
}

#[gpui::test]
async fn the_send_button_says_when_a_message_waits(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "_meta": {"steering": {"supported": true}}}),
            ),
            Some("session/new") => {
                agent.respond(id, json!({"sessionId": "session-1"}));
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "available_commands_update",
                        "availableCommands": named_commands(&["compact"])}),
                );
            }
            Some("_session/steering") => agent.respond(id, json!({"outcome": "injected"})),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("/compact ");
    assert!(button_sends_now(cx), "no turn runs");
    clear(&view, cx);
    type_and_send(cx, &["first"]);

    cx.simulate_input("this too");
    assert!(button_sends_now(cx), "it joins the turn");
    clear(&view, cx);
    cx.simulate_input("/diff ");
    assert!(button_sends_now(cx), "Flint runs it at once");
    clear(&view, cx);
    cx.simulate_input("/compact ");
    assert!(!button_sends_now(cx), "a command waits for the turn's end");
    cx.simulate_keystrokes("enter");
    assert_eq!(queued_messages(&view, cx), ["/compact"]);
    cx.simulate_input("this too");
    assert!(!button_sends_now(cx), "it waits behind the command");
    cx.simulate_keystrokes("enter");
    assert_eq!(queued_messages(&view, cx), ["/compact", "this too"]);
}

#[gpui::test]
async fn the_send_button_tells_the_truth_for_commands_flint_runs(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = talking_agent(json!([]), omp_models());
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    type_and_send(cx, &["first", "second"]);
    assert_eq!(queued_messages(&view, cx), ["second"]);

    clear(&view, cx);
    cx.simulate_input("/model ");
    assert!(button_sends_now(cx), "/model opens the model hub at once");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(composer_text(&view, cx), "");
    assert_eq!(queued_messages(&view, cx), ["second"]);
    assert!(has_bounds(cx, "model-hub"));
    cx.simulate_keystrokes("escape");
    draw(cx);

    clear(&view, cx);
    cx.simulate_input("/resume ");
    assert!(button_sends_now(cx), "omp's /resume runs at once");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "");
    assert_eq!(queued_messages(&view, cx), ["second"]);

    let model_option = json!([{
        "id": "model", "name": "Model", "category": "model", "type": "select",
        "currentValue": "default",
        "options": [
            {"value": "default", "name": "Default"},
            {"value": "opus", "name": "Opus"},
        ],
    }]);
    let launcher = talking_agent(json!([]), model_option);
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first", "second"]);
    clear(&view, cx);
    cx.simulate_input("/model ");
    assert!(button_sends_now(cx), "the model menu opens at once");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "");
    assert_eq!(queued_messages(&view, cx), ["second"]);
}

#[gpui::test]
async fn kiros_send_button_says_that_a_picture_waits(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    type_and_send(cx, &["first"]);
    cx.simulate_input("/context ");
    assert!(button_sends_now(cx), "Flint runs it at once");
    clear(&view, cx);
    cx.simulate_input("look ");
    assert!(button_sends_now(cx), "it joins the turn");
    paste_image(cx, b"shot");
    assert!(!button_sends_now(cx), "Kiro takes only text into a turn");
    cx.simulate_keystrokes("enter");
    assert_eq!(queued_messages(&view, cx), ["look [Image #1]"]);
}

/// Presses the keys one by one, and says what the composer shows after each.
fn shown_after(
    view: &Entity<ThreadView>,
    keys: &[&str],
    cx: &mut VisualTestContext,
) -> Vec<String> {
    keys.iter()
        .map(|key| {
            cx.simulate_keystrokes(key);
            composer_text(view, cx)
        })
        .collect()
}

#[gpui::test]
async fn the_arrows_walk_through_earlier_prompts(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    assert_eq!(shown_after(&view, &["up", "down"], cx), ["", ""]);
    type_and_send(cx, &["first", "second", "third", "third"]);

    assert_eq!(
        shown_after(
            &view,
            &["up", "up", "up", "up", "down", "down", "down", "down"],
            cx
        ),
        [
            "third", "second", "first", "first", "second", "third", "", ""
        ],
        "a prompt sent twice in a row counts once"
    );
    cx.simulate_keystrokes("up up enter");
    assert_eq!(
        sent_messages(&view, cx),
        ["first", "second", "third", "third", "second"]
    );
    assert_eq!(composer_text(&view, cx), "");

    // An earlier prompt that was changed is a draft of its own.
    cx.simulate_keystrokes("up");
    cx.simulate_input("!");
    assert_eq!(
        shown_after(&view, &["up", "up", "down", "down"], cx),
        ["second", "third", "second", "second!"]
    );
}

#[gpui::test]
async fn the_unsent_draft_comes_back_after_the_earlier_prompts(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = file_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("look at ");
    paste_image(cx, b"one");
    cx.simulate_input("this");
    cx.simulate_keystrokes("enter");
    paste_image(cx, b"two");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("a draft ");
    paste_image(cx, b"three");

    cx.simulate_keystrokes("up");
    assert_eq!(
        composer_text(&view, cx),
        "look at this",
        "the pictures of a prompt do not come back, so neither do their places"
    );
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
    cx.simulate_keystrokes("down");
    assert_eq!(composer_text(&view, cx), "a draft [Image #1] ");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        sent_prompts(&launcher).last(),
        Some(&(
            "a draft [Image #1]".to_string(),
            vec!["dGhyZWU=".to_string()]
        ))
    );
}

#[gpui::test]
async fn a_changed_recalled_prompt_keeps_the_unsent_draft_reachable(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = file_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first"]);
    cx.simulate_input("my draft");
    cx.simulate_keystrokes("up");
    assert_eq!(composer_text(&view, cx), "first");
    cx.simulate_input("!");
    assert_eq!(composer_text(&view, cx), "first!");

    cx.simulate_keystrokes("down");
    assert_eq!(
        composer_text(&view, cx),
        "my draft",
        "down past the newest prompt brings back what was not sent"
    );

    cx.simulate_keystrokes("up");
    cx.simulate_input("!");
    cx.simulate_keystrokes("up");
    cx.simulate_keystrokes("down");
    assert_eq!(composer_text(&view, cx), "first!");
    cx.simulate_keystrokes("down");
    assert_eq!(
        composer_text(&view, cx),
        "my draft",
        "up from the changed text keeps it reachable"
    );

    cx.simulate_keystrokes("up");
    cx.simulate_input("!");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "my draft");
    assert_eq!(sent_messages(&view, cx), ["first", "first!"]);

    cx.simulate_keystrokes("up up enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "my draft");
    assert_eq!(sent_messages(&view, cx), ["first", "first!", "first"]);
}

#[gpui::test]
async fn down_from_a_changed_prompt_does_not_lose_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = file_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first", "second"]);
    cx.simulate_input("my draft");
    cx.simulate_keystrokes("up up");
    cx.simulate_input("!");
    assert_eq!(
        shown_after(&view, &["down", "down", "down", "down"], cx),
        ["second", "my draft", "first!", "my draft"]
    );
    let saved = view.read_with(cx, |view, cx| view.composer_area.read(cx).draft(cx).text);
    assert_eq!(saved, "my draft\n\nfirst!");
}

#[gpui::test]
async fn a_recalled_prompt_drops_only_the_markers_of_its_pictures(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("look at ");
    paste_image(cx, b"one");
    cx.simulate_input("this [Image #7]");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Done"}}),
    );
    cx.run_until_parked();
    cx.simulate_keystrokes("up");
    assert_eq!(composer_text(&view, cx), "look at this [Image #7]");
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
}

#[gpui::test]
async fn a_recalled_prompt_of_a_loaded_conversation_keeps_its_text(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(&view, cx, vec![user("look at [Image #1] this")]);
    cx.simulate_keystrokes("up");
    assert_eq!(composer_text(&view, cx), "look at [Image #1] this");
}

#[gpui::test]
async fn the_arrows_move_the_cursor_until_the_first_or_last_line(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["earlier"]);
    cx.simulate_input("one");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("two");
    cx.simulate_keystrokes("enter");

    assert_eq!(
        shown_after(&view, &["up", "up", "up", "down"], cx),
        ["one\ntwo", "one\ntwo", "earlier", "one\ntwo"]
    );
    // The cursor is at the end again, and Down leads to what was not sent.
    assert_eq!(shown_after(&view, &["down"], cx), [""]);

    // A line that is wrapped has more than one row.
    let long = "word ".repeat(60);
    cx.simulate_input(&long);
    draw(cx);
    let rows = view.update(cx, |view, cx| {
        view.composer.update(cx, |editor, cx| {
            editor.display_snapshot(cx).max_point().row().0 + 1
        })
    });
    assert!(rows > 1, "the text is wrapped");
    for _ in 1..rows {
        cx.simulate_keystrokes("up");
        assert_eq!(composer_text(&view, cx), long);
    }
    cx.simulate_keystrokes("up");
    assert_eq!(composer_text(&view, cx), "one\ntwo");
}

#[gpui::test]
async fn an_open_list_keeps_the_arrows_and_an_earlier_prompt_opens_none(cx: &mut TestAppContext) {
    let app_state = init(cx);
    add_files_to_mention(&app_state).await;
    let launcher = agent(named_commands(&["review", "compact"]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first", "/compact"]);

    cx.simulate_input("/");
    let last = suggested(&view, cx).len() - 1;
    cx.simulate_keystrokes("up");
    assert_eq!(composer_text(&view, cx), "/");
    assert_eq!(selected(&view, cx), Some(last));
    clear(&view, cx);
    cx.simulate_input("@li");
    cx.simulate_keystrokes("up");
    assert_eq!(composer_text(&view, cx), "@li", "the list is on its way");
    clear(&view, cx);

    cx.simulate_keystrokes("up");
    assert_eq!(composer_text(&view, cx), "/compact");
    assert!(suggested(&view, cx).is_empty());
    assert_eq!(shown_after(&view, &["up"], cx), ["first"]);
}

// Signing in

#[gpui::test]
async fn a_past_conversation_picked_during_a_turn_says_why_it_does_not_open(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "loadSession": true, "sessionCapabilities": {"list": {}}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/list") => agent.respond(
                id,
                json!({"sessions": [
                    {"sessionId": "old-1", "cwd": "/code/app", "title": "Write the docs"}]}),
            ),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first"]);
    cx.simulate_input("/resume");
    cx.simulate_keystrokes("enter enter");
    cx.run_until_parked();
    // The list takes focus two frames after it opens.
    for _ in 0..2 {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
    }
    cx.simulate_input("docs");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert!(requests(&launcher, "session/load").is_empty());
    assert_eq!(
        notices(&view, cx),
        ["Stop the running turn before resuming another conversation."]
    );
}

fn signed_out_agent(auth_method: Value) -> Arc<FakeLauncher> {
    let signed_in = Arc::new(std::sync::atomic::AtomicBool::new(false));
    Arc::new(FakeLauncher::new(move |message, agent| {
        use std::sync::atomic::Ordering;
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "authMethods": [auth_method]}),
            ),
            Some("authenticate") => {
                signed_in.store(true, Ordering::Relaxed);
                agent.respond(id, json!({}));
            }
            // A sign-in in the terminal shows when the session is asked for again.
            Some("session/new") => {
                if signed_in.swap(true, Ordering::Relaxed) {
                    agent.respond(id, json!({"sessionId": "session-1"}))
                } else {
                    agent.fail(id, "Authentication required")
                }
            }
            _ => {}
        }
    }))
}

#[gpui::test]
async fn signing_in_starts_the_session(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = signed_out_agent(json!({"id": "browser", "name": "Sign in with a browser"}));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    click_at(cx, "sign-in-method-0");
    assert_eq!(
        requests(&launcher, "authenticate"),
        [json!({"methodId": "browser"})]
    );
    view.read_with(cx, |view, cx| {
        assert_eq!(view.thread.read(cx).status, ThreadStatus::Idle)
    });
    draw(cx);
    assert!(!has_bounds(cx, "sign-in-method-0"));
}

#[gpui::test]
async fn a_terminal_sign_in_copies_its_command_and_starts_the_session(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = signed_out_agent(
        json!({"type": "terminal", "id": "login", "name": "Log in", "args": ["agent", "login"]}),
    );
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    click_at(cx, "sign-in-method-0");
    assert_eq!(copied(cx).as_deref(), Some("agent login"));
    click_at(cx, "sign-in-done");
    assert!(requests(&launcher, "authenticate").is_empty());
    view.read_with(cx, |view, cx| {
        assert_eq!(view.thread.read(cx).status, ThreadStatus::Idle)
    });
}

// What the agent asks

fn ask(
    request: Value,
    app_state: &Arc<AppState>,
    cx: &mut TestAppContext,
) -> (Arc<FakeLauncher>, VisualTestContext) {
    let (launcher, _view, cx) = open_asking(request, app_state, cx);
    (launcher, cx.clone())
}

fn open_asking<'a>(
    request: Value,
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> (
    Arc<FakeLauncher>,
    Entity<ThreadView>,
    &'a mut VisualTestContext,
) {
    let launcher = Arc::new(FakeLauncher::new(
        move |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => agent.ask("ask-1", "elicitation/create", request.clone()),
                _ => {}
            }
        },
    ));
    let (view, cx) = open(Harness::Omp, &launcher, app_state, cx);
    ask_before_commands(&view, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    draw(cx);
    (launcher, view, cx)
}

fn ask_before_commands(view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.restore_options(vec![crate::thread::sessions::ChosenOption {
                option: "flint_approvals".into(),
                value: "ask".into(),
            }]);
            cx.notify();
        })
    });
}

fn approval_request(details: &str, options: &[&str]) -> Value {
    let mut request = form(json!({"value": {"type": "string", "enum": options}}));
    request["message"] = json!(format!("Allow tool: commit\n{details}"));
    request["requestedSchema"]["required"] = json!(["value"]);
    request
}

fn approval_details(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> ApprovalDetails {
    view.read_with(cx, |view, cx| {
        let card = view.composer_area.read(cx).elicitation_cards[0].read(cx);
        let ElicitationSubject::Approval(approval) = &card.subject else {
            panic!("the card is not a tool approval")
        };
        assert_eq!(approval.title.as_ref(), "Allow commit?");
        approval.details.clone().expect("the approval has details")
    })
}

#[gpui::test]
async fn a_tool_approval_names_the_tool_and_lists_its_arguments(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let details = "Reason: it writes history\nArguments:\n{\n  \"command\": \"git commit -a\",\n  \"message\": \"fix: a\\n\\nbody\",\n  \"files\": [\"a.rs\", \"b.rs\"],\n  \"options\": {\"amend\": false}\n}";
    let (_launcher, view, cx) = open_asking(
        approval_request(details, &["Approve", "Deny"]),
        &app_state,
        cx,
    );
    assert_eq!(
        approval_details(&view, cx),
        ApprovalDetails::Arguments {
            notes: "Reason: it writes history".into(),
            arguments: vec![
                (
                    "command".into(),
                    ArgumentValue::Command("git commit -a".into())
                ),
                (
                    "message".into(),
                    ArgumentValue::Text("fix: a\n\nbody".into())
                ),
                ("files".into(), ArgumentValue::Text("a.rs\nb.rs".into())),
                (
                    "options".into(),
                    ArgumentValue::Text("{\n  \"amend\": false\n}".into())
                ),
            ],
        }
    );
    for selector in [
        "elicitation-title",
        "approval-details",
        "approval-command",
        "approval-argument-message",
        "approval-argument-files",
        "approval-argument-options",
    ] {
        assert_bounds(cx, selector);
    }
}

#[gpui::test]
async fn approval_details_that_are_not_json_keep_their_lines(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let details = "Arguments:\nfn main() {\n    run();";
    let (_launcher, view, cx) = open_asking(
        approval_request(details, &["Approve", "Deny"]),
        &app_state,
        cx,
    );
    assert_eq!(
        approval_details(&view, cx),
        ApprovalDetails::Preformatted(details.into())
    );
    assert_bounds(cx, "approval-details");
}

#[gpui::test]
async fn approval_buttons_answer_with_the_option_they_name(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let options = ["Approve File", "Approve Once", "Deny"];
    let accepted = |value: &str| json!({"action": "accept", "content": {"value": value}});
    for (selector, answer) in [
        ("elicitation-pick-0", accepted("Approve File")),
        ("elicitation-pick-1", accepted("Approve Once")),
        ("elicitation-pick-2", accepted("Deny")),
        ("elicitation-decline", json!({"action": "decline"})),
    ] {
        let (launcher, _view, cx) = open_asking(approval_request("", &options), &app_state, cx);
        let primary = assert_bounds(cx, "elicitation-pick-1");
        let secondary = assert_bounds(cx, "elicitation-pick-0");
        let refusing = assert_bounds(cx, "elicitation-pick-2");
        assert!(primary.right() < secondary.left());
        assert!(secondary.right() < refusing.left());
        click_at(cx, selector);
        assert_eq!(answers_to(&launcher, "ask-1"), [answer]);
    }
}

#[gpui::test]
async fn the_approval_keys_answer_what_omp_asks(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let options = ["Approve File", "Approve Once", "Deny"];
    for (keys, answer) in [
        ("cmd-y", "Approve Once"),
        ("cmd-alt-y", "Approve File"),
        ("cmd-alt-z", "Deny"),
    ] {
        let (launcher, _view, cx) = open_asking(approval_request("", &options), &app_state, cx);
        let primary = assert_bounds(cx, "elicitation-pick-1");
        assert!(
            primary.contains(&assert_bounds(cx, "KEY_BINDING-y").center()),
            "the main answer shows its key"
        );
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        assert_eq!(
            answers_to(&launcher, "ask-1"),
            [json!({"action": "accept", "content": {"value": answer}})],
            "{keys}"
        );
    }
}

#[gpui::test]
async fn a_form_shows_what_its_options_mean_and_sends_what_was_picked(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let mut request = form(json!({
        "database": {"type": "string", "title": "Database", "oneOf": [
            {"const": "pg", "title": "PostgreSQL", "description": "A server to run"},
            {"const": "sqlite", "title": "SQLite", "description": "A single file"}]},
        "extras": {"type": "array", "title": "Extras",
            "items": {"type": "string", "enum": ["cache", "queue"]}},
        "name": {"type": "string", "title": "Name"},
    }));
    request["requestedSchema"]["required"] = json!(["database"]);
    let (launcher, _view, cx) = open_asking(request, &app_state, cx);
    assert_bounds(cx, "elicitation-option-0-0-description");
    assert_bounds(cx, "elicitation-option-0-1-description");

    click_at(cx, "elicitation-submit");
    draw(cx);
    assert_bounds(cx, "elicitation-error");
    assert!(answers_to(&launcher, "ask-1").is_empty());

    for selector in [
        "elicitation-option-0-1",
        "elicitation-option-1-0",
        "elicitation-option-1-1",
        "elicitation-text-2",
    ] {
        click_at(cx, selector);
    }
    draw(cx);
    cx.simulate_input("demo");
    click_at(cx, "elicitation-submit");
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept", "content":
            {"database": "sqlite", "extras": ["cache", "queue"], "name": "demo"}})]
    );
}

/// A question with options that also takes an answer of the user's own, as omp's `ask` sends it.
fn database_form() -> Value {
    form(json!({
        "db": {"type": "string", "title": "Which database?", "default": "pg", "oneOf": [
            {"const": "pg", "title": "Postgres"}, {"const": "sqlite", "title": "SQLite"}]},
        "db__other": {"type": "string", "title": "Which database? (Other)"},
    }))
}

#[gpui::test]
async fn a_single_choice_sends_an_option_or_an_own_answer(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, _view, cx) = open_asking(database_form(), &app_state, cx);
    click_at(cx, "elicitation-option-0-1");
    click_at(cx, "elicitation-other-0");
    cx.simulate_input("DuckDB");
    click_at(cx, "elicitation-submit");
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept", "content": {"db__other": "DuckDB"}})],
        "typing takes the place of the option"
    );

    let (launcher, _view, cx) = open_asking(database_form(), &app_state, cx);
    click_at(cx, "elicitation-other-0");
    cx.simulate_input("DuckDB");
    click_at(cx, "elicitation-option-0-1");
    click_at(cx, "elicitation-submit");
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept", "content": {"db": "sqlite"}})],
        "an option takes the place of what was typed"
    );
}

#[gpui::test]
async fn several_choices_go_with_an_own_answer(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let request = form(json!({
        "extras": {"type": "array", "title": "Extras",
            "items": {"type": "string", "enum": ["cache", "queue"]}},
        "extras__other": {"type": "string", "title": "Extras (Other)"},
    }));
    let (launcher, _view, cx) = open_asking(request, &app_state, cx);
    click_at(cx, "elicitation-option-0-0");
    click_at(cx, "elicitation-other-0");
    cx.simulate_input("search");
    click_at(cx, "elicitation-option-0-1");
    click_at(cx, "elicitation-submit");
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept",
            "content": {"extras": ["cache", "queue"], "extras__other": "search"}})]
    );
}

#[gpui::test]
async fn digits_answer_the_question_while_the_message_field_is_empty(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let request = form(json!({
        "database": {"type": "string", "title": "Database", "enum": ["pg", "sqlite"]},
        "extras": {"type": "array", "title": "Extras",
            "items": {"type": "string", "enum": ["cache", "queue"]}},
        "tests": {"type": "boolean", "title": "Tests"},
    }));
    let (launcher, view, cx) = open_asking(request, &app_state, cx);
    let numbered = |cx: &mut VisualTestContext| {
        draw(cx);
        let mut rows = cx
            .debug_bounds_with_prefix("elicitation-number-")
            .into_iter()
            .map(|(selector, _)| selector)
            .collect::<Vec<_>>();
        rows.sort();
        rows
    };
    assert_eq!(
        numbered(cx),
        ["elicitation-number-0-1", "elicitation-number-0-2"],
        "the options of the first question have numbers"
    );
    cx.simulate_keystrokes("2");
    assert_eq!(
        numbered(cx),
        ["elicitation-number-1-1", "elicitation-number-1-2"],
        "the next question has them now"
    );
    cx.simulate_keystrokes("1 2");
    assert_eq!(
        numbered(cx),
        ["elicitation-number-1-1", "elicitation-number-1-2"],
        "several options of this question can be picked"
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(
        numbered(cx),
        ["elicitation-number-2-1", "elicitation-number-2-2"],
        "Enter goes on to the next question"
    );
    assert!(answers_to(&launcher, "ask-1").is_empty());
    cx.simulate_keystrokes("1 enter");
    cx.run_until_parked();
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept",
            "content": {"database": "sqlite", "extras": ["cache", "queue"], "tests": true}})]
    );
    assert_eq!(composer_text(&view, cx), "");
}

#[gpui::test]
async fn a_digit_answers_a_question_of_one_pick_at_once(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let request = form(json!({"value": {"type": "string",
        "enum": ["Approve and execute", "Refine plan"]}}));
    let (launcher, view, cx) = open_asking(request, &app_state, cx);
    cx.simulate_keystrokes("3");
    assert_eq!(
        composer_text(&view, cx),
        "3",
        "a digit without an option is typed"
    );
    assert!(answers_to(&launcher, "ask-1").is_empty());
    cx.simulate_input(" plans, ");
    cx.simulate_keystrokes("1");
    assert_eq!(
        composer_text(&view, cx),
        "3 plans, 1",
        "a digit in a message is typed"
    );
    assert!(answers_to(&launcher, "ask-1").is_empty());

    cx.simulate_keystrokes("alt-2");
    cx.run_until_parked();
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept", "content": {"value": "Refine plan"}})]
    );
    assert_eq!(composer_text(&view, cx), "3 plans, 1", "the message stays");
}

#[gpui::test]
async fn alt_digits_answer_the_question_whose_answer_is_typed(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, _view, cx) = open_asking(database_form(), &app_state, cx);
    click_at(cx, "elicitation-other-0");
    cx.simulate_input("MySQL ");
    cx.simulate_keystrokes("8");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept", "content": {"db__other": "MySQL 8"}})],
        "a digit in the answer is typed"
    );

    let (launcher, _view, cx) = open_asking(database_form(), &app_state, cx);
    click_at(cx, "elicitation-other-0");
    cx.simulate_input("MySQL");
    cx.simulate_keystrokes("alt-2 enter");
    cx.run_until_parked();
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept", "content": {"db": "sqlite"}})]
    );
}

#[gpui::test]
async fn a_digit_in_a_text_picks_no_option(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, _view, cx) = open_asking(database_form(), &app_state, cx);
    click_at(cx, "elicitation-other-0");
    cx.simulate_input("Postgres ");
    cx.simulate_keystrokes("2 enter");
    cx.run_until_parked();
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept", "content": {"db__other": "Postgres 2"}})]
    );

    let request = form(json!({
        "database": {"type": "string", "title": "Database", "enum": ["pg", "sqlite"]},
        "replicas": {"type": "string", "title": "Replicas"},
    }));
    let (launcher, _view, cx) = open_asking(request, &app_state, cx);
    click_at(cx, "elicitation-text-1");
    cx.simulate_keystrokes("2");
    click_at(cx, "elicitation-option-0-0");
    click_at(cx, "elicitation-submit");
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept", "content": {"database": "pg", "replicas": "2"}})],
        "the digit belongs to the question whose field has the keyboard"
    );

    let request = form(json!({"value": {"type": "string", "enum": ["Approve", "Refine"]}}));
    let (launcher, _view, cx) = open_asking(request, &app_state, cx);
    cx.simulate_keystrokes("cmd-f 2");
    cx.run_until_parked();
    assert!(
        answers_to(&launcher, "ask-1").is_empty(),
        "a digit is searched for"
    );
    cx.simulate_keystrokes("escape 2");
    cx.run_until_parked();
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept", "content": {"value": "Refine"}})]
    );
}

#[gpui::test]
async fn escape_leaves_the_question_open_and_a_second_one_stops(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, view, cx) = open_asking(database_form(), &app_state, cx);
    click_at(cx, "elicitation-other-0");
    cx.simulate_input("DuckDB");
    let composer_is_focused = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, cx| {
            view.composer.focus_handle(cx).is_focused(window)
        })
    };
    assert!(!composer_is_focused(&view, cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(composer_is_focused(&view, cx));
    assert!(answers_to(&launcher, "ask-1").is_empty());
    assert!(requests(&launcher, "session/cancel").is_empty());
    draw(cx);
    assert_bounds(cx, "elicitation-submit");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/cancel").len(), 1);
}

#[gpui::test]
async fn the_wheel_over_long_approval_details_leaves_the_transcript_alone(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let lines = (0..60)
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let details = format!("Arguments:\n{}", json!({"first": "top", "content": lines}));
    let (_launcher, view, cx) = open_asking(
        approval_request(&details, &["Approve", "Deny"]),
        &app_state,
        cx,
    );
    let long = answer(&"A paragraph of the answer.\n\n".repeat(80), cx);
    push_entries(&view, cx, vec![user("before"), long]);
    draw(cx);
    draw(cx);
    let inset = assert_bounds(cx, "approval-details");
    let first = assert_bounds(cx, "approval-argument-first");
    let transcript = scroll_top(&view, cx);

    scroll_wheel(cx, inset.center(), 0., -80.);
    draw(cx);
    assert!(assert_bounds(cx, "approval-argument-first").top() < first.top());

    for _ in 0..2 {
        scroll_wheel(cx, inset.center(), 0., 400.);
        draw(cx);
    }
    assert_eq!(
        assert_bounds(cx, "approval-argument-first").top(),
        first.top()
    );
    assert_eq!(scroll_top(&view, cx), transcript);

    let timeline = assert_bounds(cx, "thread-timeline");
    scroll_wheel(
        cx,
        gpui::point(timeline.center().x, timeline.top() + px(80.)),
        0.,
        400.,
    );
    draw(cx);
    assert_ne!(scroll_top(&view, cx), transcript);
}

#[gpui::test]
async fn a_narrow_window_cuts_nothing_off_what_the_agent_asks(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let details = format!("Arguments:\n{}", json!({"command": "x".repeat(300)}));
    let (_launcher, _view, cx) = open_asking(
        approval_request(&details, &["Approve", "Approve Session", "Deny"]),
        &app_state,
        cx,
    );
    cx.simulate_resize(gpui::size(px(480.), px(800.)));
    cx.run_until_parked();
    draw(cx);
    let viewport = cx.update(|window, _| window.viewport_size());
    let card = assert_bounds(cx, "elicitation-card");
    assert!(card.right() <= viewport.width);
    for selector in [
        "elicitation-title",
        "elicitation-decline",
        "approval-details",
        "approval-command",
        "elicitation-pick-0",
        "elicitation-pick-1",
        "elicitation-pick-2",
    ] {
        let bounds = assert_bounds(cx, selector);
        assert!(bounds.right() <= card.right(), "{selector}: {bounds:?}");
    }
}

#[gpui::test]
async fn an_omp_command_that_waits_for_approval_is_shown_once(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => {
                    let call = json!({"toolCallId": "bash", "title": "$ cargo test", "kind": "execute",
                    "status": "pending", "rawInput": {"command": "cargo test"},
                    "content": [{"type": "content",
                        "content": {"type": "text", "text": "$ cargo test"}}]});
                    let mut update = call.clone();
                    update["sessionUpdate"] = "tool_call".into();
                    update["name"] = "bash".into();
                    agent.update("session-1", update);
                    agent.ask(
                        "ask-1",
                        "session/request_permission",
                        json!({"sessionId": "session-1", "toolCall": call, "options": [
                        {"optionId": "yes", "name": "Allow once", "kind": "allow_once"},
                        {"optionId": "no", "name": "Reject", "kind": "reject_once"}]}),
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
    assert_bounds(cx, "omp-command");
    assert!(!has_bounds(cx, "thread-output"));
}

#[gpui::test]
async fn a_narrow_window_keeps_every_permission_answer_in_sight(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = careful_agent(Value::Null);
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(480.), px(800.)));
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    draw(cx);
    draw(cx);
    let viewport = cx.update(|window, _| window.viewport_size());
    for option in 0..3 {
        let bounds = assert_bounds(cx, &format!("permission-option-0-{option}"));
        assert!(bounds.right() <= viewport.width, "{option}: {bounds:?}");
    }
}

fn form(properties: Value) -> Value {
    json!({"mode": "form", "sessionId": "session-1", "message": "Tell me",
        "requestedSchema": {"type": "object", "properties": properties}})
}

#[gpui::test]
async fn a_form_is_filled_in_with_clicks(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, mut cx) = ask(
        form(json!({
            "database": {"type": "string", "title": "Database", "enum": ["pg", "sqlite"]},
            "extras": {"type": "array", "title": "Extras",
                "items": {"type": "string", "enum": ["cache", "queue"]}},
            "tests": {"type": "boolean", "title": "Tests"},
        })),
        &app_state,
        cx,
    );
    let cx = &mut cx;
    for selector in [
        "elicitation-option-0-1",
        "elicitation-option-1-0",
        "elicitation-option-1-1",
        "elicitation-option-1-0",
        "elicitation-bool-4",
        "elicitation-submit",
    ] {
        click_at(cx, selector);
    }
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept",
            "content": {"database": "sqlite", "extras": ["queue"], "tests": true}})]
    );
    draw(cx);
    assert!(!has_bounds(cx, "elicitation-submit"));
}

#[gpui::test]
async fn a_plan_to_approve_is_read_as_markdown(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let mut request = form(json!({"choice": {"type": "string", "enum": ["Approve", "Refine"]}}));
    request["message"] = json!("[The plan](https://example.com/plan)\n\n- add `sub`");
    let (_launcher, mut cx) = ask(request, &app_state, cx);
    let cx = &mut cx;
    draw(cx);
    let message = assert_bounds(cx, "elicitation-message");
    cx.simulate_click(
        message.origin + gpui::point(px(10.), px(10.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/plan"));
}

#[gpui::test]
async fn a_form_can_be_dismissed(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, mut cx) = ask(
        form(json!({"name": {"type": "string", "title": "Name"}})),
        &app_state,
        cx,
    );
    click_at(&mut cx, "elicitation-decline");
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "decline"})]
    );
}

#[gpui::test]
async fn a_confirmation_answers_at_once(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for answer in [true, false] {
        let mut request = form(json!({"confirmed": {"type": "boolean", "title": "Go on?"}}));
        request["requestedSchema"]["required"] = json!(["confirmed"]);
        let (launcher, mut cx) = ask(request, &app_state, cx);
        click_at(&mut cx, &format!("elicitation-confirm-{answer}"));
        assert_eq!(
            answers_to(&launcher, "ask-1"),
            [json!({"action": "accept", "content": {"confirmed": answer}})]
        );
    }
}

#[gpui::test]
async fn a_page_the_agent_asks_for_opens_in_the_browser(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, mut cx) = ask(
        json!({"mode": "url", "sessionId": "session-1", "message": "Open this",
            "url": "https://example.com/login", "elicitationId": "page-1"}),
        &app_state,
        cx,
    );
    click_at(&mut cx, "elicitation-open");
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://example.com/login")
    );
    assert_eq!(answers_to(&launcher, "ask-1").len(), 1);
}

#[gpui::test]
async fn a_page_the_agent_asks_for_shows_its_address(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, view, cx) = open_asking(
        json!({"mode": "url", "sessionId": "session-1", "message": "Open this",
            "url": "https://example.com/login?next=%2Fhome", "elicitationId": "page-1"}),
        &app_state,
        cx,
    );
    let address = assert_bounds(cx, "elicitation-url");
    assert!(assert_bounds(cx, "elicitation-message").bottom() <= address.top());
    assert!(address.bottom() <= assert_bounds(cx, "elicitation-open").top());
    click_at(cx, "elicitation-open");
    let notices = notices(&view, cx);
    assert!(
        notices
            .iter()
            .any(|notice| notice.contains("https://example.com/login?next=%2Fhome")),
        "the address can be used again: {notices:?}"
    );
}

#[gpui::test]
async fn only_web_pages_are_opened_for_an_agent(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for url in ["file:///Applications/Calculator.app", "x-app:run", "login"] {
        let (launcher, view, cx) = open_asking(
            json!({"mode": "url", "sessionId": "session-1", "message": "Open this", "url": url}),
            &app_state,
            cx,
        );
        assert!(!has_bounds(cx, "elicitation-open"), "{url}");
        let refused = launcher
            .agent()
            .received
            .lock()
            .iter()
            .any(|message| message["id"] == "ask-1" && message.get("error").is_some());
        assert!(refused, "{url}: the agent learns that it was not asked");
        assert!(
            notices(&view, cx).iter().any(|notice| notice.contains(url)),
            "{url}"
        );
        assert_eq!(cx.opened_url(), None);
    }
}

// A message while the agent waits for an answer

/// What the agent got: the answers to its requests and the messages, in order.
fn heard(launcher: &Arc<FakeLauncher>) -> Vec<String> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter_map(|message| {
            let params = &message["params"];
            match method(message) {
                Some("session/prompt") => {
                    Some(format!("prompt: {}", text(&params["prompt"][0]["text"])))
                }
                Some("_session/steering") => {
                    Some(format!("message: {}", text(&params["prompt"][0]["text"])))
                }
                Some("_session/steer") => Some(format!("message: {}", text(&params["message"]))),
                Some(_) => None,
                None => {
                    let result = &message["result"];
                    let content = &result["content"];
                    let answer = [
                        &result["outcome"]["optionId"],
                        &content["value"],
                        &content["db__other"],
                        &content["name"],
                    ]
                    .into_iter()
                    .find_map(Value::as_str);
                    Some(format!(
                        "{}: {}",
                        text(&message["id"]),
                        answer.unwrap_or("nothing")
                    ))
                }
            }
        })
        .collect()
}

fn shown_placeholder(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> String {
    draw(cx);
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    composer
        .update(cx, |composer, cx| composer.placeholder_text(cx))
        .unwrap_or_default()
}

const REFUSING_PLACEHOLDER: &str = "Send a message to refuse and say what to do instead";
const ANSWERING_PLACEHOLDER: &str = "Type your answer…";

#[gpui::test]
async fn a_message_refuses_what_the_agent_asks_and_says_why(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let codex_options = json!([
        {"optionId": "allow_once", "name": "Yes, proceed", "kind": "allow_once"},
        {"optionId": "no", "name": "No, continue without running it", "kind": "reject_once"},
        {"optionId": "cancel", "name": "No, and tell Codex what to do differently",
            "kind": "reject_once"},
    ]);
    for (harness, options) in [
        (Harness::ClaudeCode, permission_options()),
        (Harness::Codex, codex_options),
        (Harness::KiroCli, permission_options()),
    ] {
        let launcher = asking_permission(vec![
            ("ask-1", "execute", options.clone()),
            ("ask-2", "execute", options),
        ]);
        let (view, cx) = open(harness, &launcher, &app_state, cx);
        let usual = shown_placeholder(&view, cx);
        type_and_send(cx, &["go"]);
        assert_eq!(shown_placeholder(&view, cx), REFUSING_PLACEHOLDER);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(heard(&launcher), ["prompt: go"], "nothing was typed");

        type_and_send(cx, &["use pnpm"]);
        assert_eq!(
            heard(&launcher),
            ["prompt: go", "ask-1: no", "message: use pnpm"],
            "{harness:?}: the first request is refused and the message follows"
        );
        assert_eq!(sent_messages(&view, cx), ["go", "use pnpm"]);
        assert_eq!(composer_text(&view, cx), "");
        view.update(cx, |view, cx| {
            view.thread.update(cx, |thread, cx| {
                assert_eq!(thread.permissions.len(), 1);
                thread.answer_permission(&json!("ask-2"), Some("no".into()), cx);
            })
        });
        assert_eq!(shown_placeholder(&view, cx), usual);
    }
}

#[gpui::test]
async fn a_message_follows_a_refusal_that_ends_the_turn(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let plan = json!([
        {"optionId": "default", "name": "Yes, and approve edits", "kind": "allow_once"},
        {"optionId": "no", "name": "No, keep planning", "kind": "reject_once"},
    ]);
    let edit = json!([
        {"optionId": "allow_once", "name": "Yes, proceed", "kind": "allow_once"},
        {"optionId": "cancel", "name": "No, and tell Codex what to do differently",
            "kind": "reject_once"},
    ]);
    for (harness, kind, options, refusal) in [
        (Harness::ClaudeCode, "switch_mode", plan, "ask-1: no"),
        (Harness::Codex, "edit", edit, "ask-1: cancel"),
    ] {
        let launcher = asking_permission(vec![("ask-1", kind, options)]);
        let (view, cx) = open(harness, &launcher, &app_state, cx);
        type_and_send(cx, &["go", "/compact"]);
        assert_eq!(
            heard(&launcher),
            ["prompt: go"],
            "a command waits and answers nothing"
        );
        type_and_send(cx, &["use pnpm"]);
        assert_eq!(
            heard(&launcher),
            ["prompt: go", refusal],
            "{harness:?}: the message would be lost in a turn that ends"
        );
        assert_eq!(queued_messages(&view, cx), ["use pnpm", "/compact"]);

        end_turn(&launcher, "cancelled", cx);
        assert_eq!(
            heard(&launcher),
            ["prompt: go", refusal, "prompt: use pnpm"],
            "{harness:?}"
        );
        assert_eq!(sent_messages(&view, cx), ["go", "use pnpm"]);
        assert_eq!(queued_messages(&view, cx), ["/compact"]);
    }
}

/// An omp that asks `request` on the first prompt and takes messages into the running turn.
fn open_asking_omp<'a>(
    request: Value,
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> (
    Arc<FakeLauncher>,
    Entity<ThreadView>,
    &'a mut VisualTestContext,
) {
    let launcher = Arc::new(FakeLauncher::new(
        move |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(
                    id,
                    json!({"protocolVersion": 1, "_meta": {"steering": {"supported": true}}}),
                ),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => agent.ask("ask-1", "elicitation/create", request.clone()),
                Some("_session/steering") => agent.respond(id, json!({"outcome": "injected"})),
                _ => {}
            }
        },
    ));
    let (view, cx) = open(Harness::Omp, &launcher, app_state, cx);
    ask_before_commands(&view, cx);
    type_and_send(cx, &["go"]);
    draw(cx);
    (launcher, view, cx)
}

#[gpui::test]
async fn a_message_refuses_what_omp_asks_and_says_why(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let mut plan = form(json!({"value": {"type": "string",
        "enum": ["Approve and execute", "Refine plan"]}}));
    plan["message"] = json!("Approve plan \"Cache\" and start implementation?");
    let tool = approval_request("", &["Approve File", "Approve Once", "Deny"]);
    for (request, refusal) in [(tool, "ask-1: Deny"), (plan, "ask-1: Refine plan")] {
        let (launcher, view, cx) = open_asking_omp(request, &app_state, cx);
        assert_eq!(shown_placeholder(&view, cx), REFUSING_PLACEHOLDER);
        type_and_send(cx, &["use pnpm"]);
        assert_eq!(
            heard(&launcher),
            ["prompt: go", refusal, "message: use pnpm"]
        );
    }
}

#[gpui::test]
async fn a_message_answers_a_question_that_takes_text(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, view, cx) = open_asking_omp(database_form(), &app_state, cx);
    assert_eq!(shown_placeholder(&view, cx), ANSWERING_PLACEHOLDER);
    type_and_send(cx, &["DuckDB"]);
    assert_eq!(
        heard(&launcher),
        ["prompt: go", "ask-1: DuckDB"],
        "the message is the answer and is not sent again"
    );
    assert_eq!(
        answers_to(&launcher, "ask-1"),
        [json!({"action": "accept", "content": {"db__other": "DuckDB"}})]
    );
    assert_eq!(composer_text(&view, cx), "");

    let name = form(json!({"name": {"type": "string", "title": "Name", "minLength": 3}}));
    let (launcher, view, cx) = open_asking_omp(name, &app_state, cx);
    type_and_send(cx, &["ab"]);
    draw(cx);
    assert_bounds(cx, "elicitation-error");
    assert_eq!(heard(&launcher), ["prompt: go"]);
    assert_eq!(
        composer_text(&view, cx),
        "ab",
        "an answer that is turned down is not lost"
    );
    type_and_send(cx, &["c"]);
    assert_eq!(heard(&launcher), ["prompt: go", "ask-1: abc"]);
}

#[gpui::test]
async fn a_message_leaves_other_questions_open(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let choice = form(json!({"value": {"type": "string", "enum": ["pg", "sqlite"]}}));
    let two = form(json!({
        "name": {"type": "string", "title": "Name"},
        "owner": {"type": "string", "title": "Owner"},
    }));
    for request in [choice, two] {
        let (launcher, view, cx) = open_asking_omp(request, &app_state, cx);
        assert!(shown_placeholder(&view, cx).starts_with("Send follow-up…"));
        type_and_send(cx, &["use pnpm"]);
        assert_eq!(heard(&launcher), ["prompt: go", "message: use pnpm"]);
        view.read_with(cx, |view, cx| {
            assert_eq!(view.thread.read(cx).elicitations.len(), 1)
        });
    }
}

#[gpui::test]
async fn a_command_answers_nothing(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = asking_permission(vec![("ask-1", "execute", permission_options())]);
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    type_and_send(cx, &["go", "/compact", "/help"]);
    assert_eq!(heard(&launcher), ["prompt: go"]);

    let (launcher, _view, cx) = open_asking_omp(database_form(), &app_state, cx);
    type_and_send(cx, &["/model"]);
    assert_eq!(heard(&launcher), ["prompt: go"]);
}

// Kiro's panel

/// A Kiro with something to show in each tab of its panel.
fn kiro() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        let subcommand = &message["params"]["subcommand"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "loadSession": true,
                    "sessionCapabilities": {"list": {}},
                    "_meta": {"kiro": {"checkpoints": true}}}}),
            ),
            Some("session/new") => {
                agent.respond(id, json!({"sessionId": "session-1", "configOptions": [
                    {"id": "memoryReflection", "name": "Memory reflection", "type": "select",
                        "currentValue": "off",
                        "options": [{"value": "on", "name": "On"}, {"value": "off", "name": "Off"}]}]}));
                agent.update("session-1", json!({"sessionUpdate": "available_commands_update",
                    "availableCommands": [{"name": "release-notes", "description": "Write them"}]}));
                agent.ask("url-1", "_kiro/openExternalUrl",
                    json!({"url": "https://example.com/one", "serverName": "docs"}));
                agent.ask("url-2", "_kiro/openExternalUrl", json!({"url": "https://example.com/two"}));
            }
            Some("session/set_config_option") => {
                agent.respond(id, json!({"configOptions": [
                    {"id": "memoryReflection", "name": "Memory reflection", "type": "select",
                        "currentValue": message["params"]["value"],
                        "options": [{"value": "on", "name": "On"}, {"value": "off", "name": "Off"}]}]}));
            }
            Some("session/prompt") => {
                agent.update("session-1", json!({"sessionUpdate": "session_info_update",
                    "_meta": {"kiro": {"kind": "user_message_id_assigned", "userMessageId": "message-1"}}}));
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
            Some("session/fork") => agent.respond(id, json!({"sessionId": "fork-1"})),
            Some("session/list") => agent.respond(id, json!({"sessions": []})),
            Some("_kiro/session/context") if subcommand == "show" => agent.respond(
                id,
                json!({"entries": [{"path": "docs/*.md", "matched": true}, {"path": "gone.md", "matched": false}]}),
            ),
            Some("_kiro/knowledge") if subcommand == "show" => {
                agent.respond(id, json!({"entries": [{"name": "handbook", "path": "/docs"}]}))
            }
            Some("_kiro/hooks/list") => agent.respond(id, json!({"hooks": [{"name": "fmt"}]})),
            Some(name) if name.starts_with("_kiro/") => agent.respond(id, json!({})),
            _ => {}
        }
    }))
}

fn kiro_tab(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Option<KiroTab> {
    view.read_with(cx, |view, cx| view.composer_area.read(cx).kiro_tab)
}

#[gpui::test]
async fn kiros_panel_opens_every_tab_and_closes(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    press_composer_menu(cx, "Context");
    assert_eq!(kiro_tab(&view, cx), Some(KiroTab::Context));
    let mut tab_bar = None;
    let mut body_height = None;
    for tab in KiroTab::ALL.into_iter().rev() {
        click_at(cx, &format!("kiro-tab-{}", tab.label()));
        assert_eq!(kiro_tab(&view, cx), Some(tab));
        draw(cx);
        let bar = assert_bounds(cx, "kiro-tab-Context");
        let body = assert_bounds(cx, "kiro-panel-body");
        let viewport = cx.update(|window, _| window.viewport_size());
        assert!(
            body.top() >= px(0.) && body.bottom() <= viewport.height,
            "the body stays in the window on {tab:?}"
        );
        if let Some(previous) = &tab_bar {
            assert_eq!(&bar, previous, "the tab bar stays put on {tab:?}");
        } else {
            tab_bar = Some(bar);
        }
        if let Some(previous) = &body_height {
            assert_eq!(
                &body.size.height, previous,
                "the body keeps one height on {tab:?}"
            );
        } else {
            body_height = Some(body.size.height);
        }
    }
    let shown = requests(&launcher, "_kiro/session/context");
    assert_eq!(shown.len(), 2, "each visit reads the context again");
    assert_eq!(requests(&launcher, "_kiro/hooks/list").len(), 1);
    assert_eq!(requests(&launcher, "_kiro/knowledge").len(), 1);

    click_at(cx, "kiro-panel-close");
    assert_eq!(kiro_tab(&view, cx), None);
    press_composer_menu(cx, "Context");
    assert_eq!(kiro_tab(&view, cx), Some(KiroTab::Context));
    click_at(cx, "kiro-panel-close");
    assert_eq!(kiro_tab(&view, cx), None);
}

fn settle_motion(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(400));
    cx.run_until_parked();
    draw(cx);
}

#[gpui::test]
async fn the_wheel_over_kiros_panel_leaves_the_transcript_alone(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    let entries = (0..80)
        .map(|index| user(&format!("message {index}")))
        .collect();
    push_entries(&view, cx, entries);
    draw(cx);
    let top = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let top = view.timeline.read(cx).list.logical_scroll_top();
            (top.item_ix, top.offset_in_item)
        })
    };
    press_composer_menu(cx, "Context");
    draw(cx);
    let before = top(cx);
    let body = assert_bounds(cx, "kiro-panel-body");
    scroll_wheel(cx, body.center(), 0., 300.);
    draw(cx);
    assert_eq!(top(cx), before);

    click_at(cx, "kiro-panel-close");
    draw(cx);
    let before = top(cx);
    let timeline = assert_bounds(cx, "thread-timeline");
    scroll_wheel(cx, timeline.center(), 0., 300.);
    draw(cx);
    assert_ne!(top(cx), before, "the transcript itself still scrolls");
}

#[gpui::test]
async fn kiros_panel_fits_a_small_window_with_its_tabs_in_sight(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(900.), px(500.)));
    press_composer_menu(cx, "Context");
    settle_motion(cx);

    let cards = assert_bounds(cx, "thread-composer-cards");
    let tabs = assert_bounds(cx, "kiro-tab-Context");
    let body = assert_bounds(cx, "kiro-panel-body");
    assert!(tabs.top() >= cards.top(), "the tabs are in sight");
    assert!(body.bottom() <= cards.bottom(), "the panel is not cut off");
    assert!(body.size.height > px(0.));

    scroll_wheel(cx, body.center(), 0., -500.);
    draw(cx);
    assert_eq!(assert_bounds(cx, "kiro-tab-Context"), tabs);
}

#[gpui::test]
async fn omps_panel_fits_a_small_window_with_its_tabs_in_sight(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, _view, cx) = open_omp(&app_state, cx);
    cx.simulate_resize(gpui::size(px(900.), px(360.)));
    press_composer_menu(cx, "Model roles");
    settle_motion(cx);

    let cards = assert_bounds(cx, "thread-composer-cards");
    let tabs = assert_bounds(cx, "omp-tab-Model roles");
    let body = assert_bounds(cx, "omp-panel-body");
    assert!(tabs.top() >= cards.top(), "the tabs are in sight");
    assert!(body.bottom() <= cards.bottom(), "the panel is not cut off");
}

#[gpui::test]
async fn kiros_panel_fades_out_over_the_transcript(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    draw(cx);
    let composer = assert_bounds(cx, "thread-composer");
    cx.update(|_, cx| ui::enable_surface_motion(true, cx));

    press_composer_menu(cx, "Context");
    draw(cx);
    let entering = assert_bounds(cx, "kiro-tab-Context");
    settle_motion(cx);
    let settled = assert_bounds(cx, "kiro-tab-Context");
    assert!(
        entering.top() > settled.top(),
        "the panel rises into place: {entering:?} then {settled:?}"
    );

    click_at(cx, "kiro-panel-close");
    assert_eq!(kiro_tab(&view, cx), None);
    draw(cx);
    assert_eq!(
        assert_bounds(cx, "kiro-tab-Context"),
        settled,
        "the closed panel fades where it stood"
    );
    assert_eq!(assert_bounds(cx, "thread-composer"), composer);
    settle_motion(cx);
    assert!(!has_bounds(cx, "kiro-tab-Context"));
}

#[gpui::test]
async fn a_card_above_the_composer_rises_into_place_and_goes_once_answered(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = careful_agent(Value::Null);
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let long = answer(&"A paragraph of the answer.\n\n".repeat(80), cx);
    push_entries(&view, cx, vec![user("before"), long]);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    draw(cx);
    draw(cx);
    cx.update(|_, cx| ui::enable_surface_motion(true, cx));
    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(0, cx))
    });
    draw(cx);
    draw(cx);
    let entering = assert_bounds(cx, "permission-card-0");
    let composer = assert_bounds(cx, "thread-composer");
    settle_motion(cx);
    let settled = assert_bounds(cx, "permission-card-0");
    assert_eq!(entering.size, settled.size);
    assert!(entering.top() > settled.top());
    assert_eq!(assert_bounds(cx, "thread-composer"), composer);

    click_at(cx, "permission-option-0-2");
    assert_eq!(chosen(&launcher), [json!("no")]);
    draw(cx);
    assert!(!has_bounds(cx, "permission-card-0"));
}

/// Opens the panel on `tab` and returns the requests of `name` once the tab has read its own.
fn open_kiro(tab: KiroTab, cx: &mut VisualTestContext) {
    press_composer_menu(cx, tab.label());
    cx.run_until_parked();
}

#[gpui::test]
async fn kiros_context_tab_changes_the_context(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    open_kiro(KiroTab::Context, cx);
    let sent = |launcher: &Arc<FakeLauncher>, subcommand: &str| {
        requests(launcher, "_kiro/session/context")
            .into_iter()
            .filter(|params| params["subcommand"] == subcommand)
            .collect::<Vec<_>>()
    };
    click_at(cx, "kiro-context-remove-1");
    assert_eq!(sent(&launcher, "remove")[0]["path"], json!("gone.md"));
    click_at(cx, "kiro-context-clear");
    assert_eq!(sent(&launcher, "clear").len(), 1);

    click_at(cx, "kiro-context-add");
    assert_eq!(composer_text(&view, cx), "/context add ");
    cx.simulate_input("src");
    assert_eq!(composer_text(&view, cx), "/context add src");

    click_at(cx, "kiro-context-compact-with");
    assert_eq!(composer_text(&view, cx), "/compact ");
    click_at(cx, "kiro-context-compact");
    assert_eq!(requests(&launcher, "_kiro/session/compact").len(), 1);
}

#[gpui::test]
async fn a_command_of_kiros_panel_gives_the_message_back(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    let pictures = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.composer_area.read(cx).pasted_images.len()
        })
    };
    open_kiro(KiroTab::Context, cx);
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.composer.focus_handle(cx), cx)
    });
    cx.simulate_input("fix the build [Image #1]");
    let area = view.read_with(cx, |view, _| view.composer_area.clone());
    area.update(cx, |area, _| {
        area.pasted_images.push(PastedImage {
            number: 1,
            image: Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                b"shot".to_vec(),
            )),
        })
    });

    click_at(cx, "kiro-context-add");
    assert_eq!(composer_text(&view, cx), "/context add ");
    assert_eq!(pictures(&view, cx), 0, "a command takes no pictures");
    let saved = area.read_with(cx, |area, cx| area.draft(cx));
    assert_eq!(
        (saved.text.as_str(), saved.images.len()),
        ("fix the build [Image #1]", 1),
        "the message is what is kept when Flint quits now"
    );
    cx.simulate_input("src");
    click_at(cx, "kiro-context-compact-with");
    assert_eq!(composer_text(&view, cx), "/compact ");
    cx.simulate_input("keep the plan");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "_kiro/session/compact").len(), 1);
    assert_eq!(composer_text(&view, cx), "fix the build [Image #1]");
    assert_eq!(pictures(&view, cx), 1);

    click_at(cx, "kiro-context-add");
    cx.simulate_keystrokes("cmd-a backspace");
    cx.run_until_parked();
    assert_eq!(
        composer_text(&view, cx),
        "fix the build [Image #1]",
        "it comes back when the command is given up, too"
    );
    assert_eq!(pictures(&view, cx), 1);

    click_at(cx, "kiro-context-add");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("run the tests first");
    let saved = area.read_with(cx, |area, cx| area.draft(cx));
    assert_eq!(
        (saved.text.as_str(), saved.images.len()),
        ("run the tests first\n\nfix the build [Image #1]", 1),
        "a message typed over the command is kept, too"
    );
}

#[gpui::test]
async fn kiros_mcp_tab_opens_and_dismisses_pages(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::KiroCli, &kiro(), &app_state, cx);
    open_kiro(KiroTab::Mcp, cx);
    let pages = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.thread
                .read(cx)
                .kiro()
                .map_or(0, |kiro| kiro.external_urls.len())
        })
    };
    assert_eq!(pages(&view, cx), 2);
    click_at(cx, "kiro-dismiss-url-1");
    assert_eq!(pages(&view, cx), 1);
    assert_eq!(cx.opened_url(), None);
    click_at(cx, "kiro-open-url-0");
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/one"));
    assert_eq!(pages(&view, cx), 0);
}

#[gpui::test]
async fn kiros_mcp_tab_opens_only_web_pages(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    open_kiro(KiroTab::Mcp, cx);
    let before = notices(&view, cx).len();
    launcher.agent().ask(
        "url-3",
        "_kiro/openExternalUrl",
        json!({"url": "file:///Applications/Calculator.app", "serverName": "docs"}),
    );
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "kiro-open-url-1");
    assert!(!has_bounds(cx, "kiro-open-url-2"));
    let notices = notices(&view, cx);
    assert_eq!(notices.len(), before + 1);
    assert!(notices[before].contains("file:///Applications/Calculator.app"));
}

#[gpui::test]
async fn kiros_tools_tab_switches_trust_and_settings(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    open_kiro(KiroTab::Tools, cx);
    draw(cx);
    for selector in ["kiro-trust-all", "kiro-setting-memoryReflection"] {
        let row = assert_bounds(cx, selector);
        assert!(
            row.size.width > px(80.),
            "{selector} draws its label beside the switch"
        );
    }
    let trusts = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.thread.read(cx).approves_all_tools())
    };
    let before = trusts(&view, cx);
    click_at(cx, "kiro-trust-all");
    assert_eq!(trusts(&view, cx), !before);
    click_at(cx, "kiro-trust-all");
    assert_eq!(trusts(&view, cx), before);

    click_at(cx, "kiro-setting-memoryReflection");
    let request = requests(&launcher, "session/set_config_option")
        .pop()
        .expect("the agent is asked");
    assert_eq!(request["configId"], json!("memoryReflection"));
    assert_eq!(request["value"], json!("on"));
}

#[gpui::test]
async fn kiros_hooks_steering_and_knowledge_tabs_work(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    open_kiro(KiroTab::Hooks, cx);
    click_at(cx, "kiro-hooks-refresh");
    assert_eq!(requests(&launcher, "_kiro/hooks/list").len(), 2);

    click_at(cx, "kiro-tab-Steering");
    click_at(cx, "kiro-prompt-0");
    assert_eq!(composer_text(&view, cx), "/release-notes ");

    click_at(cx, "kiro-tab-Knowledge");
    click_at(cx, "kiro-knowledge-refresh");
    click_at(cx, "kiro-knowledge-remove-0");
    click_at(cx, "kiro-knowledge-clear");
    let sent = requests(&launcher, "_kiro/knowledge");
    let subcommands = sent
        .iter()
        .filter_map(|params| params["subcommand"].as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        subcommands
            .iter()
            .filter(|subcommand| **subcommand != "show")
            .collect::<Vec<_>>(),
        [&"remove", &"clear"]
    );
    assert_eq!(&subcommands[..2], ["show", "show"]);
    let removed = sent
        .iter()
        .find(|params| params["subcommand"] == "remove")
        .expect("it is removed");
    assert_eq!(removed["target"], json!("handbook"));
    click_at(cx, "kiro-knowledge-add");
    assert_eq!(composer_text(&view, cx), "/knowledge add ");
}

#[gpui::test]
async fn kiros_knowledge_tab_says_why_it_has_nothing_and_reads_it_again(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let asked = Arc::new(Mutex::new(0));
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("_kiro/knowledge") => {
                *asked.lock() += 1;
                match *asked.lock() {
                    1 => agent.fail(id, "Method not found"),
                    2 => agent.respond(id, json!({"success": false, "message": "Switched off"})),
                    3 => agent.respond(id, json!({"entries": [{"name": "handbook"}]})),
                    _ => agent.respond(id, json!({"success": false, "message": "Busy"})),
                }
            }
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    open_kiro(KiroTab::Knowledge, cx);
    settle_motion(cx);
    assert_bounds(cx, "kiro-knowledge-error");

    click_at(cx, "kiro-knowledge-refresh");
    settle_motion(cx);
    assert_bounds(cx, "kiro-knowledge-error");
    assert!(notices(&view, cx).contains(&"Switched off".to_string()));

    click_at(cx, "kiro-knowledge-refresh");
    settle_motion(cx);
    assert!(!has_bounds(cx, "kiro-knowledge-error"));
    assert_bounds(cx, "kiro-knowledge-remove-0");

    click_at(cx, "kiro-knowledge-refresh");
    settle_motion(cx);
    assert_bounds(cx, "kiro-knowledge-remove-0");
    assert!(
        !has_bounds(cx, "kiro-knowledge-error"),
        "what was read before stays"
    );
}

#[gpui::test]
async fn kiros_rewind_tab_forks_and_starts_sessions(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_input("first");
    cx.simulate_keystrokes("enter");
    let prompt = view.read_with(cx, |view, cx| {
        view.thread
            .read(cx)
            .entries
            .iter()
            .position(|entry| matches!(entry, ThreadEntry::User { .. }))
            .expect("the prompt is in the transcript")
    });
    open_kiro(KiroTab::Rewind, cx);
    click_at(cx, &format!("kiro-rewind-{prompt}"));
    let fork = requests(&launcher, "session/fork");
    assert_eq!(
        fork[0]["_meta"]["kiro"]["messageId"],
        json!("message-1"),
        "{fork:?}"
    );

    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    open_kiro(KiroTab::Rewind, cx);
    click_at(cx, "kiro-new-session");
    assert_eq!(requests(&launcher, "session/new").len(), 2);
    click_at(cx, "kiro-past-sessions");
    view.read_with(cx, |view, cx| {
        assert!(view.composer_area.read(cx).history_menu.is_deployed())
    });
}

// omp's panel

/// omp's settings, which remembers what is written to them. Only its first terminal opens.
#[derive(Default)]
struct RecordingCli {
    terminals: Mutex<Vec<(PathBuf, Vec<String>)>>,
    written: Mutex<Vec<(String, Value)>>,
    reads: Mutex<usize>,
    /// Settings that another session or omp's terminal has changed.
    changed_elsewhere: Mutex<HashMap<String, Value>>,
}

impl OmpCli for RecordingCli {
    fn run(&self, arguments: Vec<String>) -> BoxFuture<'static, anyhow::Result<String>> {
        let argument = |index: usize| arguments.get(index).cloned().unwrap_or_default();
        let value = if argument(1) == "set" {
            self.written.lock().push((
                argument(2),
                serde_json::from_str(&argument(3)).unwrap_or(Value::Null),
            ));
            Value::Null
        } else {
            *self.reads.lock() += 1;
            let changed = self.changed_elsewhere.lock().get(&argument(2)).cloned();
            match argument(2).as_str() {
                _ if changed.is_some() => changed.unwrap_or_default(),
                "modelRoles" => json!({"smol": "anthropic/claude-haiku-4-5"}),
                "task.agentModelOverrides" => json!({"scout": "anthropic/claude-haiku-4-5"}),
                "task.disabledAgents" => json!([]),
                _ => Value::Null,
            }
        };
        Box::pin(async move { Ok(json!({ "value": value }).to_string()) })
    }

    fn read_agent_files(
        &self,
        directories: Vec<PathBuf>,
    ) -> BoxFuture<'static, Vec<(PathBuf, String, String)>> {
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
        directory: PathBuf,
        command_line: Vec<String>,
    ) -> BoxFuture<'static, anyhow::Result<()>> {
        let mut terminals = self.terminals.lock();
        terminals.push((directory, command_line));
        let is_missing = terminals.len() > 1;
        Box::pin(async move {
            anyhow::ensure!(!is_missing, "no terminal");
            Ok(())
        })
    }
}

fn omp() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/new") => {
                agent.respond(
                    id,
                    json!({"sessionId": "session-1", "configOptions": omp_models()}),
                );
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "available_commands_update", "availableCommands": [
                        {"name": "flint-tree", "description": "Tree"}]}),
                );
            }
            Some("session/load") => agent.respond(id, json!({"configOptions": omp_models()})),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            Some("_omp/extensions") => agent.respond(
                id,
                json!({"extensions": [{"id": "rule-1", "kind": "rule", "name": "Style",
                    "source": {"provider": "cursor", "providerName": "Cursor"}}]}),
            ),
            Some(name) if name.starts_with("_omp/") => agent.respond(id, json!({})),
            _ => {}
        }
    }))
}

fn open_omp<'a>(
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> (
    Arc<FakeLauncher>,
    Arc<RecordingCli>,
    Entity<ThreadView>,
    &'a mut VisualTestContext,
) {
    let launcher = omp();
    let cli = Arc::new(RecordingCli::default());
    let (view, cx) = open(Harness::Omp, &launcher, app_state, cx);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, _| thread.set_omp_cli(cli.clone()))
    });
    (launcher, cli, view, cx)
}

fn omp_tab(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Option<OmpTab> {
    view.read_with(cx, |view, cx| view.composer_area.read(cx).omp_tab)
}

struct UnansweringCli;

impl OmpCli for UnansweringCli {
    fn run(&self, _: Vec<String>) -> BoxFuture<'static, anyhow::Result<String>> {
        Box::pin(futures::future::pending())
    }

    fn read_agent_files(
        &self,
        _: Vec<PathBuf>,
    ) -> BoxFuture<'static, Vec<(PathBuf, String, String)>> {
        Box::pin(futures::future::pending())
    }

    fn open_terminal(&self, _: PathBuf, _: Vec<String>) -> BoxFuture<'static, anyhow::Result<()>> {
        Box::pin(futures::future::pending())
    }
}

fn is_panel_revealed(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Option<bool> {
    view.read_with(cx, |view, cx| {
        view.composer_area
            .read(cx)
            .harness_panel_gate
            .as_ref()
            .map(ui::ReadyGate::is_revealed)
    })
}

#[gpui::test]
async fn omps_panel_with_its_settings_at_hand_is_seen_at_once(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, view, cx) = open_omp(&app_state, cx);
    press_composer_menu(cx, "Model roles");
    draw(cx);
    assert_eq!(is_panel_revealed(&view, cx), Some(true));
}

#[gpui::test]
async fn omps_panel_stays_unseen_while_its_settings_are_read(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, view, cx) = open_omp(&app_state, cx);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, _| thread.set_omp_cli(Arc::new(UnansweringCli)))
    });
    press_composer_menu(cx, "Model roles");
    draw(cx);
    assert_eq!(is_panel_revealed(&view, cx), Some(false));

    cx.executor().advance_clock(ui::READY_GATE_DEADLINE);
    draw(cx);
    assert_eq!(
        is_panel_revealed(&view, cx),
        Some(true),
        "a slow read is not waited for"
    );
}

#[gpui::test]
async fn omps_menu_and_tabs_open_its_panel(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, cli, view, cx) = open_omp(&app_state, cx);
    press_composer_menu(cx, "Model roles");
    assert_eq!(omp_tab(&view, cx), Some(OmpTab::Roles));
    for (label, tab) in [
        ("Extensions", OmpTab::Extensions),
        ("Session tree", OmpTab::Tree),
        ("Task agents", OmpTab::Agents),
        ("Model roles", OmpTab::Roles),
    ] {
        click_at(cx, &format!("omp-tab-{label}"));
        assert_eq!(omp_tab(&view, cx), Some(tab));
    }
    let reads = *cli.reads.lock();
    click_at(cx, "omp-panel-refresh");
    assert!(*cli.reads.lock() > reads);
    click_at(cx, "omp-tab-Extensions");
    let listed = requests(&launcher, "_omp/extensions").len();
    click_at(cx, "omp-panel-refresh");
    assert_eq!(requests(&launcher, "_omp/extensions").len(), listed + 1);
    click_at(cx, "omp-panel-close");
    assert_eq!(omp_tab(&view, cx), None);
}

#[gpui::test]
async fn omps_roles_are_set_and_cleared(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, cli, _view, cx) = open_omp(&app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(900.)));
    press_composer_menu(cx, "Model roles");
    draw(cx);

    open_popover(cx, "omp-role-level-smol");
    click_at(cx, "MENU_ITEM-high");
    let last = |cli: &RecordingCli| cli.written.lock().last().cloned();
    assert_eq!(
        last(&cli),
        Some((
            "modelRoles".into(),
            json!({"smol": "anthropic/claude-haiku-4-5:high"})
        ))
    );

    open_popover(cx, "omp-role-smol");
    cx.simulate_input("opus");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        last(&cli),
        Some((
            "modelRoles".into(),
            json!({"smol": "anthropic/claude-opus-4-5:high"})
        ))
    );

    click_at(cx, "omp-role-clear-smol");
    assert_eq!(last(&cli), Some(("modelRoles".into(), json!({}))));
}

#[gpui::test]
async fn omps_agents_are_switched_and_overridden(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, cli, view, cx) = open_omp(&app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(900.)));
    press_composer_menu(cx, "Task agents");
    draw(cx);
    let index = view.read_with(cx, |view, cx| {
        let config = view.thread.read(cx).omp.config.as_ref();
        config
            .and_then(|config| {
                config
                    .agents
                    .iter()
                    .position(|agent| agent.name.as_ref() == "scout")
            })
            .expect("the agent is listed")
    });
    let last = |cli: &RecordingCli| cli.written.lock().last().cloned();

    click_at(cx, &format!("omp-agent-enabled-{index}"));
    assert_eq!(
        last(&cli),
        Some(("task.disabledAgents".into(), json!(["scout"])))
    );
    click_at(cx, &format!("omp-agent-enabled-{index}"));
    assert_eq!(last(&cli), Some(("task.disabledAgents".into(), json!([]))));

    open_popover(cx, &format!("omp-agent-{index}"));
    cx.simulate_input("opus");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        last(&cli),
        Some((
            "task.agentModelOverrides".into(),
            json!({"scout": "anthropic/claude-opus-4-5"})
        ))
    );
    click_at(cx, &format!("omp-agent-clear-{index}"));
    assert_eq!(
        last(&cli),
        Some(("task.agentModelOverrides".into(), json!({})))
    );
}

#[gpui::test]
async fn omps_agents_keep_what_was_changed_elsewhere(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, cli, _view, cx) = open_omp(&app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(900.)));
    press_composer_menu(cx, "Task agents");
    draw(cx);
    cli.changed_elsewhere.lock().extend([
        ("task.disabledAgents".to_string(), json!(["reviewer"])),
        (
            "task.agentModelOverrides".to_string(),
            json!({"reviewer": "openai-codex/gpt-6.3-astra", "scout": "anthropic/claude-haiku-4-5"}),
        ),
    ]);
    click_at(cx, "omp-agent-enabled-0");
    click_at(cx, "omp-agent-clear-0");
    assert_eq!(
        *cli.written.lock(),
        [
            (
                "task.disabledAgents".to_string(),
                json!(["reviewer", "scout"])
            ),
            (
                "task.agentModelOverrides".to_string(),
                json!({"reviewer": "openai-codex/gpt-6.3-astra"})
            ),
        ]
    );
}

#[gpui::test]
async fn omps_panel_reads_the_settings_each_time_it_opens(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, cli, _view, cx) = open_omp(&app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(900.)));
    press_composer_menu(cx, "Model roles");
    draw(cx);
    assert_bounds(cx, "omp-role-clear-smol");
    click_at(cx, "omp-panel-close");

    cli.changed_elsewhere
        .lock()
        .insert("modelRoles".into(), json!({}));
    press_composer_menu(cx, "Model roles");
    draw(cx);
    assert!(!has_bounds(cx, "omp-role-clear-smol"));
}

#[gpui::test]
async fn omps_extensions_are_switched_by_provider(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, _cli, _view, cx) = open_omp(&app_state, cx);
    press_composer_menu(cx, "Extensions");
    click_at(cx, "omp-provider-0");
    assert_eq!(
        requests(&launcher, "_omp/extensions/toggle"),
        [json!({"providerId": "cursor", "enabled": false})]
    );
}

#[gpui::test]
async fn omps_tree_goes_to_the_clicked_entry(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, _cli, view, cx) = open_omp(&app_state, cx);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.omp.extension.tree = serde_json::from_value(json!({"leafId": "b", "entries": [
                {"id": "a", "kind": "user", "text": "First", "depth": 0, "onPath": true},
                {"id": "b", "kind": "assistant", "text": "Second", "depth": 1, "onPath": true}]}))
            .ok();
            assert!(thread.omp.extension.tree.is_some());
            cx.notify();
        });
        view.composer_area.update(cx, |composer_area, cx| {
            composer_area.omp_tab = Some(OmpTab::Tree);
            cx.notify();
        });
    });
    click_at(cx, "omp-tree-entry-0");
    let sent = prompts(&launcher).pop().expect("omp is asked").to_string();
    assert!(
        sent.contains("/flint-navigate") && sent.contains(r#"\"id\":\"a\""#),
        "{sent}"
    );
}

#[gpui::test]
async fn the_text_of_a_tree_entry_goes_below_the_message(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, view, cx) = open_omp(&app_state, cx);
    let hand_over = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            view.thread.update(cx, |thread, cx| {
                thread.omp.extension.composer_text = Some("First".into());
                cx.notify();
            })
        });
        cx.run_until_parked();
    };
    hand_over(cx);
    assert_eq!(composer_text(&view, cx), "First");
    clear(&view, cx);
    cx.simulate_input("fix the build");
    hand_over(cx);
    assert_eq!(composer_text(&view, cx), "fix the build\n\nFirst");
}

#[gpui::test]
async fn omps_tree_stays_in_its_place_while_it_is_read_again(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, view, cx) = open_omp(&app_state, cx);
    let set_tree_loading = |is_loading: bool, cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            view.thread.update(cx, |thread, cx| {
                thread.omp.extension.tree_loading = is_loading;
                cx.notify();
            })
        });
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    };
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.omp.extension.tree = serde_json::from_value(json!({"leafId": "a", "entries": [
                {"id": "a", "kind": "user", "text": "First", "depth": 0, "onPath": true}]}))
            .ok();
            cx.notify();
        });
        view.composer_area.update(cx, |composer_area, cx| {
            composer_area.omp_tab = Some(OmpTab::Tree);
            cx.notify();
        });
    });
    set_tree_loading(false, cx);
    let places = |cx: &mut VisualTestContext| {
        ["omp-tree-entry-0", "harness-panel"].map(|name| assert_bounds(cx, name))
    };
    let still = places(cx);

    for is_loading in [true, false] {
        set_tree_loading(is_loading, cx);
        assert_eq!(places(cx), still, "read again: {is_loading}");
    }
}

#[gpui::test]
async fn omps_terminal_hands_the_session_back(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, cli, view, cx) = open_omp(&app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(2000.)));
    let is_in_terminal = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.thread.read(cx).omp.in_terminal)
    };
    cx.simulate_input("/settings");
    cx.simulate_keystrokes("escape enter");
    cx.run_until_parked();
    click_at(cx, "omp-open-terminal");
    let terminal = (
        PathBuf::from("/code/app"),
        ["agent", "--resume", "session-1"]
            .map(String::from)
            .to_vec(),
    );
    assert_eq!(*cli.terminals.lock(), std::slice::from_ref(&terminal));
    assert!(is_in_terminal(cx));

    click_at(cx, "omp-pick-up");
    assert!(!is_in_terminal(cx));

    press_composer_menu(cx, "Continue in omp's terminal (tree, branch, settings…)");
    assert_eq!(*cli.terminals.lock(), [terminal.clone(), terminal]);
    view.read_with(cx, |view, cx| {
        assert!(view.thread.read(cx).entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, is_error: true } if text.contains("no terminal")
        )))
    });
}

#[gpui::test]
async fn omps_menu_runs_its_commands(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, _cli, _view, cx) = open_omp(&app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(2000.)));
    let actions = crate::thread::omp::SESSION_ACTIONS
        .iter()
        .flat_map(|(_, actions)| *actions);
    for action in actions {
        let sent_before = prompts(&launcher).len();
        press_composer_menu(cx, action.label);
        if action.command == "/model" {
            assert_bounds(cx, "model-hub");
            assert_eq!(prompts(&launcher).len(), sent_before);
            cx.simulate_keystrokes("escape");
            draw(cx);
            assert!(!has_bounds(cx, "model-hub"));
            continue;
        }
        let sent = prompts(&launcher).pop().expect("omp is asked");
        assert_eq!(sent[0]["text"], json!(action.command), "{}", action.label);
    }
    press_composer_menu(cx, "Fork into a copy");
    assert_eq!(requests(&launcher, "session/fork").len(), 1);
}

#[gpui::test]
async fn the_sources_of_a_web_search_open_in_the_browser(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, view, cx) = open_omp(&app_state, cx);
    let search = tool_entry(
        "search",
        "Search",
        ToolKind::Fetch,
        ToolCallStatus::Completed,
        Some("web_search"),
        Some(json!({"query": "gpui"})),
        Some(
            json!({"details": {"response": {"answer": "It draws.", "sources": [
            {"title": "GPUI", "url": "https://gpui.rs"}]}}}),
        ),
    );
    push_entries(&view, cx, vec![ThreadEntry::Tool(search)]);
    click_at(cx, "thread-tool-header-0");
    draw(cx);
    let source = cx
        .debug_bounds_with_prefix("")
        .into_iter()
        .find(|(name, _)| name.ends_with("-source-0"))
        .map(|(name, _)| name)
        .expect("the source is listed");
    click_at(cx, &source);
    draw(cx);
    assert_eq!(cx.opened_url(), None);
    click_at(cx, "MENU_ITEM-Open in Browser");
    assert_eq!(cx.opened_url().as_deref(), Some("https://gpui.rs"));
}

#[gpui::test]
async fn an_omp_task_with_subagents_opens_them_instead_of_its_body(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, _, view, cx) = open_omp(&app_state, cx);
    let task = |raw_output: Value| {
        json!({"sessionUpdate": "tool_call", "toolCallId": "task", "title": "task",
            "kind": "other", "status": "completed", "rawInput": {"tasks": [{"name": "Reader"}]},
            "content": [{"type": "content", "content": {"type": "text", "text": "All done"}}],
            "rawOutput": raw_output})
    };
    let is_open = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.timeline.read(cx).is_entry_expanded(0, cx)
        })
    };
    launcher.agent().update("session-1", task(json!({})));
    cx.run_until_parked();
    click_at(cx, "thread-tool-header-0");
    draw(cx);
    assert_bounds(cx, "thread-tool-body-0");
    click_at(cx, "thread-tool-header-0");
    assert!(!is_open(cx));

    launcher.agent().update(
        "session-1",
        task(json!({"details": {"results": [
            {"index": 0, "id": "Reader", "agent": "task", "output": "# Readme"}]}})),
    );
    cx.run_until_parked();
    click_at(cx, "thread-tool-header-0");
    draw(cx);
    assert!(!is_open(cx), "the subagent's view shows all there is");
    assert!(!has_bounds(cx, "thread-tool-body-0"));
    assert_bounds(cx, "thread-child-report-Reader");
}

// The review panel

#[gpui::test]
async fn the_review_key_shows_and_hides_the_panel(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    show_inspector(&view, cx);
    draw(cx);
    assert_bounds(cx, "agents-inspector");
    for is_shown in [false, true] {
        cx.simulate_keystrokes("cmd-shift-r");
        draw(cx);
        view.read_with(cx, |view, _| {
            assert_eq!(view.review_panel().is_some(), is_shown)
        });
    }
}

/// Opens the panel on a folder with two files, in a window of `width`.
async fn open_review(
    width: f32,
    cx: &mut TestAppContext,
) -> (Entity<ThreadView>, &mut VisualTestContext) {
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"a.rs": "one\n", "b.rs": "two\n"}))
        .await;
    let (view, cx) = open(Harness::ClaudeCode, &idle_agent(), &app_state, cx);
    cx.simulate_resize(gpui::size(px(width), px(900.)));
    cx.simulate_keystrokes("cmd-shift-r");
    draw(cx);
    assert_bounds(cx, "agents-inspector");
    (view, cx)
}

#[gpui::test]
async fn opening_the_review_panel_again_shows_new_files(cx: &mut TestAppContext) {
    let (_, cx) = open_review(1600., cx).await;
    cx.simulate_keystrokes("cmd-shift-r");
    settle_motion(cx);
    let app_state = cx.update(|_, cx| AppState::global(cx));
    app_state
        .fs
        .as_fake()
        .insert_file("/code/app/c.rs", b"three\n".to_vec())
        .await;
    cx.simulate_keystrokes("cmd-shift-r");
    draw(cx);
    assert_bounds(cx, "inspector-tree-c.rs");
}

fn is_selected(cx: &mut VisualTestContext, row: &str) -> bool {
    draw(cx);
    let row = assert_bounds(cx, row);
    bounds_for(cx, "inspector-tree-selected")
        .is_some_and(|selected| selected.contains(&row.center()))
}

#[gpui::test]
async fn files_are_found_and_opened_with_the_keyboard(cx: &mut TestAppContext) {
    let (view, cx) = open_review(1600., cx).await;
    let shown = |cx: &mut VisualTestContext| {
        shown_inspector(&view, cx).read_with(cx, |inspector, cx| inspector.active_file_text(cx))
    };
    click_at(cx, "inspector-find-file");
    cx.simulate_input("rs");
    assert!(is_selected(cx, "inspector-tree-a.rs"));
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(cx).as_deref(), Some("one\n"));
    cx.simulate_keystrokes("down");
    assert!(is_selected(cx, "inspector-tree-b.rs"));
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(cx).as_deref(), Some("two\n"));
    cx.simulate_keystrokes("down");
    assert!(
        is_selected(cx, "inspector-tree-a.rs"),
        "the list wraps around"
    );
    cx.simulate_keystrokes("up");
    assert!(is_selected(cx, "inspector-tree-b.rs"));

    cx.simulate_input("x");
    draw(cx);
    assert!(!has_bounds(cx, "inspector-tree-a.rs"));
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(cx).as_deref(), Some("two\n"), "nothing was found");

    assert_bounds(cx, "CLOSE_BUTTON-inspector-clear-filter");
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!has_bounds(cx, "CLOSE_BUTTON-inspector-clear-filter"));
    assert_bounds(cx, "inspector-tree-a.rs");
    assert!(!has_bounds(cx, "inspector-tree-selected"));

    cx.simulate_input("b.");
    draw(cx);
    assert!(!has_bounds(cx, "inspector-tree-a.rs"));
    click_at(cx, "CLOSE_BUTTON-inspector-clear-filter");
    draw(cx);
    assert_bounds(cx, "inspector-tree-a.rs");
    cx.simulate_input("a.");
    draw(cx);
    assert!(
        !has_bounds(cx, "inspector-tree-b.rs"),
        "the field keeps the keyboard"
    );
}

#[gpui::test]
async fn the_arrows_walk_through_the_tree_of_files(cx: &mut TestAppContext) {
    let (view, cx) = open_review(1600., cx).await;
    let app_state = cx.update(|_, cx| AppState::global(cx));
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app/docs", json!({"guide.md": "guide\n"}))
        .await;
    cx.simulate_keystrokes("cmd-shift-r");
    settle_motion(cx);
    cx.simulate_keystrokes("cmd-shift-r");
    click_at(cx, "inspector-find-file");
    cx.simulate_keystrokes("down");
    assert!(is_selected(cx, "inspector-tree-docs"));
    cx.simulate_keystrokes("enter");
    cx.simulate_keystrokes("down");
    assert!(is_selected(cx, "inspector-tree-guide.md"));
    cx.simulate_keystrokes("enter");
    assert_eq!(
        shown_inspector(&view, cx)
            .read_with(cx, |inspector, cx| inspector.active_file_text(cx))
            .as_deref(),
        Some("guide\n")
    );
    cx.simulate_keystrokes("up enter");
    draw(cx);
    assert!(!has_bounds(cx, "inspector-tree-guide.md"));
}

#[gpui::test]
async fn hiding_the_review_panel_gives_the_keyboard_back_to_the_composer(cx: &mut TestAppContext) {
    let (view, cx) = open_review(1600., cx).await;
    click_at(cx, "inspector-tree-a.rs");
    for part in [
        "inspector-file-tab-0",
        "inspector-filter",
        "inspector-file-body",
    ] {
        click_at(cx, part);
        cx.simulate_keystrokes("cmd-shift-r");
        settle_motion(cx);
        assert!(!has_bounds(cx, "agents-inspector"));
        cx.simulate_input("typed");
        assert_eq!(composer_text(&view, cx), "typed", "after a click on {part}");
        clear(&view, cx);
        cx.simulate_keystrokes("cmd-shift-r");
        draw(cx);
        assert_bounds(cx, "agents-inspector");
        // Opening the panel shows the changes.
        click_at(cx, "inspector-file-tab-0");
    }
}

#[gpui::test]
async fn hiding_the_review_panel_leaves_the_focus_outside_of_it_alone(cx: &mut TestAppContext) {
    let (view, cx) = open_review(1600., cx).await;
    focus_transcript(cx);
    let transcript_is_focused = |cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, _| {
            view.transcript_focus.is_focused(window)
        })
    };
    assert!(transcript_is_focused(cx));
    cx.simulate_keystrokes("cmd-shift-r");
    settle_motion(cx);
    assert!(transcript_is_focused(cx));
    cx.simulate_input("typed");
    assert_eq!(
        composer_text(&view, cx),
        "typed",
        "what is typed in the transcript goes to the message"
    );
}

#[gpui::test]
async fn closing_a_file_keeps_the_keyboard_in_the_review_panel(cx: &mut TestAppContext) {
    let (view, cx) = open_review(1600., cx).await;
    click_at(cx, "inspector-tree-a.rs");
    click_at(cx, "inspector-file-body");
    click_at(cx, "inspector-close-tab-0");
    draw(cx);
    let inspector = shown_inspector(&view, cx);
    cx.update(|window, cx| {
        assert!(inspector.focus_handle(cx).contains_focused(window, cx));
    });
    cx.simulate_keystrokes("cmd-shift-r");
    assert!(
        view.read_with(cx, |view, _| view.review_panel().is_none()),
        "the keys of the window still work"
    );

    cx.simulate_keystrokes("cmd-shift-r");
    click_at(cx, "inspector-tree-b.rs");
    click_at(cx, "inspector-filter");
    click_at(cx, "inspector-close-tab-0");
    cx.simulate_input("b");
    draw(cx);
    assert!(
        !has_bounds(cx, "inspector-tree-a.rs"),
        "the filter still has the keyboard"
    );
}

#[gpui::test]
async fn closing_the_panel_from_its_filter_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let (view, cx) = open_review(1000., cx).await;
    assert!(!has_bounds(cx, "inspector-filter"));
    click_at(cx, "inspector-find-file");
    draw(cx);
    assert_bounds(cx, "inspector-filter");
    view.update_in(cx, |view, window, cx| view.browse_files(window, cx));
    settle_motion(cx);
    assert!(view.read_with(cx, |view, _| view.review_panel().is_none()));
    cx.simulate_input("typed");
    assert_eq!(composer_text(&view, cx), "typed");
    cx.simulate_keystrokes("cmd-shift-r");
    assert!(view.read_with(cx, |view, _| view.review_panel().is_some()));
}

#[gpui::test]
async fn a_wide_panel_closes_from_browse_files_and_shows_the_tree_again(cx: &mut TestAppContext) {
    let (view, cx) = open_review(1600., cx).await;
    assert_bounds(cx, "inspector-tree-a.rs");
    click_at(cx, "inspector-find-file");
    view.update_in(cx, |view, window, cx| view.browse_files(window, cx));
    settle_motion(cx);
    assert!(!has_bounds(cx, "inspector-filter"));
    assert!(!has_bounds(cx, "inspector-tree-a.rs"));
    view.update_in(cx, |view, window, cx| view.browse_files(window, cx));
    draw(cx);
    assert_bounds(cx, "inspector-tree-a.rs");
    cx.simulate_keystrokes("cmd-shift-r");
    assert!(
        view.read_with(cx, |view, _| view.review_panel().is_none()),
        "the keys of the window still work"
    );
}

fn send_now(cx: &mut VisualTestContext, row: &str) {
    draw(cx);
    right_click(cx, row);
    click_at(cx, "MENU_ITEM-Send Now");
}
