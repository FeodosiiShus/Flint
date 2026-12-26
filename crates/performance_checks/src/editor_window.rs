use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    path::Path,
    process::Command,
    sync::Arc,
    thread,
    time::Duration,
};

use breadcrumbs::Breadcrumbs;
use diagnostics::ProjectDiagnosticsPanel;
use git_ui::{changes_panel::ChangesPanel, git_panel::GitPanel};
use gpui::{
    Action, AppContext as _, BorrowAppContext as _, DevicePixels, Entity, Focusable as _,
    HeadlessAtlas, Modifiers, PlatformAtlas, PlatformHeadlessRenderer, PlatformInput, Scene,
    ScrollDelta, ScrollWheelEvent, Size, TouchPhase, point, px,
};
use project::{LocalProjectFlags, Project};
use project_panel::ProjectPanel;
use search_everywhere::SearchPanel;
use settings::SettingsStore;
use workspace::{MultiWorkspace, Pane, Workspace};

use crate::{
    AppContext, MAXIMUM_FRAMES_PER_ACTION, WindowContext, agents::app_state, start_app_on, wait_for,
};

const FOLDERS: usize = 40;
const FILES: usize = 2_000;
const CHANGED_FILES: usize = 300;
const OPEN_TABS: usize = 20;
const LINES_PER_FILE: usize = 200;
/// GPUI keeps presenting the same frame for a second after input that comes 60 times a second or
/// more often, which would count here as frames. A user doesn't scroll or type faster.
const INPUT_PAUSE: Duration = Duration::from_millis(25);
const IDLE_CHECKS: usize = 40;
const IDLE_PAUSE: Duration = Duration::from_millis(50);
const STEP_QUIET_CHECKS: usize = 3;
const STEP_PAUSE: Duration = Duration::from_millis(20);
const QUIET_CHECKS: usize = 20;
const PREPARE_QUIET_CHECKS: usize = 8;
/// Longer than the delayed work that follows opening a file, such as hiding the names at the
/// cursors and saving.
const IDLE_QUIET_CHECKS: usize = 100;
const MAXIMUM_CHECKS_UNTIL_QUIET: usize = 2_000;
/// Where the sidebar and the editor are in every design of the window.
const SIDEBAR: (f32, f32) = (120., 400.);
const EDITOR: (f32, f32) = (700., 400.);

thread_local! {
    static IS_RECORDING: Cell<bool> = const { Cell::new(false) };
    static DRAWN_FRAMES: Cell<usize> = const { Cell::new(0) };
    static FRAMES: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

/// Keeps a fingerprint of what every drawn frame shows.
struct SceneRecorder {
    atlas: Arc<HeadlessAtlas>,
}

impl PlatformHeadlessRenderer for SceneRecorder {
    fn render_scene_to_image(
        &mut self,
        _: &Scene,
        _: Size<DevicePixels>,
    ) -> anyhow::Result<image::RgbaImage> {
        anyhow::bail!("the recorder draws no picture")
    }

    fn render_scene(&mut self, scene: &Scene, _: Size<DevicePixels>) -> anyhow::Result<()> {
        DRAWN_FRAMES.set(DRAWN_FRAMES.get() + 1);
        if IS_RECORDING.get() {
            let mut hasher = DefaultHasher::new();
            format!(
                "{:?}{:?}{:?}{:?}{:?}{:?}{:?}{:?}",
                scene.backdrops,
                scene.shadows,
                scene.quads,
                scene.paths,
                scene.underlines,
                scene.monochrome_sprites,
                scene.subpixel_sprites,
                scene.polychrome_sprites,
            )
            .hash(&mut hasher);
            FRAMES.with_borrow_mut(|frames| frames.push(hasher.finish()));
        }
        Ok(())
    }

    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.atlas.clone()
    }
}

/// How an action of the user reached the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// The frames that were drawn until nothing changed anymore.
    pub frames: usize,
    /// The most different pictures one step showed one after the other. More than one is a
    /// flicker: something was shown and then changed.
    pub looks: usize,
}

impl Shown {
    fn add(&mut self, step: Shown) {
        self.frames += step.frames;
        self.looks = self.looks.max(step.looks);
    }
}

/// The window of the editor with a large project: thousands of files, hundreds of changes and
/// many open tabs.
pub struct EditorWindow {
    app: AppContext,
    window: WindowContext,
    workspace: Entity<Workspace>,
    _project_directory: tempfile::TempDir,
    /// Off where instructions are counted, so that only what the app does is counted.
    is_looking: bool,
}

