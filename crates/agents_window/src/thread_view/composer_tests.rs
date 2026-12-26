#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 3472 lines")
)]
use super::{
    format::{format_rate, subagent_stats, total_counts},
    kiro_tools::{KiroToolKind, KiroToolView, kiro_fallback_label, kiro_tool_view},
    model_picker::ModelPickerDelegate,
    session_controls::history_entry_label,
    suggestions::{MENTION_SEARCH_DELAY, Suggestion, SuggestionKind},
    *,
};
use crate::{
    SendMessage,
    acp::{
        AgentCommand,
        tests::{FakeLauncher, method},
    },
    harness::Harness,
    thread::{
        ComputedDiff, FileDiff, OptionCategory, PlanItem, StartOptions, ToolEntry, TurnStats,
        kiro::KiroTab,
    },
    usage::{UsageEnvironment, UsageSources, tests::FakeCommands},
};
use agent_client_protocol_schema::v1::{PlanEntryStatus, ToolCallStatus, ToolKind};
use gpui::{ClipboardItem, TestAppContext, VisualTestContext};
use picker::{Picker, PickerDelegate as _};
use serde_json::{Value, json};
use settings::KeymapFileLoadResult;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod controls_tests;
mod deep_ui;
mod steps_tests;
mod strip_tests;
mod subagent_tests;
mod view_tests;

fn init(cx: &mut TestAppContext) -> Arc<AppState> {
    cx.update(|cx| {
        let app_state = AppState::test(cx);
        editor::init(cx);
        AppState::set_global(app_state.clone(), cx);
        let bindings = match settings::KeymapFile::load(
            include_str!("../../../../assets/keymaps/default-macos.json"),
            cx,
        ) {
            KeymapFileLoadResult::Success { key_bindings }
            | KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => key_bindings,
            KeymapFileLoadResult::JsonParseFailure { error } => {
                panic!("the default keymap does not parse: {error}")
            }
        };
        cx.bind_keys(bindings);
        app_state
    })
}

/// An agent offering `commands` and `config_options` that answers every
/// prompt at once.
fn agent(commands: Value, config_options: Value) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"embeddedContext": true}}}),
            ),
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
            Some("session/set_config_option") => {
                let mut options = config_options.clone();
                if let Some(model) = options.get_mut(0) {
                    model["currentValue"] = message["params"]["value"].clone();
                }
                agent.respond(id, json!({"configOptions": options}));
            }
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }))
}

fn omp_models() -> Value {
    json!([{
        "id": "model",
        "name": "Model",
        "category": "model",
        "type": "select",
        "currentValue": "openai-codex/gpt-6.3-astra",
        "options": [
            {"value": "openai-codex/gpt-6.3-astra", "name": "GPT-6.3 Astra"},
            {"value": "anthropic/claude-opus-4-5", "name": "Claude Opus 4.5"},
            {"value": "anthropic/claude-haiku-4-5", "name": "Claude Haiku 4.5"},
        ],
    }])
}

/// What the agents window puts around a chat: the context of its keys.
struct ChatWindow(Entity<ThreadView>);

impl Render for ChatWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("AgentsWindow")
            .size_full()
            .child(self.0.clone())
    }
}

fn open<'a>(
    harness: Harness,
    launcher: &Arc<FakeLauncher>,
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    let launcher = launcher.clone();
    let app_state = app_state.clone();
    let (chat, cx) = cx.add_window_view(move |window, cx| {
        let thread = cx.new(|cx| {
            AgentThread::start(
                StartOptions {
                    harness,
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
                launcher,
                None,
                cx,
            )
        });
        let usage = cx.new(|cx| {
            UsageMonitor::new(
                UsageSources::new(
                    app_state.client.http_client(),
                    app_state.fs.clone(),
                    FakeCommands::new([]),
                    UsageEnvironment {
                        home: PathBuf::from("/home/nobody"),
                        claude_config_dir: None,
                        codex_home: None,
                        data_home: None,
                        use_keychain: false,
                    },
                ),
                cx,
            )
        });
        ChatWindow(cx.new(|cx| ThreadView::new(thread, None, false, usage, window, cx)))
    });
    let view = chat.read_with(cx, |chat, _| chat.0.clone());
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    (view, cx)
}

fn composer_text(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.composer.read(cx).text(cx))
}

fn suggested(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |view, cx| {
        view.composer_area
            .read(cx)
            .completion
            .suggestions
            .as_ref()
            .map(|suggestions| {
                suggestions
                    .items
                    .iter()
                    .map(|item| match item {
                        Suggestion::Command(command) => command.invocation(),
                        Suggestion::File { path, .. } => format!("@{path}"),
                        Suggestion::Model { value, .. } => format!("^{value}"),
                    })
                    .collect()
            })
            .unwrap_or_default()
    })
}

fn selected(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Option<usize> {
    view.read_with(cx, |view, cx| {
        view.composer_area
            .read(cx)
            .completion
            .suggestions
            .as_ref()
            .map(|suggestions| suggestions.selected)
    })
}

fn prompts(launcher: &Arc<FakeLauncher>) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/prompt"))
        .map(|message| message["params"]["prompt"].clone())
        .collect()
}

fn clear(view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        view.composer
            .update(cx, |editor, cx| editor.set_text("", window, cx))
    });
    cx.run_until_parked();
}

#[gpui::test]
async fn commands_complete_with_their_hints_from_the_keyboard(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(
        json!([
            {"name": "compact", "description": "Summarize the conversation"},
            {"name": "review", "description": "Review changes", "input": {"hint": "focus"}},
            {"name": "model", "description": "Switch models"},
        ]),
        json!([]),
    );
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);

    cx.simulate_input("/");
    assert_eq!(
        suggested(&view, cx),
        [
            "/compact",
            "/review",
            "/model",
            "/clear",
            "/diff",
            "/memory",
            "/agents",
            "/permissions",
            "/hooks",
        ],
        "Flint's commands come after the agent's own"
    );
    assert_eq!(selected(&view, cx), Some(0));
    cx.simulate_keystrokes("up");
    assert_eq!(selected(&view, cx), Some(8), "the list wraps around");
    cx.simulate_keystrokes("down");
    assert_eq!(selected(&view, cx), Some(0));
    cx.simulate_keystrokes("down enter");
    assert_eq!(composer_text(&view, cx), "/review ");
    assert!(suggested(&view, cx).is_empty());
    assert!(
        prompts(&launcher).is_empty(),
        "choosing a command sends nothing"
    );
    view.read_with(cx, |view, cx| {
        assert!(view.composer_area.read(cx).matching_commands(cx).is_empty());
    });

    clear(&view, cx);
    cx.simulate_input("/mo");
    assert_eq!(suggested(&view, cx), ["/model", "/memory"]);
    cx.simulate_keystrokes("tab");
    assert_eq!(composer_text(&view, cx), "/model ");

    clear(&view, cx);
    cx.simulate_input("/vi");
    assert_eq!(
        suggested(&view, cx),
        ["/review"],
        "names containing what is typed come too"
    );
    cx.simulate_keystrokes("escape");
    assert!(suggested(&view, cx).is_empty());
    assert_eq!(composer_text(&view, cx), "/vi");
    let methods = launcher.agent().received_methods();
    assert!(
        !methods.iter().any(|method| method == "session/cancel"),
        "escape closes the list before it stops anything: {methods:?}"
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "/vi"}])],
        "with the list closed, enter sends"
    );
}

#[gpui::test]
async fn codex_skills_complete_with_a_dollar(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(
        json!([
            {"name": "review", "description": "Review changes", "input": {"hint": "focus"}},
            {"name": "$frontend-design", "description": "Design skill", "input": null},
        ]),
        json!([]),
    );
    let (view, cx) = open(Harness::Codex, &launcher, &app_state, cx);
    cx.simulate_input("/");
    assert_eq!(suggested(&view, cx), ["/review", "/clear", "/new", "/diff"]);
    clear(&view, cx);
    cx.simulate_input("$fr");
    assert_eq!(suggested(&view, cx), ["$frontend-design"]);
    cx.simulate_keystrokes("enter");
    assert_eq!(composer_text(&view, cx), "$frontend-design ");
}

#[gpui::test]
async fn files_are_found_after_an_at_sign_off_the_main_thread(cx: &mut TestAppContext) {
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            "/code/app",
            json!({
                "README.md": "# App",
                "src": {"main.rs": "fn main() {}", "lib.rs": "pub fn lib() {}"},
                "node_modules": {"main.js": ""},
            }),
        )
        .await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);

    cx.simulate_input("explain @ma");
    view.read_with(cx, |view, cx| {
        let composer_area = view.composer_area.read(cx);
        let suggestions = composer_area
            .completion
            .suggestions
            .as_ref()
            .expect("a file list");
        assert_eq!(suggestions.kind, SuggestionKind::Files);
        assert!(
            suggestions.searching && suggestions.items.is_empty(),
            "typing does not wait for the search"
        );
    });
    cx.run_until_parked();
    assert!(
        suggested(&view, cx).is_empty(),
        "the search waits until typing pauses"
    );
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.composer_area
                .read(cx)
                .completion
                .mention_index
                .as_ref()
                .map(|index| index.len()),
            Some(4)
        );
    });
    cx.executor().advance_clock(MENTION_SEARCH_DELAY);
    cx.run_until_parked();
    assert_eq!(
        suggested(&view, cx).first().map(String::as_str),
        Some("@src/main.rs")
    );
    assert!(
        !suggested(&view, cx)
            .iter()
            .any(|path| path.contains("node_modules")),
        "dependencies are not offered"
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(composer_text(&view, cx), "explain @src/main.rs ");
    assert!(prompts(&launcher).is_empty());

    // Only the last of quickly typed queries is searched.
    cx.simulate_input("and @l");
    cx.simulate_input("i");
    cx.executor().advance_clock(MENTION_SEARCH_DELAY);
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let composer_area = view.composer_area.read(cx);
        let suggestions = composer_area
            .completion
            .suggestions
            .as_ref()
            .expect("a file list");
        assert_eq!(suggestions.query, "li");
        assert!(!suggestions.searching);
    });
    assert_eq!(
        suggested(&view, cx).first().map(String::as_str),
        Some("@src/lib.rs")
    );
    cx.simulate_keystrokes("tab");
    assert_eq!(
        composer_text(&view, cx),
        "explain @src/main.rs and @src/lib.rs "
    );

    cx.simulate_keystrokes("enter");
    let sent = prompts(&launcher);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0][1]["resource"]["uri"], "file:///code/app/src/main.rs",
        "the mentioned files go along with the message"
    );
    assert_eq!(sent[0][2]["resource"]["uri"], "file:///code/app/src/lib.rs");
}

#[gpui::test]
async fn omp_offers_its_models_after_a_caret(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), omp_models());
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_input("review with ^anth");
    assert_eq!(
        suggested(&view, cx),
        ["^anthropic/claude-opus-4-5", "^anthropic/claude-haiku-4-5"]
    );
    cx.simulate_keystrokes("down enter");
    assert_eq!(
        composer_text(&view, cx),
        "review with ^anthropic/claude-haiku-4-5 "
    );
    clear(&view, cx);
    cx.simulate_input("^nothing-like-it");
    assert!(suggested(&view, cx).is_empty());

    let launcher = agent(json!([]), omp_models());
    let (claude, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("^anth");
    assert!(
        suggested(&claude, cx).is_empty(),
        "only omp reads model tags"
    );
}

