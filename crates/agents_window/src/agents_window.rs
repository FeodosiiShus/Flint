mod acp;
mod harness;
mod inspector;
mod open_in_editor;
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
use db::kvp::KeyValueStore;
use editor::{Editor, EditorEvent};
use fs::Fs;
use git_ui_core::worktree_dialog::{
    NewWorktreeForm, NewWorktreeFormEvent, NewWorktreePrefill, NewWorktreeRequest,
    WorktreeFormRepository, recent_repositories,
};
use gpui::{
    Anchor, Animation, AnimationExt as _, AnyElement, AnyView, AnyWindowHandle, App,
    AppContext as _, AsyncApp, BorrowAppContext as _, Context, Corners, Entity, EventEmitter,
    FocusHandle, Focusable, Global, KeyContext, PathPromptOptions, Pixels, PromptLevel, Render,
    SharedString, StyleRefinement, Subscription, Task, TitlebarOptions, WeakEntity, Window,
    WindowBounds, WindowControlArea, WindowHandle, WindowId, WindowOptions, actions,
    ease_out_quint, point, px, size,
};
use picker::Picker;
use settings::Settings as _;
use theme::ActiveTheme as _;
use ui::{
    ActivityIndicator, ActivityIndicatorKind, CloseButton, CloseButtonSize, ContextMenu,
    GLASS_MOTION_LONG, GLASS_RADIUS_MEDIUM, GLASS_RADIUS_SMALL, IslandMetrics, KeyBinding,
    PopoverMenu, PopoverMenuHandle, ToolbarWidgetColors, Tooltip, glass_motion_duration,
    prelude::*,
};
use util::ResultExt as _;
use workspace::{
    AgentActivity, AgentActivityId, AppState, MultiWorkspace, OpenOptions, Workspace,
    notifications::DetachAndPromptErr as _,
};

pub use zed_actions::agents_window::{OpenAgentsWindow, ToggleAgentsWindow};

use acp::{AgentCommand, AgentLauncher, AgentProcesses, ProcessLauncher};
use harness::Harness;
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
    ]
);

const SIDEBAR_WIDTH: f32 = 260.;
const TITLEBAR_HEIGHT: f32 = 38.;
/// The session's title bar, which floats over the top of its timeline.
const SESSION_HEADER_HEIGHT: f32 = TITLEBAR_HEIGHT + 10.;
const ISLAND_EDGE_WIDTH: Pixels = px(1.);
const SESSION_ROW_HEIGHT: f32 = 32.;
/// How often timers of working agents update.
const CLOCK_TICK: Duration = Duration::from_secs(1);
const DEFAULT_MODEL_LABEL: &str = "Default";
const DEFAULT_MODEL_VALUE: &str = "";
const LAST_HARNESS_KEY: &str = "agents_window_last_harness";
const LAST_MODEL_KEY_PREFIX: &str = "agents_window_last_model_";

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
                traffic_light_position: Some(point(px(14.), px(13.))),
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
    project: PathBuf,
    directory: PathBuf,
    branch: Option<SharedString>,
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

fn remember(key: String, value: String, cx: &App) {
    let store = KeyValueStore::global(cx);
    db::write_and_log(cx, move || async move { store.write_kvp(key, value).await });
}

fn forget(key: String, cx: &App) {
    let store = KeyValueStore::global(cx);
    db::write_and_log(cx, move || async move { store.delete_kvp(key).await });
}

