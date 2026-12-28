#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1774 lines")
)]
use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};

use gpui::{
    Bounds, Modifiers, MouseButton, TestAppContext, UpdateGlobal as _, VisualTestContext, point,
    size,
};
use serde_json::{Value, json};
use workspace::{AgentActivity, AppState};

use super::*;
use crate::{
    AgentsWindow, NewAgentSession, SIDEBAR_WIDTH_SAVE_DELAY, ToggleReview,
    acp::{
        AgentCommand,
        tests::{FakeAgentHandle, FakeLauncher, method},
    },
    tests::window::{init, open},
    thread::StartOptions,
};

pub(crate) struct TestWindow {
    pub(crate) app_state: Arc<AppState>,
    pub(crate) view: Entity<AgentsWindow>,
    pub(crate) launcher: Arc<FakeLauncher>,
    pub(crate) cx: VisualTestContext,
}

pub(crate) fn scroll_list(sidebar: &Entity<AgentsSidebar>, distance: Pixels, cx: &mut App) {
    sidebar.update(cx, |sidebar, cx| {
        sidebar.list_state.scroll_by(distance);
        cx.notify();
    });
}

/// An agent that takes prompts and leaves them unanswered, so that its turns end when a test
/// says so.
pub(crate) fn silent_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| match method(message) {
            Some("initialize") => agent.respond(&message["id"], json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(&message["id"], json!({"sessionId": "s"})),
            _ => {}
        },
    ))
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

/// Answers the last prompt of a silent agent.
pub(crate) fn end_turn(agent: &FakeAgentHandle) {
    agent.respond(&last_prompt(agent), json!({"stopReason": "end_turn"}));
}

impl TestWindow {
    pub(crate) fn new(cx: &mut TestAppContext) -> Self {
        Self::open(init(cx), cx)
    }

    pub(crate) fn open(app_state: Arc<AppState>, cx: &mut TestAppContext) -> Self {
        Self::open_with(app_state, silent_agent(), cx)
    }

    pub(crate) fn open_with(
        app_state: Arc<AppState>,
        launcher: Arc<FakeLauncher>,
        cx: &mut TestAppContext,
    ) -> Self {
        let (view, cx) = open(
            app_state.clone(),
            vec![PathBuf::from("/code/app")],
            launcher.clone(),
            cx,
        );
        let mut this = Self {
            app_state,
            view,
            launcher,
            cx,
        };
        this.cx.simulate_resize(size(px(1200.), px(800.)));
        this.draw();
        this
    }

    pub(crate) fn draw(&mut self) {
        for _ in 0..2 {
            self.cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            self.cx.run_until_parked();
        }
    }

    pub(crate) fn add(&mut self, project: &str, prompt: &str) -> ThreadId {
        self.add_in(project, project, None, prompt)
    }

    pub(crate) fn add_in(
        &mut self,
        project: &str,
        directory: &str,
        branch: Option<&str>,
        prompt: &str,
    ) -> ThreadId {
        let id = self.view.update_in(&mut self.cx, |this, window, cx| {
            let thread = this.start_thread(
                StartOptions {
                    harness: Harness::KiroCli,
                    command: AgentCommand {
                        program: PathBuf::from("/bin/kiro-cli"),
                        arguments: vec!["acp".to_string()],
                        environment: Vec::new(),
                    },
                    directory: PathBuf::from(directory),
                    model: None,
                    effort: None,
                    mode: None,
                    client_version: "0.0.0".to_string(),
                },
                Some(prompt.to_string()),
                cx,
            );
            this.add_session(
                NewAgentSession {
                    harness: Harness::KiroCli,
                    project: PathBuf::from(project),
                    directory: PathBuf::from(directory),
                    branch: branch.map(|branch| branch.to_string().into()),
                    is_linked_worktree: branch.is_some(),
                    thread,
                },
                window,
                cx,
            );
            this.active_session.expect("the new session is active")
        });
        self.cx.run_until_parked();
        id
    }

    /// The `index`th agent that was started.
    fn agent(&self, index: usize) -> FakeAgentHandle {
        self.launcher
            .agents
            .lock()
            .get(index)
            .cloned()
            .expect("the agent was launched")
    }

    /// Ends the turn of the `index`th agent that was started.
    pub(crate) fn finish_turn(&mut self, index: usize) {
        end_turn(&self.agent(index));
        self.cx.run_until_parked();
    }

    /// Ends the turn of the `index`th agent that was started with an error.
    fn fail_turn(&mut self, index: usize) {
        let agent = self.agent(index);
        agent.fail(&last_prompt(&agent), "overloaded");
        self.cx.run_until_parked();
    }

    pub(crate) fn bounds(&mut self, selector: &str) -> Option<Bounds<Pixels>> {
        self.cx
            .debug_bounds_with_prefix(selector)
            .into_iter()
            .find(|(painted, _)| painted == selector)
            .map(|(_, bounds)| bounds)
    }

    pub(crate) fn expect_bounds(&mut self, selector: &str) -> Bounds<Pixels> {
        self.bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is painted"))
    }

    pub(crate) fn hover(&mut self, selector: &str) {
        self.draw();
        let position = self.expect_bounds(selector).center();
        self.cx
            .simulate_mouse_move(position, None, Modifiers::none());
        self.draw();
    }

    pub(crate) fn click(&mut self, selector: &str) {
        self.hover(selector);
        let position = self.expect_bounds(selector).center();
        self.cx.simulate_click(position, Modifiers::none());
        self.draw();
    }

    pub(crate) fn press(&mut self, keystrokes: &str) {
        self.cx.simulate_keystrokes(keystrokes);
        self.draw();
    }

