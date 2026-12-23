mod acp;
mod harness;
mod inspector;
mod open_in_editor;
mod session_switcher;
mod sidebar;
mod text_style;
mod thread;
mod thread_view;
mod usage;
mod worktree;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use anyhow::Context as _;
use chrono::{DateTime, Utc};
use db::kvp::KeyValueStore;
use editor::{Editor, EditorEvent};
use fs::Fs;
use git_ui_core::worktree_dialog::{
    NewWorktreeForm, NewWorktreeFormEvent, NewWorktreePrefill, NewWorktreeRequest,
    WorktreeFormRepository, recent_repositories,
};
use gpui::{
    Anchor, AnyElement, AnyView, AnyWindowHandle, App, AppContext as _, AsyncApp,
    BorrowAppContext as _, Context, Corners, DragMoveEvent, Empty, Entity, EventEmitter,
    FocusHandle, Focusable, Global, KeyContext, MouseButton, MouseUpEvent, PathPromptOptions,
    Pixels, PromptLevel, Render, SharedString, StyleRefinement, Subscription, Task,
    TitlebarOptions, WeakEntity, Window, WindowBounds, WindowControlArea, WindowHandle, WindowId,
    WindowOptions, actions, deferred, point, px, size,
};
use picker::Picker;
use theme::ActiveTheme as _;
use ui::{
    ActivityIndicatorKind, AgentThreadStatus, CloseButton, CloseButtonSize, ContextMenu, Indicator,
    IslandMetrics, KeyBinding, PanelEdge, PopoverMenu, PopoverMenuHandle, SurfaceMotion,
    SurfacePresence, ToolbarWidgetColors, Tooltip, prelude::*, utils::TRAFFIC_LIGHT_PADDING,
};
use util::ResultExt as _;
use workspace::{
    AgentActivity, AgentActivityId, AppState, MultiWorkspace, OpenOptions, Workspace,
    notifications::DetachAndPromptErr as _,
};

pub use zed_actions::agents_window::{OpenAgentsWindow, ToggleAgentsWindow, ToggleSessionSwitcher};

use acp::{AgentCommand, AgentLauncher, AgentProcesses, ProcessLauncher};
use harness::Harness;
use session_switcher::{SessionSwitcher, SessionSwitcherEvent, SwitcherEntry};
use sidebar::{
    AgentsSidebar, AgentsSidebarEvent, DraggedAgentsSidebar, SessionSummary, SessionWorktree,
    SidebarSnapshot,
};
use text_style::{AgentText, text_field};
use thread::{
    AgentThread, OptionCategory, OptionChoice, StartOptions, ThreadEvent, ThreadOption,
    ThreadStatus,
};
use thread_view::ThreadView;
use thread_view::model_picker::{ModelPickerDelegate, OnPick};
use usage::{CommandRunner, SystemCommandRunner, UsageEnvironment, UsageMonitor, UsageSources};
use worktree::{CheckoutChoice, FolderWorktreeFormBackend, WorktreeEntry};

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
        /// Stops the active session's agent and closes its chat.
        CloseSession,
        /// Opens the active session's folder in a Flint window.
        OpenSessionFolder,
        /// Sends the composer's message to the agent.
        SendMessage,
        /// Stops what the agent is doing.
        StopTurn,
        /// Shows or hides the files the agent changed.
        ToggleReview,
        /// Starts the failed session's agent again, with its first message if it never answered.
        RetrySession,
        /// Shows or hides the list of sessions.
        ToggleSidebar,
        /// Moves to the search field above the list of sessions.
        FocusSessionFilter,
        /// Stops the agent of the session selected in the list and closes its chat.
        ArchiveSelectedSession,
    ]
);

const DEFAULT_SIDEBAR_WIDTH: Pixels = px(260.);
const MIN_SIDEBAR_WIDTH: Pixels = px(200.);
const MAX_SIDEBAR_WIDTH: Pixels = px(480.);
/// What the sidebar leaves for the session beside it.
const MIN_CONTENT_WIDTH: Pixels = px(360.);
const SIDEBAR_RESIZE_HANDLE_WIDTH: Pixels = px(6.);
const SIDEBAR_DIVIDER_WIDTH: Pixels = px(2.);
const SIDEBAR_DIVIDER_END_INSET: Pixels = px(12.);
/// How long the sidebar's width rests before it is saved.
const SIDEBAR_WIDTH_SAVE_DELAY: Duration = Duration::from_millis(300);
/// The session's title bar, which floats over the top of its timeline and ends where the
/// editor's title bar does.
const SESSION_HEADER_HEIGHT: f32 = 37.;
const ISLAND_EDGE_WIDTH: Pixels = px(1.);
/// How often timers of working agents update.
const CLOCK_TICK: Duration = Duration::from_secs(1);
const DEFAULT_MODEL_LABEL: &str = "Default";
const DEFAULT_MODEL_VALUE: &str = "";
const LAST_HARNESS_KEY: &str = "agents_window_last_harness";
const LAST_MODEL_KEY_PREFIX: &str = "agents_window_last_model_";
const SIDEBAR_WIDTH_KEY: &str = "agents_window_sidebar_width";
const SIDEBAR_HIDDEN_KEY: &str = "agents_window_sidebar_hidden";

pub fn init(cx: &mut App) {
    let agent_processes = AgentProcesses::default();
    agent_processes.kill_on_quit(cx);
    cx.set_global(agent_processes);
    // Deferred because an action dispatched in the agents window runs while
    // that window is taken out for the update, so it could not be reused.
    cx.on_action(|_: &OpenAgentsWindow, cx| {
        let code_window = active_code_window(cx);
        cx.defer(move |cx| open_agents_window(Vec::new(), code_window, cx))
    });
    // Reached when no view on the focus path handles the toggle, as when
    // nothing in the agents window has focus. Re-opening the agents window
    // from there would leave the user stuck in it.
    cx.on_action(|_: &ToggleAgentsWindow, cx| {
        let active_window = cx.active_window();
        cx.defer(move |cx| toggle_agents_window(active_window, cx))
    });
    cx.observe_new(|workspace: &mut Workspace, _, _| {
        workspace.register_action(|workspace, _: &OpenAgentsWindow, window, cx| {
            open_agents_window_for(workspace, window, cx)
        });
        workspace.register_action(|workspace, _: &ToggleAgentsWindow, window, cx| {
            open_agents_window_for(workspace, window, cx)
        });
    })
    .detach();
    // Deferred so that closing the agents window along with the editor is seen by whoever quits
    // the app after its last window.
    cx.on_window_closed(|cx, closed_window| {
        cx.defer(move |cx| close_unless_busy(closed_window, cx))
    })
    .detach();
}

/// Closes the agents window if it was hidden in the place of `closed_window`. It is shown there
/// instead while an agent works or waits for an answer.
fn close_unless_busy(closed_window: WindowId, cx: &mut App) {
    let Some(agents_window) = agents_window_handle(cx) else {
        return;
    };
    agents_window
        .update(cx, |this, window, cx| {
            let was_replaced = window
                .displaced_by()
                .is_some_and(|replacer| replacer.window_id() == closed_window);
            let is_busy = this
                .sessions
                .iter()
                .any(|session| session.thread.read(cx).status.is_running());
            if was_replaced && !is_busy {
                this.clear_session_activity(cx);
                window.remove_window();
            }
        })
        .ok();
}

fn open_agents_window_for(workspace: &Workspace, window: &Window, cx: &mut Context<Workspace>) {
    let folders = workspace
        .visible_worktrees(cx)
        .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
        .collect();
    let code_window = window.window_handle();
    cx.defer(move |cx| open_agents_window(folders, Some(code_window), cx));
}

fn active_code_window(cx: &App) -> Option<AnyWindowHandle> {
    cx.active_window()
        .filter(|handle| handle.downcast::<MultiWorkspace>().is_some())
}

fn toggle_agents_window(active_window: Option<AnyWindowHandle>, cx: &mut App) {
    if let Some(agents_window) = agents_window_handle(cx)
        && active_window == Some(agents_window.into())
        && agents_window
            .update(cx, |this, window, cx| this.show_code_window(window, cx))
            .is_ok()
    {
        return;
    }
    let code_window = active_window.filter(|handle| handle.downcast::<MultiWorkspace>().is_some());
    open_agents_window(Vec::new(), code_window, cx);
}

struct GlobalAgentsWindow(WindowHandle<AgentsWindow>);

impl Global for GlobalAgentsWindow {}

fn agents_window_handle(cx: &App) -> Option<WindowHandle<AgentsWindow>> {
    cx.try_global::<GlobalAgentsWindow>()
        .map(|GlobalAgentsWindow(handle)| *handle)
}

/// Shows the agents window in the place of `code_window`, opening it if needed. `code_window` is
/// the window the user came from, so the same shortcut can take them back to it.
pub fn open_agents_window(
    folders: Vec<PathBuf>,
    code_window: Option<AnyWindowHandle>,
    cx: &mut App,
) {
    if let Some(handle) = agents_window_handle(cx)
        && handle
            .update(cx, |agents_window, window, cx| {
                agents_window.add_folders(folders.clone(), cx);
                if code_window.is_some() {
                    agents_window.code_window = code_window;
                }
                match code_window {
                    Some(code_window) => window.take_place_of(code_window),
                    None => window.activate_window(),
                }
                cx.activate(true);
            })
            .is_ok()
    {
        return;
    }
    let Some(app_state) = AppState::try_global(cx) else {
        log::error!("cannot open the agents window before the app state exists");
        return;
    };

    let code_window =
        code_window.or_else(|| workspace::last_used_workspace_window(cx).map(Into::into));
    let place = code_window.and_then(|code_window| {
        code_window
            .update(cx, |_, window, cx| {
                let display_id = window.display(cx).map(|display| display.id());
                (window.window_bounds().get_bounds(), display_id)
            })
            .log_err()
    });
    let (bounds, display_id) = match place {
        Some((bounds, display_id)) => (WindowBounds::Windowed(bounds), display_id),
        None => (WindowBounds::centered(size(px(1180.), px(760.)), cx), None),
    };
    let handle = cx.open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Agents".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(9.), px(9.))),
            }),
            window_bounds: Some(bounds),
            display_id,
            // Shown below, once it has something to show.
            focus: false,
            show: false,
            is_movable: true,
            app_owns_titlebar_drag: true,
            window_min_size: Some(workspace::MIN_WINDOW_SIZE),
            app_id: Some(
                release_channel::ReleaseChannel::global(cx)
                    .app_id()
                    .to_owned(),
            ),
            ..Default::default()
        },
        |window, cx| {
            let services = services_for_new_window(cx);
            cx.new(|cx| AgentsWindow::new(app_state, services, folders, window, cx))
        },
    );
    match handle {
        Ok(handle) => {
            cx.set_global(GlobalAgentsWindow(handle));
            handle
                .update(cx, |agents_window, window, cx| {
                    agents_window.code_window = code_window;
                    match code_window {
                        Some(code_window) => window.take_place_of(code_window),
                        None => window.activate_window(),
                    }
                    cx.activate(true);
                })
                .log_err();
        }
        Err(error) => log::error!("failed to open the agents window: {error:#}"),
    }
}

/// Whether the session's agent process is still there to lose.
fn is_alive(status: &ThreadStatus) -> bool {
    !matches!(status, ThreadStatus::Failed(_) | ThreadStatus::Closed(_))
}

type SessionId = usize;

