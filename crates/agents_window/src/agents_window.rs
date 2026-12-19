mod acp;
mod harness;
mod thread;
mod usage;
mod worktree;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use editor::{Editor, EditorElement, EditorStyle};
use fs::Fs;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Context, Entity, EventEmitter, FocusHandle,
    Focusable, Global, KeyContext, PathPromptOptions, PromptLevel, Render, SharedString,
    Subscription, Task, TextStyle, TitlebarOptions, WeakEntity, Window, WindowBackgroundAppearance,
    WindowBounds, WindowControlArea, WindowHandle, WindowOptions, actions, ease_out_quint, point,
    pulsating_between, px, size,
};
use project::{Project, project_settings::ProjectSettings};
use settings::Settings as _;
use terminal::{Terminal, terminal_settings::TerminalSettings};
use terminal_view::TerminalView;
use theme::ActiveTheme as _;
use ui::{
    AgentThreadStatus, ChoiceCard, CloseButton, CloseButtonSize, ContextMenu, DropdownMenu,
    KeyBinding, ProgressBar, ThreadItem, ThreadItemWorktreeInfo, Tooltip, WorktreeKind, prelude::*,
};
use util::ResultExt as _;
use workspace::{AppState, OpenOptions, Workspace};

pub use zed_actions::agents_window::OpenAgentsWindow;

use harness::{Harness, HarnessModel};
use usage::{
    COMMAND_TIMEOUT, CommandRunner, NEAR_LIMIT_PERCENT, SystemCommandRunner, UsageEnvironment,
    UsageMonitor, UsageSources, UsageState,
};
use worktree::{CheckoutChoice, WorktreeEntry};

actions!(
    agents_window,
    [
        /// Starts an agent session with the composer's choices.
        StartSession,
        /// Shows the composer for a new agent session.
        NewSession,
        /// Selects the session below the active one.
        NextSession,
        /// Selects the session above the active one.
        PreviousSession,
        /// Stops the active session's agent and closes its terminal.
        CloseSession,
        /// Opens the active session's folder in a Flint window.
        OpenSessionFolder,
        /// Fetches subscription usage again.
        RefreshUsage,
    ]
);

const SIDEBAR_WIDTH: f32 = 280.;
const TITLEBAR_HEIGHT: f32 = 38.;
/// A session that printed nothing for this long is waiting for the user.
const IDLE_AFTER: Duration = Duration::from_millis(1500);
const ACTIVITY_POLL: Duration = Duration::from_millis(400);
const SIDEBAR_OPACITY: f32 = 0.55;
const CONTENT_OPACITY: f32 = 0.78;

pub fn init(cx: &mut App) {
    // Deferred because an action dispatched in the agents window runs while
    // that window is taken out for the update, so it could not be reused.
    cx.on_action(|_: &OpenAgentsWindow, cx| cx.defer(|cx| open_agents_window(Vec::new(), cx)));
    cx.observe_new(|workspace: &mut Workspace, _, _| {
        workspace.register_action(|workspace, _: &OpenAgentsWindow, _, cx| {
            let folders = workspace
                .visible_worktrees(cx)
                .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
                .collect();
            cx.defer(|cx| open_agents_window(folders, cx));
        });
    })
    .detach();
}

struct GlobalAgentsWindow(WindowHandle<AgentsWindow>);

impl Global for GlobalAgentsWindow {}