    pub(crate) fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.draw();
    }

    pub(crate) fn type_text_in_prompt(&mut self, text: &str) {
        self.view.update_in(&mut self.cx, |this, window, cx| {
            window.focus(&this.prompt_editor.focus_handle(cx), cx)
        });
        self.type_text(text);
    }

    pub(crate) fn sidebar(&self) -> Entity<AgentsSidebar> {
        self.view
            .read_with(&self.cx, |this, _| this.sidebar.clone())
    }

    /// The list's rows as text: projects as they are, sessions indented.
    pub(crate) fn rows(&self) -> Vec<String> {
        self.sidebar().read_with(&self.cx, |sidebar, _| {
            sidebar
                .entries
                .iter()
                .map(|entry| match entry {
                    ListEntry::ProjectHeader(header) => header.label.to_string(),
                    ListEntry::Session(session) => format!("  {}", session.summary.title),
                })
                .collect()
        })
    }

    pub(crate) fn selected_row(&self) -> Option<String> {
        let index = self
            .sidebar()
            .read_with(&self.cx, |sidebar, _| sidebar.selected_index())?;
        self.rows().get(index).cloned()
    }

    pub(crate) fn active(&self) -> Option<ThreadId> {
        self.view.read_with(&self.cx, |this, _| this.active_session)
    }

    pub(crate) fn filter_text(&self) -> String {
        self.sidebar().read_with(&self.cx, |sidebar, cx| {
            sidebar.filter_editor.read(cx).text(cx)
        })
    }

    pub(crate) fn history_filter_is_focused(&mut self) -> bool {
        let sidebar = self.sidebar();
        self.cx.update(|window, cx| {
            let history = &sidebar.read(cx).history;
            history
                .as_ref()
                .is_some_and(|(history, _)| history.read(cx).filter_is_focused(window, cx))
        })
    }

    pub(crate) fn filter_is_focused(&mut self) -> bool {
        let sidebar = self.sidebar();
        self.cx.update(|window, cx| {
            sidebar
                .read(cx)
                .filter_editor
                .focus_handle(cx)
                .is_focused(window)
        })
    }

    pub(crate) fn render_count(&self) -> usize {
        self.sidebar()
            .read_with(&self.cx, |sidebar, _| sidebar.render_count)
    }

    pub(crate) fn sidebar_width(&mut self) -> Pixels {
        self.draw();
        self.expect_bounds("agents-window-sidebar").size.width
    }

    pub(crate) fn drag_sidebar_edge_to(&mut self, x: Pixels) {
        self.draw();
        let start = self.expect_bounds("agents-sidebar-resize-handle").center();
        self.cx
            .simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        for position in [start + point(px(8.), px(0.)), point(x, start.y)] {
            self.cx
                .simulate_mouse_move(position, MouseButton::Left, Modifiers::none());
        }
        self.cx
            .simulate_mouse_up(point(x, start.y), MouseButton::Left, Modifiers::none());
    }

    /// Reads a value once every write queued before the call has landed.
    pub(crate) fn stored(&mut self, key: &str) -> Option<String> {
        self.cx.run_until_parked();
        let store = self.cx.update(|_, cx| db::kvp::KeyValueStore::global(cx));
        futures::executor::block_on(
            store.write_kvp("agents_sidebar_test_barrier".into(), String::new()),
        )
        .expect("the barrier is written");
        store.read_kvp(key).expect("the store is readable")
    }
}

#[gpui::test]
async fn the_focus_ring_of_a_search_field_fades_in_and_typing_does_not_wait(
    cx: &mut TestAppContext,
) {
    use theme::ActiveTheme as _;

    let mut window = TestWindow::new(cx);
    window.add("/code/app", "one");
    window.cx.update(|_, cx| {
        ui::enable_surface_motion(true, cx);
        // The smooth caret runs on the real clock and would ask for frames after typing.
        settings::SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings
                    .editor
                    .cursor_animation
                    .get_or_insert_default()
                    .enabled = Some(false);
            });
        });
    });

    window.press("cmd-shift-h");
    let focused = window.cx.update(|_, cx| cx.theme().colors().border_focused);
    ui::assert_outline_fades_in_among_real_time_animations(&mut window.cx, focused);
    window.type_text("one");
    window.draw();
    ui::assert_stands_still(&mut window.cx);
}

#[gpui::test]
async fn a_click_on_a_row_opens_its_session(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "first");
    let second = window.add("/code/app", "second");
    assert_eq!(window.active(), Some(second));

    window.click(&format!("agent-session-row-{first}"));
    assert_eq!(window.active(), Some(first));
}

#[gpui::test]
async fn the_shown_session_is_marked_with_and_without_transparency(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    // A new row fades in, which would tint its fill.
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    let first = window.add("/code/app", "one");
    let second = window.add("/code/app", "two");
    let mut marks = Vec::new();
    for reduce_transparency in [false, true] {
        window.cx.set_reduce_transparency(reduce_transparency);
        window.draw();
        let mark = window.cx.update(|_, cx| row_fills(cx).open);
        for (id, is_marked) in [(first, false), (second, true)] {
            let row = window.expect_bounds(&format!("agent-session-row-{id}"));
            let fills = window.cx.update(|window, _| {
                let center = row.center().scale(window.scale_factor());
                window
                    .painted_quads()
                    .into_iter()
                    .filter(|quad| quad.bounds.contains(&center))
                    .filter_map(|quad| quad.background.as_solid())
                    .collect::<Vec<_>>()
            });
            assert_eq!(fills.contains(&mark), is_marked, "{fills:?}");
        }
        marks.push(mark);
    }
    assert!(marks[0].a < 1., "the picture shows through the row");
    assert_eq!(marks[1].a, 1.);
}

#[gpui::test]
async fn hovering_a_working_row_offers_stop_and_an_idle_one_archive(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let id = window.add("/code/app", "work");
    let row = format!("agent-session-row-{id}");
    let stop = format!("agent-session-stop-{id}");
    let archive = format!("agent-session-archive-{id}");
    window.draw();
    assert_eq!(window.bounds(&stop), None, "actions wait for the pointer");

    window.hover(&row);
    assert_eq!(window.bounds(&archive), None);
    window.click(&stop);
    assert!(
        window
            .launcher
            .agent()
            .received
            .lock()
            .iter()
            .any(|message| method(message) == Some("session/cancel")),
        "Stop cancels the turn"
    );
    assert_eq!(window.rows(), ["app", "  work"], "Stop keeps the session");

    window.finish_turn(0);
    window.hover(&row);
    assert_eq!(window.bounds(&stop), None);
    window.click(&archive);
    assert!(!window.cx.has_pending_prompt(), "no turn runs any more");
    assert_eq!(window.rows(), Vec::<String>::new());
    assert_eq!(window.active(), None);
    assert!(window.bounds("agents-sidebar-empty").is_some());
}

#[gpui::test]
async fn resting_on_a_row_shows_its_whole_title(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let prompt = "explain how the renderer batches glyphs across every window and keeps every word of the title";
    let id = window.add("/code/app", prompt);
    window.sidebar().read_with(&window.cx, |sidebar, _| {
        assert_eq!(
            sidebar.summary(id).expect("summarised").title.as_ref(),
            prompt
        );
    });
    window.hover(&format!("agent-session-row-{id}"));
    window
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(2));
    window.cx.run_until_parked();
    window.draw();
    let tooltip = window.expect_bounds("thread-item-tooltip");
    let row = window.expect_bounds(&format!("agent-session-row-{id}"));
    assert!(
        tooltip.size.width > row.size.width,
        "the tooltip does not cut the title: {tooltip:?}, {row:?}"
    );
}

#[gpui::test]
async fn a_click_on_a_row_action_does_not_open_the_row(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "first");
    let second = window.add("/code/app", "second");
    window.hover(&format!("agent-session-row-{first}"));
    window.click(&format!("agent-session-stop-{first}"));
    assert_eq!(window.active(), Some(second));
}

