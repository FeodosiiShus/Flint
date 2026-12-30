use gpui::{TestAppContext, px};
use serde_json::{Value, json};

use crate::{
    acp::tests::{FakeAgentHandle, method},
    sidebar::tests::TestWindow,
    thread_store::ThreadId,
};

fn add_finished(window: &mut TestWindow, count: u32) -> Vec<ThreadId> {
    let mut ids = Vec::new();
    for number in 1..=count {
        ids.push(window.add("/code/app", &format!("session {number}")));
    }
    for index in 0..count as usize {
        window.finish_turn(index);
    }
    for id in &ids {
        window.click(&format!("agent-session-row-{id}"));
    }
    window.draw();
    ids
}

impl TestWindow {
    pub(crate) fn focus_composer(&mut self) {
        self.view.update_in(&mut self.cx, |this, window, cx| {
            window.focus(&gpui::Focusable::focus_handle(this, cx), cx)
        });
        self.draw();
    }
}

fn activate(window: &mut TestWindow, id: ThreadId) {
    window.view.update_in(&mut window.cx, |this, window, cx| {
        this.activate_session(Some(id), window, cx)
    });
    window.draw();
}

fn show_more_node(window: &mut TestWindow) -> Option<(String, Option<bool>)> {
    window.cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .find_map(|node| {
                let label = node.label()?;
                (label == "Show more" || label == "Show less")
                    .then(|| (label.to_string(), node.is_expanded()))
            })
    })
}

fn agent_at(window: &TestWindow, index: usize) -> FakeAgentHandle {
    window
        .launcher
        .agents
        .lock()
        .get(index)
        .cloned()
        .expect("the agent was launched")
}

fn ask_for_approval(agent: &FakeAgentHandle) {
    agent.ask(
        "run",
        "session/request_permission",
        json!({
            "sessionId": "s",
            "toolCall": {"toolCallId": "run", "title": "cargo test", "kind": "execute",
                "status": "pending"},
            "options": [
                {"optionId": "yes", "name": "Allow once", "kind": "allow_once"},
                {"optionId": "no", "name": "Reject", "kind": "reject_once"},
            ],
        }),
    );
}

fn fail_turn_of(agent: &FakeAgentHandle) {
    let prompt = last_prompt(agent);
    agent.fail(&prompt, "overloaded");
}

fn last_prompt(agent: &FakeAgentHandle) -> Value {
    agent
        .received
        .lock()
        .iter()
        .rev()
        .find(|message| method(message) == Some("session/prompt"))
        .map(|message| message["id"].clone())
        .expect("the agent received a prompt")
}

#[gpui::test]
async fn five_sessions_show_and_the_rest_wait_behind_show_more(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let ids = add_finished(&mut window, 7);

    assert_eq!(
        window.rows(),
        [
            "app",
            "  session 7",
            "  session 6",
            "  session 5",
            "  session 4",
            "  session 3",
            "  Show more"
        ]
    );
    assert_eq!(
        window.bounds(&format!("agent-session-row-{}", ids[0])),
        None
    );
    assert_eq!(
        window.bounds(&format!("agent-session-row-{}", ids[1])),
        None
    );
    let toggle = window.expect_bounds("agent-project-show-more-/code/app");
    assert_eq!(toggle.size.height, px(32.));

    window.click("agent-project-show-more-/code/app");
    assert_eq!(
        window.selected_row(),
        None,
        "a click shows no keyboard cursor"
    );
    assert_eq!(
        window.rows(),
        [
            "app",
            "  session 7",
            "  session 6",
            "  session 5",
            "  session 4",
            "  session 3",
            "  session 2",
            "  session 1",
            "  Show less"
        ]
    );
    assert!(
        window
            .bounds(&format!("agent-session-row-{}", ids[0]))
            .is_some()
    );
    assert!(
        window
            .bounds(&format!("agent-session-row-{}", ids[1]))
            .is_some()
    );

    window.click("agent-project-show-less-/code/app");
    assert_eq!(
        window.rows(),
        [
            "app",
            "  session 7",
            "  session 6",
            "  session 5",
            "  session 4",
            "  session 3",
            "  Show more"
        ]
    );
    assert_eq!(
        window.bounds(&format!("agent-session-row-{}", ids[0])),
        None
    );
}

