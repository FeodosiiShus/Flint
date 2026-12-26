use std::{cell::Cell, collections::BTreeSet, path::Path, rc::Rc, sync::Arc, time::Duration};

use fs::FakeFs;
use git_ui::branch_operations::push_dialog::PushDialog;
use gpui::{
    Action, App, AppContext as _, AssetSource as _, BorrowAppContext as _, Bounds, Context, Entity,
    EventEmitter, FocusHandle, Focusable, IntoElement, Modifiers, MouseButton, Pixels, Point,
    Render, SharedString, Size, TestAppContext, TestDispatcher, VisualTestContext, Window, div,
    point, prelude::*, px, size,
};
use serde_json::json;
use settings::{SettingsStore, UiDensity};
use ui::{IconName, IslandMetrics, SurfaceKind};
use util::{path, rel_path::rel_path};
use workspace::{
    Item, MultiWorkspace, SaveIntent, SplitDirection, Workspace,
    dock::{DockPosition, Panel, PanelEvent},
};

use super::tests::init_test;
use super::ui_standard_tests::{
    LONG_BRANCH, Project, bounds_of, close_everything, configure, open_project_with,
    repository_context,
};

const WINDOW_SIZES: [(f32, f32); 4] = [(700., 500.), (1100., 720.), (1728., 1050.), (2560., 1300.)];
const SCALE_FACTORS: [f32; 3] = [1., 1.5, 2.];
const UI_FONT_SIZES: [f32; 3] = [12., 15., 20.];
const DENSITIES: [UiDensity; 2] = [UiDensity::Compact, UiDensity::Default];
const PROJECT_ROOT: &str = path!("/ui-standard");
const SECOND_PROJECT_ROOT: &str = path!("/second-project");
const PICTURE_DIRECTORY: &str = path!("/pictures");
const PICTURE_OPACITY_PERCENT: u32 = 40;
const PICTURE_OPACITY: f32 = 0.4;
const CHANGED_NOTES: usize = 12;
const SETTLE: Duration = Duration::from_millis(500);
const FRAMES_UNTIL_A_MENU_TAKES_FOCUS: usize = 2;
const ISLANDS: [&str; 6] = [
    "tool_window_bar_left",
    "tool_window_left",
    "center_island",
    "tool_window_right",
    "tool_window_bottom",
    "tool_window_bar_right",
];

#[derive(Clone, Copy, Debug)]
struct Configuration {
    window: Size<Pixels>,
    scale: f32,
    ui_font_size: f32,
    density: UiDensity,
}

const DEFAULT_CONFIGURATION: Configuration = Configuration {
    window: Size {
        width: px(1100.),
        height: px(720.),
    },
    scale: 2.,
    ui_font_size: 15.,
    density: UiDensity::Default,
};

fn matrix() -> impl Iterator<Item = Configuration> {
    (0..WINDOW_SIZES.len()).flat_map(|size_index| {
        (0..SCALE_FACTORS.len()).map(move |scale_index| {
            let (width, height) = WINDOW_SIZES[size_index];
            Configuration {
                window: size(px(width), px(height)),
                scale: SCALE_FACTORS[scale_index],
                ui_font_size: UI_FONT_SIZES[(size_index + scale_index) % UI_FONT_SIZES.len()],
                density: DENSITIES
                    [(size_index * SCALE_FACTORS.len() + scale_index) % DENSITIES.len()],
            }
        })
    })
}

fn apply(project: &mut Project, configuration: Configuration) {
    project.cx.simulate_resize(configuration.window);
    configure(
        project,
        configuration.ui_font_size,
        configuration.scale,
        configuration.density,
    );
    settle(project);
}

fn headless_renderer() -> anyhow::Result<Option<Box<dyn gpui::PlatformHeadlessRenderer>>> {
    if cfg!(target_os = "macos") {
        gpui_platform::current_headless_renderer()
    } else {
        Ok(None)
    }
}

fn run_design_test(test: impl AsyncFnOnce(&mut TestAppContext)) {
    run_design_test_with_renderer(headless_renderer, test);
}

fn run_design_test_with_renderer(
    renderer: fn() -> anyhow::Result<Option<Box<dyn gpui::PlatformHeadlessRenderer>>>,
    test: impl AsyncFnOnce(&mut TestAppContext),
) {
    let dispatcher = TestDispatcher::new(0);
    let mut cx = TestAppContext::build_with_headless_renderer(
        dispatcher.clone(),
        None,
        gpui_platform::current_text_system(),
        Arc::new(assets::Assets),
        renderer,
    );
    let executor = cx.foreground_executor().clone();
    executor.block_test(test(&mut cx));
    cx.run_until_parked();
    cx.update(|cx| {
        cx.background_executor().forbid_parking();
        cx.quit();
    });
    cx.run_until_parked();
    drop(cx);
    dispatcher.drain_tasks();
}

fn long_text(label: &str) -> String {
    (0..60)
        .map(|line| format!("{label} {line}: the quick brown fox jumps over the lazy dog\n"))
        .collect()
}

async fn open_design_project(cx: &mut TestAppContext) -> (Project, Arc<FakeFs>) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        assets::Assets
            .load_fonts(cx)
            .expect("the bundled fonts load")
    });
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    cx.update(|cx| {
        diagnostics::init(cx);
        language_tools::init(cx);
        search_everywhere::init(cx);
        let themes = theme::ThemeRegistry::global(cx);
        for theme_path in ["themes/eva/eva.json", "themes/one/one.json"] {
            let theme = assets::Assets
                .load(theme_path)
                .expect("the asset source answers")
                .expect("the theme is bundled");
            theme_settings::load_user_theme(&themes, &theme).expect("the theme parses");
        }
        theme_settings::reload_theme(cx);
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                let terminal = settings.terminal.get_or_insert_default();
                terminal.project.shell = Some(settings::Shell::Program("/bin/cat".into()));
                terminal.blinking = Some(settings::TerminalBlink::Off);
                settings.editor.cursor_blink = Some(false);
            });
        });
    });
    let mut project = open_project_with(cx, app_state).await;
    add_design_files(&mut project, &fs).await;
    (project, fs)
}

async fn add_design_files(project: &mut Project, fs: &FakeFs) {
    let root = Path::new(PROJECT_ROOT);
    let long_files = [
        ("long_a.txt", long_text("alpha")),
        ("long_b.txt", long_text("omega bravo charlie")),
    ];
    let notes = (0..CHANGED_NOTES)
        .map(|index| format!("notes-{index:02}.txt"))
        .collect::<Vec<_>>();
    let mut head = vec![
        ("src/main.rs", "fn main() {}\n".to_string()),
        ("src/lib.rs", "pub fn lib() {}\n".to_string()),
    ];
    for (name, contents) in &long_files {
        fs.insert_file(root.join(name), contents.clone().into_bytes())
            .await;
        head.push((*name, contents.clone()));
    }
    for name in &notes {
        fs.insert_file(root.join(name), b"changed\n".to_vec()).await;
        head.push((name.as_str(), "original\n".to_string()));
    }
    fs.set_head_and_index_for_repo(&root.join(".git"), &head);
    project.cx.run_until_parked();
    settle(project);
}

fn settle(project: &mut Project) {
    for _ in 0..FRAMES_UNTIL_A_MENU_TAKES_FOCUS {
        project.cx.run_until_parked();
        project
            .cx
            .update(|window, cx| window.simulate_next_frame(cx));
    }
    project.cx.executor().advance_clock(SETTLE);
    project.cx.run_until_parked();
}

fn redraw(project: &mut Project) {
    project.cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn viewport(project: &mut Project) -> Size<Pixels> {
    project.cx.update(|window, _| window.viewport_size())
}

fn find_bounds(project: &mut Project, selector: &str) -> Option<Bounds<Pixels>> {
    project
        .cx
        .debug_bounds_with_prefix(selector)
        .into_iter()
        .rev()
        .find(|(name, _)| name == selector)
        .map(|(_, bounds)| bounds)
}

#[track_caller]
fn painted(project: &mut Project, selector: &str) -> Bounds<Pixels> {
    find_bounds(project, selector).unwrap_or_else(|| panic!("{selector} is painted"))
}

fn click_at(project: &mut Project, position: Point<Pixels>) {
    project.cx.simulate_click(position, Modifiers::none());
    settle(project);
}

#[track_caller]
fn click(project: &mut Project, selector: &str) {
    let position = painted(project, selector).center();
    click_at(project, position);
}

fn dispatch(project: &mut Project, action: impl Action) {
    project.cx.dispatch_action(action);
    settle(project);
}

fn neutral_position(project: &mut Project) -> Point<Pixels> {
    let viewport = viewport(project);
    point(viewport.width / 2., viewport.height - px(1.))
}

fn leave(project: &mut Project) {
    let position = neutral_position(project);
    project
        .cx
        .simulate_mouse_move(position, None, Modifiers::none());
}

fn close_all(project: &mut Project) {
    close_everything(project);
    project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            workspace.close_all_docks(window, cx)
        });
    leave(project);
    settle(project);
}

fn focus_panel<T: Panel>(project: &mut Project) {
    project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            workspace.focus_panel::<T>(window, cx);
        });
}

fn dock_state(project: &mut Project, position: DockPosition) -> (bool, Option<usize>) {
    project.workspace.read_with(&project.cx, |workspace, cx| {
        let dock = workspace.dock_at_position(position).read(cx);
        (dock.is_open(), dock.active_panel_index())
    })
}

fn island_selector(position: DockPosition) -> &'static str {
    match position {
        DockPosition::Left => "tool_window_left",
        DockPosition::Bottom => "tool_window_bottom",
        DockPosition::Right => "tool_window_right",
    }
}

fn tool_window_buttons(project: &mut Project) -> Vec<(String, DockPosition, usize)> {
    let mut buttons = project
        .cx
        .debug_bounds_with_prefix("tool_window_button_")
        .into_iter()
        .filter_map(|(selector, _)| {
            let (position, index) = selector
                .strip_prefix("tool_window_button_")?
                .split_once('_')?;
            let position = [
                DockPosition::Left,
                DockPosition::Bottom,
                DockPosition::Right,
            ]
            .into_iter()
            .find(|candidate| island_selector(*candidate).ends_with(position))?;
            let index = index.parse::<usize>().ok()?;
            Some((selector, position, index))
        })
        .collect::<Vec<_>>();
    buttons.sort_by(|left, right| left.0.cmp(&right.0));
    buttons.dedup_by(|left, right| left.0 == right.0);
    buttons
}

fn surfaces(project: &mut Project) -> Vec<(String, Bounds<Pixels>)> {
    project.cx.debug_bounds_with_prefix("SURFACE-")
}

fn popups(project: &mut Project) -> Vec<(String, Bounds<Pixels>)> {
    surfaces(project)
        .into_iter()
        .filter(|(name, _)| {
            name == SurfaceKind::Popup.debug_selector()
                || name == SurfaceKind::Dialog.debug_selector()
        })
        .collect()
}

#[track_caller]
fn assert_inside_window(project: &mut Project, bounds: Bounds<Pixels>, what: &str) {
    let viewport = viewport(project);
    assert!(
        bounds.left() >= px(-0.5)
            && bounds.top() >= px(-0.5)
            && bounds.right() <= viewport.width + px(0.5)
            && bounds.bottom() <= viewport.height + px(0.5),
        "{what} stays inside the window: {bounds:?} in {viewport:?}"
    );
}

#[track_caller]
fn assert_surfaces_inside_window(project: &mut Project, what: &str) {
    assert!(!popups(project).is_empty(), "{what} opens a surface");
    for (name, bounds) in surfaces(project) {
        assert_inside_window(project, bounds, &format!("{name} of {what}"));
    }
}