#[gpui::test]
async fn keywords_glow_only_for_harnesses_that_act_on_them(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (omp, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_input("ultrathink about `ultrathink`");
    omp.read_with(cx, |view, cx| {
        assert_eq!(
            view.composer_area.read(cx).highlighted_stops.len(),
            10,
            "one colour per letter"
        );
    });
    clear(&omp, cx);
    omp.read_with(cx, |view, cx| {
        assert!(view.composer_area.read(cx).highlighted_stops.is_empty())
    });
    cx.simulate_input("ultrathink, then send it");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "ultrathink, then send it"}])],
        "the word goes to omp as typed"
    );

    let launcher = agent(json!([]), json!([]));
    let (kiro, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_input("ultrathink");
    kiro.read_with(cx, |view, cx| {
        assert!(view.composer_area.read(cx).highlighted_stops.is_empty())
    });
}

#[gpui::test]
async fn the_model_picker_opens_on_the_current_model(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let mut models = omp_models();
    models[0]["currentValue"] = json!("anthropic/claude-haiku-4-5");
    let launcher = agent(json!([]), models);
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    let picker = view.update_in(cx, |view, window, cx| {
        let option = view
            .thread
            .read(cx)
            .option(OptionCategory::Model)
            .cloned()
            .expect("omp's models");
        let delegate = ModelPickerDelegate::new(view.thread.downgrade(), &option);
        cx.new(|cx| Picker::list(delegate, window, cx).popover())
    });
    cx.run_until_parked();

    picker.update_in(cx, |picker, window, cx| {
        picker.delegate.confirm(false, window, cx)
    });
    cx.run_until_parked();

    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.thread
                .read(cx)
                .option(OptionCategory::Model)
                .map(|model| model.current.clone()),
            Some("anthropic/claude-haiku-4-5".into()),
            "confirming an untouched picker keeps the model"
        );
    });
}

#[gpui::test]
async fn the_model_picker_groups_by_provider_and_switches(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), omp_models());
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    let picker = view.update_in(cx, |view, window, cx| {
        let option = view
            .thread
            .read(cx)
            .option(OptionCategory::Model)
            .cloned()
            .expect("omp's models");
        let delegate = ModelPickerDelegate::new(view.thread.downgrade(), &option);
        cx.new(|cx| Picker::list(delegate, window, cx).popover())
    });
    let entries = |cx: &mut VisualTestContext| {
        picker.read_with(cx, |picker, _| {
            picker
                .delegate
                .entries
                .iter()
                .map(|entry| match entry {
                    model_picker::ModelEntry::Header(group) => format!("# {group}"),
                    model_picker::ModelEntry::Choice { index, .. } => index.to_string(),
                })
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        entries(cx),
        ["# OpenAI (ChatGPT)", "0", "# Anthropic", "1", "2"]
    );
    picker.read_with(cx, |picker, _| {
        assert_eq!(picker.delegate.selected_index(), 1, "the current model");
    });

    picker.update_in(cx, |picker, window, cx| {
        picker.update_matches("haiku".into(), window, cx)
    });
    cx.run_until_parked();
    assert_eq!(entries(cx), ["2"]);
    picker.update_in(cx, |picker, window, cx| {
        picker.delegate.confirm(false, window, cx)
    });
    cx.run_until_parked();
    let chosen = launcher
        .agent()
        .received
        .lock()
        .iter()
        .find(|message| method(message) == Some("session/set_config_option"))
        .map(|message| message["params"].clone());
    assert_eq!(
        chosen,
        Some(json!({"sessionId": "session-1", "configId": "model",
            "value": "anthropic/claude-haiku-4-5"}))
    );
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.thread
                .read(cx)
                .option(OptionCategory::Model)
                .map(|model| model.current.clone()),
            Some("anthropic/claude-haiku-4-5".into())
        );
    });

    picker.update_in(cx, |picker, window, cx| {
        picker.update_matches("zzzz".into(), window, cx)
    });
    cx.run_until_parked();
    assert!(entries(cx).is_empty());
    picker.update_in(cx, |picker, window, cx| {
        picker.delegate.confirm(false, window, cx)
    });
    cx.run_until_parked();
}

fn painted_rows(cx: &mut VisualTestContext) -> Vec<usize> {
    let mut rows = cx
        .debug_bounds_with_prefix("timeline-row-")
        .into_iter()
        .filter_map(|(selector, _)| selector.strip_prefix("timeline-row-")?.parse().ok())
        .collect::<Vec<usize>>();
    rows.sort_unstable();
    rows.dedup();
    rows
}

#[gpui::test]
async fn a_long_session_draws_only_the_rows_on_screen(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit a.ts",
            "kind": "edit", "status": "completed",
            "content": [{"type": "diff", "path": "/code/app/a.ts",
                "oldText": "a\nb\n", "newText": "a\nc\n"}]}),
    );
    for index in 0..200 {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "agent_message_chunk", "messageId": format!("m-{index}"),
                "content": {"type": "text", "text": format!("Message {index}")}}),
        );
    }
    cx.run_until_parked();

    let rows = painted_rows(cx);
    assert!(
        (5..80).contains(&rows.len()),
        "only the rows on screen are drawn, not 202: {rows:?}"
    );
    assert_eq!(
        rows.last(),
        Some(&201),
        "the timeline follows the end, where the changes summary is"
    );
    assert!(!rows.contains(&0));

    // Reading back stops following: new output does not pull the view away.
    view.update(cx, |view, cx| {
        let timeline = view.timeline.clone();
        timeline.update(cx, |timeline, cx| {
            timeline.list.scroll_to(gpui::ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            });
            timeline.toggle_entry(0, cx);
        });
    });
    cx.run_until_parked();
    let diff_lines = view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        thread
            .tool("edit")
            .and_then(|tool| tool.diffs.first())
            .map(|diff| diff.lines.clone())
            .expect("the edit's diff")
    });
    for index in 200..220 {
        agent.update(
            "session-1",
            json!({"sessionUpdate": "agent_message_chunk", "messageId": format!("m-{index}"),
                "content": {"type": "text", "text": format!("Message {index}")}}),
        );
        cx.run_until_parked();
    }
    let rows = painted_rows(cx);
    assert_eq!(rows.first(), Some(&0), "{rows:?}");
    assert!(rows.len() < 80, "{rows:?}");
    view.read_with(cx, |view, cx| {
        assert_eq!(view.timeline.read(cx).list.item_count(), 222);
        let thread = view.thread.read(cx);
        let diff = thread
            .tool("edit")
            .and_then(|tool| tool.diffs.first())
            .expect("the edit's diff");
        assert!(
            Arc::ptr_eq(&diff.lines, &diff_lines),
            "drawing the open diff again and again never diffs the file"
        );
        assert_eq!(total_counts(thread.changed_diffs()), (1, 1));
    });

    // Sending a message goes back to the end and follows it again.
    cx.simulate_input("next");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let rows = painted_rows(cx);
    let last_row = view.read_with(cx, |view, cx| view.timeline.read(cx).list.item_count() - 1);
    assert_eq!(rows.last(), Some(&last_row), "{rows:?}");
    assert!(!rows.contains(&0));
}

#[gpui::test]
async fn shift_tab_steps_through_the_modes_and_clear_starts_over(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(
        json!([]),
        json!([{
            "id": "mode",
            "name": "Mode",
            "category": "mode",
            "type": "select",
            "currentValue": "plan",
            "options": [
                {"value": "default", "name": "Manual"},
                {"value": "acceptEdits", "name": "Accept edits"},
                {"value": "plan", "name": "Plan"},
            ],
        }]),
    );
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let requests = |name: &str| {
        launcher
            .agent()
            .received
            .lock()
            .iter()
            .filter(|message| method(message) == Some(name))
            .map(|message| message["params"].clone())
            .collect::<Vec<_>>()
    };

    cx.simulate_keystrokes("shift-tab");
    cx.run_until_parked();
    assert_eq!(
        requests("session/set_config_option"),
        [json!({"sessionId": "session-1", "configId": "mode", "value": "default"})],
        "the list wraps around, as Claude Code's does"
    );
    assert_eq!(composer_text(&view, cx), "", "the key types nothing");

    cx.simulate_input("/clear");
    cx.simulate_keystrokes("enter enter");
    cx.run_until_parked();
    assert!(prompts(&launcher).is_empty(), "Flint runs /clear itself");
    assert_eq!(requests("session/new").len(), 2);
    assert_eq!(composer_text(&view, cx), "");
}

#[gpui::test]
async fn pasted_images_go_with_the_message(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"image": true}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let image = |bytes: &[u8]| {
        ClipboardItem::new_image(&gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            bytes.to_vec(),
        ))
    };

    cx.write_to_clipboard(image(b"first"));
    cx.simulate_input("Why is this red? ");
    cx.simulate_keystrokes("cmd-v");
    cx.write_to_clipboard(image(b"second"));
    cx.simulate_keystrokes("cmd-v");
    assert_eq!(
        composer_text(&view, cx),
        "Why is this red? [Image #1] [Image #2] "
    );
    // The second marker is deleted as a whole, and its image with it.
    cx.simulate_keystrokes("backspace");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let prompts = prompts(&launcher);
    assert_eq!(prompts.len(), 1);
    assert_eq!(
        prompts[0],
        json!([
            {"type": "text", "text": "Why is this red? [Image #1]"},
            {"type": "image", "data": "Zmlyc3Q=", "mimeType": "image/png"},
        ])
    );
}

#[gpui::test]
async fn resume_lists_past_conversations_to_pick_from(cx: &mut TestAppContext) {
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
                    {"sessionId": "old-1", "cwd": "/code/app", "title": "Fix the build"},
                    {"sessionId": "old-2", "cwd": "/code/app", "title": "Write the docs"},
                ]}),
            ),
            Some("session/load") => {
                agent.update(
                    "old-2",
                    json!({"sessionUpdate": "user_message_chunk",
                        "content": {"type": "text", "text": "Write the docs"}}),
                );
                agent.respond(id, json!({}));
            }
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);

    cx.simulate_input("/resume");
    cx.simulate_keystrokes("enter enter");
    cx.run_until_parked();
    assert!(
        view.read_with(cx, |view, cx| view
            .composer_area
            .read(cx)
            .history_menu
            .is_deployed()),
        "/resume opens the list"
    );
    assert!(prompts(&launcher).is_empty());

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
    let loads = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/load"))
        .map(|message| message["params"]["sessionId"].clone())
        .collect::<Vec<_>>();
    assert_eq!(loads, [json!("old-2")]);
    view.read_with(cx, |view, cx| {
        assert!(!view.composer_area.read(cx).history_menu.is_deployed());
        let thread = view.thread.read(cx);
        assert_eq!(thread.session_id(), Some("old-2"));
        assert_eq!(thread.title.as_ref(), "Write the docs");
    });
}

#[gpui::test]
async fn stop_button_cancels_the_turn_even_with_open_suggestions(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new({
        let pending_turn = Arc::new(parking_lot::Mutex::new(None::<Value>));
        move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => {
                    agent.respond(id, json!({"sessionId": "session-1"}));
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "available_commands_update", "availableCommands": [
                            {"name": "compact", "description": "Summarize the conversation"},
                        ]}),
                    );
                }
                Some("session/prompt") => *pending_turn.lock() = Some(id.clone()),
                Some("session/cancel") => {
                    if let Some(turn) = pending_turn.lock().take() {
                        agent.respond(&turn, json!({"stopReason": "cancelled"}));
                    }
                }
                _ => {}
            }
        }
    }));
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.send("working".into(), cx));
    });
    cx.run_until_parked();
    cx.simulate_input("/");
    cx.run_until_parked();
    assert!(!suggested(&view, cx).is_empty());
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let stop = cx.debug_bounds("ICON-Stop").expect("the stop button shows");
    cx.simulate_click(stop.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(suggested(&view, cx).is_empty());
    assert_eq!(
        launcher
            .agent()
            .received_methods()
            .iter()
            .filter(|method| *method == "session/cancel")
            .count(),
        1,
        "the stop button cancels the running turn"
    );
    view.read_with(cx, |view, cx| {
        assert_eq!(view.thread.read(cx).status, ThreadStatus::Idle);
    });
}

