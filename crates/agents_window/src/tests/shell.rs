use gpui::{Modifiers, TestAppContext};
use serde_json::json;

use super::*;
use crate::sidebar::tests::TestWindow;

pub(crate) fn install_every_harness(window: &mut TestWindow) {
    window.view.update(&mut window.cx, |this, cx| {
        this.installed = Harness::ALL
            .iter()
            .map(|harness| {
                let command = AgentCommand {
                    program: PathBuf::from("/bin").join(harness.program()),
                    arguments: Vec::new(),
                    environment: Vec::new(),
                };
                (*harness, Some(command))
            })
            .collect();
        this.harnesses_detected = true;
        cx.notify();
    });
    window.draw();
}

fn active_thread_entries(window: &TestWindow) -> usize {
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("a session is active");
        session.thread.read(cx).entries.len()
    })
}

#[gpui::test]
async fn a_click_on_a_harness_chooses_and_remembers_it(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    install_every_harness(&mut window);
    for harness in Harness::ALL {
        window.click(&format!("harness-pill-{}", harness.program()));
        assert_eq!(
            window
                .view
                .read_with(&window.cx, |this, _| this.selected_harness),
            harness
        );
        assert_eq!(
            window.stored(LAST_HARNESS_KEY).as_deref(),
            Some(harness.program())
        );
    }
}

#[gpui::test]
async fn the_whole_harness_pill_and_start_circle_take_clicks(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    install_every_harness(&mut window);
    for harness in [Harness::ClaudeCode, Harness::Omp] {
        window.draw();
        let pill = window.expect_bounds(&format!("harness-pill-{}", harness.program()));
        let edge = gpui::point(pill.left() + px(2.), pill.center().y);
        window.cx.simulate_click(edge, Modifiers::none());
        window.draw();
        assert_eq!(
            window
                .view
                .read_with(&window.cx, |this, _| this.selected_harness),
            harness
        );
    }
    window.type_text_in_prompt("fix the build");
    let circle = window.expect_bounds("start-agent-session");
    let edge = gpui::point(circle.left() + px(3.), circle.center().y);
    window.cx.simulate_click(edge, Modifiers::none());
    window.draw();
    window.view.read_with(&window.cx, |this, _| {
        assert!(this.active_session().is_some(), "the session started");
    });
}

#[gpui::test]
async fn a_click_on_start_sends_the_task_to_the_chosen_harness(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    install_every_harness(&mut window);
    window.click("harness-pill-omp");
    window.type_text_in_prompt("fix the build");
    window.click("start-agent-session");
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("the session is shown");
        assert_eq!(session.harness, Harness::Omp);
        assert_eq!(session.project.as_ref(), Path::new("/code/app"));
        assert_eq!(session.thread.read(cx).title.as_ref(), "fix the build");
        assert_eq!(
            this.prompt_editor.read(cx).text(cx),
            "",
            "the next session starts empty"
        );
    });
    assert_eq!(window.launcher.agents.lock().len(), 1);
}

#[gpui::test]
async fn the_folder_menu_changes_and_adds_folders(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.view.update(&mut window.cx, |this, cx| {
        this.add_folders(
            vec![PathBuf::from("/code/app"), PathBuf::from("/code/web")],
            cx,
        )
    });
    let folder = |window: &TestWindow| {
        window
            .view
            .read_with(&window.cx, |this, _| this.selected_folder.clone())
    };
    window.hover("agent-folder");
    window.cx.executor().advance_clock(Duration::from_secs(1));
    window.draw();
    assert!(window.bounds("SURFACE-Tooltip").is_some());
    window.click("agent-folder");
    window.cx.executor().advance_clock(Duration::from_secs(1));
    window.draw();
    assert_eq!(
        window.bounds("SURFACE-Tooltip"),
        None,
        "the open menu is not covered by the tooltip of its button"
    );
    window.click("MENU_ITEM-web");
    assert_eq!(folder(&window), Some(PathBuf::from("/code/web")));

    window.click("agent-folder");
    window.click("MENU_ITEM-Choose Folder…");
    window.cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        Some(vec![PathBuf::from("/code/new")])
    });
    window.cx.run_until_parked();
    assert_eq!(folder(&window), Some(PathBuf::from("/code/new")));
    window.view.read_with(&window.cx, |this, _| {
        assert!(this.folders.contains(&PathBuf::from("/code/new")));
    });
}