struct AgentSession {
    id: SessionId,
    activity_id: AgentActivityId,
    harness: Harness,
    /// The folder the user chose; the sidebar groups sessions by it.
    project: Arc<Path>,
    directory: PathBuf,
    branch: Option<SharedString>,
    /// The checkout the sidebar names, when it is a linked worktree.
    worktree: Option<SessionWorktree>,
    /// When the user last started or answered the agent, which orders the sidebar.
    last_interaction: DateTime<Utc>,
    thread: Entity<AgentThread>,
    view: Entity<ThreadView>,
    /// The model the session reported last, to notice when the user picks
    /// another one.
    model: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

#[derive(Default)]
struct FolderCheckouts {
    is_repository: bool,
    /// The work directory of the repository the folder is in.
    work_directory: Option<PathBuf>,
    worktrees: Vec<WorktreeEntry>,
}

/// What the window reaches outside the app: programs it runs and where the
/// harnesses keep their sign-ins. Tests swap these for fakes.
pub struct AgentsServices {
    commands: Arc<dyn CommandRunner>,
    launcher: Arc<dyn AgentLauncher>,
    usage_environment: UsageEnvironment,
    search_path: Option<std::ffi::OsString>,
    git_binary: Option<PathBuf>,
}

impl AgentsServices {
    fn system(executor: gpui::BackgroundExecutor, agent_processes: AgentProcesses) -> Self {
        Self {
            commands: Arc::new(SystemCommandRunner::new(executor)),
            launcher: Arc::new(ProcessLauncher::new(agent_processes)),
            usage_environment: UsageEnvironment::from_process(),
            git_binary: which::which("git").log_err(),
            search_path: std::env::var_os("PATH"),
        }
    }
}

fn services_for_new_window(cx: &App) -> AgentsServices {
    #[cfg(test)]
    if let Some(tests::TestServices(services)) = cx.try_global::<tests::TestServices>() {
        return services();
    }
    AgentsServices::system(
        cx.background_executor().clone(),
        cx.try_global::<AgentProcesses>()
            .cloned()
            .unwrap_or_default(),
    )
}

/// The harness and models the user picked last, kept across restarts.
struct RememberedChoices {
    harness: Option<Harness>,
    models: HashMap<Harness, SharedString>,
}

fn model_key(harness: Harness) -> String {
    format!("{LAST_MODEL_KEY_PREFIX}{}", harness.program())
}

fn load_remembered_choices(cx: &App) -> RememberedChoices {
    let store = KeyValueStore::global(cx);
    let harness = store
        .read_kvp(LAST_HARNESS_KEY)
        .log_err()
        .flatten()
        .and_then(|program| Harness::from_program(&program));
    let models = Harness::ALL
        .into_iter()
        .filter_map(|harness| {
            let model = store.read_kvp(&model_key(harness)).log_err().flatten()?;
            (!model.is_empty()).then(|| (harness, SharedString::from(model)))
        })
        .collect();
    RememberedChoices { harness, models }
}

/// How the user left the sidebar, kept across restarts.
struct RememberedSidebar {
    width: Option<Pixels>,
    hidden: bool,
}

fn load_remembered_sidebar(cx: &App) -> RememberedSidebar {
    let store = KeyValueStore::global(cx);
    let read = |key| store.read_kvp(key).log_err().flatten();
    RememberedSidebar {
        width: read(SIDEBAR_WIDTH_KEY)
            .and_then(|width| width.parse::<f32>().log_err())
            .filter(|width| width.is_finite())
            .map(px),
        hidden: read(SIDEBAR_HIDDEN_KEY).is_some(),
    }
}

fn remember(key: String, value: String, cx: &App) {
    let store = KeyValueStore::global(cx);
    db::write_and_log(cx, move || async move { store.write_kvp(key, value).await });
}

fn forget(key: String, cx: &App) {
    let store = KeyValueStore::global(cx);
    db::write_and_log(cx, move || async move { store.delete_kvp(key).await });
}

struct OpenSessionSwitcher {
    switcher: Entity<SessionSwitcher>,
    /// What the window showed before, which comes back when no session is chosen.
    previous_session: Option<SessionId>,
    previous_focus: Option<FocusHandle>,
    _subscription: Subscription,
}

pub struct AgentsWindow {
    app_state: Arc<AppState>,
    services: AgentsServices,
    usage: Entity<UsageMonitor>,
    focus_handle: FocusHandle,
    sidebar: Entity<AgentsSidebar>,
    content: Entity<AgentsContent>,
    /// The width the user dragged the sidebar to, or `None` for the default.
    sidebar_width: Option<Pixels>,
    sidebar_hidden: bool,
    sidebar_presence: SurfacePresence,
    /// Whether the hidden sidebar has a session that finished or waits for the user.
    hidden_sidebar_wants_attention: bool,
    traffic_light_y: Option<Pixels>,
    sessions: Vec<AgentSession>,
    /// The projects with sessions, in the order they got their first one.
    projects: Vec<Arc<Path>>,
    active_session: Option<SessionId>,
    /// Every session, the one the user opened last first.
    recent_sessions: Vec<SessionId>,
    session_switcher: Option<OpenSessionSwitcher>,
    next_session_id: SessionId,
    folders: Vec<PathBuf>,
    selected_folder: Option<PathBuf>,
    checkouts: FolderCheckouts,
    checkouts_folder: Option<PathBuf>,
    /// How to start each harness, or `None` when it is not installed.
    installed: Vec<(Harness, Option<AgentCommand>)>,
    /// Whether `installed` is known yet: until then no harness is reported as missing.
    harnesses_detected: bool,
    /// Start was pressed before the harnesses were known, so it runs once they are.
    start_when_detected: bool,
    selected_harness: Harness,
    /// The keyword colour layers painted in the task box for the selected harness.
    prompt_keyword_stops: Vec<usize>,
    /// The model last picked inside a session of each harness, applied when
    /// the next session of that harness starts.
    remembered_models: HashMap<Harness, SharedString>,
    model_catalogs: HashMap<Harness, ThreadOption>,
    model_menu: PopoverMenuHandle<Picker<ModelPickerDelegate>>,
    probed_model_harnesses: HashSet<Harness>,
    probing_model_harness: Option<Harness>,
    checkout_mode: CheckoutMode,
    selected_worktree: Option<PathBuf>,
    prompt_editor: Entity<Editor>,
    /// Made the first time New worktree is chosen, then kept so its fields survive
    /// switching back and forth.
    worktree_form: Option<Entity<NewWorktreeForm>>,
    window_handle: AnyWindowHandle,
    folder_menu: PopoverMenuHandle<ContextMenu>,
    checkout_menu: PopoverMenuHandle<ContextMenu>,
    /// The code window the user came from, which the toggle shortcut returns to.
    code_window: Option<AnyWindowHandle>,
    error: Option<SharedString>,
    failed_fetch: Option<NewWorktreeRequest>,
    base_fetch_failed: bool,
    starting: bool,
    should_move_window: bool,
    close_confirmed: bool,
    _refresh_checkouts: Task<()>,
    _detect_harnesses: Task<()>,
    _probe_models: Task<()>,
    _clock: Task<()>,
    _save_sidebar_width: Task<()>,
    _worktree_form_subscription: Option<Subscription>,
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
            Some(session) => session.view.focus_handle(cx),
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
                "Describe the task, or leave empty to start a chat…",
                window,
                cx,
            );
            editor
        });
        let sidebar = cx.new(|cx| AgentsSidebar::new(window, cx));
        let agents_window = cx.entity();
        let content = cx.new(|cx| AgentsContent::new(&agents_window, cx));
        // A harness installed while the window was open is picked up when the
        // user comes back to it.
        let subscriptions = vec![
            cx.subscribe(&prompt_editor, |this, _, event: &EditorEvent, cx| {
                if matches!(event, EditorEvent::BufferEdited) {
                    this.paint_prompt_keywords(cx);
                }
            }),
            cx.subscribe_in(&sidebar, window, Self::handle_sidebar_event),
            cx.observe_global::<AgentActivity>(|this, cx| this.sync_sidebar(cx)),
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
        let remembered = load_remembered_choices(cx);
        let remembered_sidebar = load_remembered_sidebar(cx);

        let mut this = Self {
            app_state,
            services,
            usage,
            focus_handle: cx.focus_handle(),
            sidebar,
            content,
            sidebar_width: remembered_sidebar.width,
            sidebar_hidden: remembered_sidebar.hidden,
            sidebar_presence: SurfacePresence::new(),
            hidden_sidebar_wants_attention: false,
            traffic_light_y: None,
            sessions: Vec::new(),
            projects: Vec::new(),
            active_session: None,
            recent_sessions: Vec::new(),
            session_switcher: None,
            next_session_id: 0,
            folders: Vec::new(),
            selected_folder: None,
            checkouts: FolderCheckouts::default(),
            checkouts_folder: None,
            installed: Harness::ALL
                .iter()
                .map(|harness| (*harness, None))
                .collect(),
            harnesses_detected: false,
            start_when_detected: false,
            selected_harness: remembered.harness.unwrap_or(Harness::ALL[0]),
            prompt_keyword_stops: Vec::new(),
            remembered_models: remembered.models,
            model_catalogs: HashMap::new(),
            model_menu: PopoverMenuHandle::default(),
            probed_model_harnesses: HashSet::new(),
            probing_model_harness: None,
            checkout_mode: CheckoutMode::Local,
            selected_worktree: None,
            prompt_editor,
            worktree_form: None,
            window_handle: window.window_handle(),
            folder_menu: PopoverMenuHandle::default(),
            checkout_menu: PopoverMenuHandle::default(),
            code_window: None,
            error: None,
            failed_fetch: None,
            base_fetch_failed: false,
            starting: false,
            should_move_window: false,
            close_confirmed: false,
            _refresh_checkouts: Task::ready(()),
            _detect_harnesses: Task::ready(()),
            _probe_models: Task::ready(()),
            _clock: Task::ready(()),
            _save_sidebar_width: Task::ready(()),
            _worktree_form_subscription: None,
            _subscriptions: subscriptions,
        };
        this.add_folders(folders, cx);
        this.detect_harnesses(cx);
        this._clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CLOCK_TICK).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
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
        let previous_folders = self.folders.clone();
        for folder in folders.into_iter().rev() {
            self.folders.retain(|existing| existing != &folder);
            self.folders.insert(0, folder);
        }
        if self.selected_folder.as_ref() == Some(&first)
            && self.checkouts_folder.as_ref() == Some(&first)
        {
            if self.folders != previous_folders {
                cx.notify();
            }
            return;
        }
        self.select_folder(first, cx);
    }

    fn select_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        if !self.folders.contains(&folder) {
            self.folders.insert(0, folder.clone());
        }
        // Reading the same folder again, as after each start, keeps what the composer shows
        // until the new listing arrives.
        if self.selected_folder.as_ref() != Some(&folder) {
            self.forget_failed_fetch();
            self.selected_worktree = None;
            self.checkouts = FolderCheckouts::default();
            self.checkouts_folder = None;
            if self.probing_model_harness.is_some() {
                self.probing_model_harness = None;
                self._probe_models = Task::ready(());
            }
            self.probed_model_harnesses.clear();
        }
        self.selected_folder = Some(folder.clone());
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
                                worktrees: worktree::list_present_worktrees(
                                    fs.as_ref(),
                                    repository.repository.as_ref(),
                                )
                                .await
                                .log_err()
                                .unwrap_or_default(),
                                work_directory: Some(repository.work_directory),
                            },
                            None => FolderCheckouts::default(),
                        }
                    }
                })
                .await;
            let window_handle = this
                .update(cx, |this, cx| {
                    if this.selected_folder.as_ref() != Some(&folder) {
                        return None;
                    }
                    if !checkouts.is_repository {
                        this.checkout_mode = CheckoutMode::Local;
                    }
                    if this.selected_worktree.as_ref().is_some_and(|selected| {
                        !checkouts
                            .worktrees
                            .iter()
                            .any(|worktree| &worktree.path == selected)
                    }) {
                        this.selected_worktree = None;
                    }
                    this.checkouts = checkouts;
                    this.checkouts_folder = Some(folder.clone());
                    cx.notify();
                    Some(this.window_handle)
                })
                .ok()
                .flatten();
            if let Some(window_handle) = window_handle {
                cx.update_window(window_handle, |_, window, cx| {
                    this.update(cx, |this, cx| this.sync_worktree_form(window, cx))
                })
                .ok();
            }
        });
        cx.notify();
    }

    /// The repositories the New Worktree form offers: the folder's own first,
    /// then the ones worktrees were last made in, then the other folders.
    fn worktree_form_repositories(&self, cx: &App) -> Vec<WorktreeFormRepository> {
        let mut paths: Vec<PathBuf> = Vec::new();
        paths.extend(self.checkouts.work_directory.clone());
        paths.extend(recent_repositories(cx));
        for folder in &self.folders {
            // A folder inside a listed repository is that repository again.
            if !paths.iter().any(|path| folder.starts_with(path)) {
                paths.push(folder.clone());
            }
        }
        let mut seen = std::collections::HashSet::new();
        paths
            .into_iter()
            .filter(|path| seen.insert(path.clone()))
            .map(WorktreeFormRepository::new)
            .collect()
    }

    fn sync_worktree_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.worktree_form.clone() else {
            return;
        };
        let Some(work_directory) = self.checkouts.work_directory.clone() else {
            return;
        };
        let repositories = self.worktree_form_repositories(cx);
        form.update(cx, |form, cx| {
            form.set_repositories(repositories, Some(&work_directory), window, cx)
        });
    }

    fn ensure_worktree_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<NewWorktreeForm> {
        if let Some(form) = &self.worktree_form {
            let form = form.clone();
            self.sync_worktree_form(window, cx);
            return form;
        }
        let backend = Rc::new(FolderWorktreeFormBackend {
            fs: self.app_state.fs.clone(),
            git_binary: self.services.git_binary.clone(),
        });
        let fs = self.app_state.fs.clone();
        let repositories = self.worktree_form_repositories(cx);
        let prefill = NewWorktreePrefill {
            repository: self.checkouts.work_directory.clone(),
            ..NewWorktreePrefill::default()
        };
        let form =
            cx.new(|cx| NewWorktreeForm::new(backend, fs, repositories, prefill, window, cx));
        self._worktree_form_subscription =
            Some(cx.subscribe_in(&form, window, Self::handle_worktree_form_event));
        self._subscriptions
            .push(cx.observe(&form, Self::forget_failed_fetch_after_edit));
        self.worktree_form = Some(form.clone());
        form
    }

    fn forget_failed_fetch(&mut self) {
        if self.failed_fetch.take().is_some() {
            self.error = None;
        }
    }

    fn forget_failed_fetch_after_edit(
        &mut self,
        form: Entity<NewWorktreeForm>,
        cx: &mut Context<Self>,
    ) {
        let form = form.read(cx);
        if let Some(failed) = &self.failed_fetch
            && !form.is_loading()
            && form.request(cx).ok().as_ref() != Some(failed)
        {
            self.forget_failed_fetch();
            cx.notify();
        }
    }

    fn handle_worktree_form_event(
        &mut self,
        _: &Entity<NewWorktreeForm>,
        event: &NewWorktreeFormEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            NewWorktreeFormEvent::Submit { .. } => self.start_session(&StartSession, window, cx),
            NewWorktreeFormEvent::OpenWorktree(path) => {
                self.set_checkout_mode(
                    CheckoutMode::ExistingWorktree,
                    Some(path.clone()),
                    window,
                    cx,
                );
            }
            NewWorktreeFormEvent::RepositoryChanged(repository) => {
                // The folder follows the repository chosen in the form, unless it is
                // already inside it.
                let path = &repository.work_directory;
                let is_current = self.checkouts.work_directory.as_ref() == Some(path)
                    || self.selected_folder.as_ref() == Some(path);
                if !is_current {
                    self.select_folder(path.clone(), cx);
                }
            }
            NewWorktreeFormEvent::Dismissed => {}
        }
    }

    /// Finds which harnesses are installed. Their subscription usage is not
    /// fetched here: only harnesses with a live session are watched.
    fn detect_harnesses(&mut self, cx: &mut Context<Self>) {
        let search_path = self.services.search_path.clone();
        self._detect_harnesses = cx.spawn(async move |this, cx| {
            let installed = cx
                .background_spawn(async move {
                    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
                    Harness::ALL
                        .iter()
                        .map(|harness| {
                            let command = harness.acp_command(|program| {
                                harness::find_program(program, search_path.clone(), &cwd)
                            });
                            (*harness, command)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let start_window = this
                .update(cx, |this, cx| {
                    let installed_changed = this.installed != installed || !this.harnesses_detected;
                    this.installed = installed;
                    this.harnesses_detected = true;
                    let previous_harness = this.selected_harness;
                    if !this.is_installed(this.selected_harness)
                        && let Some(harness) = this
                            .installed
                            .iter()
                            .find(|(_, command)| command.is_some())
                            .map(|(harness, _)| *harness)
                    {
                        this.selected_harness = harness;
                        this.paint_prompt_keywords(cx);
                    }
                    let selected_changed = this.selected_harness != previous_harness;
                    if selected_changed {
                        this.cancel_model_probe(previous_harness);
                        this.cancel_model_probe(this.selected_harness);
                    }
                    if installed_changed || selected_changed {
                        cx.notify();
                    }
                    std::mem::take(&mut this.start_when_detected).then_some(this.window_handle)
                })
                .ok()
                .flatten();
            if let Some(window_handle) = start_window {
                cx.update_window(window_handle, |_, window, cx| {
                    this.update(cx, |this, cx| this.start_session(&StartSession, window, cx))
                })
                .ok();
            }
        });
    }

    /// Paints the words the selected harness acts on in the task box, as its session will.
    fn paint_prompt_keywords(&mut self, cx: &mut Context<Self>) {
        let previous_stops = std::mem::take(&mut self.prompt_keyword_stops);
        self.prompt_keyword_stops = thread_view::paint_keywords(
            &self.prompt_editor,
            self.selected_harness,
            previous_stops,
            cx,
        );
    }

    fn agent_command(&self, harness: Harness) -> Option<&AgentCommand> {
        self.installed
            .iter()
            .find(|(candidate, _)| *candidate == harness)
            .and_then(|(_, command)| command.as_ref())
    }

    fn is_installed(&self, harness: Harness) -> bool {
        self.agent_command(harness).is_some()
    }

    fn select_harness(&mut self, harness: Harness, cx: &mut Context<Self>) {
        if self.selected_harness != harness {
            self.cancel_model_probe(self.selected_harness);
            self.cancel_model_probe(harness);
        }
        self.selected_harness = harness;
        self.error = None;
        self.failed_fetch = None;
        self.paint_prompt_keywords(cx);
        remember(
            LAST_HARNESS_KEY.to_string(),
            harness.program().to_string(),
            cx,
        );
        cx.notify();
    }

    fn remember_model(&mut self, harness: Harness, model: SharedString, cx: &mut Context<Self>) {
        if self.remembered_models.get(&harness) == Some(&model) {
            return;
        }
        remember(model_key(harness), model.to_string(), cx);
        self.remembered_models.insert(harness, model);
    }

    fn choose_start_model(
        &mut self,
        harness: Harness,
        value: SharedString,
        cx: &mut Context<Self>,
    ) {
        self.forget_failed_fetch();
        if value.is_empty() {
            if self.remembered_models.remove(&harness).is_some() {
                forget(model_key(harness), cx);
            }
        } else {
            self.remember_model(harness, value, cx);
        }
        cx.notify();
    }

    fn start_model_option(&self, harness: Harness, catalog: Option<&ThreadOption>) -> ThreadOption {
        let remembered = self.remembered_models.get(&harness);
        let mut choices = vec![OptionChoice {
            value: DEFAULT_MODEL_VALUE.into(),
            name: DEFAULT_MODEL_LABEL.into(),
            description: None,
            group: None,
        }];
        if let Some(catalog) = catalog {
            choices.extend(catalog.choices.iter().cloned());
        } else if let Some(remembered) = remembered
            && !remembered.is_empty()
            && !choices.iter().any(|choice| &choice.value == remembered)
        {
            choices.push(OptionChoice {
                value: SharedString::clone(remembered),
                name: SharedString::clone(remembered),
                description: None,
                group: None,
            });
        }
        let current = match remembered {
            Some(remembered) if !remembered.is_empty() => SharedString::clone(remembered),
            _ => catalog
                .map(|catalog| catalog.current.clone())
                .unwrap_or_else(|| DEFAULT_MODEL_VALUE.into()),
        };
        ThreadOption {
            id: catalog
                .map(|catalog| catalog.id.clone())
                .unwrap_or_else(|| "model".into()),
            name: catalog
                .map(|catalog| catalog.name.clone())
                .unwrap_or_else(|| "Model".into()),
            category: OptionCategory::Model,
            current,
            choices,
            source: catalog
                .map(|catalog| catalog.source)
                .unwrap_or(thread::OptionSource::ConfigOption),
        }
    }

    fn start_model_label(&self, harness: Harness, catalog: Option<&ThreadOption>) -> SharedString {
        let Some(catalog) = catalog else {
            if self.probing_model_harness != Some(harness)
                && let Some(remembered) = self.remembered_models.get(&harness)
            {
                return SharedString::clone(remembered);
            }
            return DEFAULT_MODEL_LABEL.into();
        };
        if let Some(remembered) = self.remembered_models.get(&harness) {
            return catalog
                .choices
                .iter()
                .find(|choice| &choice.value == remembered)
                .map(|choice| choice.name.clone())
                .unwrap_or_else(|| SharedString::clone(remembered));
        }
        catalog.current_name()
    }

    fn start_model_menu_builder(
        weak_this: WeakEntity<Self>,
        harness: Harness,
        option: ThreadOption,
        current: SharedString,
    ) -> Rc<dyn Fn(&mut Window, &mut App) -> Option<Entity<Picker<ModelPickerDelegate>>>> {
        Rc::new(move |window, cx| {
            let weak_this = weak_this.clone();
            let option = option.clone();
            let current = current.clone();
            let on_pick: OnPick = Rc::new(move |value, _window, cx| {
                weak_this
                    .update(cx, |this, cx| this.choose_start_model(harness, value, cx))
                    .ok();
            });
            let delegate = ModelPickerDelegate::picking(&option, current, on_pick);
            Some(cx.new(|cx| {
                Picker::list(delegate, window, cx)
                    .popover()
                    .initial_width(rems(26.))
                    .max_height(rems(28.))
            }))
        })
    }

    fn refresh_start_model_menu(
        &self,
        weak_this: WeakEntity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !self.model_menu.is_deployed() {
            return;
        }
        let harness = self.selected_harness;
        let catalog = self.model_catalogs.get(&harness);
        let option = self.start_model_option(harness, catalog);
        let current = option.current.clone();
        let builder = Self::start_model_menu_builder(weak_this, harness, option, current);
        self.model_menu.refresh_menu(window, cx, builder);
    }

    fn cancel_model_probe(&mut self, harness: Harness) {
        if self.probing_model_harness == Some(harness) {
            self.probing_model_harness = None;
            self._probe_models = Task::ready(());
        }
        self.probed_model_harnesses.remove(&harness);
    }

    fn ensure_model_catalog(&mut self, cx: &mut Context<Self>) {
        let harness = self.selected_harness;
        if self.model_catalogs.contains_key(&harness)
            || self.probing_model_harness == Some(harness)
            || self.probed_model_harnesses.contains(&harness)
        {
            return;
        }
        let Some(command) = self.agent_command(harness).cloned() else {
            return;
        };
        let Some(directory) = self.selected_folder.clone() else {
            return;
        };
        let launcher = self.services.launcher.clone();
        let client_version = release_channel::AppVersion::global(cx).to_string();
        let executor = cx.background_executor().clone();
        self.probed_model_harnesses.insert(harness);
        self.probing_model_harness = Some(harness);
        self._probe_models = cx.spawn(async move |this, cx| {
            let model = thread::probe_model_option(
                harness,
                command,
                directory,
                client_version,
                launcher,
                &executor,
            )
            .await
            .log_err()
            .flatten();
            this.update(cx, |this, cx| {
                if this.probing_model_harness == Some(harness) {
                    this.probing_model_harness = None;
                }
                let catalog_changed = if let Some(model) = model {
                    let changed = this.model_catalogs.get(&harness) != Some(&model);
                    this.model_catalogs.insert(harness, model);
                    changed
                } else {
                    false
                };
                if catalog_changed && this.model_menu.is_deployed() {
                    let window_handle = this.window_handle;
                    let weak_this = cx.weak_entity();
                    cx.update_window(window_handle, |_, window, cx| {
                        this.refresh_start_model_menu(weak_this, window, cx);
                    })
                    .log_err();
                }
                cx.notify();
            })
            .ok();
        });
        cx.notify();
    }

    /// Remembers the model when the user picks another one inside a session.
    fn note_session_model(&mut self, id: SessionId, cx: &mut Context<Self>) {
        let Some(session) = self.sessions.iter_mut().find(|session| session.id == id) else {
            return;
        };
        let harness = session.harness;
        let option = session
            .thread
            .read(cx)
            .option(OptionCategory::Model)
            .cloned();
        let model = option.as_ref().map(|option| option.current.clone());
        let previous = if model == session.model {
            None
        } else {
            Some(std::mem::replace(&mut session.model, model.clone()))
        };
        if let Some(option) = option.as_ref()
            && self.model_catalogs.get(&harness) != Some(option)
        {
            self.model_catalogs.insert(harness, option.clone());
        }
        let Some(previous) = previous else {
            return;
        };
        // The first model a session reports is the one it started with, not
        // one the user picked.
        if previous.is_none() {
            return;
        }
        if let Some(model) = model {
            self.remember_model(harness, model, cx);
        }
    }

    /// Polls subscription usage only for harnesses with a running session.
    /// omp sessions fetch their own numbers.
    fn watch_usage_of_live_sessions(&mut self, cx: &mut Context<Self>) {
        let mut harnesses = Vec::new();
        for session in &self.sessions {
            if session.harness != Harness::Omp
                && is_alive(&session.thread.read(cx).status)
                && !harnesses.contains(&session.harness)
            {
                harnesses.push(session.harness);
            }
        }
        self.usage
            .update(cx, |usage, cx| usage.watch_harnesses(harnesses, cx));
    }

    fn active_session(&self) -> Option<&AgentSession> {
        let active = self.active_session?;
        self.sessions.iter().find(|session| session.id == active)
    }

    /// Sessions in the order the sidebar lists them: grouped by project, the project that got
    /// its first session first, and in it the session the user turned to last first.
    fn sessions_in_sidebar_order(&self) -> Vec<&AgentSession> {
        let mut order = Vec::with_capacity(self.sessions.len());
        for project in &self.projects {
            let start = order.len();
            order.extend(
                self.sessions
                    .iter()
                    .filter(|session| session.project == *project),
            );
            if let Some(group) = order.get_mut(start..) {
                group.sort_by_key(|session| std::cmp::Reverse(session.last_interaction));
            }
        }
        order
    }

    fn session_summary(session: &AgentSession, cx: &App) -> SessionSummary {
        let thread = session.thread.read(cx);
        let (lines_added, lines_removed) = thread
            .changed_diffs()
            .iter()
            .fold((0, 0), |(added, removed), diff| {
                (added + diff.added, removed + diff.removed)
            });
        SessionSummary {
            id: session.id,
            project: session.project.clone(),
            harness: session.harness,
            title: thread.title.clone(),
            status: match thread.status {
                ThreadStatus::Starting | ThreadStatus::Working { .. } => AgentThreadStatus::Running,
                ThreadStatus::NeedsApproval => AgentThreadStatus::WaitingForConfirmation,
                ThreadStatus::Failed(_) => AgentThreadStatus::Error,
                ThreadStatus::Idle | ThreadStatus::Closed(_) => AgentThreadStatus::Completed,
            },
            activity: cx
                .try_global::<AgentActivity>()
                .and_then(|activity| activity.session_activity(session.activity_id)),
            worktree: session.worktree.clone(),
            lines_added,
            lines_removed,
            last_interaction: session.last_interaction,
        }
    }

    fn sidebar_snapshot(&self, cx: &App) -> SidebarSnapshot {
        SidebarSnapshot {
            sessions: self
                .sessions_in_sidebar_order()
                .into_iter()
                .map(|session| Self::session_summary(session, cx))
                .collect(),
            active_session: self.active_session,
        }
    }

    /// Hands the sidebar what it draws. It ignores a snapshot equal to its last one.
    fn sync_sidebar(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.sidebar_snapshot(cx);
        let wants_attention = self.sidebar_hidden
            && snapshot.sessions.iter().any(|session| {
                self.active_session != Some(session.id)
                    && matches!(
                        session.activity,
                        Some(
                            ActivityIndicatorKind::Completed
                                | ActivityIndicatorKind::NeedsAttention
                        )
                    )
            });
        if self.hidden_sidebar_wants_attention != wants_attention {
            self.hidden_sidebar_wants_attention = wants_attention;
            cx.notify();
        }
        if let Some(OpenSessionSwitcher { switcher, .. }) = &self.session_switcher {
            switcher.update(cx, |switcher, cx| switcher.refresh(&snapshot.sessions, cx));
        }
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_snapshot(snapshot, cx));
    }

    /// Runs for every batch of streamed text, so it only compares the one session that changed.
    fn sync_changed_session(&mut self, id: SessionId, cx: &mut Context<Self>) {
        let changed = self
            .sessions
            .iter()
            .find(|session| session.id == id)
            .is_some_and(|session| {
                self.sidebar.read(cx).summary(id) != Some(&Self::session_summary(session, cx))
            });
        if changed {
            self.sync_sidebar(cx);
        }
    }

    fn handle_sidebar_event(
        &mut self,
        _: &Entity<AgentsSidebar>,
        event: &AgentsSidebarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            AgentsSidebarEvent::Activate(id) => self.activate_session(Some(*id), window, cx),
            AgentsSidebarEvent::Stop(id) => {
                if let Some(session) = self.sessions.iter().find(|session| session.id == *id) {
                    session.thread.update(cx, |thread, cx| thread.cancel(cx));
                }
            }
            AgentsSidebarEvent::Archive(id) => self.archive_session(*id, window, cx),
            AgentsSidebarEvent::NewSession { project } => {
                if let Some(project) = project {
                    self.select_folder(project.to_path_buf(), cx);
                }
                self.activate_session(None, window, cx);
            }
            AgentsSidebarEvent::Hide => self.toggle_sidebar(&ToggleSidebar, window, cx),
        }
    }

    fn toggle_sidebar(&mut self, _: &ToggleSidebar, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_hidden = !self.sidebar_hidden;
        if self.sidebar_hidden {
            remember(SIDEBAR_HIDDEN_KEY.to_string(), "true".to_string(), cx);
            if self.sidebar.focus_handle(cx).contains_focused(window, cx) {
                window.focus(&self.focus_handle(cx), cx);
            }
        } else {
            forget(SIDEBAR_HIDDEN_KEY.to_string(), cx);
        }
        self.sync_sidebar(cx);
        cx.notify();
    }

    fn focus_session_filter(
        &mut self,
        _: &FocusSessionFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sidebar_hidden {
            self.toggle_sidebar(&ToggleSidebar, window, cx);
        }
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.focus_filter(window, cx));
    }

    /// The sidebar's width now: what the user chose, as long as the window has room for it.
    fn fitted_sidebar_width(&self, window: &Window, cx: &App) -> Pixels {
        let room = window.viewport_size().width
            - IslandMetrics::current(cx).column_gap * 3.
            - MIN_CONTENT_WIDTH;
        self.sidebar_width
            .unwrap_or(DEFAULT_SIDEBAR_WIDTH)
            .min(MAX_SIDEBAR_WIDTH)
            .min(room)
            .max(MIN_SIDEBAR_WIDTH)
    }

    fn drag_sidebar_edge(
        &mut self,
        event: &DragMoveEvent<DraggedAgentsSidebar>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let width = (event.event.position.x - IslandMetrics::current(cx).column_gap)
            .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
        self.set_sidebar_width(Some(width), cx);
    }

    fn set_sidebar_width(&mut self, width: Option<Pixels>, cx: &mut Context<Self>) {
        if self.sidebar_width == width {
            return;
        }
        self.sidebar_width = width;
        self._save_sidebar_width = cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(SIDEBAR_WIDTH_SAVE_DELAY)
                .await;
            cx.update(|cx| match width {
                Some(width) => remember(
                    SIDEBAR_WIDTH_KEY.to_string(),
                    width.as_f32().to_string(),
                    cx,
                ),
                None => forget(SIDEBAR_WIDTH_KEY.to_string(), cx),
            });
        });
        cx.notify();
    }

    fn activate_session(
        &mut self,
        id: Option<SessionId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = id
            && let Some(activity_id) = self
                .sessions
                .iter()
                .find(|session| session.id == id)
                .map(|session| session.activity_id)
        {
            cx.update_default_global::<AgentActivity, _>(|activity, _| {
                activity.visit_session(activity_id)
            });
            self.recent_sessions.retain(|recent| *recent != id);
            self.recent_sessions.insert(0, id);
        }
        self.session_switcher = None;
        self.show_session(id, cx);
        let focus_handle = self.focus_handle(cx);
        window.focus(&focus_handle, cx);
    }

    /// Shows the session without taking the focus there or counting it as visited, so what it
    /// has to report stays marked.
    fn show_session(&mut self, id: Option<SessionId>, cx: &mut Context<Self>) {
        self.active_session = id;
        self.sync_sidebar(cx);
        cx.notify();
    }

    fn toggle_session_switcher(
        &mut self,
        action: &ToggleSessionSwitcher,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.session_switcher.is_some() {
            return;
        }
        let snapshot = self.sidebar_snapshot(cx);
        let project_labels = snapshot.project_labels();
        let entries = self
            .recent_sessions
            .iter()
            .filter_map(|id| {
                let session = snapshot
                    .sessions
                    .iter()
                    .find(|session| session.id == *id)?
                    .clone();
                let project_name = project_labels
                    .iter()
                    .find(|(project, _)| *project == session.project)
                    .map(|(_, label)| label.clone())?;
                Some(SwitcherEntry {
                    session,
                    project_name,
                })
            })
            .collect::<Vec<_>>();
        // The shown session leads the list, so the first step goes to the one before it. The
        // start page is not in the list.
        let first_step = usize::from(self.active_session.is_some());
        let Some(last) = entries
            .len()
            .checked_sub(1)
            .filter(|last| *last >= first_step)
        else {
            return;
        };
        let selected = if action.select_last { last } else { first_step };
        let previous_focus = window.focused(cx);
        let switcher = cx.new(|cx| SessionSwitcher::new(entries, selected, window, cx));
        window.focus(&switcher.focus_handle(cx), cx);
        self.session_switcher = Some(OpenSessionSwitcher {
            _subscription: cx.subscribe_in(&switcher, window, Self::handle_session_switcher_event),
            previous_session: self.active_session,
            previous_focus,
            switcher: switcher.clone(),
        });
        self.show_session(switcher.read(cx).selected_session(), cx);
    }

    fn handle_session_switcher_event(
        &mut self,
        _: &Entity<SessionSwitcher>,
        event: &SessionSwitcherEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SessionSwitcherEvent::Preview(id) => self.show_session(Some(*id), cx),
            SessionSwitcherEvent::Confirmed(id) => self.activate_session(Some(*id), window, cx),
            SessionSwitcherEvent::Dismissed => {
                let Some(open) = self.session_switcher.take() else {
                    return;
                };
                self.show_session(open.previous_session, cx);
                // What was focused in the session itself is not drawn while another one is
                // previewed, and a menu is gone for good.
                let focus_handle = open
                    .previous_focus
                    .filter(|previous| self.focus_handle.contains(previous, window))
                    .unwrap_or_else(|| self.focus_handle(cx));
                window.focus(&focus_handle, cx);
            }
        }
    }

    fn new_session(&mut self, _: &NewSession, window: &mut Window, cx: &mut Context<Self>) {
        self.activate_session(None, window, cx);
    }

    fn step_session(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        let order = self
            .sessions_in_sidebar_order()
            .into_iter()
            .map(|session| session.id)
            .collect::<Vec<_>>();
        if order.is_empty() {
            return;
        }
        let count = order.len() as isize;
        let current = self
            .active_session
            .and_then(|id| order.iter().position(|candidate| *candidate == id))
            .map(|index| index as isize)
            .unwrap_or(if offset > 0 { -1 } else { count });
        let next = (current + offset).rem_euclid(count) as usize;
        let id = order.get(next).copied();
        self.activate_session(id, window, cx);
    }

    fn close_session(&mut self, _: &CloseSession, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active_session {
            self.archive_session(id, window, cx);
        }
    }

    /// Reached while the keyboard is outside the session, as in the sidebar.
    fn toggle_review(
        &mut self,
        action: &ToggleReview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.active_session() {
            session
                .view
                .clone()
                .update(cx, |view, cx| view.toggle_review(action, window, cx));
        }
    }

    /// Reached while the keyboard is outside the session, as in the sidebar.
    fn stop_turn(&mut self, _: &StopTurn, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = self.active_session()
            && session.thread.read(cx).status.is_running()
        {
            session
                .thread
                .clone()
                .update(cx, |thread, cx| thread.cancel(cx));
        }
    }

    /// Closes the session, after asking when its agent is still there to lose.
    fn archive_session(&mut self, id: SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.sessions.iter().find(|session| session.id == id) else {
            return;
        };
        let thread = session.thread.read(cx);
        if !is_alive(&thread.status) {
            self.remove_session(id, window, cx);
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Stop {}?", thread.title),
            Some("The agent is still running. Closing the session ends it and its chat."),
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

    fn running_sessions(&self, cx: &App) -> usize {
        self.sessions
            .iter()
            .filter(|session| is_alive(&session.thread.read(cx).status))
            .count()
    }

    fn clear_session_activity(&self, cx: &mut Context<Self>) {
        cx.update_default_global::<AgentActivity, _>(|activity, _| {
            for session in &self.sessions {
                activity.remove_session(session.activity_id);
            }
        });
    }

    /// Returns whether the window may close now. Otherwise asks the user and
    /// closes the window once they agree.
    fn should_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let running = self.running_sessions(cx);
        if running == 0 || self.close_confirmed {
            self.clear_session_activity(cx);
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
                this.update_in(cx, |this, window, cx| {
                    this.close_confirmed = true;
                    this.clear_session_activity(cx);
                    window.remove_window();
                })?;
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
        false
    }

    fn remove_session(&mut self, id: SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.session_after_removal(id);
        let Some(index) = self.sessions.iter().position(|session| session.id == id) else {
            return;
        };
        let session = self.sessions.remove(index);
        self.projects.retain(|project| {
            self.sessions
                .iter()
                .any(|session| session.project == *project)
        });
        let activity_id = session.activity_id;
        cx.update_default_global::<AgentActivity, _>(|activity, _| {
            activity.remove_session(activity_id)
        });
        self.recent_sessions.retain(|recent| *recent != id);
        if let Some(open) = &mut self.session_switcher
            && open.previous_session == Some(id)
        {
            open.previous_session = next;
        }
        if self.active_session == Some(id) {
            self.activate_session(next, window, cx);
        }
        self.sync_sidebar(cx);
        self.watch_usage_of_live_sessions(cx);
        cx.notify();
    }

    /// The session shown once `id` is gone: the nearest one of its project, below it before
    /// above it, or else the nearest one of the other projects.
    fn session_after_removal(&self, id: SessionId) -> Option<SessionId> {
        let order = self.sessions_in_sidebar_order();
        let position = order.iter().position(|session| session.id == id)?;
        let (above, below) = order.split_at(position);
        let (removed, below) = below.split_first()?;
        let nearest = || below.iter().chain(above.iter().rev());
        nearest()
            .find(|session| session.project == removed.project)
            .or_else(|| nearest().next())
            .map(|session| session.id)
    }

    fn open_session_folder(
        &mut self,
        _: &OpenSessionFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(directory) = self
            .active_session()
            .map(|session| session.directory.clone())
        {
            open_in_editor::show_in_editor(directory, window, cx);
        }
    }

    /// Shows the code window the user came from instead of this one, so one shortcut flips
    /// between the agents and the code they work on.
    fn show_code_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open_windows = cx.windows();
        let code_window = self
            .code_window
            .filter(|handle| open_windows.contains(handle))
            .and_then(|handle| handle.downcast::<MultiWorkspace>())
            .or_else(|| workspace::last_used_workspace_window(cx));
        self.code_window = code_window.map(Into::into);
        let folder = self
            .active_session()
            .map(|session| session.directory.clone())
            .or_else(|| self.selected_folder.clone());
        match (code_window, folder) {
            (Some(code_window), folder) => {
                let open_workspace = folder.as_ref().and_then(|folder| {
                    let paths = util::path_list::PathList::new(std::slice::from_ref(folder));
                    code_window.read(cx).ok()?.workspace_for_paths(&paths, cx)
                });
                if let (None, Some(folder)) = (&open_workspace, folder) {
                    open_in_editor::show_in_editor(folder, window, cx);
                    return;
                }
                let agents_window = window.window_handle();
                // Deferred because this window is taken out while its action runs.
                cx.defer(move |cx| {
                    code_window
                        .update(cx, |multi_workspace, window, cx| {
                            open_in_editor::show_editor_window(window, agents_window, cx);
                            if let Some(workspace) = open_workspace {
                                multi_workspace.activate(workspace, None, window, cx);
                            }
                        })
                        .log_err();
                });
            }
            (None, Some(folder)) => open_in_editor::show_in_editor(folder, window, cx),
            (None, None) => workspace::open_new(
                OpenOptions {
                    replace_window: Some(window.window_handle()),
                    ..OpenOptions::default()
                },
                self.app_state.clone(),
                cx,
                |_, _, _| {},
            )
            .detach_and_prompt_err(
                "Could not open an editor window",
                window,
                cx,
                |_, _, _| None,
            ),
        }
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

    fn set_checkout_mode(
        &mut self,
        mode: CheckoutMode,
        worktree: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.checkout_mode = mode;
        self.selected_worktree = worktree;
        self.error = None;
        self.failed_fetch = None;
        if mode == CheckoutMode::NewWorktree {
            let form = self.ensure_worktree_form(window, cx);
            if std::mem::take(&mut self.base_fetch_failed) {
                form.update(cx, |form, cx| form.start_over(window, cx));
            }
            window.focus(&form.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn start_session(&mut self, _: &StartSession, window: &mut Window, cx: &mut Context<Self>) {
        self.start_session_with(BaseFetch::FromRemote, window, cx);
    }

    fn start_session_with(
        &mut self,
        base_fetch: BaseFetch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.starting || self.active_session.is_some() {
            return;
        }
        if !self.harnesses_detected && self.agent_command(self.selected_harness).is_none() {
            self.start_when_detected = true;
            cx.notify();
            return;
        }
        self.failed_fetch = None;
        let Some(folder) = self.selected_folder.clone() else {
            self.error = Some("Choose a folder for the agent to work in.".into());
            cx.notify();
            return;
        };
        let harness = self.selected_harness;
        let Some(command) = self.agent_command(harness).cloned() else {
            self.error = Some(missing_harness_message(harness));
            cx.notify();
            return;
        };
        let checkout = match self.checkout_mode {
            CheckoutMode::Local => CheckoutChoice::Local,
            CheckoutMode::NewWorktree => {
                let request = match &self.worktree_form {
                    Some(form) => form.update(cx, |form, cx| form.confirm(cx)),
                    None => Err("Name the branch for the new worktree.".to_string()),
                };
                match request {
                    Ok(request) => CheckoutChoice::NewWorktree(request),
                    Err(problem) => {
                        self.error = Some(problem.into());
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
        remember(
            LAST_HARNESS_KEY.to_string(),
            harness.program().to_string(),
            cx,
        );
        let model = self.remembered_models.get(&harness).cloned();
        let composed = self.prompt_editor.read(cx).text(cx);
        let prompt = Some(composed.clone()).filter(|prompt| !prompt.trim().is_empty());
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        let requested_worktree = match &checkout {
            CheckoutChoice::NewWorktree(request) => Some(request.clone()),
            CheckoutChoice::Local | CheckoutChoice::ExistingWorktree { .. } => None,
        };

        self.starting = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = async {
                let checkout = resolve_checkout(
                    fs.as_ref(),
                    &folder,
                    checkout,
                    git_binary.as_deref(),
                    base_fetch,
                    cx,
                )
                .await?;
                this.update_in(cx, |this, window, cx| {
                    let thread = this.start_thread(
                        StartOptions {
                            harness,
                            command,
                            directory: checkout.directory.clone(),
                            model,
                            client_version: release_channel::AppVersion::global(cx).to_string(),
                        },
                        prompt,
                        cx,
                    );
                    this.add_session(
                        NewAgentSession {
                            harness,
                            project: folder.clone(),
                            directory: checkout.directory,
                            branch: checkout.branch,
                            is_linked_worktree: checkout.is_linked_worktree,
                            thread,
                        },
                        window,
                        cx,
                    );
                    this.prompt_editor.update(cx, |editor, cx| {
                        if editor.text(cx) == composed {
                            editor.set_text("", window, cx)
                        }
                    });
                    if requested_worktree.is_some()
                        && let Some(form) = this.worktree_form.clone()
                    {
                        form.update(cx, |form, cx| form.start_over(window, cx));
                        this.base_fetch_failed = false;
                    }
                })?;
                anyhow::Ok(())
            }
            .await;
            this.update(cx, |this, cx| {
                this.starting = false;
                if let Err(error) = result {
                    this.error = Some(format!("{error:#}").into());
                    let choices_are_unchanged = this.selected_folder.as_ref() == Some(&folder)
                        && this.checkout_mode == CheckoutMode::NewWorktree
                        && this.worktree_form.as_ref().is_some_and(|form| {
                            form.read(cx).request(cx).ok() == requested_worktree
                        });
                    if error.downcast_ref::<BaseFetchFailed>().is_some() {
                        this.base_fetch_failed = true;
                        if choices_are_unchanged {
                            this.failed_fetch = requested_worktree;
                        }
                    }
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

    fn start_thread(
        &self,
        options: StartOptions,
        prompt: Option<String>,
        cx: &mut Context<Self>,
    ) -> Entity<AgentThread> {
        let launcher = self.services.launcher.clone();
        let language_registry = self.app_state.languages.clone();
        cx.new(|cx| AgentThread::start(options, prompt, launcher, Some(language_registry), cx))
    }

    fn add_session(
        &mut self,
        new_session: NewAgentSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.next_session_id;
        self.next_session_id += 1;
        let thread = new_session.thread;
        let view = cx.new(|cx| {
            ThreadView::new(
                thread.clone(),
                new_session.branch.clone(),
                new_session.is_linked_worktree,
                self.usage.clone(),
                window,
                cx,
            )
        });
        let harness = new_session.harness;
        let activity_id = cx.update_default_global::<AgentActivity, _>(|activity, _| {
            activity.register_session(new_session.directory.clone())
        });
        let subscriptions = vec![
            cx.subscribe_in(&thread, window, move |this, thread, event, window, cx| {
                match event {
                    ThreadEvent::SpawnSession { prompt, title } => {
                        this.spawn_session(id, prompt.clone(), title.clone(), window, cx);
                        return;
                    }
                    ThreadEvent::NewEntry
                    | ThreadEvent::EntryUpdated(_)
                    | ThreadEvent::EntriesRemoved(_)
                    | ThreadEvent::EntriesReset
                    | ThreadEvent::QueueChanged
                    | ThreadEvent::MessageSent
                    | ThreadEvent::SessionChanged { .. } => return,
                    ThreadEvent::OptionsChanged => this.note_session_model(id, cx),
                    ThreadEvent::StatusChanged
                    | ThreadEvent::TitleChanged
                    | ThreadEvent::TurnFinished => {}
                }
                let status = matches!(event, ThreadEvent::StatusChanged)
                    .then(|| thread.read(cx).status.clone());
                if let Some(status) = &status {
                    cx.update_default_global::<AgentActivity, _>(|activity, _| match status {
                        ThreadStatus::Starting => activity.session_starting(activity_id),
                        ThreadStatus::Working { .. } => activity.session_working(activity_id),
                        ThreadStatus::Idle => activity.session_idle(activity_id),
                        ThreadStatus::NeedsApproval => activity.session_needs_approval(activity_id),
                        ThreadStatus::Failed(_) => activity.session_failed(activity_id),
                        ThreadStatus::Closed(_) => activity.session_closed(activity_id),
                    });
                }
                if matches!(event, ThreadEvent::TurnFinished) {
                    cx.update_default_global::<AgentActivity, _>(|activity, _| {
                        activity.session_turn_finished(activity_id)
                    });
                }
                let stopped = matches!(&status, Some(status) if !is_alive(status));
                // A turn or a stopped agent spends subscription usage, so the
                // numbers are fetched again.
                if matches!(event, ThreadEvent::TurnFinished) || stopped {
                    this.usage.update(cx, |usage, cx| usage.retry(harness, cx));
                }
                if stopped {
                    this.watch_usage_of_live_sessions(cx);
                }
                if matches!(status, Some(ThreadStatus::Working { .. }))
                    && let Some(session) = this.sessions.iter_mut().find(|session| session.id == id)
                {
                    session.last_interaction = Utc::now();
                }
                this.sync_changed_session(id, cx);
                cx.notify();
            }),
            // A thread and its view change with every streamed word, so what they show elsewhere
            // is compared before anything else is redrawn.
            cx.observe(&thread, {
                let mut changed_files = thread.read(cx).changed_file_count();
                move |this, thread, cx| {
                    this.sync_changed_session(id, cx);
                    let previous = changed_files;
                    changed_files = thread.read(cx).changed_file_count();
                    if changed_files != previous {
                        cx.notify();
                    }
                }
            }),
            cx.observe(&view, {
                let mut review_open = view.read(cx).review_open;
                move |_, view, cx| {
                    let previous = review_open;
                    review_open = view.read(cx).review_open;
                    if review_open != previous {
                        cx.notify();
                    }
                }
            }),
        ];
        let project: Arc<Path> = new_session.project.into();
        if !self.projects.contains(&project) {
            self.projects.push(project.clone());
        }
        let worktree = new_session
            .is_linked_worktree
            .then(|| session_worktree(&new_session.directory, new_session.branch.as_ref()));
        self.sessions.insert(
            0,
            AgentSession {
                id,
                activity_id,
                harness,
                project,
                directory: new_session.directory,
                branch: new_session.branch,
                worktree,
                last_interaction: Utc::now(),
                thread,
                view,
                model: None,
                _subscriptions: subscriptions,
            },
        );
        self.watch_usage_of_live_sessions(cx);
        self.activate_session(Some(id), window, cx);
    }

    /// Starts `prompt` in a new session beside `source`, with the same agent
    /// in the same checkout, as Kiro's `/spawn` asks.
    fn spawn_session(
        &mut self,
        source: SessionId,
        prompt: String,
        title: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.sessions.iter().find(|session| session.id == source) else {
            return;
        };
        let harness = session.harness;
        let project = session.project.to_path_buf();
        let directory = session.directory.clone();
        let branch = session.branch.clone();
        let is_linked_worktree = session.view.read(cx).is_linked_worktree();
        let command = session.thread.read(cx).agent_command().clone();
        let model = session.model.clone();
        let thread = self.start_thread(
            StartOptions {
                harness,
                command,
                directory: directory.clone(),
                model,
                client_version: release_channel::AppVersion::global(cx).to_string(),
            },
            Some(prompt),
            cx,
        );
        if let Some(title) = title {
            thread.update(cx, |thread, cx| thread.name_spawned_session(title, cx));
        }
        self.add_session(
            NewAgentSession {
                harness,
                project,
                directory,
                branch,
                is_linked_worktree,
                thread,
            },
            window,
            cx,
        );
    }

    /// Replaces the active session, when its agent failed, with a new one started the same way.
    fn retry_session(&mut self, _: &RetrySession, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.active_session() else {
            return;
        };
        let thread = session.thread.read(cx);
        if is_alive(&thread.status) {
            return;
        }
        let gone = session.id;
        let harness = session.harness;
        let project = session.project.to_path_buf();
        let directory = session.directory.clone();
        let branch = session.branch.clone();
        let is_linked_worktree = session.view.read(cx).is_linked_worktree();
        let command = thread.agent_command().clone();
        let prompt = unanswered_prompt(&thread.entries);
        let model = session.model.clone();
        // A message the agent never answered is sent again, to a new session.
        let stored = prompt.is_none().then(|| thread.stored_session()).flatten();
        let queue = session
            .thread
            .clone()
            .update(cx, |thread, cx| thread.take_queue(cx));
        let options = StartOptions {
            harness,
            command,
            directory: directory.clone(),
            model,
            client_version: release_channel::AppVersion::global(cx).to_string(),
        };
        let thread = match stored {
            Some(stored) => {
                let launcher = self.services.launcher.clone();
                let language_registry = self.app_state.languages.clone();
                cx.new(|cx| {
                    AgentThread::restore(options, stored, launcher, Some(language_registry), cx)
                })
            }
            None => self.start_thread(options, prompt, cx),
        };
        if !queue.is_empty() {
            thread.update(cx, |thread, cx| thread.inherit_queue(queue, cx));
        }
        self.add_session(
            NewAgentSession {
                harness,
                project,
                directory,
                branch,
                is_linked_worktree,
                thread,
            },
            window,
            cx,
        );
        self.remove_session(gone, window, cx);
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        for session in &self.sessions {
            if thread_view::needs_ticks(session.thread.read(cx)) {
                session.view.update(cx, |view, cx| view.tick(cx));
            }
        }
        if !self.sidebar_hidden {
            self.sidebar
                .update(cx, |sidebar, cx| sidebar.refresh_timestamps(Utc::now(), cx));
        }
    }

    fn render_titlebar_drag_area(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("agents-window-drag")
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(platform_title_bar::title_bar_extent(window, cx))
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, _| {
                    this.should_move_window = !window.default_prevented();
                }),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, _| this.should_move_window = false))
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

    fn render_sidebar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = self.sidebar_presence.present_side_panel(
            "agents-sidebar",
            PanelEdge::Left,
            AnyView::from(self.sidebar.clone()).cached(StyleRefinement::default().size_full()),
            cx,
        );
        if self.sidebar_hidden {
            // It fades out over the content, which has its room already.
            let metrics = IslandMetrics::current(cx);
            return div()
                .absolute()
                .top(metrics.gap)
                .bottom(metrics.gap)
                .left(metrics.column_gap)
                .child(panel);
        }
        div()
            .debug_selector(|| "agents-window-sidebar".into())
            .relative()
            .flex_none()
            .w(self.fitted_sidebar_width(window, cx))
            .h_full()
            .child(panel)
            .child(self.render_sidebar_resize_handle(cx))
    }

    /// Lies in the gap between the islands, so it takes no room from them.
    fn render_sidebar_resize_handle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = cx.theme().colors().text_accent;
        let group = SharedString::new_static("agents-sidebar-resize-handle");
        let gap = IslandMetrics::current(cx).column_gap;
        deferred(
            div()
                .id("agents-sidebar-resize-handle")
                .debug_selector(|| "agents-sidebar-resize-handle".into())
                .group(group.clone())
                .absolute()
                .top_0()
                .right(-(gap + SIDEBAR_RESIZE_HANDLE_WIDTH) / 2.)
                .h_full()
                .w(SIDEBAR_RESIZE_HANDLE_WIDTH)
                .cursor_col_resize()
                .occlude()
                .on_drag(DraggedAgentsSidebar, |dragged, _, _, cx| {
                    cx.stop_propagation();
                    cx.new(|_| dragged.clone())
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseUpEvent, _, cx| {
                        if event.click_count == 2 {
                            this.set_sidebar_width(None, cx);
                            cx.stop_propagation();
                        }
                    }),
                )
                .child(
                    div()
                        .id("agents-sidebar-divider")
                        .absolute()
                        .top(SIDEBAR_DIVIDER_END_INSET)
                        .bottom(SIDEBAR_DIVIDER_END_INSET)
                        .left((SIDEBAR_RESIZE_HANDLE_WIDTH - SIDEBAR_DIVIDER_WIDTH) / 2.)
                        .w(SIDEBAR_DIVIDER_WIDTH)
                        .rounded_full()
                        .group_hover(group.clone(), move |style| style.bg(accent))
                        .group_active(group, move |style| style.bg(accent)),
                ),
        )
    }

    /// Brings a hidden sidebar back. It stands beside the window's buttons, where the sidebar's
    /// own button to hide it was.
    fn render_show_sidebar_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.sidebar_hidden.then(|| {
            div()
                .debug_selector(|| "show-agents-sidebar".into())
                .flex_none()
                .child(
                    IconButton::new("show-agents-sidebar", IconName::ThreadsSidebarLeftClosed)
                        .icon_size(IconSize::Small)
                        .when(self.hidden_sidebar_wants_attention, |this| {
                            this.indicator(Indicator::dot().color(Color::Accent))
                        })
                        .tooltip(Tooltip::for_action_title("Show Sidebar", &ToggleSidebar))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_sidebar(&ToggleSidebar, window, cx)
                        })),
                )
                .into_any_element()
        })
    }

    fn render_harness_button(&self, harness: Harness, cx: &mut Context<Self>) -> AnyElement {
        let selected = harness == self.selected_harness;
        let missing = self.harnesses_detected && !self.is_installed(harness);
        let color = if selected {
            Color::Default
        } else {
            Color::Muted
        };
        div()
            .debug_selector(move || format!("harness-pill-{}", harness.program()))
            .when(missing, |this| this.opacity(0.45))
            .child(
                Button::new(
                    SharedString::from(format!("harness-{}", harness.program())),
                    harness.name(),
                )
                .style(ButtonStyle::Subtle)
                .size(ButtonSize::Medium)
                .label_size(LabelSize::Small)
                .color(color)
                .start_icon(
                    Icon::new(harness.icon())
                        .size(IconSize::XSmall)
                        .color(color),
                )
                .toggle_state(selected)
                .selected_style(ButtonStyle::Filled)
                .selected_label_color(Color::Default)
                .tab_index(0isize)
                .when(missing, |this| {
                    this.tooltip(Tooltip::text(format!(
                        "{} is not installed. Install it with: {}",
                        harness.name(),
                        harness.install_hint()
                    )))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.select_harness(harness, cx))),
            )
            .into_any_element()
    }

    fn render_start_model_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let harness = self.selected_harness;
        let catalog = self.model_catalogs.get(&harness);
        let label = self.start_model_label(harness, catalog);
        let option = self.start_model_option(harness, catalog);
        let current = option.current.clone();
        let weak_this = cx.weak_entity();
        let builder = Self::start_model_menu_builder(weak_this.clone(), harness, option, current);
        let open_weak_this = weak_this;
        div()
            .debug_selector(|| "start-page-model-picker".into())
            .child(
                PopoverMenu::new("start-page-model-menu")
                    .with_handle(self.model_menu.clone())
                    .anchor(Anchor::TopLeft)
                    .on_open(Rc::new(move |_window, cx| {
                        let weak_this = open_weak_this.clone();
                        cx.defer(move |cx| {
                            weak_this
                                .update(cx, |this, cx| this.ensure_model_catalog(cx))
                                .ok();
                        });
                    }))
                    .menu(move |window, cx| builder(window, cx))
                    .trigger_with_tooltip(
                        Button::new("start-page-model-picker-trigger", label)
                            .style(ButtonStyle::Subtle)
                            .size(ButtonSize::Compact)
                            .label_size(LabelSize::Small)
                            .truncate(true)
                            .tab_index(0isize)
                            .end_icon(
                                Icon::new(IconName::ChevronDown)
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted),
                            ),
                        Tooltip::text("Model"),
                    ),
            )
    }

    fn render_folder_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let label: SharedString = self
            .selected_folder
            .as_deref()
            .map(folder_name)
            .unwrap_or_else(|| "Choose a folder…".into());
        let full_path: SharedString = self
            .selected_folder
            .as_ref()
            .map(|folder| folder.to_string_lossy().to_string().into())
            .unwrap_or_else(|| "The folder the agent works in".into());
        let folders = self.folders.clone();
        let selected = self.selected_folder.clone();
        let this = cx.weak_entity();
        PopoverMenu::new("agent-folder-menu")
            .with_handle(self.folder_menu.clone())
            .anchor(Anchor::TopLeft)
            .trigger_with_tooltip(
                Button::new("agent-folder", label)
                    .style(ButtonStyle::Subtle)
                    .tab_index(0isize)
                    .label_size(LabelSize::Small)
                    .start_icon(
                        Icon::new(IconName::Folder)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    ),
                Tooltip::text(full_path),
            )
            .menu(move |window, cx| {
                let this = this.clone();
                let folders = folders.clone();
                let selected = selected.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    for folder in folders {
                        let this = this.clone();
                        let is_selected = selected.as_ref() == Some(&folder);
                        menu = menu.toggleable_entry(
                            folder.to_string_lossy().to_string(),
                            is_selected,
                            IconPosition::Start,
                            None,
                            move |_, cx| {
                                let folder = folder.clone();
                                this.update(cx, |this, cx| this.select_folder(folder, cx))
                                    .ok();
                            },
                        );
                    }
                    menu.separator()
                        .entry("Choose Folder…", None, move |_, cx| {
                            this.update(cx, |this, cx| this.pick_folder(cx)).ok();
                        })
                }))
            })
    }

    fn render_checkout_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let label: SharedString = match self.checkout_mode {
            CheckoutMode::Local => "Local".into(),
            CheckoutMode::NewWorktree => "New worktree".into(),
            CheckoutMode::ExistingWorktree => self
                .selected_worktree
                .as_ref()
                .and_then(|path| {
                    self.checkouts
                        .worktrees
                        .iter()
                        .find(|worktree| &worktree.path == path)
                })
                .and_then(|worktree| worktree.branch.clone())
                .map(SharedString::from)
                .unwrap_or_else(|| "Worktree".into()),
        };
        let mode = self.checkout_mode;
        let worktrees = self.checkouts.worktrees.clone();
        let selected_worktree = self.selected_worktree.clone();
        let this = cx.weak_entity();
        PopoverMenu::new("agent-checkout-menu")
            .with_handle(self.checkout_menu.clone())
            .anchor(Anchor::TopLeft)
            .trigger_with_tooltip(
                Button::new("agent-checkout", label)
                    .style(ButtonStyle::Subtle)
                    .tab_index(0isize)
                    .label_size(LabelSize::Small)
                    .start_icon(
                        Icon::new(IconName::GitBranch)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    ),
                Tooltip::text("Where the agent works"),
            )
            .menu(move |window, cx| {
                let this = this.clone();
                let worktrees = worktrees.clone();
                let selected_worktree = selected_worktree.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, _| {
                    let choice = |mode: CheckoutMode, worktree: Option<PathBuf>| {
                        let this = this.clone();
                        move |window: &mut Window, cx: &mut App| {
                            let worktree = worktree.clone();
                            this.update(cx, |this, cx| {
                                this.set_checkout_mode(mode, worktree, window, cx)
                            })
                            .ok();
                        }
                    };
                    let mut menu = menu
                        .toggleable_entry(
                            "Work in the folder",
                            mode == CheckoutMode::Local,
                            IconPosition::Start,
                            None,
                            choice(CheckoutMode::Local, None),
                        )
                        .toggleable_entry(
                            "New worktree",
                            mode == CheckoutMode::NewWorktree,
                            IconPosition::Start,
                            None,
                            choice(CheckoutMode::NewWorktree, None),
                        );
                    if !worktrees.is_empty() {
                        menu = menu.header("Existing worktrees");
                        for worktree in worktrees {
                            let is_selected = mode == CheckoutMode::ExistingWorktree
                                && selected_worktree.as_ref() == Some(&worktree.path);
                            menu = menu.toggleable_entry(
                                worktree_label(&worktree),
                                is_selected,
                                IconPosition::Start,
                                None,
                                choice(CheckoutMode::ExistingWorktree, Some(worktree.path)),
                            );
                        }
                    }
                    menu
                }))
            })
    }

    fn render_composer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let harness_buttons = Harness::ALL
            .iter()
            .map(|harness| self.render_harness_button(*harness, cx))
            .collect::<Vec<_>>();
        let missing_harness = (self.harnesses_detected
            && !self.is_installed(self.selected_harness))
        .then(|| missing_harness_message(self.selected_harness));
        let is_repository = self.checkouts.is_repository;
        let model_picker = self.render_start_model_picker(cx).into_any_element();
        let folder_chip = self.render_folder_chip(cx).into_any_element();
        let checkout_chip = is_repository.then(|| self.render_checkout_chip(cx).into_any_element());
        let worktree_form = self
            .worktree_form
            .clone()
            .filter(|_| self.checkout_mode == CheckoutMode::NewWorktree);
        let local_base = self
            .failed_fetch
            .as_ref()
            .and_then(NewWorktreeRequest::remote_to_fetch)
            .map(|remote| remote.display_name());
        let starting = self.starting || self.start_when_detected;
        let prompt_focus_handle = self
            .prompt_editor
            .focus_handle(cx)
            .tab_index(0)
            .tab_stop(true);

        let card = composer_card(cx)
            .child(
                div()
                    .key_context("AgentPrompt")
                    .track_focus(&prompt_focus_handle)
                    .px_4()
                    .pt_3p5()
                    .pb_2()
                    .child(text_field(&self.prompt_editor, AgentText::Body, cx)),
            )
            .child(
                h_flex()
                    .px_2()
                    .pb_2()
                    .gap_2()
                    .items_end()
                    .justify_between()
                    .child(h_flex().flex_wrap().gap_1().children(harness_buttons))
                    .child(
                        div().debug_selector(|| "start-agent-session".into()).child(
                            Button::new(
                                "start-agent-session",
                                if starting { "Starting…" } else { "Start" },
                            )
                            .style(ButtonStyle::Filled)
                            .size(ButtonSize::Medium)
                            .disabled(starting)
                            .tab_index(0isize)
                            .key_binding(KeyBinding::for_action_in(
                                &StartSession,
                                &self.focus_handle,
                                cx,
                            ))
                            .on_click(cx.listener(
                                |this, _, window, cx| this.start_session(&StartSession, window, cx),
                            )),
                        ),
                    ),
            );

        let location = h_flex()
            .w_full()
            .px_1()
            .gap_1()
            .child(model_picker)
            .child(
                div()
                    .debug_selector(|| "agent-folder".into())
                    .child(folder_chip),
            )
            .children(
                checkout_chip
                    .map(|chip| div().debug_selector(|| "agent-checkout".into()).child(chip)),
            );
        let worktree_card = worktree_form.map(|form| {
            composer_card(cx)
                .debug_selector(|| "agent-new-worktree".into())
                .id("agent-new-worktree")
                .px_4()
                .py_3()
                .gap_2()
                .child(
                    h_flex()
                        .gap_1p5()
                        .child(
                            Icon::new(IconName::GitWorktree)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .child(Label::new("New Worktree").size(LabelSize::Small)),
                )
                .child(form)
        });

        v_flex()
            .id("agent-composer")
            .on_action(|_: &menu::SelectNext, window, cx| window.focus_next(cx))
            .on_action(|_: &menu::SelectPrevious, window, cx| window.focus_prev(cx))
            .size_full()
            .overflow_y_scroll()
            .items_center()
            .justify_center()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(1040.))
                    .px_6()
                    .pb(px(SESSION_HEADER_HEIGHT * 2.))
                    .gap_3()
                    .child(
                        div()
                            .px_1()
                            .pb_1()
                            .child(Headline::new("New session").size(HeadlineSize::Medium)),
                    )
                    .child(card)
                    .child(location)
                    .children(worktree_card)
                    .when_some(missing_harness, |this, warning| {
                        this.child(
                            h_flex()
                                .debug_selector(|| "missing-harness".into())
                                .px_1()
                                .gap_2()
                                .child(
                                    Icon::new(IconName::Warning)
                                        .size(IconSize::Small)
                                        .color(Color::Warning),
                                )
                                .child(
                                    Label::new(warning)
                                        .size(LabelSize::Small)
                                        .color(Color::Warning),
                                ),
                        )
                    })
                    .when_some(self.error.clone(), |this, error| {
                        this.child(
                            h_flex()
                                .px_1()
                                .gap_2()
                                .child(
                                    Icon::new(IconName::XCircle)
                                        .size(IconSize::Small)
                                        .color(Color::Error),
                                )
                                .child(div().min_w_0().child(
                                    Label::new(error).size(LabelSize::Small).color(Color::Error),
                                ))
                                .children(local_base.map(|branch| {
                                    div()
                                        .flex_none()
                                        .debug_selector(|| "use-local-base".into())
                                        .child(
                                            Button::new(
                                                "use-local-base",
                                                format!("Use local {branch}"),
                                            )
                                            .style(ButtonStyle::Outlined)
                                            .label_size(LabelSize::Small)
                                            .on_click(
                                                cx.listener(|this, _, window, cx| {
                                                    this.start_session_with(
                                                        BaseFetch::UseLocal,
                                                        window,
                                                        cx,
                                                    )
                                                }),
                                            ),
                                        )
                                })),
                        )
                    }),
            )
    }

    fn render_session(
        &self,
        session: &AgentSession,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let show_sidebar_button = self.render_show_sidebar_button(cx);
        let editor_background = cx.theme().colors().editor_background;
        let thread = session.thread.read(cx);
        let subtitle = session_subtitle(session);
        let changed_files = thread.changed_file_count();
        let view = session.view.read(cx);
        let review_open = view.review_open;
        let metrics = IslandMetrics::current(cx);
        let review_width = view
            .review_panel()
            .is_some()
            .then(|| inspector::panel_width(window.viewport_size().width) + metrics.column_gap);
        let hairline = ToolbarWidgetColors::on_frame(cx).hairline;
        let buttons = h_flex()
            .flex_none()
            .gap_1()
            .child(
                div().debug_selector(|| "toggle-review".into()).child(
                    Button::new(
                        "toggle-review",
                        if changed_files == 0 {
                            "Review".to_string()
                        } else {
                            format!("Review · {changed_files}")
                        },
                    )
                    .style(ButtonStyle::Subtle)
                    .label_size(LabelSize::Small)
                    .toggle_state(review_open)
                    .start_icon(Icon::new(IconName::FileDiff).size(IconSize::Small))
                    .tooltip(Tooltip::for_action_title("Review Changes", &ToggleReview))
                    .on_click({
                        let view = session.view.downgrade();
                        move |_, window, cx| {
                            view.update(cx, |view, cx| {
                                view.toggle_review(&ToggleReview, window, cx)
                            })
                            .ok();
                        }
                    }),
                ),
            )
            .child(
                div()
                    .debug_selector(|| "browse-session-files".into())
                    .child(
                        IconButton::new("browse-session-files", IconName::FolderOpen)
                            .icon_size(IconSize::Small)
                            .tooltip(Tooltip::text("Browse Files"))
                            .on_click({
                                let view = session.view.downgrade();
                                move |_, window, cx| {
                                    view.update(cx, |view, cx| view.browse_files(window, cx))
                                        .ok();
                                }
                            }),
                    ),
            )
            .child(
                div().debug_selector(|| "open-session-folder".into()).child(
                    IconButton::new("open-session-folder", IconName::ArrowUpRight)
                        .icon_size(IconSize::Small)
                        .tooltip(Tooltip::for_action_title(
                            "Open in Editor",
                            &OpenSessionFolder,
                        ))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_session_folder(&OpenSessionFolder, window, cx)
                        })),
                ),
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
            );
        let (header_buttons, inspector_strip) = match review_width {
            Some(width) => (
                None,
                Some(
                    title_strip(window, cx)
                        .h_full()
                        .w(width)
                        .justify_end()
                        .border_b_1()
                        .border_color(gpui::transparent_black())
                        .child(buttons),
                ),
            ),
            None => (Some(buttons), None),
        };

        div()
            .relative()
            .size_full()
            // Not cached: a cached view draws all views in it again with it, and this one only
            // places the transcript, the composer and the inspector, which are cached.
            // Painted before the header, whose glass blurs the timeline under it.
            .child(div().size_full().child(session.view.clone()))
            .child(
                div()
                    .absolute()
                    .top(ISLAND_EDGE_WIDTH)
                    .left(ISLAND_EDGE_WIDTH)
                    .right(ISLAND_EDGE_WIDTH)
                    .h(px(SESSION_HEADER_HEIGHT) - ISLAND_EDGE_WIDTH)
                    .flex()
                    .child(
                        h_flex()
                            .debug_selector(|| "agents-session-header".into())
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .rounded_t(metrics.corner_radius - ISLAND_EDGE_WIDTH)
                            .bar_surface(editor_background, cx)
                            .border_b_1()
                            .border_color(hairline)
                            .child(
                                title_strip(window, cx)
                                    .size_full()
                                    .pl(if self.sidebar_hidden {
                                        window_controls_inset(window, cx)
                                    } else {
                                        px(12.)
                                    })
                                    .gap_2()
                                    .children(show_sidebar_button)
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_2()
                                            .child(Label::new(thread.title.clone()).truncate())
                                            .child(
                                                Label::new(subtitle)
                                                    .size(LabelSize::Small)
                                                    .color(Color::Muted)
                                                    .truncate(),
                                            ),
                                    )
                                    .children(header_buttons),
                            ),
                    )
                    .children(inspector_strip),
            )
    }
}