#[gpui::test]
async fn stop_button_stops_a_starting_session(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        if method(message) == Some("initialize") {
            agent.respond(&message["id"], json!({"protocolVersion": 1}));
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.send("hello".into(), cx));
    });
    view.read_with(cx, |view, cx| {
        assert_eq!(view.thread.read(cx).status, ThreadStatus::Starting);
    });
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let stop = cx.debug_bounds("ICON-Stop").expect("the stop button shows");
    cx.simulate_click(stop.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert!(matches!(
            view.thread.read(cx).status,
            ThreadStatus::Closed(_)
        ));
    });
    assert!(
        prompts(&launcher).is_empty(),
        "the queued prompt is not sent"
    );
}

#[gpui::test]
async fn send_button_accepts_the_open_suggestion(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(
        json!([{"name": "review", "description": "Review the changes"}]),
        json!([]),
    );
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("/rev");
    cx.run_until_parked();
    assert!(!suggested(&view, cx).is_empty());
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let send = cx
        .debug_bounds("ICON-ArrowUp")
        .expect("the send button shows");
    cx.simulate_click(send.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(suggested(&view, cx).is_empty());
    assert_eq!(composer_text(&view, cx), "/review ");
    assert!(prompts(&launcher).is_empty());
}

#[gpui::test]
async fn keyboard_send_is_ignored_when_the_session_cannot_send(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let failed = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.fail(id, "no session"),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &failed, &app_state, cx);
    cx.simulate_input("hello");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(prompts(&failed).is_empty());
    assert_eq!(composer_text(&view, cx), "hello");
    view.read_with(cx, |view, cx| {
        assert!(matches!(
            view.thread.read(cx).status,
            ThreadStatus::Failed(_)
        ));
    });

    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    launcher.agent().exit();
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert!(matches!(
            view.thread.read(cx).status,
            ThreadStatus::Closed(_)
        ));
    });
    cx.simulate_input("again");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(prompts(&launcher).is_empty());
    assert_eq!(composer_text(&view, cx), "again");
}

#[gpui::test]
async fn browsing_files_keeps_the_open_file_tab(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    let path = PathBuf::from("/code/app/a.rs");
    view.update_in(cx, |view, window, cx| {
        let inspector = view.inspector(window, cx).expect("an inspector");
        inspector.update(cx, |inspector, cx| {
            inspector.open_file(path.clone(), window, cx)
        });
    });
    cx.run_until_parked();
    let active_file = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.inspector.clone().and_then(|inspector| {
                inspector
                    .read(cx)
                    .active_file()
                    .map(|path| path.to_path_buf())
            })
        })
    };
    assert_eq!(active_file(&view, cx), Some(path.clone()));
    view.update_in(cx, |view, window, cx| view.browse_files(window, cx));
    cx.run_until_parked();
    assert_eq!(active_file(&view, cx), Some(path));
    assert!(view.read_with(cx, |view, _| view.review_open));
    view.update_in(cx, |view, window, cx| view.show_panel(window, cx));
    cx.run_until_parked();
    assert!(active_file(&view, cx).is_none());
}

#[gpui::test]
async fn kiro_compact_updates_the_panel_immediately(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    let composer_area = view.read_with(cx, |view, _| view.composer_area.clone());
    composer_area.update(cx, |composer_area, cx| {
        composer_area.open_kiro_tab(KiroTab::Context, cx)
    });
    cx.run_until_parked();
    let notified = std::rc::Rc::new(std::cell::Cell::new(false));
    let subscription = composer_area.update(cx, |_, cx| {
        let notified = notified.clone();
        cx.observe_self(move |_, _| notified.set(true))
    });
    cx.run_until_parked();
    notified.set(false);
    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.compact_kiro(None, cx));
    });
    cx.run_until_parked();
    assert!(
        notified.get(),
        "the view is notified as soon as compaction starts"
    );
    view.read_with(cx, |view, cx| {
        assert!(
            view.thread
                .read(cx)
                .kiro()
                .is_some_and(|kiro| kiro.compacting)
        );
    });
    composer_area.update(cx, |composer_area, cx| {
        assert!(
            composer_area.render_kiro_status(cx).is_some(),
            "the compacting status shows"
        );
    });
    drop(subscription);
}

#[gpui::test]
async fn omp_terminal_handoff_disables_sending(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(
                id,
                json!({"sessionId": "session-1", "configOptions": omp_models()}),
            ),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    let command_line = view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.continue_in_terminal(cx))
    });
    assert!(command_line.is_some());
    cx.run_until_parked();
    assert!(!view.read_with(cx, |view, cx| view.composer_area.read(cx).can_send(cx)));
    view.update_in(cx, |view, window, cx| {
        view.composer
            .update(cx, |editor, cx| editor.set_text("hello", window, cx));
    });
    view.update_in(cx, |view, window, cx| {
        view.composer_area.update(cx, |composer_area, cx| {
            composer_area.send_message(&SendMessage, window, cx)
        });
    });
    cx.run_until_parked();
    assert!(prompts(&launcher).is_empty());
    assert_eq!(composer_text(&view, cx), "hello");
}

#[gpui::test]
async fn omp_offers_history_and_resumes_past_sessions(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "loadSession": true, "sessionCapabilities": {"list": {}, "close": {}}}}),
            ),
            Some("session/new") => agent.respond(
                id,
                json!({"sessionId": "session-1", "configOptions": omp_models()}),
            ),
            Some("session/list") => agent.respond(
                id,
                json!({"sessions": [
                    {"sessionId": "old-1", "cwd": "/code/app", "title": "Fix the build"},
                    {"sessionId": "old-2", "cwd": "/code/app", "title": "Write the docs"},
                ]}),
            ),
            Some("session/load") => agent.respond(id, json!({})),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        assert_eq!(
            history_entry_label(thread).as_deref(),
            Some("Past conversations"),
            "omp offers its past conversations in the plus menu"
        );
        for command in ["resume", "diff"] {
            assert!(
                thread.commands.iter().any(|each| each.name == command),
                "/{command} is offered for omp"
            );
        }
    });

    cx.simulate_input("/resume");
    cx.simulate_keystrokes("enter enter");
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, cx| {
        view.composer_area.read(cx).history_menu.is_deployed()
    }));
    assert!(prompts(&launcher).is_empty());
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
    let loads = launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| method(message) == Some("session/load"))
        .map(|message| message["params"]["sessionId"].clone())
        .collect::<Vec<_>>();
    assert_eq!(loads, [json!("old-2")]);
    view.read_with(cx, |view, cx| {
        assert!(!view.composer_area.read(cx).history_menu.is_deployed());
        let thread = view.thread.read(cx);
        assert_eq!(thread.session_id(), Some("old-2"));
        assert_eq!(thread.title.as_ref(), "Write the docs");
    });
}

#[gpui::test]
async fn long_model_names_keep_the_send_button_in_the_composer(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let long_name = "x".repeat(400);
    let models = json!([{
        "id": "model",
        "name": "Model",
        "category": "model",
        "type": "select",
        "currentValue": "openai/long-model",
        "options": [
            {"value": "openai/long-model", "name": long_name},
            {"value": "openai/other", "name": "Other"},
        ],
    }]);
    let launcher = agent(json!([]), models);
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let picker = cx
        .debug_bounds("thread-model-picker")
        .expect("the model picker shows");
    let send = cx
        .debug_bounds("ICON-ArrowUp")
        .expect("the send button shows");
    let viewport = cx.update(|window, _| window.viewport_size());
    assert!(send.right() <= viewport.width);
    assert!(picker.right() <= send.left());
}

#[gpui::test]
async fn omps_only_offered_model_can_be_chosen(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let models = json!([{
        "id": "model",
        "name": "Model",
        "category": "model",
        "type": "select",
        "currentValue": "openrouter/other",
        "options": [
            {"value": "openrouter/other", "name": "Other"},
            {"value": "openai/gpt", "name": "GPT"},
        ],
    }]);
    let (_view, cx) = open(Harness::Omp, &agent(json!([]), models), &app_state, cx);
    draw(cx);
    assert_bounds(cx, "thread-model-picker");
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

fn bounds_for(cx: &mut VisualTestContext, selector: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds_with_prefix(selector)
        .into_iter()
        .find(|(name, _)| name.as_str() == selector)
        .map(|(_, bounds)| bounds)
}

fn has_bounds(cx: &mut VisualTestContext, selector: &str) -> bool {
    bounds_for(cx, selector).is_some()
}

fn assert_bounds(cx: &mut VisualTestContext, selector: &str) -> gpui::Bounds<gpui::Pixels> {
    assert!(
        has_bounds(cx, selector),
        "expected rendered bounds for selector {selector}"
    );
    bounds_for(cx, selector).unwrap_or_default()
}

fn click_at(cx: &mut VisualTestContext, selector: &str) {
    draw(cx);
    let bounds = assert_bounds(cx, selector);
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

pub(crate) fn open_composer_menu(cx: &mut VisualTestContext) {
    view_tests::open_popover(cx, "composer-menu");
}

pub(crate) fn press_composer_menu(cx: &mut VisualTestContext, label: &str) {
    open_composer_menu(cx);
    let entry = format!("MENU_ITEM-{label}");
    draw(cx);
    if !has_bounds(cx, &entry) {
        open_more_commands(cx);
    }
    click_at(cx, &entry);
}

pub(super) fn open_more_commands(cx: &mut VisualTestContext) {
    draw(cx);
    let trigger = if has_bounds(cx, "MENU_ITEM-More omp commands") {
        "MENU_ITEM-More omp commands"
    } else {
        "MENU_ITEM-More Kiro commands"
    };
    click_at(cx, trigger);
    // The submenu is placed by the frame after the one that opens it.
    draw(cx);
    draw(cx);
}

fn scroll_wheel(
    cx: &mut VisualTestContext,
    position: gpui::Point<gpui::Pixels>,
    delta_x: f32,
    delta_y: f32,
) {
    cx.simulate_event(gpui::ScrollWheelEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(delta_x), px(delta_y))),
        modifiers: gpui::Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
    });
    cx.run_until_parked();
}

fn tool_entry(
    id: &str,
    title: &str,
    kind: ToolKind,
    status: ToolCallStatus,
    tool_name: Option<&str>,
    raw_input: Option<Value>,
    raw_output: Option<Value>,
) -> ToolEntry {
    ToolEntry {
        id: id.to_string().into(),
        title: title.to_string().into(),
        kind,
        status,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_output,
        raw_input,
        tool_name: tool_name.map(|name| name.to_string().into()),
        failure: None,
        background: false,
        line: None,
        images: Vec::new(),
        readings: Default::default(),
    }
}

fn push_entries(view: &Entity<ThreadView>, cx: &mut VisualTestContext, entries: Vec<ThreadEntry>) {
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.entries.extend(entries);
            cx.notify();
        });
    });
    cx.run_until_parked();
}

fn set_plan(view: &Entity<ThreadView>, cx: &mut VisualTestContext, plan: Vec<PlanItem>) {
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.plan = plan;
            cx.notify();
        });
    });
    cx.run_until_parked();
}