#[track_caller]
fn dismiss_popups(project: &mut Project) {
    for _ in 0..3 {
        if popups(project).is_empty() {
            break;
        }
        dispatch(project, menu::Cancel);
    }
    let left = popups(project);
    assert!(left.is_empty(), "every popup closes: {left:?}");
}

#[track_caller]
fn branch_trigger(project: &mut Project) -> Bounds<Pixels> {
    let widget = bounds_of(project, "title_bar_worktree_and_branch");
    project
        .cx
        .debug_bounds_with_prefix("TOOLBAR_WIDGET-")
        .into_iter()
        .map(|(_, bounds)| bounds)
        .filter(|bounds| widget.contains(&bounds.center()))
        .max_by(|left, right| left.left().cmp(&right.left()))
        .expect("the title bar shows the branch widget")
}

fn open_branches_popup(project: &mut Project) -> Bounds<Pixels> {
    let trigger = branch_trigger(project);
    click_at(project, trigger.center());
    painted(project, "branches-popup")
}

fn open_ref_menu(project: &mut Project) -> Bounds<Pixels> {
    project.cx.simulate_input("main");
    settle(project);
    let (_, arrow) = project
        .cx
        .debug_bounds_with_prefix("branches-popup-ref-arrow-")
        .into_iter()
        .next()
        .expect("a branch row shows its menu arrow");
    click_at(project, arrow.center());
    let popup = painted(project, "branches-popup");
    popups(project)
        .into_iter()
        .map(|(_, bounds)| bounds)
        .find(|bounds| *bounds != popup)
        .expect("the ref menu opens")
}

fn pane_item_index(project: &mut Project, relative: &str) -> Option<usize> {
    project.workspace.read_with(&project.cx, |workspace, cx| {
        workspace.active_pane().read(cx).items().position(|item| {
            item.project_path(cx)
                .is_some_and(|path| path.path.as_unix_str() == relative)
        })
    })
}

fn tab_bounds(project: &mut Project, relative: &str) -> Bounds<Pixels> {
    let index = pane_item_index(project, relative)
        .unwrap_or_else(|| panic!("{relative} is open in the active pane"));
    painted(project, &format!("TAB-{index}"))
}

fn active_file(project: &mut Project) -> Option<String> {
    project.workspace.read_with(&project.cx, |workspace, cx| {
        workspace
            .active_item(cx)?
            .project_path(cx)
            .map(|path| path.path.as_unix_str().to_string())
    })
}

async fn open_file(project: &mut Project, relative: &str) {
    let open = project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            workspace.open_abs_path(
                Path::new(PROJECT_ROOT).join(relative),
                workspace::OpenOptions::default(),
                window,
                cx,
            )
        });
    open.await.expect("the file opens");
    settle(project);
}

fn close_active_item(project: &mut Project) {
    project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            let pane = workspace.active_pane().clone();
            pane.update(cx, |pane, cx| {
                if let Some(item) = pane.active_item() {
                    pane.close_item_by_id(item.item_id(), SaveIntent::Skip, window, cx)
                        .detach();
                }
            });
        });
    settle(project);
}

fn project_panel_row(project: &mut Project, relative: &str) -> Bounds<Pixels> {
    let entry_id = project
        .workspace
        .read_with(&project.cx, |workspace, cx| {
            let worktree = workspace.project().read(cx).visible_worktrees(cx).next()?;
            worktree
                .read(cx)
                .entry_for_path(rel_path(relative))
                .map(|entry| entry.id.to_usize())
        })
        .unwrap_or_else(|| panic!("{relative} is in the worktree"));
    painted(project, &format!("project_panel_row_{entry_id}"))
}

fn multi_workspace(project: &mut Project) -> Entity<MultiWorkspace> {
    project
        .cx
        .update(|window, _| window.root::<MultiWorkspace>().flatten())
        .expect("the window holds a multi workspace")
}

fn active_workspace(project: &mut Project) -> Entity<Workspace> {
    let multi_workspace = multi_workspace(project);
    multi_workspace.read_with(&project.cx, |multi_workspace, _| {
        multi_workspace.workspace().clone()
    })
}

fn activate(project: &mut Project, workspace: &Entity<Workspace>) {
    let multi_workspace = multi_workspace(project);
    multi_workspace.update_in(&mut project.cx, |multi_workspace, window, cx| {
        multi_workspace.activate(workspace.clone(), None, window, cx);
    });
}

async fn add_second_project(project: &mut Project, fs: &Arc<FakeFs>) -> Entity<Workspace> {
    fs.insert_tree(
        SECOND_PROJECT_ROOT,
        json!({ "other.txt": long_text("second project") }),
    )
    .await;
    let second = project::Project::test(
        fs.clone(),
        [Path::new(SECOND_PROJECT_ROOT)],
        &mut project.cx,
    )
    .await;
    let multi_workspace = multi_workspace(project);
    let workspace = multi_workspace.update_in(&mut project.cx, |multi_workspace, window, cx| {
        multi_workspace.test_add_workspace(second, window, cx)
    });
    settle(project);
    workspace
}

#[track_caller]
fn click_project_tab(project: &mut Project, title: &str) {
    let tabs = painted(project, "title_bar_project_tabs");
    let tab = painted(project, &format!("PROJECT_TAB-{title}"));
    let visible = tab.intersect(&tabs);
    assert!(
        visible.size.width > px(0.) && visible.size.height > px(0.),
        "the {title} project tab can be reached: {tab:?} in {tabs:?}"
    );
    click_at(project, visible.center());
}

fn drag(project: &mut Project, selector: &str, offset: Point<Pixels>) {
    let start = painted(project, selector).center();
    let halfway = start + point(offset.x / 2., offset.y / 2.);
    project
        .cx
        .simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    project
        .cx
        .simulate_mouse_move(halfway, Some(MouseButton::Left), Modifiers::none());
    project
        .cx
        .simulate_mouse_move(start + offset, Some(MouseButton::Left), Modifiers::none());
    project
        .cx
        .simulate_mouse_up(start + offset, MouseButton::Left, Modifiers::none());
    settle(project);
}

#[test]
fn every_tool_window_button_opens_and_closes_its_panel() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        for configuration in matrix() {
            apply(&mut project, configuration);
            close_all(&mut project);
            let buttons = tool_window_buttons(&mut project);
            assert_eq!(
                buttons.len(),
                7,
                "every tool window has a button at {configuration:?}: {buttons:?}"
            );
            for (selector, position, index) in buttons {
                let island = island_selector(position);
                click(&mut project, &selector);
                assert_eq!(
                    dock_state(&mut project, position),
                    (true, Some(index)),
                    "{selector} opens its panel at {configuration:?}"
                );
                painted(&mut project, island);
                click(&mut project, &selector);
                assert!(
                    !dock_state(&mut project, position).0,
                    "{selector} closes its panel at {configuration:?}"
                );
                assert!(
                    find_bounds(&mut project, island).is_none(),
                    "{island} leaves the screen at {configuration:?}"
                );
            }
        }
    });
}

#[test]
fn the_more_button_opens_its_menu() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        for configuration in matrix() {
            apply(&mut project, configuration);
            close_all(&mut project);
            click(&mut project, "tool_window_more_button");
            assert!(
                !project.cx.debug_bounds_with_prefix("MENU_ITEM-").is_empty(),
                "the More menu lists the tool windows at {configuration:?}"
            );
            assert_surfaces_inside_window(
                &mut project,
                &format!("the More menu at {configuration:?}"),
            );
            dismiss_popups(&mut project);
        }
    });
}

#[test]
fn the_branch_widget_opens_the_branches_popup_and_its_ref_menu_beside_it() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        for configuration in matrix() {
            apply(&mut project, configuration);
            close_all(&mut project);
            let popup = open_branches_popup(&mut project);
            assert_inside_window(
                &mut project,
                popup,
                &format!("the branches popup at {configuration:?}"),
            );
            let menu = open_ref_menu(&mut project);
            let popup = painted(&mut project, "branches-popup");
            assert_inside_window(
                &mut project,
                menu,
                &format!("the ref menu at {configuration:?}"),
            );
            let room = (viewport(&mut project).width - popup.right()).max(popup.left());
            if room >= menu.size.width + px(8.) {
                let overlap = menu.right().min(popup.right()) - menu.left().max(popup.left());
                assert!(
                    overlap <= px(4.),
                    "the ref menu opens beside the branches popup at {configuration:?}: {menu:?} over {popup:?}"
                );
            }
            dismiss_popups(&mut project);
        }
    });
}

#[test]
fn the_title_bar_search_field_opens_search_everywhere() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        for configuration in matrix() {
            apply(&mut project, configuration);
            close_all(&mut project);
            click(&mut project, "title_bar_search_field");
            assert!(
                project.workspace.read_with(&project.cx, |workspace, cx| {
                    workspace
                        .active_modal::<search_everywhere::SearchEverywhere>(cx)
                        .is_some()
                }),
                "the search field opens Search Everywhere at {configuration:?}"
            );
            assert_surfaces_inside_window(
                &mut project,
                &format!("Search Everywhere at {configuration:?}"),
            );
            dismiss_popups(&mut project);
        }
    });
}

#[test]
fn project_tabs_switch_projects_when_clicked() {
    run_design_test(async |cx| {
        let (mut project, fs) = open_design_project(cx).await;
        let first = project.workspace.clone();
        let second = add_second_project(&mut project, &fs).await;
        for configuration in matrix() {
            activate(&mut project, &first);
            apply(&mut project, configuration);
            click_project_tab(&mut project, "second-project");
            assert_eq!(
                active_workspace(&mut project),
                second,
                "the tab switches to the second project at {configuration:?}"
            );
            click_project_tab(&mut project, "ui-standard");
            assert_eq!(
                active_workspace(&mut project),
                first,
                "the tab switches back at {configuration:?}"
            );
        }
    });
}

fn add_terminal_tab(
    project: &mut Project,
    workspace: &Entity<Workspace>,
) -> Entity<terminal::Terminal> {
    let terminal = project.cx.update(|window, cx| {
        let terminal = cx.new(|cx| {
            terminal::TerminalBuilder::new_display_only(
                terminal::terminal_settings::CursorShape::default(),
                terminal::terminal_settings::AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                util::paths::PathStyle::local(),
            )
            .subscribe(cx)
        });
        let pane = workspace.read(cx).active_pane().clone();
        let workspace_project = workspace.read(cx).project().downgrade();
        let terminal_view = cx.new(|cx| {
            terminal_view::TerminalView::new(
                terminal.clone(),
                workspace.downgrade(),
                None,
                workspace_project,
                window,
                cx,
            )
        });
        pane.update(cx, |pane, cx| {
            pane.add_item(Box::new(terminal_view), true, false, None, window, cx);
        });
        terminal
    });
    settle(project);
    terminal
}

fn simulate_terminal_command(
    project: &mut Project,
    terminal: &Entity<terminal::Terminal>,
    command: &str,
    title: &str,
) {
    terminal.update(&mut project.cx, |terminal, cx| {
        terminal.simulate_foreground_command(command, title, cx)
    });
    settle(project);
}

#[test]
fn activity_indicators_move_without_redrawing_the_window() {
    const DOTS_PER_INDICATOR: usize = 5;
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        let workspace = project.workspace.clone();
        apply(&mut project, DEFAULT_CONFIGURATION);
        project
            .cx
            .update(|window, _| window.set_platform_composites_orbits(true));
        let terminal = add_terminal_tab(&mut project, &workspace);
        simulate_terminal_command(&mut project, &terminal, "omp", "π ⠙ Fix login");

        let assert_composited = |project: &mut Project, terminal_tab: &str| {
            redraw(project);
            let (composited, scene_driven) = project.cx.update(|window, _| {
                (
                    window.composited_orbits().len(),
                    window.has_scene_driven_orbits(),
                )
            });
            assert_eq!(
                composited,
                2 * DOTS_PER_INDICATOR,
                "the project tab and the {terminal_tab} terminal tab hand their dots over"
            );
            assert!(
                !scene_driven,
                "no dot of the {terminal_tab} terminal tab makes the window present frames"
            );
        };
        assert_composited(&mut project, "active");

        open_file(&mut project, "long_a.txt").await;
        assert_composited(&mut project, "background");
    });
}

