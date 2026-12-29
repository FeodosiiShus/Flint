use std::sync::Arc;

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::*;
use crate::{
    acp::tests::{FakeLauncher, method},
    harness::Harness,
    thread::kiro::KiroTab,
    thread_view::omp_panel::OmpTab,
};

fn panel_tree() -> Value {
    json!({
        "leafId": "e2",
        "entries": [
            {"id": "e1", "depth": 0, "kind": "user", "text": "First question", "onPath": true},
            {"id": "e2", "depth": 1, "kind": "assistant", "text": "Second answer", "onPath": true}
        ]
    })
}

fn panel_request_arguments(message: &Value) -> Option<Value> {
    let text = message["params"]["prompt"][0]["text"].as_str()?;
    let (_, arguments) = text.split_once(' ')?;
    serde_json::from_str(arguments).ok()
}

fn write_panel_answer(message: &Value, answer: &Value) {
    let Some(arguments) = panel_request_arguments(message) else {
        return;
    };
    let Some(out) = arguments["out"].as_str() else {
        return;
    };
    std::fs::write(out, answer.to_string()).unwrap();
}

fn tree_panel_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => {
                agent.respond(id, json!({"sessionId": "session-1"}));
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "available_commands_update", "availableCommands": [
                        {"name": "flint-tree", "description": "tree"},
                        {"name": "flint-navigate", "description": "navigate"}
                    ]}),
                );
            }
            Some("session/prompt") => {
                let text = message["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or_default();
                if text.starts_with("/flint-tree ") {
                    write_panel_answer(message, &panel_tree());
                } else if text.starts_with("/flint-navigate ") {
                    let entry = panel_request_arguments(message)
                        .and_then(|arguments| arguments["id"].as_str().map(str::to_string))
                        .unwrap_or_default();
                    let editor_text = match entry.as_str() {
                        "e1" => "First question restored",
                        "e2" => "Second answer restored",
                        _ => "Unknown entry",
                    };
                    let answer = json!({
                        "cancelled": false,
                        "editorText": editor_text,
                        "tree": panel_tree()
                    });
                    write_panel_answer(message, &answer);
                }
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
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

#[gpui::test]
async fn omps_panels_open_with_commands_and_close_with_escape(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for (command, tab) in [
        ("/agents", OmpTab::Agents),
        ("/extensions", OmpTab::Extensions),
    ] {
        let (_launcher, _cli, view, cx) = open_omp(&app_state, cx);
        type_and_send(cx, &[command]);
        cx.run_until_parked();
        draw(cx);
        assert_eq!(omp_tab(&view, cx), Some(tab), "{command}");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        draw(cx);
        assert_eq!(omp_tab(&view, cx), None, "{command}");
        cx.simulate_input("x");
        assert_eq!(
            composer_text(&view, cx),
            "x",
            "{command} gives the keyboard back to the message"
        );
    }
}

#[gpui::test]
async fn kiros_panels_open_with_commands_and_close_with_escape(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for (command, tab) in [
        ("/tools", KiroTab::Tools),
        ("/mcp", KiroTab::Mcp),
        ("/hooks", KiroTab::Hooks),
    ] {
        let launcher = kiro();
        let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
        type_and_send(cx, &[command]);
        cx.run_until_parked();
        draw(cx);
        assert_eq!(kiro_tab(&view, cx), Some(tab), "{command}");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        draw(cx);
        assert_eq!(kiro_tab(&view, cx), None, "{command}");
        cx.simulate_input("x");
        assert_eq!(
            composer_text(&view, cx),
            "x",
            "{command} gives the keyboard back to the message"
        );
    }
}

#[gpui::test]
async fn omps_panel_tabs_move_with_left_and_right(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, view, cx) = open_omp(&app_state, cx);
    type_and_send(cx, &["/extensions"]);
    cx.run_until_parked();
    draw(cx);
    assert_eq!(omp_tab(&view, cx), Some(OmpTab::Extensions));
    assert_bounds(cx, "omp-provider-0");

    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        omp_tab(&view, cx),
        Some(OmpTab::Roles),
        "right wraps to the first tab"
    );
    assert_bounds(cx, "omp-role-smol");
    assert!(!has_bounds(cx, "omp-provider-0"));

    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(omp_tab(&view, cx), Some(OmpTab::Agents));
    assert_bounds(cx, "omp-agent-enabled-0");

    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(omp_tab(&view, cx), Some(OmpTab::Roles));

    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        omp_tab(&view, cx),
        Some(OmpTab::Extensions),
        "left wraps to the last tab"
    );
    assert_bounds(cx, "omp-provider-0");
}