struct NewAgentSession {
    harness: Harness,
    project: PathBuf,
    directory: PathBuf,
    branch: Option<SharedString>,
    is_linked_worktree: bool,
    thread: Entity<AgentThread>,
}

struct ResolvedCheckout {
    directory: PathBuf,
    branch: Option<SharedString>,
    is_linked_worktree: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BaseFetch {
    FromRemote,
    UseLocal,
}

#[derive(Debug)]
struct BaseFetchFailed(String);

impl std::fmt::Display for BaseFetchFailed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "git fetch failed for {}", self.0)
    }
}

/// The branch checked out in `folder`. A folder outside git, or a repository
/// git cannot read, still starts a session; it just shows no branch.
async fn local_branch(
    fs: &dyn Fs,
    folder: &Path,
    git_binary: Option<&Path>,
) -> Option<SharedString> {
    let repository = worktree::repository_for_folder(fs, folder, git_binary)
        .await
        .log_err()??;
    let work_directory = fs
        .canonicalize(&repository.work_directory)
        .await
        .log_err()?;
    worktree::list_worktrees(repository.repository.as_ref())
        .await
        .log_err()?
        .into_iter()
        .find(|worktree| worktree.path == work_directory)?
        .branch
        .map(Into::into)
}

async fn resolve_checkout(
    fs: &dyn Fs,
    folder: &Path,
    checkout: CheckoutChoice,
    git_binary: Option<&Path>,
    base_fetch: BaseFetch,
    cx: &mut AsyncApp,
) -> anyhow::Result<ResolvedCheckout> {
    let repository = async || {
        worktree::repository_for_folder(fs, folder, git_binary)
            .await?
            .ok_or_else(|| anyhow::anyhow!("{} is not in a git repository", folder.display()))
    };
    match checkout {
        CheckoutChoice::Local => Ok(ResolvedCheckout {
            directory: folder.to_path_buf(),
            branch: local_branch(fs, folder, git_binary).await,
            is_linked_worktree: false,
        }),
        CheckoutChoice::NewWorktree(request) => {
            // The session keeps the folder's place inside the repository when the
            // form's repository is the folder's; a repository chosen apart from the
            // folder starts the session at the worktree's root.
            let folder_repository = worktree::repository_for_folder(fs, folder, git_binary)
                .await
                .log_err()
                .flatten()
                .filter(|found| {
                    folder.starts_with(&request.repository)
                        || found.work_directory == request.repository
                });
            let repository = match folder_repository {
                Some(repository) => repository,
                None => {
                    let mut repository =
                        worktree::repository_for_folder(fs, &request.repository, git_binary)
                            .await?
                            .ok_or_else(|| {
                                anyhow::anyhow!(
                                    "{} is not in a git repository",
                                    request.repository.display()
                                )
                            })?;
                    repository.relative_folder = PathBuf::new();
                    repository
                }
            };
            repository.repository.set_trusted(true);
            let request = match request.remote_to_fetch() {
                Some(remote) => {
                    if base_fetch == BaseFetch::FromRemote {
                        worktree::fetch_remote(repository.repository.as_ref(), remote, cx)
                            .await
                            .with_context(|| BaseFetchFailed(remote.display_name()))?;
                    }
                    let branches = repository.repository.branches().await?;
                    request.with_fresh_base(&branches.branches)
                }
                None => request,
            };
            let worktree =
                worktree::create_worktree_or_roll_back(fs, &repository, &request).await?;
            Ok(ResolvedCheckout {
                directory: worktree::present_session_directory(fs, &repository, &worktree).await,
                branch: Some(request.branch_name().to_string().into()),
                is_linked_worktree: true,
            })
        }
        CheckoutChoice::ExistingWorktree { path } => {
            let repository = repository().await?;
            let worktrees =
                worktree::list_present_worktrees(fs, repository.repository.as_ref()).await?;
            let entry = worktrees
                .into_iter()
                .find(|worktree| worktree.path == path)
                .ok_or_else(|| anyhow::anyhow!("{} is no longer a worktree", path.display()))?;
            Ok(ResolvedCheckout {
                directory: worktree::present_session_directory(fs, &repository, &entry.path).await,
                branch: entry.branch.map(Into::into),
                is_linked_worktree: !entry.is_main,
            })
        }
    }
}