impl EditorWindow {
    /// A window in which timers still fire, as they do for the user.
    pub fn with_running_timers() -> Self {
        let directory = large_project();
        let mut app = start_app_on(Some(Box::new(|| {
            Ok(Some(Box::new(SceneRecorder {
                atlas: Arc::default(),
            })))
        })));
        let app_state = app_state(&mut app);
        app.update(init);
        let project = app.update(|cx| {
            Project::local(
                app_state.client.clone(),
                app_state.node_runtime.clone(),
                app_state.user_store.clone(),
                app_state.languages.clone(),
                app_state.fs.clone(),
                // Without an environment the project asks a login shell for one by running this
                // binary with `--printenv`, which would start all the scenarios again.
                Some(std::env::vars().collect()),
                LocalProjectFlags::default(),
                cx,
            )
        });
        let worktree = project.update(&mut app, |project, cx| {
            project.find_or_create_worktree(directory.path(), true, cx)
        });
        wait_for(worktree, &app).expect("the project opens");
        app.settle();

        let mut window = app.add_empty_window();
        let workspace = window.update(|window, cx| {
            let workspace = cx.new(|cx| Workspace::new(None, project, app_state, window, cx));
            window.replace_root(cx, |window, cx| {
                MultiWorkspace::new(workspace.clone(), window, cx)
            });
            add_breadcrumbs(&workspace, window, cx);
            window.focus(&workspace.focus_handle(cx), cx);
            workspace
        });
        app.settle();

        let mut this = Self {
            app,
            window,
            workspace,
            _project_directory: directory,
            is_looking: true,
        };
        this.add_panels();
        this.open_tabs();
        this.wait_for_changes();
        this.wait_until_quiet(QUIET_CHECKS);
        this
    }

    /// A window in which nothing happens by itself.
    pub fn open() -> Self {
        let mut this = Self::with_running_timers();
        this.app.settle_and_hold_timers();
        this
    }

    /// Waits for git and the file watcher, which work outside of the executors, so that nothing
    /// of the setup arrives in the middle of a scenario.
    fn wait_until_quiet(&mut self, needed_checks: usize) {
        let mut quiet_checks = 0;
        for _ in 0..MAXIMUM_CHECKS_UNTIL_QUIET {
            let drawn = DRAWN_FRAMES.get();
            thread::sleep(IDLE_PAUSE);
            self.app.settle();
            quiet_checks = if DRAWN_FRAMES.get() == drawn {
                quiet_checks + 1
            } else {
                0
            };
            if quiet_checks == needed_checks {
                return;
            }
        }
        panic!("the window doesn't come to rest");
    }

    /// A window in which nothing happens by itself and nothing looks at what is drawn.
    pub fn open_to_measure() -> Self {
        let mut this = Self::open();
        this.is_looking = false;
        this
    }

    /// Waits until git has said which files were changed, which takes long on a slow machine.
    fn wait_for_changes(&mut self) {
        for _ in 0..MAXIMUM_CHECKS_UNTIL_QUIET {
            self.app.settle();
            let changed_files = self.workspace.read_with(&self.app, |workspace, cx| {
                let repository = workspace.project().read(cx).active_repository(cx);
                repository.map_or(0, |repository| repository.read(cx).cached_status().count())
            });
            if changed_files == CHANGED_FILES {
                return;
            }
            thread::sleep(IDLE_PAUSE);
        }
        panic!("git doesn't report the changed files");
    }

    fn add_panels(&mut self) {
        let workspace = self.workspace.downgrade();
        let panels = self.window.update(|window, cx| {
            window.spawn(cx, async move |cx| {
                let project_panel = ProjectPanel::load(workspace.clone(), cx.clone()).await?;
                let changes_panel = ChangesPanel::load(workspace.clone(), cx.clone()).await?;
                let git_panel = GitPanel::load(workspace.clone(), cx.clone()).await?;
                let search_panel = SearchPanel::load(workspace.clone(), cx.clone()).await?;
                let problems_panel =
                    ProjectDiagnosticsPanel::load(workspace.clone(), cx.clone()).await?;
                workspace.update_in(cx, |workspace, window, cx| {
                    workspace.add_panel(project_panel, window, cx);
                    workspace.add_panel(changes_panel, window, cx);
                    workspace.add_panel(git_panel, window, cx);
                    workspace.add_panel(search_panel, window, cx);
                    workspace.add_panel(problems_panel, window, cx);
                    workspace.finish_dock_restoration(cx);
                })
            })
        });
        wait_for(panels, &self.app).expect("the panels load");
        self.app.settle();
    }