#[gpui::test]
async fn kiros_panel_tabs_move_with_left_and_right(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    type_and_send(cx, &["/mcp"]);
    cx.run_until_parked();
    draw(cx);
    assert_eq!(kiro_tab(&view, cx), Some(KiroTab::Mcp));
    assert_bounds(cx, "kiro-open-url-0");

    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(kiro_tab(&view, cx), Some(KiroTab::Tools));
    assert_bounds(cx, "kiro-trust-all");
    assert!(!has_bounds(cx, "kiro-open-url-0"));

    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(kiro_tab(&view, cx), Some(KiroTab::Mcp));
    assert_bounds(cx, "kiro-open-url-0");

    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(kiro_tab(&view, cx), Some(KiroTab::Context));
    assert_bounds(cx, "kiro-context-remove-1");

    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        kiro_tab(&view, cx),
        Some(KiroTab::Rewind),
        "left wraps to the last tab"
    );

    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        kiro_tab(&view, cx),
        Some(KiroTab::Context),
        "right wraps to the first tab"
    );
}

#[gpui::test]
async fn omps_extension_entries_activate_with_enter(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, _cli, view, cx) = open_omp(&app_state, cx);
    type_and_send(cx, &["/extensions"]);
    cx.run_until_parked();
    draw(cx);
    assert_eq!(omp_tab(&view, cx), Some(OmpTab::Extensions));
    assert_bounds(cx, "omp-provider-0");
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        requests(&launcher, "_omp/extensions/toggle"),
        [json!({"providerId": "cursor", "enabled": false})]
    );
}

#[gpui::test]
async fn kiros_tools_entries_move_and_activate_with_arrows_and_enter(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    type_and_send(cx, &["/tools"]);
    cx.run_until_parked();
    draw(cx);
    assert_eq!(kiro_tab(&view, cx), Some(KiroTab::Tools));
    let trusts = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.thread.read(cx).approves_all_tools())
    };
    assert!(!trusts(&view, cx));
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        trusts(&view, cx),
        "down selects the first entry and Enter switches it"
    );

    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let last = requests(&launcher, "session/set_config_option")
        .pop()
        .expect("the settings entry is selected by wrapping up");
    assert_eq!(last["configId"], json!("memoryReflection"));
    assert_eq!(last["value"], json!("on"));

    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        !trusts(&view, cx),
        "down wraps back to the first entry and Enter switches it again"
    );
}

#[gpui::test]
async fn kiros_mcp_entries_activate_with_enter(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    type_and_send(cx, &["/mcp"]);
    cx.run_until_parked();
    draw(cx);
    assert_eq!(kiro_tab(&view, cx), Some(KiroTab::Mcp));
    assert_bounds(cx, "kiro-open-url-0");
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/one"));

    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/two"));
}

