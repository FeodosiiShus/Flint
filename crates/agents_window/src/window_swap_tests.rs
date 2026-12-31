//! The agents window and the editor the user came from share one place on screen. These tests
//! switch between them with the shipped shortcuts and the real buttons.

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{
    AnyWindowHandle, App, Bounds, Pixels, TestActivation, TestAppContext, VisualTestContext,
    WindowHandle, WindowVisibility, point, px, size,
};
use project::Project;
use serde_json::{Value, json};
use settings::KeymapFileLoadResult;
use workspace::{AppState, CloseWindow, MultiWorkspace, NewFile, NewWindow, Workspace};

mod editor_text_tests;
mod folder_menu_tests;
mod opening_tests;
mod restore_tests;
#[path = "tests/shell/small_window.rs"]
mod small_window;

use super::*;
use crate::{
    acp::tests::{FakeAgentHandle, FakeLauncher, method},
    tests::TestServices,
    usage::tests::FakeCommands,
};

struct Setup {
    app_state: Arc<AppState>,
    editor: AnyWindowHandle,
}

/// An editor with `/code/app` open. Its frame is unlike the one new windows get.
async fn setup(cx: &mut TestAppContext) -> Setup {
    let app_state = cx.update(|cx| {
        let app_state = AppState::test(cx);
        cx.set_global(db::AppDatabase::test_new());
        release_channel::init(semver::Version::new(0, 0, 0), cx);
        editor::init(cx);
        workspace::init(app_state.clone(), cx);
        crate::init(cx);
        AppState::set_global(app_state.clone(), cx);
        let bindings = match settings::KeymapFile::load(
            include_str!("../../../assets/keymaps/default-macos.json"),
            cx,
        ) {
            KeymapFileLoadResult::Success { key_bindings }
            | KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => key_bindings,
            KeymapFileLoadResult::JsonParseFailure { error } => {
                panic!("the default keymap does not parse: {error}")
            }
        };
        cx.bind_keys(bindings);
        cx.set_global(TestServices(Arc::new(|| AgentsServices {
            commands: FakeCommands::new([]),
            launcher: Arc::new(FakeLauncher::new(answer)),
            usage_environment: crate::usage::UsageEnvironment {
                home: PathBuf::from("/home/nobody"),
                claude_config_dir: None,
                codex_home: None,
                data_home: None,
                use_keychain: false,
            },
            search_path: Some(std::ffi::OsString::new()),
            git_binary: None,
        })));
        app_state
    });
    app_state
        .fs
        .as_fake()
        .insert_tree(
            "/code",
            json!({
                "app": {"a.rs": "a\n"},
                "lib": {"lib.rs": ""},
                "elsewhere": {"notes.rs": ""},
            }),
        )
        .await;
    let editor = open_editor(&app_state, "/code/app", frame(40., 50., 1300., 800.), cx).await;
    Setup { app_state, editor }
}

/// Finishes "quick" prompts at once and works on the others until the end of the test.
fn answer(message: &Value, agent: &FakeAgentHandle) {
    let id = &message["id"];
    match method(message) {
        Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
        Some("session/new") => agent.respond(id, json!({"sessionId": "s"})),
        Some("session/prompt") => {
            let prompt = message["params"]["prompt"][0]["text"].as_str();
            if prompt.is_some_and(|prompt| prompt.contains("quick")) {
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
        }
        _ => {}
    }
}

async fn open_editor(
    app_state: &Arc<AppState>,
    folder: &str,
    bounds: Bounds<Pixels>,
    cx: &mut TestAppContext,
) -> AnyWindowHandle {
    let project = Project::test(app_state.fs.clone(), [Path::new(folder)], cx).await;
    let editor = cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
    editor
        .update(cx, |multi_workspace, window, cx| {
            let pane = multi_workspace.workspace().read(cx).active_pane().clone();
            window.focus(&pane.focus_handle(cx), cx);
            window.activate_window();
        })
        .expect("the editor is open");
    cx.simulate_window_move(editor.into(), bounds);
    cx.run_until_parked();
    editor.into()
}

fn frame(left: f32, top: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(left), px(top)), size(px(width), px(height)))
}

fn agents_window(cx: &mut TestAppContext) -> WindowHandle<AgentsWindow> {
    cx.update(|cx| agents_window_handle(cx))
        .expect("the agents window was opened")
}

fn active_window(cx: &mut TestAppContext) -> Option<AnyWindowHandle> {
    cx.update(|cx| cx.active_window())
}

fn is_open(window: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
    cx.update(|cx| cx.windows().contains(&window))
}

fn press(window: AnyWindowHandle, keystrokes: &str, cx: &mut TestAppContext) {
    VisualTestContext::from_window(window, cx).simulate_keystrokes(keystrokes);
    cx.run_until_parked();
}

/// Presses the shortcut and runs nothing that it leaves for later, such as what waits for the
/// disk, a program or a clock.
fn press_and_stop(window: AnyWindowHandle, cx: &mut TestAppContext) {
    let keystroke = gpui::Keystroke::parse("cmd-i").expect("a keystroke");
    cx.dispatch_keystroke(window, keystroke);
}

fn choose_in_menu(window: AnyWindowHandle, action: impl gpui::Action, cx: &mut TestAppContext) {
    VisualTestContext::from_window(window, cx).dispatch_action(action);
    cx.run_until_parked();
}