#[gpui::test]
async fn archiving_moves_to_the_nearest_session_of_the_project(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let other = window.add("/code/lib", "other");
    let oldest = window.add("/code/app", "oldest");
    let middle = window.add("/code/app", "middle");
    let newest = window.add("/code/app", "newest");
    assert_eq!(
        window.rows(),
        ["lib", "  other", "app", "  newest", "  middle", "  oldest"]
    );

    let close_active = |window: &mut TestWindow| {
        window.press("cmd-w");
        window.cx.simulate_prompt_answer("Stop Agent");
        window.cx.run_until_parked();
        window.active()
    };
    window.click(&format!("agent-session-row-{middle}"));
    assert_eq!(close_active(&mut window), Some(oldest), "the one below");
    assert_eq!(close_active(&mut window), Some(newest), "the one above");
    assert_eq!(close_active(&mut window), Some(other), "another project");
    assert_eq!(close_active(&mut window), None);
}

#[gpui::test]
async fn the_plus_of_a_project_starts_a_session_there(cx: &mut TestAppContext) {
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree("/code", json!({"app": {}, "lib": {}}))
        .await;
    let mut window = TestWindow::open(app_state, cx);
    window.add("/code/lib", "library");
    window.add("/code/app", "application");
    window.hover("agent-project-/code/lib");
    window.click("agent-project-new-/code/lib");

    assert_eq!(window.active(), None);
    window.view.read_with(&window.cx, |this, _| {
        assert_eq!(this.selected_folder, Some(PathBuf::from("/code/lib")));
    });
    assert_eq!(
        window.rows(),
        ["lib", "  library", "app", "  application"],
        "the click does not collapse the project"
    );
}

#[gpui::test]
async fn the_plus_of_the_sidebar_opens_the_start_page(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "work");
    window.click("new-agent-session");
    assert_eq!(window.active(), None);
}

#[gpui::test]
async fn a_click_on_a_project_folds_its_sessions(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let id = window.add("/code/app", "work");
    window.click("agent-project-/code/app");
    assert_eq!(window.rows(), ["app"]);
    assert_eq!(window.bounds(&format!("agent-session-row-{id}")), None);
    window.click("agent-project-/code/app");
    assert_eq!(window.rows(), ["app", "  work"]);
}

/// The marks painted beside the name of a folded project.
pub(crate) fn project_marks(window: &mut TestWindow, project: &str) -> Vec<&'static str> {
    window.draw();
    ["waiting", "failed", "running", "finished"]
        .into_iter()
        .filter(|mark| {
            window
                .bounds(&format!("agent-project-{mark}-{project}"))
                .is_some()
        })
        .collect()
}

#[gpui::test]
async fn a_folded_project_shows_that_a_session_waits_while_another_works(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "first");
    window.add("/code/app", "second");
    assert_eq!(project_marks(&mut window, "/code/app"), [""; 0]);
    window.click("agent-project-/code/app");
    assert_eq!(project_marks(&mut window, "/code/app"), ["running"]);

    window.agent(0).ask(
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
    window.cx.run_until_parked();
    assert_eq!(project_marks(&mut window, "/code/app"), ["waiting"]);
}

#[gpui::test]
async fn a_folded_project_shows_that_a_session_failed(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "first");
    window.add("/code/app", "second");
    window.add("/code/lib", "elsewhere");
    window.click("agent-project-/code/app");

    window.fail_turn(0);
    assert_eq!(
        project_marks(&mut window, "/code/app"),
        ["failed"],
        "though the other session still works"
    );
    window.finish_turn(1);
    assert_eq!(project_marks(&mut window, "/code/app"), ["failed"]);
}

#[gpui::test]
async fn a_folded_project_shows_that_a_session_finished(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "first");
    window.add("/code/lib", "elsewhere");
    window.click("agent-project-/code/app");
    window.finish_turn(0);
    assert_eq!(project_marks(&mut window, "/code/app"), ["finished"]);
}

fn focus_composer(window: &mut TestWindow) {
    window.view.update_in(&mut window.cx, |this, window, cx| {
        window.focus(&this.focus_handle(cx), cx)
    });
    window.draw();
}

#[gpui::test]
async fn renaming_from_the_composer_brings_the_row_into_the_list(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let id = window.add("/code/app", "work");
    let row = format!("agent-session-row-{id}");

    window.click("agent-project-/code/app");
    assert_eq!(window.rows(), ["app"]);
    focus_composer(&mut window);
    window.press("f2");
    assert_eq!(window.rows(), ["app", "  work"]);
    let editor = window.expect_bounds("agent-session-title-editor");
    assert!(window.expect_bounds(&row).contains(&editor.center()));
    window.press("escape");

    window.press("cmd-alt-;");
    window.type_text("nothing like it");
    assert_eq!(window.rows(), Vec::<String>::new());
    focus_composer(&mut window);
    window.press("f2");
    assert_eq!(window.filter_text(), "");
    let editor = window.expect_bounds("agent-session-title-editor");
    assert!(window.expect_bounds(&row).contains(&editor.center()));
}

#[gpui::test]
async fn renaming_from_the_composer_leaves_the_history(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "work");
    window.click("toggle-agents-history");
    assert!(window.bounds("agents-history").is_some());

    focus_composer(&mut window);
    window.press("f2");
    assert_eq!(window.bounds("agents-history"), None);
    window.type_text("renamed");
    window.press("enter");
    assert_eq!(window.rows(), ["app", "  renamed"]);
}

#[gpui::test]
async fn renaming_scrolls_to_a_row_far_down_a_folded_project(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let oldest = window.add("/code/app", "oldest");
    for index in 0..30 {
        window.add("/code/app", &format!("newer {index}"));
    }
    window.draw();
    window.click("agent-project-/code/app");
    window.view.update_in(&mut window.cx, |this, window, cx| {
        this.activate_session(Some(oldest), window, cx)
    });
    window.draw();

    window.press("f2");
    let editor = window.expect_bounds("agent-session-title-editor");
    assert!(
        window
            .expect_bounds("agents-window-sidebar")
            .contains(&editor.center())
    );
}

#[gpui::test]
async fn the_shown_session_is_in_view_past_rows_never_drawn(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let sessions = (0..100)
        .map(|index| window.add("/code/app", &format!("session {index}")))
        .collect::<Vec<_>>();
    window.draw();
    // Its rows come back as new ones, of which only the first are drawn.
    window.click("agent-project-/code/app");
    window.click("agent-project-/code/app");

    // The newest is on top: one at the end of the list, and one above it.
    for index in [0, 40] {
        let id = sessions[index];
        window.view.update_in(&mut window.cx, |this, window, cx| {
            this.activate_session(Some(id), window, cx)
        });
        window.draw();
        let row = window.expect_bounds(&format!("agent-session-row-{id}"));
        let sidebar = window.expect_bounds("agents-window-sidebar");
        assert!(
            sidebar.contains(&row.center()),
            "session {index} is at {row:?} in {sidebar:?}"
        );
    }
}