pub fn open_agents_window(folders: Vec<PathBuf>, cx: &mut App) {
    let existing = cx
        .try_global::<GlobalAgentsWindow>()
        .map(|GlobalAgentsWindow(handle)| *handle);
    if let Some(handle) = existing
        && handle
            .update(cx, |agents_window, window, cx| {
                agents_window.add_folders(folders.clone(), cx);
                window.activate_window();
            })
            .is_ok()
    {
        return;
    }
    let Some(app_state) = AppState::try_global(cx) else {
        log::error!("cannot open the agents window before the app state exists");
        return;
    };

    let bounds = WindowBounds::centered(size(px(1180.), px(760.)), cx);
    let handle = cx.open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Agents".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(14.), px(13.))),
            }),
            window_bounds: Some(bounds),
            focus: true,
            show: true,
            is_movable: true,
            app_owns_titlebar_drag: true,
            window_background: WindowBackgroundAppearance::Blurred,
            window_min_size: Some(size(px(720.), px(440.))),
            app_id: Some(
                release_channel::ReleaseChannel::global(cx)
                    .app_id()
                    .to_owned(),
            ),
            ..Default::default()
        },
        |window, cx| {
            let services = AgentsServices::system(cx.background_executor().clone());
            cx.new(|cx| AgentsWindow::new(app_state, services, folders, window, cx))
        },
    );
    match handle {
        Ok(handle) => cx.set_global(GlobalAgentsWindow(handle)),
        Err(error) => log::error!("failed to open the agents window: {error:#}"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SessionActivity {
    Starting,
    Working,
    Waiting,
    Exited,
}

impl SessionActivity {
    fn thread_status(self) -> AgentThreadStatus {
        match self {
            SessionActivity::Starting | SessionActivity::Working => AgentThreadStatus::Running,
            SessionActivity::Waiting => AgentThreadStatus::WaitingForConfirmation,
            SessionActivity::Exited => AgentThreadStatus::Completed,
        }
    }

    fn label(self) -> &'static str {
        match self {
            SessionActivity::Starting => "Starting",
            SessionActivity::Working => "Working",
            SessionActivity::Waiting => "Waiting for you",
            SessionActivity::Exited => "Exited",
        }
    }
}

type SessionId = usize;

struct AgentSession {
    id: SessionId,
    harness: Harness,
    model: Option<SharedString>,
    title: SharedString,
    directory: PathBuf,
    branch: Option<SharedString>,
    is_linked_worktree: bool,
    terminal: Entity<Terminal>,
    terminal_view: Entity<TerminalView>,
    activity: SessionActivity,
    last_output: Instant,
    started_at: Instant,
    saw_harness: bool,
    elapsed_label: String,
    _subscription: Subscription,
}

#[derive(Default)]
struct FolderCheckouts {
    is_repository: bool,
    worktrees: Vec<WorktreeEntry>,
}

/// What the window reaches outside the app: programs it runs and where the
/// harnesses keep their sign-ins. Tests swap these for fakes.
pub struct AgentsServices {
    commands: Arc<dyn CommandRunner>,
    usage_environment: UsageEnvironment,
    search_path: Option<std::ffi::OsString>,
    git_binary: Option<PathBuf>,
}

impl AgentsServices {
    fn system(executor: gpui::BackgroundExecutor) -> Self {
        Self {
            commands: Arc::new(SystemCommandRunner::new(executor)),
            usage_environment: UsageEnvironment::from_process(),
            git_binary: which::which("git").log_err(),
            search_path: std::env::var_os("PATH"),
        }
    }
}

pub struct AgentsWindow {
    app_state: Arc<AppState>,
    services: AgentsServices,
    project: Entity<Project>,
    usage: Entity<UsageMonitor>,
    focus_handle: FocusHandle,
    sessions: Vec<AgentSession>,
    active_session: Option<SessionId>,
    next_session_id: SessionId,
    folders: Vec<PathBuf>,
    selected_folder: Option<PathBuf>,
    checkouts: FolderCheckouts,
    installed: Vec<(Harness, bool)>,
    selected_harness: Harness,
    selected_model: HarnessModel,
    models: HashMap<Harness, Vec<HarnessModel>>,
    models_listed: HashSet<Harness>,
    checkout_mode: CheckoutMode,
    selected_worktree: Option<PathBuf>,
    open_in_flint: bool,
    prompt_editor: Entity<Editor>,
    branch_editor: Entity<Editor>,
    error: Option<SharedString>,
    starting: bool,
    should_move_window: bool,
    close_confirmed: bool,
    _refresh_checkouts: Task<()>,
    _detect_harnesses: Task<()>,
    _activity_poll: Task<()>,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CheckoutMode {
    Local,
    NewWorktree,
    ExistingWorktree,
}

impl EventEmitter<()> for AgentsWindow {}

impl Focusable for AgentsWindow {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.active_session() {
            Some(session) => session.terminal_view.focus_handle(cx),
            None => self.prompt_editor.focus_handle(cx),
        }
    }
}

impl AgentsWindow {
    fn new(
        app_state: Arc<AppState>,
        services: AgentsServices,
        folders: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let project = Project::local(
            app_state.client.clone(),
            app_state.node_runtime.clone(),
            app_state.user_store.clone(),
            app_state.languages.clone(),
            app_state.fs.clone(),
            None,
            project::LocalProjectFlags {
                init_worktree_trust: false,
            },
            cx,
        );
        let usage = cx.new(|cx| {
            UsageMonitor::new(
                UsageSources::new(
                    app_state.client.http_client(),
                    app_state.fs.clone(),
                    services.commands.clone(),
                    services.usage_environment.clone(),
                ),
                cx,
            )
        });
        let prompt_editor = cx.new(|cx| {
            let mut editor = Editor::auto_height(3, 12, window, cx);
            editor.set_placeholder_text(
                "Describe the task, or leave empty to start an interactive session…",
                window,
                cx,
            );
            editor
        });
        let branch_editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Branch for the new worktree", window, cx);
            editor
        });
        // A harness installed while the window was open is picked up when the
        // user comes back to it.
        let subscriptions = vec![
            cx.observe(&usage, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.detect_harnesses(cx);
                }
            }),
        ];
        let weak_this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            weak_this
                .update(cx, |this, cx| this.should_close_window(window, cx))
                .unwrap_or(true)
        });

        let mut this = Self {
            app_state,
            services,
            project,
            usage,
            focus_handle: cx.focus_handle(),
            sessions: Vec::new(),
            active_session: None,
            next_session_id: 0,
            folders: Vec::new(),
            selected_folder: None,
            checkouts: FolderCheckouts::default(),
            installed: Harness::ALL
                .iter()
                .map(|harness| (*harness, true))
                .collect(),
            selected_harness: Harness::ClaudeCode,
            selected_model: HarnessModel::harness_default(),
            models_listed: HashSet::default(),
            models: Harness::ALL
                .iter()
                .map(|harness| (*harness, harness.known_models()))
                .collect(),
            checkout_mode: CheckoutMode::Local,
            selected_worktree: None,
            open_in_flint: false,
            prompt_editor,
            branch_editor,
            error: None,
            starting: false,
            should_move_window: false,
            close_confirmed: false,
            _refresh_checkouts: Task::ready(()),
            _detect_harnesses: Task::ready(()),
            _activity_poll: Task::ready(()),
            _subscriptions: subscriptions,
        };
        this.add_folders(folders, cx);
        this.detect_harnesses(cx);
        this._activity_poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(ACTIVITY_POLL).await;
                if this
                    .update(cx, |this, cx| this.update_activity(Instant::now(), cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        window.focus(&this.prompt_editor.focus_handle(cx), cx);
        this
    }

    fn add_folders(&mut self, folders: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(first) = folders.first().cloned() else {
            return;
        };
        for folder in folders.into_iter().rev() {
            self.folders.retain(|existing| existing != &folder);
            self.folders.insert(0, folder);
        }
        self.select_folder(first, cx);
    }

    fn select_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        if !self.folders.contains(&folder) {
            self.folders.insert(0, folder.clone());
        }
        self.selected_folder = Some(folder.clone());
        self.selected_worktree = None;
        self.checkouts = FolderCheckouts::default();
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        self._refresh_checkouts = cx.spawn(async move |this, cx| {
            let checkouts = cx
                .background_spawn({
                    let folder = folder.clone();
                    async move {
                        let repository = worktree::repository_for_folder(
                            fs.as_ref(),
                            &folder,
                            git_binary.as_deref(),
                        )
                        .await
                        .log_err()
                        .flatten();
                        match repository {
                            Some(repository) => FolderCheckouts {
                                is_repository: true,
                                worktrees: worktree::list_worktrees(repository.repository.as_ref())
                                    .await
                                    .log_err()
                                    .unwrap_or_default(),
                            },
                            None => FolderCheckouts::default(),
                        }
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                if this.selected_folder.as_ref() == Some(&folder) {
                    if !checkouts.is_repository {
                        this.checkout_mode = CheckoutMode::Local;
                    }
                    this.checkouts = checkouts;
                    cx.notify();
                }
            })
            .ok();
        });
        cx.notify();
    }

    fn detect_harnesses(&mut self, cx: &mut Context<Self>) {
        self._detect_harnesses = cx.spawn(async move |this, cx| {
            let Ok((search_path, commands)) = this.read_with(cx, |this, _| {
                (
                    this.services.search_path.clone(),
                    this.services.commands.clone(),
                )
            }) else {
                return;
            };
            let installed = cx
                .background_spawn(async move {
                    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
                    Harness::ALL
                        .iter()
                        .map(|harness| {
                            let found =
                                harness::find_program(harness.program(), search_path.clone(), &cwd);
                            (*harness, found.is_some())
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let Ok(already_listed) = this.read_with(cx, |this, _| this.models_listed.clone())
            else {
                return;
            };
            let listings = installed
                .iter()
                .filter(|(harness, installed)| *installed && !already_listed.contains(harness))
                .filter_map(|(harness, _)| Some((*harness, harness.list_models_command()?)))
                .map(|(harness, arguments)| {
                    let commands = commands.clone();
                    cx.background_spawn(async move {
                        let models = commands
                            .run(harness.program(), arguments, COMMAND_TIMEOUT)
                            .await
                            .and_then(|output| harness.parse_models(&output));
                        (harness, models)
                    })
                })
                .collect::<Vec<_>>();
            this.update(cx, |this, cx| {
                let installed_harnesses = installed
                    .iter()
                    .filter(|(_, installed)| *installed)
                    .map(|(harness, _)| *harness)
                    .collect::<Vec<_>>();
                this.models_listed
                    .extend(installed_harnesses.iter().copied());
                this.usage.update(cx, |usage, cx| {
                    usage.watch_harnesses(installed_harnesses, cx)
                });
                this.installed = installed;
                if let Some((harness, _)) = this
                    .installed
                    .iter()
                    .find(|(_, installed)| *installed)
                    .copied()
                    && !this.is_installed(this.selected_harness)
                {
                    this.select_harness(harness, cx);
                }
                cx.notify();
            })
            .ok();
            for (harness, models) in futures::future::join_all(listings).await {
                match models {
                    Ok(models) => {
                        this.update(cx, |this, cx| {
                            this.models.insert(harness, models);
                            cx.notify();
                        })
                        .ok();
                    }
                    Err(error) => {
                        log::info!("{} model list unavailable: {error:#}", harness.name())
                    }
                }
            }
        });
    }

    fn is_installed(&self, harness: Harness) -> bool {
        self.installed
            .iter()
            .any(|(candidate, installed)| *candidate == harness && *installed)
    }

    fn select_harness(&mut self, harness: Harness, cx: &mut Context<Self>) {
        if self.selected_harness != harness {
            self.selected_harness = harness;
            self.selected_model = HarnessModel::harness_default();
        }
        cx.notify();
    }

    fn active_session(&self) -> Option<&AgentSession> {
        let active = self.active_session?;
        self.sessions.iter().find(|session| session.id == active)
    }

    fn activate_session(
        &mut self,
        id: Option<SessionId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active_session = id;
        let focus_handle = self.focus_handle(cx);
        window.focus(&focus_handle, cx);
        cx.notify();
    }

    fn new_session(&mut self, _: &NewSession, window: &mut Window, cx: &mut Context<Self>) {
        self.activate_session(None, window, cx);
    }

    fn step_session(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.sessions.is_empty() {
            return;
        }
        let count = self.sessions.len() as isize;
        let current = self
            .active_session
            .and_then(|id| self.sessions.iter().position(|session| session.id == id))
            .map(|index| index as isize)
            .unwrap_or(if offset > 0 { -1 } else { count });
        let next = (current + offset).rem_euclid(count) as usize;
        let id = self.sessions.get(next).map(|session| session.id);
        self.activate_session(id, window, cx);
    }

    fn close_session(&mut self, _: &CloseSession, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.active_session() else {
            return;
        };
        let id = session.id;
        if session.activity == SessionActivity::Exited {
            self.remove_session(id, window, cx);
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Stop {}?", session.title),
            Some("The agent is still running. Closing the session ends it."),
            &["Stop Agent", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                this.update_in(cx, |this, window, cx| this.remove_session(id, window, cx))?;
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    fn running_sessions(&self) -> usize {
        self.sessions
            .iter()
            .filter(|session| session.activity != SessionActivity::Exited)
            .count()
    }

    /// Returns whether the window may close now. Otherwise asks the user and
    /// closes the window once they agree.
    fn should_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let running = self.running_sessions();
        if running == 0 || self.close_confirmed {
            return true;
        }
        let message = if running == 1 {
            "Stop the running agent?".to_string()
        } else {
            format!("Stop {running} running agents?")
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &message,
            Some("Closing the window ends every session in it."),
            &["Stop and Close", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                this.update_in(cx, |this, window, _| {
                    this.close_confirmed = true;
                    window.remove_window();
                })?;
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
        false
    }

    fn remove_session(&mut self, id: SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.sessions.iter().position(|session| session.id == id) else {
            return;
        };
        self.sessions.remove(index);
        if self.active_session == Some(id) {
            let next = self
                .sessions
                .get(index)
                .or_else(|| self.sessions.last())
                .map(|session| session.id);
            self.activate_session(next, window, cx);
        }
        cx.notify();
    }

    fn open_session_folder(
        &mut self,
        _: &OpenSessionFolder,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(directory) = self
            .active_session()
            .map(|session| session.directory.clone())
        {
            self.open_in_workspace(directory, cx);
        }
    }

    fn open_in_workspace(&self, directory: PathBuf, cx: &mut Context<Self>) {
        workspace::open_paths(
            &[directory],
            self.app_state.clone(),
            OpenOptions::default(),
            cx,
        )
        .detach_and_log_err(cx);
    }

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            let Some(folder) = paths
                .await
                .ok()
                .and_then(|result| result.log_err().flatten())
                .and_then(|paths| paths.into_iter().next())
            else {
                return;
            };
            this.update(cx, |this, cx| this.select_folder(folder, cx))
                .ok();
        })
        .detach();
    }

    fn start_session(&mut self, _: &StartSession, window: &mut Window, cx: &mut Context<Self>) {
        if self.starting {
            return;
        }
        let Some(folder) = self.selected_folder.clone() else {
            self.error = Some("Choose a folder for the agent to work in.".into());
            cx.notify();
            return;
        };
        let checkout = match self.checkout_mode {
            CheckoutMode::Local => CheckoutChoice::Local,
            CheckoutMode::NewWorktree => {
                let input = self.branch_editor.read(cx).text(cx);
                match worktree::branch_name_from_input(&input) {
                    Some(branch) => CheckoutChoice::NewWorktree { branch },
                    None => {
                        self.error = Some("Name the branch for the new worktree.".into());
                        cx.notify();
                        return;
                    }
                }
            }
            CheckoutMode::ExistingWorktree => match self.selected_worktree.clone() {
                Some(path) => CheckoutChoice::ExistingWorktree { path },
                None => {
                    self.error = Some("Choose one of the folder's worktrees.".into());
                    cx.notify();
                    return;
                }
            },
        };
        let harness = self.selected_harness;
        let model = Some(self.selected_model.id.clone()).filter(|model| !model.is_empty());
        let prompt = self.prompt_editor.read(cx).text(cx);
        let prompt = Some(prompt).filter(|prompt| !prompt.trim().is_empty());
        let open_in_flint = self.open_in_flint;
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        let shell_kind = TerminalSettings::get_global(cx).shell.shell_kind(false);
        let executor = cx.background_executor().clone();
        let worktree_directory = ProjectSettings::get_global(cx)
            .git
            .worktree_directory
            .clone();

        self.starting = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = async {
                let checkout = resolve_checkout(
                    fs.as_ref(),
                    &folder,
                    checkout,
                    &worktree_directory,
                    git_binary.as_deref(),
                )
                .await?;
                let directory = checkout.directory.clone();
                let terminal = this
                    .update(cx, |this, cx| {
                        this.project.update(cx, |project, cx| {
                            project.create_terminal_shell(Some(directory.clone()), cx)
                        })
                    })?
                    .await;
                let terminal = match terminal {
                    Ok(terminal) => terminal,
                    Err(error) => {
                        if let Some((repository, path)) = checkout.created_worktree {
                            repository.remove_worktree(path, true).await.log_err();
                        }
                        return Err(error);
                    }
                };
                let branch = checkout.branch;
                let is_linked_worktree = checkout.is_linked_worktree;
                let command = format!(
                    "{}\r",
                    harness.shell_command(model.as_deref(), prompt.as_deref(), shell_kind)
                );
                // The shell's startup files may still be running, and may read
                // from the terminal, so the command waits until the shell is at
                // its first prompt.
                let startup = terminal.update(cx, |terminal, _| {
                    terminal.start_init_command_startup_handshake()
                });
                cx.spawn({
                    let terminal = terminal.downgrade();
                    async move |cx| {
                        smol::future::or(startup, executor.timer(SHELL_STARTUP_TIMEOUT)).await;
                        terminal
                            .update(cx, |terminal, cx| {
                                terminal.write_init_command_after_startup(command.into_bytes(), cx);
                            })
                            .ok();
                    }
                })
                .detach();
                this.update_in(cx, |this, window, cx| {
                    this.add_session(
                        NewAgentSession {
                            harness,
                            model,
                            title: harness::session_title(harness, prompt.as_deref()),
                            directory: directory.clone(),
                            branch,
                            is_linked_worktree,
                            terminal,
                        },
                        window,
                        cx,
                    );
                    this.prompt_editor
                        .update(cx, |editor, cx| editor.set_text("", window, cx));
                    if open_in_flint {
                        this.open_in_workspace(directory, cx);
                    }
                })?;
                anyhow::Ok(())
            }
            .await;
            this.update(cx, |this, cx| {
                this.starting = false;
                if let Err(error) = result {
                    this.error = Some(format!("{error:#}").into());
                }
                if let Some(folder) = this.selected_folder.clone() {
                    this.select_folder(folder, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn add_session(
        &mut self,
        new_session: NewAgentSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.next_session_id;
        self.next_session_id += 1;
        let project = self.project.downgrade();
        let terminal = new_session.terminal;
        let terminal_view = cx.new(|cx| {
            TerminalView::new(
                terminal.clone(),
                WeakEntity::new_invalid(),
                None,
                project,
                window,
                cx,
            )
        });
        let subscription = cx.subscribe(&terminal, move |this, _, event, cx| match event {
            terminal::Event::Wakeup => {
                if let Some(session) = this.session_mut(id) {
                    session.last_output = Instant::now();
                    if session.activity != SessionActivity::Exited {
                        session.activity = SessionActivity::Working;
                    }
                }
            }
            terminal::Event::CloseTerminal => {
                // Kept so the user can read why the shell ended.
                let exited_harness = this.session_mut(id).and_then(|session| {
                    let was_running = session.activity != SessionActivity::Exited;
                    session.activity = SessionActivity::Exited;
                    was_running.then_some(session.harness)
                });
                if let Some(harness) = exited_harness {
                    this.usage.update(cx, |usage, cx| usage.retry(harness, cx));
                }
                cx.notify();
            }
            _ => {}
        });
        let now = Instant::now();
        self.sessions.insert(
            0,
            AgentSession {
                id,
                harness: new_session.harness,
                model: new_session.model,
                title: new_session.title,
                directory: new_session.directory,
                branch: new_session.branch,
                is_linked_worktree: new_session.is_linked_worktree,
                terminal,
                terminal_view,
                activity: SessionActivity::Starting,
                last_output: now,
                started_at: now,
                saw_harness: false,
                elapsed_label: format_elapsed(Duration::ZERO),
                _subscription: subscription,
            },
        );
        self.activate_session(Some(id), window, cx);
    }

    fn session_mut(&mut self, id: SessionId) -> Option<&mut AgentSession> {
        self.sessions.iter_mut().find(|session| session.id == id)
    }

    fn update_activity(&mut self, now: Instant, cx: &mut Context<Self>) {
        let mut changed = false;
        let mut finished = Vec::new();
        for session in &mut self.sessions {
            let elapsed = format_elapsed(now.saturating_duration_since(session.started_at));
            if elapsed != session.elapsed_label {
                session.elapsed_label = elapsed;
                changed = true;
            }
            let harness_running = session
                .terminal
                .read(cx)
                .ai_harness()
                .is_some_and(|running| session.harness.runs_as(running.command));
            session.saw_harness |= harness_running;
            let activity = next_activity(
                session.activity,
                ActivitySignals {
                    since_output: now.saturating_duration_since(session.last_output),
                    since_start: now.saturating_duration_since(session.started_at),
                    harness_running,
                    saw_harness: session.saw_harness,
                },
            );
            if activity != session.activity {
                if activity == SessionActivity::Exited {
                    finished.push(session.harness);
                }
                session.activity = activity;
                changed = true;
            }
        }
        for harness in finished {
            self.usage.update(cx, |usage, cx| usage.retry(harness, cx));
        }
        if changed {
            cx.notify();
        }
    }

    fn render_titlebar_drag_area(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("agents-window-drag")
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(TITLEBAR_HEIGHT))
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, _| {
                    this.should_move_window = !window.default_prevented();
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, _| this.should_move_window = false),
            )
            .on_mouse_move(cx.listener(|this, _, window, _| {
                if this.should_move_window {
                    this.should_move_window = false;
                    window.start_window_move();
                }
            }))
            .on_click(|event, window, _| {
                if event.click_count() == 2 {
                    window.titlebar_double_click();
                }
            })
    }

    fn render_sidebar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let active = self.active_session;
        let sessions = self.sessions.iter().map(|session| {
            let id = session.id;
            let item = ThreadItem::new(("agent-session", id), session.title.clone())
                .icon(session.harness.icon())
                .status(session.activity.thread_status())
                .timestamp(session.elapsed_label.clone())
                .selected(active == Some(id))
                .rounded(true)
                .project_name(folder_name(&session.directory))
                .worktrees(
                    session
                        .branch
                        .clone()
                        .map(|branch| ThreadItemWorktreeInfo {
                            worktree_name: None,
                            branch_name: Some(branch),
                            full_path: session.directory.to_string_lossy().to_string().into(),
                            highlight_positions: Vec::new(),
                            kind: if session.is_linked_worktree {
                                WorktreeKind::Linked
                            } else {
                                WorktreeKind::Main
                            },
                        })
                        .into_iter()
                        .collect(),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.activate_session(Some(id), window, cx)
                }));
            div()
                .child(item)
                .with_animation(
                    ("agent-session-appear", id),
                    Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
                    |element, delta| element.opacity(delta).ml(px(12. * (1. - delta))),
                )
                .into_any_element()
        });

        v_flex()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .flex_none()
            .bg(colors.panel_background.opacity(SIDEBAR_OPACITY))
            .border_r_1()
            .border_color(colors.border_variant.opacity(0.6))
            .child(div().h(px(TITLEBAR_HEIGHT)).flex_none())
            .child(
                h_flex()
                    .px_3()
                    .pb_2()
                    .justify_between()
                    .child(Label::new("Agents").size(LabelSize::Large))
                    .child(
                        IconButton::new("new-agent-session", IconName::Plus)
                            .icon_size(IconSize::Small)
                            .tooltip(Tooltip::for_action_title("New Agent", &NewSession))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.new_session(&NewSession, window, cx)
                            })),
                    ),
            )
            .child(
                v_flex()
                    .id("agent-sessions")
                    .flex_1()
                    .overflow_y_scroll()
                    .px_1p5()
                    .gap_0p5()
                    .when(self.sessions.is_empty(), |this| {
                        this.child(
                            div().px_2().py_4().child(
                                Label::new("Sessions you start appear here.")
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                        )
                    })
                    .children(sessions),
            )
            .child(self.render_usage_panel(window, cx))
    }

    fn render_usage_panel(&self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let usage = self.usage.read(cx);
        let rows = Harness::ALL
            .iter()
            .filter(|harness| self.is_installed(**harness))
            .map(|harness| render_usage_row(*harness, usage.state(*harness), cx))
            .collect::<Vec<_>>();
        v_flex()
            .p_3()
            .gap_2()
            .border_t_1()
            .border_color(colors.border_variant.opacity(0.6))
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        Label::new("Subscription usage")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .child(
                        IconButton::new("refresh-usage", IconName::RotateCw)
                            .icon_size(IconSize::XSmall)
                            .tooltip(Tooltip::text("Refresh usage"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.usage.update(cx, |usage, cx| usage.refresh(cx))
                            })),
                    ),
            )
            .children(rows)
    }

    fn render_composer(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model_menu = {
            let harness = self.selected_harness;
            let selected_model = self.selected_model.clone();
            let models = self
                .models
                .get(&harness)
                .cloned()
                .unwrap_or_else(|| harness.known_models());
            let this = cx.entity().downgrade();
            ContextMenu::build(window, cx, move |mut menu, _, _| {
                for model in models {
                    let this = this.clone();
                    menu = menu.toggleable_entry(
                        model.label.clone(),
                        model == selected_model,
                        ui::IconPosition::Start,
                        None,
                        move |_, cx| {
                            this.update(cx, |this, cx| {
                                this.selected_model = model.clone();
                                cx.notify();
                            })
                            .ok();
                        },
                    );
                }
                menu
            })
        };

        let folder_menu = {
            let folders = self.folders.clone();
            let this = cx.entity().downgrade();
            ContextMenu::build(window, cx, move |mut menu, _, _| {
                for folder in folders {
                    let this = this.clone();
                    menu = menu.entry(folder.to_string_lossy().to_string(), None, move |_, cx| {
                        let folder = folder.clone();
                        this.update(cx, |this, cx| this.select_folder(folder, cx))
                            .ok();
                    });
                }
                menu.separator()
                    .entry("Choose Folder…", None, move |_, cx| {
                        this.update(cx, |this, cx| this.pick_folder(cx)).ok();
                    })
            })
        };

        let worktree_menu = {
            let worktrees = self.checkouts.worktrees.clone();
            let this = cx.entity().downgrade();
            ContextMenu::build(window, cx, move |mut menu, _, _| {
                for worktree in worktrees {
                    let this = this.clone();
                    let label = worktree_label(&worktree);
                    menu = menu.entry(label, None, move |_, cx| {
                        let path = worktree.path.clone();
                        this.update(cx, |this, cx| {
                            this.selected_worktree = Some(path);
                            cx.notify();
                        })
                        .ok();
                    });
                }
                menu
            })
        };

        let colors = cx.theme().colors();
        let harness_cards = Harness::ALL
            .iter()
            .map(|harness| {
                let harness = *harness;
                let selected = harness == self.selected_harness;
                let installed = self.is_installed(harness);
                let usage = self.usage.read(cx).state(harness).clone();
                let usage_label: SharedString = match &usage {
                    UsageState::Ready(report) => match report.most_used() {
                        Some(window) => {
                            format!("{:.0}% of {} used", window.used_percent, window.label).into()
                        }
                        None => report
                            .credits
                            .clone()
                            .unwrap_or_else(|| "Usage unknown".into()),
                    },
                    UsageState::Loading => "Checking usage…".into(),
                    UsageState::Unavailable(_) => "Usage unavailable".into(),
                };
                v_flex()
                    .id(("harness-card", harness as usize))
                    .flex_1()
                    .min_w_0()
                    .p_3()
                    .gap_1()
                    .rounded_lg()
                    .border_1()
                    .cursor_pointer()
                    .bg(if selected {
                        colors.element_selected.opacity(0.7)
                    } else {
                        colors.element_background.opacity(0.45)
                    })
                    .border_color(if selected {
                        colors.border_focused
                    } else {
                        colors.border_variant.opacity(0.6)
                    })
                    .hover(|style| style.bg(colors.element_hover.opacity(0.7)))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Icon::new(harness.icon()).size(IconSize::Small))
                            .child(Label::new(harness.name()).truncate()),
                    )
                    .child(
                        Label::new(if installed {
                            usage_label
                        } else {
                            "Not found".into()
                        })
                        .size(LabelSize::XSmall)
                        .color(if installed {
                            Color::Muted
                        } else {
                            Color::Warning
                        })
                        .truncate(),
                    )
                    .when(!installed, |this| {
                        this.tooltip(Tooltip::text(format!(
                            "Install: {}",
                            harness.install_hint()
                        )))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.select_harness(harness, cx)))
                    .into_any_element()
            })
            .collect::<Vec<_>>();

        let folder_label: SharedString = self
            .selected_folder
            .as_ref()
            .map(|folder| folder.to_string_lossy().to_string().into())
            .unwrap_or_else(|| "Choose a folder…".into());
        let selected_worktree_label: SharedString = self
            .selected_worktree
            .as_ref()
            .and_then(|path| {
                self.checkouts
                    .worktrees
                    .iter()
                    .find(|worktree| &worktree.path == path)
            })
            .map(worktree_label)
            .unwrap_or_else(|| "Choose a worktree…".into());
        let usage_warning = match self.usage.read(cx).state(self.selected_harness) {
            UsageState::Ready(report) => report
                .most_used()
                .filter(|window| window.used_percent >= NEAR_LIMIT_PERCENT)
                .map(|window| {
                    let resets = window
                        .resets_at
                        .map(|resets_at| format!(", resets {}", format_reset(resets_at)))
                        .unwrap_or_default();
                    SharedString::from(format!(
                        "{} has used {:.0}% of its {} limit{resets}.",
                        self.selected_harness.name(),
                        window.used_percent,
                        window.label
                    ))
                }),
            _ => None,
        };
        let missing_harness = (!self.is_installed(self.selected_harness)).then(|| {
            SharedString::from(format!(
                "{} was not found on PATH. Install it with: {}",
                self.selected_harness.name(),
                self.selected_harness.install_hint()
            ))
        });
        let is_repository = self.checkouts.is_repository;
        let checkout_mode = self.checkout_mode;

        v_flex()
            .id("agent-composer")
            .size_full()
            .overflow_y_scroll()
            .items_center()
            .child(div().h(px(TITLEBAR_HEIGHT + 32.)).flex_none())
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(720.))
                    .px_6()
                    .gap_5()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(Headline::new("New agent session").size(HeadlineSize::Large))
                            .child(
                                Label::new(
                                    "Runs a coding agent in its own terminal, in a folder or a fresh worktree.",
                                )
                                .color(Color::Muted),
                            ),
                    )
                    .child(section("Agent", h_flex().gap_2().children(harness_cards)))
                    .child(section(
                        "Model",
                        h_flex().child(
                            DropdownMenu::new("agent-model", self.selected_model.label.clone(), model_menu)
                                .full_width(true),
                        ),
                    ))
                    .child(section(
                        "Folder",
                        h_flex().child(
                            DropdownMenu::new("agent-folder", folder_label, folder_menu)
                                .full_width(true),
                        ),
                    ))
                    .when(is_repository, |this| {
                        this.child(section(
                            "Checkout",
                            v_flex()
                                .gap_1()
                                .child(
                                    ChoiceCard::radio(
                                        "checkout-local",
                                        "Work in the folder",
                                        checkout_mode == CheckoutMode::Local,
                                    )
                                    .description("The agent edits the checkout you already have.")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.checkout_mode = CheckoutMode::Local;
                                        cx.notify();
                                    })),
                                )
                                .child(
                                    ChoiceCard::radio(
                                        "checkout-new-worktree",
                                        "Create a worktree",
                                        checkout_mode == CheckoutMode::NewWorktree,
                                    )
                                    .description("A new branch in its own folder, so agents never collide.")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.checkout_mode = CheckoutMode::NewWorktree;
                                        window.focus(&this.branch_editor.focus_handle(cx), cx);
                                        cx.notify();
                                    })),
                                )
                                .when(checkout_mode == CheckoutMode::NewWorktree, |this| {
                                    this.child(text_field(&self.branch_editor, cx))
                                })
                                .when(!self.checkouts.worktrees.is_empty(), |this| {
                                    this.child(
                                        ChoiceCard::radio(
                                            "checkout-existing-worktree",
                                            "Use an existing worktree",
                                            checkout_mode == CheckoutMode::ExistingWorktree,
                                        )
                                        .description("Continue on a branch another worktree has checked out.")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.checkout_mode = CheckoutMode::ExistingWorktree;
                                            cx.notify();
                                        })),
                                    )
                                })
                                .when(checkout_mode == CheckoutMode::ExistingWorktree, |this| {
                                    this.child(
                                        DropdownMenu::new(
                                            "agent-worktree",
                                            selected_worktree_label,
                                            worktree_menu,
                                        )
                                        .full_width(true),
                                    )
                                }),
                        ))
                    })
                    .child(section("Task", text_field(&self.prompt_editor, cx)))
                    .when_some(missing_harness.or(usage_warning), |this, warning| {
                        this.child(
                            h_flex()
                                .gap_2()
                                .child(Icon::new(IconName::Warning).color(Color::Warning))
                                .child(Label::new(warning).color(Color::Warning)),
                        )
                    })
                    .when_some(self.error.clone(), |this, error| {
                        this.child(
                            h_flex()
                                .gap_2()
                                .child(Icon::new(IconName::XCircle).color(Color::Error))
                                .child(Label::new(error).color(Color::Error)),
                        )
                    })
                    .child(
                        h_flex()
                            .pb_8()
                            .justify_between()
                            .child(
                                ui::Checkbox::new(
                                    "open-in-flint",
                                    self.open_in_flint.into(),
                                )
                                .label("Also open the folder in Flint")
                                .on_click(cx.listener(|this, state: &ToggleState, _, cx| {
                                    this.open_in_flint = state.selected();
                                    cx.notify();
                                })),
                            )
                            .child(
                                Button::new(
                                    "start-agent-session",
                                    if self.starting { "Starting…" } else { "Start" },
                                )
                                .style(ButtonStyle::Filled)
                                .disabled(self.starting)
                                .key_binding(KeyBinding::for_action_in(
                                    &StartSession,
                                    &self.focus_handle,
                                    cx,
                                ))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.start_session(&StartSession, window, cx)
                                })),
                            ),
                    ),
            )
    }

    fn render_session(&self, session: &AgentSession, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let subtitle = [
            Some(session.harness.name().to_string()),
            session.model.as_ref().map(|model| model.to_string()),
            session.branch.as_ref().map(|branch| branch.to_string()),
            Some(session.directory.to_string_lossy().to_string()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        let working = session.activity == SessionActivity::Working;

        v_flex()
            .size_full()
            .child(
                h_flex()
                    .h(px(TITLEBAR_HEIGHT + 8.))
                    .flex_none()
                    .pl_4()
                    .pr_2()
                    .pt_1()
                    .gap_3()
                    .justify_between()
                    .border_b_1()
                    .border_color(colors.border_variant.opacity(0.6))
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_2()
                            .child({
                                let icon = Icon::new(session.harness.icon())
                                    .size(IconSize::Small)
                                    .color(if working { Color::Accent } else { Color::Muted });
                                // A repeating animation redraws the window every
                                // frame, so it only runs while the agent works.
                                if working {
                                    div()
                                        .child(icon)
                                        .with_animation(
                                            ("session-pulse", session.id),
                                            Animation::new(Duration::from_millis(1200))
                                                .repeat()
                                                .with_max_fps(30.)
                                                .with_easing(pulsating_between(0.45, 1.)),
                                            |icon, delta| icon.opacity(delta),
                                        )
                                        .into_any_element()
                                } else {
                                    div().child(icon).into_any_element()
                                }
                            })
                            .child(Label::new(session.title.clone()).truncate())
                            .child(
                                Label::new(session.activity.label())
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            )
                            .child(
                                Label::new(subtitle)
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder)
                                    .truncate(),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                IconButton::new("open-session-folder", IconName::FolderOpen)
                                    .icon_size(IconSize::Small)
                                    .tooltip(Tooltip::for_action_title(
                                        "Open Folder in Flint",
                                        &OpenSessionFolder,
                                    ))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_session_folder(&OpenSessionFolder, window, cx)
                                    })),
                            )
                            .child(
                                CloseButton::new("close-session", CloseButtonSize::Header)
                                    .aria_label("Stop and close session")
                                    .tooltip(Tooltip::for_action_title(
                                        "Stop and Close Session",
                                        &CloseSession,
                                    ))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_session(&CloseSession, window, cx)
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p_2()
                    .child(session.terminal_view.clone()),
            )
    }
}