#[gpui::test]
async fn choosing_a_folder_answers_the_error_that_asked_for_one(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    install_every_harness(&mut window);
    window.view.update(&mut window.cx, |this, cx| {
        this.selected_folder = None;
        cx.notify();
    });
    window.click("start-agent-session");
    window.expect_bounds("start-session-error");

    window.click("agent-folder");
    window.click("MENU_ITEM-app");
    assert_eq!(window.bounds("start-session-error"), None);
    assert_eq!(window.active(), None, "Start is pressed again to start");
}

#[gpui::test]
async fn the_checkout_menu_changes_where_the_agent_works(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({".git": {}, "a.rs": "a\n"}))
        .await;
    let mut window = TestWindow::open(app_state, cx);
    let mode = |window: &TestWindow| {
        window
            .view
            .read_with(&window.cx, |this, _| this.checkout_mode)
    };
    window.click("agent-checkout");
    window.click("checkout-new-worktree");
    assert_eq!(mode(&window), CheckoutMode::NewWorktree);
    assert!(window.bounds("agent-new-worktree").is_some());
    window.click("agent-checkout");
    window.click("checkout-local");
    assert_eq!(mode(&window), CheckoutMode::Local);
    assert!(window.bounds("agent-new-worktree").is_none());
}

#[gpui::test]
async fn a_worktree_chosen_for_one_folder_is_not_kept_for_another(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree("/code/app", json!({".git": {}, "a.rs": "a\n"}))
        .await;
    fs.insert_tree("/code/lib", json!({".git": {}, "lib.rs": "a\n"}))
        .await;
    fs.insert_branches(Path::new("/code/app/.git"), &["main"]);
    fs.insert_branches(Path::new("/code/lib/.git"), &["trunk"]);
    let mut window = TestWindow::open(app_state.clone(), cx);
    window.view.update_in(&mut window.cx, |this, window, cx| {
        this.set_checkout_mode(
            CheckoutMode::ExistingWorktree,
            Some(PathBuf::from("/code/app")),
            window,
            cx,
        );
        this.select_folder(PathBuf::from("/code/lib"), cx);
    });
    window.cx.run_until_parked();
    window.view.read_with(&window.cx, |this, _| {
        assert_eq!(this.checkout_mode, CheckoutMode::Local);
        assert_eq!(this.selected_worktree, None);
    });
}

#[gpui::test]
async fn a_focused_harness_button_shows_a_ring_not_the_selection_fill(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    install_every_harness(&mut window);
    window.view.update(&mut window.cx, |this, cx| {
        this.select_harness(Harness::KiroCli, cx);
    });
    window.view.update_in(&mut window.cx, |this, window, cx| {
        window.focus(&this.prompt_editor.focus_handle(cx), cx);
    });
    window.draw();
    window.press("tab");
    window.press("tab");
    assert!(
        has_focus_ring(&mut window, "harness-pill-omp"),
        "focus draws a ring inside the harness button"
    );
    let center = window.expect_bounds("harness-pill-omp").center();
    let (quads, scale_factor, fills) = window.cx.update(|window, cx| {
        let fills = [ui::HOVER_FILL_OPACITY, ui::OPEN_FILL_OPACITY];
        (
            window.painted_quads(),
            window.scale_factor(),
            fills.map(|opacity| Some(ui::light_fill(opacity, cx))),
        )
    });
    assert!(
        !quads.iter().any(|quad| {
            fills.contains(&quad.background.as_solid())
                && quad.bounds.contains(&center.scale(scale_factor))
        }),
        "focus does not fill the harness button like a selection"
    );
}