fn scroll_top(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> (usize, gpui::Pixels) {
    view.read_with(cx, |view, cx| {
        let offset = view.timeline.read(cx).list.logical_scroll_top();
        (offset.item_ix, offset.offset_in_item)
    })
}

#[gpui::test]
async fn wide_layout_fills_the_window_for_timeline_plan_and_composer(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    set_plan(
        &view,
        cx,
        vec![
            PlanItem {
                content: "Read the code".into(),
                status: PlanEntryStatus::Completed,
            },
            PlanItem {
                content: "Write tests".into(),
                status: PlanEntryStatus::InProgress,
            },
            PlanItem {
                content: "Ship".into(),
                status: PlanEntryStatus::Pending,
            },
        ],
    );
    draw(cx);

    let timeline = assert_bounds(cx, "thread-timeline");
    assert!(timeline.size.width.as_f32() > 950.);
    let row_content = assert_bounds(cx, "timeline-row-content-0");
    assert_eq!(row_content.size.width, crate::design::COLUMN_WIDTH);
    let left_gap = row_content.left() - timeline.left();
    let right_gap = timeline.right() - row_content.right();
    assert!(
        left_gap >= right_gap - px(1.) && left_gap <= right_gap + px(1.),
        "the column is centred: {row_content:?} in {timeline:?}"
    );
    let column = assert_bounds(cx, "thread-composer-column");
    assert_eq!(column.size.width, crate::design::COLUMN_WIDTH);
    assert!(column.right() <= timeline.right());
    let plan = assert_bounds(cx, "thread-plan");
    assert_eq!(plan.size.width, crate::design::COLUMN_WIDTH - px(2.));
    let composer = assert_bounds(cx, "thread-composer");
    assert_eq!(composer.size.width, crate::design::COLUMN_WIDTH);
    assert!(composer.right() <= timeline.right());
    assert_bounds(cx, "thread-plan-header");
    assert_bounds(cx, "thread-plan-item-0");
    assert_bounds(cx, "thread-plan-item-1");
    assert_bounds(cx, "thread-plan-item-2");
}

#[gpui::test]
async fn narrow_layout_keeps_content_and_diffs_inside_the_viewport(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(820.), px(700.)));
    cx.run_until_parked();
    set_plan(
        &view,
        cx,
        vec![PlanItem {
            content: "A very long plan item that must wrap inside a narrow window without pushing past the edge".into(),
            status: PlanEntryStatus::InProgress,
        }],
    );
    let long_line = "x".repeat(400);
    let mut edit = tool_entry(
        "edit-narrow",
        "Edit a very long file name that would overflow if the card did not constrain it",
        ToolKind::Edit,
        ToolCallStatus::Completed,
        None,
        None,
        None,
    );
    edit.diffs.push(ComputedDiff::new(FileDiff {
        path: PathBuf::from("/code/app/src/main.rs"),
        old_text: Some("old\n".into()),
        new_text: format!("{long_line}\n"),
    }));
    edit.output = Some(SharedString::from(format!("{long_line}\n{long_line}")).into());
    push_entries(&view, cx, vec![ThreadEntry::Tool(edit)]);
    draw(cx);
    click_at(cx, "thread-tool-0");
    draw(cx);

    let viewport = cx.update(|window, _| window.viewport_size());
    let timeline = assert_bounds(cx, "thread-timeline");
    assert!(timeline.right() <= viewport.width);
    let plan = assert_bounds(cx, "thread-plan");
    assert!(plan.right() <= viewport.width);
    let composer = assert_bounds(cx, "thread-composer");
    assert!(composer.right() <= viewport.width);
    let card = assert_bounds(cx, "diff-card");
    assert!(card.right() <= viewport.width);
    assert!(card.size.width.as_f32() > 400.);
    let output = assert_bounds(cx, "thread-output");
    assert!(output.right() <= viewport.width);
}

#[gpui::test]
async fn thoughts_open_on_click_stream_and_collapse_independently(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "First part "}}),
    );
    cx.run_until_parked();
    draw(cx);

    assert!(view.read_with(cx, |view, cx| {
        !view.timeline.read(cx).is_entry_expanded(0, cx)
    }));
    assert_bounds(cx, "thread-thought-0");
    assert!(!has_bounds(cx, "thread-thought-body-0"));
    click_at(cx, "thread-thought-0");
    draw(cx);
    assert!(view.read_with(cx, |view, cx| {
        view.timeline.read(cx).is_entry_expanded(0, cx)
    }));
    let initial_height = assert_bounds(cx, "thread-thought-body-0").size.height;

    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "second part with another line\nand a third line"}}),
    );
    cx.run_until_parked();
    draw(cx);
    let streamed_height = assert_bounds(cx, "thread-thought-body-0").size.height;
    assert!(streamed_height > initial_height);
    view.read_with(cx, |view, cx| match view.thread.read(cx).entries.first() {
        Some(ThreadEntry::Thought { text, duration, .. }) => {
            assert_eq!(
                text,
                "First part second part with another line\nand a third line"
            );
            assert!(duration.is_none());
        }
        _ => assert!(false, "the first entry should be a thought"),
    });

    click_at(cx, "thread-thought-0");
    draw(cx);
    assert!(view.read_with(cx, |view, cx| {
        !view.timeline.read(cx).is_entry_expanded(0, cx)
    }));
    assert!(!has_bounds(cx, "thread-thought-body-0"));
    assert!(has_bounds(cx, "thread-thought-0"));

    click_at(cx, "thread-thought-0");
    draw(cx);
    assert!(has_bounds(cx, "thread-thought-body-0"));

    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Done."}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_thought_chunk",
            "content": {"type": "text", "text": "Second thought"}}),
    );
    cx.run_until_parked();
    draw(cx);
    view.read_with(cx, |view, cx| {
        let entries = &view.thread.read(cx).entries;
        match entries.first() {
            Some(ThreadEntry::Thought { duration, .. }) => {
                assert!(duration.is_some());
            }
            _ => assert!(false, "the first entry should still be a thought"),
        }
        assert!(matches!(
            entries.get(2),
            Some(ThreadEntry::Thought { text, duration: None, .. }) if text == "Second thought"
        ));
    });
    assert_bounds(cx, "thread-thought-body-0");
    assert!(!has_bounds(cx, "thread-thought-body-2"));

    click_at(cx, "thread-thought-2");
    draw(cx);
    assert_bounds(cx, "thread-thought-body-2");

    click_at(cx, "thread-thought-0");
    draw(cx);
    assert!(!has_bounds(cx, "thread-thought-body-0"));
    assert_bounds(cx, "thread-thought-body-2");
}

#[gpui::test]
async fn a_finished_thought_shows_its_start_beside_its_label(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let thought = |text: &str| ThreadEntry::Thought {
        text: text.to_string(),
        started: Instant::now(),
        duration: Some(Duration::from_secs(3)),
    };
    push_entries(
        &view,
        cx,
        vec![
            thought("**Reading** the parser\nthen the tests"),
            thought(" \n"),
        ],
    );
    draw(cx);

    click_at(cx, "thread-steps-0");
    draw(cx);
    assert_bounds(cx, "thread-thought-preview-0");
    assert_bounds(cx, "thread-thought-1");
    assert!(!has_bounds(cx, "thread-thought-preview-1"));
}

#[gpui::test]
async fn answer_link_offers_copy_link_without_opening_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "[the docs](https://example.com/docs)"}}),
    );
    cx.run_until_parked();
    draw(cx);

    let markdown = assert_bounds(cx, "inner");
    let link = gpui::point(markdown.left() + px(8.), markdown.top() + px(11.));
    cx.simulate_mouse_down(link, gpui::MouseButton::Right, gpui::Modifiers::none());
    cx.simulate_mouse_up(link, gpui::MouseButton::Right, gpui::Modifiers::none());
    cx.run_until_parked();
    draw(cx);

    let item = assert_bounds(cx, "MENU_ITEM-Copy Link");
    cx.simulate_click(item.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("https://example.com/docs".to_string())
    );
    assert_eq!(cx.opened_url(), None);
}

#[gpui::test]
async fn plan_card_tracks_unfinished_running_and_completed_lists(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    cx.run_until_parked();
    set_plan(
        &view,
        cx,
        vec![
            PlanItem {
                content: "First".into(),
                status: PlanEntryStatus::Completed,
            },
            PlanItem {
                content: "Second".into(),
                status: PlanEntryStatus::InProgress,
            },
        ],
    );
    draw(cx);
    let card = assert_bounds(cx, "thread-plan");
    assert_eq!(card.size.width, crate::design::COLUMN_WIDTH - px(2.));
    assert_bounds(cx, "thread-plan-header");
    assert_bounds(cx, "thread-plan-item-0");
    assert_bounds(cx, "thread-plan-item-1");

    set_plan(
        &view,
        cx,
        vec![
            PlanItem {
                content: "First".into(),
                status: PlanEntryStatus::Completed,
            },
            PlanItem {
                content: "Second".into(),
                status: PlanEntryStatus::Completed,
            },
        ],
    );
    draw(cx);
    assert!(!has_bounds(cx, "thread-plan"));

    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.status = ThreadStatus::Working {
                since: Instant::now(),
            };
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);
    assert!(
        !has_bounds(cx, "thread-plan"),
        "it was finished before this turn"
    );

    for second in [PlanEntryStatus::InProgress, PlanEntryStatus::Completed] {
        set_plan(
            &view,
            cx,
            vec![
                PlanItem {
                    content: "Third".into(),
                    status: PlanEntryStatus::Completed,
                },
                PlanItem {
                    content: "Fourth".into(),
                    status: second,
                },
            ],
        );
    }
    draw(cx);
    assert_bounds(cx, "thread-plan");
    assert_bounds(cx, "thread-plan-item-1");

    set_plan(&view, cx, Vec::new());
    draw(cx);
    assert!(!has_bounds(cx, "thread-plan"));
}