#[gpui::test]
async fn show_more_opens_and_folds_with_the_keyboard(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let ids = add_finished(&mut window, 7);

    window.press("cmd-alt-;");
    for _ in 0..7 {
        window.press("down");
    }
    assert_eq!(window.selected_row().as_deref(), Some("  Show more"));

    window.press("enter");
    assert_eq!(
        window.rows(),
        [
            "app",
            "  session 7",
            "  session 6",
            "  session 5",
            "  session 4",
            "  session 3",
            "  session 2",
            "  session 1",
            "  Show less"
        ]
    );
    assert_eq!(
        window.selected_row().as_deref(),
        Some("  session 2"),
        "the cursor lands on the first newly shown row"
    );
    assert!(
        window
            .bounds(&format!("agent-session-row-{}", ids[0]))
            .is_some()
    );

    window.press("down down");
    assert_eq!(window.selected_row().as_deref(), Some("  Show less"));
    window.press("enter");
    assert_eq!(
        window.rows(),
        [
            "app",
            "  session 7",
            "  session 6",
            "  session 5",
            "  session 4",
            "  session 3",
            "  Show more"
        ]
    );
    assert_eq!(
        window.selected_row().as_deref(),
        Some("  Show more"),
        "the cursor returns to the folded row"
    );
    assert_eq!(
        window.bounds(&format!("agent-session-row-{}", ids[0])),
        None
    );
}

#[gpui::test]
async fn the_search_finds_a_session_behind_show_more(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let ids = add_finished(&mut window, 7);

    window.press("cmd-alt-;");
    window.type_text("session 2");
    assert_eq!(window.rows(), ["app", "  session 2"]);
    assert!(
        window
            .bounds(&format!("agent-session-row-{}", ids[1]))
            .is_some()
    );
    assert_eq!(window.bounds("agent-project-show-more-/code/app"), None);

    window.press("escape");
    assert_eq!(window.filter_text(), "");
    assert_eq!(
        window.rows(),
        [
            "app",
            "  session 7",
            "  session 6",
            "  session 5",
            "  session 4",
            "  session 3",
            "  Show more"
        ]
    );
}

#[gpui::test]
async fn a_working_waiting_or_failed_old_session_stays_visible(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let mut ids = Vec::new();
    for number in 1..=9 {
        ids.push(window.add("/code/app", &format!("session {number}")));
    }
    for index in 3..9 {
        window.finish_turn(index);
    }
    let running = agent_at(&window, 2);
    let waiting = agent_at(&window, 1);
    let failed = agent_at(&window, 0);
    ask_for_approval(&waiting);
    window.cx.run_until_parked();
    fail_turn_of(&failed);
    window.cx.run_until_parked();
    drop(running);
    window.click(&format!("agent-session-row-{}", ids[3]));
    window.click(&format!("agent-session-row-{}", ids[8]));
    window.draw();

    assert_eq!(
        window.rows(),
        [
            "app",
            "  session 9",
            "  session 8",
            "  session 7",
            "  session 6",
            "  session 5",
            "  session 3",
            "  session 2",
            "  session 1",
            "  Show more"
        ]
    );
    assert!(
        window
            .bounds(&format!("agent-session-row-{}", ids[2]))
            .is_some()
    );
    assert!(
        window
            .bounds(&format!("agent-session-row-{}", ids[1]))
            .is_some()
    );
    assert!(
        window
            .bounds(&format!("agent-session-row-{}", ids[0]))
            .is_some()
    );
    assert_eq!(
        window.bounds(&format!("agent-session-row-{}", ids[3])),
        None
    );
}

#[gpui::test]
async fn the_open_session_stays_visible_when_the_list_folds(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let ids = add_finished(&mut window, 7);

    window.click("agent-project-show-more-/code/app");
    window.click(&format!("agent-session-row-{}", ids[0]));
    assert_eq!(window.active(), Some(ids[0]));

    window.click("agent-project-show-less-/code/app");
    assert_eq!(
        window.rows(),
        [
            "app",
            "  session 7",
            "  session 6",
            "  session 5",
            "  session 4",
            "  session 3",
            "  session 1",
            "  Show more"
        ]
    );
    assert!(
        window
            .bounds(&format!("agent-session-row-{}", ids[0]))
            .is_some()
    );
    assert_eq!(
        window.bounds(&format!("agent-session-row-{}", ids[1])),
        None
    );
}