#[gpui::test]
async fn existing_worktrees_leave_out_the_folder(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree("/code/app", json!({".git": {}, "a.rs": ""}))
        .await;
    fs.insert_tree("/code/trees/topic", json!({"a.rs": ""}))
        .await;
    fs.insert_branches(Path::new("/code/app/.git"), &["main", "topic"]);
    fs.add_linked_worktree_for_repo(
        Path::new("/code/app/.git"),
        true,
        git::repository::Worktree {
            path: PathBuf::from("/code/trees/topic"),
            ref_name: Some("refs/heads/topic".into()),
            sha: "deadbeef".into(),
            is_main: false,
            is_bare: false,
        },
    )
    .await;
    let mut window = TestWindow::open(app_state.clone(), cx);
    window.draw();
    window.click("agent-checkout");
    window.draw();
    let items = window.cx.debug_bounds_with_prefix("checkout-branch-");
    let labels = items
        .iter()
        .map(|(label, _)| label.as_str().to_string())
        .collect::<Vec<_>>();
    assert!(
        labels.iter().any(|label| label == "checkout-branch-topic"),
        "the other worktree is listed: {labels:?}"
    );
    assert!(
        !labels.iter().any(|label| label == "checkout-branch-main"),
        "the folder itself is not listed as an existing worktree: {labels:?}"
    );
}

#[gpui::test]
async fn cmd_enter_starts_only_from_the_start_page_itself(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    install_every_harness(&mut window);
    let sessions = |window: &TestWindow| {
        window
            .view
            .read_with(&window.cx, |this, _| this.sessions.len())
    };
    window.type_text_in_prompt("a task");

    for menu in ["start-page-model-picker", "agent-folder"] {
        window.click(menu);
        // An opened menu takes the focus with one of the next frames.
        for _ in 0..8 {
            window
                .cx
                .update(|window, cx| window.simulate_next_frame(cx));
            window.draw();
        }
        window.view.update_in(&mut window.cx, |this, window, cx| {
            assert!(
                this.model_menu.is_focused(window, cx) || this.folder_menu.is_focused(window, cx),
                "{menu} is open"
            );
        });
        window.press("cmd-enter");
        assert_eq!(
            sessions(&window),
            0,
            "{menu} keeps the key for its own list"
        );
        window.press("escape");
    }

    window.view.update_in(&mut window.cx, |this, window, cx| {
        window.focus(&this.prompt_editor.focus_handle(cx), cx)
    });
    window.press("cmd-enter");
    assert_eq!(sessions(&window), 1);
}

#[gpui::test]
async fn the_session_keys_work_from_the_changes(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let app_state = window.app_state.clone();
    window
        .cx
        .update(|_, cx| AppState::set_global(app_state, cx));
    let first = window.add("/code/app", "one");
    let second = window.add("/code/app", "two");
    window.launcher.agent().update(
        "s",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit",
            "kind": "edit", "status": "completed", "content": [{"type": "diff",
                "path": "/code/app/main.rs", "oldText": "a\n", "newText": "b\n"}]}),
    );
    window.press("cmd-shift-r");

    for keys in ["cmd-}", "cmd-{"] {
        window.view.update_in(&mut window.cx, |this, window, cx| {
            this.activate_session(Some(second), window, cx);
            let session = this.active_session().expect("a session is shown");
            let changes = session.view.read(cx).review_panel().cloned();
            let changes = changes.expect("the changes are shown");
            window.focus(&changes.focus_handle(cx), cx);
        });
        window.draw();
        assert!(window.bounds("agents-inspector").is_some());
        window.press(keys);
        assert_eq!(window.active(), Some(first), "{keys}");
    }
}

#[gpui::test]
async fn cmd_f_finds_in_a_session_and_filters_the_sessions_elsewhere(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let session = window.add("/code/app", "one");
    window.draw();

    window.press("cmd-f");
    assert!(!window.filter_is_focused(), "from the message field");
    window.expect_bounds("thread-find");
    window.press("cmd-alt-;");
    assert!(window.filter_is_focused());
    window.press("cmd-f");
    assert!(window.filter_is_focused(), "from the search itself");
    window.press("escape cmd-f");
    assert!(window.filter_is_focused(), "from the list of sessions");

    window.press("cmd-shift-h");
    window.press("cmd-f");
    assert!(window.history_filter_is_focused(), "from the history");
    window.press("cmd-shift-h cmd-n");
    assert_eq!(window.active(), None);
    window.press("cmd-f");
    assert!(window.filter_is_focused(), "from the start page");
    assert_eq!(window.bounds("thread-find"), None);

    window.click(&format!("agent-session-row-{session}"));
    assert_eq!(window.active(), Some(session));
    window.click("thread-timeline");
    window.press("cmd-f");
    assert!(!window.filter_is_focused(), "from the conversation");
    window.expect_bounds("thread-find");
}

