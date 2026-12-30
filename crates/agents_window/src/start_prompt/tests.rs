use std::{path::PathBuf, sync::Arc};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use serde_json::{Value, json};
use ui::LIST_ROW_HEIGHT;
use workspace::AppState;

use crate::{
    AgentsWindow, NewSession,
    acp::tests::{FakeAgentHandle, FakeLauncher, method},
    harness::Harness,
    tests::window::{
        attaching_agent, choose_harness, draw, echo_agent, init, open, painted, prompt_text,
        sent_prompts,
    },
    thread_view::{Completes as _, MENTION_SEARCH_DELAY, Suggestion},
};

mod worktree_suggestions;

async fn folders(cx: &mut TestAppContext) -> Arc<AppState> {
    let app_state = init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let fs = app_state.fs.as_fake();
    fs.insert_tree(
        "/code/app",
        json!({"README.md": "# App", "src": {"main.rs": "", "lib.rs": ""}}),
    )
    .await;
    fs.insert_tree("/code/other", json!({"notes.txt": "notes"}))
        .await;
    app_state
}

fn suggested(view: &Entity<AgentsWindow>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |this, cx| {
        let prompt = this.start_prompt.read(cx);
        if !prompt.has_open_suggestions(cx) {
            return Vec::new();
        }
        prompt
            .completion
            .suggestions
            .iter()
            .flat_map(|suggestions| &suggestions.items)
            .map(|item| match item {
                Suggestion::File { path, .. } => path.to_string(),
                Suggestion::Command(command) => command.invocation(),
                Suggestion::CommandOption(value) => value.to_string(),
                Suggestion::CommandHint(command) => command.invocation(),
                Suggestion::Model { value, .. } => value.to_string(),
                Suggestion::Language(language) => language.name.to_string(),
            })
            .collect()
    })
}

fn wait_for_files(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(MENTION_SEARCH_DELAY);
    cx.run_until_parked();
}

fn session_count(view: &Entity<AgentsWindow>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |this, _| this.sessions.len())
}

#[gpui::test]
async fn an_at_sign_lists_the_files_and_folders_of_the_chosen_folder(cx: &mut TestAppContext) {
    let app_state = folders(cx).await;
    let (view, mut cx) = open(
        app_state,
        vec![PathBuf::from("/code/app")],
        echo_agent(),
        cx,
    );
    cx.run_until_parked();
    choose_harness(&view, Harness::ClaudeCode, &mut cx);

    cx.simulate_input("@");
    wait_for_files(&mut cx);
    assert_eq!(
        suggested(&view, &mut cx),
        ["README.md", "src/", "src/lib.rs", "src/main.rs"]
    );
    assert!(painted(&mut cx, "suggestion-0"));

    cx.simulate_keystrokes("down tab");
    assert_eq!(prompt_text(&view, &mut cx), "@src/ ");
    assert!(!painted(&mut cx, "suggestion-0"));

    // Enter pressed before the files are found takes the first of them.
    cx.simulate_input("@ma");
    cx.simulate_keystrokes("enter");
    wait_for_files(&mut cx);
    assert_eq!(prompt_text(&view, &mut cx), "@src/ @src/main.rs ");
    assert_eq!(session_count(&view, &mut cx), 0);

    cx.simulate_input("@");
    wait_for_files(&mut cx);
    cx.simulate_keystrokes("escape");
    assert!(suggested(&view, &mut cx).is_empty());
    assert!(!painted(&mut cx, "suggestion-0"));
    assert_eq!(prompt_text(&view, &mut cx), "@src/ @src/main.rs @");

    view.update(&mut cx, |this, cx| {
        this.select_folder(PathBuf::from("/code/other"), cx)
    });
    cx.run_until_parked();
    cx.simulate_input("n");
    wait_for_files(&mut cx);
    assert_eq!(suggested(&view, &mut cx), ["notes.txt"]);

    draw(&mut cx);
    let row = cx.debug_bounds("suggestion-0").expect("the row is drawn");
    cx.simulate_click(row.center(), Modifiers::none());
    assert_eq!(
        prompt_text(&view, &mut cx),
        "@src/ @src/main.rs @notes.txt "
    );
    assert_eq!(session_count(&view, &mut cx), 0);
}

#[gpui::test]
async fn a_mentioned_folder_reaches_the_agent_as_a_link(cx: &mut TestAppContext) {
    let app_state = folders(cx).await;
    let launcher = attaching_agent();
    let (view, mut cx) = open(
        app_state,
        vec![PathBuf::from("/code/app")],
        launcher.clone(),
        cx,
    );
    cx.run_until_parked();
    choose_harness(&view, Harness::ClaudeCode, &mut cx);

    cx.simulate_input("list @sr");
    wait_for_files(&mut cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(prompt_text(&view, &mut cx), "list @src/ ");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let sent = sent_prompts(&launcher);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][1]["type"], "resource_link");
    assert_eq!(sent[0][1]["uri"], "file:///code/app/src");
}