#[gpui::test]
#[expect(clippy::too_many_lines, reason = "Has to be split")]
async fn omp_tool_actions_and_subagent_views_show_details_and_rates(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();

    let task = tool_entry(
        "task-1",
        "Delegate",
        ToolKind::Other,
        ToolCallStatus::InProgress,
        Some("task"),
        Some(json!({"tasks": [{"name": "Scanner"}, {"name": "Reader"}]})),
        Some(json!({"details": {
            "progress": [
                {
                    "index": 0,
                    "id": "Scanner",
                    "agent": "task",
                    "status": "running",
                    "task": "Complete assignment thoroughly:\n\nList the files",
                    "assignment": "List the files",
                    "description": "List the files",
                    "recentTools": [{"tool": "bash", "args": "ls"}],
                    "toolCount": 3,
                    "tokens": 5500,
                    "durationMs": 5000,
                    "cost": 0.01,
                    "contextTokens": 1000,
                    "contextWindow": 10000,
                    "resolvedModelIdentity": "anthropic/claude-sonnet-4-5"
                },
                {
                    "index": 1,
                    "id": "Reader",
                    "agent": "Reader",
                    "status": "completed",
                    "task": "Complete assignment thoroughly:\n\nRead the readme",
                    "assignment": "Read the readme",
                    "description": "Read the readme",
                    "recentTools": [],
                    "toolCount": 1,
                    "tokens": 200,
                    "durationMs": 1000
                }
            ],
            "results": [
                {"index": 1, "id": "Reader", "status": "completed", "output": "# Readme"}
            ]
        }})),
    );
    let mut bash = tool_entry(
        "bash-1",
        "$ echo hello && ls",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        Some("bash"),
        Some(json!({"command": "echo hello && ls"})),
        Some(json!({
            "content": [{"type": "text", "text": "hello\nREADME.md\n\n[took 1.24s]"}],
            "details": {"wallTimeMs": 1240.0, "exitCode": 0}
        })),
    );
    bash.output = Some("hello\nREADME.md".into());
    let todo = tool_entry(
        "todo-1",
        "todo",
        ToolKind::Think,
        ToolCallStatus::Completed,
        Some("todo"),
        Some(json!({"op": "init"})),
        Some(json!({"details": {"phases": [
            {"name": "Build", "tasks": [
                {"content": "Read code", "status": "completed"},
                {"content": "Write tests", "status": "in_progress"}
            ]},
            {"name": "Ship", "tasks": [
                {"content": "Release", "status": "pending"},
                {"content": "Revert", "status": "abandoned"}
            ]}
        ]}})),
    );
    let read = tool_entry(
        "read-1",
        "read",
        ToolKind::Read,
        ToolCallStatus::Completed,
        Some("read"),
        Some(json!({"path": "src/main.rs"})),
        Some(json!({
            "content": [{"type": "text", "text": "fn main() {}"}],
            "details": {
                "totalLines": 1,
                "displayContent": {"text": "fn main() {}", "lineNumbers": [1], "startLine": 1}
            }
        })),
    );
    push_entries(
        &view,
        cx,
        vec![
            ThreadEntry::Tool(task),
            ThreadEntry::Tool(bash),
            ThreadEntry::Tool(todo),
            ThreadEntry::Tool(read),
        ],
    );
    draw(cx);

    let subagents = view.read_with(cx, |view, cx| {
        view.thread
            .read(cx)
            .entries
            .first()
            .and_then(|entry| match entry {
                ThreadEntry::Tool(tool) => Some(tool.subagents()),
                _ => None,
            })
            .unwrap_or_default()
    });
    assert_eq!(subagents.len(), 2);
    if let Some(scanner) = subagents.iter().find(|subagent| subagent.id == "Scanner") {
        assert!(!scanner.agent.is_empty());
        assert_eq!(scanner.task, "List the files");
        assert!(
            scanner
                .recent_tools
                .iter()
                .any(|tool| tool.contains("bash"))
        );
        assert!(!subagent_stats(scanner).contains("tok/s"));
    } else {
        assert!(false, "Scanner subagent should be parsed");
    }
    if let Some(reader) = subagents.iter().find(|subagent| subagent.id == "Reader") {
        assert!(!reader.agent.is_empty());
        assert_eq!(reader.task, "Read the readme");
        assert_eq!(reader.output.as_deref(), Some("# Readme"));
    } else {
        assert!(false, "Reader subagent should be parsed");
    }

    let line = assert_bounds(cx, "thread-tool-0");
    assert!(line.size.height < px(40.), "one line: {line:?}");
    assert_bounds(cx, "thread-subagents-header");
    assert_bounds(cx, "thread-subagent-row-Scanner");
    assert_bounds(cx, "thread-subagent-row-Reader");

    click_at(cx, "thread-steps-1");
    draw(cx);
    click_at(cx, "thread-tool-3");
    draw(cx);
    assert_bounds(cx, "thread-tool-body-3");
    assert_bounds(cx, "omp-lines");

    click_at(cx, "thread-tool-2");
    draw(cx);
    assert_bounds(cx, "thread-tool-body-2");
    assert_bounds(cx, "omp-todo");
    assert_bounds(cx, "omp-todo-phase-0");
    assert_bounds(cx, "omp-todo-phase-1");
    assert_bounds(cx, "omp-todo-task-0-0");
    assert_bounds(cx, "omp-todo-task-0-1");
    assert_bounds(cx, "omp-todo-task-1-0");
    assert_bounds(cx, "omp-todo-task-1-1");

    click_at(cx, "thread-tool-1");
    draw(cx);
    assert_bounds(cx, "thread-tool-body-1");
    assert_bounds(cx, "omp-command");

    click_at(cx, "thread-subagent-row-Reader");
    draw(cx);
    assert_bounds(cx, "subagent-name");
    assert!(!has_bounds(cx, "subagent-role"));
    assert!(!has_bounds(cx, "subagent-progress-tool-Reader-0"));
    assert_bounds(cx, "thread-child-task-Reader");
    assert_bounds(cx, "thread-child-report-Reader");

    click_at(cx, "thread-subagent-row-Scanner");
    draw(cx);
    assert_bounds(cx, "subagent-name");
    assert_bounds(cx, "subagent-role");
    assert_bounds(cx, "subagent-model");
    assert_bounds(cx, "subagent-model-line");
    let scanner_stats = assert_bounds(cx, "subagent-stats");
    assert!(scanner_stats.size.width.as_f32() > 80.);
    assert_bounds(cx, "thread-child-task-Scanner");
    assert_bounds(cx, "subagent-progress-tool-Scanner-0");
}

#[gpui::test]
async fn footer_says_that_plan_usage_could_not_be_read(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let usage = view.read_with(cx, |view, cx| view.composer_area.read(cx).usage.clone());
    draw(cx);
    assert!(
        !has_bounds(cx, "footer-usage-problem"),
        "nothing was asked yet"
    );

    usage.update(cx, |usage, cx| {
        usage.watch_harnesses(vec![Harness::ClaudeCode], cx)
    });
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "footer-usage-problem");
}

#[gpui::test]
async fn footer_shows_the_limits_the_agent_tells(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let answers = Arc::new(parking_lot::Mutex::new(vec![
        json!({"pools": crate::usage::tests::claude_pools()}),
        json!({"pools": []}),
    ]));
    let launcher = Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"quota": {}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            Some("quota/status") => match answers.lock().pop() {
                Some(answer) => agent.respond(id, answer),
                None => agent.fail(id, "try again"),
            },
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let usage = view.read_with(cx, |view, cx| view.composer_area.read(cx).usage.clone());
    usage.update(cx, |usage, cx| {
        usage.watch_harnesses(vec![Harness::ClaudeCode], cx)
    });
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "footer-no-usage");
    assert!(!has_bounds(cx, "footer-quota"));
    assert!(
        !has_bounds(cx, "footer-usage-problem"),
        "the sign-in was not read"
    );

    let send = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            view.thread
                .update(cx, |thread, cx| thread.send("go".into(), cx))
        });
        cx.run_until_parked();
        draw(cx);
    };
    send(cx);
    assert_bounds(cx, "footer-quota");
    assert!(!has_bounds(cx, "footer-no-usage"));
    assert!(!has_bounds(cx, "footer-usage-stale"));

    launcher
        .agent()
        .send(json!({"jsonrpc": "2.0", "method": "_auth/status_update",
        "params": {"authStatus": {"kind": "account", "label": "Claude Max",
            "account": {"plan": "max"}}}}));
    send(cx);
    assert!(!has_bounds(cx, "footer-plan"));
    assert_bounds(cx, "footer-quota");
    assert!(!has_bounds(cx, "footer-usage-stale"));
    let details = view.read_with(cx, |view, cx| view.composer_area.read(cx).usage_details(cx));
    assert!(
        details
            .first()
            .is_some_and(|(label, value)| !label.is_empty() && value.is_empty()),
        "the plan is the first line of the details: {details:?}"
    );

    cx.executor().advance_clock(Duration::from_secs(600));
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "footer-quota");
    assert_bounds(cx, "footer-usage-stale");
}

#[gpui::test]
async fn footer_says_that_kiros_limits_are_old(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let fs = fs::FakeFs::new(cx.executor());
    for data in [".local/share", "Library/Application Support"] {
        fs.insert_tree(
            format!("/home/dev/{data}/kiro-cli"),
            json!({"data.sqlite3": ""}),
        )
        .await;
    }
    let is_offline = Arc::new(parking_lot::Mutex::new(false));
    let http_client = http_client::FakeHttpClient::create({
        let is_offline = is_offline.clone();
        move |_| {
            let is_offline = *is_offline.lock();
            async move {
                anyhow::ensure!(!is_offline, "the network is down");
                Ok(http_client::Response::builder().status(200).body(
                    http_client::AsyncBody::from(
                        json!({"usageBreakdownList": [{"resourceType": "CREDIT",
                            "currentUsage": 250, "usageLimit": 1000}]})
                        .to_string(),
                    ),
                )?)
            }
        }
    });
    let sign_in = json!([{"key": "kirocli:odic:token",
        "value": json!({"access_token": "token"}).to_string()}]);
    let sources = UsageSources::new(
        http_client,
        fs,
        FakeCommands::new([("sqlite3", Ok(sign_in.to_string()))]),
        UsageEnvironment {
            home: PathBuf::from("/home/dev"),
            claude_config_dir: None,
            codex_home: None,
            data_home: None,
            use_keychain: false,
        },
    );
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    let usage = cx.new(|cx| UsageMonitor::new(sources, cx));
    view.read_with(cx, |view, _| view.composer_area.clone())
        .update(cx, |area, _| area.usage = usage.clone());
    usage.update(cx, |usage, cx| {
        usage.watch_harnesses(vec![Harness::KiroCli], cx)
    });
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "footer-quota");
    assert!(!has_bounds(cx, "footer-usage-stale"));

    *is_offline.lock() = true;
    cx.executor().advance_clock(Duration::from_secs(600));
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "footer-quota");
    assert_bounds(cx, "footer-usage-stale");

    *is_offline.lock() = false;
    cx.executor().advance_clock(Duration::from_secs(600));
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "footer-quota");
    assert!(!has_bounds(cx, "footer-usage-stale"));
}

#[gpui::test]
async fn footer_says_that_omps_limits_are_old(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let is_offline = Arc::new(parking_lot::Mutex::new(false));
    let launcher = Arc::new(FakeLauncher::new({
        let is_offline = is_offline.clone();
        move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(
                    id,
                    json!({"sessionId": "session-1", "configOptions": omp_models()}),
                ),
                Some("_omp/usage") if *is_offline.lock() => agent.fail(id, "offline"),
                Some("_omp/usage") => agent.respond(
                    id,
                    json!({"reports": [{"provider": "openai-codex", "limits": [{
                        "id": "codex:5h",
                        "scope": {"provider": "openai-codex", "windowId": "5h"},
                        "amount": {"usedFraction": 0.09, "unit": "percent"}}]}]}),
                ),
                _ => {}
            }
        }
    }));
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    draw(cx);
    assert_bounds(cx, "footer-quota");
    assert!(!has_bounds(cx, "footer-usage-stale"));

    *is_offline.lock() = true;
    cx.executor().advance_clock(Duration::from_secs(600));
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "footer-quota");
    assert_bounds(cx, "footer-usage-stale");

    *is_offline.lock() = false;
    cx.executor().advance_clock(Duration::from_secs(600));
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "footer-usage-stale"));
}

#[gpui::test]
async fn limits_move_nothing_else_in_the_footer_when_they_arrive(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"quota": {}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.cost = Some(crate::thread::SessionCost {
                amount: 0.21,
                currency: "USD".into(),
            });
            thread.last_turn = Some(TurnStats {
                duration: Duration::from_secs(2),
                output_tokens: Some(40),
                ..TurnStats::default()
            });
            cx.notify();
        });
    });
    const OTHERS: [&str; 3] = ["session-footer", "footer-folder", "footer-branch"];
    for width in [1400., 700., 560., 480., 400.] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(800.)));
        view.update(cx, |view, cx| {
            view.thread.update(cx, |thread, cx| {
                thread.agent_quota = None;
                thread.agent_plan = None;
                cx.notify();
            })
        });
        draw(cx);
        draw(cx);
        let before = OTHERS.map(|selector| bounds_for(cx, selector));
        assert!(!has_bounds(cx, "footer-plan"));

        launcher
            .agent()
            .send(json!({"jsonrpc": "2.0", "method": "_auth/status_update",
            "params": {"authStatus": {"kind": "account", "label": "Claude Max",
                "account": {"plan": "max"}}}}));
        cx.run_until_parked();
        draw(cx);
        assert!(!has_bounds(cx, "footer-plan"), "it waits for the numbers");
        launcher
            .agent()
            .send(json!({"jsonrpc": "2.0", "method": "quota/status_update",
            "params": {"pools": crate::usage::tests::claude_pools()}}));
        cx.run_until_parked();
        draw(cx);
        let after = OTHERS.map(|selector| bounds_for(cx, selector));
        assert_eq!(before, after, "at a width of {width}");
        if width > 1000. {
            assert!(!has_bounds(cx, "footer-plan"));
            assert_bounds(cx, "footer-quota");
            let details =
                view.read_with(cx, |view, cx| view.composer_area.read(cx).usage_details(cx));
            assert!(
                details
                    .first()
                    .is_some_and(|(label, value)| !label.is_empty() && value.is_empty()),
                "the plan is the first line of the details at {width}: {details:?}"
            );
        }
    }
}