    fn open_tabs(&mut self) {
        for index in 0..OPEN_TABS {
            let workspace = self.workspace.clone();
            let item = self.window.update(|window, cx| {
                workspace.update(cx, |workspace, cx| {
                    let worktree = workspace
                        .project()
                        .read(cx)
                        .worktrees(cx)
                        .next()
                        .expect("the project has a folder");
                    let name = util::rel_path::RelPath::from_unix_str(&file_name(index))
                        .expect("the file name is a relative path")
                        .into_arc();
                    let path = (worktree.read(cx).id(), name);
                    workspace.open_path(path, None, true, window, cx)
                })
            });
            wait_for(item, &self.app).expect("the file opens");
            self.app.settle();
        }
    }

    /// Does the action and records what the window shows until it stays as it is.
    fn record(&mut self, input: impl FnOnce(&mut WindowContext)) -> Shown {
        if !self.is_looking {
            let drawn = DRAWN_FRAMES.get();
            input(&mut self.window);
            self.draw_until_nothing_changes(STEP_QUIET_CHECKS);
            let frames = DRAWN_FRAMES.get() - drawn;
            assert!(frames > 0, "the action draws the window");
            return Shown { frames, looks: 0 };
        }
        self.draw_until_nothing_changes(1);
        FRAMES.with_borrow_mut(Vec::clear);
        IS_RECORDING.set(true);
        self.window.update(|window, _| window.refresh());
        self.draw_until_nothing_changes(1);
        let before = FRAMES.with_borrow_mut(std::mem::take).pop();

        input(&mut self.window);
        self.draw_until_nothing_changes(STEP_QUIET_CHECKS);
        IS_RECORDING.set(false);
        let mut looks = FRAMES.with_borrow_mut(std::mem::take);
        let frames = looks.len();
        looks.dedup();
        assert!(
            looks.last().is_some() && looks.last() != before.as_ref(),
            "the action changes what the window shows"
        );
        Shown {
            frames,
            looks: looks.len(),
        }
    }

    /// Draws the frame that follows right away, and then one for all that finished in the
    /// background since the last one. Unlike `draw_until_still` it goes on when the action itself
    /// had nothing to draw, as one that opens something once a task is done, and it waits for git,
    /// which answers outside of the executors: else what it says would arrive in a later step or
    /// not at all, as fast as the machine is.
    fn draw_until_nothing_changes(&self, needed_checks: usize) {
        self.app.draw_scheduled_frames();
        let mut frame_count = 0;
        let mut quiet_checks = 0;
        while quiet_checks < needed_checks {
            self.app.run_until_idle_without_frames();
            if self.app.draw_scheduled_frames() {
                quiet_checks = 0;
                frame_count += 1;
                assert!(
                    frame_count < MAXIMUM_FRAMES_PER_ACTION,
                    "the window doesn't stop drawing"
                );
            } else {
                quiet_checks += 1;
                if quiet_checks < needed_checks {
                    thread::sleep(STEP_PAUSE);
                }
            }
        }
    }

    pub fn dispatch(&mut self, action: impl Action) -> Shown {
        self.record(|window| {
            window.update(|window, cx| window.dispatch_action(Box::new(action), cx));
        })
    }

    /// Does each of the actions in turn, `rounds` times.
    pub fn repeat(&mut self, actions: &[&dyn Action], rounds: usize) -> Shown {
        let mut shown = Shown::default();
        for _ in 0..rounds {
            for action in actions {
                shown.add(self.dispatch_boxed(action.boxed_clone()));
            }
        }
        shown
    }

    fn dispatch_boxed(&mut self, action: Box<dyn Action>) -> Shown {
        self.record(|window| {
            window.update(|window, cx| window.dispatch_action(action, cx));
        })
    }

    /// Does the action without looking at what it shows.
    pub fn prepare(&mut self, action: impl Action) {
        self.window
            .update(|window, cx| window.dispatch_action(Box::new(action), cx));
        self.wait_until_quiet(PREPARE_QUIET_CHECKS);
    }

    pub fn scroll_sidebar(&mut self, step_count: usize) -> Shown {
        self.scroll(SIDEBAR, step_count)
    }

    pub fn scroll_editor(&mut self, step_count: usize) -> Shown {
        self.scroll(EDITOR, step_count)
    }