#[test]
fn an_agent_in_a_terminal_tab_shows_on_its_project_tab() {
    run_design_test(async |cx| {
        let (mut project, fs) = open_design_project(cx).await;
        let first = project.workspace.clone();
        let second = add_second_project(&mut project, &fs).await;
        activate(&mut project, &first);
        apply(&mut project, DEFAULT_CONFIGURATION);
        let terminal = add_terminal_tab(&mut project, &first);
        assert!(
            project
                .cx
                .debug_bounds_with_prefix("PROJECT_TAB_SNAKE-")
                .is_empty(),
            "no project tab is busy before an agent runs"
        );

        simulate_terminal_command(&mut project, &terminal, "omp", "π ⠙ Fix login");
        painted(&mut project, "PROJECT_TAB_SNAKE-ui-standard");
        assert!(
            find_bounds(&mut project, "PROJECT_TAB_SNAKE-second-project").is_none(),
            "the project without an agent stays quiet"
        );
        painted(&mut project, "TAB_ACTIVITY-Running");

        click_project_tab(&mut project, "second-project");
        assert_eq!(active_workspace(&mut project), second);
        painted(&mut project, "PROJECT_TAB_SNAKE-ui-standard");

        simulate_terminal_command(&mut project, &terminal, "omp", "π ! Fix login");
        painted(&mut project, "PROJECT_TAB_ATTENTION-ui-standard");

        simulate_terminal_command(&mut project, &terminal, "omp", "π ⠙ Fix login");
        painted(&mut project, "PROJECT_TAB_SNAKE-ui-standard");

        simulate_terminal_command(&mut project, &terminal, "omp", "π > Fix login");
        painted(&mut project, "PROJECT_TAB_COMPLETED-ui-standard");
        assert!(
            project
                .cx
                .debug_bounds_with_prefix("PROJECT_TAB_SNAKE-")
                .is_empty(),
            "a finished agent stops the snake"
        );

        click_project_tab(&mut project, "ui-standard");
        assert_eq!(active_workspace(&mut project), first);
        assert!(
            find_bounds(&mut project, "PROJECT_TAB_COMPLETED-ui-standard").is_none(),
            "visiting the project clears its completed mark"
        );
    });
}

#[test]
fn a_clicked_tree_row_opens_its_file() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        for configuration in matrix() {
            apply(&mut project, configuration);
            close_all(&mut project);
            open_file(&mut project, "long_a.txt").await;
            focus_panel::<project_panel::ProjectPanel>(&mut project);
            settle(&mut project);
            let row = project_panel_row(&mut project, "long_b.txt");
            click_at(&mut project, row.center());
            assert_eq!(
                active_file(&mut project).as_deref(),
                Some("long_b.txt"),
                "the row opens its file at {configuration:?}"
            );
            close_active_item(&mut project);
        }
    });
}

#[test]
fn editor_tabs_switch_and_close_when_clicked() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        for configuration in matrix() {
            apply(&mut project, configuration);
            close_all(&mut project);
            open_file(&mut project, "long_a.txt").await;
            open_file(&mut project, "long_b.txt").await;
            for relative in ["long_a.txt", "long_b.txt"] {
                let tab = tab_bounds(&mut project, relative);
                click_at(&mut project, tab.center());
                assert_eq!(
                    active_file(&mut project).as_deref(),
                    Some(relative),
                    "a click selects the tab at {configuration:?}"
                );
            }
            let tab = tab_bounds(&mut project, "long_b.txt");
            project
                .cx
                .simulate_mouse_move(tab.center(), None, Modifiers::none());
            settle(&mut project);
            let close = project
                .cx
                .debug_bounds_with_prefix("CLOSE_BUTTON-")
                .into_iter()
                .map(|(_, bounds)| bounds)
                .find(|bounds| tab.contains(&bounds.center()))
                .expect("the hovered tab shows its close button");
            click_at(&mut project, close.center());
            assert_eq!(
                pane_item_index(&mut project, "long_b.txt"),
                None,
                "the close button closes its tab at {configuration:?}"
            );
        }
    });
}

#[test]
fn a_clicked_changes_row_opens_its_diff() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        for configuration in matrix() {
            apply(&mut project, configuration);
            close_all(&mut project);
            open_file(&mut project, "long_a.txt").await;
            focus_panel::<git_ui::changes_panel::ChangesPanel>(&mut project);
            settle(&mut project);
            click(&mut project, "git_changes_entry_notes-00.txt");
            assert!(
                project.workspace.read_with(&project.cx, |workspace, cx| {
                    workspace
                        .active_item_as::<git_ui::project_diff::ProjectDiff>(cx)
                        .is_some()
                }),
                "the row opens the diff at {configuration:?}"
            );
            close_active_item(&mut project);
        }
    });
}

#[track_caller]
fn close_every_item(project: &mut Project) {
    let open_items = |project: &mut Project| {
        project.workspace.read_with(&project.cx, |workspace, cx| {
            workspace.active_pane().read(cx).items_len()
        })
    };
    let opened = open_items(project);
    assert!(opened > 0, "there is an item to close");
    for _ in 0..opened {
        close_active_item(project);
    }
    assert_eq!(open_items(project), 0, "every item closes");
}

async fn open_and_close_every_surface(project: &mut Project) {
    for relative in ["long_a.txt", "long_b.txt"] {
        open_file(project, relative).await;
    }
    close_every_item(project);
    focus_panel::<git_ui::changes_panel::ChangesPanel>(project);
    settle(project);
    for changed_note in 0..3 {
        click(
            project,
            &format!("git_changes_entry_notes-{changed_note:02}.txt"),
        );
        close_every_item(project);
    }
    focus_panel::<project_panel::ProjectPanel>(project);
    settle(project);
    open_branches_popup(project);
    open_ref_menu(project);
    dismiss_popups(project);
    dispatch(project, zed_actions::command_palette::Toggle);
    dismiss_popups(project);
    for button in ["title_bar_search_field", "tool_window_more_button"] {
        click(project, button);
        dismiss_popups(project);
    }
    project.workspace.update(&mut project.cx, |workspace, cx| {
        workspace.forget_last_picker(cx)
    });
    close_all(project);
}

#[test]
fn closed_files_diffs_and_popups_are_released() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        apply(&mut project, DEFAULT_CONFIGURATION);
        for _ in 0..2 {
            open_and_close_every_surface(&mut project).await;
        }
        let alive_before = project.cx.update(|_, cx| cx.leak_detector_snapshot());
        for _ in 0..3 {
            open_and_close_every_surface(&mut project).await;
        }
        project
            .cx
            .update(|_, cx| cx.assert_no_new_leaks(&alive_before));
    });
}

#[test]
fn dragging_a_resize_handle_resizes_its_tool_window() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        for configuration in matrix() {
            apply(&mut project, configuration);
            close_all(&mut project);

            focus_panel::<project_panel::ProjectPanel>(&mut project);
            settle(&mut project);
            let width = painted(&mut project, "tool_window_left").size.width;
            let grows = width + px(40.) <= viewport(&mut project).width / 2.;
            let delta = if grows { px(40.) } else { px(-20.) };
            drag(
                &mut project,
                "dock_resize_handle_left",
                point(delta, px(0.)),
            );
            let resized = painted(&mut project, "tool_window_left").size.width;
            assert!(
                (resized - width - delta).abs() <= px(3.),
                "the left dock follows the drag by {delta:?} at {configuration:?}: {width:?} to {resized:?}"
            );
            focus_panel::<git_ui::changes_panel::ChangesPanel>(&mut project);
            settle(&mut project);
            let changes = painted(&mut project, "tool_window_left").size.width;
            assert!(
                (changes - resized).abs() <= px(1.),
                "every panel of the left dock shares one width at {configuration:?}: {resized:?}, {changes:?}"
            );

            focus_panel::<diagnostics::ProjectDiagnosticsPanel>(&mut project);
            settle(&mut project);
            let height = painted(&mut project, "tool_window_bottom").size.height;
            let grows = height + px(40.) <= viewport(&mut project).height / 2.;
            let delta = if grows { px(40.) } else { px(-20.) };
            drag(
                &mut project,
                "dock_resize_handle_bottom",
                point(px(0.), -delta),
            );
            let resized = painted(&mut project, "tool_window_bottom").size.height;
            assert!(
                (resized - height - delta).abs() <= px(3.),
                "the bottom dock follows the drag by {delta:?} at {configuration:?}: {height:?} to {resized:?}"
            );
        }
    });
}

fn near(actual: Pixels, expected: Pixels) -> bool {
    (actual - expected).abs() <= px(1.)
}

#[track_caller]
fn assert_island_layout(project: &mut Project, expected: &[&str], configuration: Configuration) {
    let metrics = project.cx.update(|_, cx| IslandMetrics::current(cx));
    let title_bar = bounds_of(
        project,
        title_bar::platform_title_bar::PLATFORM_TITLE_BAR_DEBUG_SELECTOR,
    );
    let viewport = viewport(project);
    let islands = ISLANDS
        .iter()
        .filter_map(|&name| find_bounds(project, name).map(|bounds| (name, bounds)))
        .collect::<Vec<_>>();
    for name in expected {
        assert!(
            islands.iter().any(|(island, _)| island == name),
            "{name} is on screen at {configuration:?}"
        );
    }
    for (index, &(name, bounds)) in islands.iter().enumerate() {
        assert_inside_window(project, bounds, &format!("{name} at {configuration:?}"));
        for &(other_name, other) in &islands[index + 1..] {
            let overlap = bounds.intersect(&other);
            assert!(
                overlap.size.width <= px(0.5) || overlap.size.height <= px(0.5),
                "{name} and {other_name} overlap at {configuration:?}: {bounds:?}, {other:?}"
            );
        }
        let shares_rows = |other: &Bounds<Pixels>| {
            bounds.bottom().min(other.bottom()) - bounds.top().max(other.top()) > px(1.)
        };
        let shares_columns = |other: &Bounds<Pixels>| {
            bounds.right().min(other.right()) - bounds.left().max(other.left()) > px(1.)
        };
        let next_right = islands
            .iter()
            .filter(|(_, other)| shares_rows(other) && other.left() >= bounds.right() - px(1.))
            .map(|(_, other)| other.left())
            .min()
            .unwrap_or(viewport.width);
        assert!(
            near(next_right - bounds.right(), metrics.column_gap),
            "the gap right of {name} is the column gap at {configuration:?}: {:?}",
            next_right - bounds.right()
        );
        let has_left_neighbour = islands
            .iter()
            .any(|(_, other)| shares_rows(other) && other.right() <= bounds.left() + px(1.));
        if !has_left_neighbour {
            assert!(
                near(bounds.left(), metrics.column_gap),
                "{name} keeps the column gap to the window edge at {configuration:?}: {bounds:?}"
            );
        }
        let next_below = islands
            .iter()
            .filter(|(_, other)| shares_columns(other) && other.top() >= bounds.bottom() - px(1.))
            .map(|(_, other)| other.top())
            .min()
            .unwrap_or(viewport.height);
        assert!(
            near(next_below - bounds.bottom(), metrics.gap),
            "the gap below {name} is the island gap at {configuration:?}: {:?}",
            next_below - bounds.bottom()
        );
        let has_neighbour_above = islands
            .iter()
            .any(|(_, other)| shares_columns(other) && other.bottom() <= bounds.top() + px(1.));
        if !has_neighbour_above {
            let top_gap = bounds.top() - title_bar.bottom();
            assert!(
                top_gap >= px(-0.5) && top_gap <= metrics.gap + px(1.),
                "{name} starts right under the title bar at {configuration:?}: {top_gap:?}"
            );
        }
    }
}