#[gpui::test]
async fn usage_without_limits_still_has_something_to_point_at(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.cost = Some(crate::thread::SessionCost {
                amount: 0.21,
                currency: "USD".into(),
            });
            cx.notify();
        });
    });
    draw(cx);
    let details = assert_bounds(cx, "footer-usage-details");
    assert!(details.size.width > gpui::px(0.));
}

fn agent_that_keeps_working() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            _ => {}
        }
    }))
}

fn answer_the_prompt(launcher: &FakeLauncher, response: Value, cx: &mut VisualTestContext) {
    let id = launcher
        .agent()
        .received
        .lock()
        .iter()
        .find(|message| method(message) == Some("session/prompt"))
        .map(|message| message["id"].clone())
        .expect("a prompt");
    launcher.agent().respond(&id, response);
    cx.run_until_parked();
}

#[gpui::test]
async fn the_footer_agrees_with_the_turn_and_answers_show_no_speed_line(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(2));
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "a".repeat(80)}}),
    );
    cx.run_until_parked();
    draw(cx);
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let rate = thread.live_tokens_per_second().expect("a live rate");
        let details = view.composer_area.read(cx).usage_details(cx);
        assert!(
            details.iter().any(|(label, value)| {
                label == "Speed" && value.as_ref() == format!("~{}", format_rate(rate))
            }),
            "the live speed is in the details: {details:?}"
        );
    });

    answer_the_prompt(
        &launcher,
        json!({"stopReason": "end_turn",
            "usage": {"inputTokens": 5, "outputTokens": 40, "totalTokens": 45}}),
        cx,
    );
    draw(cx);
    assert!(!has_bounds(cx, "message-speed-1"));
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let turn = thread.last_turn.as_ref().expect("the turn's numbers");
        assert_eq!(
            super::format::turn_rate_label(turn).as_deref(),
            Some("20.0 tok/s")
        );
        let details = view.composer_area.read(cx).usage_details(cx);
        assert!(
            details
                .iter()
                .any(|(label, value)| label == "Speed" && value.as_ref() == "20.0 tok/s"),
            "the turn's speed is in the details: {details:?}"
        );
        assert!(super::format::turn_summary(turn).contains("20.0 tok/s"));
    });
}

#[gpui::test]
async fn footer_shows_live_rate_while_working_and_exact_rate_when_idle(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent_that_keeps_working();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.status = ThreadStatus::Idle;
            thread.last_turn = Some(TurnStats {
                duration: Duration::from_secs(2),
                output_tokens: Some(40),
                ..TurnStats::default()
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let turn = thread.last_turn.as_ref().expect("the turn's numbers");
        let rate = super::format::turn_rate_label(turn).expect("the turn's rate");
        let details = view.composer_area.read(cx).usage_details(cx);
        assert!(
            details
                .iter()
                .any(|(label, value)| label == "Speed" && value.as_ref() == rate),
            "the idle speed is in the details: {details:?}"
        );
    });
    assert!(!has_bounds(cx, "footer-live-rate"));
    assert!(!has_bounds(cx, "footer-turn-rate"));

    view.update(cx, |view, cx| {
        view.thread
            .update(cx, |thread, cx| thread.send("go".into(), cx));
    });
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(2));
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "x".repeat(400)}}),
    );
    cx.run_until_parked();
    draw(cx);
    let live = view.read_with(cx, |view, cx| view.thread.read(cx).live_tokens_per_second());
    assert_eq!(live, Some(50.));
    view.read_with(cx, |view, cx| {
        let details = view.composer_area.read(cx).usage_details(cx);
        assert!(
            details
                .iter()
                .any(|(label, value)| label == "Speed" && value.as_ref() == "~50.0 tok/s"),
            "the live speed is in the details: {details:?}"
        );
    });
    assert!(!has_bounds(cx, "footer-turn-rate"));

    answer_the_prompt(&launcher, json!({"stopReason": "end_turn"}), cx);
    draw(cx);
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let turn = thread.last_turn.as_ref().expect("the turn's numbers");
        let rate = super::format::turn_rate_label(turn).expect("the turn's rate");
        let details = view.composer_area.read(cx).usage_details(cx);
        assert!(
            details
                .iter()
                .any(|(label, value)| label == "Speed" && value.as_ref() == rate),
            "the turn's speed is in the details: {details:?}"
        );
    });
    assert!(!has_bounds(cx, "footer-live-rate"));
}

fn expect_kiro_view(tool: &ToolEntry) -> KiroToolView {
    match kiro_tool_view(tool) {
        Some(view) => view,
        None => {
            assert!(false, "expected a Kiro tool view");
            KiroToolView {
                kind: KiroToolKind::Command,
                label: "".into(),
                summary: None,
                command: None,
                output: None,
                lines: Vec::new(),
                line_start: 1,
                text: None,
            }
        }
    }
}

#[gpui::test]
async fn kiro_tool_actions_render_command_read_write_and_edit_cards(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(1100.)));
    cx.run_until_parked();

    let command = tool_entry(
        "cmd-1",
        "Run Command",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        Some("run_command"),
        Some(json!({"command": "cargo test --all"})),
        Some(json!({"output": "all green", "exitCode": 0})),
    );
    let failing_command = tool_entry(
        "cmd-2",
        "Run Command",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        Some("run_command"),
        Some(json!({"command": "cargo test --broken\nsecond line"})),
        Some(json!({"output": "Output:\nfailed\nExit Code: 2", "exitCode": 2})),
    );
    let read = tool_entry(
        "read-1",
        "Read File",
        ToolKind::Read,
        ToolCallStatus::Completed,
        Some("read_file"),
        Some(json!({"path": "file:///code/app/src/main.rs", "offset": 10, "limit": 5})),
        Some(
            json!({"message": "<file path=\"src/main.rs\"><content>fn a() {}\nfn b() {}</content></file>"}),
        ),
    );
    let write = tool_entry(
        "write-1",
        "Write File",
        ToolKind::Edit,
        ToolCallStatus::Completed,
        Some("write_file"),
        Some(json!({"path": "/code/app/notes.md", "text": "one\ntwo\nthree"})),
        None,
    );
    let mut edit = tool_entry(
        "edit-1",
        "Edit File",
        ToolKind::Edit,
        ToolCallStatus::InProgress,
        Some("edit_file"),
        Some(json!({"path": "/code/app/src/main.rs", "text": "fn a() {}\n"})),
        None,
    );
    edit.diffs.push(ComputedDiff::new(FileDiff {
        path: PathBuf::from("/code/app/src/main.rs"),
        old_text: Some("fn a() {}\n".into()),
        new_text: "fn a() { improved(); }\n".into(),
    }));
    let malformed = tool_entry(
        "bad-1",
        "Run Command",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        None,
        None,
    );

    let command_view = expect_kiro_view(&command);
    assert_eq!(command_view.kind, KiroToolKind::Command);
    assert_eq!(command_view.label.as_ref(), "$ cargo test --all");
    assert_eq!(command_view.summary, None);
    assert_eq!(command_view.output.as_deref(), Some("all green"));

    let failing_view = expect_kiro_view(&failing_command);
    assert_eq!(failing_view.label.as_ref(), "$ cargo test --broken +1 more");
    assert_eq!(failing_view.summary.as_deref(), Some("exit 2"));
    assert_eq!(failing_view.output.as_deref(), Some("failed"));

    let read_view = expect_kiro_view(&read);
    assert_eq!(read_view.kind, KiroToolKind::Read);
    assert_eq!(read_view.label.as_ref(), "Read main.rs");
    assert_eq!(read_view.summary.as_deref(), Some("lines 10-14"));
    assert_eq!(
        read_view.lines,
        vec!["fn a() {}".to_string(), "fn b() {}".to_string()]
    );
    assert_eq!(read_view.line_start, 10);

    let write_view = expect_kiro_view(&write);
    assert_eq!(write_view.kind, KiroToolKind::Write);
    assert_eq!(write_view.label.as_ref(), "Wrote notes.md");
    assert_eq!(write_view.summary.as_deref(), Some("3 lines"));
    assert_eq!(write_view.text.as_deref(), Some("one\ntwo\nthree"));

    let edit_view = expect_kiro_view(&edit);
    assert_eq!(edit_view.kind, KiroToolKind::Edit);
    assert_eq!(edit_view.label.as_ref(), "Editing main.rs");

    assert!(kiro_tool_view(&malformed).is_none());
    assert_eq!(kiro_fallback_label(&malformed).as_ref(), "Ran command");
    assert_ne!(kiro_fallback_label(&malformed).as_ref(), "Ran Run Command");

    push_entries(
        &view,
        cx,
        vec![
            ThreadEntry::Tool(command),
            ThreadEntry::Tool(read),
            ThreadEntry::Tool(write),
            ThreadEntry::Tool(edit),
            ThreadEntry::Tool(failing_command),
            ThreadEntry::Tool(malformed),
        ],
    );
    draw(cx);
    for row in [0, 2, 4] {
        assert_bounds(cx, &format!("thread-steps-{row}"));
    }

    click_at(cx, "thread-steps-4");
    draw(cx);
    for index in 4..6 {
        assert_bounds(cx, &format!("thread-tool-{index}"));
    }
    click_at(cx, "thread-tool-4");
    draw(cx);
    assert_bounds(cx, "thread-tool-body-4");
    assert_bounds(cx, "kiro-command-body");

    click_at(cx, "thread-steps-2");
    draw(cx);
    for index in 2..4 {
        assert_bounds(cx, &format!("thread-tool-{index}"));
    }
    click_at(cx, "thread-tool-3");
    draw(cx);
    assert_bounds(cx, "thread-tool-body-3");
    assert_bounds(cx, "diff-card");

    click_at(cx, "thread-tool-2");
    draw(cx);
    assert_bounds(cx, "thread-tool-body-2");
    assert_bounds(cx, "kiro-write-body");

    click_at(cx, "thread-steps-0");
    draw(cx);
    for index in 0..2 {
        assert_bounds(cx, &format!("thread-tool-{index}"));
    }
    click_at(cx, "thread-tool-1");
    draw(cx);
    assert_bounds(cx, "thread-tool-body-1");
    assert_bounds(cx, "kiro-read-body");

    click_at(cx, "thread-tool-0");
    draw(cx);
    assert_bounds(cx, "thread-tool-body-0");
    assert_bounds(cx, "kiro-command-body");
}