/// Clicks the control painted with the debug selector `selector`.
fn click(window: AnyWindowHandle, selector: &'static str, cx: &mut TestAppContext) {
    let mut cx = VisualTestContext::from_window(window, cx);
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is painted"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

/// Starts a session in `folder` that gets `prompt`, from the start page.
fn start_session(
    agents: WindowHandle<AgentsWindow>,
    folder: &str,
    prompt: &str,
    cx: &mut TestAppContext,
) {
    let harness = Harness::KiroCli;
    agents
        .update(cx, |this, _, cx| {
            this.installed = vec![(
                harness,
                Some(AgentCommand {
                    program: PathBuf::from("/bin").join(harness.program()),
                    arguments: Vec::new(),
                    environment: Vec::new(),
                }),
            )];
            this.selected_harness = harness;
            this.select_folder(PathBuf::from(folder), cx);
        })
        .expect("the agents window is open");
    cx.run_until_parked();
    VisualTestContext::from_window(agents.into(), cx).simulate_input(prompt);
    press(agents.into(), "cmd-enter", cx);
    let directory = agents
        .read_with(cx, |this, _| {
            this.active_session()
                .map(|session| session.directory.clone())
        })
        .expect("the agents window is open");
    assert_eq!(directory, Some(PathBuf::from(folder)));
}

fn active_thread(
    agents: WindowHandle<AgentsWindow>,
    cx: &mut TestAppContext,
) -> Entity<thread::AgentThread> {
    agents
        .read_with(cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .thread
                .clone()
        })
        .expect("the agents window is open")
}

/// Shows `path` in the inspector of the active session.
fn inspect_file(agents: WindowHandle<AgentsWindow>, path: &str, cx: &mut TestAppContext) {
    agents
        .update(cx, |this, window, cx| {
            let view = this
                .active_session()
                .expect("a session is active")
                .view
                .clone();
            view.update(cx, |view, cx| {
                view.browse_files(window, cx);
                view.review_panel()
                    .expect("browsing files opens the inspector")
                    .clone()
                    .update(cx, |inspector, cx| {
                        inspector.open_file(PathBuf::from(path), window, cx)
                    });
            });
        })
        .expect("the agents window is open");
    cx.run_until_parked();
}

fn read_workspace<R>(
    editor: AnyWindowHandle,
    cx: &mut TestAppContext,
    read: impl FnOnce(&Workspace, &App) -> R,
) -> R {
    editor
        .downcast::<MultiWorkspace>()
        .expect("an editor window")
        .read_with(cx, |multi_workspace, cx| {
            read(multi_workspace.workspace().read(cx), cx)
        })
        .expect("the editor is open")
}

fn open_file(editor: AnyWindowHandle, cx: &mut TestAppContext) -> Option<PathBuf> {
    read_workspace(editor, cx, |workspace, cx| {
        let path = workspace.active_item(cx)?.project_path(cx)?;
        workspace.project().read(cx).absolute_path(&path, cx)
    })
}

/// Checks that `shown` is on screen with `bounds` and has the keyboard, and that nothing is left
/// of `hidden`.
#[track_caller]
fn assert_swapped(
    shown: AnyWindowHandle,
    hidden: AnyWindowHandle,
    bounds: Bounds<Pixels>,
    cx: &mut TestAppContext,
) {
    assert!(cx.is_window_on_screen(shown), "the window is shown");
    assert!(!cx.is_window_on_screen(hidden), "the other one is hidden");
    assert_eq!(cx.window_bounds(shown), bounds, "in the same place");
    assert_eq!(active_window(cx), Some(shown), "with the keyboard");
    assert_eq!(cx.window_stack().first(), Some(&shown), "in front");
    assert!(cx.window_stack().contains(&hidden), "the other is listed");
    let (viewport, visibility) = shown
        .update(cx, |_, window, _| {
            (window.viewport_size(), window.visibility())
        })
        .expect("the window is open");
    assert_eq!(viewport, bounds.size, "it is laid out for its frame");
    assert_eq!(visibility, WindowVisibility::Visible);
}

