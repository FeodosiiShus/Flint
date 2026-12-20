use super::*;
use crate::{
    acp::{
        AgentCommand,
        tests::{FakeLauncher, method},
    },
    thread::StartOptions,
    usage::{UsageEnvironment, UsageSources, tests::FakeCommands},
};
use gpui::{ClipboardItem, TestAppContext, VisualTestContext};
use picker::PickerDelegate as _;
use serde_json::{Value, json};
use settings::KeymapFileLoadResult;
use std::path::PathBuf;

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

fn open<'a>(
    harness: Harness,
    launcher: &Arc<FakeLauncher>,
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    let launcher = launcher.clone();
    let app_state = app_state.clone();
    let (view, cx) = cx.add_window_view(move |window, cx| {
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
        ThreadView::new(thread, None, false, usage, window, cx)
    });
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
    view.read_with(cx, |view, _| {
        view.suggestions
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
    view.read_with(cx, |view, _| {
        view.suggestions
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
        assert!(view.matching_commands(cx).is_empty());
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
    assert_eq!(suggested(&view, cx), ["/review", "/new", "/diff"]);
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
    view.read_with(cx, |view, _| {
        let suggestions = view.suggestions.as_ref().expect("a file list");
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
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.mention_index.as_ref().map(|index| index.len()),
            Some(3)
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
    view.read_with(cx, |view, _| {
        let suggestions = view.suggestions.as_ref().expect("a file list");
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
    omp.read_with(cx, |view, _| {
        assert_eq!(view.highlighted_stops.len(), 10, "one colour per letter");
    });
    clear(&omp, cx);
    omp.read_with(cx, |view, _| assert!(view.highlighted_stops.is_empty()));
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
    kiro.read_with(cx, |view, _| assert!(view.highlighted_stops.is_empty()));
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
        ["# openai-codex", "0", "# anthropic", "1", "2"]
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
            json!({"sessionUpdate": "tool_call", "toolCallId": format!("read-{index}"),
                "title": format!("Read file {index}"), "kind": "read", "status": "completed"}),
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
        view.timeline.scroll_to(gpui::ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
        view.expanded_entries.insert(0);
        cx.notify();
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
            json!({"sessionUpdate": "tool_call", "toolCallId": format!("read-{index}"),
                "title": format!("Read file {index}"), "kind": "read", "status": "completed"}),
        );
        cx.run_until_parked();
    }
    let rows = painted_rows(cx);
    assert_eq!(rows.first(), Some(&0), "{rows:?}");
    assert!(rows.len() < 80, "{rows:?}");
    view.read_with(cx, |view, cx| {
        assert_eq!(view.timeline.item_count(), 222);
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
    let last_row = view.read_with(cx, |view, _| view.timeline.item_count() - 1);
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
    // The second marker is deleted, and its image with it.
    cx.simulate_keystrokes(&["backspace"; 11].join(" "));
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
        view.read_with(cx, |view, _| view.history_menu.is_deployed()),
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
        assert!(!view.history_menu.is_deployed());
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
async fn send_button_sends_the_typed_text_with_open_suggestions(cx: &mut TestAppContext) {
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
    assert_eq!(composer_text(&view, cx), "");
    let sent = prompts(&launcher);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][0]["text"], json!("/rev"));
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
    view.update_in(cx, |view, _, cx| view.open_kiro_tab(KiroTab::Context, cx));
    cx.run_until_parked();
    let notified = std::rc::Rc::new(std::cell::Cell::new(false));
    let subscription = view.update(cx, |_, cx| {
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
        assert!(
            view.render_kiro_status(cx).is_some(),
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
    assert!(!view.read_with(cx, |view, cx| view.can_send(cx)));
    view.update_in(cx, |view, window, cx| {
        view.composer
            .update(cx, |editor, cx| editor.set_text("hello", window, cx));
    });
    view.update_in(cx, |view, window, cx| {
        view.send_message(&SendMessage, window, cx);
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
        assert!(
            view.render_history_button(cx).is_some(),
            "omp offers the history button with a session"
        );
        let thread = view.thread.read(cx);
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
    assert!(view.read_with(cx, |view, _| view.history_menu.is_deployed()));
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
        assert!(!view.history_menu.is_deployed());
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
        "currentValue": "provider/long-model",
        "options": [
            {"value": "provider/long-model", "name": long_name},
            {"value": "provider/other", "name": "Other"},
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
