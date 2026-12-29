use gpui::{Modifiers, MouseButton, TestAppContext};

use crate::{
    harness::Harness,
    saved_sessions_tests::{agent, app, open, requests, restart},
    sidebar::tests::TestWindow,
    tests::window::add_session,
    thread_store::{ThreadId, ThreadMetadata},
};

fn history_rename_row(id: ThreadId) -> String {
    format!("agents-history-row-{id}")
}

fn history_rename_stored(window: &TestWindow, id: ThreadId) -> Option<ThreadMetadata> {
    window.view.read_with(&window.cx, |this, cx| {
        this.store.read(cx).entry(id).cloned()
    })
}

fn history_rename_title(window: &TestWindow, id: ThreadId) -> Option<String> {
    history_rename_stored(window, id)
        .and_then(|stored| stored.title())
        .map(|title| title.to_string())
}

fn history_rename_sidebar_title(window: &TestWindow, id: ThreadId) -> Option<String> {
    window.sidebar().read_with(&window.cx, |sidebar, _| {
        sidebar.summary(id).map(|session| session.title.to_string())
    })
}

fn history_rename_right_click(window: &mut TestWindow, selector: &str) {
    window.hover(selector);
    let position = window.expect_bounds(selector).center();
    window
        .cx
        .simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    window
        .cx
        .simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    for _ in 0..4 {
        window.cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        window.cx.run_until_parked();
    }
    window.draw();
}

#[gpui::test]
async fn a_history_row_menu_renames_without_losing_its_other_entries(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Codex, |_, _| false);
    let mut window = open(app_state, launcher, cx);
    let id = add_session(
        &window.view,
        Harness::Codex,
        "fix the build",
        &mut window.cx,
    );
    let initial = history_rename_title(&window, id).expect("the session has a title");
    window.click("toggle-agents-history");
    history_rename_right_click(&mut window, &history_rename_row(id));
    for label in ["Rename", "Open", "Archive", "Delete"] {
        assert!(
            window.bounds(&format!("MENU_ITEM-{label}")).is_some(),
            "{label} is offered on a history row"
        );
    }
    window.click("MENU_ITEM-Rename");
    assert!(window.bounds("agent-session-title-editor").is_some());
    window.type_text("ignored");
    window.press("escape");
    assert_eq!(window.bounds("agent-session-title-editor"), None);
    assert_eq!(history_rename_title(&window, id), Some(initial.clone()));
    assert_eq!(
        history_rename_stored(&window, id).and_then(|stored| stored.title_override),
        None
    );

    history_rename_right_click(&mut window, &history_rename_row(id));
    window.click("MENU_ITEM-Rename");
    window.press("backspace");
    window.press("enter");
    assert_eq!(window.bounds("agent-session-title-editor"), None);
    assert_eq!(
        history_rename_title(&window, id),
        Some(initial),
        "a title is not empty"
    );
    assert_eq!(
        history_rename_stored(&window, id).and_then(|stored| stored.title_override),
        None
    );
}

#[gpui::test]
async fn an_archived_history_row_is_renamed_without_leaving_the_history(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Codex, |_, _| false);
    let mut window = open(app_state, launcher, cx);
    let id = add_session(
        &window.view,
        Harness::Codex,
        "fix the build",
        &mut window.cx,
    );
    window.click("toggle-agents-history");
    history_rename_right_click(&mut window, &history_rename_row(id));
    window.click("MENU_ITEM-Archive");
    assert!(history_rename_stored(&window, id).is_some_and(|stored| stored.archived));

    history_rename_right_click(&mut window, &history_rename_row(id));
    for label in ["Rename", "Open", "Restore", "Delete"] {
        assert!(
            window.bounds(&format!("MENU_ITEM-{label}")).is_some(),
            "{label} is offered on an archived history row"
        );
    }
    assert_eq!(window.bounds("MENU_ITEM-Archive"), None);
    window.click("MENU_ITEM-Rename");
    assert!(window.bounds("agent-session-title-editor").is_some());
    window.type_text("Old build");
    window.press("enter");
    assert_eq!(window.bounds("agent-session-title-editor"), None);
    let stored = history_rename_stored(&window, id).expect("the session is stored");
    assert_eq!(
        stored.title().map(|title| title.to_string()).as_deref(),
        Some("Old build")
    );
    assert!(stored.archived, "renaming keeps it archived");
    assert!(window.bounds(&history_rename_row(id)).is_some());

    history_rename_right_click(&mut window, &history_rename_row(id));
    window.click("MENU_ITEM-Open");
    assert_eq!(window.bounds("agents-history"), None);
    assert!(window.rows().contains(&"  Old build".to_string()));
}

#[gpui::test]
async fn renaming_a_loaded_session_from_history_tells_its_agent_and_persists(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let mut window = open(app_state, launcher.clone(), cx);
    let id = add_session(&window.view, Harness::ClaudeCode, "first", &mut window.cx);
    window.click("toggle-agents-history");
    history_rename_right_click(&mut window, &history_rename_row(id));
    window.click("MENU_ITEM-Rename");
    assert!(window.bounds("agent-session-title-editor").is_some());
    window.type_text("The build");
    window.press("enter");
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(window.bounds("agent-session-title-editor"), None);
    let renames = requests(&launcher, "session/set_title");
    assert_eq!(renames.len(), 1);
    assert_eq!(renames[0]["title"], "The build");
    let stored = history_rename_stored(&window, id).expect("the session is stored");
    assert_eq!(
        stored.title().map(|title| title.to_string()).as_deref(),
        Some("The build")
    );
    assert_eq!(stored.title_override, None);
    assert_eq!(
        history_rename_sidebar_title(&window, id).as_deref(),
        Some("The build")
    );
    assert!(window.bounds(&history_rename_row(id)).is_some());

    let launcher = agent(Harness::ClaudeCode, |_, _| false);
    let window = restart(window, launcher);
    assert_eq!(window.rows(), ["app", "  The build"]);
}

#[gpui::test]
async fn f2_renames_the_selected_history_row(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let launcher = agent(Harness::Codex, |_, _| false);
    let mut window = open(app_state, launcher, cx);
    let id = add_session(
        &window.view,
        Harness::Codex,
        "fix the build",
        &mut window.cx,
    );
    window.press("cmd-shift-h");
    assert!(window.bounds("agents-history").is_some());
    window.press("down");
    window.press("f2");
    assert!(window.bounds("agent-session-title-editor").is_some());
    window.type_text("Keyboard name");
    window.press("enter");
    assert_eq!(window.bounds("agent-session-title-editor"), None);
    assert_eq!(
        history_rename_title(&window, id).as_deref(),
        Some("Keyboard name")
    );
    assert!(window.bounds("agents-history").is_some());
    assert!(window.bounds(&history_rename_row(id)).is_some());
}