#[gpui::test]
async fn a_new_session_that_is_in_view_does_not_scroll_the_list(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    for index in 0..5 {
        window.add("/code/app", &format!("application {index}"));
    }
    for index in 0..40 {
        window.add("/code/lib", &format!("library {index}"));
    }
    window.draw();
    let header = window.expect_bounds("agent-project-/code/lib");

    let id = window.add("/code/lib", "one more");
    window.draw();

    let row = window.expect_bounds(&format!("agent-session-row-{id}"));
    let sidebar = window.expect_bounds("agents-window-sidebar");
    assert!(sidebar.contains(&row.center()), "the row is at {row:?}");
    assert_eq!(window.expect_bounds("agent-project-/code/lib"), header);
}

#[gpui::test]
async fn renaming_from_the_composer_names_the_shown_session(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "one");
    window.add("/code/app", "two");
    window.press("cmd-alt-; down down down");
    assert_eq!(window.selected_row().as_deref(), Some("  one"));

    focus_composer(&mut window);
    window.press("f2");
    window.type_text("renamed");
    window.press("enter");
    assert_eq!(window.rows(), ["app", "  renamed", "  one"]);
}

#[gpui::test]
async fn a_double_click_in_the_search_selects_a_word(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "one more");
    window.press("cmd-alt-;");
    window.type_text("one more");
    let text = window
        .sidebar()
        .read_with(&window.cx, |sidebar, cx| {
            sidebar.filter_editor.read(cx).last_bounds().copied()
        })
        .expect("the search is drawn");
    let position = point(text.left() + px(4.), text.center().y);
    for click_count in [1, 2] {
        window.cx.simulate_event(gpui::MouseDownEvent {
            position,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
            first_mouse: false,
        });
        window.cx.simulate_event(gpui::MouseUpEvent {
            position,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
        });
    }
    window.draw();
    window.type_text("two");
    assert_eq!(window.filter_text(), "two more");
}

#[gpui::test]
async fn projects_of_the_same_name_are_told_apart(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/work/app", "one");
    window.add("/home/app", "two");
    assert_eq!(window.rows(), ["work/app", "  one", "home/app", "  two"]);
}

#[gpui::test]
async fn the_filter_matches_titles_projects_and_worktrees(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/lib", "Fix the parser");
    window.add("/code/app", "Draw icons");
    window.add_in(
        "/code/app",
        "/trees/quiet-otter",
        Some("agent/login"),
        "Rename things",
    );

    window.press("cmd-alt-;");
    window.type_text("PARS");
    assert_eq!(window.rows(), ["lib", "  Fix the parser"]);
    assert_eq!(
        window.selected_row().as_deref(),
        Some("  Fix the parser"),
        "the first match is ready to open"
    );

    window.click("CLOSE_BUTTON-clear-session-filter");
    assert_eq!(window.filter_text(), "");
    assert_eq!(window.rows().len(), 5);
    assert!(window.filter_is_focused());

    for (query, rows) in [
        ("app", vec!["app", "  Rename things", "  Draw icons"]),
        ("otter", vec!["app", "  Rename things"]),
        ("login", vec!["app", "  Rename things"]),
    ] {
        window.type_text(query);
        assert_eq!(window.rows(), rows, "searching for {query}");
        window.press("escape");
        assert_eq!(window.filter_text(), "");
    }

    window.type_text("nothing like it");
    assert_eq!(window.rows(), Vec::<String>::new());
    assert!(window.bounds("agents-sidebar-no-results").is_some());
    assert_eq!(window.bounds("agents-sidebar-empty"), None);
}

#[gpui::test]
async fn the_filter_finds_sessions_of_a_folded_project(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "hidden work");
    window.click("agent-project-/code/app");
    window.press("cmd-alt-;");
    window.type_text("hidden");
    assert_eq!(window.rows(), ["app", "  hidden work"]);
    window.press("escape");
    assert_eq!(window.rows(), ["app"], "the project stays folded");
}

#[gpui::test]
async fn enter_in_the_filter_opens_the_first_match(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "alpha");
    window.add("/code/app", "beta");
    window.press("cmd-alt-;");
    window.type_text("alp");
    window.press("enter");
    assert_eq!(window.active(), Some(first));
}

#[gpui::test]
async fn cmd_enter_in_the_filter_starts_no_session(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let id = window.add("/code/app", "alpha");
    window.click("new-agent-session");
    window.view.update_in(&mut window.cx, |this, window, cx| {
        this.prompt_editor
            .update(cx, |editor, cx| editor.set_text("a draft", window, cx));
    });
    window.press("cmd-alt-;");
    window.type_text("alp");
    window.press("cmd-enter");
    assert_eq!(window.active(), Some(id), "it opens the match instead");
    assert_eq!(window.launcher.agents.lock().len(), 1);
    window.view.read_with(&window.cx, |this, cx| {
        assert!(!this.starting);
        assert_eq!(this.prompt_editor.read(cx).text(cx), "a draft");
    });
}

#[gpui::test]
async fn the_arrow_keys_walk_the_list(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "one");
    window.add("/code/app", "two");
    window.press("cmd-alt-;");
    assert!(window.filter_is_focused());

    let mut visited = Vec::new();
    for _ in 0..4 {
        window.press("down");
        visited.extend(window.selected_row());
    }
    assert_eq!(visited, ["app", "  two", "  one", "app"], "down wraps");
    assert!(!window.filter_is_focused());

    window.press("up");
    assert!(window.filter_is_focused(), "up from the top is the search");
    window.press("up");
    assert_eq!(window.selected_row().as_deref(), Some("  one"));
    window.press("home");
    assert_eq!(window.selected_row().as_deref(), Some("app"));
    window.press("end");
    assert_eq!(window.selected_row().as_deref(), Some("  one"));
    window.press("enter");
    assert_eq!(window.active(), Some(first));
}

#[gpui::test]
async fn space_opens_the_selected_row_and_types_in_the_filter(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "one more");
    window.add("/code/app", "two");
    window.press("cmd-alt-;");
    window.type_text("one m");
    assert_eq!(window.filter_text(), "one m");
    window.press("escape");
    window.press("down down down space");
    assert_eq!(window.active(), Some(first));
}

#[gpui::test]
async fn left_and_right_fold_and_unfold(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "work");
    window.press("cmd-alt-; down down");
    assert_eq!(window.selected_row().as_deref(), Some("  work"));
    window.press("left");
    assert_eq!(window.rows(), ["app"]);
    assert_eq!(window.selected_row().as_deref(), Some("app"));
    window.press("right");
    assert_eq!(window.rows(), ["app", "  work"]);
    window.press("right");
    assert_eq!(window.selected_row().as_deref(), Some("  work"));
}

#[gpui::test]
async fn escape_moves_between_the_list_and_the_search(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "work");
    window.press("cmd-alt-;");
    window.press("escape");
    assert!(!window.filter_is_focused());
    assert_eq!(window.selected_row().as_deref(), Some("  work"));
    window.press("cmd-f");
    assert!(window.filter_is_focused());
    window.press("escape escape");
    assert!(window.filter_is_focused());
}