#[gpui::test]
async fn an_archived_session_leaves_no_row_behind_show_more(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let ids = add_finished(&mut window, 7);

    window.click("agent-project-show-more-/code/app");
    window.hover(&format!("agent-session-row-{}", ids[0]));
    window.click(&format!("agent-session-archive-{}", ids[0]));
    assert!(!window.cx.has_pending_prompt(), "no turn runs any more");
    assert_eq!(
        window.bounds(&format!("agent-session-row-{}", ids[0])),
        None
    );
    assert_eq!(
        window.rows(),
        [
            "app",
            "  session 7",
            "  session 6",
            "  session 5",
            "  session 4",
            "  session 3",
            "  session 2",
            "  Show less"
        ]
    );

    window.click("agent-project-show-less-/code/app");
    assert_eq!(
        window.rows(),
        [
            "app",
            "  session 7",
            "  session 6",
            "  session 5",
            "  session 4",
            "  session 3",
            "  Show more"
        ]
    );
    assert_eq!(
        window.bounds(&format!("agent-session-row-{}", ids[1])),
        None
    );
}

#[gpui::test]
async fn a_finished_session_with_an_unseen_result_stays_listed(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let mut ids = Vec::new();
    for number in 1..=7 {
        ids.push(window.add("/code/app", &format!("session {number}")));
    }
    for index in 0..7 {
        window.finish_turn(index);
    }
    window.draw();

    assert!(
        window
            .bounds(&format!("agent-session-row-{}", ids[0]))
            .is_some(),
        "an unseen result is not hidden without a sign"
    );
    assert!(
        window
            .bounds(&format!("agent-session-row-{}", ids[1]))
            .is_some()
    );
    assert_eq!(window.bounds("agent-project-show-more-/code/app"), None);

    window.click(&format!("agent-session-row-{}", ids[0]));
    window.click(&format!("agent-session-row-{}", ids[6]));
    assert_eq!(
        window.rows(),
        [
            "app",
            "  session 7",
            "  session 6",
            "  session 5",
            "  session 4",
            "  session 3",
            "  session 2",
            "  Show more"
        ]
    );
    assert_eq!(
        window.bounds(&format!("agent-session-row-{}", ids[0])),
        None,
        "once seen, the oldest session folds away"
    );
    assert!(
        window
            .bounds(&format!("agent-session-row-{}", ids[1]))
            .is_some(),
        "the still unseen one stays"
    );
}

fn add_seven_with_second_finished_watched(window: &mut TestWindow) -> Vec<ThreadId> {
    let mut ids = Vec::new();
    for number in 1..=7 {
        ids.push(window.add("/code/app", &format!("session {number}")));
    }
    for index in [0, 2, 3, 4, 5, 6] {
        window.finish_turn(index);
    }
    activate(window, ids[1]);
    window.finish_turn(1);
    activate(window, ids[1]);
    ids
}

fn show(window: &mut TestWindow, id: ThreadId) {
    window.view.update_in(&mut window.cx, |this, window, cx| {
        this.show_session(Some(id), true, window, cx)
    });
    window.draw();
}

fn select_second_session(window: &mut TestWindow) {
    window.press("cmd-alt-;");
    for _ in 0..7 {
        window.press("down");
    }
}

#[gpui::test]
async fn the_selected_session_stays_listed_when_the_open_session_changes(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let ids = add_seven_with_second_finished_watched(&mut window);
    select_second_session(&mut window);
    assert_eq!(window.selected_row().as_deref(), Some("  session 2"));

    activate(&mut window, ids[6]);
    assert_eq!(
        window.selected_row().as_deref(),
        Some("  session 2"),
        "the cursor does not jump to another session"
    );
    assert!(
        window
            .bounds(&format!("agent-session-row-{}", ids[1]))
            .is_some()
    );
}