#[gpui::test]
async fn cmd_i_swaps_the_editor_and_the_agents(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    let editor_frame = cx.window_bounds(editor);
    cx.take_activations();

    press(editor, "cmd-i", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    assert_swapped(agents, editor, editor_frame, cx);
    assert_eq!(
        cx.take_activations(),
        [TestActivation::Window(agents), TestActivation::App],
        "the new window is shown once, when it has something to show"
    );

    press(agents, "cmd-i", cx);
    assert_swapped(editor, agents, editor_frame, cx);

    press(editor, "cmd-i", cx);
    let moved_frame = frame(200., 120., 900., 700.);
    cx.simulate_window_move(agents, moved_frame);
    press(agents, "cmd-i", cx);
    assert_swapped(editor, agents, moved_frame, cx);

    let small_frame = frame(5., 6., 360., 240.);
    cx.simulate_window_move(editor, small_frame);
    press(editor, "cmd-i", cx);
    assert_swapped(agents, editor, small_frame, cx);
    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
}

#[gpui::test]
async fn cmd_backtick_opens_the_agents_and_goes_on_to_the_editor(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    let editor_frame = cx.window_bounds(editor);

    press(editor, "cmd-`", cx);
    let agents = agents_window(cx);
    assert_swapped(agents.into(), editor, editor_frame, cx);
    let selected_folder = agents
        .read_with(cx, |this, _| this.selected_folder.clone())
        .expect("the agents window is open");
    assert_eq!(selected_folder, Some(PathBuf::from("/code/app")));

    press(agents.into(), "cmd-`", cx);
    assert_swapped(editor, agents.into(), editor_frame, cx);
    press(editor, "cmd-~", cx);
    assert_swapped(agents.into(), editor, editor_frame, cx);
    press(agents.into(), "cmd-~", cx);
    assert_swapped(editor, agents.into(), editor_frame, cx);
    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
}

#[gpui::test]
async fn cmd_i_from_another_project_shows_the_last_session_and_starts_the_next_there(
    cx: &mut TestAppContext,
) {
    let Setup { app_state, editor } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "quick fix", cx);
    let left = agents
        .update(cx, |this, window, _| {
            window.remove_window();
            this.active_session
        })
        .expect("the agents window is open");
    assert!(left.is_some());
    cx.run_until_parked();
    thread_store::tests::restart(cx);

    let lib_editor = open_editor(&app_state, "/code/lib", frame(500., 300., 1200., 700.), cx).await;
    press(lib_editor, "cmd-i", cx);
    let agents = agents_window(cx);
    let shown = |cx: &mut TestAppContext| {
        agents
            .read_with(cx, |this, _| {
                (this.active_session, this.selected_folder.clone())
            })
            .expect("the agents window is open")
    };
    let lib = Some(PathBuf::from("/code/lib"));
    assert_eq!(shown(cx), (left, lib.clone()));
    press(agents.into(), "cmd-n", cx);
    assert_eq!(
        shown(cx),
        (None, lib),
        "the project the user came from counts for the next session"
    );
}