#[gpui::test]
async fn shift_backspace_archives_the_selected_session(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "one");
    let second = window.add("/code/app", "two");
    window.press("cmd-alt-; down down down");
    assert_eq!(window.selected_row().as_deref(), Some("  one"));
    window.press("shift-backspace");
    window.cx.simulate_prompt_answer("Stop Agent");
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(window.rows(), ["app", "  two"]);
    assert_eq!(window.active(), Some(second));
    assert_eq!(
        window.selected_row().as_deref(),
        Some("  two"),
        "the selection moves to a row that is there"
    );
}

fn activity(window: &TestWindow, id: ThreadId) -> Option<ui::ActivityIndicatorKind> {
    window.sidebar().read_with(&window.cx, |sidebar, _| {
        sidebar.summary(id).and_then(|session| session.activity)
    })
}

pub(crate) fn bring_window_to_front(window: &mut TestWindow) {
    window.cx.update(|window, _| window.activate_window());
    window.draw();
}

#[gpui::test]
async fn a_turn_the_user_watches_leaves_no_mark(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    bring_window_to_front(&mut window);
    let first = window.add("/code/app", "first");
    let second = window.add("/code/app", "second");

    window.finish_turn(1);
    assert_eq!(activity(&window, second), None);

    window.finish_turn(0);
    assert_eq!(
        activity(&window, first),
        Some(ui::ActivityIndicatorKind::Completed),
        "that session is not shown"
    );
}

#[gpui::test]
async fn a_turn_that_ends_unwatched_is_marked_until_the_user_is_back(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    bring_window_to_front(&mut window);
    let id = window.add("/code/app", "first");

    window.cx.deactivate_window();
    window.finish_turn(0);
    assert_eq!(
        activity(&window, id),
        Some(ui::ActivityIndicatorKind::Completed)
    );
    bring_window_to_front(&mut window);
    assert_eq!(activity(&window, id), None);

    window.type_text("again");
    window.press("enter");
    window
        .cx
        .simulate_visibility_change(gpui::WindowVisibility::Hidden);
    window.finish_turn(0);
    assert_eq!(
        activity(&window, id),
        Some(ui::ActivityIndicatorKind::Completed)
    );
    window
        .cx
        .simulate_visibility_change(gpui::WindowVisibility::Visible);
    window.draw();
    assert_eq!(activity(&window, id), None);
}

#[gpui::test]
async fn a_turn_that_fails_unwatched_is_marked_as_failed(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    bring_window_to_front(&mut window);
    let first = window.add("/code/app", "first");
    let second = window.add("/code/app", "second");

    window.fail_turn(0);
    window.draw();
    assert_eq!(
        activity(&window, first),
        Some(ui::ActivityIndicatorKind::Failed),
        "that session is not shown"
    );
    window.expect_bounds(&format!("agent-session-failed-{first}"));
    assert_eq!(
        window.bounds(&format!("agent-session-completed-{first}")),
        None
    );
    window.click("hide-agents-sidebar");
    window.view.read_with(&window.cx, |this, _| {
        assert!(
            this.hidden_sidebar_wants_attention,
            "a turn failed out of sight"
        );
    });
    window.click("show-agents-sidebar");

    window.click(&format!("agent-session-row-{first}"));
    assert_eq!(activity(&window, first), None, "the user has seen it");
    let status = |window: &TestWindow, id| {
        window.sidebar().read_with(&window.cx, |sidebar, _| {
            sidebar.summary(id).map(|session| session.status)
        })
    };
    assert_eq!(
        status(&window, first),
        Some(AgentThreadStatus::Error),
        "the row still says how the last turn ended"
    );

    window.click(&format!("agent-session-row-{second}"));
    window.fail_turn(1);
    assert_eq!(activity(&window, second), None, "the user watched it fail");
    assert_eq!(status(&window, second), Some(AgentThreadStatus::Error));
}

#[gpui::test]
async fn going_through_sessions_with_no_mark_redraws_no_title_bar(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    bring_window_to_front(&mut window);
    let first = window.add("/code/app", "first");
    let second = window.add("/code/app", "second");
    let changes = Rc::new(Cell::new(0));
    // The title bars of the code windows redraw with each change of the activity.
    let _subscription = window.cx.update(|_, cx| {
        let changes = changes.clone();
        cx.observe_global::<AgentActivity>(move |_| changes.set(changes.get() + 1))
    });

    window.click(&format!("agent-session-row-{first}"));
    assert_eq!(window.active(), Some(first));
    window.cx.deactivate_window();
    bring_window_to_front(&mut window);
    assert_eq!(changes.get(), 0);

    window.finish_turn(1);
    assert_eq!(
        activity(&window, second),
        Some(ui::ActivityIndicatorKind::Completed)
    );
    changes.set(0);
    window.click(&format!("agent-session-row-{second}"));
    assert_eq!(activity(&window, second), None);
    assert_eq!(changes.get(), 1);
}

#[gpui::test]
async fn the_sidebar_hides_and_comes_back(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "first");
    let second = window.add("/code/app", "second");
    window.click("hide-agents-sidebar");
    assert_eq!(window.bounds("agents-window-sidebar"), None);
    assert!(window.stored(crate::SIDEBAR_HIDDEN_KEY).is_some());
    let title_row = window.expect_bounds("agents-title-row");
    let button = window.expect_bounds("show-agents-sidebar");
    assert!(title_row.contains(&button.center()));
    window.view.read_with(&window.cx, |this, _| {
        assert!(!this.hidden_sidebar_wants_attention);
    });

    window.finish_turn(0);
    window.view.read_with(&window.cx, |this, _| {
        assert!(
            this.hidden_sidebar_wants_attention,
            "a session finished out of sight"
        );
    });

    window.click("show-agents-sidebar");
    assert!(window.bounds("agents-window-sidebar").is_some());
    assert_eq!(window.stored(crate::SIDEBAR_HIDDEN_KEY), None);
    assert_eq!(window.active(), Some(second));

    window.press("cmd-alt-j");
    assert_eq!(window.bounds("agents-window-sidebar"), None);
    window.click("show-agents-sidebar");
    window.press("cmd-alt-j");
    window.press("cmd-alt-;");
    assert!(
        window.bounds("agents-window-sidebar").is_some(),
        "searching brings the sidebar back"
    );
    window.type_text("fir");
    assert_eq!(window.filter_text(), "fir");
    window.press("cmd-alt-j");
    window.type_text("x");
    assert_eq!(window.filter_text(), "fir", "a hidden search takes no keys");
}