impl AgentsWindow {
    /// The active session, or the page that starts one.
    fn render_content(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(session) = self.active_session() {
            return self.render_session(session, window, cx).into_any_element();
        }
        let show_sidebar = self.render_show_sidebar_button(cx).map(|button| {
            title_strip(window, cx)
                .absolute()
                .top_0()
                .left_0()
                .pl(window_controls_inset(window, cx))
                .child(button)
        });
        let start_page = div()
            .relative()
            .size_full()
            .child(self.render_composer(cx))
            .children(show_sidebar);
        ui::island(start_page, cx).into_any_element()
    }
}

/// The area beside the sidebar. A view of its own, so that the sidebar's spinners redraw only
/// the sidebar.
struct AgentsContent {
    agents_window: WeakEntity<AgentsWindow>,
    _redraw_with_window: Subscription,
    #[cfg(test)]
    render_count: usize,
}

impl AgentsContent {
    fn new(agents_window: &Entity<AgentsWindow>, cx: &mut Context<Self>) -> Self {
        Self {
            agents_window: agents_window.downgrade(),
            _redraw_with_window: cx.observe(agents_window, |_, _, cx| cx.notify()),
            #[cfg(test)]
            render_count: 0,
        }
    }
}

impl Render for AgentsContent {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.render_count += 1;
        }
        match self.agents_window.upgrade() {
            Some(agents_window) => {
                agents_window.update(cx, |this, cx| this.render_content(window, cx))
            }
            None => Empty.into_any_element(),
        }
    }
}