#[gpui::test]
async fn cmd_backtick_goes_through_every_window(cx: &mut TestAppContext) {
    let Setup { app_state, editor } = setup(cx).await;
    let editor_frame = cx.window_bounds(editor);
    let lib_frame = frame(500., 300., 1200., 700.);
    let lib_editor = open_editor(&app_state, "/code/lib", lib_frame, cx).await;
    // Any other window of the app, such as the settings.
    let settings: AnyWindowHandle = cx.add_window(|_, _| gpui::Empty).into();
    editor
        .update(cx, |_, window, _| window.activate_window())
        .expect("the editor is open");
    cx.run_until_parked();

    press(editor, "cmd-`", cx);
    assert_eq!(active_window(cx), Some(lib_editor));
    press(lib_editor, "cmd-`", cx);
    assert_eq!(active_window(cx), Some(settings));
    press(settings, "cmd-~", cx);
    assert_eq!(active_window(cx), Some(lib_editor));
    press(lib_editor, "cmd-~", cx);
    assert_eq!(active_window(cx), Some(editor));

    press(editor, "cmd-~", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    assert_swapped(agents, editor, editor_frame, cx);
    press(agents, "cmd-~", cx);
    assert_eq!(active_window(cx), Some(settings));
    press(settings, "cmd-~", cx);
    assert_eq!(active_window(cx), Some(lib_editor));
    assert_eq!(cx.window_bounds(lib_editor), lib_frame);

    // The agents move on to the place of the editor the user comes from now.
    press(lib_editor, "cmd-`", cx);
    press(settings, "cmd-`", cx);
    assert_eq!(active_window(cx), Some(agents));
    press(agents, "cmd-`", cx);
    assert_swapped(editor, agents, editor_frame, cx);
    assert!(cx.is_window_on_screen(lib_editor));
    assert_eq!(cx.window_bounds(lib_editor), lib_frame);
}

#[gpui::test]
async fn cmd_backtick_between_editors_leaves_the_agents_on_screen(cx: &mut TestAppContext) {
    let Setup { app_state, editor } = setup(cx).await;
    let lib_editor = open_editor(&app_state, "/code/lib", frame(500., 300., 1200., 700.), cx).await;
    let last_editor = open_editor(
        &app_state,
        "/code/elsewhere",
        frame(90., 80., 1000., 600.),
        cx,
    )
    .await;
    press(last_editor, "cmd-i", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    editor
        .update(cx, |_, window, _| window.activate_window())
        .expect("the editor is open");
    cx.run_until_parked();
    assert!(cx.is_window_on_screen(agents));

    press(editor, "cmd-`", cx);
    assert_eq!(active_window(cx), Some(lib_editor));
    assert!(cx.is_window_on_screen(agents));
    assert!(!cx.is_window_on_screen(last_editor));
}

#[gpui::test]
async fn cmd_backtick_leaves_minimized_editors_in_the_dock(cx: &mut TestAppContext) {
    let Setup { app_state, editor } = setup(cx).await;
    let editor_frame = cx.window_bounds(editor);
    let minimized = open_editor(&app_state, "/code/lib", frame(500., 300., 1200., 700.), cx).await;
    minimized
        .update(cx, |_, window, _| window.minimize_window())
        .expect("the editor is open");
    editor
        .update(cx, |_, window, _| window.activate_window())
        .expect("the editor is open");
    cx.run_until_parked();

    press(editor, "cmd-`", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    assert_swapped(agents, editor, editor_frame, cx);
    press(agents, "cmd-`", cx);
    assert_swapped(editor, agents, editor_frame, cx);
    assert!(cx.is_window_minimized(minimized));
}

#[gpui::test]
async fn cmd_backtick_opens_an_editor_when_only_the_agents_are_left(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-`", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    let agents_frame = cx.window_bounds(agents);
    editor
        .update(cx, |_, window, _| window.remove_window())
        .expect("the editor is open");
    cx.run_until_parked();

    press(agents, "cmd-`", cx);
    let new_editor = active_window(cx).expect("the new editor is active");
    assert!(new_editor.downcast::<MultiWorkspace>().is_some());
    assert_swapped(new_editor, agents, agents_frame, cx);
}

#[gpui::test]
async fn the_agents_open_where_the_editor_is(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    for editor_frame in [
        // On a display to the left of the main one.
        frame(-1900., 40., 1500., 900.),
        // Zoomed.
        frame(0., 0., 1920., 1080.),
        frame(300., 200., 360., 240.),
    ] {
        cx.simulate_window_move(editor, editor_frame);
        press(editor, "cmd-i", cx);
        let agents: AnyWindowHandle = agents_window(cx).into();
        assert_swapped(agents, editor, editor_frame, cx);
        agents
            .update(cx, |_, window, _| window.remove_window())
            .expect("the agents window is open");
        cx.run_until_parked();
    }
}

#[gpui::test]
async fn cmd_i_never_leaves_the_place_empty(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    let keystroke = gpui::Keystroke::parse("cmd-i").expect("a keystroke");
    for (from, to) in [(agents, editor), (editor, agents)] {
        cx.dispatch_keystroke(from, keystroke.clone());
        while cx.is_window_on_screen(from) {
            assert!(cx.executor().tick(), "the window is hidden in the end");
            assert!(
                cx.is_window_on_screen(from) || cx.is_window_on_screen(to),
                "one of the windows is always there"
            );
        }
        cx.run_until_parked();
        assert_swapped(to, from, frame(40., 50., 1300., 800.), cx);
    }
}

#[gpui::test]
async fn pressing_cmd_i_quickly_ends_with_one_window(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    let editor_frame = cx.window_bounds(editor);
    press(editor, "cmd-i", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    let keystroke = gpui::Keystroke::parse("cmd-i").expect("a keystroke");

    for presses in 1..=20 {
        let shown_before = active_window(cx).expect("one of the windows is active");
        for press in 0..presses {
            let window = active_window(cx).expect("one of the windows is active");
            cx.dispatch_keystroke(window, keystroke.clone());
            for _ in 0..press % 3 {
                cx.executor().tick();
            }
        }
        cx.run_until_parked();
        let shown = active_window(cx).expect("one of the windows is active");
        assert_eq!(shown == shown_before, presses % 2 == 0);
        let hidden = if shown == agents { editor } else { agents };
        assert_swapped(shown, hidden, editor_frame, cx);
    }
}

#[gpui::test]
async fn opening_a_folder_or_file_swaps_to_the_editor(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "quick fix", cx);
    let agents_frame = frame(90., 70., 1100., 750.);
    cx.simulate_window_move(agents.into(), agents_frame);

    click(agents.into(), "open-session-folder", cx);
    assert_swapped(editor, agents.into(), agents_frame, cx);

    press(editor, "cmd-i", cx);
    assert_swapped(agents.into(), editor, agents_frame, cx);
    press(agents.into(), "cmd-shift-o", cx);
    assert_swapped(editor, agents.into(), agents_frame, cx);

    press(editor, "cmd-i", cx);
    inspect_file(agents, "/code/app/a.rs", cx);
    click(agents.into(), "inspector-open-in-flint", cx);
    assert_swapped(editor, agents.into(), agents_frame, cx);
    assert_eq!(open_file(editor, cx), Some(PathBuf::from("/code/app/a.rs")));

    // A folder that is not open yet is loaded in the editor that is shown meanwhile.
    press(editor, "cmd-i", cx);
    press(agents.into(), "cmd-n", cx);
    start_session(agents, "/code/elsewhere", "quick fix", cx);
    click(agents.into(), "open-session-folder", cx);
    assert_swapped(editor, agents.into(), agents_frame, cx);
    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
}

#[gpui::test]
async fn cmd_i_swaps_back_without_opening_the_sessions_folder(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    let editor_frame = cx.window_bounds(editor);
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/elsewhere", "quick fix", cx);
    press(agents.into(), "cmd-i", cx);
    assert_swapped(editor, agents.into(), editor_frame, cx);
    let folders = read_workspace(editor, cx, |workspace, cx| {
        workspace
            .visible_worktrees(cx)
            .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
            .collect::<Vec<_>>()
    });
    assert_eq!(folders, [PathBuf::from("/code/app")]);
    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
}

#[gpui::test]
async fn files_an_agent_opens_change_nothing_on_screen(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    let editor_frame = cx.window_bounds(editor);
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "long task", cx);
    let open_from_agent = |cx: &mut TestAppContext| {
        active_thread(agents, cx).update(cx, |thread, cx| {
            thread.request_kiro_file(PathBuf::from("/code/app/a.rs"));
            cx.notify();
        });
        cx.run_until_parked();
    };
    cx.take_activations();

    open_from_agent(cx);
    assert_eq!(open_file(editor, cx), Some(PathBuf::from("/code/app/a.rs")));
    assert_swapped(agents.into(), editor, editor_frame, cx);

    editor
        .update(cx, |_, window, _| window.remove_window())
        .expect("the editor is open");
    cx.run_until_parked();
    open_from_agent(cx);
    let [_, new_editor] = cx.window_stack()[..] else {
        panic!("a new editor waits in the place of the agents window");
    };
    assert_swapped(agents.into(), new_editor, editor_frame, cx);
    assert_eq!(cx.take_activations(), []);

    let moved_frame = frame(200., 120., 900., 700.);
    cx.simulate_window_move(agents.into(), moved_frame);
    press(agents.into(), "cmd-i", cx);
    assert_swapped(new_editor, agents.into(), moved_frame, cx);
}

#[gpui::test]
async fn activating_a_hidden_window_in_any_way_swaps(cx: &mut TestAppContext) {
    let Setup { app_state, editor } = setup(cx).await;
    let editor_frame = cx.window_bounds(editor);
    press(editor, "cmd-i", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();

    // As the command line does.
    cx.update(|cx| {
        workspace::open_paths(
            &[PathBuf::from("/code/app/a.rs")],
            app_state.clone(),
            OpenOptions::default(),
            cx,
        )
    })
    .await
    .expect("the file opens");
    cx.run_until_parked();
    assert_swapped(editor, agents, editor_frame, cx);

    // As a click on a notification does.
    agents
        .update(cx, |_, window, _| window.activate_window())
        .expect("the agents window is open");
    cx.run_until_parked();
    assert_swapped(agents, editor, editor_frame, cx);

    // As a save prompt does.
    let answer = editor
        .update(cx, |_, window, cx| {
            window.prompt(PromptLevel::Info, "Save?", None, &["Save", "Cancel"], cx)
        })
        .expect("the editor is open");
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    assert_swapped(editor, agents, editor_frame, cx);
    drop(answer);
}

#[gpui::test]
async fn opening_a_project_from_the_agents_asks_in_the_editor(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    let editor_frame = cx.window_bounds(editor);
    press(editor, "cmd-i", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    assert_swapped(agents, editor, editor_frame, cx);

    press(agents, "cmd-o", cx);
    assert_swapped(editor, agents, editor_frame, cx);
}

#[gpui::test]
async fn restoring_the_minimized_agents_keeps_the_editor_hidden(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    let editor_frame = cx.window_bounds(editor);
    press(editor, "cmd-i", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    agents
        .update(cx, |_, window, _| window.minimize_window())
        .expect("the agents window is open");
    cx.run_until_parked();
    assert!(!cx.is_window_on_screen(editor));

    // As the Dock does.
    agents
        .update(cx, |_, window, _| window.activate_window())
        .expect("the agents window is open");
    cx.run_until_parked();
    assert!(!cx.is_window_minimized(agents));
    assert_swapped(agents, editor, editor_frame, cx);

    // While the agents are minimized, the editor can still be asked for.
    agents
        .update(cx, |_, window, _| window.minimize_window())
        .expect("the agents window is open");
    editor
        .update(cx, |_, window, _| window.activate_window())
        .expect("the editor is open");
    cx.run_until_parked();
    assert!(cx.is_window_minimized(agents), "it is left alone");
    assert!(cx.is_window_on_screen(editor));
    assert_eq!(cx.window_bounds(editor), editor_frame);

    press(editor, "cmd-i", cx);
    assert!(!cx.is_window_minimized(agents));
    assert_swapped(agents, editor, editor_frame, cx);
}

#[gpui::test]
async fn only_the_editor_the_user_came_from_is_hidden(cx: &mut TestAppContext) {
    let Setup { app_state, editor } = setup(cx).await;
    let editor_frame = cx.window_bounds(editor);
    let lib_frame = frame(500., 300., 1200., 700.);
    let lib_editor = open_editor(&app_state, "/code/lib", lib_frame, cx).await;

    press(lib_editor, "cmd-i", cx);
    let agents = agents_window(cx);
    assert_swapped(agents.into(), lib_editor, lib_frame, cx);
    assert!(cx.is_window_on_screen(editor), "the other editor stays");

    // The user clicks the other editor and calls the agents from there.
    editor
        .update(cx, |_, window, _| window.activate_window())
        .expect("the editor is open");
    cx.run_until_parked();
    assert!(cx.is_window_on_screen(agents.into()));
    let agents_frame = frame(450., 280., 1150., 720.);
    cx.simulate_window_move(agents.into(), agents_frame);
    press(editor, "cmd-i", cx);
    assert_swapped(agents.into(), editor, editor_frame, cx);
    assert!(cx.is_window_on_screen(lib_editor), "it returns");
    assert_eq!(cx.window_bounds(lib_editor), agents_frame);
    assert_eq!(
        cx.window_stack(),
        [agents.into(), editor, lib_editor],
        "behind the window in front"
    );

    // A project that is open in an editor on screen is raised where it is.
    start_session(agents, "/code/lib", "quick fix", cx);
    click(agents.into(), "open-session-folder", cx);
    assert_swapped(lib_editor, agents.into(), agents_frame, cx);
    assert!(cx.is_window_on_screen(editor), "it returns to its place");
    assert_eq!(cx.window_bounds(editor), editor_frame);

    // Coming back from there hides that editor only.
    press(lib_editor, "cmd-i", cx);
    assert_swapped(agents.into(), lib_editor, agents_frame, cx);
    assert!(cx.is_window_on_screen(editor));
    assert_eq!(cx.update(|cx| cx.windows().len()), 3);
}

#[gpui::test]
async fn a_new_editor_opens_in_the_place_of_the_agents(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/elsewhere", "quick fix", cx);
    editor
        .update(cx, |_, window, _| window.remove_window())
        .expect("the editor is open");
    cx.run_until_parked();
    assert!(cx.is_window_on_screen(agents.into()), "it was in front");
    let agents_frame = frame(90., 70., 1100., 750.);
    cx.simulate_window_move(agents.into(), agents_frame);

    click(agents.into(), "open-session-folder", cx);
    let new_editor = active_window(cx).expect("the new editor is active");
    assert!(new_editor.downcast::<MultiWorkspace>().is_some());
    assert_swapped(new_editor, agents.into(), agents_frame, cx);
}

#[gpui::test]
async fn a_new_file_opens_in_the_hidden_editor(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    let agents_frame = frame(90., 70., 1100., 750.);
    cx.simulate_window_move(agents, agents_frame);

    choose_in_menu(agents, NewFile, cx);
    assert_swapped(editor, agents, agents_frame, cx);
    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    assert!(
        read_workspace(editor, cx, |workspace, cx| {
            workspace.active_item_as::<Editor>(cx).is_some()
        }),
        "with a new file"
    );
}

#[gpui::test]
async fn windows_opened_from_the_agents_take_their_place(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    let agents_frame = frame(90., 70., 1100., 750.);
    cx.simulate_window_move(agents, agents_frame);

    choose_in_menu(agents, NewWindow, cx);
    let mut new_editor = active_window(cx).expect("the new editor is active");
    assert_ne!(new_editor, editor);
    assert_swapped(new_editor, agents, agents_frame, cx);

    // The same without any editor behind the agents.
    let open: [fn(AnyWindowHandle, &mut TestAppContext); 3] = [
        |agents, cx| choose_in_menu(agents, NewWindow, cx),
        |agents, cx| choose_in_menu(agents, NewFile, cx),
        |agents, cx| press(agents, "cmd-o", cx),
    ];
    for open in open {
        press(new_editor, "cmd-i", cx);
        for editor in cx.windows() {
            if editor != agents {
                editor
                    .update(cx, |_, window, _| window.remove_window())
                    .expect("the editor is open");
            }
        }
        cx.run_until_parked();
        assert_eq!(cx.windows(), [agents]);
        cx.simulate_window_move(agents, agents_frame);

        open(agents, cx);
        new_editor = active_window(cx).expect("the new editor is active");
        assert!(new_editor.downcast::<MultiWorkspace>().is_some());
        assert_swapped(new_editor, agents, agents_frame, cx);
    }
}

#[gpui::test]
async fn without_an_editor_the_agents_window_is_centered(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    VisualTestContext::from_window(editor, cx).deactivate_window();
    editor
        .update(cx, |_, window, _| window.remove_window())
        .expect("the editor is open");
    cx.run_until_parked();

    cx.update(|cx| cx.dispatch_action(&OpenAgentsWindow));
    cx.run_until_parked();
    let agents: AnyWindowHandle = agents_window(cx).into();
    assert!(cx.is_window_on_screen(agents));
    let expected_frame = cx.update(|cx| Bounds::centered(None, size(px(1180.), px(760.)), cx));
    assert_eq!(cx.window_bounds(agents), expected_frame);
}

#[gpui::test]
async fn closing_the_agents_brings_the_editor_back(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    let agents_frame = frame(90., 70., 1100., 750.);
    cx.simulate_window_move(agents, agents_frame);

    assert!(VisualTestContext::from_window(agents, cx).simulate_close());
    agents
        .update(cx, |_, window, _| window.remove_window())
        .expect("the agents window is open");
    cx.run_until_parked();
    assert!(cx.is_window_on_screen(editor));
    assert_eq!(cx.window_bounds(editor), agents_frame);
    assert_eq!(active_window(cx), Some(editor));

    press(editor, "cmd-i", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    assert_swapped(agents, editor, agents_frame, cx);
}

#[gpui::test]
async fn closing_the_editor_closes_idle_hidden_agents(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "quick fix", cx);
    press(agents.into(), "cmd-i", cx);
    let closed_windows = Rc::new(Cell::new(0));
    cx.update(|cx| {
        let closed_windows = closed_windows.clone();
        cx.on_window_closed(move |cx, _| {
            // What quits the app after its last window looks at this.
            if cx.windows().is_empty() {
                closed_windows.set(closed_windows.get() + 1);
            }
        })
        .detach();
    });
    cx.take_activations();

    cx.dispatch_action(editor, CloseWindow);
    cx.run_until_parked();
    assert!(!is_open(editor, cx));
    assert!(!is_open(agents.into(), cx), "nothing is left hidden");
    assert_eq!(closed_windows.get(), 1, "the last window is noticed");
    assert_eq!(cx.take_activations(), [], "the agents did not appear");
}

#[gpui::test]
async fn closing_the_editor_shows_agents_that_work(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "long task", cx);
    press(agents.into(), "cmd-i", cx);
    let editor_frame = frame(90., 70., 1100., 750.);
    cx.simulate_window_move(editor, editor_frame);
    assert!(!cx.is_window_on_screen(agents.into()));

    cx.dispatch_action(editor, CloseWindow);
    cx.run_until_parked();
    assert!(!is_open(editor, cx));
    assert!(cx.is_window_on_screen(agents.into()));
    assert_eq!(cx.window_bounds(agents.into()), editor_frame);
    assert_eq!(active_window(cx), Some(agents.into()));
}

#[gpui::test]
async fn full_screen_is_kept_when_switching(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    let editor_frame = cx.window_bounds(editor);
    let is_fullscreen = |window: AnyWindowHandle, cx: &mut TestAppContext| {
        window
            .update(cx, |_, window, _| window.is_fullscreen())
            .expect("the window is open")
    };
    let toggle_fullscreen = |window: AnyWindowHandle, cx: &mut TestAppContext| {
        window
            .update(cx, |_, window, _| window.toggle_fullscreen())
            .expect("the window is open");
    };
    toggle_fullscreen(editor, cx);

    press(editor, "cmd-i", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    assert!(is_fullscreen(agents, cx));
    assert_swapped(agents, editor, editor_frame, cx);
    press(agents, "cmd-i", cx);
    assert!(is_fullscreen(editor, cx));
    assert_swapped(editor, agents, editor_frame, cx);

    // The hidden window leaves full screen along with the one in its place.
    toggle_fullscreen(editor, cx);
    cx.run_until_parked();
    press(editor, "cmd-i", cx);
    assert!(!is_fullscreen(agents, cx));
    assert_swapped(agents, editor, editor_frame, cx);
}

#[gpui::test]
async fn agents_keep_running_while_their_window_is_hidden(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "long task", cx);
    let thread = active_thread(agents, cx);
    press(agents.into(), "cmd-i", cx);
    assert!(!cx.is_window_on_screen(agents.into()));

    cx.executor().advance_clock(CLOCK_TICK * 3);
    thread.update(cx, |thread, cx| {
        thread.push_notice("Still at work", false);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(thread.read_with(cx, |thread, _| thread.status.is_running()));
    assert!(!cx.is_window_on_screen(agents.into()));

    press(editor, "cmd-i", cx);
    assert_swapped(agents.into(), editor, cx.window_bounds(editor), cx);
}

fn project_activity(folder: &str, cx: &mut TestAppContext) -> Option<ActivityIndicatorKind> {
    cx.update(|cx| {
        cx.try_global::<AgentActivity>()
            .and_then(|activity| activity.project_activity(Path::new(folder)))
    })
}

#[gpui::test]
async fn closing_the_agents_with_the_keyboard_or_menu_asks_while_they_work(
    cx: &mut TestAppContext,
) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "long task", cx);
    assert_eq!(
        project_activity("/code/app", cx),
        Some(ActivityIndicatorKind::Running)
    );

    press(agents.into(), "cmd-shift-w", cx);
    assert!(is_open(agents.into(), cx));
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(active_thread(agents, cx).read_with(cx, |thread, _| thread.status.is_running()));

    // The menu's command finds nothing of the window on its way when nothing has focus.
    agents
        .update(cx, |_, window, cx| {
            window.blur(cx);
            window.dispatch_action(Box::new(CloseWindow), cx);
        })
        .expect("the agents window is open");
    cx.run_until_parked();
    assert!(is_open(agents.into(), cx));
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Stop and Close");
    cx.run_until_parked();
    assert!(!is_open(agents.into(), cx));
    assert_eq!(project_activity("/code/app", cx), None);
    assert_eq!(active_window(cx), Some(editor));

    // The same command still closes the editor.
    press(editor, "cmd-shift-w", cx);
    assert!(!is_open(editor, cx));
}

#[gpui::test]
async fn an_agents_window_closed_in_any_way_leaves_no_activity(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "long task", cx);
    agents
        .update(cx, |_, window, _| window.remove_window())
        .expect("the agents window is open");
    cx.run_until_parked();
    assert_eq!(project_activity("/code/app", cx), None);
}

/// Swaps from `agents` to `editor`, closes that and checks that the agents window took its place.
#[track_caller]
fn assert_kept_when_the_editor_closes(
    agents: WindowHandle<AgentsWindow>,
    editor: AnyWindowHandle,
    cx: &mut TestAppContext,
) {
    press(agents.into(), "cmd-i", cx);
    assert!(!cx.is_window_on_screen(agents.into()));
    press(editor, "cmd-shift-w", cx);
    assert!(!is_open(editor, cx));
    assert!(is_open(agents.into(), cx));
    assert!(cx.is_window_on_screen(agents.into()));
}

#[gpui::test]
async fn closing_the_editor_keeps_a_task_that_is_not_started(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    VisualTestContext::from_window(agents.into(), cx).simulate_input("a long description");
    assert_kept_when_the_editor_closes(agents, editor, cx);
    let prompt = agents
        .read_with(cx, |this, cx| this.prompt_editor.read(cx).text(cx))
        .expect("the agents window is open");
    assert_eq!(prompt, "a long description");
}

#[gpui::test]
async fn closing_the_editor_keeps_a_message_that_is_not_sent(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "quick fix", cx);
    VisualTestContext::from_window(agents.into(), cx).simulate_input("and then");
    press(agents.into(), "cmd-n", cx);
    assert_kept_when_the_editor_closes(agents, editor, cx);
}

#[gpui::test]
async fn closing_the_editor_keeps_a_session_that_starts(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    agents
        .update(cx, |this, _, _| this.starting = true)
        .expect("the agents window is open");
    assert_kept_when_the_editor_closes(agents, editor, cx);
}

#[gpui::test]
async fn quitting_asks_in_the_agents_window_while_they_work(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    let ask = |cx: &mut TestAppContext| {
        let answer = cx.update(confirm_stopping_agents);
        cx.run_until_parked();
        answer
    };
    assert!(ask(cx).await, "there is no agents window");

    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "quick fix", cx);
    press(agents.into(), "cmd-i", cx);
    assert!(ask(cx).await, "nothing works");
    assert!(!cx.is_window_on_screen(agents.into()));

    press(editor, "cmd-i", cx);
    press(agents.into(), "cmd-n", cx);
    start_session(agents, "/code/app", "long task", cx);
    press(agents.into(), "cmd-i", cx);
    for (button, agrees) in [("Cancel", false), ("Stop and Quit", true)] {
        assert!(!cx.is_window_on_screen(agents.into()));
        let answer = ask(cx);
        assert!(cx.has_pending_prompt());
        assert!(cx.is_window_on_screen(agents.into()), "the question shows");
        cx.simulate_prompt_answer(button);
        assert_eq!(answer.await, agrees);
        press(agents.into(), "cmd-i", cx);
    }
}

#[gpui::test]
async fn where_windows_cannot_swap_the_shortcut_still_switches(cx: &mut TestAppContext) {
    cx.simulate_no_window_places();
    let Setup { editor, .. } = setup(cx).await;

    press(editor, "cmd-i", cx);
    let agents: AnyWindowHandle = agents_window(cx).into();
    assert_eq!(active_window(cx), Some(agents));

    press(agents, "cmd-i", cx);
    assert_eq!(active_window(cx), Some(editor));
    assert!(is_open(agents, cx), "the agents go on behind the editor");

    press(editor, "cmd-i", cx);
    assert_eq!(active_window(cx), Some(agents));
    assert_eq!(AnyWindowHandle::from(agents_window(cx)), agents);
    for window in [editor, agents] {
        let visibility =
            VisualTestContext::from_window(window, cx).update(|window, _| window.visibility());
        assert_eq!(visibility, WindowVisibility::Visible, "neither is hidden");
    }
}

fn chosen_folder(cx: &mut TestAppContext) -> Option<PathBuf> {
    agents_window(cx)
        .read_with(cx, |this, _| this.selected_folder.clone())
        .expect("the agents window is open")
}

#[gpui::test]
async fn the_project_of_the_editor_is_filled_in_however_the_agents_open(cx: &mut TestAppContext) {
    let Setup { app_state, editor } = setup(cx).await;
    // As from the menu, when nothing in the editor has the focus.
    cx.update(|cx| crate::open_agents_window(Vec::new(), Some(editor), cx));
    cx.run_until_parked();
    assert_eq!(chosen_folder(cx), Some(PathBuf::from("/code/app")));

    let lib_editor = open_editor(&app_state, "/code/lib", frame(500., 300., 1200., 700.), cx).await;
    cx.update(|cx| crate::open_agents_window(Vec::new(), Some(lib_editor), cx));
    cx.run_until_parked();
    assert_eq!(
        chosen_folder(cx),
        Some(PathBuf::from("/code/lib")),
        "of several editors, the one the user came from counts"
    );

    agents_window(cx)
        .update(cx, |_, window, _| window.remove_window())
        .expect("the agents window is open");
    cx.run_until_parked();
    cx.update(|cx| crate::open_agents_window(Vec::new(), None, cx));
    cx.run_until_parked();
    assert!(chosen_folder(cx).is_some(), "without an active editor");
}

#[gpui::test]
async fn an_editor_without_a_folder_leaves_the_last_one_chosen(cx: &mut TestAppContext) {
    let Setup { app_state, editor } = setup(cx).await;
    press(editor, "cmd-i", cx);
    start_session(agents_window(cx), "/code/app", "quick fix", cx);
    agents_window(cx)
        .update(cx, |_, window, _| window.remove_window())
        .expect("the agents window is open");
    editor
        .update(cx, |_, window, _| window.remove_window())
        .expect("the editor is open");
    cx.run_until_parked();
    thread_store::tests::restart(cx);

    let file_editor = open_editor(
        &app_state,
        "/code/lib/lib.rs",
        frame(500., 300., 1200., 700.),
        cx,
    )
    .await;
    press(file_editor, "cmd-i", cx);
    assert_eq!(
        chosen_folder(cx),
        Some(PathBuf::from("/code/app")),
        "a file is no folder for an agent"
    );
}

#[gpui::test]
async fn the_agents_come_up_with_what_the_user_left(cx: &mut TestAppContext) {
    let Setup { editor, .. } = setup(cx).await;
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "quick fix", cx);
    let session = agents
        .read_with(cx, |this, _| this.active_session)
        .expect("the agents window is open");
    assert!(session.is_some());
    cx.executor().advance_clock(STATE_SAVE_DELAY);
    cx.run_until_parked();
    agents
        .update(cx, |_, window, _| window.remove_window())
        .expect("the agents window is open");
    cx.run_until_parked();
    crate::thread_store::tests::flush(cx);
    cx.update(crate::thread_store::ThreadStore::restart);

    let keystroke = gpui::Keystroke::parse("cmd-i").expect("a keystroke");
    cx.dispatch_keystroke(editor, keystroke);
    let agents = agents_window(cx);
    let deadline = cx.executor().now() + CONTENT_HOLD;
    while !cx.is_window_on_screen(agents.into()) {
        assert!(
            cx.is_window_on_screen(editor),
            "one of them is always there"
        );
        if !cx.executor().tick() {
            assert!(
                cx.executor().now() <= deadline,
                "the window is not kept waiting"
            );
            cx.executor().advance_clock(CONTENT_HOLD / 10);
        }
    }
    let shown = agents
        .read_with(cx, |this, _| this.active_session)
        .expect("the agents window is open");
    assert_eq!(shown, session, "it never shows the start page first");
    cx.run_until_parked();
}