#[gpui::test]
async fn a_slash_lists_the_commands_the_agent_last_announced_for_the_folder(
    cx: &mut TestAppContext,
) {
    let app_state = folders(cx).await;
    let (view, mut cx) = open(
        app_state,
        vec![PathBuf::from("/code/app")],
        echo_agent(),
        cx,
    );
    cx.run_until_parked();
    choose_harness(&view, Harness::ClaudeCode, &mut cx);

    cx.simulate_input("/");
    cx.run_until_parked();
    assert!(
        !painted(&mut cx, "suggestion-0"),
        "no agent has announced any"
    );
    cx.simulate_keystrokes("backspace");

    cx.simulate_input("fix the build");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(session_count(&view, &mut cx), 1);
    cx.dispatch_action(NewSession);
    cx.run_until_parked();

    cx.simulate_input("/co");
    assert_eq!(suggested(&view, &mut cx), ["/compact", "/context"]);
    cx.simulate_keystrokes("down enter");
    assert_eq!(prompt_text(&view, &mut cx), "/context ");
    assert_eq!(session_count(&view, &mut cx), 1);

    cx.simulate_keystrokes("cmd-a backspace");
    view.update(&mut cx, |this, cx| {
        this.select_folder(PathBuf::from("/code/other"), cx)
    });
    cx.run_until_parked();
    cx.simulate_input("/");
    assert!(suggested(&view, &mut cx).is_empty(), "another folder");

    cx.simulate_keystrokes("backspace");
    view.update(&mut cx, |this, cx| {
        this.select_folder(PathBuf::from("/code/app"), cx)
    });
    cx.run_until_parked();
    choose_harness(&view, Harness::Codex, &mut cx);
    cx.simulate_input("/");
    assert!(suggested(&view, &mut cx).is_empty(), "another agent");
}

fn long_hint_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => {
                    agent.respond(id, json!({"sessionId": "session-1"}));
                    let commands: Vec<Value> = (0..12)
                        .map(|index| {
                            let mut command = json!({
                                "name": format!("command-{index:02}"),
                                "description": "Run the command"
                            });
                            if index == 0 {
                                command["input"] = json!({
                                    "hint": "an optional summary of the work to keep and carry into the next session"
                                });
                            }
                            command
                        })
                        .collect();
                    agent.update(
                        "session-1",
                        json!({
                            "sessionUpdate": "available_commands_update",
                            "availableCommands": commands
                        }),
                    );
                }
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        },
    ))
}

fn assert_compact_rows(cx: &mut VisualTestContext) {
    draw(cx);
    let list = cx
        .debug_bounds("composer-suggestion-list")
        .expect("the list is drawn");
    for selector in ["suggestion-0", "suggestion-1"] {
        let row = cx.debug_bounds(selector).expect("the row is drawn");
        assert_eq!(
            row.size.height, LIST_ROW_HEIGHT,
            "{selector} is one compact row: {row:?}"
        );
    }
    let eighth = cx
        .debug_bounds("suggestion-7")
        .expect("the eighth row fits");
    assert!(
        eighth.top() >= list.top() && eighth.bottom() <= list.bottom(),
        "eight rows fit in the list: {eighth:?} in {list:?}"
    );
    assert!(
        list.size.height <= LIST_ROW_HEIGHT * 8.,
        "the list is at most eight compact rows: {list:?}"
    );
}

#[gpui::test]
async fn the_slash_list_rows_stay_compact_with_a_long_argument_hint(cx: &mut TestAppContext) {
    let app_state = folders(cx).await;
    let (view, mut cx) = open(
        app_state,
        vec![PathBuf::from("/code/app")],
        long_hint_agent(),
        cx,
    );
    cx.run_until_parked();
    cx.simulate_resize(size(px(860.), px(654.)));
    choose_harness(&view, Harness::ClaudeCode, &mut cx);

    cx.simulate_input("fix the build");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(session_count(&view, &mut cx), 1);

    cx.simulate_input("/");
    cx.run_until_parked();
    assert_compact_rows(&mut cx);

    cx.simulate_keystrokes("down down down down down down down down");
    cx.run_until_parked();
    draw(&mut cx);
    let list = cx
        .debug_bounds("composer-suggestion-list")
        .expect("the list is drawn");
    let ninth = cx
        .debug_bounds("suggestion-8")
        .expect("the ninth row is reached by the keyboard");
    assert!(
        ninth.top() >= list.top() && ninth.bottom() <= list.bottom(),
        "the keyboard-selected row stays visible: {ninth:?} in {list:?}"
    );

    cx.simulate_keystrokes("cmd-a backspace");
    cx.dispatch_action(NewSession);
    cx.run_until_parked();
    cx.simulate_input("/");
    cx.run_until_parked();
    assert_compact_rows(&mut cx);
}