impl Render for AgentsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ui_font = theme_settings::setup_ui_font(window, cx);
        platform_title_bar::center_traffic_lights(
            platform_title_bar::title_bar_extent(window, cx),
            &mut self.traffic_light_y,
            window,
        );
        let metrics = IslandMetrics::current(cx);
        self.sidebar_presence.sync(
            !self.sidebar_hidden,
            SurfaceMotion::side_panel(PanelEdge::Left),
            cx,
        );
        let sidebar = self
            .sidebar_presence
            .is_mounted()
            .then(|| self.render_sidebar(window, cx).into_any_element());
        let drag_area = self
            .render_titlebar_drag_area(window, cx)
            .into_any_element();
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
            .on_action(cx.listener(Self::retry_session))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::focus_session_filter))
            .on_action(cx.listener(Self::toggle_session_switcher))
            .on_action(cx.listener(Self::toggle_review))
            .on_action(cx.listener(Self::stop_turn))
            .on_action(cx.listener(|this, _: &ToggleAgentsWindow, window, cx| {
                this.show_code_window(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &NextSession, window, cx| this.step_session(1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &PreviousSession, window, cx| {
                this.step_session(-1, window, cx)
            }))
            .on_drag_move(cx.listener(Self::drag_sidebar_edge))
            .relative()
            .size_full()
            .px(metrics.column_gap)
            .py(metrics.gap)
            .gap(metrics.column_gap)
            .bg(colors.background)
            .text_color(colors.text)
            .font(ui_font)
            .child(ui::frame_image_layer(Corners::default()))
            // Painted first so the header's buttons sit above it and get the
            // clicks.
            .child(drag_area)
            .children(sidebar)
            .child(
                div()
                    .debug_selector(|| "agents-window-content".into())
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        AnyView::from(self.content.clone())
                            .cached(StyleRefinement::default().size_full()),
                    ),
            )
            .children(self.session_switcher.as_ref().map(|open| {
                deferred(
                    div()
                        .absolute()
                        .inset_0()
                        .size_full()
                        .child(open.switcher.clone()),
                )
                .with_priority(1)
            }))
    }
}