#[gpui::test]
async fn a_hidden_sidebar_tells_of_an_agent_that_failed(cx: &mut TestAppContext) {
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") if message["params"]["cwd"] == "/code/broken" => {
                agent.fail(id, "the folder cannot be read")
            }
            Some("session/new") => agent.respond(id, json!({"sessionId": "s"})),
            _ => {}
        }
    }));
    let mut window = TestWindow::open_with(init(cx), launcher, cx);
    let failed = window.add("/code/broken", "first");
    window.add("/code/app", "second");
    assert_eq!(
        activity(&window, failed),
        Some(ui::ActivityIndicatorKind::Failed)
    );
    window.click("hide-agents-sidebar");
    window.view.read_with(&window.cx, |this, _| {
        assert!(this.hidden_sidebar_wants_attention);
    });
}

#[gpui::test]
async fn the_start_page_offers_a_hidden_sidebar(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.click("hide-agents-sidebar");
    window.click("show-agents-sidebar");
    assert!(window.bounds("agents-window-sidebar").is_some());
}

#[gpui::test]
async fn dragging_the_edge_resizes_the_sidebar(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    assert_eq!(window.sidebar_width(), px(252.));
    window.drag_sidebar_edge_to(px(320.));
    let metrics = window.cx.update(|_, cx| ui::IslandMetrics::current(cx));
    let gap = metrics.column_gap;
    assert_eq!(window.sidebar_width(), px(320.) - gap);

    window.drag_sidebar_edge_to(px(20.));
    assert_eq!(window.sidebar_width(), px(200.), "the narrowest");
    window.drag_sidebar_edge_to(px(900.));
    assert_eq!(window.sidebar_width(), px(480.), "the widest");
    window.cx.simulate_resize(size(px(700.), px(800.)));
    assert_eq!(
        window.sidebar_width(),
        px(700.) - gap * 2. - metrics.gap - px(360.),
        "a narrow window keeps room for the session"
    );
}

#[gpui::test]
async fn the_width_outlives_the_window_until_it_is_reset(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.drag_sidebar_edge_to(px(324.));
    let width = window.sidebar_width();
    assert_eq!(window.stored(crate::SIDEBAR_WIDTH_KEY), None, "it waits");
    window.cx.executor().advance_clock(SIDEBAR_WIDTH_SAVE_DELAY);
    assert_eq!(
        window.stored(crate::SIDEBAR_WIDTH_KEY),
        Some(width.as_f32().to_string())
    );

    let mut restarted = TestWindow::open(window.app_state.clone(), cx);
    assert_eq!(restarted.sidebar_width(), width);

    let edge = restarted
        .expect_bounds("agents-sidebar-resize-handle")
        .center();
    for click_count in [1, 2] {
        restarted.cx.simulate_event(gpui::MouseDownEvent {
            position: edge,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
            first_mouse: false,
        });
        restarted.cx.simulate_event(gpui::MouseUpEvent {
            position: edge,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
        });
    }
    assert_eq!(restarted.sidebar_width(), px(252.));
    restarted
        .cx
        .executor()
        .advance_clock(SIDEBAR_WIDTH_SAVE_DELAY);
    assert_eq!(restarted.stored(crate::SIDEBAR_WIDTH_KEY), None);
}

#[gpui::test]
async fn a_status_or_title_change_moves_no_row(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "first");
    let second = window.add("/code/app", "second");
    window.draw();
    let rows = [first, second].map(|id| format!("agent-session-row-{id}"));
    let before = rows.clone().map(|row| window.expect_bounds(&row));
    window.finish_turn(0);
    window.launcher.agents.lock()[1].update(
        "s",
        json!({"sessionUpdate": "session_info_update", "title": "a much longer title than before, longer than the sidebar is wide"}),
    );
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(rows.map(|row| window.expect_bounds(&row)), before);
}

#[gpui::test]
async fn restoring_collapsed_projects_rebuilds_the_list_only_when_one_changes(
    cx: &mut TestAppContext,
) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "first");
    window.draw();
    let sidebar = window.sidebar();
    let rebuilds =
        |cx: &mut VisualTestContext| sidebar.read_with(cx, |sidebar, _| sidebar.rebuilds);
    let before = rebuilds(&mut window.cx);
    sidebar.update(&mut window.cx, |sidebar, cx| {
        sidebar.restore_collapsed_projects(&[], cx)
    });
    assert_eq!(
        rebuilds(&mut window.cx),
        before,
        "nothing was collapsed, so the list stays as it is"
    );
    sidebar.update(&mut window.cx, |sidebar, cx| {
        sidebar.restore_collapsed_projects(&[PathBuf::from("/code/app")], cx)
    });
    assert_eq!(
        rebuilds(&mut window.cx),
        before + 1,
        "a project that folds rebuilds the list"
    );
    sidebar.update(&mut window.cx, |sidebar, cx| {
        sidebar.restore_collapsed_projects(&[PathBuf::from("/code/app")], cx)
    });
    assert_eq!(
        rebuilds(&mut window.cx),
        before + 1,
        "a project that is already collapsed changes nothing"
    );
}

#[gpui::test]
async fn a_scrolled_project_keeps_its_header_in_view(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.cx.simulate_resize(size(px(1200.), px(300.)));
    let ids = (0..12)
        .map(|index| window.add("/code/app", &format!("session {index}")))
        .collect::<Vec<_>>();
    window.draw();
    assert_eq!(window.bounds("agents-sidebar-sticky-header"), None);

    let last = ids.first().expect("there are sessions");
    window.press("cmd-alt-; down up up");
    window.press("enter");
    assert_eq!(window.active(), Some(*last));
    let header = window.expect_bounds("agents-sidebar-sticky-header");
    let row = window.expect_bounds(&format!("agent-session-row-{last}"));
    let sidebar = window.expect_bounds("agents-window-sidebar");
    assert!(row.bottom() <= sidebar.bottom());
    assert!(row.top() >= header.bottom());

    // Coming back up, the selected row stops below the header instead of under it.
    window.press("cmd-alt-; up");
    for _ in 0..8 {
        window.press("up");
    }
    let selected = window
        .sidebar()
        .read_with(&window.cx, |sidebar, _| sidebar.selection.clone());
    let Some(EntryId::Session(selected)) = selected else {
        panic!("a session is selected");
    };
    let row = window.expect_bounds(&format!("agent-session-row-{selected}"));
    let header = window.expect_bounds("agents-sidebar-sticky-header");
    assert!(
        row.top() >= header.bottom() - px(1.),
        "{row:?} is under {header:?}"
    );

    window.click("sticky-agent-project-/code/app");
    assert_eq!(window.rows(), ["app"], "the sticky header folds too");
}

/// How often the sidebar, the content, the transcript, the composer and the title row were drawn.
fn render_counts(window: &TestWindow) -> [usize; 5] {
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("a session is shown");
        let view = session.view.read(cx);
        [
            this.sidebar.read(cx).render_count,
            this.content.read(cx).render_count,
            view.timeline.read(cx).renders,
            view.composer_area.read(cx).renders,
            this.title_row.read(cx).render_count,
        ]
    })
}

pub(crate) fn keep_caret_still(window: &mut TestWindow) {
    window.cx.update(|_, cx| {
        settings::SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| settings.editor.cursor_blink = Some(false))
        })
    });
}