#[gpui::test]
async fn the_start_page_rows_do_not_move_when_the_selection_gains_or_loses_a_hint(
    cx: &mut TestAppContext,
) {
    let app_state = folders(cx).await;
    let (view, mut cx) = open(
        app_state,
        vec![PathBuf::from("/code/app")],
        long_hint_agent(),
        cx,
    );
    cx.run_until_parked();
    cx.simulate_resize(size(px(860.), px(654.)));
    choose_harness(&view, Harness::ClaudeCode, &mut cx);

    cx.simulate_input("fix the build");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(session_count(&view, &mut cx), 1);

    cx.dispatch_action(NewSession);
    cx.run_until_parked();
    cx.simulate_input("/");
    cx.run_until_parked();
    draw(&mut cx);
    let first = cx
        .debug_bounds("suggestion-0")
        .expect("the first row is drawn");
    let second = cx
        .debug_bounds("suggestion-1")
        .expect("the second row is drawn");

    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    draw(&mut cx);
    assert_eq!(
        cx.debug_bounds("suggestion-0")
            .expect("the first row")
            .top(),
        first.top(),
        "the first row moved below the field when the hint went away"
    );
    assert_eq!(
        cx.debug_bounds("suggestion-1")
            .expect("the second row")
            .top(),
        second.top(),
        "the second row moved below the field when the hint went away"
    );

    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    draw(&mut cx);
    assert_eq!(
        cx.debug_bounds("suggestion-0")
            .expect("the first row")
            .top(),
        first.top(),
        "the first row moved below the field when the hint came back"
    );
}

#[gpui::test]
async fn the_start_page_branch_follows_a_checkout_made_elsewhere(cx: &mut TestAppContext) {
    let app_state = folders(cx).await;
    let fs = app_state.fs.as_fake();
    fs.insert_tree("/code/repository", json!({".git": {}}))
        .await;
    let dot_git = std::path::Path::new("/code/repository/.git");
    fs.set_branch_name(dot_git, Some("main"));
    let (view, mut cx) = open(
        app_state.clone(),
        vec![PathBuf::from("/code/repository")],
        echo_agent(),
        cx,
    );
    cx.run_until_parked();
    let shown = |view: &Entity<AgentsWindow>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| this.checkouts.current_branch())
    };
    assert_eq!(shown(&view, &mut cx).as_deref(), Some("main"));

    for branch in ["topic", "main"] {
        fs.set_branch_name(dot_git, Some(branch));
        fs.insert_file(
            "/code/repository/.git/HEAD",
            format!("ref: refs/heads/{branch}").into_bytes(),
        )
        .await;
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(shown(&view, &mut cx).as_deref(), Some(branch));
    }
}

#[gpui::test]
async fn enter_starts_the_session_with_what_the_task_box_holds(cx: &mut TestAppContext) {
    let app_state = folders(cx).await;
    app_state.languages.add(language::rust_lang());
    for (keys, task) in [
        (&["Fix this ```"][..], "Fix this ```"),
        (&["```rs"], "```rs"),
        (&["```", "shift-enter", "a = 1"], "```\na = 1\n```"),
    ] {
        let launcher = attaching_agent();
        let (view, mut cx) = open(
            app_state.clone(),
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        cx.run_until_parked();
        choose_harness(&view, Harness::ClaudeCode, &mut cx);
        for key in keys {
            if *key == "shift-enter" {
                cx.simulate_keystrokes(key);
            } else {
                cx.simulate_input(key);
            }
            cx.run_until_parked();
        }
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let sent = sent_prompts(&launcher);
        assert_eq!(sent.len(), 1, "{keys:?}");
        assert_eq!(sent[0][0]["text"], task);
    }
}

#[gpui::test]
async fn shift_enter_in_the_task_box_opens_a_code_block(cx: &mut TestAppContext) {
    let app_state = folders(cx).await;
    let (view, mut cx) = open(
        app_state,
        vec![PathBuf::from("/code/app")],
        echo_agent(),
        cx,
    );
    cx.run_until_parked();
    choose_harness(&view, Harness::ClaudeCode, &mut cx);

    cx.simulate_input("Fix this ```");
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-enter");
    cx.run_until_parked();
    cx.simulate_input("a = 1");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("b = 2");
    cx.run_until_parked();
    assert_eq!(
        prompt_text(&view, &mut cx),
        "Fix this\n```\na = 1\nb = 2\n```"
    );
    assert_eq!(session_count(&view, &mut cx), 0);
}

#[gpui::test]
async fn an_address_pasted_over_words_of_the_task_makes_them_a_link(cx: &mut TestAppContext) {
    let app_state = folders(cx).await;
    let (view, mut cx) = open(
        app_state,
        vec![PathBuf::from("/code/app")],
        echo_agent(),
        cx,
    );
    cx.run_until_parked();
    cx.simulate_input("docs");
    cx.simulate_keystrokes("shift-cmd-left");
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("https://a.dev".into()));
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    assert_eq!(prompt_text(&view, &mut cx), "[docs](https://a.dev)");
}