fn add_counting_panel(
    project: &mut Project,
    position: DockPosition,
) -> (Entity<Counting>, Rc<Cell<usize>>) {
    let renders = Rc::new(Cell::new(0));
    let panel = project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            let panel = cx.new(|cx| Counting {
                focus_handle: cx.focus_handle(),
                renders: renders.clone(),
                position,
            });
            workspace.add_panel(panel.clone(), window, cx);
            workspace.focus_panel::<Counting>(window, cx);
            panel
        });
    settle(project);
    (panel, renders)
}

struct Counting {
    focus_handle: FocusHandle,
    renders: Rc<Cell<usize>>,
    position: DockPosition,
}

impl Render for Counting {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        div()
            .size_full()
            .bg(gpui::red())
            .track_focus(&self.focus_handle)
    }
}

impl Focusable for Counting {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<()> for Counting {}

impl EventEmitter<PanelEvent> for Counting {}

impl Item for Counting {
    type Event = ();

    fn tab_content_text(&self, _: usize, _: &App) -> SharedString {
        "Counting".into()
    }
}

impl Panel for Counting {
    fn persistent_name() -> &'static str {
        "Counting"
    }

    fn panel_key() -> &'static str {
        "Counting"
    }

    fn position(&self, _: &Window, _: &App) -> DockPosition {
        self.position
    }

    fn position_is_valid(&self, _: DockPosition) -> bool {
        true
    }

    fn set_position(&mut self, position: DockPosition, _: &mut Window, cx: &mut Context<Self>) {
        self.position = position;
        cx.notify();
    }

    fn default_size(&self, _: &Window, _: &App) -> Pixels {
        px(200.)
    }

    fn icon(&self, _: &Window, _: &App) -> Option<IconName> {
        Some(IconName::Ellipsis)
    }

    fn icon_tooltip(&self, _: &Window, _: &App) -> Option<&'static str> {
        Some("Counting")
    }

    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(gpui::NoAction)
    }

    fn activation_priority(&self) -> u32 {
        100
    }
}

#[test]
fn islands_never_overlap_leave_the_window_or_lose_their_gaps() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        for configuration in matrix() {
            apply(&mut project, configuration);
            close_all(&mut project);
            assert_island_layout(
                &mut project,
                &["tool_window_bar_left", "center_island"],
                configuration,
            );
            focus_panel::<project_panel::ProjectPanel>(&mut project);
            focus_panel::<diagnostics::ProjectDiagnosticsPanel>(&mut project);
            settle(&mut project);
            assert_island_layout(
                &mut project,
                &[
                    "tool_window_bar_left",
                    "tool_window_left",
                    "center_island",
                    "tool_window_bottom",
                ],
                configuration,
            );
        }
        add_counting_panel(&mut project, DockPosition::Right);
        for configuration in matrix() {
            apply(&mut project, configuration);
            close_all(&mut project);
            focus_panel::<project_panel::ProjectPanel>(&mut project);
            focus_panel::<diagnostics::ProjectDiagnosticsPanel>(&mut project);
            focus_panel::<Counting>(&mut project);
            settle(&mut project);
            assert_island_layout(&mut project, &ISLANDS, configuration);
        }
    });
}

#[test]
fn the_branch_widget_is_level_with_the_editor_island() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        for configuration in matrix() {
            apply(&mut project, configuration);
            close_all(&mut project);
            for docks_open in [false, true] {
                if docks_open {
                    focus_panel::<project_panel::ProjectPanel>(&mut project);
                    focus_panel::<diagnostics::ProjectDiagnosticsPanel>(&mut project);
                    settle(&mut project);
                }
                let branch = bounds_of(&mut project, "title_bar_worktree_and_branch");
                let editor = bounds_of(&mut project, "center_island");
                assert!(
                    near(branch.right(), editor.right()),
                    "the branch widget ends where the editor island ends at {configuration:?}: {branch:?}, {editor:?}"
                );
            }
        }
    });
}

#[test]
fn popups_and_submenus_stay_inside_the_window() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        for configuration in matrix() {
            apply(&mut project, configuration);
            close_all(&mut project);

            open_branches_popup(&mut project);
            open_ref_menu(&mut project);
            assert_surfaces_inside_window(
                &mut project,
                &format!("the branches popup and its menu at {configuration:?}"),
            );
            dismiss_popups(&mut project);

            click(&mut project, "tool_window_more_button");
            assert_surfaces_inside_window(
                &mut project,
                &format!("the More menu at {configuration:?}"),
            );
            dismiss_popups(&mut project);

            click(&mut project, "title_bar_search_field");
            assert_surfaces_inside_window(
                &mut project,
                &format!("Search Everywhere at {configuration:?}"),
            );
            dismiss_popups(&mut project);

            dispatch(&mut project, zed_actions::command_palette::Toggle);
            assert_surfaces_inside_window(
                &mut project,
                &format!("the command palette at {configuration:?}"),
            );
            dismiss_popups(&mut project);

            let tab = painted(&mut project, "TAB-0");
            project
                .cx
                .simulate_mouse_down(tab.center(), MouseButton::Right, Modifiers::none());
            project
                .cx
                .simulate_mouse_up(tab.center(), MouseButton::Right, Modifiers::none());
            settle(&mut project);
            assert_surfaces_inside_window(
                &mut project,
                &format!("the tab context menu at {configuration:?}"),
            );
            dismiss_popups(&mut project);

            open_push_dialog(&mut project);
            settle(&mut project);
            assert_surfaces_inside_window(
                &mut project,
                &format!("the push dialog at {configuration:?}"),
            );
            dismiss_popups(&mut project);
        }
    });
}

fn open_push_dialog(project: &mut Project) {
    let context = repository_context(project);
    project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            workspace.toggle_modal(window, cx, |window, cx| {
                PushDialog::new(context, LONG_BRANCH.into(), window, cx)
            })
        });
}

async fn set_picture(project: &mut Project, fs: &FakeFs, picture: Option<(&str, [u8; 3])>) {
    let path = match picture {
        Some((name, [red, green, blue])) => {
            let mut encoded = std::io::Cursor::new(Vec::new());
            image::RgbaImage::from_pixel(64, 64, image::Rgba([red, green, blue, 255]))
                .write_to(&mut encoded, image::ImageFormat::Png)
                .expect("the picture encodes");
            let path = Path::new(PICTURE_DIRECTORY).join(name);
            fs.insert_tree(PICTURE_DIRECTORY, json!({})).await;
            fs.insert_file(&path, encoded.into_inner()).await;
            Some(path)
        }
        None => None,
    };
    let expected = path.is_some().then_some(PICTURE_OPACITY);
    project.cx.update(|_, cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.project.background_image =
                    path.map(|path| settings::BackgroundImageSettingsContent {
                        editor_and_tools: Some(settings::BackgroundImageLayerContent {
                            path: Some(path.to_string_lossy().into_owned()),
                            opacity: Some(settings::BackgroundImageOpacity(
                                PICTURE_OPACITY_PERCENT,
                            )),
                            ..Default::default()
                        }),
                        empty_frame: None,
                    });
            });
        });
    });
    settle(project);
    let published = project.cx.update(|window, cx| {
        ui::BackgroundImageLayers::layer(
            window.window_handle().window_id(),
            ui::BackgroundImageTarget::EditorAndTools,
            cx,
        )
        .map(|layer| layer.opacity)
    });
    assert_eq!(published, expected, "the window publishes the picture");
}

fn pictures_at(project: &mut Project, position: Point<Pixels>) -> Vec<gpui::PolychromeSprite> {
    let (scale, sprites) = project
        .cx
        .update(|window, _| (window.scale_factor(), window.painted_polychrome_sprites()));
    let position = position.scale(scale);
    sprites
        .into_iter()
        .filter(|sprite| {
            sprite.bounds.contains(&position) && sprite.content_mask.bounds.contains(&position)
        })
        .collect()
}

fn blur_groups(project: &mut Project) -> usize {
    redraw(project);
    let backdrops = project.cx.update(|window, _| window.painted_backdrops());
    backdrops
        .iter()
        .filter(|backdrop| backdrop.opacity > 0.)
        .map(|backdrop| (backdrop.order, backdrop.blur_radius.0.to_bits()))
        .collect::<BTreeSet<_>>()
        .len()
}

fn gap_beside_the_project_panel(project: &mut Project) -> Point<Pixels> {
    let panel = bounds_of(project, "tool_window_left");
    let editor = bounds_of(project, "center_island");
    point((panel.right() + editor.left()) / 2., editor.center().y)
}

#[test]
fn an_idle_window_with_a_picture_blurs_nothing_and_paints_the_frame_picture_once() {
    run_design_test(async |cx| {
        let (mut project, fs) = open_design_project(cx).await;
        apply(&mut project, DEFAULT_CONFIGURATION);
        set_picture(&mut project, &fs, Some(("red.png", [200, 40, 40]))).await;
        close_all(&mut project);
        focus_panel::<project_panel::ProjectPanel>(&mut project);
        focus_panel::<diagnostics::ProjectDiagnosticsPanel>(&mut project);
        settle(&mut project);
        assert_eq!(blur_groups(&mut project), 0, "nothing idle is blurred");

        let frame_opacity = ui::frame_image_opacity(PICTURE_OPACITY);
        let gap = gap_beside_the_project_panel(&mut project);
        let in_the_gap = pictures_at(&mut project, gap);
        let [frame] = in_the_gap.as_slice() else {
            panic!("one picture is painted in the gap: {in_the_gap:?}");
        };
        assert!(
            (frame.opacity - frame_opacity).abs() < 0.01,
            "the gap shows the frame picture: {frame:?}"
        );
        let (scale, sprites) = project
            .cx
            .update(|window, _| (window.scale_factor(), window.painted_polychrome_sprites()));
        let window_size = viewport(&mut project).scale(scale);
        let whole_window = sprites
            .iter()
            .filter(|sprite| {
                (sprite.content_mask.bounds.size.width.0 - window_size.width.0).abs() < 1.
                    && (sprite.content_mask.bounds.size.height.0 - window_size.height.0).abs() < 1.
            })
            .count();
        assert_eq!(whole_window, 1, "the frame picture is painted once a frame");
    });
}

#[test]
fn a_popup_adds_one_blur_group_and_its_submenu_a_second() {
    run_design_test(async |cx| {
        let (mut project, fs) = open_design_project(cx).await;
        apply(&mut project, DEFAULT_CONFIGURATION);
        set_picture(&mut project, &fs, Some(("red.png", [200, 40, 40]))).await;
        close_all(&mut project);
        assert_eq!(blur_groups(&mut project), 0);

        open_branches_popup(&mut project);
        assert_eq!(blur_groups(&mut project), 1, "the branches popup");
        open_ref_menu(&mut project);
        assert_eq!(blur_groups(&mut project), 2, "the popup and its menu");
        dismiss_popups(&mut project);
        assert_eq!(blur_groups(&mut project), 0);

        click(&mut project, "tool_window_more_button");
        assert_eq!(blur_groups(&mut project), 1, "the More menu");
        dismiss_popups(&mut project);
        assert_eq!(blur_groups(&mut project), 0);
    });
}