pub(crate) fn let_time_pass(window: &mut TestWindow, seconds: u64) {
    for _ in 0..seconds * 10 {
        window
            .cx
            .executor()
            .advance_clock(Duration::from_millis(100));
        window.cx.run_until_parked();
    }
}

#[gpui::test]
async fn a_window_with_no_working_agent_draws_nothing(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    bring_window_to_front(&mut window);
    window.add("/code/app", "first");
    window.add("/code/lib", "second");
    window.finish_turn(0);
    window.finish_turn(1);
    keep_caret_still(&mut window);
    // The rows and cards that are new come in, the scrollbars hide.
    let_time_pass(&mut window, 5);

    let before = render_counts(&window);
    let_time_pass(&mut window, 20);
    assert_eq!(render_counts(&window), before);
}

#[gpui::test]
async fn a_session_out_of_sight_draws_only_its_row(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    keep_caret_still(&mut window);
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    window.add("/code/app", "works");
    window.add("/code/app", "is shown");
    window.finish_turn(1);
    let_time_pass(&mut window, 5);
    let agent = window.launcher.agents.lock()[0].clone();

    let before = render_counts(&window);
    for index in 0..20 {
        agent.update(
            "s",
            json!({"sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": format!("line {index}\n")}}),
        );
        let_time_pass(&mut window, 1);
    }
    assert_eq!(render_counts(&window), before);
}

#[gpui::test]
async fn a_session_out_of_sight_editing_files_draws_only_its_row(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    keep_caret_still(&mut window);
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    window.add("/code/app", "works");
    window.add("/code/app", "is shown");
    window.finish_turn(1);
    let_time_pass(&mut window, 5);
    let agent = window.launcher.agents.lock()[0].clone();
    let shown = |window: &TestWindow| {
        // What is around the conversation is laid out again with the sidebar, which has news.
        let [_, _, timeline, composer, title] = render_counts(window);
        (timeline, composer, title)
    };
    let before = shown(&window);
    for index in 0..20 {
        agent.update(
            "s",
            json!({"sessionUpdate": "tool_call",
                "toolCallId": format!("edit-{index}"), "title": "Edit", "kind": "edit",
                "status": "completed",
                "content": [{"type": "diff", "path": "/code/app/a.rs",
                    "oldText": "a\n", "newText": format!("b{index}\n")}]}),
        );
        window.cx.run_until_parked();
    }
    assert_eq!(
        shown(&window),
        before,
        "an out-of-sight session's edits do not redraw the shown window"
    );
}

#[gpui::test]
async fn the_title_row_is_drawn_again_only_when_it_changes(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    keep_caret_still(&mut window);
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    window.add("/code/app", "is shown");
    let agent = window.launcher.agents.lock()[0].clone();
    let write = |text: &str| {
        agent.update(
            "s",
            json!({"sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": text}}),
        )
    };
    write("start\n");
    window.cx.simulate_input("a");
    let_time_pass(&mut window, 5);

    let [_, _, transcript, composer, title] = render_counts(&window);
    for _ in 0..5 {
        write("line\n");
        window.cx.run_until_parked();
        window.cx.simulate_input("a");
        window.cx.run_until_parked();
    }
    let [_, _, transcript_after, composer_after, title_after] = render_counts(&window);
    assert!(transcript_after >= transcript + 5);
    assert!(composer_after >= composer + 5);
    assert_eq!(title_after, title);

    let review = window.expect_bounds("toggle-review");
    agent.update(
        "s",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit",
            "kind": "edit", "status": "completed",
            "content": [{"type": "diff", "path": "/code/app/a.rs",
                "oldText": "a", "newText": "b"}]}),
    );
    window.cx.run_until_parked();
    let [_, _, _, _, title_changed] = render_counts(&window);
    assert!(title_changed > title);
    assert!(window.expect_bounds("toggle-review").size.width > review.size.width);
}

#[gpui::test]
async fn a_closed_session_leaves_nothing_in_memory(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let kept = window.add("/code/app", "stays");
    let closed = window.add("/code/app", "goes");
    window.launcher.agent().update(
        "s",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit",
            "kind": "edit", "status": "completed", "content": [{"type": "diff",
                "path": "/code/app/main.rs", "oldText": "a\n", "newText": "b\n"}]}),
    );
    window.launcher.agent().update(
        "s",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Done, see `main.rs`."}}),
    );
    window.finish_turn(1);
    window.view.update_in(&mut window.cx, |this, window, cx| {
        let view = this
            .active_session()
            .expect("a session is shown")
            .view
            .clone();
        view.update(cx, |view, cx| view.toggle_review(&ToggleReview, window, cx));
    });
    let_time_pass(&mut window, 2);
    window.draw();
    let entities = window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("a session is shown");
        assert_eq!(session.id, closed);
        let view = session.view.read(cx);
        [
            (
                "thread",
                gpui::AnyWeakEntity::from(session.thread.downgrade()),
            ),
            ("view", gpui::AnyWeakEntity::from(session.view.downgrade())),
            (
                "timeline",
                gpui::AnyWeakEntity::from(view.timeline.downgrade()),
            ),
            (
                "composer area",
                gpui::AnyWeakEntity::from(view.composer_area.downgrade()),
            ),
            (
                "composer",
                gpui::AnyWeakEntity::from(view.composer().downgrade()),
            ),
        ]
    });

    window.press("cmd-w");
    let_time_pass(&mut window, 5);
    window.draw();
    assert_eq!(window.active(), Some(kept));
    for (name, entity) in entities {
        assert!(!entity.is_upgradable(), "the {name} is still there");
    }
}

/// Counts what the sidebar asks for as well as what is drawn: `Markdown` refreshes every window
/// after each parse, which redraws all cached views whether or not they asked for it.
#[gpui::test]
async fn streamed_text_does_not_invalidate_the_sidebar(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    // A row that joins fades in on the real clock, which would hide what the stream does.
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    let id = window.add("/code/app", "work");
    window.draw();
    // The scrollbar of the new list shows and hides.
    window
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(5));
    window.cx.run_until_parked();

    let sidebar = window.sidebar();
    let notifications = std::rc::Rc::new(std::cell::Cell::new(0));
    let _subscription = window.cx.update({
        let notifications = notifications.clone();
        |_, cx| {
            cx.observe(&sidebar, move |_, _| {
                notifications.set(notifications.get() + 1)
            })
        }
    });
    for index in 0..5 {
        window.launcher.agent().update(
            "s",
            json!({"sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": format!("line {index}\n")}}),
        );
        window
            .cx
            .executor()
            .advance_clock(std::time::Duration::from_millis(50));
        window.cx.run_until_parked();
    }
    let (thread, view) = window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("the session is active");
        assert!(session.thread.read(cx).entries.iter().any(|entry| matches!(
            entry,
            crate::thread::ThreadEntry::Assistant { text, .. } if text.contains("line 4")
        )));
        (session.thread.clone(), session.view.clone())
    });
    assert_eq!(notifications.get(), 0);

    let before = window.render_count();
    thread.update(&mut window.cx, |_, cx| cx.notify());
    window.cx.run_until_parked();
    view.update(&mut window.cx, |_, cx| cx.notify());
    window.cx.run_until_parked();
    window.view.update(&mut window.cx, |_, cx| cx.notify());
    window.cx.run_until_parked();
    assert_eq!(
        window.render_count(),
        before,
        "the session and the window around it redraw without the sidebar"
    );

    window.finish_turn(0);
    assert_eq!(notifications.get(), 1);
    assert_eq!(
        window.render_count(),
        before + 1,
        "a new status is drawn once"
    );
    window.draw();
    assert_eq!(window.bounds(&format!("agent-session-snake-{id}")), None);
}