/// The part of the window's title bar that lies over an island. It is laid out so that its
/// contents are level with the window's buttons and end where the editor's title bar does, and
/// they dim with the window like the editor's.
fn title_strip(window: &Window, cx: &App) -> Div {
    let gap = IslandMetrics::current(cx).gap;
    h_flex()
        .flex_none()
        .h(platform_title_bar::title_bar_extent(window, cx) - gap)
        .pb(gap)
        .pr_2()
        .gap_1()
        .opacity(ui::frame_content_opacity(window.is_window_active()))
}

/// Where the contents of the window's leftmost island start, to keep clear of the window's
/// buttons.
fn window_controls_inset(window: &Window, cx: &App) -> Pixels {
    let hides_controls = window.is_fullscreen() || window.is_simple_fullscreen();
    match PlatformStyle::platform() {
        PlatformStyle::Mac if !hides_controls => {
            px(TRAFFIC_LIGHT_PADDING) - IslandMetrics::current(cx).column_gap
        }
        PlatformStyle::Mac | PlatformStyle::Linux | PlatformStyle::Windows => px(8.),
    }
}

fn session_worktree(directory: &Path, branch: Option<&SharedString>) -> SessionWorktree {
    let name = folder_name(directory);
    SessionWorktree {
        branch: branch.filter(|branch| **branch != name).cloned(),
        full_path: directory.to_string_lossy().into_owned().into(),
        name,
    }
}

