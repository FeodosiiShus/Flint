use std::{path::Path, sync::Arc};

use gpui::{TestAppContext, px, size};
use serde_json::{Value, json};
use workspace::AppState;

use crate::{
    NewSession,
    acp::tests::{FakeAgentHandle, FakeLauncher, method},
    sidebar::tests::TestWindow,
    tests::{shell::install_every_harness, window::echo_agent},
};

use super::{folders, suggested, wait_for_files};

async fn worktree_repository(cx: &mut TestAppContext) -> Arc<AppState> {
    let app_state = folders(cx).await;
    let fs = app_state.fs.as_fake();
    fs.insert_tree(
        "/code/app",
        json!({
            ".git": {},
            "src": {
                "a.rs": "",
                "b.rs": "",
                "c.rs": "",
                "d.rs": "",
                "e.rs": "",
                "f.rs": "",
                "g.rs": "",
                "h.rs": "",
                "i.rs": "",
                "j.rs": ""
            }
        }),
    )
    .await;
    fs.insert_branches(Path::new("/code/app/.git"), &["main"]);
    app_state
}

fn commands_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => {
                    agent.respond(id, json!({"sessionId": "session-1"}));
                    let commands: Vec<Value> = (0..10)
                        .map(|index| {
                            json!({
                                "name": format!("command-{index:02}"),
                                "description": "Run the command"
                            })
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

fn hinted_commands_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => {
                    agent.respond(id, json!({"sessionId": "session-1"}));
                    let commands: Vec<Value> = (0..10)
                        .map(|index| {
                            json!({
                                "name": format!("command-{index:02}"),
                                "description": "Run the command",
                                "input": {"hint": "an optional argument that is described here at some length"}
                            })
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

fn open_worktree_window(
    app_state: Arc<AppState>,
    launcher: Arc<FakeLauncher>,
    cx: &mut TestAppContext,
) -> TestWindow {
    let mut window = TestWindow::open_with(app_state, launcher, cx);
    window.cx.simulate_resize(size(px(1440.), px(900.)));
    window.draw();
    install_every_harness(&mut window);
    window
}

fn open_new_worktree_form(window: &mut TestWindow) {
    window.click("agent-checkout");
    window.click("MENU_ITEM-New worktree");
    window.expect_bounds("agent-new-worktree");
}

fn assert_list_stays_in_window(window: &mut TestWindow, kind: &str) {
    window.draw();
    let viewport = window.cx.update(|window, _| window.viewport_size());
    let list = window.expect_bounds("composer-suggestion-list");
    assert!(
        list.top() >= px(0.) && list.bottom() <= viewport.height,
        "the {kind} list stays inside the window: {list:?} in {viewport:?}"
    );
    let selected = window.expect_bounds("suggestion-0");
    assert!(
        selected.top() >= list.top() && selected.bottom() <= list.bottom(),
        "the selected {kind} entry is inside the list: {selected:?} in {list:?}"
    );
    assert!(
        selected.top() >= px(0.) && selected.bottom() <= viewport.height,
        "the selected {kind} entry stays inside the window: {selected:?} in {viewport:?}"
    );
    for index in 1..=3 {
        window.press("down");
        let list = window.expect_bounds("composer-suggestion-list");
        let selected = window.expect_bounds(&format!("suggestion-{index}"));
        assert!(
            selected.top() >= list.top() && selected.bottom() <= list.bottom(),
            "entry {index} of the {kind} list stays visible after moving down: {selected:?} in {list:?}"
        );
        assert!(
            selected.top() >= px(0.) && selected.bottom() <= viewport.height,
            "entry {index} of the {kind} list stays inside the window: {selected:?} in {viewport:?}"
        );
    }
}

#[gpui::test]
async fn the_at_list_stays_inside_the_window_with_the_new_worktree_form_open(
    cx: &mut TestAppContext,
) {
    let app_state = worktree_repository(cx).await;
    let mut window = open_worktree_window(app_state, echo_agent(), cx);
    open_new_worktree_form(&mut window);

    window.type_text_in_prompt("@src");
    wait_for_files(&mut window.cx);
    assert!(
        suggested(&window.view, &mut window.cx).len() >= 8,
        "the file list fills the visible height"
    );
    assert_list_stays_in_window(&mut window, "file");
}

#[gpui::test]
async fn the_slash_list_stays_inside_the_window_with_the_new_worktree_form_open(
    cx: &mut TestAppContext,
) {
    let app_state = worktree_repository(cx).await;
    let mut window = open_worktree_window(app_state, commands_agent(), cx);

    window.type_text_in_prompt("remember the commands");
    window.press("enter");
    window.cx.run_until_parked();
    assert_eq!(
        window
            .view
            .read_with(&window.cx, |this, _| this.sessions.len()),
        1,
        "the agent announced its commands in a session"
    );
    window.cx.dispatch_action(NewSession);
    window.cx.run_until_parked();

    open_new_worktree_form(&mut window);
    window.type_text_in_prompt("/");
    window.draw();
    assert!(
        suggested(&window.view, &mut window.cx).len() >= 8,
        "the command list fills the visible height"
    );
    assert_list_stays_in_window(&mut window, "command");
}

#[gpui::test]
async fn the_slash_list_with_hints_stays_inside_the_window_with_the_new_worktree_form_open(
    cx: &mut TestAppContext,
) {
    let app_state = worktree_repository(cx).await;
    let mut window = open_worktree_window(app_state, hinted_commands_agent(), cx);

    window.type_text_in_prompt("remember the commands");
    window.press("enter");
    window.cx.run_until_parked();
    assert_eq!(
        window
            .view
            .read_with(&window.cx, |this, _| this.sessions.len()),
        1,
        "the agent announced its commands in a session"
    );
    window.cx.dispatch_action(NewSession);
    window.cx.run_until_parked();

    open_new_worktree_form(&mut window);
    window.type_text_in_prompt("/");
    window.draw();
    assert!(
        suggested(&window.view, &mut window.cx).len() >= 8,
        "the command list fills the visible height"
    );
    let viewport = window.cx.update(|window, _| window.viewport_size());
    let hint = window.expect_bounds("suggestion-hint");
    assert!(
        hint.top() >= px(0.) && hint.bottom() <= viewport.height,
        "the hint area stays inside the window: {hint:?} in {viewport:?}"
    );
    assert_list_stays_in_window(&mut window, "command with hints");
}

#[gpui::test]
async fn a_picture_in_the_field_keeps_the_at_list_inside_the_window(cx: &mut TestAppContext) {
    let app_state = worktree_repository(cx).await;
    let mut window = open_worktree_window(app_state, echo_agent(), cx);
    open_new_worktree_form(&mut window);

    window.type_text_in_prompt("look ");
    window
        .cx
        .write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            b"png".to_vec(),
        )));
    window.press("cmd-v");
    window.expect_bounds("attached-image-1");
    window.type_text_in_prompt("@src");
    wait_for_files(&mut window.cx);
    assert!(
        suggested(&window.view, &mut window.cx).len() >= 8,
        "the file list fills the visible height"
    );
    assert_list_stays_in_window(&mut window, "file");
}