#[gpui::test]
async fn omps_tree_entries_move_and_activate_with_the_keyboard(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = tree_panel_agent();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    type_and_send(cx, &["/tree"]);
    cx.run_until_parked();
    draw(cx);
    assert_eq!(omp_tab(&view, cx), Some(OmpTab::Tree));
    assert_bounds(cx, "omp-tree-entry-0");
    assert_bounds(cx, "omp-tree-entry-1");

    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "Second answer restored");
    let sent = prompts(&launcher).pop().expect("omp is asked").to_string();
    assert!(
        sent.contains("/flint-navigate") && sent.contains(r#"\"id\":\"e2\""#),
        "{sent}"
    );

    clear(&view, cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(omp_tab(&view, cx), None);
    cx.simulate_input("x");
    assert_eq!(composer_text(&view, cx), "x");
}

fn tall_tree_panel_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => {
                agent.respond(id, json!({"sessionId": "session-1"}));
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "available_commands_update", "availableCommands": [
                        {"name": "flint-tree", "description": "tree"}
                    ]}),
                );
            }
            Some("session/prompt") => {
                let text = message["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or_default();
                if text.starts_with("/flint-tree ") {
                    let entries: Vec<Value> = (0..20)
                        .map(|index| {
                            json!({
                                "id": format!("e{index}"),
                                "depth": 0,
                                "kind": "user",
                                "text": format!("Entry {index}"),
                                "onPath": true
                            })
                        })
                        .collect();
                    write_panel_answer(message, &json!({"leafId": "e0", "entries": entries}));
                }
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
            Some(name) if name.starts_with("_omp/") => agent.respond(id, json!({})),
            _ => {}
        }
    }))
}