#[gpui::test]
async fn renaming_a_session_survives_the_open_session_changing(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let ids = add_seven_with_second_finished_watched(&mut window);
    select_second_session(&mut window);
    window.press("f2");
    let editor = window.expect_bounds("agent-session-title-editor");
    assert!(
        window
            .expect_bounds(&format!("agent-session-row-{}", ids[1]))
            .contains(&editor.center())
    );

    window
        .sidebar()
        .update_in(&mut window.cx, |this, _, _| this.selection = None);
    show(&mut window, ids[6]);
    assert!(
        window.bounds("agent-session-title-editor").is_some(),
        "the editor is not thrown away when another session opens"
    );
    let editor = window.expect_bounds("agent-session-title-editor");
    assert!(
        window
            .expect_bounds(&format!("agent-session-row-{}", ids[1]))
            .contains(&editor.center())
    );
    window.type_text("renamed two");
    window.press("enter");
    let rows = window.rows();
    assert!(
        rows.iter().any(|row| row == "  renamed two"),
        "the typed title is kept: {rows:?}"
    );
}

#[gpui::test]
async fn show_less_stays_when_its_only_hidden_session_is_selected(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let ids = add_finished(&mut window, 6);

    window.press("cmd-alt-;");
    for _ in 0..7 {
        window.press("down");
    }
    assert_eq!(window.selected_row().as_deref(), Some("  Show more"));
    window.press("enter");
    assert_eq!(
        window.selected_row().as_deref(),
        Some("  session 1"),
        "the cursor lands on the first newly shown row"
    );

    activate(&mut window, ids[4]);
    assert!(
        window.bounds("agent-project-show-less-/code/app").is_some(),
        "Show less does not vanish while its only hidden row is selected"
    );
    assert_eq!(window.selected_row().as_deref(), Some("  session 1"));
}

#[gpui::test]
async fn expanding_a_long_list_reveals_the_first_new_row(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let mut ids = Vec::new();
    for number in 1..=30 {
        ids.push(window.add("/code/app", &format!("session {number}")));
    }
    for index in 0..30 {
        window.finish_turn(index);
    }
    for id in &ids {
        activate(&mut window, *id);
    }

    window.press("cmd-alt-;");
    for _ in 0..7 {
        window.press("down");
    }
    assert_eq!(window.selected_row().as_deref(), Some("  Show more"));

    window.press("enter");
    assert_eq!(
        window.selected_row().as_deref(),
        Some("  session 25"),
        "the cursor lands on the first newly shown row"
    );
    let row = window.expect_bounds(&format!("agent-session-row-{}", ids[24]));
    let sidebar = window.expect_bounds("agents-window-sidebar");
    assert!(
        sidebar.contains(&row.center()),
        "the new row is in view: {row:?} in {sidebar:?}"
    );
    if let Some(sticky) = window.bounds("agents-sidebar-sticky-header") {
        assert!(
            row.top() >= sticky.bottom() - px(1.),
            "the new row is under the header: {row:?} under {sticky:?}"
        );
    }

    for _ in 0..25 {
        window.press("down");
    }
    assert_eq!(window.selected_row().as_deref(), Some("  Show less"));
    window.press("enter");
    assert_eq!(window.selected_row().as_deref(), Some("  Show more"));
    let toggle = window.expect_bounds("agent-project-show-more-/code/app");
    let sidebar = window.expect_bounds("agents-window-sidebar");
    assert!(
        sidebar.contains(&toggle.center()),
        "the folded row is in view: {toggle:?} in {sidebar:?}"
    );
    if let Some(sticky) = window.bounds("agents-sidebar-sticky-header") {
        assert!(
            toggle.top() >= sticky.bottom() - px(1.),
            "the folded row is under the header: {toggle:?} under {sticky:?}"
        );
    }
}

#[gpui::test]
async fn the_show_more_row_is_a_button_that_reports_whether_the_list_is_open(
    cx: &mut TestAppContext,
) {
    let mut window = TestWindow::new(cx);
    add_finished(&mut window, 7);

    assert_eq!(
        show_more_node(&mut window),
        Some(("Show more".to_string(), Some(false)))
    );
    window.click("agent-project-show-more-/code/app");
    assert_eq!(
        show_more_node(&mut window),
        Some(("Show less".to_string(), Some(true)))
    );
}
