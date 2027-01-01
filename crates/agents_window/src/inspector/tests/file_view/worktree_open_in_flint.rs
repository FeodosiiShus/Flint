use super::super::{assert_bounds, draw};
use crate::AgentCommand;
use crate::AgentsServices;
use crate::AgentsWindow;
use crate::Harness;
use crate::agents_window_handle;
use crate::inspector::Inspector;
use crate::open_agents_window;
use crate::tests::TestServices;
use crate::thread::{AgentThread, ThreadEntry};
use crate::usage::UsageEnvironment;
use crate::usage::tests::FakeCommands;
use editor::{Bias, DiffViewStyle, EditorSettings};
use gpui::AnyWindowHandle;
use gpui::AppContext as _;
use gpui::Entity;
use gpui::Focusable as _;
use gpui::Modifiers;
use gpui::MouseButton;
use gpui::TestAppContext;
use gpui::VisualTestContext;
use gpui::WindowHandle;
use gpui::point;
use gpui::px;
use language::Point;
use project::Project;
use serde_json::json;
use settings::Settings as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use workspace::{AppState, MultiWorkspace, OpenOptions};

const WORKTREE: &str = "/code/worktree";
const COUPON: &str = "/code/worktree/src/cart/coupon.ts";
const TOTAL: &str = "/code/worktree/src/cart/total.ts";