#[gpui::test]
async fn panels_wait_for_an_arrow_before_running_an_entry(cx: &mut TestAppContext) {
    let app_state = init(cx);
    {
        let launcher = kiro();
        let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
        type_and_send(cx, &["/tools"]);
        cx.run_until_parked();
        draw(cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(
            !view.read_with(cx, |view, cx| view.thread.read(cx).approves_all_tools()),
            "Enter before an arrow runs nothing"
        );
        assert_eq!(kiro_tab(&view, cx), Some(KiroTab::Tools));
    }
    {
        let launcher = kiro();
        let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
        type_and_send(cx, &["/context"]);
        cx.run_until_parked();
        draw(cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(
            requests(&launcher, "_kiro/session/context")
                .iter()
                .all(|params| params["subcommand"] != "remove"),
            "Enter before an arrow removes no path"
        );
        assert_eq!(kiro_tab(&view, cx), Some(KiroTab::Context));
    }
    {
        let launcher = kiro();
        let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
        type_and_send(cx, &["/knowledge"]);
        cx.run_until_parked();
        draw(cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(
            requests(&launcher, "_kiro/knowledge")
                .iter()
                .all(|params| params["subcommand"] != "remove"),
            "Enter before an arrow removes no knowledge base"
        );
        assert_eq!(kiro_tab(&view, cx), Some(KiroTab::Knowledge));
    }
}

#[gpui::test]
async fn omps_tree_selected_entry_scrolls_into_view(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = tall_tree_panel_agent();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    type_and_send(cx, &["/tree"]);
    cx.run_until_parked();
    draw(cx);
    assert_eq!(omp_tab(&view, cx), Some(OmpTab::Tree));
    for _ in 0..18 {
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
    }
    draw(cx);
    draw(cx);
    let body = assert_bounds(cx, "omp-panel-body");
    let selected = assert_bounds(cx, "omp-tree-entry-17");
    assert!(
        selected.top() >= body.top() - px(1.),
        "the selected entry is at or below the top of the list: {selected:?} in {body:?}"
    );
    assert!(
        selected.bottom() <= body.bottom() + px(1.),
        "the selected entry is at or above the bottom of the list: {selected:?} in {body:?}"
    );
}

#[gpui::test]
async fn omps_tree_selected_entry_stands_out_from_the_current_entry(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = tree_panel_agent();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    type_and_send(cx, &["/tree"]);
    cx.run_until_parked();
    draw(cx);
    let before = cx.update(|window, _| window.painted_shadows().len());
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    draw(cx);
    let after = cx.update(|window, _| window.painted_shadows().len());
    assert_eq!(omp_tab(&view, cx), Some(OmpTab::Tree));
    let selected = assert_bounds(cx, "omp-tree-entry-0");
    let current = assert_bounds(cx, "omp-tree-entry-1");
    assert!(
        selected.top() < current.top(),
        "the selected entry is not the current one"
    );
    assert!(
        after > before,
        "the selected entry gets a focus ring the current entry does not: {before} then {after}"
    );
}

#[gpui::test]
async fn omps_tree_restored_message_gets_the_keyboard(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = tree_panel_agent();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    type_and_send(cx, &["/tree"]);
    cx.run_until_parked();
    draw(cx);
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(composer_text(&view, cx), "First question restored");
    assert_eq!(
        omp_tab(&view, cx),
        None,
        "choosing a tree entry closes the panel"
    );
    cx.simulate_input("!");
    assert_eq!(composer_text(&view, cx), "First question restored!");
}

#[gpui::test]
async fn more_panel_rows_work_from_the_keyboard(cx: &mut TestAppContext) {
    let app_state = init(cx);
    {
        let (_launcher, cli, view, cx) = open_omp(&app_state, cx);
        type_and_send(cx, &["/agents"]);
        cx.run_until_parked();
        draw(cx);
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(
            cli.written.lock().last().cloned(),
            Some(("task.disabledAgents".into(), json!(["scout"])))
        );
        assert_eq!(omp_tab(&view, cx), Some(OmpTab::Agents));
    }
    {
        let launcher = kiro();
        let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
        type_and_send(cx, &["/context"]);
        cx.run_until_parked();
        draw(cx);
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let sent = requests(&launcher, "_kiro/session/context");
        assert!(
            sent.iter().any(|params| {
                params["subcommand"] == "remove" && params["path"] == "docs/*.md"
            }),
            "{sent:?}"
        );
        assert_eq!(kiro_tab(&view, cx), Some(KiroTab::Context));
    }
    {
        let launcher = kiro();
        let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
        type_and_send(cx, &["/prompts"]);
        cx.run_until_parked();
        draw(cx);
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(composer_text(&view, cx), "/release-notes ");
    }
    {
        let launcher = kiro();
        let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
        type_and_send(cx, &["/knowledge"]);
        cx.run_until_parked();
        draw(cx);
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let sent = requests(&launcher, "_kiro/knowledge");
        assert!(
            sent.iter().any(|params| {
                params["subcommand"] == "remove" && params["target"] == "handbook"
            }),
            "{sent:?}"
        );
        assert_eq!(kiro_tab(&view, cx), Some(KiroTab::Knowledge));
    }
}

/// The ring of the whole row is wider than the control.
fn has_ring_of_its_own(cx: &mut VisualTestContext, selector: &str) -> bool {
    let control = assert_bounds(cx, selector);
    cx.update(|window, _| {
        let scale_factor = window.scale_factor();
        let center = control.center().scale(scale_factor);
        let widest_ring = (control.size.width + px(4.)).scale(scale_factor);
        window.painted_shadows().iter().any(|shadow| {
            shadow.inset == 1
                && shadow.color.a > 0.
                && shadow.element_bounds.size.width <= widest_ring
                && shadow.element_bounds.contains(&center)
        })
    })
}

#[gpui::test]
async fn each_control_of_an_agent_row_shows_when_it_is_selected(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, view, cx) = open_omp(&app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(900.)));
    type_and_send(cx, &["/agents"]);
    cx.run_until_parked();
    draw(cx);
    let (stops_before, index) = view.read_with(cx, |view, cx| {
        let config = view.thread.read(cx).omp.config.as_ref();
        let config = config.expect("the settings of omp are read");
        let index = config
            .agents
            .iter()
            .position(|agent| agent.name.as_ref() == "scout")
            .expect("the agent is listed");
        // Only the row of scout has an override, and with it a third control.
        (index * 2, index)
    });
    for _ in 0..stops_before {
        cx.simulate_keystrokes("down");
    }
    let controls = [
        format!("omp-agent-enabled-{index}"),
        format!("omp-agent-{index}"),
        format!("omp-agent-clear-{index}"),
    ];
    for selected in &controls {
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        draw(cx);
        let marked = controls
            .iter()
            .filter(|control| has_ring_of_its_own(cx, control))
            .collect::<Vec<_>>();
        assert_eq!(marked, [selected], "Enter would use {selected}");
    }
}