#[test]
fn unrelated_cached_panes_are_not_rendered_again() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        apply(&mut project, DEFAULT_CONFIGURATION);
        close_all(&mut project);
        let item_renders = Rc::new(Cell::new(0));
        let item = project
            .workspace
            .update_in(&mut project.cx, |workspace, window, cx| {
                let item = cx.new(|cx| Counting {
                    focus_handle: cx.focus_handle(),
                    renders: item_renders.clone(),
                    position: DockPosition::Right,
                });
                workspace.split_item(SplitDirection::Right, Box::new(item.clone()), window, cx);
                item
            });
        settle(&mut project);
        focus_panel::<project_panel::ProjectPanel>(&mut project);
        let (_panel, panel_renders) = add_counting_panel(&mut project, DockPosition::Bottom);
        project.cx.update(|window, cx| {
            let focus_handle = item.focus_handle(cx);
            window.focus(&focus_handle, cx);
        });
        leave(&mut project);
        settle(&mut project);

        let rendered = (item_renders.get(), panel_renders.get());
        assert!(rendered.0 > 0 && rendered.1 > 0, "both panes were painted");

        let button = bounds_of(&mut project, "tool_window_button_left_0");
        project
            .cx
            .simulate_mouse_move(button.center(), None, Modifiers::none());
        settle(&mut project);
        assert!(
            find_bounds(&mut project, SurfaceKind::Tooltip.debug_selector()).is_some(),
            "the bar button is hovered"
        );
        assert_eq!(
            (item_renders.get(), panel_renders.get()),
            rendered,
            "hovering a bar button renders no pane again"
        );
        leave(&mut project);
        settle(&mut project);

        let rendered = (item_renders.get(), panel_renders.get());
        project
            .workspace
            .update_in(&mut project.cx, |workspace, window, cx| {
                let pane = workspace
                    .panes()
                    .iter()
                    .find(|pane| {
                        pane.read(cx)
                            .items()
                            .all(|pane_item| pane_item.item_id() != item.entity_id())
                    })
                    .expect("the pane with the files")
                    .clone();
                pane.update(cx, |pane, cx| {
                    let next = usize::from(pane.active_item_index() == 0);
                    pane.activate_item(next, false, false, window, cx);
                });
            });
        settle(&mut project);
        assert_eq!(
            (item_renders.get(), panel_renders.get()),
            rendered,
            "switching a tab of one pane renders no other pane again"
        );

        let panel_rendered = panel_renders.get();
        for open in [false, true] {
            project
                .workspace
                .update_in(&mut project.cx, |workspace, window, cx| {
                    workspace
                        .left_dock()
                        .clone()
                        .update(cx, |dock, cx| dock.set_open(open, window, cx));
                });
            settle(&mut project);
            assert_eq!(
                find_bounds(&mut project, "tool_window_left").is_some(),
                open
            );
            assert_eq!(
                panel_renders.get(),
                panel_rendered,
                "toggling the left dock leaves the bottom tool window cached"
            );
        }
    });
}

#[test]
fn a_moving_tool_window_costs_the_editor_no_frame_more_than_a_still_one() {
    run_design_test(async |cx| {
        let (mut project, _) = open_design_project(cx).await;
        apply(&mut project, DEFAULT_CONFIGURATION);
        close_all(&mut project);
        let item_renders = Rc::new(Cell::new(0));
        project
            .workspace
            .update_in(&mut project.cx, |workspace, window, cx| {
                let item = cx.new(|cx| Counting {
                    focus_handle: cx.focus_handle(),
                    renders: item_renders.clone(),
                    position: DockPosition::Right,
                });
                workspace.split_item(SplitDirection::Right, Box::new(item), window, cx);
            });
        settle(&mut project);
        focus_panel::<project_panel::ProjectPanel>(&mut project);
        leave(&mut project);
        settle(&mut project);

        for open in [false, true] {
            let still = film_left_dock_toggle(&mut project, &item_renders, false);
            assert_eq!(
                still.last().map(|frame| frame.left_edge.is_some()),
                Some(open)
            );
            film_left_dock_toggle(&mut project, &item_renders, false);

            let moving = film_left_dock_toggle(&mut project, &item_renders, true);
            assert_eq!(
                moving.last().map(|frame| frame.left_edge),
                still.last().map(|frame| frame.left_edge),
                "it ends in the same place"
            );
            assert!(
                moving
                    .windows(2)
                    .any(|pair| pair[0].left_edge != pair[1].left_edge),
                "the tool window moves or goes over several frames"
            );
            // The editor is drawn for its new size and for the focus that comes or goes, like
            // beside a tool window that does not move, and from the cache in every other frame.
            assert_eq!(
                moving
                    .iter()
                    .map(|frame| frame.item_renders)
                    .collect::<Vec<_>>(),
                still
                    .iter()
                    .map(|frame| frame.item_renders)
                    .collect::<Vec<_>>(),
                "the editor's renders in each frame, with open = {open}"
            );
        }
    });
}

struct DockToggleFrame {
    left_edge: Option<Pixels>,
    /// How often the counted item was rendered since the toggle.
    item_renders: usize,
}

fn film_left_dock_toggle(
    project: &mut Project,
    item_renders: &Cell<usize>,
    moving: bool,
) -> Vec<DockToggleFrame> {
    project
        .cx
        .update(|_, cx| ui::enable_surface_motion(moving, cx));
    let rendered = item_renders.get();
    project.cx.dispatch_action(workspace::ToggleLeftDock);
    let mut frames = Vec::new();
    for _ in 0..30 {
        frames.push(DockToggleFrame {
            left_edge: find_bounds(project, "tool_window_left").map(|bounds| bounds.left()),
            item_renders: item_renders.get() - rendered,
        });
        project
            .cx
            .executor()
            .advance_clock(Duration::from_millis(16));
        project
            .cx
            .update(|window, cx| window.simulate_next_frame(cx));
        project.cx.run_until_parked();
    }
    project
        .cx
        .update(|_, cx| ui::enable_surface_motion(false, cx));
    frames
}

mod design_pixels {
    use std::path::PathBuf;

    use gpui::{Hsla, Rgba, ScrollDelta, ScrollWheelEvent};
    use ui::ActiveTheme as _;

    use super::super::ui_script::{FilmVerdict, changed_pixels, color_distance, film_verdict};
    use super::*;

    const FRAME: Duration = Duration::from_millis(16);
    const STILL_FRAMES: usize = 8;
    const MOVING_FRAMES: usize = 20;
    const LAST_FRAME_OF_A_STILL_POPUP: usize = 2 + FRAMES_UNTIL_A_MENU_TAKES_FOCUS;
    const RED_PICTURE: (&str, [u8; 3]) = ("red.png", [200, 40, 40]);
    const BLUE_PICTURE: (&str, [u8; 3]) = ("blue.png", [30, 60, 210]);
    const COLOR_TOLERANCE: f32 = 5.;

    fn run_pixel_test(test: impl AsyncFnOnce(&mut TestAppContext)) {
        run_design_test_with_renderer(gpui_platform::current_headless_renderer, test);
    }

    fn output_directory() -> PathBuf {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/design-tests");
        std::fs::create_dir_all(&directory).expect("the output directory is created");
        directory
    }

    fn save(image: &image::RgbaImage, name: &str) -> PathBuf {
        let path = output_directory().join(format!("{name}.png"));
        image.save(&path).expect("the image is saved");
        path
    }

    fn capture(project: &mut Project) -> image::RgbaImage {
        capture_window(&mut project.cx)
    }