#[gpui::test]
async fn kiro_child_sessions_render_actions_task_report_and_errors(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "title": "Scanner", "description": "explore",
            "state": {"background": [], "state": "running"}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "session_message", "messageId": "m1",
            "senderSessionId": "session-1", "recipientSessionId": "child-1",
            "content": [{"type": "text", "text": "Read the spec"}]}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "cmd-1",
            "title": "Run Command", "name": "run_command", "kind": "execute",
            "status": "completed",
            "rawInput": {"command": "ls -la"},
            "rawOutput": {"output": "a.rs\nb.rs", "exitCode": 0}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "read-1",
            "title": "Read File", "name": "read_file", "kind": "read",
            "status": "completed",
            "rawInput": {"path": "/code/app/a.rs"},
            "rawOutput": {"message": "<file><content>fn main() {}</content></file>"}}),
    );
    cx.run_until_parked();
    draw(cx);

    assert_bounds(cx, "thread-child-0-child-1");
    assert_bounds(cx, "thread-subagent-row-child-1");
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        if let Some(child) = thread.children.get("child-1") {
            assert_eq!(child.tool_count(), 2);
            assert_eq!(child.task.as_deref(), Some("Read the spec"));
        } else {
            assert!(false, "child session should exist");
        }
    });

    click_at(cx, "thread-child-0-child-1");
    draw(cx);
    assert_bounds(cx, "subagent-view");
    assert_bounds(cx, "thread-child-task-child-1");
    assert_bounds(cx, "thread-child-tool-child-1-0");
    assert_bounds(cx, "thread-child-tool-child-1-1");
    assert_bounds(cx, "kiro-command-body");
    assert_bounds(cx, "kiro-read-body");

    agent.update(
        "child-1",
        json!({"sessionUpdate": "session_message", "messageId": "m2",
            "senderSessionId": "child-1", "recipientSessionId": "session-1",
            "senderMessageId": "m2",
            "content": [{"type": "text", "text": "Spec says X"}]}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1",
            "state": {"background": [], "state": "idle", "stopReason": "end_turn"}}),
    );
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-child-report-child-1");
    view_tests::click_copy(cx, "copy-report-child-1");
    assert_eq!(view_tests::copied(cx).as_deref(), Some("Spec says X"));

    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-2",
            "title": "Broken", "state": {"background": [], "state": "running"}}),
    );
    agent.update(
        "child-2",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-2",
            "state": {"background": [], "state": "idle", "stopReason": "error",
                "error": {"code": -32603, "message": "boom"}}}),
    );
    cx.run_until_parked();
    click_at(cx, "subagent-back");
    draw(cx);
    assert_bounds(cx, "thread-child-1-child-2");
    click_at(cx, "thread-child-1-child-2");
    draw(cx);
    assert_bounds(cx, "thread-child-transcript-error-child-2");
}

#[gpui::test]
async fn omp_child_sessions_show_labels_task_and_tools_in_their_view(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    cx.run_until_parked();
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-omp",
            "title": "Researcher", "description": "explore",
            "state": {"background": [], "state": "running"}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "session_message", "messageId": "task-1",
            "senderSessionId": "session-1", "recipientSessionId": "child-omp",
            "content": [{"type": "text", "text": "Find the fixture"}]}),
    );
    agent.update(
        "child-omp",
        json!({"sessionUpdate": "tool_call", "toolCallId": "child-read",
            "title": "Read fixture.rs", "kind": "read", "status": "completed"}),
    );
    agent.update(
        "child-omp",
        json!({"sessionUpdate": "tool_call", "toolCallId": "child-thought",
            "title": "Search references", "kind": "search", "status": "in_progress"}),
    );
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-child-0-child-omp");
    assert_bounds(cx, "thread-subagent-row-child-omp");

    click_at(cx, "thread-child-0-child-omp");
    draw(cx);
    assert_bounds(cx, "subagent-view");
    assert_bounds(cx, "thread-child-task-child-omp");
    assert_bounds(cx, "thread-child-tool-child-omp-0");
    assert_bounds(cx, "thread-child-tool-child-omp-1");
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        if let Some(child) = thread.children.get("child-omp") {
            assert_eq!(child.label().as_ref(), "Researcher");
            assert_eq!(child.task.as_deref(), Some("Find the fixture"));
            assert_eq!(child.tool_count(), 2);
        } else {
            assert!(false, "omp child session should exist");
        }
    });
}

#[gpui::test]
async fn timeline_scrolls_when_review_is_open_and_after_resize(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    let mut entries = (0..80)
        .map(|index| ThreadEntry::Notice {
            text: format!("step {index}").into(),
            is_error: false,
        })
        .collect::<Vec<_>>();
    let mut edit = tool_entry(
        "edit-review",
        "Edit main.rs",
        ToolKind::Edit,
        ToolCallStatus::Completed,
        None,
        None,
        None,
    );
    edit.diffs.push(ComputedDiff::new(FileDiff {
        path: PathBuf::from("/code/app/src/main.rs"),
        old_text: Some("fn main() {}\n".into()),
        new_text: "fn main() {\n    run();\n}\n".into(),
    }));
    entries.push(ThreadEntry::Tool(edit));
    push_entries(&view, cx, entries);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "review-edit",
            "title": "Edit main.rs", "kind": "edit", "status": "completed",
            "content": [{"type": "diff", "path": "/code/app/src/main.rs",
                "oldText": "fn main() {}\n", "newText": "fn main() {\n    run();\n}\n"}]}),
    );
    cx.run_until_parked();
    draw(cx);

    let timeline = assert_bounds(cx, "thread-timeline");
    let before = scroll_top(&view, cx);
    let position = gpui::point(timeline.center().x, timeline.top() + px(120.));
    scroll_wheel(cx, position, 0., 260.);
    draw(cx);
    let after = scroll_top(&view, cx);
    assert!(
        after != before,
        "timeline should scroll before review opens: {before:?} -> {after:?}"
    );

    view.update_in(cx, |view, window, cx| view.show_panel(window, cx));
    cx.run_until_parked();
    draw(cx);
    assert!(view.read_with(cx, |view, _| view.review_open));
    let timeline_open = assert_bounds(cx, "thread-timeline");
    let inspector = assert_bounds(cx, "agents-inspector");
    assert!(timeline_open.size.width < timeline.size.width);
    assert!(timeline_open.right() <= inspector.left() + px(2.));
    assert!(inspector.size.width.as_f32() > 500.);
    assert_bounds(cx, "inspector-changes");

    let before_open_scroll = scroll_top(&view, cx);
    let timeline_position = gpui::point(timeline_open.center().x, timeline_open.top() + px(120.));
    scroll_wheel(cx, timeline_position, 0., 240.);
    draw(cx);
    let after_open_scroll = scroll_top(&view, cx);
    assert!(
        after_open_scroll != before_open_scroll,
        "timeline should scroll with review open: {before_open_scroll:?} -> {after_open_scroll:?}"
    );

    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();
    draw(cx);
    let timeline_resized = assert_bounds(cx, "thread-timeline");
    let before_resize_scroll = scroll_top(&view, cx);
    let resized_position = gpui::point(
        timeline_resized.center().x,
        timeline_resized.top() + px(120.),
    );
    scroll_wheel(cx, resized_position, 0., -200.);
    draw(cx);
    let after_resize_scroll = scroll_top(&view, cx);
    assert!(
        after_resize_scroll != before_resize_scroll,
        "timeline should scroll after resizing with review open: {before_resize_scroll:?} -> {after_resize_scroll:?}"
    );
}

#[test]
fn rate_formatting_matches_subagent_and_footer_expectations() {
    assert_eq!(format_rate(0.), "0 tok/s");
    assert_eq!(format_rate(12.34), "12.3 tok/s");
    assert_eq!(format_rate(400.), "400 tok/s");
    assert_eq!(format_rate(1100.), "1.1K tok/s");
    assert_eq!(format_rate(18000.), "18K tok/s");
    assert_eq!(format_rate(f64::NAN), "0 tok/s");
}

#[test]
fn kiro_helpers_handle_malformed_and_edge_case_inputs() {
    let empty_command = tool_entry(
        "empty",
        "Run Command",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        Some(json!({"command": "   "})),
        None,
    );
    assert!(kiro_tool_view(&empty_command).is_none());

    let command_as_string = tool_entry(
        "string-raw",
        "Run Command",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        Some(json!("{\"command\":\"echo hi\"}")),
        Some(json!(
            "{\"output\":\"Output:\\nhi\\nExit Code: 0\",\"exitCode\":0}"
        )),
    );
    let view = expect_kiro_view(&command_as_string);
    assert_eq!(view.label.as_ref(), "$ echo hi");
    assert_eq!(view.output.as_deref(), Some("hi"));

    let long_command = tool_entry(
        "long",
        "Run Command",
        ToolKind::Execute,
        ToolCallStatus::Completed,
        None,
        Some(json!({"command": "x".repeat(200)})),
        Some(json!({"output": "ok", "exitCode": 1})),
    );
    let view = expect_kiro_view(&long_command);
    assert!(view.label.starts_with("$ "));
    assert!(view.label.ends_with('…'));
    assert_eq!(view.summary.as_deref(), Some("exit 1"));
}

#[gpui::test]
async fn whitespace_only_composer_sends_nothing(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("   ");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(prompts(&launcher).is_empty());
    assert_eq!(composer_text(&view, cx), "   ");
}

#[gpui::test]
async fn unicode_message_is_sent_unchanged(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("привет 👋 мир");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "привет 👋 мир"}])]
    );
    assert_eq!(composer_text(&view, cx), "");
}

#[gpui::test]
async fn composer_clears_after_sending(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("hello world");
    assert_eq!(composer_text(&view, cx), "hello world");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "");
    assert_eq!(prompts(&launcher).len(), 1);
}

#[gpui::test]
async fn unknown_slash_command_is_sent_as_text(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("/definitely-not-a-command");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "/definitely-not-a-command"}])]
    );
    assert_eq!(composer_text(&view, cx), "");
}

#[gpui::test]
async fn suggestion_selection_resets_when_query_changes(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(
        json!([
            {"name": "review", "description": "Review changes"},
            {"name": "compact", "description": "Compact"},
        ]),
        json!([]),
    );
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("/");
    cx.run_until_parked();
    cx.simulate_keystrokes("down down");
    assert_eq!(selected(&view, cx), Some(2));
    cx.simulate_input("re");
    cx.run_until_parked();
    assert_eq!(selected(&view, cx), Some(0));
    assert!(suggested(&view, cx).iter().any(|item| item == "/review"));
}

#[gpui::test]
async fn slash_command_with_arguments_closes_suggestions(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(
        json!([{"name": "review", "description": "Review changes"}]),
        json!([]),
    );
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("/re");
    cx.run_until_parked();
    assert!(!suggested(&view, cx).is_empty());
    cx.simulate_input(" now");
    cx.run_until_parked();
    assert!(suggested(&view, cx).is_empty());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "/re now"}])]
    );
}

#[gpui::test]
async fn model_picker_filtering_restores_every_model_when_cleared(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), omp_models());
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    let picker = view.update_in(cx, |view, window, cx| {
        let option = view
            .thread
            .read(cx)
            .option(OptionCategory::Model)
            .cloned()
            .expect("omp's models");
        let delegate = ModelPickerDelegate::new(view.thread.downgrade(), &option);
        cx.new(|cx| Picker::list(delegate, window, cx).popover())
    });
    let entries = |cx: &mut VisualTestContext| {
        picker.read_with(cx, |picker, _| picker.delegate.entries.len())
    };
    let total = entries(cx);
    picker.update_in(cx, |picker, window, cx| {
        picker.update_matches("haiku".into(), window, cx)
    });
    cx.run_until_parked();
    assert_eq!(entries(cx), 1);
    picker.update_in(cx, |picker, window, cx| {
        picker.update_matches("   ".into(), window, cx)
    });
    cx.run_until_parked();
    assert_eq!(entries(cx), total);
    picker.read_with(cx, |picker, _| {
        assert_eq!(picker.delegate.selected_index(), 1);
    });
}

#[gpui::test]
async fn image_paste_without_image_capability_leaves_composer_without_marker(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let image = ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        b"no-capability".to_vec(),
    ));
    cx.write_to_clipboard(image);
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    assert!(!composer_text(&view, cx).contains("[Image"));
    cx.simulate_input("just text");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "just text"}])]
    );
}