pub struct AgentsWindow {
    app_state: Arc<AppState>,
    services: AgentsServices,
    usage: Entity<UsageMonitor>,
    focus_handle: FocusHandle,
    sessions: Vec<AgentSession>,
    active_session: Option<SessionId>,
    next_session_id: SessionId,
    folders: Vec<PathBuf>,
    selected_folder: Option<PathBuf>,
    checkouts: FolderCheckouts,
    checkouts_folder: Option<PathBuf>,
    /// How to start each harness, or `None` when it is not installed.
    installed: Vec<(Harness, Option<AgentCommand>)>,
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
        // A harness installed while the window was open is picked up when the
        // user comes back to it.
        let subscriptions = vec![
            cx.subscribe(&prompt_editor, |this, _, event: &EditorEvent, cx| {
                if matches!(event, EditorEvent::BufferEdited) {
                    this.paint_prompt_keywords(cx);
                }
            }),
            cx.observe(&usage, |_, _, cx| cx.notify()),
            cx.observe_global::<AgentActivity>(|_, cx| cx.notify()),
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

        let mut this = Self {
            app_state,
            services,
            usage,
            focus_handle: cx.focus_handle(),
            sessions: Vec::new(),
            active_session: None,
            next_session_id: 0,
            folders: Vec::new(),
            selected_folder: None,
            checkouts: FolderCheckouts::default(),
            checkouts_folder: None,
            installed: Harness::ALL
                .iter()
                .map(|harness| (*harness, None))
                .collect(),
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
            this.update(cx, |this, cx| {
                let installed_changed = this.installed != installed;
                this.installed = installed;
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
            })
            .ok();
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

    /// Sessions in the order the sidebar lists them: grouped by project, the
    /// project with the newest session first.
    fn sessions_in_sidebar_order(&self) -> Vec<&AgentSession> {
        let mut projects: Vec<&Path> = Vec::new();
        for session in &self.sessions {
            if !projects.contains(&session.project.as_path()) {
                projects.push(&session.project);
            }
        }
        projects
            .into_iter()
            .flat_map(|project| {
                self.sessions
                    .iter()
                    .filter(move |session| session.project == project)
            })
            .collect()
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
        }
        self.active_session = id;
        let focus_handle = self.focus_handle(cx);
        window.focus(&focus_handle, cx);
        cx.notify();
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
        let Some(session) = self.active_session() else {
            return;
        };
        let id = session.id;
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
        let order = self
            .sessions_in_sidebar_order()
            .into_iter()
            .map(|session| session.id)
            .collect::<Vec<_>>();
        let Some(index) = self.sessions.iter().position(|session| session.id == id) else {
            return;
        };
        let session = self.sessions.remove(index);
        let activity_id = session.activity_id;
        cx.update_default_global::<AgentActivity, _>(|activity, _| {
            activity.remove_session(activity_id)
        });
        if self.active_session == Some(id) {
            let position = order
                .iter()
                .position(|candidate| *candidate == id)
                .unwrap_or_default();
            let remaining = order
                .into_iter()
                .filter(|candidate| *candidate != id)
                .collect::<Vec<_>>();
            let next = remaining
                .get(position)
                .or_else(|| remaining.last())
                .copied();
            self.activate_session(next, window, cx);
        }
        self.watch_usage_of_live_sessions(cx);
        cx.notify();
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
                if let ThreadEvent::SpawnSession { prompt, title } = event {
                    this.spawn_session(id, prompt.clone(), title.clone(), window, cx);
                    return;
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
                cx.notify();
            }),
            cx.observe(&thread, move |this, _, cx| {
                this.note_session_model(id, cx);
                cx.notify();
            }),
            cx.observe(&view, |_, _, cx| cx.notify()),
        ];
        self.sessions.insert(
            0,
            AgentSession {
                id,
                activity_id,
                harness,
                project: new_session.project,
                directory: new_session.directory,
                branch: new_session.branch,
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
        let project = session.project.clone();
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
        if !matches!(thread.status, ThreadStatus::Failed(_)) {
            return;
        }
        let failed = session.id;
        let harness = session.harness;
        let project = session.project.clone();
        let directory = session.directory.clone();
        let branch = session.branch.clone();
        let is_linked_worktree = session.view.read(cx).is_linked_worktree();
        let command = thread.agent_command().clone();
        let prompt = unanswered_prompt(&thread.entries);
        let model = session.model.clone();
        let thread = self.start_thread(
            StartOptions {
                harness,
                command,
                directory: directory.clone(),
                model,
                client_version: release_channel::AppVersion::global(cx).to_string(),
            },
            prompt,
            cx,
        );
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
        self.remove_session(failed, window, cx);
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        for session in &self.sessions {
            if thread_view::needs_ticks(session.thread.read(cx)) {
                session.view.update(cx, |_, cx| cx.notify());
            }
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

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows = Vec::new();
        let mut current_project: Option<&Path> = None;
        for session in self.sessions_in_sidebar_order() {
            if current_project != Some(session.project.as_path()) {
                current_project = Some(&session.project);
                rows.push(render_project_header(&session.project));
            }
            rows.push(self.render_session_row(session, cx));
        }
        let content = v_flex()
            .size_full()
            .uncovered_surface(cx)
            .child(div().h(px(TITLEBAR_HEIGHT)).flex_none())
            .child(
                h_flex()
                    .px_3()
                    .pb_2()
                    .justify_between()
                    .child(
                        Label::new("Agents")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .child(
                        IconButton::new("new-agent-session", IconName::Plus)
                            .icon_size(IconSize::Small)
                            .tooltip(Tooltip::for_action_title("New Session", &NewSession))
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
                    .px_2()
                    .pb_2()
                    .gap_px()
                    .when(self.sessions.is_empty(), |this| {
                        this.child(
                            div().px_2().py_4().child(
                                Label::new("Sessions you start appear here.")
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                        )
                    })
                    .children(rows),
            );
        div()
            .debug_selector(|| "agents-window-sidebar".into())
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .child(ui::island(content, cx))
    }

    fn render_session_row(&self, session: &AgentSession, cx: &mut Context<Self>) -> AnyElement {
        let fills = ToolbarWidgetColors::on_frame(cx);
        let focus_color = cx.theme().colors().border_focused;
        let id = session.id;
        let activity_id = session.activity_id;
        let (title, status) = {
            let thread = session.thread.read(cx);
            (thread.title.clone(), thread.status.clone())
        };
        let selected = self.active_session == Some(id);
        let row = h_flex()
            .id(("agent-session", id))
            .debug_selector(move || format!("agent-session-row-{id}"))
            .tab_index(0)
            .h(px(SESSION_ROW_HEIGHT))
            .px_2()
            .gap_2()
            .rounded(GLASS_RADIUS_MEDIUM)
            .border_1()
            .border_color(if selected {
                fills.hairline
            } else {
                gpui::transparent_black()
            })
            .cursor_pointer()
            .when(selected, |row| row.bg(fills.open))
            .when(!selected, |row| {
                row.hover(move |style| style.bg(fills.hover))
            })
            .active(move |style| style.bg(fills.open))
            .focus_visible(move |style| style.border_color(focus_color))
            .child(render_status(id, activity_id, &status, cx))
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(title)
                        .size(LabelSize::Small)
                        .color(if selected {
                            Color::Default
                        } else {
                            Color::Muted
                        })
                        .truncate(),
                ),
            )
            .on_click(
                cx.listener(move |this, _, window, cx| this.activate_session(Some(id), window, cx)),
            );
        let appear = glass_motion_duration(GLASS_MOTION_LONG, cx.reduce_motion());
        if appear.is_zero() {
            return row.into_any_element();
        }
        row.with_animation(
            ("agent-session-appear", id),
            Animation::new(appear).with_easing(ease_out_quint()),
            |element, delta| element.opacity(delta),
        )
        .into_any_element()
    }

    fn render_harness_pill(&self, harness: Harness, cx: &mut Context<Self>) -> AnyElement {
        let fills = ToolbarWidgetColors::on_frame(cx);
        let selected = harness == self.selected_harness;
        let installed = self.is_installed(harness);
        let color = if selected {
            Color::Default
        } else {
            Color::Muted
        };
        h_flex()
            .id(SharedString::from(format!("harness-{}", harness.program())))
            .debug_selector(|| format!("harness-pill-{}", harness.program()))
            .h(px(26.))
            .px_2p5()
            .gap_1p5()
            .rounded(GLASS_RADIUS_SMALL)
            .border_1()
            .cursor_pointer()
            .border_color(if selected {
                fills.hairline
            } else {
                gpui::transparent_black()
            })
            .when(selected, |this| this.bg(fills.open))
            .when(!selected, |this| {
                this.hover(move |style| style.bg(fills.hover))
            })
            .when(!installed, |this| {
                this.opacity(0.45).tooltip(Tooltip::text(format!(
                    "{} is not installed. Install it with: {}",
                    harness.name(),
                    harness.install_hint()
                )))
            })
            .child(
                Icon::new(harness.icon())
                    .size(IconSize::XSmall)
                    .color(color),
            )
            .child(
                Label::new(harness.name())
                    .size(LabelSize::Small)
                    .color(color),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.select_harness(harness, cx)))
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
                    .trigger(
                        Button::new("start-page-model-picker-trigger", label)
                            .style(ButtonStyle::Subtle)
                            .size(ButtonSize::Compact)
                            .label_size(LabelSize::Small)
                            .truncate(true)
                            .end_icon(
                                Icon::new(IconName::ChevronDown)
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted),
                            )
                            .tooltip(Tooltip::text("Model")),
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
            .trigger(
                Button::new("agent-folder", label)
                    .style(ButtonStyle::Subtle)
                    .label_size(LabelSize::Small)
                    .start_icon(
                        Icon::new(IconName::Folder)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .tooltip(Tooltip::text(full_path)),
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
            .trigger(
                Button::new("agent-checkout", label)
                    .style(ButtonStyle::Subtle)
                    .label_size(LabelSize::Small)
                    .start_icon(
                        Icon::new(IconName::GitBranch)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .tooltip(Tooltip::text("Where the agent works")),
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
        let harness_pills = Harness::ALL
            .iter()
            .map(|harness| self.render_harness_pill(*harness, cx))
            .collect::<Vec<_>>();
        let missing_harness = (!self.is_installed(self.selected_harness))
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

        let card = composer_card(cx)
            .child(
                div()
                    .px_4()
                    .pt_3p5()
                    .pb_2()
                    .child(thread_view::composer_editor(&self.prompt_editor, cx)),
            )
            .child(
                h_flex()
                    .px_2()
                    .pb_2()
                    .gap_2()
                    .justify_between()
                    .child(h_flex().flex_wrap().gap_1().children(harness_pills))
                    .child(
                        Button::new(
                            "start-agent-session",
                            if self.starting {
                                "Starting…"
                            } else {
                                "Start"
                            },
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
            );

        let location = h_flex()
            .w_full()
            .px_1()
            .gap_1()
            .child(model_picker)
            .child(folder_chip)
            .children(checkout_chip);
        let worktree_card = worktree_form.map(|form| {
            composer_card(cx)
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
            .size_full()
            .overflow_y_scroll()
            .items_center()
            .justify_center()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(1040.))
                    .px_6()
                    .pb(px(TITLEBAR_HEIGHT * 2.))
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
                            "Open Folder in Flint",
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
                    h_flex()
                        .flex_none()
                        .w(width)
                        .justify_end()
                        .pr_2()
                        .pt_1()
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
            // Cached so that the sidebar's spinners and clock do not redraw the
            // transcript; the view redraws when it or anything it reads changes.
            // Painted before the header, whose glass blurs the timeline under it.
            .child(div().size_full().child(
                AnyView::from(session.view.clone()).cached(StyleRefinement::default().size_full()),
            ))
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
                            .overflow_hidden()
                            .pl_4()
                            .pr_2()
                            .pt_1()
                            .gap_3()
                            .rounded_t(metrics.corner_radius - ISLAND_EDGE_WIDTH)
                            .bar_surface(editor_background, cx)
                            .border_b_1()
                            .border_color(hairline)
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Label::new(thread.title.clone()).truncate())
                                    .child(
                                        Label::new(subtitle)
                                            .size(LabelSize::XSmall)
                                            .color(Color::Muted)
                                            .truncate(),
                                    ),
                            )
                            .children(header_buttons),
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

impl Render for AgentsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content: AnyElement = match self.active_session() {
            Some(session) => self.render_session(session, window, cx).into_any_element(),
            None => {
                let composer = self.render_composer(cx).into_any_element();
                ui::island(composer, cx).into_any_element()
            }
        };
        let metrics = IslandMetrics::current(cx);
        let sidebar = self.render_sidebar(cx).into_any_element();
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
            .on_action(cx.listener(Self::retry_session))
            .on_action(cx.listener(|this, _: &ToggleAgentsWindow, window, cx| {
                this.show_code_window(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &NextSession, window, cx| this.step_session(1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &PreviousSession, window, cx| {
                this.step_session(-1, window, cx)
            }))
            .relative()
            .size_full()
            .px(metrics.column_gap)
            .py(metrics.gap)
            .gap(metrics.column_gap)
            .bg(colors.background)
            .text_color(colors.text)
            .font(
                theme_settings::ThemeSettings::get_global(cx)
                    .ui_font
                    .clone(),
            )
            .child(ui::frame_image_layer(Corners::default()))
            // Painted first so the header's buttons sit above it and get the
            // clicks.
            .child(drag_area)
            .child(sidebar)
            .child(
                div()
                    .debug_selector(|| "agents-window-content".into())
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(content),
            )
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

fn render_project_header(project: &Path) -> AnyElement {
    h_flex()
        .id(SharedString::from(format!(
            "agent-project-{}",
            project.display()
        )))
        .px_2()
        .pt_3()
        .pb_1()
        .gap_1p5()
        .child(
            Icon::new(IconName::Folder)
                .size(IconSize::XSmall)
                .color(Color::Muted),
        )
        .child(
            Label::new(folder_name(project))
                .size(LabelSize::XSmall)
                .color(Color::Muted)
                .truncate(),
        )
        .tooltip(Tooltip::text(project.to_string_lossy().to_string()))
        .into_any_element()
}

fn render_status(
    id: SessionId,
    activity_id: AgentActivityId,
    status: &ThreadStatus,
    cx: &App,
) -> impl IntoElement {
    let kind = match cx.try_global::<AgentActivity>() {
        Some(activity) => activity.session_activity(activity_id),
        None => match status {
            ThreadStatus::Starting | ThreadStatus::Working { .. } => {
                Some(ActivityIndicatorKind::Running)
            }
            ThreadStatus::NeedsApproval => Some(ActivityIndicatorKind::NeedsAttention),
            ThreadStatus::Failed(_) => Some(ActivityIndicatorKind::Failed),
            ThreadStatus::Closed(_) => Some(ActivityIndicatorKind::Closed),
            ThreadStatus::Idle => None,
        },
    };
    h_flex()
        .debug_selector(move || format!("agent-session-status-{id}"))
        .size_4()
        .flex_none()
        .justify_center()
        .when_some(kind, |slot, kind| {
            let label = match kind {
                ActivityIndicatorKind::Running => "snake",
                ActivityIndicatorKind::Completed => "completed",
                ActivityIndicatorKind::NeedsAttention => "attention",
                ActivityIndicatorKind::Failed => "failed",
                ActivityIndicatorKind::Closed => "closed",
            };
            slot.child(
                div()
                    .debug_selector(move || format!("agent-session-{label}-{id}"))
                    .child(
                        ActivityIndicator::new(("agent-session-activity", id), kind)
                            .size(IconSize::XSmall),
                    ),
            )
        })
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