#[gpui::test]
async fn the_window_keys_work_from_every_editor(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let first = window.add("/code/app", "one");
    let second = window.add("/code/app", "two");

    window.press("cmd-}");
    assert_eq!(window.active(), Some(first), "from a session's composer");
    window.press("cmd-alt-;");
    assert!(window.filter_is_focused());
    window.press("cmd-{");
    assert_eq!(window.active(), Some(second), "from the search");

    window.press("cmd-alt-; cmd-n");
    assert_eq!(window.active(), None);
    window.press("cmd-f");
    assert!(window.filter_is_focused(), "from the start page's prompt");
    window.press("cmd-alt-j");
    assert_eq!(window.bounds("agents-window-sidebar"), None);
    window.press("cmd-alt-j");
    assert!(window.bounds("agents-window-sidebar").is_some());
    window.press("cmd-f cmd-}");
    assert_eq!(window.active(), Some(second));

    let session = window
        .view
        .read_with(&window.cx, |this, _| {
            this.active_session().map(|session| session.view.clone())
        })
        .expect("a session is shown");
    window.press("cmd-shift-r");
    assert!(session.read_with(&window.cx, |view, _| view.review_open));
    window.press("cmd-alt-; cmd-shift-r");
    assert!(!session.read_with(&window.cx, |view, _| view.review_open));

    window.press("cmd-.");
    let agent = window.launcher.agents.lock()[1].clone();
    assert!(
        agent
            .received
            .lock()
            .iter()
            .any(|message| message["method"] == "session/cancel"),
        "Stop reaches the shown session from the search"
    );

    window.press("cmd-w");
    let (question, _) = window.cx.pending_prompt().expect("closing asks first");
    assert_eq!(question, "Stop “two”?");
    window.cx.simulate_prompt_answer("Cancel");
    window.cx.run_until_parked();
    assert_eq!(window.active(), Some(second), "Cancel keeps the session");
    window.click("close-session");
    window.cx.simulate_prompt_answer("Stop Agent");
    window.cx.run_until_parked();
    assert_eq!(window.active(), Some(first));
}

/// The ring lies inside the edge of the control, see `ui::keyboard_focus_ring`.
fn has_focus_ring(window: &mut TestWindow, selector: &str) -> bool {
    let bounds = window.expect_bounds(selector);
    window.cx.update(|window, _| {
        let scale_factor = window.scale_factor();
        let center = bounds.center().scale(scale_factor);
        let widest_ring = (bounds.size.width + px(4.)).scale(scale_factor);
        window.painted_shadows().iter().any(|shadow| {
            shadow.inset == 1
                && shadow.color.a > 0.
                && shadow.element_bounds.size.width <= widest_ring
                && shadow.element_bounds.contains(&center)
        })
    })
}

#[gpui::test]
async fn start_page_buttons_show_a_ring_for_keyboard_focus_only(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    install_every_harness(&mut window);
    window.view.update_in(&mut window.cx, |this, window, cx| {
        window.focus(&this.prompt_editor.focus_handle(cx), cx);
    });
    window.draw();

    for _ in 0..=Harness::ALL.len() {
        window.press("tab");
    }
    assert!(has_focus_ring(&mut window, "start-agent-session"));
    assert!(!has_focus_ring(&mut window, "start-page-model-picker"));

    window.press("tab");
    assert!(has_focus_ring(&mut window, "start-page-mode-picker"));
    assert!(!has_focus_ring(&mut window, "start-agent-session"));

    window.press("tab");
    assert!(has_focus_ring(&mut window, "start-page-model-picker"));
    assert!(!has_focus_ring(&mut window, "start-page-mode-picker"));

    window.click("start-page-model-picker");
    assert!(!has_focus_ring(&mut window, "start-page-model-picker"));
}