#[gpui::test]
async fn times_redraw_the_sidebar_only_when_one_reads_differently(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "work");
    window.draw();
    let sidebar = window.sidebar();
    let before = window.render_count();
    let now = Utc::now();
    for (elapsed, renders) in [(30, 0), (90, 0), (125, 1), (130, 1)] {
        sidebar.update(&mut window.cx, |sidebar, cx| {
            sidebar.refresh_timestamps(now + chrono::Duration::seconds(elapsed), cx)
        });
        window.cx.run_until_parked();
        assert_eq!(window.render_count(), before + renders, "after {elapsed} s");
    }
}

#[gpui::test]
async fn the_title_row_is_level_with_the_editors_title_bar(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "work");
    window.draw();
    let extent = window
        .cx
        .update(|window, cx| platform_title_bar::title_bar_extent(window, cx));
    let title_row = window.expect_bounds("agents-title-row");
    assert_eq!(title_row.bottom(), extent);
    for island in ["agents-window-sidebar", "thread-island"] {
        assert_eq!(window.expect_bounds(island).top(), extent, "{island}");
    }
    for selector in [
        "new-agent-session",
        "hide-agents-sidebar",
        "agents-session-header",
        "toggle-review",
    ] {
        let center = window.expect_bounds(selector).center();
        assert!(
            (center.y - extent / 2.).abs() <= px(1.),
            "{selector} is at {center:?} in a title bar of {extent:?}"
        );
    }
}

#[gpui::test]
async fn the_windows_text_follows_the_ui_font_size(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.draw();
    window.cx.update(|window, cx| {
        assert_eq!(
            window.rem_size(),
            theme::theme_settings(cx).ui_font_size(cx)
        );
        theme_settings::adjust_ui_font_size(cx, |size| size + px(4.));
    });
    window.draw();
    window.cx.update(|window, cx| {
        assert_eq!(
            window.rem_size(),
            theme::theme_settings(cx).ui_font_size(cx)
        );
    });
}

#[test]
fn matches_are_found_without_regard_to_case_at_byte_offsets() {
    assert_eq!(fuzzy_match_positions("", "Title"), Some(Vec::new()));
    assert_eq!(fuzzy_match_positions("IT", "Title"), Some(vec![1, 2]));
    assert_eq!(fuzzy_match_positions("ü", "über Ü"), Some(vec![0]));
    assert_eq!(fuzzy_match_positions("r ü", "über Ü"), Some(vec![4, 5, 6]));
    assert_eq!(fuzzy_match_positions("te", "Title"), None);
    assert_eq!(fuzzy_match_positions("titles", "Title"), None);
}

#[test]
fn times_are_short() {
    let now = Utc::now();
    for (duration, text) in [
        (chrono::Duration::seconds(-5), "1m"),
        (chrono::Duration::seconds(5), "1m"),
        (chrono::Duration::minutes(59), "59m"),
        (chrono::Duration::minutes(60), "1h"),
        (chrono::Duration::hours(24), "1d"),
        (chrono::Duration::days(7), "1w"),
        (chrono::Duration::days(28), "1mo"),
        (chrono::Duration::days(90), "3mo"),
    ] {
        assert_eq!(format_timestamp(now - duration, now), text);
    }
}

#[gpui::test]
async fn a_row_first_shown_long_after_it_joined_is_simply_there(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window
        .cx
        .update(|_, cx| ui::enable_surface_motion(true, cx));
    window.add("/code/app", "one");
    window.click("agent-project-/code/app");
    let hidden = window.add("/code/app", "two");
    assert_eq!(window.rows(), ["app"]);
    window.cx.executor().advance_clock(Duration::from_secs(1));
    window.cx.run_until_parked();

    // The row of the shown session has a fill of its own, which fades with the row.
    let shows_fill = |window: &mut TestWindow| {
        let row = window.expect_bounds(&format!("agent-session-row-{hidden}"));
        window.cx.update(|window, cx| {
            let mark = row_fills(cx).open;
            let center = row.center().scale(window.scale_factor());
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.bounds.contains(&center))
                .any(|quad| quad.background.as_solid() == Some(mark))
        })
    };
    window.click("agent-project-/code/app");
    assert!(shows_fill(&mut window), "it does not come in now");

    let joining = window.add("/code/app", "three");
    window.draw();
    window.click(&format!("agent-session-row-{hidden}"));
    assert_ne!(window.active(), Some(joining));
    assert!(shows_fill(&mut window), "others stay as they are");
}

#[test]
fn only_the_rows_that_moved_are_not_kept() {
    let kept = |previous: &str, current: &str| {
        let letters = |text: &str| text.chars().collect::<Vec<_>>();
        let previous = letters(previous);
        kept_items(&previous, &letters(current))
            .into_iter()
            .filter_map(|(index, _)| previous.get(index).copied())
            .collect::<String>()
    };
    assert_eq!(kept("abcdef", "aebcdf"), "abcdf", "one row went up");
    assert_eq!(kept("abcdef", "acdebf"), "acdef", "one row went down");
    assert_eq!(kept("abc", "xabyc"), "abc", "rows came");
    assert_eq!(kept("abcdef", "bf"), "bf", "rows went");
    assert_eq!(kept("", "ab"), "");
    assert_eq!(kept("ab", ""), "");
}

#[gpui::test]
async fn hovering_the_sidebar_fades_without_drawing_the_transcript(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "one");
    window.finish_turn(0);
    keep_caret_still(&mut window);
    // Scrollbars fade on the real clock, whatever the pointer does.
    window.cx.update(|_, cx| {
        settings::SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.editor.scrollbar.get_or_insert_default().show =
                    Some(settings::ShowScrollbar::Never);
            })
        })
    });
    window.draw();
    let position = window.expect_bounds("toggle-agents-history").center();
    let view = window.view.clone();
    ui::assert_hover_fades_in(&mut window.cx, position, |cx| {
        view.read_with(cx, |this, cx| {
            let session = this.active_session().expect("a session is shown");
            session.view.read(cx).timeline.read(cx).renders
        })
    });
}