fn missing_harness_message(harness: Harness) -> SharedString {
    format!(
        "{} was not found on PATH. Install it with: {}",
        harness.name(),
        harness.install_hint()
    )
    .into()
}

fn session_subtitle(session: &AgentSession) -> String {
    let mut parts = vec![folder_name(&session.project).to_string()];
    if let Some(branch) = &session.branch {
        parts.push(branch.to_string());
    }
    parts.join(" · ")
}

/// The glass card both composers are drawn on — the new session page's and a session's — and
/// the other cards that float with them.
pub(crate) fn composer_card(cx: &App) -> Div {
    v_flex().w_full().composer_surface(cx)
}

/// The message a failed session starts again with: its first one, as long as the agent never
/// answered it, since a session that got further has a history a new agent would not know.
fn unanswered_prompt(entries: &[thread::ThreadEntry]) -> Option<String> {
    use thread::ThreadEntry;
    let answered = entries.iter().any(|entry| {
        matches!(
            entry,
            ThreadEntry::Assistant { .. }
                | ThreadEntry::Thought { .. }
                | ThreadEntry::Tool(_)
                | ThreadEntry::Subagent(_)
                | ThreadEntry::TurnEnd(_)
        )
    });
    if answered {
        return None;
    }
    entries.iter().find_map(|entry| match entry {
        ThreadEntry::User { text } => Some(text.to_string()),
        _ => None,
    })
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

#[cfg(test)]
mod tests;

#[cfg(test)]
mod window_swap_tests;
#[cfg(test)]
mod worktree_scenario_tests;