#[gpui::test]
async fn deleting_an_image_marker_omits_its_image(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"image": true}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let image = ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        b"deleted".to_vec(),
    ));
    cx.write_to_clipboard(image);
    cx.simulate_keystrokes("cmd-v");
    assert_eq!(composer_text(&view, cx), "[Image #1] ");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
    cx.simulate_keystrokes(&["backspace"; 11].join(" "));
    assert_eq!(composer_text(&view, cx), "");
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
    cx.simulate_input("look");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "look"}])]
    );
}

#[gpui::test]
async fn a_new_image_after_a_deleted_one_gets_the_next_number(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"image": true}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let image = || {
        ClipboardItem::new_image(&gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            b"again".to_vec(),
        ))
    };
    cx.write_to_clipboard(image());
    cx.simulate_keystrokes("cmd-v");
    assert_eq!(composer_text(&view, cx), "[Image #1] ");
    cx.simulate_keystrokes(&["backspace"; 11].join(" "));
    cx.write_to_clipboard(image());
    cx.simulate_keystrokes("cmd-v");
    assert_eq!(composer_text(&view, cx), "[Image #2] ");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let sent = prompts(&launcher);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][0]["text"], json!("[Image #2]"));
    assert_eq!(sent[0][1]["type"], json!("image"));
}

#[gpui::test]
async fn plain_text_clipboard_pastes_without_an_image_marker(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.write_to_clipboard(ClipboardItem::new_string("pasted text".to_string()));
    cx.simulate_input("say ");
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "say pasted text");
    assert!(!composer_text(&view, cx).contains("[Image"));
}

fn file_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"image": true, "embeddedContext": true}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }))
}

fn external_paths(paths: &[&str]) -> gpui::ExternalPaths {
    gpui::ExternalPaths(paths.iter().map(PathBuf::from).collect())
}

fn copied_files(paths: &[&str]) -> ClipboardItem {
    ClipboardItem {
        entries: vec![
            gpui::ClipboardEntry::ExternalPaths(external_paths(paths)),
            gpui::ClipboardEntry::String(gpui::ClipboardString::new("file name".to_string())),
        ],
    }
}

fn tiff_picture() -> ClipboardItem {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(2, 2)
        .write_to(&mut bytes, image::ImageFormat::Tiff)
        .expect("a picture encodes");
    ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Tiff,
        bytes.into_inner(),
    ))
}

fn block_types(prompt: &Value) -> Vec<String> {
    prompt
        .as_array()
        .expect("the prompt has blocks")
        .iter()
        .filter_map(|block| block["type"].as_str().map(str::to_string))
        .collect()
}

#[gpui::test]
async fn copied_files_are_mentioned_and_copied_pictures_attached_for_every_agent(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree("/code/app", json!({"docs": {}})).await;
    fs.insert_file("/code/app/docs/report.pdf", vec![0x25, 0x50, 0xff, 0xfe])
        .await;
    fs.insert_tree("/outside", json!({"shot.png": "png"})).await;
    for harness in Harness::ALL {
        let launcher = file_agent();
        let (view, cx) = open(harness, &launcher, &app_state, cx);
        cx.simulate_input("Read");
        cx.write_to_clipboard(copied_files(&["/code/app/docs/report.pdf"]));
        cx.simulate_keystrokes("cmd-v");
        cx.run_until_parked();
        cx.write_to_clipboard(copied_files(&["/outside/shot.png"]));
        cx.simulate_keystrokes("cmd-v");
        cx.run_until_parked();
        assert_eq!(
            composer_text(&view, cx),
            "Read @docs/report.pdf [Image #1] ",
            "{harness:?}"
        );
        draw(cx);
        assert_bounds(cx, "attached-image-1");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();

        let sent = prompts(&launcher);
        assert_eq!(sent.len(), 1, "{harness:?}");
        assert_eq!(
            sent[0][0],
            json!({"type": "text", "text": "Read @docs/report.pdf [Image #1]"})
        );
        let expected: &[&str] = if harness == Harness::Omp {
            &["text", "image"]
        } else {
            &["text", "resource_link", "image"]
        };
        assert_eq!(block_types(&sent[0]), expected, "{harness:?}");
    }
}

#[gpui::test]
async fn dropped_files_join_the_message_and_a_removed_thumbnail_takes_its_image_along(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            "/outside",
            json!({"my notes.txt": "notes", "shot.png": "png"}),
        )
        .await;
    let launcher = file_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    draw(cx);
    let position = assert_bounds(cx, "thread-composer").center();
    cx.simulate_event(gpui::FileDropEvent::Entered {
        position,
        paths: external_paths(&["/outside/shot.png", "/outside/my notes.txt"]),
    });
    draw(cx);
    cx.simulate_event(gpui::FileDropEvent::Submit { position });
    cx.run_until_parked();
    assert_eq!(
        composer_text(&view, cx),
        "[Image #1] @\"/outside/my notes.txt\" "
    );

    cx.write_to_clipboard(tiff_picture());
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    assert_eq!(
        composer_text(&view, cx),
        "[Image #1] @\"/outside/my notes.txt\" [Image #2] "
    );

    click_at(cx, "remove-attached-image-1");
    assert_eq!(
        composer_text(&view, cx),
        "@\"/outside/my notes.txt\" [Image #2] "
    );
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
    assert_bounds(cx, "attached-image-2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let sent = prompts(&launcher);
    assert_eq!(block_types(&sent[0]), ["text", "resource", "image"]);
    assert_eq!(
        sent[0][1]["resource"]["uri"],
        json!("file:///outside/my%20notes.txt")
    );
    assert_eq!(sent[0][2]["mimeType"], json!("image/png"));
    assert!(
        sent[0][2]["data"]
            .as_str()
            .is_some_and(|data| data.starts_with("iVBORw0KGgo")),
        "a TIFF arrives as PNG"
    );
}

#[gpui::test]
async fn kiro_chat_command_opens_rewind_when_sessions_cannot_resume(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    cx.simulate_input("/chat");
    cx.simulate_keystrokes("enter enter");
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert_eq!(view.composer_area.read(cx).kiro_tab, Some(KiroTab::Rewind));
    });
    assert!(prompts(&launcher).is_empty());
}

#[gpui::test]
async fn timeline_viewport_is_clipped_below_the_session_header(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1180.), px(760.)));
    cx.run_until_parked();
    let entries = (0..120)
        .map(|index| ThreadEntry::Notice {
            text: format!("step {index}").into(),
            is_error: false,
        })
        .collect::<Vec<_>>();
    push_entries(&view, cx, entries);
    draw(cx);

    let viewport = cx.update(|window, _| window.viewport_size());
    let timeline = assert_bounds(cx, "thread-timeline");
    assert_eq!(timeline.top(), assert_bounds(cx, "thread-island").top());
    assert!(timeline.bottom() <= viewport.height);

    let before = scroll_top(&view, cx);
    scroll_wheel(
        cx,
        gpui::point(timeline.center().x, timeline.top() + px(80.)),
        0.,
        240.,
    );
    draw(cx);
    let after = scroll_top(&view, cx);
    assert!(after != before, "timeline still scrolls");
    let timeline_after = assert_bounds(cx, "thread-timeline");
    assert_eq!(timeline_after.top(), timeline.top());
    assert_eq!(timeline_after.bottom(), timeline.bottom());

    view.update_in(cx, |view, window, cx| view.show_panel(window, cx));
    cx.run_until_parked();
    draw(cx);
    let inspector = assert_bounds(cx, "agents-inspector");
    let conversation = assert_bounds(cx, "thread-island");
    let column_gap = cx.update(|_, cx| ui::IslandMetrics::current(cx).column_gap);
    assert_eq!(inspector.top(), conversation.top());
    assert_eq!(inspector.bottom(), conversation.bottom());
    assert!((inspector.left() - conversation.right() - column_gap).abs() < px(1.));
    assert!(inspector.contains(&assert_bounds(cx, "inspector-changes-tab").center()));
}

#[gpui::test]
async fn narrow_subagent_view_keeps_its_header_inside_the_conversation(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(760.), px(720.)));
    cx.run_until_parked();
    let task = tool_entry(
        "task-narrow",
        "Delegate",
        ToolKind::Other,
        ToolCallStatus::InProgress,
        Some("task"),
        Some(json!({"tasks": [{"name": "Scanner"}]})),
        Some(json!({"details": {"progress": [{
            "index": 0,
            "id": "Scanner",
            "agent": "task",
            "status": "running",
            "task": "Complete assignment thoroughly: list every fixture file in the repository",
            "assignment": "List every fixture file",
            "description": "List every fixture file",
            "recentTools": [{"tool": "bash", "args": "ls"}],
            "toolCount": 1,
            "tokens": 2200,
            "durationMs": 2000,
            "contextTokens": 1000,
            "contextWindow": 10000,
            "resolvedModelIdentity": "anthropic/claude-sonnet-4-5"
        }]}})),
    );
    push_entries(&view, cx, vec![ThreadEntry::Tool(task)]);
    view.update_in(cx, |view, window, cx| view.show_panel(window, cx));
    cx.run_until_parked();
    draw(cx);

    click_at(cx, "thread-subagent-row-Scanner");
    draw(cx);

    let timeline = assert_bounds(cx, "thread-timeline");
    let header = assert_bounds(cx, "subagent-header");
    let name = assert_bounds(cx, "subagent-name");
    let role = assert_bounds(cx, "subagent-role");
    let model = assert_bounds(cx, "subagent-model");
    let stats = assert_bounds(cx, "subagent-stats");
    assert!(header.right() <= timeline.right() + px(1.));
    for (label, bounds) in [
        ("name", name),
        ("role", role),
        ("model", model),
        ("stats", stats),
    ] {
        assert!(
            bounds.left() + px(1.) >= header.left(),
            "{label} starts outside the header: {bounds:?} vs {header:?}"
        );
        assert!(
            bounds.right() <= header.right() + px(1.),
            "{label} is clipped by the header: {bounds:?} vs {header:?}"
        );
        assert!(bounds.top() + px(1.) >= header.top(), "{label}");
        assert!(bounds.bottom() <= header.bottom() + px(1.), "{label}");
    }
    assert!(stats.size.width.as_f32() > 80.);
}

#[gpui::test]
async fn narrow_composer_and_footer_labels_stay_inside_the_viewport(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let long_name = "very-long-model-name-".repeat(12);
    let models = json!([
        {
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": "openai/long-model",
            "options": [
                {"value": "openai/long-model", "name": long_name},
                {"value": "openai/other", "name": "Other"},
            ],
        },
        {
            "id": "mode",
            "name": "Mode",
            "category": "mode",
            "type": "select",
            "currentValue": "default",
            "options": [
                {"value": "default", "name": "Default"},
                {"value": "plan", "name": "Plan"},
            ],
        },
    ]);
    let launcher = agent(json!([]), models);
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(760.), px(720.)));
    view.update_in(cx, |view, window, cx| view.show_panel(window, cx));
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.status = ThreadStatus::Idle;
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

    let timeline = assert_bounds(cx, "thread-timeline");
    let composer = assert_bounds(cx, "thread-composer");
    let picker = assert_bounds(cx, "thread-model-picker");
    let send = assert_bounds(cx, "ICON-ArrowUp");
    let footer = assert_bounds(cx, "session-footer");
    assert!(composer.right() <= timeline.right() + px(2.));
    assert!(footer.right() <= timeline.right() + px(2.));
    assert!(picker.right() <= send.left() + px(1.));
    assert!(send.right() <= composer.right() + px(1.));
    let details = view.read_with(cx, |view, cx| view.composer_area.read(cx).usage_details(cx));
    let (_, speed) = details
        .iter()
        .find(|(label, _)| label.as_ref() == "Speed")
        .expect("the speed is in the details");
    assert!(speed.ends_with(" tok/s"), "{speed}");
}