async fn app_with_worktree(cx: &mut TestAppContext) -> (Arc<AppState>, AnyWindowHandle) {
    let app_state = cx.update(|cx| {
        let app_state = AppState::test(cx);
        cx.set_global(db::AppDatabase::test_new());
        release_channel::init(semver::Version::new(0, 0, 0), cx);
        editor::init(cx);
        workspace::init(app_state.clone(), cx);
        crate::init(cx);
        AppState::set_global(app_state.clone(), cx);
        let bindings = match settings::KeymapFile::load(
            include_str!("../../../../../../assets/keymaps/default-macos.json"),
            cx,
        ) {
            settings::KeymapFileLoadResult::Success { key_bindings }
            | settings::KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => key_bindings,
            settings::KeymapFileLoadResult::JsonParseFailure { error } => {
                panic!("the default keymap does not parse: {error}")
            }
        };
        cx.bind_keys(bindings);
        let launcher = crate::tests::window::echo_agent();
        cx.set_global(TestServices(Arc::new(move || AgentsServices {
            commands: FakeCommands::new([]),
            launcher: launcher.clone(),
            usage_environment: UsageEnvironment {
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
    let fs = app_state.fs.as_fake();
    fs.insert_tree("/code/app", json!({"a.rs": "a\n"})).await;
    fs.insert_tree("/code/other", json!({"other.rs": "other\n"}))
        .await;
    fs.insert_tree(
        "/code/worktree/src/cart",
        json!({"coupon.ts": "one\ntwo\nthree\nfour\n", "total.ts": "first\nsecond\nthird\n"}),
    )
    .await;
    let project = Project::test(app_state.fs.clone(), [Path::new("/code/app")], cx).await;
    let editor = cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
    editor
        .update(cx, |multi_workspace, window, cx| {
            let pane = multi_workspace.workspace().read(cx).active_pane().clone();
            window.focus(&pane.focus_handle(cx), cx);
            window.activate_window();
        })
        .expect("the editor is open");
    cx.run_until_parked();
    (app_state, editor.into())
}

fn open_agents(editor: AnyWindowHandle, cx: &mut TestAppContext) -> WindowHandle<AgentsWindow> {
    cx.update(|cx| open_agents_window(Vec::new(), Some(editor), cx));
    cx.run_until_parked();
    cx.update(|cx| agents_window_handle(cx))
        .expect("the agents window is open")
}

fn active_window(cx: &mut TestAppContext) -> Option<AnyWindowHandle> {
    cx.update(|cx| cx.active_window())
}

fn press(window: AnyWindowHandle, keystrokes: &str, cx: &mut TestAppContext) {
    VisualTestContext::from_window(window, cx).simulate_keystrokes(keystrokes);
    cx.run_until_parked();
}

fn start_session(agents: WindowHandle<AgentsWindow>, folder: &str, cx: &mut TestAppContext) {
    agents
        .update(cx, |this, _, cx| {
            this.installed = vec![(
                Harness::KiroCli,
                Some(AgentCommand {
                    program: PathBuf::from("/bin/kiro-cli"),
                    arguments: vec!["acp".to_string()],
                    environment: Vec::new(),
                }),
            )];
            this.selected_harness = Harness::KiroCli;
            this.select_folder(PathBuf::from(folder), cx);
        })
        .expect("the agents window is open");
    cx.run_until_parked();
    {
        let mut visual = VisualTestContext::from_window(agents.into(), cx);
        visual.simulate_input("quick fix");
        visual.run_until_parked();
    }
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
) -> Entity<AgentThread> {
    agents
        .read_with(cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .thread
                .clone()
        })
        .expect("the agents window is open")
}

fn add_answer(agents: WindowHandle<AgentsWindow>, text: &str, cx: &mut TestAppContext) -> usize {
    let thread = active_thread(agents, cx);
    let row = thread.read_with(cx, |thread, _| thread.shown_entries().len());
    let markdown = cx
        .update(|cx| cx.new(|cx| markdown::Markdown::new(text.to_string().into(), None, None, cx)));
    thread.update(cx, |thread, cx| {
        thread.entries.push(ThreadEntry::Assistant {
            text: text.to_string(),
            markdown,
        });
        cx.notify();
    });
    cx.run_until_parked();
    row
}

fn click_answer_link(agents: WindowHandle<AgentsWindow>, row: usize, cx: &mut TestAppContext) {
    let mut visual = VisualTestContext::from_window(agents.into(), cx);
    visual.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
    let selector = format!("timeline-row-content-{row}");
    let row_bounds = visual
        .debug_bounds_with_prefix(&selector)
        .into_iter()
        .find(|(painted, _)| painted == selector.as_str())
        .map(|(_, bounds)| bounds)
        .expect("the answer row is painted");
    let on_link = point(row_bounds.left() + px(24.), row_bounds.bottom() - px(11.));
    visual.simulate_mouse_move(on_link, None::<MouseButton>, Modifiers::none());
    visual.simulate_click(on_link, Modifiers::none());
    visual.run_until_parked();
}

fn show_changes(agents: WindowHandle<AgentsWindow>, cx: &mut TestAppContext) -> Entity<Inspector> {
    let inspector = agents
        .update(cx, |this, window, cx| {
            let view = this
                .active_session()
                .expect("a session is active")
                .view
                .clone();
            view.update(cx, |view, cx| {
                view.show_panel(window, cx);
                view.review_panel().expect("the panel is open").clone()
            })
        })
        .expect("the agents window is open");
    cx.run_until_parked();
    inspector
}

fn visible_folders(editor: AnyWindowHandle, cx: &mut TestAppContext) -> Vec<PathBuf> {
    editor
        .downcast::<MultiWorkspace>()
        .expect("an editor window")
        .read_with(cx, |multi_workspace, cx| {
            let workspace = multi_workspace.workspace().read(cx);
            workspace
                .visible_worktrees(cx)
                .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
                .collect()
        })
        .expect("the editor is open")
}

fn project_roots(editor: AnyWindowHandle, cx: &mut TestAppContext) -> Vec<Vec<PathBuf>> {
    editor
        .downcast::<MultiWorkspace>()
        .expect("an editor window")
        .read_with(cx, |multi_workspace, cx| {
            multi_workspace
                .workspaces()
                .map(|workspace| {
                    let workspace = workspace.read(cx);
                    workspace
                        .visible_worktrees(cx)
                        .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
                        .collect()
                })
                .collect()
        })
        .expect("the editor is open")
}

fn active_editor(editor: AnyWindowHandle, cx: &mut TestAppContext) -> (PathBuf, u32) {
    editor
        .downcast::<MultiWorkspace>()
        .expect("an editor window")
        .update(cx, |multi_workspace, window, cx| {
            let workspace = multi_workspace.workspace().read(cx);
            let path = workspace
                .active_item(cx)
                .and_then(|item| item.project_path(cx))
                .and_then(|path| workspace.project().read(cx).absolute_path(&path, cx))
                .expect("a file is open in the editor");
            let editor_item = workspace
                .active_item_as::<editor::Editor>(cx)
                .expect("the editor is open");
            let row = editor_item.update(cx, |editor, cx| {
                let snapshot = editor.snapshot(window, cx);
                editor
                    .selections
                    .newest::<Point>(&snapshot.display_snapshot)
                    .head()
                    .row
            });
            (path, row)
        })
        .expect("the editor is open")
}

fn set_unified_diff(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut settings = EditorSettings::get_global(cx).clone();
        settings.diff_view_style = DiffViewStyle::Unified;
        settings.minimum_split_diff_width = 100.;
        EditorSettings::override_global(settings, cx);
    });
}

fn diff_line_position(
    inspector: &Entity<Inspector>,
    file: &Path,
    row: u32,
    cx: &mut VisualTestContext,
) -> gpui::Point<gpui::Pixels> {
    let bounds = assert_bounds(cx, "inspector-changes-document");
    let rhs = inspector.read_with(cx, |inspector, cx| {
        inspector
            .folder
            .view
            .read(cx)
            .editor()
            .read(cx)
            .rhs_editor()
            .clone()
    });
    rhs.update_in(cx, |rhs, window, cx| {
        let (font_id, line_height, font_size) = {
            let style = rhs.style(cx);
            (
                window.text_system().resolve_font(&style.text.font()),
                style.text.line_height_in_pixels(window.rem_size()),
                style.text.font_size.to_pixels(window.rem_size()),
            )
        };
        let multibuffer = rhs.buffer().clone();
        let multibuffer_snapshot = multibuffer.read(cx).snapshot(cx);
        let target_id = multibuffer_snapshot
            .excerpts()
            .find_map(|excerpt| {
                let id = excerpt.context.start.buffer_id;
                let buffer = multibuffer_snapshot.buffer_for_id(id)?;
                (buffer.file()?.full_path(cx).as_path() == file).then_some(id)
            })
            .expect("the file is shown");
        let mut multibuffer_point = None;
        for row_index in 0..=multibuffer_snapshot.max_point().row {
            if let Some((buffer, buffer_point)) =
                multibuffer_snapshot.point_to_buffer_point(Point::new(row_index, 0))
                && buffer.remote_id() == target_id
                && buffer_point.row == row
            {
                multibuffer_point = Some(Point::new(row_index, 0));
                break;
            }
        }
        let multibuffer_point = multibuffer_point.expect("the line is shown");
        let editor_snapshot = rhs.snapshot(window, cx);
        let gutter = editor_snapshot.gutter_dimensions(font_id, font_size, window, cx);
        let display_point = editor_snapshot.point_to_display_point(multibuffer_point, Bias::Left);
        let relative = rhs
            .display_to_pixel_point(display_point, &editor_snapshot, window, cx)
            .expect("the line is visible");
        bounds.origin
            + point(gutter.width, gpui::Pixels::ZERO)
            + relative
            + point(gpui::Pixels::ZERO, line_height * 0.5)
    })
}

#[gpui::test]
async fn a_file_link_in_a_worktree_session_opens_the_worktree_project_at_the_linked_line(
    cx: &mut TestAppContext,
) {
    let (app_state, editor) = app_with_worktree(cx).await;
    let agents = open_agents(editor, cx);
    start_session(agents, WORKTREE, cx);
    let link_row = add_answer(agents, "[wide wide link](src/cart/coupon.ts:3)", cx);

    click_answer_link(agents, link_row, cx);
    assert_eq!(active_window(cx), Some(editor));
    assert_eq!(visible_folders(editor, cx), [PathBuf::from(WORKTREE)]);
    assert_eq!(active_editor(editor, cx), (PathBuf::from(COUPON), 2));

    let other_project = Project::test(app_state.fs.clone(), [Path::new("/code/other")], cx).await;
    editor
        .downcast::<MultiWorkspace>()
        .expect("an editor window")
        .update(cx, |multi_workspace, window, cx| {
            multi_workspace.test_add_workspace(other_project, window, cx);
        })
        .expect("the editor is open");
    cx.run_until_parked();
    assert_eq!(visible_folders(editor, cx), [PathBuf::from("/code/other")]);

    let agents = open_agents(editor, cx);
    let link_row = add_answer(agents, "[wide wide link](src/cart/total.ts:2)", cx);
    click_answer_link(agents, link_row, cx);
    assert_eq!(active_window(cx), Some(editor));
    assert_eq!(visible_folders(editor, cx), [PathBuf::from(WORKTREE)]);
    assert_eq!(active_editor(editor, cx), (PathBuf::from(TOTAL), 1));
    let mut worktree_projects = 0;
    for roots in project_roots(editor, cx) {
        if roots.len() == 1 && roots[0].as_path() == Path::new(WORKTREE) {
            worktree_projects += 1;
        }
    }
    assert_eq!(worktree_projects, 1, "the worktree is one project");
}

#[gpui::test]
async fn open_in_flint_on_a_diff_line_opens_the_worktree_project_at_that_line(
    cx: &mut TestAppContext,
) {
    let (_app_state, editor) = app_with_worktree(cx).await;
    set_unified_diff(cx);
    let agents = open_agents(editor, cx);
    start_session(agents, WORKTREE, cx);
    let thread = active_thread(agents, cx);
    thread.update(cx, |thread, cx| {
        thread.set_changed_texts(
            &[(
                COUPON,
                Some("one\nremoved\ntwo\nthree\nfour\n"),
                "one\ntwo\nthree\nfour\n",
            )],
            cx,
        );
    });
    cx.run_until_parked();
    let inspector = show_changes(agents, cx);
    let mut visual = VisualTestContext::from_window(agents.into(), cx);
    draw(&mut visual);
    draw(&mut visual);

    let position = diff_line_position(&inspector, Path::new(COUPON), 3, &mut visual);
    visual.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    visual.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    visual.run_until_parked();
    draw(&mut visual);
    let open_in_flint = assert_bounds(&mut visual, "MENU_ITEM-Open in Flint");
    visual.simulate_click(open_in_flint.center(), Modifiers::none());
    visual.run_until_parked();
    drop(visual);

    assert_eq!(active_window(cx), Some(editor));
    assert_eq!(visible_folders(editor, cx), [PathBuf::from(WORKTREE)]);
    assert_eq!(active_editor(editor, cx), (PathBuf::from(COUPON), 3));
}

#[gpui::test]
async fn open_in_flint_from_the_inspector_uses_the_thread_project(cx: &mut TestAppContext) {
    let (_app_state, editor) = app_with_worktree(cx).await;
    let agents = open_agents(editor, cx);
    start_session(agents, WORKTREE, cx);
    let inspector = show_changes(agents, cx);
    agents
        .update(cx, |_, window, cx| {
            inspector.update(cx, |inspector, cx| {
                inspector.open_file(PathBuf::from(COUPON), window, cx);
            });
        })
        .expect("the agents window is open");
    cx.run_until_parked();

    let mut visual = VisualTestContext::from_window(agents.into(), cx);
    draw(&mut visual);
    draw(&mut visual);
    let open_in_flint = assert_bounds(&mut visual, "inspector-open-in-flint");
    visual.simulate_click(open_in_flint.center(), Modifiers::none());
    visual.run_until_parked();
    drop(visual);

    assert_eq!(active_window(cx), Some(editor));
    assert_eq!(visible_folders(editor, cx), [PathBuf::from(WORKTREE)]);
    assert_eq!(active_editor(editor, cx), (PathBuf::from(COUPON), 0));
}

#[gpui::test]
async fn opened_item_for_path_picks_the_requested_file_among_restored_tabs(
    cx: &mut TestAppContext,
) {
    let (app_state, _editor) = app_with_worktree(cx).await;
    let project = Project::test(app_state.fs.clone(), [Path::new(WORKTREE)], cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let open_total = window
        .update(cx, |multi_workspace, window, cx| {
            let workspace = multi_workspace.workspace().clone();
            workspace.update(cx, |workspace, cx| {
                workspace.open_abs_path(PathBuf::from(TOTAL), OpenOptions::default(), window, cx)
            })
        })
        .expect("the workspace window is open");
    let total = open_total.await.expect("total.ts opens");
    let open_coupon = window
        .update(cx, |multi_workspace, window, cx| {
            let workspace = multi_workspace.workspace().clone();
            workspace.update(cx, |workspace, cx| {
                workspace.open_abs_path(PathBuf::from(COUPON), OpenOptions::default(), window, cx)
            })
        })
        .expect("the workspace window is open");
    let coupon = open_coupon.await.expect("coupon.ts opens");
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the workspace window is open");

    let selected = cx.update(|cx| {
        let restored_tabs = vec![
            Some(Ok(total)),
            Some(Err(anyhow::anyhow!("a restored tab failed"))),
            None,
            Some(Ok(coupon)),
        ];
        crate::open_in_editor::opened_item_for_path(
            restored_tabs,
            &workspace,
            Path::new(COUPON),
            cx,
        )
    });
    let selected = selected.expect("the requested file is chosen among the restored tabs");
    let selected_path = cx.update(|cx| {
        let workspace = workspace.read(cx);
        let project = workspace.project().read(cx);
        let project_path = selected
            .project_path(cx)
            .expect("the chosen item has a path");
        project
            .absolute_path(&project_path, cx)
            .expect("the path resolves")
    });
    assert_eq!(selected_path, PathBuf::from(COUPON));
}