    fn capture_window(cx: &mut VisualTestContext) -> image::RgbaImage {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window
                .render_to_image()
                .expect("the headless renderer captures the window")
        })
    }

    fn changed_percent(before: &image::RgbaImage, after: &image::RgbaImage) -> f64 {
        changed_pixels(before, after) as f64 * 100. / (after.width() as f64 * after.height() as f64)
    }

    fn film(project: &mut Project, name: &str, moving: bool, action: impl FnOnce(&mut Project)) {
        film_until(project, name, moving, None, action);
    }

    fn film_until(
        project: &mut Project,
        name: &str,
        moving: bool,
        last_frame: Option<usize>,
        action: impl FnOnce(&mut Project),
    ) {
        settle(project);
        let mut frames = vec![capture(project)];
        action(project);
        let count = if moving { MOVING_FRAMES } else { STILL_FRAMES };
        for frame in 0..count {
            if frame > 0 {
                project.cx.executor().advance_clock(FRAME);
                project.cx.run_until_parked();
                project.cx.update(|window, cx| {
                    window.simulate_next_frame(cx);
                });
            }
            frames.push(capture(project));
        }
        let changes = std::iter::once(0.)
            .chain(
                frames
                    .windows(2)
                    .map(|pair| changed_percent(&pair[0], &pair[1])),
            )
            .collect::<Vec<_>>();
        let distances = frames
            .last()
            .map(|last| {
                frames
                    .iter()
                    .map(|frame| color_distance(frame, last))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let verdict = film_verdict(&changes, &distances, moving || last_frame.is_some());
        match verdict {
            FilmVerdict::Settled { settled, .. }
                if last_frame.is_none_or(|last_frame| settled <= last_frame) => {}
            FilmVerdict::Settled { .. }
            | FilmVerdict::NothingAppeared
            | FilmVerdict::Flickers { .. } => {
                let motion = if moving { "motion" } else { "still" };
                for (index, frame) in frames.iter().enumerate() {
                    save(frame, &format!("{name}-{motion}-{index:02}"));
                }
                panic!(
                    "{name} with {motion}: {verdict:?}, changes {changes:?}, see {}/{name}-{motion}-*.png",
                    output_directory().display()
                );
            }
        }
    }

    fn toggle_dock(project: &mut Project, position: DockPosition) {
        project
            .workspace
            .update_in(&mut project.cx, |workspace, window, cx| {
                workspace.toggle_dock(position, window, cx)
            });
    }

    fn click_and_leave(project: &mut Project, position: Point<Pixels>) {
        project.cx.simulate_click(position, Modifiers::none());
        leave(project);
    }

    fn film_popup(
        project: &mut Project,
        name: &str,
        moving: bool,
        open: impl FnOnce(&mut Project),
    ) {
        film_until(
            project,
            &format!("{name}-opens"),
            moving,
            (!moving).then_some(LAST_FRAME_OF_A_STILL_POPUP),
            open,
        );
        film(project, &format!("{name}-closes"), moving, |project| {
            project.cx.dispatch_action(menu::Cancel);
        });
        dismiss_popups(project);
    }

    async fn film_every_transition(
        project: &mut Project,
        second: &Entity<Workspace>,
        moving: bool,
    ) {
        let first = project.workspace.clone();
        project
            .cx
            .update(|_, cx| ui::enable_surface_motion(moving, cx));
        close_all(project);

        film(project, "left-dock-opens", moving, |project| {
            focus_panel::<project_panel::ProjectPanel>(project)
        });
        film(project, "left-dock-closes", moving, |project| {
            toggle_dock(project, DockPosition::Left)
        });
        film(project, "bottom-dock-opens", moving, |project| {
            focus_panel::<diagnostics::ProjectDiagnosticsPanel>(project)
        });
        film(project, "bottom-dock-closes", moving, |project| {
            toggle_dock(project, DockPosition::Bottom)
        });
        film(project, "right-dock-opens", moving, |project| {
            focus_panel::<Counting>(project)
        });
        film(project, "right-dock-closes", moving, |project| {
            toggle_dock(project, DockPosition::Right)
        });

        focus_panel::<project_panel::ProjectPanel>(project);
        film(project, "changes-replaces-project", moving, |project| {
            focus_panel::<git_ui::changes_panel::ChangesPanel>(project)
        });
        film(project, "project-replaces-changes", moving, |project| {
            focus_panel::<project_panel::ProjectPanel>(project)
        });

        open_file(project, "long_a.txt").await;
        open_file(project, "long_b.txt").await;
        for (name, relative) in [("tab-back", "long_a.txt"), ("tab-forward", "long_b.txt")] {
            let tab = tab_bounds(project, relative);
            film(project, name, moving, |project| {
                click_and_leave(project, tab.center())
            });
        }

        film(project, "project-switch", moving, |project| {
            activate(project, second)
        });
        film(project, "project-switch-back", moving, |project| {
            activate(project, &first)
        });

        close_all(project);
        let trigger = branch_trigger(project);
        film_popup(project, "branches-popup", moving, |project| {
            click_and_leave(project, trigger.center())
        });
        film_popup(project, "command-palette", moving, |project| {
            project
                .cx
                .dispatch_action(zed_actions::command_palette::Toggle);
        });
        let more = painted(project, "tool_window_more_button");
        film_popup(project, "more-menu", moving, |project| {
            click_and_leave(project, more.center())
        });
        let search = painted(project, "title_bar_search_field");
        film_popup(project, "search-everywhere", moving, |project| {
            click_and_leave(project, search.center())
        });
        film_popup(project, "push-dialog", moving, open_push_dialog);
    }

    async fn prepare_films(project: &mut Project, fs: &Arc<FakeFs>) -> Entity<Workspace> {
        apply(
            project,
            Configuration {
                scale: 1.,
                ..DEFAULT_CONFIGURATION
            },
        );
        let first = project.workspace.clone();
        let second = add_second_project(project, fs).await;
        activate(project, &first);
        settle(project);
        add_counting_panel(project, DockPosition::Right);
        focus_panel::<project_panel::ProjectPanel>(project);
        focus_panel::<git_ui::changes_panel::ChangesPanel>(project);
        focus_panel::<diagnostics::ProjectDiagnosticsPanel>(project);
        settle(project);
        close_all(project);
        second
    }

    #[test]
    fn transitions_without_motion_show_their_final_frame_at_once() {
        run_pixel_test(async |cx| {
            let (mut project, fs) = open_design_project(cx).await;
            let second = prepare_films(&mut project, &fs).await;
            film_every_transition(&mut project, &second, false).await;
        });
    }

    #[test]
    fn transitions_with_motion_only_ever_approach_their_final_frame() {
        run_pixel_test(async |cx| {
            let (mut project, fs) = open_design_project(cx).await;
            let second = prepare_films(&mut project, &fs).await;
            film_every_transition(&mut project, &second, true).await;
        });
    }

    fn rgb(color: Hsla) -> [f32; 3] {
        let color = Rgba::from(color);
        [color.r * 255., color.g * 255., color.b * 255.]
    }

    fn mix(bottom: [f32; 3], top: [f32; 3], alpha: f32) -> [f32; 3] {
        std::array::from_fn(|channel| bottom[channel] * (1. - alpha) + top[channel] * alpha)
    }

    fn sample(image: &image::RgbaImage, position: Point<Pixels>, scale: f32) -> [f32; 3] {
        let x = (f32::from(position.x) * scale) as u32;
        let y = (f32::from(position.y) * scale) as u32;
        std::array::from_fn(|channel| {
            let mut values = (x.saturating_sub(2)..=x + 2)
                .flat_map(|x| {
                    (y.saturating_sub(2)..=y + 2).map(move |y| image.get_pixel(x, y).0[channel])
                })
                .collect::<Vec<_>>();
            values.sort_unstable();
            f32::from(values[values.len() / 2])
        })
    }

    #[track_caller]
    fn assert_color(
        image: &image::RgbaImage,
        actual: [f32; 3],
        expected: [f32; 3],
        tolerance: f32,
        name: &str,
    ) {
        if actual
            .iter()
            .zip(expected)
            .any(|(actual, expected)| (actual - expected).abs() > tolerance)
        {
            let path = save(image, name);
            panic!(
                "{name}: {actual:?} instead of {expected:?}, see {}",
                path.display()
            );
        }
    }

    fn set_theme(project: &mut Project, name: &str) {
        project.cx.update(|window, cx| {
            cx.update_global::<SettingsStore, _>(|store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.theme.theme = Some(settings::ThemeSelection::Static(
                        settings::ThemeName(name.into()),
                    ));
                });
            });
            window.refresh();
        });
        settle(project);
    }

    fn near_the_top(bounds: Bounds<Pixels>) -> Point<Pixels> {
        point(bounds.center().x, bounds.top() + px(3.))
    }

    fn near_the_bottom(bounds: Bounds<Pixels>) -> Point<Pixels> {
        point(bounds.center().x, bounds.bottom() - px(30.))
    }

    fn low_and_right(bounds: Bounds<Pixels>) -> Point<Pixels> {
        point(
            bounds.left() + bounds.size.width * 0.7,
            bounds.top() + bounds.size.height * 0.75,
        )
    }

    fn check_surfaces(project: &mut Project, picture: Option<[u8; 3]>, name: &str) {
        let (background, editor_background, elevated_background) = project.cx.update(|_, cx| {
            let colors = cx.theme().colors();
            (
                rgb(colors.background),
                rgb(colors.editor_background),
                rgb(colors.elevated_surface_background),
            )
        });
        let picture =
            picture.map(|[red, green, blue]| [f32::from(red), f32::from(green), f32::from(blue)]);
        let frame = picture.map_or(background, |picture| {
            mix(
                background,
                picture,
                ui::frame_image_opacity(PICTURE_OPACITY),
            )
        });
        let island = picture.map_or(editor_background, |picture| {
            mix(editor_background, picture, PICTURE_OPACITY)
        });
        let bar = mix(frame, editor_background, ui::GLASS_TINT);
        let control = mix(frame, elevated_background, ui::GLASS_TINT);

        close_all(project);
        focus_panel::<project_panel::ProjectPanel>(project);
        focus_panel::<terminal_view::terminal_panel::TerminalPanel>(project);
        settle(project);
        leave(project);
        settle(project);
        let scale = project.cx.update(|window, _| window.scale_factor());
        let shot = capture(project);

        let editor = bounds_of(project, "center_island");
        let editor_pixel = sample(&shot, low_and_right(editor), scale);
        assert_color(
            &shot,
            editor_pixel,
            island,
            COLOR_TOLERANCE,
            &format!("{name}-editor-island"),
        );
        let project_island = bounds_of(project, "tool_window_left");
        let terminal_island = bounds_of(project, "tool_window_bottom");
        for (surface, position) in [
            ("project-island", low_and_right(project_island)),
            ("terminal-island", low_and_right(terminal_island)),
        ] {
            assert_color(
                &shot,
                sample(&shot, position, scale),
                editor_pixel,
                2.,
                &format!("{name}-{surface}"),
            );
        }

        let title_bar = bounds_of(
            project,
            title_bar::platform_title_bar::PLATFORM_TITLE_BAR_DEBUG_SELECTOR,
        );
        let gap = gap_beside_the_project_panel(project);
        for (surface, position) in [
            ("gap", gap),
            (
                "title-bar",
                point(title_bar.center().x, title_bar.top() + px(1.)),
            ),
        ] {
            assert_color(
                &shot,
                sample(&shot, position, scale),
                frame,
                COLOR_TOLERANCE,
                &format!("{name}-{surface}"),
            );
        }

        let empty_bar = painted(project, "tool_window_bar_empty_area_left");
        assert_color(
            &shot,
            sample(&shot, empty_bar.center(), scale),
            bar,
            COLOR_TOLERANCE,
            &format!("{name}-tool-window-bar"),
        );
        let search = painted(project, "title_bar_search_field");
        let branch = branch_trigger(project);
        for (surface, bounds) in [("search-field", search), ("branch-widget", branch)] {
            assert_color(
                &shot,
                sample(&shot, near_the_top(bounds), scale),
                control,
                COLOR_TOLERANCE,
                &format!("{name}-{surface}"),
            );
        }

        focus_panel::<git_ui::changes_panel::ChangesPanel>(project);
        settle(project);
        let shot = capture(project);
        let changes_island = bounds_of(project, "tool_window_left");
        assert_color(
            &shot,
            sample(&shot, near_the_bottom(changes_island), scale),
            editor_pixel,
            2.,
            &format!("{name}-changes-island"),
        );
    }

    #[test]
    fn islands_gaps_bars_and_title_controls_show_their_surfaces() {
        run_pixel_test(async |cx| {
            let (mut project, fs) = open_design_project(cx).await;
            apply(&mut project, DEFAULT_CONFIGURATION);
            for (theme_name, theme_key) in [("Eva Dark", "dark"), ("One Light", "light")] {
                set_theme(&mut project, theme_name);
                set_picture(&mut project, &fs, Some(RED_PICTURE)).await;
                check_surfaces(
                    &mut project,
                    Some(RED_PICTURE.1),
                    &format!("{theme_key}-picture"),
                );
                set_picture(&mut project, &fs, None).await;
                check_surfaces(&mut project, None, &format!("{theme_key}-no-picture"));
            }
        });
    }

    fn crop(image: &image::RgbaImage, bounds: Bounds<Pixels>, scale: f32) -> image::RgbaImage {
        let inset = 12.;
        image::imageops::crop_imm(
            image,
            ((f32::from(bounds.left()) + inset) * scale) as u32,
            ((f32::from(bounds.top()) + inset) * scale) as u32,
            ((f32::from(bounds.size.width) - 2. * inset) * scale) as u32,
            ((f32::from(bounds.size.height) - 2. * inset) * scale) as u32,
        )
        .to_image()
    }

    #[test]
    fn with_reduce_transparency_nothing_shows_through_bars_controls_or_popups() {
        run_pixel_test(async |cx| {
            let (mut project, fs) = open_design_project(cx).await;
            apply(&mut project, DEFAULT_CONFIGURATION);
            project.cx.set_reduce_transparency(true);
            project.cx.update(|window, _| window.refresh());
            let mut seen = Vec::new();
            for picture in [RED_PICTURE, BLUE_PICTURE] {
                set_picture(&mut project, &fs, Some(picture)).await;
                close_all(&mut project);
                let scale = project.cx.update(|window, _| window.scale_factor());
                let shot = capture(&mut project);
                let empty_bar = painted(&mut project, "tool_window_bar_empty_area_left");
                let search = painted(&mut project, "title_bar_search_field");
                let branch = branch_trigger(&mut project);
                let bar = sample(&shot, empty_bar.center(), scale);
                let editor_background = project
                    .cx
                    .update(|_, cx| rgb(cx.theme().colors().editor_background));
                assert_color(
                    &shot,
                    bar,
                    editor_background,
                    COLOR_TOLERANCE,
                    "reduce-transparency-bar",
                );
                let search = sample(&shot, near_the_top(search), scale);
                let branch = sample(&shot, near_the_top(branch), scale);

                let popup = open_branches_popup(&mut project);
                assert_eq!(
                    blur_groups(&mut project),
                    0,
                    "an opaque popup blurs nothing"
                );
                let popup = crop(&capture(&mut project), popup, scale);
                dismiss_popups(&mut project);
                seen.push((shot, bar, search, branch, popup));
            }
            let [red, blue] = seen.as_slice() else {
                panic!("both pictures were captured");
            };
            for (surface, red_color, blue_color) in [
                ("bar", red.1, blue.1),
                ("search-field", red.2, blue.2),
                ("branch-widget", red.3, blue.3),
            ] {
                assert_color(
                    &blue.0,
                    blue_color,
                    red_color,
                    1.,
                    &format!("reduce-transparency-{surface}"),
                );
            }
            if changed_pixels(&red.4, &blue.4) != 0 {
                let red_path = save(&red.4, "reduce-transparency-popup-red");
                let blue_path = save(&blue.4, "reduce-transparency-popup-blue");
                panic!(
                    "the picture shows through the popup, see {} and {}",
                    red_path.display(),
                    blue_path.display()
                );
            }
        });
    }

    fn settle_window(cx: &mut VisualTestContext) {
        for _ in 0..FRAMES_UNTIL_A_MENU_TAKES_FOCUS + 1 {
            cx.run_until_parked();
            cx.executor().advance_clock(SETTLE);
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
        }
    }

    /// A soft blue-grey gradient, like the one behind the glass in the design pictures.
    async fn set_gradient_picture(project: &mut Project, fs: &FakeFs) {
        let picture = image::RgbaImage::from_fn(567, 355, |x, y| {
            let (x, y) = (x as f32 / 566., y as f32 / 354.);
            let glow = |center_x: f32, center_y: f32| {
                (1. - (x - center_x).hypot(y - center_y) * 1.6).max(0.)
            };
            let (low_left, top_right) = (glow(0.1, 0.8), glow(0.85, 0.));
            let channel = |base: f32, low: f32, top: f32| {
                (base + low * low_left + top * top_right).min(255.) as u8
            };
            image::Rgba([
                channel(38., 55., 55.),
                channel(46., 66., 40.),
                channel(62., 88., 62.),
                255,
            ])
        });
        let mut encoded = std::io::Cursor::new(Vec::new());
        picture
            .write_to(&mut encoded, image::ImageFormat::Png)
            .expect("the picture encodes");
        let path = Path::new(PICTURE_DIRECTORY).join("gradient.png");
        fs.insert_tree(PICTURE_DIRECTORY, json!({})).await;
        fs.insert_file(&path, encoded.into_inner()).await;
        project.cx.update(|_, cx| {
            cx.update_global::<SettingsStore, _>(|store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.project.background_image =
                        Some(settings::BackgroundImageSettingsContent {
                            editor_and_tools: Some(settings::BackgroundImageLayerContent {
                                path: Some(path.to_string_lossy().into_owned()),
                                opacity: Some(settings::BackgroundImageOpacity(
                                    PICTURE_OPACITY_PERCENT,
                                )),
                                ..Default::default()
                            }),
                            empty_frame: None,
                        });
                });
            });
        });
        settle(project);
    }

    fn open_agents_window(project: &mut Project) -> VisualTestContext {
        let code_window = project.cx.update(|window, _| window.window_handle());
        let agents_window = TestAppContext::update(&mut project.cx, |cx| {
            agents_window::test_support::open_with_conversation(code_window, cx)
        })
        .expect("the agents window opens");
        let mut agents = VisualTestContext::from_window(agents_window, &project.cx);
        let scale = project.cx.update(|window, _| window.scale_factor());
        agents.simulate_scale_factor_change(scale);
        settle_window(&mut agents);
        agents
    }

    #[track_caller]
    fn agents_bounds(agents: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
        agents
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"))
    }

    fn check_agents_surfaces(agents: &mut VisualTestContext, picture: Option<[u8; 3]>, name: &str) {
        settle_window(agents);
        let (background, editor_background, scale) = agents.update(|window, cx| {
            let colors = cx.theme().colors();
            (
                rgb(colors.background),
                rgb(colors.editor_background),
                window.scale_factor(),
            )
        });
        let picture = picture.map(|picture| picture.map(f32::from));
        let picture_opacity = PICTURE_OPACITY * workspace::PICTURE_STRENGTH_UNDER_TEXT;
        let frame = picture.map_or(background, |picture| {
            mix(
                background,
                picture,
                ui::frame_image_opacity(picture_opacity),
            )
        });
        let island = picture.map_or(editor_background, |picture| {
            mix(editor_background, picture, picture_opacity)
        });
        let title_row = agents_bounds(agents, "agents-title-row");
        let sidebar = agents_bounds(agents, "agents-window-sidebar");
        let conversation = agents_bounds(agents, "thread-island");
        let composer = agents_bounds(agents, "thread-composer-column");
        let shot = capture_window(agents);
        let beside_the_text = conversation.left() + px(6.);
        for (surface, position, expected) in [
            (
                "title-row",
                point(title_row.left() + px(300.), title_row.top() + px(2.)),
                frame,
            ),
            (
                "sidebar-corner",
                sidebar.origin + point(px(0.5), px(0.5)),
                frame,
            ),
            (
                "conversation-corner",
                conversation.origin + point(px(0.5), px(0.5)),
                frame,
            ),
            (
                "sidebar",
                point(sidebar.center().x, sidebar.bottom() - px(80.)),
                frame,
            ),
            (
                "conversation",
                point(beside_the_text, composer.top() - px(24.)),
                island,
            ),
            (
                "conversation-fade",
                point(beside_the_text, composer.top() + px(12.)),
                island,
            ),
        ] {
            assert_color(
                &shot,
                sample(&shot, position, scale),
                expected,
                COLOR_TOLERANCE,
                &format!("{name}-{surface}"),
            );
        }
        assert_eq!(
            title_row.bottom(),
            conversation.top(),
            "the conversation starts right under the title row"
        );
    }

    #[test]
    fn the_agents_window_shows_the_editors_picture_in_its_frame_and_its_island() {
        run_pixel_test(async |cx| {
            let (mut project, fs) = open_design_project(cx).await;
            for density in DENSITIES {
                apply(
                    &mut project,
                    Configuration {
                        density,
                        ..DEFAULT_CONFIGURATION
                    },
                );
                set_picture(&mut project, &fs, Some(RED_PICTURE)).await;
                let mut agents = open_agents_window(&mut project);
                for (theme_name, theme_key) in [("Eva Dark", "dark"), ("One Light", "light")] {
                    set_theme(&mut project, theme_name);
                    for (picture, picture_key) in [
                        (Some(RED_PICTURE), "red"),
                        (Some(BLUE_PICTURE), "blue"),
                        (None, "none"),
                    ] {
                        set_picture(&mut project, &fs, picture).await;
                        check_agents_surfaces(
                            &mut agents,
                            picture.map(|(_, color)| color),
                            &format!("agents-{density:?}-{theme_key}-{picture_key}"),
                        );
                    }
                }
                set_theme(&mut project, "Eva Dark");
            }
        });
    }

    #[test]
    #[ignore = "writes target/design-tests/agents-window-*.png for a person to look at"]
    fn agents_window_sheet() {
        run_pixel_test(async |cx| {
            cx.update(|cx| {
                assets::Assets
                    .load_fonts(cx)
                    .expect("the bundled fonts load")
            });
            let (mut project, fs) = open_design_project(cx).await;
            apply(&mut project, DEFAULT_CONFIGURATION);
            project.cx.update(|_, cx| {
                cx.update_global::<SettingsStore, _>(|store, cx| {
                    store.update_user_settings(cx, |settings| {
                        settings.theme.ui_font_family =
                            Some(settings::FontFamilyName("Inter".into()));
                        settings.theme.ui_font_size = Some(15_f32.into());
                        settings.theme.buffer_font_family =
                            Some(settings::FontFamilyName("JetBrains Mono".into()));
                    });
                });
            });
            settle(&mut project);
            set_gradient_picture(&mut project, &fs).await;
            set_theme(&mut project, "Eva Dark");
            save_design_states(&mut project);
        });
    }

    fn design_picture(color: [u8; 3]) -> std::sync::Arc<gpui::Image> {
        let pixels = image::RgbaImage::from_pixel(
            196,
            118,
            image::Rgba([color[0], color[1], color[2], 255]),
        );
        let mut png = std::io::Cursor::new(Vec::new());
        pixels
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("the picture is encoded");
        std::sync::Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            png.into_inner(),
        ))
    }

    fn open_design_conversation(
        project: &mut Project,
        prompt: &str,
        pictures: Vec<std::sync::Arc<gpui::Image>>,
    ) -> VisualTestContext {
        let code_window = project.cx.update(|window, _| window.window_handle());
        let agents_window = TestAppContext::update(&mut project.cx, |cx| {
            agents_window::test_support::open_with_design_conversation(
                prompt,
                pictures,
                code_window,
                cx,
            )
        })
        .expect("the agents window opens");
        let mut agents = VisualTestContext::from_window(agents_window, &project.cx);
        settle_window(&mut agents);
        agents
    }

    fn save_both_themes(project: &mut Project, agents: &mut VisualTestContext, name: &str) {
        for (theme_name, theme_key) in [("One Light", "light"), ("Eva Dark", "dark")] {
            set_theme(project, theme_name);
            settle_window(agents);
            save(
                &capture_window(agents),
                &format!("agents-window-{name}-{theme_key}"),
            );
        }
    }

    fn click_if_drawn(agents: &mut VisualTestContext, selector: &'static str) {
        let Some(bounds) = agents.debug_bounds(selector) else {
            eprintln!("{selector} is not drawn");
            return;
        };
        agents.simulate_click(
            bounds.origin + point(px(40.), bounds.size.height / 2.),
            Modifiers::none(),
        );
        settle_window(agents);
    }

    fn scroll_to_the_top(agents: &mut VisualTestContext) {
        let conversation = agents_bounds(agents, "thread-timeline");
        agents.simulate_event(ScrollWheelEvent {
            position: conversation.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(10_000.))),
            ..ScrollWheelEvent::default()
        });
        settle_window(agents);
    }

    fn add_design_session(project: &mut Project, title: &str, running: bool) {
        let code_window = project.cx.update(|window, _| window.window_handle());
        TestAppContext::update(&mut project.cx, |cx| {
            agents_window::test_support::add_design_session(title, running, code_window, cx)
        })
        .expect("the session is added");
    }

    fn resize_to_the_pictures(agents: &mut VisualTestContext) {
        agents.simulate_resize(size(px(1512.), px(945.)));
        agents.simulate_scale_factor_change(1.5);
        settle_window(agents);
    }

    fn save_design_states(project: &mut Project) {
        add_design_session(project, "Pull latest main", false);
        add_design_session(project, "Fix agents window issues", false);
        add_design_session(project, "Agents window redesign", true);
        let mut agents = open_design_conversation(
            project,
            "See what else in the repo we can prepare and update\n\
             https://github.com/example/project/pull/40",
            Vec::new(),
        );
        resize_to_the_pictures(&mut agents);
        save_both_themes(project, &mut agents, "working");
        click_if_drawn(&mut agents, "thread-tool-header-10");
        save_both_themes(project, &mut agents, "edit");
        click_if_drawn(&mut agents, "thread-tool-header-10");
        let composer = agents_bounds(&mut agents, "thread-composer-column");
        agents.simulate_click(composer.center(), Modifiers::none());
        settle_window(&mut agents);
        for color in [[70, 100, 160], [120, 80, 140], [60, 130, 115]] {
            agents.write_to_clipboard(gpui::ClipboardItem::new_image(&design_picture(color)));
            agents.dispatch_action(editor::actions::Paste);
            settle_window(&mut agents);
        }
        agents.simulate_input(
            "Suggest design improvements for our app, take the Claude and Codex apps as the base",
        );
        settle_window(&mut agents);
        save_both_themes(project, &mut agents, "composer-pictures");
        agents.simulate_click(point(px(1219.), px(871.)), Modifiers::none());
        settle_window(&mut agents);
        save_both_themes(project, &mut agents, "queued");

        let mut agents = open_design_conversation(
            project,
            "Suggest design improvements for our app, take the Claude and Codex apps as the base",
            [[70, 100, 160], [120, 80, 140], [60, 130, 115]]
                .map(design_picture)
                .to_vec(),
        );
        scroll_to_the_top(&mut agents);
        save_both_themes(project, &mut agents, "sent");

        let mut agents = open_design_conversation(project, "Idle", Vec::new());
        let plus = agents_bounds(&mut agents, "composer-menu");
        agents.simulate_click(plus.center(), Modifiers::none());
        settle_window(&mut agents);
        save_both_themes(project, &mut agents, "plus-menu");
        agents.simulate_keystrokes("escape");
        settle_window(&mut agents);

        let mut agents = open_design_conversation(project, "Push the branch", Vec::new());
        save_both_themes(project, &mut agents, "permission");
        agents.simulate_click(point(px(518.), px(754.)), Modifiers::none());
        settle_window(&mut agents);
        save_both_themes(project, &mut agents, "plan");
        agents.simulate_click(point(px(518.), px(754.)), Modifiers::none());
        settle_window(&mut agents);
        scroll_to_the_top(&mut agents);
        click_if_drawn(&mut agents, "thread-steps-1");
        click_if_drawn(&mut agents, "thread-tool-header-1");
        save_both_themes(project, &mut agents, "opened-steps");

        let new_session = agents_bounds(&mut agents, "new-agent-session");
        agents.simulate_click(new_session.center(), Modifiers::none());
        settle_window(&mut agents);
        save(&capture_window(&mut agents), "agents-window-start-page");
    }

    #[test]
    #[ignore = "writes target/design-tests/contact-sheet.png for a person to look at"]
    fn contact_sheet() {
        run_pixel_test(async |cx| {
            let (mut project, fs) = open_design_project(cx).await;
            apply(&mut project, DEFAULT_CONFIGURATION);
            set_picture(&mut project, &fs, Some(BLUE_PICTURE)).await;
            let mut shots = Vec::new();

            close_all(&mut project);
            focus_panel::<project_panel::ProjectPanel>(&mut project);
            focus_panel::<terminal_view::terminal_panel::TerminalPanel>(&mut project);
            settle(&mut project);
            shots.push(capture(&mut project));
            focus_panel::<git_ui::changes_panel::ChangesPanel>(&mut project);
            settle(&mut project);
            shots.push(capture(&mut project));

            open_branches_popup(&mut project);
            open_ref_menu(&mut project);
            shots.push(capture(&mut project));
            dismiss_popups(&mut project);
            dispatch(&mut project, zed_actions::command_palette::Toggle);
            shots.push(capture(&mut project));
            dismiss_popups(&mut project);
            click(&mut project, "tool_window_more_button");
            shots.push(capture(&mut project));
            dismiss_popups(&mut project);
            click(&mut project, "title_bar_search_field");
            shots.push(capture(&mut project));
            dismiss_popups(&mut project);
            open_push_dialog(&mut project);
            settle(&mut project);
            shots.push(capture(&mut project));
            dismiss_popups(&mut project);

            set_theme(&mut project, "One Light");
            shots.push(capture(&mut project));
            set_picture(&mut project, &fs, None).await;
            shots.push(capture(&mut project));
            set_theme(&mut project, "Eva Dark");
            shots.push(capture(&mut project));
            set_picture(&mut project, &fs, Some(BLUE_PICTURE)).await;
            project.cx.set_reduce_transparency(true);
            project.cx.update(|window, _| window.refresh());
            settle(&mut project);
            shots.push(capture(&mut project));

            let (width, height) = (1100u32, 720u32);
            let columns = 2usize;
            let rows = shots.len().div_ceil(columns) as u32;
            let mut sheet = image::RgbaImage::new(width * columns as u32, height * rows);
            for (index, shot) in shots.iter().enumerate() {
                let tile = image::imageops::resize(
                    shot,
                    width,
                    height,
                    image::imageops::FilterType::Triangle,
                );
                image::imageops::overlay(
                    &mut sheet,
                    &tile,
                    i64::from(width) * (index % columns) as i64,
                    i64::from(height) * (index / columns) as i64,
                );
            }
            save(&sheet, "contact-sheet");
        });
    }
}