#[gpui::test]
async fn cmd_shift_o_opens_the_session_folder(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"a.rs": "a\n"}))
        .await;
    let mut window = TestWindow::open(app_state, cx);
    window.add("/code/app", "one");
    for open in [
        |window: &mut TestWindow| window.press("cmd-shift-o"),
        |window: &mut TestWindow| window.click("open-session-folder"),
    ] {
        open(&mut window);
        let opened = window.cx.update(|_, cx| {
            cx.windows()
                .into_iter()
                .filter_map(|handle| handle.downcast::<MultiWorkspace>())
                .collect::<Vec<_>>()
        });
        let [opened] = opened.as_slice() else {
            panic!("one code window shows the folder, not {}", opened.len());
        };
        opened
            .update(&mut window.cx, |multi_workspace, _, cx| {
                let workspace = multi_workspace.workspace().read(cx);
                let folders = workspace
                    .visible_worktrees(cx)
                    .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
                    .collect::<Vec<_>>();
                assert_eq!(folders, [PathBuf::from("/code/app")]);
            })
            .expect("the code window is open");
    }
}

#[gpui::test]
async fn a_failed_session_starts_again(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let failed = window.add("/code/app", "one");
    window.view.update(&mut window.cx, |this, cx| {
        let session = this.active_session().expect("the session is shown");
        session.thread.update(cx, |thread, cx| {
            thread.status = ThreadStatus::Failed("the agent went away".into());
            cx.emit(ThreadEvent::StatusChanged);
            cx.notify();
        });
    });
    window.draw();
    window.cx.dispatch_action(RetrySession);
    window.draw();
    let retried = window.active().expect("the new session is shown");
    assert_eq!(retried, failed, "it stays the same session");
    assert_eq!(window.rows(), ["app", "  one"]);
    assert_eq!(window.launcher.agents.lock().len(), 2);
    assert_eq!(active_thread_entries(&window), 1, "the task is sent again");
}

#[gpui::test]
async fn a_long_title_stays_in_the_title_row(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(1500.), gpui::px(800.)));
    for title in [
        "short",
        "a session title long enough to fill all the room that the title row gives it and more",
    ] {
        window.add_in("/code/app", "/trees/quiet-otter", Some("feature"), title);
        window.draw();
        let row = window.expect_bounds("agents-title-row");
        let header = window.expect_bounds("agents-session-header");
        assert!(row.contains(&header.origin) && row.contains(&header.bottom_right()));
        for selector in [
            "toggle-review",
            "browse-session-files",
            "open-session-folder",
            "close-session",
        ] {
            let action = window.expect_bounds(selector);
            assert!(
                !header.intersects(&action),
                "{selector} is not under the title"
            );
        }
    }
}

#[gpui::test]
async fn a_narrow_window_keeps_every_shell_control_in_reach(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    install_every_harness(&mut window);
    window.add_in(
        "/code/app",
        "/trees/quiet-otter",
        Some("feature/a-branch-name-long-enough-to-crowd-the-title-row-all-by-itself"),
        "a session title long enough to push every control out of a narrow title row",
    );
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(720.), gpui::px(440.)));
    window.draw();
    let title_row = window.expect_bounds("agents-title-row");
    let title = window.expect_bounds("agents-session-header");
    for selector in [
        "hide-agents-sidebar",
        "new-agent-session",
        "toggle-review",
        "browse-session-files",
        "open-session-folder",
        "close-session",
    ] {
        let bounds = window.expect_bounds(selector);
        assert!(
            title_row.contains(&bounds.origin) && title_row.contains(&bounds.bottom_right()),
            "{selector} at {bounds:?} is outside {title_row:?}"
        );
        assert!(
            !title.intersects(&bounds),
            "{selector} at {bounds:?} is under the title {title:?}"
        );
    }
    window.click("new-agent-session");
    let content = window.expect_bounds("agents-window-content");
    for selector in [
        "start-agent-session",
        "start-page-model-picker",
        "agent-folder",
    ] {
        let bounds = window.expect_bounds(selector);
        assert!(
            bounds.left() >= content.left() && bounds.right() <= content.right(),
            "{selector} at {bounds:?} is outside {content:?}"
        );
    }
    window
        .cx
        .simulate_mouse_move(content.center(), None, Modifiers::none());
}