struct NewAgentSession {
    harness: Harness,
    model: Option<SharedString>,
    title: SharedString,
    directory: PathBuf,
    branch: Option<SharedString>,
    is_linked_worktree: bool,
    terminal: Entity<Terminal>,
}

struct ResolvedCheckout {
    directory: PathBuf,
    branch: Option<SharedString>,
    is_linked_worktree: bool,
    /// A worktree this start created, removed again if the session fails.
    created_worktree: Option<(Arc<dyn git::repository::GitRepository>, PathBuf)>,
}

async fn resolve_checkout(
    fs: &dyn Fs,
    folder: &Path,
    checkout: CheckoutChoice,
    worktree_directory: &str,
    git_binary: Option<&Path>,
) -> anyhow::Result<ResolvedCheckout> {
    let repository = async || {
        worktree::repository_for_folder(fs, folder, git_binary)
            .await?
            .ok_or_else(|| anyhow::anyhow!("{} is not in a git repository", folder.display()))
    };
    match checkout {
        CheckoutChoice::Local => Ok(ResolvedCheckout {
            directory: folder.to_path_buf(),
            branch: None,
            is_linked_worktree: false,
            created_worktree: None,
        }),
        CheckoutChoice::NewWorktree { branch } => {
            let repository = repository().await?;
            let worktree =
                worktree::create_worktree(&repository, &branch, worktree_directory).await?;
            Ok(ResolvedCheckout {
                directory: worktree::session_directory(&repository, &worktree),
                branch: Some(branch.into()),
                is_linked_worktree: true,
                created_worktree: Some((repository.repository.clone(), worktree)),
            })
        }
        CheckoutChoice::ExistingWorktree { path } => {
            let repository = repository().await?;
            let worktrees = worktree::list_worktrees(repository.repository.as_ref()).await?;
            let entry = worktrees
                .into_iter()
                .find(|worktree| worktree.path == path)
                .ok_or_else(|| anyhow::anyhow!("{} is no longer a worktree", path.display()))?;
            Ok(ResolvedCheckout {
                directory: worktree::session_directory(&repository, &entry.path),
                branch: entry.branch.map(Into::into),
                is_linked_worktree: !entry.is_main,
                created_worktree: None,
            })
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ActivitySignals {
    since_output: Duration,
    since_start: Duration,
    harness_running: bool,
    saw_harness: bool,
}

/// Grace period for the shell to start the harness before it counts as gone.
const HARNESS_START_GRACE: Duration = Duration::from_secs(15);
/// How long a new session waits for the shell's first prompt before typing
/// the harness command anyway.
const SHELL_STARTUP_TIMEOUT: Duration = Duration::from_secs(10);

fn next_activity(current: SessionActivity, signals: ActivitySignals) -> SessionActivity {
    let harness_gone = !signals.harness_running
        && (signals.saw_harness || signals.since_start >= HARNESS_START_GRACE);
    if harness_gone {
        return SessionActivity::Exited;
    }
    if !signals.harness_running {
        return current;
    }
    if signals.since_output < IDLE_AFTER {
        SessionActivity::Working
    } else {
        SessionActivity::Waiting
    }
}

impl Render for AgentsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content: AnyElement = match self.active_session() {
            Some(session) => self.render_session(session, cx).into_any_element(),
            None => self.render_composer(window, cx).into_any_element(),
        };
        let sidebar = self.render_sidebar(window, cx).into_any_element();
        let drag_area = self.render_titlebar_drag_area(cx).into_any_element();
        let colors = cx.theme().colors();
        let mut key_context = KeyContext::new_with_defaults();
        key_context.add("AgentsWindow");
        if self.active_session.is_none() {
            key_context.add("composer");
        }

        h_flex()
            .key_context(key_context)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::start_session))
            .on_action(cx.listener(Self::new_session))
            .on_action(cx.listener(Self::close_session))
            .on_action(cx.listener(Self::open_session_folder))
            .on_action(
                cx.listener(|this, _: &NextSession, window, cx| this.step_session(1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &PreviousSession, window, cx| {
                this.step_session(-1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &RefreshUsage, _, cx| {
                this.usage.update(cx, |usage, cx| usage.refresh(cx))
            }))
            .relative()
            .size_full()
            .text_color(colors.text)
            .font(
                theme_settings::ThemeSettings::get_global(cx)
                    .ui_font
                    .clone(),
            )
            // Painted first so the header's buttons sit above it and get the
            // clicks.
            .child(drag_area)
            .child(sidebar)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(colors.editor_background.opacity(CONTENT_OPACITY))
                    .child(content),
            )
    }
}

fn section(title: &'static str, body: impl IntoElement) -> impl IntoElement {
    v_flex()
        .gap_1p5()
        .child(Label::new(title).size(LabelSize::Small).color(Color::Muted))
        .child(body)
}

fn text_field(editor: &Entity<Editor>, cx: &App) -> impl IntoElement {
    let colors = cx.theme().colors();
    let settings = theme_settings::ThemeSettings::get_global(cx);
    let text_style = TextStyle {
        color: colors.text,
        font_family: settings.ui_font.family.clone(),
        font_features: settings.ui_font.features.clone(),
        font_fallbacks: settings.ui_font.fallbacks.clone(),
        font_size: rems(0.875).into(),
        font_weight: settings.ui_font.weight,
        line_height: relative(1.4),
        ..Default::default()
    };
    div()
        .w_full()
        .px_2()
        .py_1p5()
        .rounded_md()
        .border_1()
        .border_color(colors.border_variant.opacity(0.8))
        .bg(colors.editor_background.opacity(0.6))
        .child(EditorElement::new(
            editor,
            EditorStyle {
                background: gpui::transparent_black(),
                local_player: cx.theme().players().local(),
                text: text_style,
                ..Default::default()
            },
        ))
}

fn render_usage_row(harness: Harness, state: &UsageState, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let header = h_flex()
        .gap_1p5()
        .child(
            Icon::new(harness.icon())
                .size(IconSize::XSmall)
                .color(Color::Muted),
        )
        .child(Label::new(harness.name()).size(LabelSize::Small));
    match state {
        UsageState::Loading => v_flex()
            .child(header)
            .child(
                Label::new("Checking…")
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
            )
            .into_any_element(),
        UsageState::Unavailable(reason) => v_flex()
            .child(header)
            .child(
                Label::new("Unavailable")
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
            )
            .id(SharedString::from(format!("usage-{}", harness.program())))
            .tooltip(Tooltip::text(reason.clone()))
            .into_any_element(),
        UsageState::Ready(report) => {
            let header = header.when_some(report.plan.clone(), |this, plan| {
                this.child(Label::new(plan).size(LabelSize::XSmall).color(Color::Muted))
            });
            v_flex()
                .gap_1()
                .child(header)
                .children(report.windows.iter().enumerate().map(|(index, window)| {
                    let near_limit = window.used_percent >= NEAR_LIMIT_PERCENT;
                    let resets = window
                        .resets_at
                        .map(|resets_at| format!(" · resets {}", format_reset(resets_at)))
                        .unwrap_or_default();
                    v_flex()
                        .gap_0p5()
                        .child(
                            Label::new(format!(
                                "{} {:.0}%{resets}",
                                window.label, window.used_percent
                            ))
                            .size(LabelSize::XSmall)
                            .color(if near_limit {
                                Color::Warning
                            } else {
                                Color::Muted
                            }),
                        )
                        .child(
                            ProgressBar::new(
                                SharedString::from(format!("usage-{}-{index}", harness.program())),
                                window.used_percent.min(100.),
                                100.,
                                cx,
                            )
                            .bg_color(colors.element_background.opacity(0.6))
                            .fg_color(if near_limit {
                                cx.theme().status().warning
                            } else {
                                cx.theme().status().info
                            }),
                        )
                }))
                .when_some(report.credits.clone(), |this, credits| {
                    this.child(
                        Label::new(credits)
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                })
                .into_any_element()
        }
    }
}

fn worktree_label(worktree: &WorktreeEntry) -> SharedString {
    let branch = worktree.branch.as_deref().unwrap_or("detached");
    format!("{branch} — {}", worktree.path.display()).into()
}

fn folder_name(path: &Path) -> SharedString {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
        .into()
}

fn format_elapsed(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    match seconds {
        0..60 => "now".to_string(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}

fn format_reset(resets_at: chrono::DateTime<chrono::Utc>) -> String {
    format_reset_from(resets_at, chrono::Utc::now())
}

fn format_reset_from(
    resets_at: chrono::DateTime<chrono::Utc>,
    now: chrono::DateTime<chrono::Utc>,
) -> String {
    let remaining = resets_at.signed_duration_since(now);
    let minutes = remaining.num_minutes();
    if minutes <= 0 {
        "now".to_string()
    } else if minutes < 60 {
        format!("in {minutes}m")
    } else if minutes < 24 * 60 {
        format!("in {}h {}m", minutes / 60, minutes % 60)
    } else {
        format!("in {}d {}h", minutes / (24 * 60), (minutes / 60) % 24)
    }
}

#[cfg(test)]
mod tests;