/// Films a click on every button of the tool window bars: a frame after every task that finishes,
/// until nothing changes any more.
mod tool_window_film {
    use std::collections::BTreeMap;

    use gpui::{MouseDownEvent, MouseUpEvent, PlatformInput};

    use super::super::ui_script::changed_pixels;
    use super::*;

    /// Everything that is painted, by name or by place and color.
    type Frame = BTreeMap<String, String>;

    fn capture_elements(project: &mut Project) -> Frame {
        let mut frame = Frame::new();
        let mut occurrences = BTreeMap::<String, usize>::new();
        for (name, bounds) in project.cx.debug_bounds_with_prefix("") {
            let occurrence = occurrences.entry(name.clone()).or_default();
            frame.insert(format!("{name}#{occurrence}"), format!("{bounds:?}"));
            *occurrence += 1;
        }
        for quad in project.cx.update(|window, _| window.painted_quads()) {
            if quad.background.is_transparent() && quad.border_color.is_transparent() {
                continue;
            }
            frame.insert(
                format!(
                    "quad {:?} {:?} {:?}",
                    quad.bounds, quad.background, quad.border_color
                ),
                "painted".into(),
            );
        }
        frame
    }

    fn capture_image(project: &mut Project) -> image::RgbaImage {
        project.cx.update(|window, _| {
            window
                .render_to_image()
                .expect("the headless renderer captures the window")
        })
    }