    fn scroll(&mut self, (x, y): (f32, f32), step_count: usize) -> Shown {
        let mut shown = Shown::default();
        for _ in 0..step_count {
            thread::sleep(INPUT_PAUSE);
            shown.add(self.record(|window| {
                window.update(|window, cx| {
                    window.dispatch_event(
                        PlatformInput::ScrollWheel(ScrollWheelEvent {
                            position: point(px(x), px(y)),
                            delta: ScrollDelta::Pixels(point(px(0.), px(-72.))),
                            modifiers: Modifiers::none(),
                            touch_phase: TouchPhase::Moved,
                        }),
                        cx,
                    );
                });
            }));
        }
        shown
    }

    /// Types into whatever has the focus.
    pub fn type_text(&mut self, text: &str) -> Shown {
        let mut shown = Shown::default();
        for character in text.chars() {
            thread::sleep(INPUT_PAUSE);
            shown.add(self.record(|window| {
                window.update(|window, cx| {
                    let keystroke = gpui::Keystroke {
                        modifiers: Modifiers::none(),
                        key: character.to_string(),
                        key_char: Some(character.to_string()),
                    };
                    window.dispatch_keystroke(keystroke, cx);
                });
            }));
        }
        shown
    }

    /// The frames that are drawn while the user does nothing.
    pub fn stay_idle(&mut self) -> usize {
        self.wait_until_quiet(IDLE_QUIET_CHECKS);
        FRAMES.with_borrow_mut(Vec::clear);
        IS_RECORDING.set(true);
        for _ in 0..IDLE_CHECKS {
            thread::sleep(IDLE_PAUSE);
            self.app.run_until_idle();
        }
        IS_RECORDING.set(false);
        FRAMES.with_borrow_mut(std::mem::take).len()
    }

    /// The names of the panels that are shown, to check that a scenario did all of its work.
    pub fn open_panels(&self) -> Vec<&'static str> {
        self.workspace.read_with(&self.app, |workspace, cx| {
            workspace
                .all_docks()
                .into_iter()
                .filter_map(|dock| {
                    let dock = dock.read(cx);
                    dock.visible_panel().map(|panel| panel.persistent_name())
                })
                .collect()
        })
    }

    pub fn tab_count(&self) -> usize {
        self.workspace.read_with(&self.app, |workspace, cx| {
            workspace
                .items(cx)
                .map(|item| item.item_id())
                .collect::<HashSet<_>>()
                .len()
        })
    }
}

fn init(cx: &mut gpui::App) {
    cx.update_global(|store: &mut SettingsStore, cx| {
        store
            .set_user_settings(
                r#"{
                    "cursor_blink": false,
                    "project_diagnostics_panel": { "dock": "right" }
                }"#,
                cx,
            )
            .expect("the settings of the scenarios are valid");
    });
    title_bar::init(cx);
    project_panel::init(cx);
    git_ui::init(cx);
    search_everywhere::init(cx);
    diagnostics::init(cx);
}

fn add_breadcrumbs(workspace: &Entity<Workspace>, window: &mut gpui::Window, cx: &mut gpui::App) {
    let panes: Vec<Entity<Pane>> = workspace.read(cx).panes().to_vec();
    for pane in panes {
        let breadcrumbs = cx.new(|_| Breadcrumbs::new());
        pane.update(cx, |pane, cx| {
            pane.toolbar().update(cx, |toolbar, cx| {
                toolbar.add_item(breadcrumbs, window, cx);
            });
        });
    }
}

fn file_name(index: usize) -> String {
    format!("file_{index:04}.rs")
}

/// A repository with so many files that only a part of them fits into the window, of which some
/// were changed since the last commit.
fn large_project() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("a temporary directory can be made");
    let root = directory.path();
    for index in 0..FOLDERS {
        std::fs::create_dir(root.join(format!("folder_{index:02}"))).expect("folders can be made");
    }
    let content = (0..LINES_PER_FILE)
        .map(|line| format!("pub const VALUE_{line}: usize = {line};\n"))
        .collect::<String>();
    for index in 0..FILES {
        std::fs::write(root.join(file_name(index)), &content).expect("files can be written");
    }
    git(root, &["init", "--quiet"]);
    git(root, &["add", "--all"]);
    git(root, &["commit", "--quiet", "--message", "Start"]);
    let changed = format!("{content}pub const ADDED: usize = 0;\n");
    for index in 0..CHANGED_FILES {
        std::fs::write(root.join(file_name(index)), &changed).expect("files can be written");
    }
    directory
}

fn git(root: &Path, arguments: &[&str]) {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=Performance",
            "-c",
            "user.email=performance@example.com",
        ])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(arguments)
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