    /// Smaller than an icon, so that one that blinks fills a good part of a cell.
    const CELL: u32 = 16;
    /// Antialiased edges change a few pixels of a cell, a line of text or an icon many.
    const CHANGED_PIXELS_IN_A_CELL: usize = 24;

    /// The top left corners of the cells of the window that look different in the two images.
    fn changed_cells(before: &image::RgbaImage, after: &image::RgbaImage) -> Vec<(u32, u32)> {
        assert_eq!(before.dimensions(), after.dimensions());
        let (width, height) = after.dimensions();
        (0..height)
            .step_by(CELL as usize)
            .flat_map(|top| {
                (0..width)
                    .step_by(CELL as usize)
                    .map(move |left| (left, top))
            })
            .filter(|(left, top)| {
                let size = (CELL.min(width - left), CELL.min(height - top));
                let cell = |image: &image::RgbaImage| {
                    image::imageops::crop_imm(image, *left, *top, size.0, size.1).to_image()
                };
                changed_pixels(&cell(before), &cell(after)) >= CHANGED_PIXELS_IN_A_CELL
            })
            .collect()
    }

    fn describe_change(cells: &[(u32, u32)]) -> String {
        let left = cells.iter().map(|cell| cell.0).min().unwrap_or_default();
        let top = cells.iter().map(|cell| cell.1).min().unwrap_or_default();
        let right = cells.iter().map(|cell| cell.0).max().unwrap_or_default() + CELL;
        let bottom = cells.iter().map(|cell| cell.1).max().unwrap_or_default() + CELL;
        format!(
            "{} cells between ({left}, {top}) and ({right}, {bottom}) changed after the first frame",
            cells.len()
        )
    }

    struct Film {
        frames: Vec<Frame>,
        /// Where the window changed after the first frame.
        changed_later: Vec<(u32, u32)>,
    }

    fn film(project: &mut Project, action: impl FnOnce(&mut Window, &mut App)) -> Film {
        let mut frames = vec![capture_elements(project)];
        project.cx.update(action);
        frames.push(capture_elements(project));
        let first_image = capture_image(project);
        let start = project.cx.executor().now();
        loop {
            while project.cx.executor().tick() {
                let frame = capture_elements(project);
                if frames.last() != Some(&frame) {
                    frames.push(frame);
                }
            }
            // `advance_clock` would run every task on the way, without a frame between them.
            if project.cx.executor().now() - start >= SETTLE
                || !project
                    .cx
                    .executor()
                    .dispatcher()
                    .as_test()
                    .expect("tests run on the test dispatcher")
                    .advance_clock_to_next_timer()
            {
                break;
            }
        }
        settle(project);
        frames.push(capture_elements(project));
        let last_image = capture_image(project);
        Film {
            frames,
            changed_later: changed_cells(&first_image, &last_image),
        }
    }

    impl Film {
        /// The elements that showed something else than the state before and the final one.
        fn flickers(&self) -> Vec<String> {
            self.frames
                .iter()
                .flat_map(|frame| frame.keys())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .filter_map(|element| {
                    let mut states = self
                        .frames
                        .iter()
                        .map(|frame| frame.get(element))
                        .collect::<Vec<_>>();
                    states.dedup();
                    (states.len() > 2).then(|| format!("{element}: {states:?}"))
                })
                .collect()
        }
    }

    fn press(project: &mut Project, position: Point<Pixels>) {
        project
            .cx
            .simulate_mouse_move(position, None, Modifiers::none());
        settle(project);
        project.cx.update(|window, cx| {
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..MouseDownEvent::default()
                }),
                cx,
            );
        });
        settle(project);
    }

    fn release(position: Point<Pixels>) -> impl FnOnce(&mut Window, &mut App) {
        move |window, cx| {
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..MouseUpEvent::default()
                }),
                cx,
            );
        }
    }

    #[test]
    fn a_blinking_icon_counts_as_a_change() {
        let before = image::RgbaImage::from_pixel(200, 100, image::Rgba([40, 40, 40, 255]));
        let mut after = before.clone();
        for (x, y) in (0..14).flat_map(|x| (0..14).map(move |y| (x, y))) {
            after.put_pixel(57 + x, 41 + y, image::Rgba([200, 200, 200, 255]));
        }
        assert!(!changed_cells(&before, &after).is_empty());
        assert!(changed_cells(&before, &before).is_empty());
    }

    // One test for each dock with panels, because every frame is painted and compared. By default
    // the right dock has none.
    #[test]
    fn left_tool_windows_open_and_close_in_one_frame() {
        assert_tool_windows_open_and_close_in_one_frame(DockPosition::Left);
    }

    #[test]
    fn bottom_tool_windows_open_and_close_in_one_frame() {
        assert_tool_windows_open_and_close_in_one_frame(DockPosition::Bottom);
    }

    fn assert_tool_windows_open_and_close_in_one_frame(bar: DockPosition) {
        run_design_test_with_renderer(gpui_platform::current_headless_renderer, async |cx| {
            let (mut project, _) = open_design_project(cx).await;
            apply(&mut project, DEFAULT_CONFIGURATION);
            close_all(&mut project);
            open_file(&mut project, "long_a.txt").await;
            settle(&mut project);

            let mut problems = Vec::new();
            let buttons = tool_window_buttons(&mut project)
                .into_iter()
                .filter(|(_, position, _)| *position == bar)
                .collect::<Vec<_>>();
            assert!(!buttons.is_empty(), "the bar has buttons");
            for (selector, position, _) in buttons {
                for step in ["opened first", "closed", "opened again", "closed again"] {
                    let button = painted(&mut project, &selector).center();
                    press(&mut project, button);
                    let film = film(&mut project, release(button));
                    let what = format!("{selector} {step} with the mouse");
                    // A panel loads its content when it is opened for the first time.
                    if step == "opened first" {
                        continue;
                    }
                    problems.extend(
                        film.flickers()
                            .into_iter()
                            .map(|flicker| format!("{what}: {flicker}")),
                    );
                    if !film.changed_later.is_empty() {
                        problems.push(format!("{what}: {}", describe_change(&film.changed_later)));
                    }
                }
                for step in ["opened", "closed"] {
                    let film = film(&mut project, |window, cx| {
                        let action: Box<dyn Action> = match position {
                            DockPosition::Left => Box::new(workspace::ToggleLeftDock),
                            DockPosition::Bottom => Box::new(workspace::ToggleBottomDock),
                            DockPosition::Right => Box::new(workspace::ToggleRightDock),
                        };
                        window.dispatch_action(action, cx);
                    });
                    let what = format!("{selector} {step} with the keyboard");
                    problems.extend(
                        film.flickers()
                            .into_iter()
                            .map(|flicker| format!("{what}: {flicker}")),
                    );
                    if !film.changed_later.is_empty() {
                        problems.push(format!("{what}: {}", describe_change(&film.changed_later)));
                    }
                }
            }
            assert!(
                problems.is_empty(),
                "{} problems:\n{}",
                problems.len(),
                problems.join("\n")
            );
        });
    }
}
