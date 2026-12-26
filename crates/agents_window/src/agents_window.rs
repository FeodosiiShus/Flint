mod acp;
mod adapter_install;
mod design;
mod harness;
mod history;
mod inspector;
mod notifications;
mod open_in_editor;
mod open_timer;
mod opening;
mod session_switcher;
mod session_titles;
mod shell_environment;
mod sidebar;
mod start_mode;
mod start_prompt;
mod text_style;
mod thread;
mod thread_store;
mod thread_view;
mod usage;
mod worktree;

use crate::thread::working_folder::{self, WorkingFolder};
use std::{
    cell::Cell,
    collections::{BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use anyhow::Context as _;
use chrono::{DateTime, Utc};
use db::kvp::KeyValueStore;
use editor::{Editor, EditorEvent};
use fs::{Fs, RemoveOptions};
use futures::channel::oneshot;
use git_ui_core::worktree_dialog::{
    NewWorktreeForm, NewWorktreeFormEvent, NewWorktreePrefill, NewWorktreeRequest,
    WorktreeFormRepository, recent_repositories,
};
use gpui::{
    Anchor, AnyElement, AnyView, AnyWindowHandle, App, AppContext as _, AsyncApp,
    BorrowAppContext as _, Context, Corners, DragMoveEvent, Empty, Entity, EntityId, EventEmitter,
    ExternalPaths, FocusHandle, Focusable, Global, KeyContext, KeyDownEvent, Modifiers,
    MouseButton, MouseUpEvent, PathPromptOptions, Pixels, PromptLevel, Render, SharedString,
    StyleRefinement, Subscription, Task, TitlebarOptions, WeakEntity, Window, WindowBounds,
    WindowControlArea, WindowHandle, WindowId, WindowOptions, actions, deferred, point, px, size,
};
use picker::Picker;
use theme::ActiveTheme as _;
use ui::{
    ActivityIndicatorKind, AgentThreadStatus, CloseButton, CloseButtonSize, ContextMenu,
    ContextMenuEntry, GLASS_RADIUS_MEDIUM, Indicator, IslandMetrics, PanelEdge, PopoverMenu,
    PopoverMenuHandle, SurfaceMotion, SurfacePresence, ToolbarWidgetColors, Tooltip, prelude::*,
    utils::TRAFFIC_LIGHT_PADDING,
};
use util::ResultExt as _;
use workspace::{
    AgentActivity, AgentActivityId, AppState, CloseWindow, MultiWorkspace, OpenOptions, Workspace,
    notifications::DetachAndPromptErr as _,
};

pub use shell_environment::wait_for_shell_environment;
pub use zed_actions::agents_window::{
    NextWindow, OpenAgentsWindow, PreviousWindow, ToggleAgentsWindow, ToggleSessionSwitcher,
};

use acp::{AgentCommand, AgentLauncher, AgentProcesses, ProcessLauncher};
use adapter_install::{Adapters, NpmSource};
use harness::Harness;
use open_timer::OpenTimer;
use opening::StoredConversation;
use session_switcher::{SessionSwitcher, SessionSwitcherEvent, SwitcherEntry};
use sidebar::{
    AgentsSidebar, AgentsSidebarEvent, DraggedAgentsSidebar, SessionSummary, SessionWorktree,
    SidebarSnapshot, row_fills,
};
use start_mode::StartModes;
use text_style::{AgentText, text_field};
use thread::{
    AgentOffer, AgentThread, OptionCategory, OptionChoice, SessionChange, StartOptions,
    ThreadEvent, ThreadOption, ThreadStatus, command_changes::Checkout, message_queue::UserMessage,
    sessions::PastSession, transcript_tail::TranscriptTail,
};
use thread_store::{ModelCatalog, ThreadId, ThreadMetadata, ThreadStore, WindowState};
use thread_view::attachments::{
    Attachment, Incoming, PastedImage, accept_file_drops, append_written, attach, attach_button,
    attached_files_strip, attached_images_strip, hide_image_markers, images_still_marked,
    insert_written, pick_files, written_attachments,
};
use thread_view::composer::ComposerDraft;
use thread_view::model_picker::{ModelPickerDelegate, ModelsProblem, OnPick, model_button_label};
use thread_view::{KnownCounts, ThreadView};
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
        /// Stops the active session's agent and moves the session to the history.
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
        /// Shows or hides the sessions of the past in the sidebar.
        ToggleHistory,
        /// Stops the agent of the session selected in the list and moves it to the history.
        ArchiveSelectedSession,
        /// Edits the title of the session selected in the list.
        RenameSelectedSession,
        /// Brings the session selected in the history back to the list.
        RestoreSelectedSession,
        /// Deletes the session selected in the history for good.
        DeleteSelectedSession,
    ]
);

// With the frame's gaps at both sides the conversation starts at 260 px, as in the design.
const DEFAULT_SIDEBAR_WIDTH: Pixels = px(252.);
const MIN_SIDEBAR_WIDTH: Pixels = px(200.);
const MAX_SIDEBAR_WIDTH: Pixels = px(480.);
/// What the sidebar leaves for the session beside it.
const MIN_CONTENT_WIDTH: Pixels = px(360.);
const SIDEBAR_RESIZE_HANDLE_WIDTH: Pixels = px(6.);
const SIDEBAR_DIVIDER_WIDTH: Pixels = px(2.);
const SIDEBAR_DIVIDER_END_INSET: Pixels = px(12.);
/// How long the sidebar's width rests before it is saved.
const SIDEBAR_WIDTH_SAVE_DELAY: Duration = Duration::from_millis(300);
/// How long the user stops typing or moving around before what they left is saved.
const STATE_SAVE_DELAY: Duration = Duration::from_millis(300);
const START_PAGE_BOTTOM_SPACE: Pixels = px(74.);
const SESSION_TITLE_MAX_WIDTH: Pixels = px(560.);
/// How long the user rests on a session they step to before its agent starts.
const STEP_LOAD_DELAY: Duration = Duration::from_millis(300);
/// How long the user rests on a previewed session before its panel reads the disk again.
const PREVIEW_REVIEW_DELAY: Duration = Duration::from_millis(300);
const AGENT_IDLE_TIMEOUT: Duration = Duration::from_secs(2 * 60);
/// How long the active session of a hidden or covered window may idle; T3 Code
/// also keeps sessions that are looked at for longer than the others.
const ACTIVE_AGENT_IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// How long the conversation of a stored session may take to be read before an empty page says
/// that it takes a while.
const CONTENT_HOLD: Duration = Duration::from_millis(100);
/// How often timers of working agents update.
const CLOCK_TICK: Duration = Duration::from_secs(1);
const CHECKOUT_MAX_AGE: Duration = Duration::from_secs(3);
const HEAD_WATCH_LATENCY: Duration = Duration::from_millis(100);
/// How long the result of looking for the agents is reused when the window comes back.
const HARNESS_SEARCH_MAX_AGE: Duration = Duration::from_secs(30);
/// How old the stored models of the chosen agent get before the start page fetches them again.
/// That starts the agent for a moment, so it is not done more often than needed.
const MODELS_MAX_AGE: Duration = Duration::from_secs(60 * 60);
/// The same for when the user opens the list and may look for a new model or account.
const OPENED_MODELS_MAX_AGE: Duration = Duration::from_secs(5 * 60);
/// The same for when the sign-in of the agent changed after it listed them, or it listed them in
/// another folder. omp keeps its sign-in in a file that changes with its other work too.
const CHANGED_MODELS_MAX_AGE: Duration = Duration::from_secs(60);
/// How long an agent that did not list its models is left alone. It doubles with every failure.
const MODELS_RETRY_DELAY: Duration = Duration::from_secs(15);
const MAX_MODELS_RETRY_DELAY: Duration = Duration::from_secs(10 * 60);
const DEFAULT_MODEL_LABEL: &str = "Default";
const AGENTS_DEFAULT_MODEL: &str = "default";
const DEFAULT_MODEL_VALUE: &str = "";
const LAST_HARNESS_KEY: &str = "agents_window_last_harness";
const LAST_MODEL_KEY_PREFIX: &str = "agents_window_last_model_";
const LAST_MODEL_LABEL_KEY_PREFIX: &str = "agents_window_last_model_label_";
const LAST_EFFORT_KEY_PREFIX: &str = "agents_window_last_effort_";
const SIDEBAR_WIDTH_KEY: &str = "agents_window_sidebar_width";
const SIDEBAR_HIDDEN_KEY: &str = "agents_window_sidebar_hidden";

pub fn init(cx: &mut App) {
    let agent_processes = AgentProcesses::default();
    agent_processes.kill_on_quit(cx);
    cx.set_global(agent_processes);
    // Reads what the window shows ahead of it.
    opening::prepare(cx);
    notifications::init(cx);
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
    cx.on_action(|_: &NextWindow, cx| {
        let active_window = cx.active_window();
        cx.defer(move |cx| step_window(1, active_window, cx))
    });
    cx.on_action(|_: &PreviousWindow, cx| {
        let active_window = cx.active_window();
        cx.defer(move |cx| step_window(-1, active_window, cx))
    });
    // Handled for the whole app, as the menu's command also gets here when nothing in the agents
    // window has focus. Otherwise the window would be closed without asking.
    cx.on_action(|_: &CloseWindow, cx| {
        let active_window = cx.active_window();
        let agents_window =
            agents_window_handle(cx).filter(|handle| active_window == Some((*handle).into()));
        let Some(agents_window) = agents_window else {
            cx.propagate();
            return;
        };
        cx.defer(move |cx| {
            agents_window
                .update(cx, |this, window, cx| {
                    if this.should_close_window(window, cx) {
                        window.remove_window();
                    }
                })
                .log_err();
        });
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
/// instead while an agent works or waits for an answer, or the user wrote something that is not
/// sent yet.
fn close_unless_busy(closed_window: WindowId, cx: &mut App) {
    let Some(agents_window) = agents_window_handle(cx) else {
        return;
    };
    agents_window
        .update(cx, |this, window, cx| {
            let was_replaced = window
                .displaced_by()
                .is_some_and(|replacer| replacer.window_id() == closed_window);
            let is_busy = this.running_sessions(cx) > 0
                || this.starting
                || this.start_when_detected
                || this.has_unsent_messages(cx);
            if was_replaced && !is_busy {
                window.remove_window();
            }
        })
        .ok();
}

/// Asks the user, in the agents window, whether the agents that work may be stopped to quit the
/// app. The answer is yes at once when none does.
pub fn confirm_stopping_agents(cx: &mut App) -> Task<bool> {
    let answer = agents_window_handle(cx).and_then(|agents_window| {
        agents_window
            .update(cx, |this, window, cx| {
                let answer = this.ask_to_stop_agents(
                    "Quitting stops its agents. You can open their sessions again later.",
                    "Stop and Quit",
                    window,
                    cx,
                )?;
                window.activate_window();
                cx.activate(true);
                Some(answer)
            })
            .log_err()
            .flatten()
    });
    match answer {
        Some(answer) => cx.spawn(async move |_| answer.await == Ok(0)),
        None => Task::ready(true),
    }
}

fn folders_of(workspace: &Workspace, cx: &App) -> Vec<PathBuf> {
    workspace
        .visible_worktrees(cx)
        .map(|worktree| worktree.read(cx))
        // A file opened by itself is a worktree too, and a folder that was deleted has no entry.
        .filter(|worktree| worktree.root_entry().is_some_and(|root| root.is_dir()))
        .map(|worktree| worktree.abs_path().to_path_buf())
        .collect()
}

fn folders_of_window(code_window: AnyWindowHandle, cx: &App) -> Vec<PathBuf> {
    code_window
        .downcast::<MultiWorkspace>()
        .and_then(|code_window| {
            code_window
                .read_with(cx, |multi_workspace, cx| {
                    folders_of(multi_workspace.workspace().read(cx), cx)
                })
                .log_err()
        })
        .unwrap_or_default()
}

fn open_agents_window_for(workspace: &Workspace, window: &Window, cx: &mut Context<Workspace>) {
    let folders = folders_of(workspace, cx);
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

/// Goes to the window `offset` places after the active one. macOS has the same shortcut, but it
/// passes over hidden windows, so it never gets to the agents window or away from it.
fn step_window(offset: isize, active_window: Option<AnyWindowHandle>, cx: &mut App) {
    let agents_window = agents_window_handle(cx).map(AnyWindowHandle::from);
    let window_stack = cx.window_stack();
    let mut windows = cx.windows();
    windows.retain(|window| {
        Some(*window) != agents_window
            // Minimized windows are not in the stack, and stay in the Dock.
            && window_stack
                .as_ref()
                .is_none_or(|window_stack| window_stack.contains(window))
    });
    let agents_index = windows.len();
    let current = windows
        .iter()
        .position(|window| Some(*window) == active_window)
        .unwrap_or(agents_index);
    let count = agents_index as isize + 1;
    let next = (current as isize + offset).rem_euclid(count) as usize;
    let Some(next_window) = windows.get(next) else {
        toggle_agents_window(active_window, cx);
        return;
    };
    let left_agents_window = agents_window.filter(|agents_window| {
        active_window == Some(*agents_window) && next_window.downcast::<MultiWorkspace>().is_some()
    });
    next_window
        .update(cx, |_, window, cx| match left_agents_window {
            Some(agents_window) => open_in_editor::show_editor_window(window, agents_window, cx),
            None => window.activate_window(),
        })
        .log_err();
}

struct GlobalAgentsWindow(WindowHandle<AgentsWindow>);

impl Global for GlobalAgentsWindow {}

fn agents_window_handle(cx: &App) -> Option<WindowHandle<AgentsWindow>> {
    cx.try_global::<GlobalAgentsWindow>()
        .map(|GlobalAgentsWindow(handle)| *handle)
}

/// Shows the agents window in the place of `code_window`, opening it if needed. `code_window` is
/// the window the user came from, so the same shortcut can take them back to it. The next session
/// starts in the first of `folders`, or else in the project of that window.
pub fn open_agents_window(
    folders: Vec<PathBuf>,
    code_window: Option<AnyWindowHandle>,
    cx: &mut App,
) {
    let mut timer = OpenTimer::start();
    let last_code_window =
        code_window.or_else(|| workspace::last_used_workspace_window(cx).map(Into::into));
    let last_folders = if folders.is_empty() {
        last_code_window
            .map(|code_window| folders_of_window(code_window, cx))
            .unwrap_or_default()
    } else {
        folders
    };
    if let Some(handle) = agents_window_handle(cx)
        && handle
            .update(cx, |agents_window, window, cx| {
                if code_window.is_some() || agents_window.selected_folder.is_none() {
                    agents_window.add_folders(last_folders.clone(), cx);
                }
                agents_window.fill_folder(cx);
                if code_window.is_some() {
                    agents_window.set_code_window(code_window, window, cx);
                }
                agents_window.open_timer = Some(OpenTimer::start());
                agents_window.show_window(code_window, window, cx);
            })
            .is_ok()
    {
        return;
    }
    let Some(app_state) = AppState::try_global(cx) else {
        log::error!("cannot open the agents window before the app state exists");
        return;
    };

    let code_window = last_code_window;
    let folders = last_folders;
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
            timer.mark("window");
            let services = services_for_new_window(cx);
            let conversation = opening::take_conversation(cx);
            let view = cx.new(|cx| {
                AgentsWindow::with_conversation(
                    app_state,
                    services,
                    folders,
                    conversation,
                    window,
                    cx,
                )
            });
            timer.mark("view");
            view
        },
    );
    timer.mark("hidden frame");
    match handle {
        Ok(handle) => {
            cx.set_global(GlobalAgentsWindow(handle));
            cx.set_global(workspace::AgentsWindowHandle(handle.into()));
            handle
                .update(cx, |agents_window, window, cx| {
                    agents_window.open_timer = Some(timer);
                    agents_window.set_code_window(code_window, window, cx);
                    agents_window.show_when_restored(code_window, window, cx);
                })
                .log_err();
        }
        Err(error) => log::error!("failed to open the agents window: {error:#}"),
    }
}

/// Every change of the activity redraws the title bars of all code windows, so a session with
/// nothing to clear leaves it alone.
fn mark_visited(id: AgentActivityId, cx: &mut App) {
    let has_unseen_result = cx
        .try_global::<AgentActivity>()
        .is_some_and(|activity| activity.has_unseen_result(id));
    if has_unseen_result {
        cx.update_global::<AgentActivity, _>(|activity, _| activity.visit_session(id));
    }
}

/// Whether the session's agent process is still there to lose.
fn is_alive(status: &ThreadStatus) -> bool {
    !matches!(status, ThreadStatus::Failed(_) | ThreadStatus::Closed(_))
}

/// The lines added and removed in the session, `None` until every change has been compared.
fn changed_lines(thread: &AgentThread) -> Option<(usize, usize)> {
    let mut sum = (0, 0);
    for diff in thread.changed_diffs() {
        match KnownCounts::of(diff) {
            KnownCounts::Lines(added, removed) => {
                sum.0 += added;
                sum.1 += removed;
            }
            KnownCounts::NotYet => return None,
            KnownCounts::TooLarge => {}
        }
    }
    Some(sum)
}

struct AgentSession {
    id: ThreadId,
    activity_id: AgentActivityId,
    harness: Harness,
    /// The folder the user chose; the sidebar groups sessions by it.
    project: Arc<Path>,
    directory: PathBuf,
    branch: Option<SharedString>,
    /// Where the agent works, when that is outside the session's checkout.
    working: Option<WorkingFolder>,
    /// Reads again when the head of [`Self::working`] moves.
    _working_head_watch: Task<()>,
    /// The checkout the sidebar names, when it is a linked worktree.
    worktree: Option<SessionWorktree>,
    history: SessionHistory,
    last_worked: std::time::Instant,
    thread: Entity<AgentThread>,
    view: Entity<ThreadView>,
    /// The model the session reported last, to notice when the user picks
    /// another one.
    model: Option<SharedString>,
    /// The stored session the agent opened last.
    opened_session: Option<SharedString>,
    checkout_read: Option<CheckoutRead>,
    checkout_read_is_queued: bool,
    /// How often Git was asked about the checkout, for tests.
    #[cfg(test)]
    checkout_reads: usize,
    _head_watch: Task<()>,
    /// The repositories that changed files were found in, which may be gone by now.
    changed_repositories: HashSet<PathBuf>,
    /// The last of the Git calls in the background, which waits for those before it.
    git_work: Task<()>,
    followed_turn: Option<std::time::Instant>,
    _subscriptions: Vec<Subscription>,
}

struct CheckoutRead {
    due: std::time::Instant,
    _task: Task<()>,
}

impl AgentSession {
    /// The folder and branch to name: where the agent works.
    fn shown_checkout(&self) -> (&Path, Option<SharedString>) {
        match &self.working {
            Some(working) => (&working.folder, working.branch.clone()),
            None => (&self.project, self.branch.clone()),
        }
    }

    /// What the user wrote in the session that no agent took.
    fn unsent(&self, cx: &App) -> ComposerDraft {
        self.view.read(cx).composer_area.read(cx).unsent(cx)
    }

    /// Whether stopping the agent would lose work or input, so that no other one takes over
    /// its conversation.
    fn keeps_its_agent(&self, cx: &App) -> bool {
        self.thread.read(cx).status.is_running()
            || self
                .view
                .read(cx)
                .composer_area
                .read(cx)
                .has_unsent_messages(cx)
    }
}

impl From<&ThreadMetadata> for PastSession {
    fn from(thread: &ThreadMetadata) -> Self {
        Self {
            id: thread.session_id.clone(),
            cwd: thread.directory.clone(),
            title: thread.title(),
            updated_at: None,
        }
    }
}

/// What a session keeps when another agent takes it up.
#[derive(Clone)]
struct SessionHistory {
    created_at: DateTime<Utc>,
    /// When the user last started or answered the agent, which orders the sidebar.
    last_interaction: DateTime<Utc>,
    /// What the user called the session, until the agent goes by it as well.
    title_override: Option<SharedString>,
}

impl SessionHistory {
    fn new() -> Self {
        let now = Utc::now();
        Self {
            created_at: now,
            last_interaction: now,
            title_override: None,
        }
    }
}

impl From<&ThreadMetadata> for SessionHistory {
    fn from(thread: &ThreadMetadata) -> Self {
        Self {
            created_at: thread.created_at,
            last_interaction: thread.interacted_at,
            title_override: thread.title_override.clone(),
        }
    }
}

impl AgentSession {
    fn title(&self, cx: &App) -> SharedString {
        self.history
            .title_override
            .clone()
            .unwrap_or_else(|| self.thread.read(cx).title.clone())
    }
}

/// The stored session shown before its agent runs.
struct SessionLoad {
    id: ThreadId,
    /// Whether the user may only pass this session on the way to another one.
    waits_for_rest: bool,
    _task: Task<()>,
}

/// The user pressed Enter in a session that was still being read. Its draft is sent when it is
/// there.
struct EarlyEnter {
    id: ThreadId,
    /// What was typed after that.
    typed_after: String,
}

/// The agent of the session the window came up with. It starts once the agents that are installed
/// are known and the window is on screen.
struct WaitingAgent {
    id: ThreadId,
    for_window: bool,
}

/// What was on screen before a stored session, whose conversation takes a moment to be read. It
/// stays there instead of an empty page.
struct HeldContent {
    /// The session that was shown, or `None` for the start page.
    session: Option<ThreadId>,
    kept_session: Option<AgentSession>,
    _release: Task<()>,
}

/// A new window that is not on screen yet, because it still reads what the user left in it.
struct Opening {
    restored: Option<oneshot::Sender<()>>,
    _show: Task<()>,
    _subscription: Subscription,
}

#[derive(Default)]
struct FolderCheckouts {
    is_repository: bool,
    /// The work directory of the repository the folder is in.
    work_directory: Option<PathBuf>,
    worktrees: Vec<WorktreeEntry>,
}

impl FolderCheckouts {
    fn current_branch(&self) -> Option<SharedString> {
        let work_directory = self.work_directory.as_ref()?;
        self.worktrees
            .iter()
            .find(|worktree| worktree.path == *work_directory)
            .and_then(|worktree| worktree.branch.clone())
            .map(Into::into)
    }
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
    fn system(
        executor: gpui::BackgroundExecutor,
        agent_processes: AgentProcesses,
        adapters: Option<Arc<Adapters>>,
    ) -> Self {
        Self {
            commands: Arc::new(SystemCommandRunner::new(executor)),
            launcher: Arc::new(ProcessLauncher::new(agent_processes, adapters)),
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
    let agent_processes = cx
        .try_global::<AgentProcesses>()
        .cloned()
        .unwrap_or_default();
    let adapters = AppState::try_global(cx).map(|app_state| {
        let source = NpmSource {
            node_runtime: app_state.node_runtime.clone(),
            processes: agent_processes.clone(),
        };
        Adapters::new(
            paths::data_dir().join(adapter_install::FOLDER),
            Arc::new(source),
        )
    });
    AgentsServices::system(cx.background_executor().clone(), agent_processes, adapters)
}

/// The harness and models the user picked last, kept across restarts.
struct RememberedChoices {
    harness: Option<Harness>,
    models: HashMap<Harness, SharedString>,
    model_labels: HashMap<Harness, SharedString>,
    efforts: HashMap<Harness, SharedString>,
    modes: StartModes,
}

fn model_key(harness: Harness) -> String {
    format!("{LAST_MODEL_KEY_PREFIX}{}", harness.program())
}

fn model_label_key(harness: Harness) -> String {
    format!("{LAST_MODEL_LABEL_KEY_PREFIX}{}", harness.program())
}

fn effort_key(harness: Harness) -> String {
    format!("{LAST_EFFORT_KEY_PREFIX}{}", harness.program())
}

fn load_remembered_choices(cx: &App) -> RememberedChoices {
    let store = KeyValueStore::global(cx);
    let harness = store
        .read_kvp(LAST_HARNESS_KEY)
        .log_err()
        .flatten()
        .and_then(|program| Harness::from_program(&program));
    let read_per_harness = |key: fn(Harness) -> String| -> HashMap<Harness, SharedString> {
        Harness::ALL
            .into_iter()
            .filter_map(|harness| {
                let value = store.read_kvp(&key(harness)).log_err().flatten()?;
                (!value.is_empty()).then(|| (harness, SharedString::from(value)))
            })
            .collect()
    };
    RememberedChoices {
        harness,
        models: read_per_harness(model_key),
        model_labels: read_per_harness(model_label_key),
        efforts: read_per_harness(effort_key),
        modes: StartModes::load(&store),
    }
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
    previous_session: Option<ThreadId>,
    previous_focus: Option<FocusHandle>,
    _subscription: Subscription,
}

pub struct AgentsWindow {
    notifications: notifications::SessionNotifications,
    app_state: Arc<AppState>,
    services: AgentsServices,
    usage: Entity<UsageMonitor>,
    focus_handle: FocusHandle,
    sidebar: Entity<AgentsSidebar>,
    content: Entity<AgentsContent>,
    title_row: Entity<AgentsTitleRow>,
    /// The width the user dragged the sidebar to, or `None` for the default.
    sidebar_width: Option<Pixels>,
    sidebar_hidden: bool,
    sidebar_presence: SurfacePresence,
    /// Whether the hidden sidebar has a session that finished, failed or waits for the user.
    hidden_sidebar_wants_attention: bool,
    traffic_light_y: Option<Pixels>,
    store: Entity<ThreadStore>,
    is_window_active: bool,
    window_visible: bool,
    /// The sessions with an agent. The store has the others.
    sessions: Vec<AgentSession>,
    active_session: Option<ThreadId>,
    session_load: Option<SessionLoad>,
    early_enter: Option<EarlyEnter>,
    /// What was written in sessions that had no composer yet.
    early_drafts: HashMap<ThreadId, ComposerDraft>,
    held_content: Option<HeldContent>,
    _review_refresh: Option<Task<()>>,
    opening: Option<Opening>,
    open_timer: Option<OpenTimer>,
    /// The conversation read ahead for this window.
    stored_conversation: Option<StoredConversation>,
    waiting_agent: Vec<WaitingAgent>,
    /// The sessions the user opened, the last one first.
    recent_sessions: Vec<ThreadId>,
    /// The session the user turned to since a folder or harness was last chosen. A new session
    /// starts with its folder and harness.
    new_session_follows: Option<ThreadId>,
    /// Whether the window shows again what the user left, which waits for the stored sessions.
    state_restored: bool,
    session_switcher: Option<OpenSessionSwitcher>,
    folders: Vec<PathBuf>,
    selected_folder: Option<PathBuf>,
    checkouts: FolderCheckouts,
    checkouts_folder: Option<PathBuf>,
    /// How to start each harness, or `None` when it is not installed.
    installed: Vec<(Harness, Option<AgentCommand>)>,
    /// Whether `installed` is known yet: until then no harness is reported as missing.
    harnesses_detected: bool,
    /// When the agents were last looked for.
    harnesses_searched_at: Option<std::time::Instant>,
    /// Start was pressed before the harnesses were known, so it runs once they are.
    start_when_detected: bool,
    selected_harness: Harness,
    /// The keyword colour layers painted in the task box for the selected harness.
    prompt_keyword_stops: Vec<usize>,
    /// The model last picked inside a session of each harness, applied when
    /// the next session of that harness starts.
    remembered_models: HashMap<Harness, SharedString>,
    remembered_model_labels: HashMap<Harness, SharedString>,
    model_catalogs: HashMap<Harness, ThreadOption>,
    model_menu: PopoverMenuHandle<Picker<ModelPickerDelegate>>,
    #[cfg(test)]
    model_lists_built: Cell<usize>,
    is_model_menu_refreshing: Rc<Cell<bool>>,
    start_modes: start_mode::StartModes,
    remembered_efforts: HashMap<Harness, SharedString>,
    effort_menu: PopoverMenuHandle<ContextMenu>,
    is_effort_menu_refreshing: Rc<Cell<bool>>,
    probed_model_harnesses: HashSet<Harness>,
    model_probes: HashMap<Harness, ModelProbe>,
    unanswered_efforts: HashSet<(Harness, SharedString)>,
    failed_model_probes: HashMap<Harness, FailedModelProbe>,
    /// Whether the open list shows what the agent answers, as after the user pressed Retry.
    is_model_menu_waiting: bool,
    /// When the sign-in of the harnesses was changed last.
    sign_ins_changed_at: HashMap<Harness, DateTime<Utc>>,
    /// What [`harness::installed_version`] says of the installed harnesses.
    agent_versions: HashMap<Harness, String>,
    checkout_mode: CheckoutMode,
    selected_worktree: Option<PathBuf>,
    prompt_editor: Entity<Editor>,
    start_prompt: Entity<start_prompt::StartPrompt>,
    prompt_images: Vec<PastedImage>,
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
    refused_worktree: Option<Result<NewWorktreeRequest, String>>,
    base_fetch_failed: bool,
    starting: bool,
    should_move_window: bool,
    close_confirmed: bool,
    is_quitting: bool,
    _refresh_checkouts: Task<()>,
    _detect_harnesses: Task<()>,
    _clock: Task<()>,
    _hibernate: Task<()>,
    _save_sidebar_width: Task<()>,
    _save_state: Task<()>,
    _restore_folder: Task<()>,
    _worktree_form_subscription: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

struct ModelProbe {
    lists_models: bool,
    _task: Task<()>,
}

struct StartEffort {
    label: SharedString,
    levels: Option<ThreadOption>,
}

/// How the last tries to list the models of an agent went.
struct FailedModelProbe {
    error: SharedString,
    needs_sign_in: bool,
    failed_at: std::time::Instant,
    failures: u32,
}

impl FailedModelProbe {
    fn retry_delay(&self) -> Duration {
        MODELS_RETRY_DELAY
            .saturating_mul(2u32.saturating_pow(self.failures.saturating_sub(1)))
            .min(MAX_MODELS_RETRY_DELAY)
    }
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
            None if self.active_session.is_some() => self.focus_handle.clone(),
            None => self.prompt_editor.focus_handle(cx),
        }
    }
}

impl AgentsWindow {
    #[cfg(any(test, feature = "bench-support"))]
    fn new(
        app_state: Arc<AppState>,
        services: AgentsServices,
        folders: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_conversation(app_state, services, folders, None, window, cx)
    }

    /// If the last session is the one of `conversation`, it is there from the first frame on.
    fn with_conversation(
        app_state: Arc<AppState>,
        services: AgentsServices,
        folders: Vec<PathBuf>,
        conversation: Option<StoredConversation>,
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
            editor.set_placeholder_text("What should the agent do?", window, cx);
            editor
        });
        let sidebar = cx.new(|cx| AgentsSidebar::new(window, cx));
        let store = ThreadStore::global(cx);
        let agents_window = cx.entity();
        let content = cx.new(|cx| AgentsContent::new(&agents_window, cx));
        let title_row = cx.new(|cx| AgentsTitleRow::new(&agents_window, cx));
        let start_prompt = cx.new(|cx| {
            start_prompt::StartPrompt::new(prompt_editor.clone(), &agents_window, window, cx)
        });
        // A harness installed while the window was open is picked up when the
        // user comes back to it.
        let subscriptions = vec![
            cx.subscribe(&prompt_editor, |this, _, event: &EditorEvent, cx| {
                if matches!(event, EditorEvent::BufferEdited) {
                    this.paint_prompt_keywords(cx);
                    this.schedule_state_save(cx);
                }
            }),
            cx.subscribe_in(&sidebar, window, Self::handle_sidebar_event),
            cx.observe_global::<AgentActivity>(|this, cx| this.sync_sidebar(cx)),
            cx.observe_in(&store, window, |this, _, window, cx| {
                this.sync_sidebar(cx);
                this.restore_state(window, cx);
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                this.is_window_active = window.is_window_active();
                this.window_visible = window.is_visible();
                this.sync_on_screen(cx);
                if window.is_window_active() {
                    if let Some(id) = this.active_session {
                        this.note_session_worked(id, cx);
                        this.wake_hibernated_session(id, cx);
                        this.read_checkout(id, CHECKOUT_MAX_AGE, cx);
                    }
                    this.detect_harnesses_on_activation(cx);
                    this.visit_watched_session(window, cx);
                    this.schedule_hibernation(cx);
                }
            }),
            cx.observe_window_visibility(window, |this, visibility, window, cx| {
                this.window_visible = visibility.is_visible();
                this.sync_on_screen(cx);
                if let Some(id) = this.active_session {
                    this.note_session_worked(id, cx);
                    if this.window_visible {
                        this.wake_hibernated_session(id, cx);
                    }
                }
                this.schedule_hibernation(cx);
                this.visit_watched_session(window, cx)
            }),
            // Without a focus neither the keys nor the buttons of this window would do anything.
            cx.on_focus_lost(window, |this, window, cx| {
                window.focus(&this.focus_handle(cx), cx);
            }),
            cx.observe_global_in::<ui::BackgroundImageLayers>(window, |this, window, cx| {
                this.show_pictures_of_code_window(window, cx)
            }),
            cx.on_app_quit(|this, cx| {
                this.is_quitting = true;
                this.save_state(cx);
                this.save_running_transcripts(cx);
                this.store.read(cx).flush()
            }),
            cx.on_release(|this, cx| {
                this.save_state(cx);
                this.save_running_transcripts(cx);
                this.clear_session_activity(cx);
                workspace::release_background_images_of(this.window_handle.window_id(), cx);
                if !this.is_quitting {
                    cx.defer(opening::prepare);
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
            notifications: Default::default(),
            app_state,
            services,
            usage,
            focus_handle: cx.focus_handle(),
            sidebar,
            content,
            title_row,
            sidebar_width: remembered_sidebar.width,
            sidebar_hidden: remembered_sidebar.hidden,
            sidebar_presence: SurfacePresence::new(),
            hidden_sidebar_wants_attention: false,
            traffic_light_y: None,
            store,
            is_window_active: window.is_window_active(),
            window_visible: window.is_visible(),
            sessions: Vec::new(),
            active_session: None,
            session_load: None,
            early_enter: None,
            early_drafts: HashMap::new(),
            held_content: None,
            _review_refresh: None,
            opening: None,
            open_timer: None,
            stored_conversation: conversation,
            waiting_agent: Vec::new(),
            recent_sessions: Vec::new(),
            new_session_follows: None,
            state_restored: false,
            session_switcher: None,
            folders: Vec::new(),
            selected_folder: None,
            checkouts: FolderCheckouts::default(),
            checkouts_folder: None,
            installed: Harness::ALL
                .iter()
                .map(|harness| (*harness, None))
                .collect(),
            harnesses_detected: false,
            harnesses_searched_at: None,
            start_when_detected: false,
            selected_harness: remembered.harness.unwrap_or(Harness::ALL[0]),
            prompt_keyword_stops: Vec::new(),
            remembered_models: remembered.models,
            remembered_model_labels: remembered.model_labels,
            model_catalogs: HashMap::new(),
            model_menu: PopoverMenuHandle::default(),
            #[cfg(test)]
            model_lists_built: Cell::new(0),
            is_model_menu_refreshing: Rc::default(),
            remembered_efforts: remembered.efforts,
            start_modes: remembered.modes,
            effort_menu: PopoverMenuHandle::default(),
            is_effort_menu_refreshing: Rc::default(),
            probed_model_harnesses: HashSet::new(),
            model_probes: HashMap::new(),
            unanswered_efforts: HashSet::new(),
            failed_model_probes: HashMap::new(),
            is_model_menu_waiting: false,
            sign_ins_changed_at: HashMap::new(),
            agent_versions: HashMap::new(),
            checkout_mode: CheckoutMode::Local,
            selected_worktree: None,
            prompt_editor,
            start_prompt,
            prompt_images: Vec::new(),
            worktree_form: None,
            window_handle: window.window_handle(),
            folder_menu: PopoverMenuHandle::default(),
            checkout_menu: PopoverMenuHandle::default(),
            code_window: None,
            error: None,
            failed_fetch: None,
            refused_worktree: None,
            base_fetch_failed: false,
            starting: false,
            should_move_window: false,
            close_confirmed: false,
            is_quitting: false,
            _refresh_checkouts: Task::ready(()),
            _detect_harnesses: Task::ready(()),
            _clock: Task::ready(()),
            _hibernate: Task::ready(()),
            _save_sidebar_width: Task::ready(()),
            _save_state: Task::ready(()),
            _restore_folder: Task::ready(()),
            _worktree_form_subscription: None,
            _subscriptions: subscriptions,
        };
        this.add_folders(folders, cx);
        this.detect_harnesses(cx);
        this.sync_sidebar(cx);
        this._clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CLOCK_TICK).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        });
        window.focus(&this.prompt_editor.focus_handle(cx), cx);
        this.restore_state(window, cx);
        this.sidebar
            .update(cx, |sidebar, cx| sidebar.update_entries_now(cx));
        this
    }

    /// Shows this window, in the place of `code_window` if there is one.
    fn show_window(
        &mut self,
        code_window: Option<AnyWindowHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.opening = None;
        self.mark_opening("wait");
        self.time_next_frame(cx);
        match code_window.filter(|code_window| cx.windows().contains(code_window)) {
            Some(code_window) => window.take_place_of(code_window),
            None => window.activate_window(),
        }
        cx.activate(true);
        // The window draws its first frame in the task that shows it, which comes first.
        cx.spawn(async move |this, cx| {
            this.update(cx, |this, cx| {
                for waiting in &mut this.waiting_agent {
                    waiting.for_window = false;
                }
                this.start_waiting_agent(cx);
            })
            .ok();
        })
        .detach();
        self.window_visible = window.is_visible();
        self.sync_on_screen(cx);
        if let Some(id) = self.active_session {
            self.note_session_worked(id, cx);
            self.wake_hibernated_session(id, cx);
        }
        self.schedule_hibernation(cx);
        self.mark_opening("show");
    }

    /// Shows this window once it has what the user left in it, so that it does not come up with
    /// the start page and turn to the last session a moment later.
    fn show_when_restored(
        &mut self,
        code_window: Option<AnyWindowHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_restored() {
            self.show_window(code_window, window, cx);
            return;
        }
        let (sender, restored) = oneshot::channel();
        self.opening = Some(Opening {
            restored: Some(sender),
            _show: cx.spawn_in(window, async move |this, cx| {
                let deadline = cx.background_executor().timer(CONTENT_HOLD);
                futures::future::select(restored, deadline).await;
                this.update_in(cx, |this, window, cx| {
                    this.show_window(code_window, window, cx)
                })
                .ok();
            }),
            _subscription: cx.observe_self(|this, _| {
                if this.is_restored()
                    && let Some(opening) = &mut this.opening
                    && let Some(restored) = opening.restored.take()
                {
                    // Nobody waits any more once the window is shown.
                    restored.send(()).ok();
                }
            }),
        });
    }

    fn is_restored(&self) -> bool {
        self.state_restored && self.session_load.is_none()
    }

    /// Shows what the user left when the window was closed: the session or the page that starts
    /// one, with what they wrote there. Only the session shown gets an agent.
    fn restore_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state_restored || !self.store.read(cx).is_loaded() {
            return;
        }
        self.state_restored = true;
        self.mark_opening("state read");
        for harness in Harness::ALL {
            if !self.model_catalogs.contains_key(&harness)
                && let Some(catalog) = self.store.read(cx).model_catalog(harness)
            {
                self.model_catalogs.insert(harness, catalog.models.clone());
            }
        }
        self.refresh_open_model_menu(cx);
        cx.notify();
        let state = self
            .store
            .read(cx)
            .window_state()
            .cloned()
            .unwrap_or_default();
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.restore_collapsed_projects(&state.collapsed_projects, cx)
        });
        if self.prompt_editor.read(cx).text(cx).is_empty() && !state.draft.is_empty() {
            self.prompt_editor.update(cx, |editor, cx| {
                editor.set_text(state.draft, window, cx);
                editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
            });
        }
        self.fill_folder(cx);
        let left_session = state.active_session.filter(|id| {
            let store = self.store.read(cx);
            store.entry(*id).is_some_and(|stored| !stored.archived)
        });
        if self.active_session.is_none()
            && !self.starting
            && let Some(id) = left_session
        {
            self.activate_session(Some(id), window, cx);
            if self.selected_folder.is_some() {
                // The window was opened from this folder, which counts for the next session.
                self.new_session_follows = None;
            }
        }
        cx.notify();
    }

    /// Chooses the folder used last when the window is opened from none.
    fn fill_folder(&mut self, cx: &mut Context<Self>) {
        if self.selected_folder.is_some() || !self.state_restored {
            return;
        }
        let store = self.store.read(cx);
        let folder = store.window_state().and_then(|state| state.folder.clone());
        let mut sessions = store.entries().collect::<Vec<_>>();
        sessions.sort_by_key(|thread| (thread.archived, std::cmp::Reverse(thread.interacted_at)));
        let candidates = folder
            .into_iter()
            .chain(
                sessions
                    .into_iter()
                    .map(|thread| thread.project.to_path_buf()),
            )
            .collect::<Vec<_>>();
        let fs = self.app_state.fs.clone();
        self._restore_folder = cx.spawn(async move |this, cx| {
            for folder in candidates {
                if fs.is_dir(&folder).await {
                    this.update(cx, |this, cx| {
                        if this.selected_folder.is_none() {
                            let follows = this.new_session_follows;
                            this.select_folder(folder, cx);
                            // Nobody chose this folder, so the session shown still counts more.
                            this.new_session_follows = follows;
                        }
                    })
                    .ok();
                    return;
                }
            }
        });
    }

    /// Leaves the chosen folder if it was deleted: for another one, or for none if the user
    /// `named` it for this session, so that the agent does not work in a folder nobody chose.
    fn leave_deleted_folder(&mut self, named: bool, cx: &mut Context<Self>) {
        let Some(folder) = self.selected_folder.clone() else {
            self.fill_folder(cx);
            return;
        };
        let fs = self.app_state.fs.clone();
        self._restore_folder = cx.spawn(async move |this, cx| {
            if fs.is_dir(&folder).await {
                return;
            }
            this.update(cx, |this, cx| {
                this.folders.retain(|existing| existing != &folder);
                if this.selected_folder.as_ref() == Some(&folder) {
                    this.forget_failed_fetch();
                    this.selected_folder = None;
                    this.checkout_mode = CheckoutMode::Local;
                    this.selected_worktree = None;
                    this.checkouts = FolderCheckouts::default();
                    this.checkouts_folder = None;
                    if named {
                        this.error = Some(
                            format!("{} is gone. Choose another folder.", folder.display()).into(),
                        );
                    } else {
                        let code_window = this
                            .code_window
                            .filter(|code_window| cx.windows().contains(code_window));
                        if let Some(code_window) = code_window {
                            this.add_folders(folders_of_window(code_window, cx), cx);
                        }
                        this.fill_folder(cx);
                    }
                }
                cx.notify();
            })
            .ok();
        });
    }

    /// The folders of the listed sessions, the one used last first.
    fn session_folders(&self, cx: &App) -> Vec<PathBuf> {
        let mut sessions = self
            .store
            .read(cx)
            .entries()
            .filter(|thread| !thread.archived)
            .collect::<Vec<_>>();
        sessions.sort_by_key(|thread| std::cmp::Reverse(thread.interacted_at));
        let mut seen = HashSet::new();
        sessions
            .into_iter()
            .filter(|thread| seen.insert(&thread.project))
            .map(|thread| thread.project.to_path_buf())
            .collect()
    }

    fn schedule_state_save(&mut self, cx: &mut Context<Self>) {
        self._save_state = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STATE_SAVE_DELAY).await;
            this.update(cx, |this, cx| this.save_state(cx)).ok();
        });
    }

    fn note_session_worked(&mut self, id: ThreadId, cx: &App) {
        let now = cx.background_executor().now();
        if let Some(session) = self.session_mut(id) {
            session.last_worked = now;
        }
    }

    fn wake_hibernated_session(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let Some(session) = self.session(id) else {
            return;
        };
        if !session.thread.read(cx).is_hibernated() {
            return;
        }
        let thread = session.thread.clone();
        self.note_session_worked(id, cx);
        thread.update(cx, |thread, cx| thread.wake(cx));
        if self.session_load.as_ref().is_some_and(|load| load.id == id) {
            self.session_load = None;
        }
        self.schedule_hibernation(cx);
    }

    fn active_session_on_screen(&self, id: ThreadId) -> bool {
        self.window_visible && self.active_session == Some(id)
    }

    fn sync_on_screen(&mut self, cx: &mut Context<Self>) {
        let active = self.active_session;
        let visible = self.window_visible;
        for session in &mut self.sessions {
            let on_screen = visible && active == Some(session.id);
            session
                .thread
                .update(cx, |thread, cx| thread.set_on_screen(on_screen, cx));
        }
    }

    fn idle_timeout(&self, id: ThreadId) -> Option<Duration> {
        if self.active_session_on_screen(id) {
            None
        } else if self.active_session == Some(id) {
            Some(ACTIVE_AGENT_IDLE_TIMEOUT)
        } else {
            Some(AGENT_IDLE_TIMEOUT)
        }
    }

    fn hibernation_wait(&self, cx: &App) -> Option<Duration> {
        let now = cx.background_executor().now();
        let deadline = self
            .sessions
            .iter()
            .filter_map(|session| {
                let timeout = self.idle_timeout(session.id)?;
                if !session.thread.read(cx).can_hibernate() {
                    return None;
                }
                Some(session.last_worked + timeout)
            })
            .min()?;
        Some(deadline.saturating_duration_since(now))
    }

    fn hibernate_idle_sessions(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let due = self
            .sessions
            .iter()
            .filter_map(|session| {
                let timeout = self.idle_timeout(session.id)?;
                let thread = session.thread.read(cx);
                (thread.can_hibernate() && session.last_worked + timeout <= now)
                    .then_some(session.id)
            })
            .collect::<Vec<_>>();
        for id in due {
            if let Some(session) = self.session(id) {
                let thread = session.thread.clone();
                thread.update(cx, |thread, _| thread.hibernate());
            }
        }
    }

    fn schedule_hibernation(&mut self, cx: &mut Context<Self>) {
        if self.hibernation_wait(cx).is_none() {
            self._hibernate = Task::ready(());
            return;
        }
        self._hibernate = cx.spawn(async move |this, cx| {
            while let Some(wait) = this
                .update(cx, |this, cx| this.hibernation_wait(cx))
                .ok()
                .flatten()
            {
                if !wait.is_zero() {
                    cx.background_executor().timer(wait).await;
                }
                if this
                    .update(cx, |this, cx| this.hibernate_idle_sessions(cx))
                    .is_err()
                {
                    break;
                }
            }
        });
    }

    fn save_state(&mut self, cx: &mut App) {
        // Before that, the window would save that it shows nothing.
        if !self.state_restored {
            return;
        }
        let mut drafts = Vec::new();
        let mut start_page_draft = ComposerDraft::new(
            self.prompt_editor.read(cx).text(cx),
            self.prompt_images.clone(),
        );
        for session in self.sessions.iter().rev() {
            if self.store.read(cx).entry(session.id).is_some() {
                drafts.push((session.id, session.unsent(cx).text_without_images()));
            } else {
                // The session is gone with the window, but not what the user wrote there.
                start_page_draft.append(session.unsent(cx));
            }
        }
        let mut collapsed_projects = self
            .sidebar
            .read(cx)
            .collapsed_projects()
            .iter()
            .map(|project| project.to_path_buf())
            .collect::<Vec<_>>();
        collapsed_projects.sort();
        let state = WindowState {
            active_session: self.active_session,
            folder: self.selected_folder.clone().or_else(|| {
                let state = self.store.read(cx).window_state()?;
                state.folder.clone()
            }),
            draft: start_page_draft.text_without_images(),
            collapsed_projects,
        };
        self.store.update(cx, |store, cx| {
            for (id, draft) in drafts {
                store.set_draft(id, draft, cx);
            }
            store.save_window_state(state);
        });
    }

    fn set_code_window(
        &mut self,
        code_window: Option<AnyWindowHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.code_window = code_window;
        self.show_pictures_of_code_window(window, cx);
    }

    fn show_pictures_of_code_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(code_window) = self
            .code_window
            .filter(|code_window| cx.windows().contains(code_window))
        else {
            return;
        };
        workspace::show_background_images_of(code_window.window_id(), window, cx);
    }

    fn add_folders(&mut self, folders: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(first) = folders.first().cloned() else {
            return;
        };
        self.new_session_follows = None;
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
        self.new_session_follows = None;
        if !self.folders.contains(&folder) {
            self.folders.insert(0, folder.clone());
        }
        // Reading the same folder again, as after each start, keeps what the composer shows
        // until the new listing arrives.
        if self.selected_folder.as_ref() != Some(&folder) {
            self.error = None;
            self.failed_fetch = None;
            self.refused_worktree = None;
            if self.checkout_mode == CheckoutMode::ExistingWorktree {
                self.checkout_mode = CheckoutMode::Local;
            }
            self.selected_worktree = None;
            let was_repository = self.checkouts.is_repository;
            self.checkouts = FolderCheckouts {
                is_repository: was_repository,
                ..Default::default()
            };
            self.checkouts_folder = None;
            self.model_probes.clear();
            self.probed_model_harnesses.clear();
            self.unanswered_efforts.clear();
        }
        self.selected_folder = Some(folder.clone());
        cx.notify();
        self.schedule_state_save(cx);
        self.fetch_effort_unasked(cx);
        self.read_checkouts(folder, cx);
        cx.notify();
    }

    /// Reads which worktrees the folder's repository has, for the start page.
    fn read_checkouts(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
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
                    let worktrees_changed = this.checkouts_folder.as_ref() == Some(&folder)
                        && this.checkouts.worktrees != checkouts.worktrees;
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
                    Some((this.window_handle, worktrees_changed))
                })
                .ok()
                .flatten();
            if let Some((window_handle, worktrees_changed)) = window_handle {
                cx.update_window(window_handle, |_, window, cx| {
                    this.update(cx, |this, cx| {
                        this.sync_worktree_form(window, cx);
                        // The form says which worktree holds a branch or a folder.
                        if worktrees_changed && let Some(form) = this.worktree_form.clone() {
                            form.update(cx, |form, cx| {
                                if let Some(repository) = form.repository().cloned() {
                                    form.select_repository(repository, window, cx);
                                }
                            });
                        }
                    })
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
            .push(cx.observe(&form, Self::forget_problems_after_edit));
        self.worktree_form = Some(form.clone());
        form
    }

    fn forget_failed_fetch(&mut self) {
        if self.failed_fetch.take().is_some() {
            self.error = None;
        }
    }

    fn forget_problems_after_edit(
        &mut self,
        form: Entity<NewWorktreeForm>,
        cx: &mut Context<Self>,
    ) {
        let form = form.read(cx);
        if !form.is_settled() {
            return;
        }
        let request = form.request(cx);
        if let Some(failed) = &self.failed_fetch
            && request.as_ref().ok() != Some(failed)
        {
            self.forget_failed_fetch();
            cx.notify();
        }
        if self
            .refused_worktree
            .as_ref()
            .is_some_and(|refused| *refused != request)
        {
            self.refused_worktree = None;
            self.error = None;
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

    fn detect_harnesses_on_activation(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let all_found =
            self.harnesses_detected && self.installed.iter().all(|(_, command)| command.is_some());
        let is_recent = self.harnesses_searched_at.is_some_and(|searched_at| {
            now.saturating_duration_since(searched_at) < HARNESS_SEARCH_MAX_AGE
        });
        if all_found && is_recent {
            return;
        }
        self.detect_harnesses(cx);
    }

    /// Finds which harnesses are installed. Their subscription usage is not
    /// fetched here: only harnesses with a live session are watched.
    fn detect_harnesses(&mut self, cx: &mut Context<Self>) {
        if shell_environment::is_pending(cx) {
            return;
        }
        let search_path = self.services.search_path.clone();
        let environment = self.services.usage_environment.clone();
        self._detect_harnesses = cx.spawn(async move |this, cx| {
            let (installed, versions, sign_ins) = cx
                .background_spawn(async move {
                    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
                    let installed = Harness::ALL
                        .iter()
                        .map(|harness| {
                            let command = harness.acp_command(|program| {
                                harness::find_program(program, search_path.clone(), &cwd)
                            });
                            (*harness, command)
                        })
                        .collect::<Vec<_>>();
                    let versions = installed
                        .iter()
                        .filter_map(|(harness, command)| {
                            Some((*harness, harness::installed_version(command.as_ref()?)))
                        })
                        .collect();
                    let sign_ins = Harness::ALL
                        .iter()
                        .filter_map(|harness| {
                            Some((*harness, sign_in_changed_at(*harness, &environment)?))
                        })
                        .collect();
                    (installed, versions, sign_ins)
                })
                .await;
            let resumed = this
                .update(cx, |this, cx| {
                    this.mark_opening("agents found");
                    let installed_changed = this.installed != installed || !this.harnesses_detected;
                    this.installed = installed;
                    this.agent_versions = versions;
                    this.sign_ins_changed_at = sign_ins;
                    this.harnesses_detected = true;
                    this.harnesses_searched_at = Some(cx.background_executor().now());
                    this.log_agents_found();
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
                        this.forget_model_probe(previous_harness);
                        this.forget_model_probe(this.selected_harness);
                    }
                    if installed_changed || selected_changed {
                        cx.notify();
                    }
                    if this.is_installed(this.selected_harness)
                        && this.error == Some(missing_harness_message(previous_harness))
                    {
                        this.error = None;
                        cx.notify();
                    }
                    this.start_waiting_agent(cx);
                    std::mem::take(&mut this.start_when_detected).then_some(this.window_handle)
                })
                .ok()
                .flatten();
            if let Some(window_handle) = resumed {
                cx.update_window(window_handle, |_, window, cx| {
                    this.update(cx, |this, cx| {
                        // The user may have gone on to another session meanwhile.
                        this.start_composed_session(BaseFetch::FromRemote, window, cx);
                    })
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
            self.forget_model_probe(self.selected_harness);
            self.forget_model_probe(harness);
        }
        self.selected_harness = harness;
        self.new_session_follows = None;
        self.error = None;
        self.failed_fetch = None;
        self.paint_prompt_keywords(cx);
        remember(
            LAST_HARNESS_KEY.to_string(),
            harness.program().to_string(),
            cx,
        );
        self.fetch_effort_unasked(cx);
        cx.notify();
    }

    fn remember_model(&mut self, harness: Harness, model: SharedString, cx: &mut Context<Self>) {
        if self.remembered_models.get(&harness) != Some(&model) {
            remember(model_key(harness), model.to_string(), cx);
            self.remembered_models.insert(harness, model);
            self.forget_model_label(harness, cx);
        }
        self.remember_model_label(harness, cx);
    }

    fn remember_model_label(&mut self, harness: Harness, cx: &mut Context<Self>) {
        let Some(model) = self.remembered_models.get(&harness) else {
            return;
        };
        let Some(catalog) = self
            .model_catalogs
            .get(&harness)
            .filter(|catalog| catalog.choices.iter().any(|choice| &choice.value == model))
        else {
            return;
        };
        let label = model_button_label(&catalog.choices, model).text();
        if self.remembered_model_labels.get(&harness) == Some(&label) {
            return;
        }
        remember(model_label_key(harness), label.to_string(), cx);
        self.remembered_model_labels.insert(harness, label);
    }

    fn forget_model_label(&mut self, harness: Harness, cx: &mut Context<Self>) {
        if self.remembered_model_labels.remove(&harness).is_some() {
            forget(model_label_key(harness), cx);
        }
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
                self.forget_model_label(harness, cx);
            }
        } else {
            self.remember_model(harness, value, cx);
        }
        self.refresh_open_effort_menu(cx);
        self.fetch_effort_unasked(cx);
        cx.notify();
    }

    fn choose_start_effort(
        &mut self,
        harness: Harness,
        value: SharedString,
        cx: &mut Context<Self>,
    ) {
        self.forget_failed_fetch();
        remember(effort_key(harness), value.to_string(), cx);
        self.remembered_efforts.insert(harness, value);
        cx.notify();
    }

    fn selected_model(&self, harness: Harness) -> Option<SharedString> {
        let catalog = self.model_catalogs.get(&harness);
        self.start_model(harness, catalog)
            .cloned()
            .or_else(|| catalog.map(|catalog| catalog.current.clone()))
    }

    fn chosen_model_option(&self, harness: Harness) -> Option<ThreadOption> {
        let catalog = self.model_catalogs.get(&harness)?;
        let chosen = self.remembered_models.get(&harness)?;
        let choice = catalog
            .choices
            .iter()
            .find(|choice| choice.value == *chosen || choice.name == *chosen)?;
        Some(ThreadOption {
            current: choice.value.clone(),
            ..catalog.clone()
        })
    }

    fn known_effort<'a>(
        &self,
        harness: Harness,
        model: &SharedString,
        cx: &'a App,
    ) -> Option<&'a Option<ThreadOption>> {
        self.store
            .read(cx)
            .model_catalog(harness)?
            .efforts
            .get(model)
    }

    fn level_name(&self, harness: Harness, level: &SharedString, cx: &App) -> SharedString {
        self.store
            .read(cx)
            .model_catalog(harness)
            .into_iter()
            .flat_map(|catalog| catalog.efforts.values().flatten())
            .flat_map(|levels| &levels.choices)
            .find(|choice| choice.value == *level)
            .map_or_else(|| level.clone(), |choice| choice.name.clone())
    }

    fn start_effort(&self, harness: Harness, cx: &App) -> Option<StartEffort> {
        if self.harnesses_detected && !self.is_installed(harness) {
            return None;
        }
        let picked = self.remembered_efforts.get(&harness);
        let known = self
            .selected_model(harness)
            .and_then(|model| self.known_effort(harness, &model, cx));
        let Some(levels) = known else {
            let label = picked.map_or_else(
                || "Effort".into(),
                |picked| self.level_name(harness, picked, cx),
            );
            return Some(StartEffort {
                label,
                levels: None,
            });
        };
        let mut levels = levels.clone()?;
        if let Some(picked) = picked
            && levels.choices.iter().any(|choice| choice.value == *picked)
        {
            levels.current = picked.clone();
        }
        Some(StartEffort {
            label: levels.current_name(),
            levels: Some(levels),
        })
    }

    fn effort_status(&self, harness: Harness) -> &'static str {
        let has_failed = self.failed_model_probes.contains_key(&harness)
            || self
                .selected_model(harness)
                .is_some_and(|model| self.unanswered_efforts.contains(&(harness, model)));
        if has_failed && !self.model_probes.contains_key(&harness) {
            "Could not load the levels"
        } else {
            "Loading levels…"
        }
    }

    fn start_effort_menu_builder(
        weak_this: WeakEntity<Self>,
        harness: Harness,
        levels: Option<ThreadOption>,
        status: &'static str,
    ) -> Rc<dyn Fn(&mut Window, &mut App) -> Option<Entity<ContextMenu>>> {
        Rc::new(move |window, cx| {
            let weak_this = weak_this.clone();
            let levels = levels.clone();
            Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                let Some(levels) = levels else {
                    return menu.item(ContextMenuEntry::new(status).disabled(true));
                };
                let current = levels.current;
                for choice in levels.choices {
                    let weak_this = weak_this.clone();
                    let is_current = choice.value == current;
                    let value = choice.value;
                    menu = menu.toggleable_entry(
                        choice.name,
                        is_current,
                        IconPosition::Start,
                        None,
                        move |_, cx| {
                            weak_this
                                .update(cx, |this, cx| {
                                    this.choose_start_effort(harness, value.clone(), cx)
                                })
                                .ok();
                        },
                    );
                }
                menu
            }))
        })
    }

    fn refresh_start_effort_menu(&self, window: &mut Window, cx: &mut Context<Self>) {
        let harness = self.selected_harness;
        let Some(effort) = self.start_effort(harness, cx) else {
            self.effort_menu.hide(cx);
            return;
        };
        let builder = Self::start_effort_menu_builder(
            cx.weak_entity(),
            harness,
            effort.levels,
            self.effort_status(harness),
        );
        self.is_effort_menu_refreshing.set(true);
        self.effort_menu.refresh_menu(window, cx, builder);
        self.is_effort_menu_refreshing.set(false);
    }

    fn refresh_open_effort_menu(&self, cx: &mut Context<Self>) {
        if !self.effort_menu.is_deployed() {
            return;
        }
        let weak_this = cx.weak_entity();
        let window_handle = self.window_handle;
        cx.defer(move |cx| {
            cx.update_window(window_handle, |_, window, cx| {
                weak_this
                    .update(cx, |this, cx| this.refresh_start_effort_menu(window, cx))
                    .ok();
            })
            .log_err();
        });
    }

    fn ensure_effort_levels(&mut self, cx: &mut Context<Self>) {
        let harness = self.selected_harness;
        match self.selected_model(harness) {
            Some(model) if self.model_catalogs.contains_key(&harness) => {
                self.unanswered_efforts.remove(&(harness, model));
                self.fetch_effort(harness, cx);
            }
            Some(_) | None => self.fetch_models(harness, OPENED_MODELS_MAX_AGE, cx),
        }
        if self.model_probes.contains_key(&harness) {
            self.refresh_open_effort_menu(cx);
        }
    }

    fn start_model_option(&self, harness: Harness, catalog: Option<&ThreadOption>) -> ThreadOption {
        #[cfg(test)]
        self.model_lists_built.set(self.model_lists_built.get() + 1);
        let remembered = self.start_model(harness, catalog);
        let names_its_default = catalog.is_some_and(|catalog| {
            catalog
                .choices
                .iter()
                .any(|choice| choice.value == AGENTS_DEFAULT_MODEL)
        });
        let mut choices = Vec::new();
        if !names_its_default {
            choices.push(OptionChoice {
                value: DEFAULT_MODEL_VALUE.into(),
                name: DEFAULT_MODEL_LABEL.into(),
                description: None,
                group: None,
            });
        }
        if let Some(catalog) = catalog {
            choices.extend(catalog.choices.iter().cloned());
        } else if let Some(remembered) = remembered
            && !remembered.is_empty()
            && !choices.iter().any(|choice| &choice.value == remembered)
        {
            choices.push(OptionChoice {
                value: SharedString::clone(remembered),
                name: SharedString::clone(
                    self.remembered_model_labels
                        .get(&harness)
                        .unwrap_or(remembered),
                ),
                description: None,
                group: None,
            });
        }
        let current = match remembered {
            Some(remembered) if !remembered.is_empty() => SharedString::clone(remembered),
            _ => catalog
                .filter(|catalog| lists_model(catalog, &catalog.current))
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
            let Some(remembered) = self.start_model(harness, None) else {
                return DEFAULT_MODEL_LABEL.into();
            };
            return SharedString::clone(
                self.remembered_model_labels
                    .get(&harness)
                    .unwrap_or(remembered),
            );
        };
        let value = self
            .start_model(harness, Some(catalog))
            .unwrap_or(&catalog.current);
        if !lists_model(catalog, value) {
            return DEFAULT_MODEL_LABEL.into();
        }
        model_button_label(&catalog.choices, value).text()
    }

    /// The model the user picked for `harness`. One the agent does not list any more is kept, as
    /// it may come back with another account, but the session starts with the agent's own.
    fn start_model(
        &self,
        harness: Harness,
        catalog: Option<&ThreadOption>,
    ) -> Option<&SharedString> {
        self.remembered_models.get(&harness).filter(|model| {
            (harness != Harness::Omp || thread::omp::is_offered_model(model))
                && catalog.is_none_or(|catalog| lists_model(catalog, model))
        })
    }

    fn is_loading_models(&self, harness: Harness) -> bool {
        if self.model_catalogs.contains_key(&harness) {
            return false;
        }
        let will_be_probed = !self.probed_model_harnesses.contains(&harness)
            && self.selected_folder.is_some()
            && self.agent_command(harness).is_some();
        self.model_probes.contains_key(&harness) || will_be_probed
    }

    fn start_model_menu_builder(
        weak_this: WeakEntity<Self>,
        harness: Harness,
    ) -> Rc<dyn Fn(&mut Window, &mut App) -> Option<Entity<Picker<ModelPickerDelegate>>>> {
        Rc::new(move |window, cx| {
            let (option, current, is_loading, problem) = weak_this
                .read_with(cx, |this, _| {
                    let option =
                        this.start_model_option(harness, this.model_catalogs.get(&harness));
                    let current = option.current.clone();
                    let is_loading = this.is_loading_models(harness);
                    let problem = this.models_problem(harness);
                    (option, current, is_loading, problem)
                })
                .ok()?;
            let weak_this_for_pick = weak_this.clone();
            let on_pick: OnPick = Rc::new(move |value, _window, cx| {
                weak_this_for_pick
                    .update(cx, |this, cx| this.choose_start_model(harness, value, cx))
                    .ok();
            });
            let weak_this_for_retry = weak_this.clone();
            let problem = problem.map(|text| ModelsProblem {
                text,
                on_retry: Rc::new(move |cx| {
                    let weak_this = weak_this_for_retry.clone();
                    // Deferred because the list that is clicked is drawn anew.
                    cx.defer(move |cx| {
                        weak_this
                            .update(cx, |this, cx| this.retry_models(harness, cx))
                            .ok();
                    });
                }),
            });
            let delegate = ModelPickerDelegate::picking(&option, current, on_pick)
                .loading(is_loading)
                .problem(problem);
            Some(cx.new(|cx| {
                Picker::list(delegate, window, cx)
                    .popover()
                    .initial_width(rems(26.))
                    .max_height(rems(28.))
            }))
        })
    }

    fn refresh_open_model_menu(&self, cx: &mut Context<Self>) {
        if !self.model_menu.is_deployed() {
            return;
        }
        let weak_this = cx.weak_entity();
        let window_handle = self.window_handle;
        let model_menu = self.model_menu.clone();
        let is_refreshing = self.is_model_menu_refreshing.clone();
        cx.defer(move |cx| {
            cx.update_window(window_handle, |_, window, cx| {
                let Ok(harness) = weak_this.read_with(cx, |this, _| this.selected_harness) else {
                    return;
                };
                let builder = AgentsWindow::start_model_menu_builder(weak_this.clone(), harness);
                is_refreshing.set(true);
                model_menu.refresh_menu(window, cx, builder);
                is_refreshing.set(false);
            })
            .log_err();
        });
    }

    fn forget_model_probe(&mut self, harness: Harness) {
        if !self.model_probes.contains_key(&harness) {
            self.probed_model_harnesses.remove(&harness);
        }
    }

    /// Whether the models of `harness` were listed by another version of it or longer ago than
    /// `max_age`.
    fn are_models_stale(&self, harness: Harness, max_age: Duration, cx: &App) -> bool {
        let Some(catalog) = self.store.read(cx).model_catalog(harness) else {
            return true;
        };
        let version = self.agent_versions.get(&harness);
        let age = Utc::now().signed_duration_since(catalog.fetched_at);
        version.is_some_and(|version| *version != catalog.agent_version)
            // A time to come is of a clock that was wrong.
            || age.to_std().map_or(true, |age| {
                let sign_in = self.sign_ins_changed_at.get(&harness);
                let is_changed = sign_in.is_some_and(|sign_in| *sign_in > catalog.fetched_at);
                let is_elsewhere = self
                    .selected_folder
                    .as_ref()
                    .is_some_and(|folder| *folder != catalog.directory);
                age > max_age || (is_changed || is_elsewhere) && age > CHANGED_MODELS_MAX_AGE
            })
    }

    /// Fetches the models and levels of the chosen agent while the start page shows, if they are
    /// missing or old, and the missing models of the others. What is shown stays until the agent
    /// answers.
    fn keep_models_fresh(&mut self, cx: &mut Context<Self>) {
        if !self.may_probe_unasked() {
            return;
        }
        let harness = self.selected_harness;
        if !self.has_failed_lately(harness, cx) && !self.model_menu.is_deployed() {
            self.fetch_models(harness, MODELS_MAX_AGE, cx);
        }
        self.fetch_effort_unasked(cx);
        self.list_models_of_other_agents(cx);
    }

    fn may_probe_unasked(&self) -> bool {
        self.is_window_active
            && self.active_session.is_none()
            && self.state_restored
            && !self.starting
    }

    fn has_failed_lately(&self, harness: Harness, cx: &App) -> bool {
        self.failed_model_probes
            .get(&harness)
            .is_some_and(|failed| {
                let now = cx.background_executor().now();
                now.duration_since(failed.failed_at) < failed.retry_delay()
            })
    }

    fn fetch_effort_unasked(&mut self, cx: &mut Context<Self>) {
        let harness = self.selected_harness;
        if (self.may_probe_unasked() || self.effort_menu.is_deployed())
            && !self.has_failed_lately(harness, cx)
        {
            self.fetch_effort(harness, cx);
        }
    }

    fn list_models_of_other_agents(&mut self, cx: &mut Context<Self>) {
        if !self.may_probe_unasked() {
            return;
        }
        let selected = self.selected_harness;
        let is_selected_settled = self.model_catalogs.contains_key(&selected)
            || self.failed_model_probes.contains_key(&selected)
            || !self.is_installed(selected);
        if !is_selected_settled {
            return;
        }
        for harness in Harness::ALL {
            if harness != selected
                && !self.model_catalogs.contains_key(&harness)
                && !self.has_failed_lately(harness, cx)
            {
                self.fetch_models(harness, MODELS_MAX_AGE, cx);
            }
        }
    }

    fn ensure_model_catalog(&mut self, cx: &mut Context<Self>) {
        self.is_model_menu_waiting = false;
        self.fetch_models(self.selected_harness, OPENED_MODELS_MAX_AGE, cx);
    }

    fn retry_models(&mut self, harness: Harness, cx: &mut Context<Self>) {
        if self.selected_harness != harness {
            return;
        }
        self.failed_model_probes.remove(&harness);
        self.fetch_models(harness, Duration::ZERO, cx);
        self.is_model_menu_waiting = true;
        self.refresh_open_model_menu(cx);
    }

    /// What the list of models says of the last try to fetch it, if that failed.
    fn models_problem(&self, harness: Harness) -> Option<SharedString> {
        let failed = self.failed_model_probes.get(&harness)?;
        let error = &failed.error;
        let has_models = self.model_catalogs.contains_key(&harness);
        let name = harness.name();
        Some(
            match (failed.needs_sign_in, has_models) {
                (true, false) => format!("Start a session to sign in to {name}"),
                (true, true) => format!("Not updated: start a session to sign in to {name}"),
                (false, false) => format!("Could not load the models: {error}"),
                (false, true) => format!("Not updated: {error}"),
            }
            .into(),
        )
    }

    fn fetch_models(&mut self, harness: Harness, max_age: Duration, cx: &mut Context<Self>) {
        if self.model_catalogs.contains_key(&harness)
            && !self.are_models_stale(harness, max_age, cx)
        {
            return;
        }
        let model = match harness {
            Harness::KiroCli => None,
            Harness::Omp | Harness::ClaudeCode | Harness::Codex => self
                .start_model(harness, self.model_catalogs.get(&harness))
                .cloned(),
        };
        self.probe_agent(harness, model, true, cx);
    }

    fn fetch_effort(&mut self, harness: Harness, cx: &mut Context<Self>) {
        if !self.model_catalogs.contains_key(&harness) {
            return;
        }
        let Some(model) = self.selected_model(harness) else {
            return;
        };
        if self.known_effort(harness, &model, cx).is_some()
            || self.unanswered_efforts.contains(&(harness, model.clone()))
        {
            return;
        }
        self.probe_agent(harness, Some(model), false, cx);
    }

    fn probe_agent(
        &mut self,
        harness: Harness,
        model: Option<SharedString>,
        lists_models: bool,
        cx: &mut Context<Self>,
    ) {
        if self
            .model_probes
            .get(&harness)
            .is_some_and(|probe| probe.lists_models || !lists_models)
        {
            return;
        }
        let Some(mut command) = self.agent_command(harness).cloned() else {
            return;
        };
        let Some(directory) = self.selected_folder.clone() else {
            return;
        };
        if harness == Harness::Omp {
            // omp can't delete a session, so the one of the probe is kept out of its history.
            let sessions = std::env::temp_dir().join("flint-omp-model-lists");
            command.arguments.splice(
                0..0,
                [
                    "--session-dir".to_string(),
                    sessions.to_string_lossy().into_owned(),
                ],
            );
        }
        let launcher = self.services.launcher.clone();
        let client_version = release_channel::AppVersion::global(cx).to_string();
        let executor = cx.background_executor().clone();
        let has_models = self.model_catalogs.contains_key(&harness);
        let is_retry = lists_models && !self.probed_model_harnesses.insert(harness);
        let task = cx.spawn(async move |this, cx| {
            let offer = thread::probe_model_option(
                harness,
                command,
                directory.clone(),
                model.clone(),
                client_version,
                launcher,
                &executor,
            )
            .await
            .and_then(|offer| {
                offer
                    .filter(|offer| !offer.models.choices.is_empty())
                    .context("the agent lists no models")
            });
            this.update(cx, |this, cx| {
                this.finish_probe(harness, model, offer, directory, cx)
            })
            .ok();
        });
        self.model_probes.insert(
            harness,
            ModelProbe {
                lists_models,
                _task: task,
            },
        );
        if is_retry && !has_models && harness == self.selected_harness {
            self.refresh_open_model_menu(cx);
        }
        cx.notify();
    }

    fn finish_probe(
        &mut self,
        harness: Harness,
        asked: Option<SharedString>,
        offer: anyhow::Result<AgentOffer>,
        directory: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let Some(probe) = self.model_probes.remove(&harness) else {
            return;
        };
        // A list the user looks at stays as it is until it is opened again.
        let shows_models = self.model_catalogs.contains_key(&harness);
        match offer {
            Ok(offer) => {
                self.failed_model_probes.remove(&harness);
                if let Some(access) = &offer.access {
                    self.start_modes.learn(harness, access, cx);
                }
                if probe.lists_models {
                    self.keep_models(harness, offer.models, directory, cx);
                }
                if !offer.effort_model.is_empty() {
                    self.learn_effort(harness, offer.effort_model, offer.effort, cx);
                }
                if let Some(asked) = asked
                    && self.known_effort(harness, &asked, cx).is_none()
                {
                    self.unanswered_efforts.insert((harness, asked));
                }
            }
            Err(error) => {
                log::warn!("{} did not list its models: {error:#}", harness.name());
                let failures = self
                    .failed_model_probes
                    .get(&harness)
                    .map_or(0, |failed| failed.failures);
                self.failed_model_probes.insert(
                    harness,
                    FailedModelProbe {
                        needs_sign_in: error.downcast_ref::<thread::SignInRequired>().is_some(),
                        error: format!("{error:#}").into(),
                        failed_at: cx.background_executor().now(),
                        failures: failures.saturating_add(1),
                    },
                );
            }
        }
        if harness == self.selected_harness
            && probe.lists_models
            && (!shows_models || std::mem::take(&mut self.is_model_menu_waiting))
        {
            self.refresh_open_model_menu(cx);
        }
        self.refresh_open_effort_menu(cx);
        self.fetch_effort_unasked(cx);
        self.list_models_of_other_agents(cx);
        cx.notify();
    }

    fn keep_models(
        &mut self,
        harness: Harness,
        models: ThreadOption,
        directory: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let agent_version = self
            .agent_versions
            .get(&harness)
            .cloned()
            .unwrap_or_default();
        let mut efforts = self
            .store
            .read(cx)
            .model_catalog(harness)
            .filter(|catalog| catalog.agent_version == agent_version)
            .map(|catalog| catalog.efforts.clone())
            .unwrap_or_default();
        efforts.retain(|model, _| *model == models.current || lists_model(&models, model));
        let catalog = ModelCatalog {
            models: models.clone(),
            efforts,
            agent_version,
            directory,
            fetched_at: Utc::now(),
        };
        self.store
            .update(cx, |store, _| store.save_model_catalog(harness, catalog));
        if harness == self.selected_harness {
            self.log_models_listed();
        }
        if self.model_catalogs.get(&harness) != Some(&models) {
            self.model_catalogs.insert(harness, models);
            self.remember_model_label(harness, cx);
            cx.notify();
        }
    }

    fn learn_effort(
        &mut self,
        harness: Harness,
        model: SharedString,
        effort: Option<ThreadOption>,
        cx: &mut Context<Self>,
    ) {
        let Some(catalog) = self.store.read(cx).model_catalog(harness) else {
            return;
        };
        if catalog.efforts.get(&model) == Some(&effort) {
            return;
        }
        let mut catalog = catalog.clone();
        self.unanswered_efforts.remove(&(harness, model.clone()));
        catalog.efforts.insert(model, effort);
        self.store
            .update(cx, |store, _| store.save_model_catalog(harness, catalog));
        self.refresh_open_effort_menu(cx);
        cx.notify();
    }

    /// Remembers the model when the user picks another one inside a session.
    fn note_session_model(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let Some(session) = self.sessions.iter_mut().find(|session| session.id == id) else {
            return;
        };
        let harness = session.harness;
        let directory = session.project.to_path_buf();
        let thread = session.thread.read(cx);
        let is_opened = thread.session_id() == session.opened_session.as_deref();
        let option = thread.option(OptionCategory::Model).cloned();
        let offered_effort = thread.offered_effort();
        if let Some(access) = thread.access_option() {
            self.start_modes.learn(harness, access, cx);
        }
        let model = thread.chosen_model();
        let previous = if model == session.model {
            None
        } else {
            Some(std::mem::replace(&mut session.model, model.clone()))
        };
        if let Some(option) = option.as_ref()
            && !option.choices.is_empty()
            && (self.model_catalogs.get(&harness) != Some(option)
                || self.are_models_stale(harness, OPENED_MODELS_MAX_AGE, cx))
        {
            self.keep_models(harness, option.clone(), directory, cx);
        }
        if let Some((model, effort)) = offered_effort {
            self.learn_effort(harness, model, effort, cx);
        }
        let Some(previous) = previous else {
            return;
        };
        // The first model a session reports is the one it started with, not one the user picked,
        // and so is the one of another session the agent opens.
        if previous.is_none() || !is_opened {
            return;
        }
        if let Some(model) =
            model.filter(|model| harness != Harness::Omp || thread::omp::is_offered_model(model))
        {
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
        self.session(self.active_session?)
    }

    /// The session `id`, if its agent runs.
    fn session(&self, id: ThreadId) -> Option<&AgentSession> {
        self.sessions.iter().find(|session| session.id == id)
    }

    fn session_mut(&mut self, id: ThreadId) -> Option<&mut AgentSession> {
        self.sessions.iter_mut().find(|session| session.id == id)
    }

    /// What the session of `thread` is called now: `/clear` and `/resume` turn to another one.
    fn session_of(&self, thread: &Entity<AgentThread>) -> Option<ThreadId> {
        self.sessions
            .iter()
            .find(|session| session.thread == *thread)
            .map(|session| session.id)
    }

    /// Sessions in the order the sidebar lists them: grouped by project, the project that got
    /// its first session first, and in it the session the user turned to last first.
    fn sessions_in_sidebar_order(&self, cx: &App) -> Vec<SessionSummary> {
        let live_ids = self
            .sessions
            .iter()
            .map(|session| session.id)
            .collect::<HashSet<_>>();
        let store = self.store.read(cx);
        let mut project_starts = HashMap::<Arc<Path>, DateTime<Utc>>::new();
        let live = self
            .sessions
            .iter()
            .map(|session| (&session.project, session.history.created_at));
        let stored = store
            .entries()
            .map(|thread| (&thread.project, thread.created_at));
        for (project, created_at) in live.chain(stored) {
            project_starts
                .entry(project.clone())
                .and_modify(|start| *start = (*start).min(created_at))
                .or_insert(created_at);
        }

        let mut summaries = self
            .sessions
            .iter()
            .map(|session| self.session_summary(session, cx))
            .chain(
                store
                    .entries()
                    .filter(|thread| !thread.archived && !live_ids.contains(&thread.id))
                    .map(SessionSummary::stored),
            )
            .map(|summary| (project_starts.get(&summary.project), summary))
            .collect::<Vec<_>>();
        summaries.sort_by(|(left_start, left), (right_start, right)| {
            left_start
                .cmp(right_start)
                .then_with(|| left.project.cmp(&right.project))
                .then_with(|| right.last_interaction.cmp(&left.last_interaction))
                .then_with(|| left.id.cmp(&right.id))
        });
        summaries.into_iter().map(|(_, summary)| summary).collect()
    }

    fn session_summary(&self, session: &AgentSession, cx: &App) -> SessionSummary {
        let thread = session.thread.read(cx);
        // Until its agent has loaded the conversation, the session counts as it was left.
        let is_loaded = thread.status != ThreadStatus::Starting && thread.session_id().is_some();
        let stored = || {
            let stored = self.store.read(cx).entry(session.id)?;
            Some((stored.lines_added, stored.lines_removed))
        };
        // While changes are compared, the numbers stay as they are.
        let shown = || {
            let shown = self.sidebar.read(cx).summary(session.id)?;
            Some((shown.lines_added, shown.lines_removed))
        };
        let lines = if is_loaded {
            changed_lines(thread).or_else(shown).or_else(stored)
        } else {
            stored().or_else(|| changed_lines(thread))
        };
        let (lines_added, lines_removed) = lines.unwrap_or_default();
        SessionSummary {
            id: session.id,
            project: session.project.clone(),
            harness: session.harness,
            title: session.title(cx),
            status: match thread.status {
                ThreadStatus::Starting | ThreadStatus::Working { .. } => AgentThreadStatus::Running,
                ThreadStatus::NeedsApproval => AgentThreadStatus::WaitingForConfirmation,
                ThreadStatus::Failed(_) => AgentThreadStatus::Error,
                ThreadStatus::Idle if thread.last_turn_failed() => AgentThreadStatus::Error,
                ThreadStatus::Idle | ThreadStatus::Closed(_) => AgentThreadStatus::Completed,
            },
            activity: cx
                .try_global::<AgentActivity>()
                .and_then(|activity| activity.session_activity(session.activity_id)),
            worktree: match &session.working {
                // Named also when it is no linked worktree: it is not where the session started.
                Some(working) => Some(session_worktree(&working.folder, working.branch.as_ref())),
                None => session.worktree.clone(),
            },
            lines_added,
            lines_removed,
            last_interaction: session.history.last_interaction,
        }
    }

    fn sidebar_snapshot(&self, cx: &App) -> SidebarSnapshot {
        SidebarSnapshot {
            sessions: self.sessions_in_sidebar_order(cx),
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
                                | ActivityIndicatorKind::Failed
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
    fn sync_changed_session(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let changed = self
            .sessions
            .iter()
            .find(|session| session.id == id)
            .is_some_and(|session| {
                self.sidebar.read(cx).summary(id) != Some(&self.session_summary(session, cx))
            });
        if changed {
            self.sync_sidebar(cx);
            self.store_changed_lines(id, cx);
        }
    }

    /// Diffs can be worked out after the turn they belong to has ended.
    fn store_changed_lines(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let lines = self.session(id).and_then(|session| {
            let thread = session.thread.read(cx);
            let is_idle = thread.status == ThreadStatus::Idle && thread.session_id().is_some();
            is_idle.then(|| changed_lines(thread)).flatten()
        });
        if let Some((added, removed)) = lines {
            self.store.update(cx, |store, cx| {
                store.set_changed_lines(id, added, removed, cx)
            });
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
            AgentsSidebarEvent::Activate(id) => {
                self.restore_session(*id, cx);
                self.sidebar
                    .update(cx, |sidebar, cx| sidebar.close_history(cx));
                self.activate_session(Some(*id), window, cx);
            }
            AgentsSidebarEvent::Stop(id) => {
                if let Some(session) = self.sessions.iter().find(|session| session.id == *id) {
                    session.thread.update(cx, |thread, cx| thread.cancel(cx));
                }
            }
            AgentsSidebarEvent::Archive(id) => self.archive_session(*id, window, cx),
            AgentsSidebarEvent::Restore(id) => self.restore_session(*id, cx),
            AgentsSidebarEvent::Delete(id) => self.delete_session(*id, window, cx),
            AgentsSidebarEvent::Rename { id, title } => self.rename_session(*id, title.clone(), cx),
            AgentsSidebarEvent::OpenFolder(id) => self.open_session_folder_for(*id, window, cx),
            AgentsSidebarEvent::NewSession {
                project: Some(project),
            } => {
                self.select_folder(project.to_path_buf(), cx);
                self.leave_deleted_folder(true, cx);
                self.activate_session(None, window, cx);
            }
            AgentsSidebarEvent::NewSession { project: None } => {
                self.new_session(&NewSession, window, cx)
            }
            AgentsSidebarEvent::CollapsedProjectsChanged => self.schedule_state_save(cx),
            AgentsSidebarEvent::ToggleHistory => self.toggle_history(&ToggleHistory, window, cx),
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

    fn toggle_history(&mut self, _: &ToggleHistory, window: &mut Window, cx: &mut Context<Self>) {
        let history_was_open = self.sidebar.read(cx).shows_history();
        if self.sidebar_hidden {
            self.toggle_sidebar(&ToggleSidebar, window, cx);
            if history_was_open {
                self.sidebar
                    .update(cx, |sidebar, cx| sidebar.focus_filter(window, cx));
                return;
            }
        }
        let store = self.store.clone();
        let is_shown = self
            .sidebar
            .update(cx, |sidebar, cx| sidebar.toggle_history(&store, window, cx));
        if !is_shown {
            window.focus(&self.focus_handle(cx), cx);
        }
    }

    fn rename_selected_session(
        &mut self,
        _: &RenameSelectedSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.active_session else {
            return;
        };
        if self.sidebar.read(cx).shows_history() {
            if self.sidebar.focus_handle(cx).contains_focused(window, cx) {
                return;
            }
            self.toggle_history(&ToggleHistory, window, cx);
        }
        if self.sidebar_hidden {
            self.toggle_sidebar(&ToggleSidebar, window, cx);
        }
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.rename_session(id, window, cx));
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

    /// The width beside the sidebar.
    fn content_width(&self, window: &Window, cx: &App) -> Pixels {
        let gap = IslandMetrics::current(cx).column_gap;
        let sidebar = if self.sidebar_hidden {
            px(0.)
        } else {
            self.fitted_sidebar_width(window, cx) + gap
        };
        (window.viewport_size().width - gap * 2. - sidebar).max(px(0.))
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

    /// Shows the session and takes the keyboard there. Without an agent, it gets one that loads
    /// it.
    fn activate_session(
        &mut self,
        id: Option<ThreadId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = self.content_on_screen();
        let kept = id.and_then(|id| self.forget_unstarted_session(id, cx));
        self.visit_session(id, window, cx);
        if let Some(id) = id {
            self.load_session(id, window, cx);
            self.read_checkout(id, CHECKOUT_MAX_AGE, cx);
            self.hold_content_of(previous, kept, CONTENT_HOLD, cx);
        }
    }

    /// Lets a stored session that has failed before its agent ran be read again, because the user
    /// may have brought back the agent or the folder since. What was typed there is kept.
    fn forget_unstarted_session(
        &mut self,
        id: ThreadId,
        cx: &mut Context<Self>,
    ) -> Option<AgentSession> {
        let session = self.session(id)?;
        let thread = session.thread.read(cx);
        if thread.has_agent_command() || is_alive(&thread.status) {
            return None;
        }
        let draft = session.view.read(cx).composer_area.read(cx).draft(cx);
        let removed = self.stop_agent(id, cx);
        if !draft.images.is_empty() {
            self.early_drafts.insert(id, draft.clone());
        }
        let stored = draft.text_without_images();
        self.store
            .update(cx, |store, cx| store.set_draft(id, stored, cx));
        removed
    }

    /// The session whose conversation is on screen, `Some(None)` for the start page. It is not the
    /// active one while that is read.
    fn content_on_screen(&self) -> Option<Option<ThreadId>> {
        let shown = match &self.held_content {
            Some(held) => held.session,
            None => self.active_session,
        };
        match shown {
            Some(id) => {
                let is_present = self.session(id).is_some()
                    || self
                        .held_content
                        .as_ref()
                        .and_then(|held| held.kept_session.as_ref())
                        .is_some_and(|kept| kept.id == id);
                is_present.then_some(Some(id))
            }
            None => Some(None),
        }
    }

    /// The session whose conversation is drawn.
    fn content_session(&self) -> Option<&AgentSession> {
        let id = self.content_on_screen()??;
        self.session(id).or_else(|| {
            self.held_content
                .as_ref()?
                .kept_session
                .as_ref()
                .filter(|kept| kept.id == id)
        })
    }

    /// Keeps `previous`, which was on screen, there while the shown session is read, but not for
    /// longer than `duration`.
    fn hold_content_of(
        &mut self,
        previous: Option<Option<ThreadId>>,
        kept_session: Option<AgentSession>,
        duration: Duration,
        cx: &mut Context<Self>,
    ) {
        let is_read = self.session_load.is_some();
        let Some(previous) = previous.filter(|_| is_read) else {
            return;
        };
        self.held_content = Some(HeldContent {
            session: previous,
            kept_session,
            _release: cx.spawn(async move |this, cx| {
                cx.background_executor().timer(duration).await;
                this.update(cx, |this, cx| {
                    this.held_content = None;
                    cx.notify();
                })
                .ok();
            }),
        });
    }

    fn preview_session(
        &mut self,
        id: Option<ThreadId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = self.content_on_screen();
        self.show_session(id, false, window, cx);
        if let Some(previous) = previous
            && id.is_some_and(|id| self.session(id).is_none())
        {
            self.held_content = Some(HeldContent {
                session: previous,
                kept_session: None,
                _release: Task::ready(()),
            });
            cx.notify();
        }
    }

    fn visit_session(&mut self, id: Option<ThreadId>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = id {
            if let Some(activity_id) = self.session(id).map(|session| session.activity_id) {
                mark_visited(activity_id, cx);
            }
            self.recent_sessions.retain(|recent| *recent != id);
            self.recent_sessions.insert(0, id);
            self.new_session_follows = Some(id);
        }
        self.session_switcher = None;
        self.show_session(id, true, window, cx);
        let focus_handle = self.focus_handle(cx);
        window.focus(&focus_handle, cx);
        self.dismiss_seen_notification(window, cx);
    }

    /// Shows the session without taking the focus there or counting it as visited, so what it
    /// has to report stays marked. A preview reads a panel's files only once the session stays
    /// shown.
    fn show_session(
        &mut self,
        id: Option<ThreadId>,
        read_review: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        if let Some(previous) = self.active_session
            && Some(previous) != id
            && let Some(session) = self.session_mut(previous)
        {
            session.last_worked = now;
        }
        if let Some(id) = id
            && let Some(session) = self.session_mut(id)
        {
            session.last_worked = now;
        }
        self.active_session = id;
        self.session_load = None;
        self.held_content = None;
        self.sync_on_screen(cx);
        self.keep_early_enter(cx);
        self.schedule_state_save(cx);
        self.sync_sidebar(cx);
        self.schedule_hibernation(cx);
        self._review_refresh = None;
        if let Some(view) = id
            .and_then(|id| self.session(id))
            .map(|session| session.view.clone())
        {
            if read_review {
                view.update(cx, |view, cx| view.read_review_again(window, cx));
            } else if let Some(id) = id {
                self._review_refresh = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(PREVIEW_REVIEW_DELAY).await;
                    this.update_in(cx, |this, window, cx| {
                        if this.active_session == Some(id) {
                            view.update(cx, |view, cx| view.read_review_again(window, cx));
                        }
                    })
                    .ok();
                }));
            }
        }
        cx.notify();
    }

    /// Starts an agent that goes on in the stored session `id`, which is the one shown.
    fn load_session(&mut self, id: ThreadId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = self.session(id) {
            let hibernated = session.thread.read(cx).is_hibernated();
            let thread = session.thread.clone();
            if self.session_load.as_ref().is_some_and(|load| load.id == id) {
                self.session_load = None;
            }
            if hibernated {
                self.note_session_worked(id, cx);
                thread.update(cx, |thread, cx| thread.wake(cx));
                self.schedule_hibernation(cx);
            }
            return;
        }
        let Some(stored) = self.store.read(cx).entry(id).cloned() else {
            return;
        };
        if let Some(conversation) = self
            .stored_conversation
            .take()
            .filter(|conversation| conversation.id == id)
        {
            self.show_stored_session(stored, conversation.tail, window, cx);
            self.let_agent_wait(id, true);
            return;
        }
        let fs = self.app_state.fs.clone();
        let tail = self.store.read(cx).transcript(id, cx);
        let task = cx.spawn_in(window, async move |this, cx| {
            let (has_folder, tail) = futures::join!(fs.is_dir(&stored.directory), tail);
            this.update_in(cx, |this, window, cx| {
                this.mark_opening("conversation read");
                let harness = stored.harness;
                let command = this.agent_command(harness).cloned();
                let harness_known = this.harnesses_detected;
                let gone = (!has_folder).then(|| thread::folder_is_gone(&stored.directory));
                let problem = if harness_known {
                    if command.is_none() {
                        Some(missing_harness_message(harness).to_string())
                    } else {
                        gone
                    }
                } else {
                    None
                };
                if problem.is_some() || !has_folder {
                    // No agent takes what was sent by now, so it stays in the composer.
                    this.keep_early_enter(cx);
                }
                this.show_stored_session(stored, tail, window, cx);
                match problem {
                    Some(problem) => {
                        if let Some(session) = this.session(id) {
                            let thread = session.thread.clone();
                            thread.update(cx, |thread, cx| thread.fail(problem, cx));
                        }
                    }
                    None if harness_known => this.start_stored_agent(id, command, cx),
                    None => this.let_agent_wait(id, this.opening.is_some()),
                }
                this.mark_opening("session built");
            })
            .ok();
        });
        self.session_load = Some(SessionLoad {
            id,
            waits_for_rest: false,
            _task: task,
        });
        cx.notify();
    }

    /// Shows the session with the end of its conversation. Its agent is started after that.
    fn show_stored_session(
        &mut self,
        stored: ThreadMetadata,
        tail: Option<TranscriptTail>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The keyboard may have gone elsewhere since the user chose the session.
        let takes_focus = self.focus_handle.is_focused(window);
        let launcher = self.services.launcher.clone();
        let language_registry = self.app_state.languages.clone();
        let session = PastSession::from(&stored);
        let client_version = release_channel::AppVersion::global(cx).to_string();
        let model = self.stored_model(&stored, cx);
        let thread = cx.new(|cx| {
            AgentThread::stored(
                stored.harness,
                session,
                client_version,
                launcher,
                Some(language_registry),
                cx,
            )
        });
        thread.update(cx, |thread, cx| {
            thread.restore_options(stored.choices.clone());
            if let Some(model) = model {
                thread.show_model_until_loaded(model);
            }
            if let Some(tail) = tail {
                thread.show_until_loaded(tail, cx);
            }
        });
        self.insert_session(
            stored.id,
            SessionHistory::from(&stored),
            NewAgentSession {
                harness: stored.harness,
                project: stored.project.to_path_buf(),
                directory: stored.directory,
                branch: stored.branch,
                is_linked_worktree: stored.is_linked_worktree,
                thread,
            },
            window,
            cx,
        );
        // Read again, because the user may have typed since the session was chosen.
        let stored_draft = self
            .store
            .read(cx)
            .entry(stored.id)
            .and_then(|stored| stored.draft.clone());
        let early_draft = self.early_drafts.remove(&stored.id);
        let images = early_draft
            .as_ref()
            .map(|early| early.images.clone())
            .unwrap_or_default();
        let draft = early_draft.map(|early| early.text).or(stored_draft);
        if let Some(text) = draft {
            let draft = ComposerDraft::new(text, images.clone());
            self.restore_session_draft(stored.id, draft, window, cx);
        }
        let early_enter = self.early_enter.take_if(|enter| enter.id == stored.id);
        self.show_session(Some(stored.id), true, window, cx);
        if takes_focus {
            window.focus(&self.focus_handle(cx), cx);
        }
        if let Some(enter) = early_enter
            && let Some(session) = self.session(stored.id)
        {
            let composer_area = session.view.read(cx).composer_area.clone();
            composer_area.update(cx, |composer_area, cx| {
                composer_area.send_or_accept_suggestion(window, cx)
            });
            if !enter.typed_after.is_empty() {
                let draft = ComposerDraft::new(enter.typed_after, images);
                self.restore_session_draft(stored.id, draft, window, cx);
            }
        }
    }

    /// Takes what the user types while the session is read, which has no composer yet: it is in
    /// the session's draft when that comes up.
    fn type_ahead(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        let is_command = modifiers.platform || modifiers.control || modifiers.function;
        match event.keystroke.key.as_str() {
            "v" if modifiers == Modifiers::command() => self.paste_ahead(window, cx),
            "enter" if modifiers.shift && !is_command => {
                self.write_ahead(|text| text.push('\n'), window, cx)
            }
            "enter" if !modifiers.control && !modifiers.alt => self.enter_ahead(window, cx),
            "backspace" if !is_command && !modifiers.alt => self.write_ahead(
                |text| {
                    text.pop();
                },
                window,
                cx,
            ),
            "tab" | "escape" => {}
            _ => {
                if let Some(typed) = event.keystroke.key_char.as_ref().filter(|_| !is_command) {
                    self.write_ahead(|text| text.push_str(typed), window, cx)
                }
            }
        }
    }

    fn paste_ahead(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.session_without_composer(window) else {
            return;
        };
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let text = item.text();
        let Some(incoming) = Incoming::from_clipboard(item, true) else {
            let text = text.unwrap_or_default();
            self.write_ahead(|draft| draft.push_str(&text), window, cx);
            return;
        };
        cx.stop_propagation();
        let fs = Some(self.app_state.fs.clone());
        attach(
            self,
            incoming,
            true,
            fs,
            window,
            cx,
            move |this, attachments, window, cx| this.attach_ahead(id, attachments, window, cx),
        );
    }

    fn attach_ahead(
        &mut self,
        id: ThreadId,
        attachments: Vec<Attachment>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.session(id) {
            let composer_area = session.view.read(cx).composer_area.clone();
            composer_area.update(cx, |composer_area, cx| {
                composer_area.insert_attachments(attachments, window, cx)
            });
            return;
        }
        let directory = self
            .store
            .read(cx)
            .entry(id)
            .map(|stored| stored.directory.clone());
        let stored_draft = self
            .store
            .read(cx)
            .entry(id)
            .and_then(|stored| stored.draft.clone())
            .unwrap_or_default();
        let written = {
            let early = self
                .early_drafts
                .entry(id)
                .or_insert_with(|| ComposerDraft::from(stored_draft));
            written_attachments(attachments, &mut early.images, directory.as_deref())
        };
        if written.is_empty() {
            return;
        }
        if self.session_without_composer(window) == Some(id) {
            self.write_ahead(|draft| append_written(draft, &written), window, cx);
        } else if let Some(early) = self.early_drafts.get_mut(&id) {
            append_written(&mut early.text, &written);
            let draft = early.text_without_images();
            self.store
                .update(cx, |store, cx| store.set_draft(id, draft, cx));
        }
    }

    /// The folder that the start page's prompt is about.
    fn prompt_directory(&self) -> Option<&Path> {
        match self.checkout_mode {
            CheckoutMode::ExistingWorktree => self.selected_worktree.as_deref(),
            CheckoutMode::Local | CheckoutMode::NewWorktree => self.selected_folder.as_deref(),
        }
    }

    fn paste_into_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(incoming) = cx
            .read_from_clipboard()
            .and_then(|item| Incoming::from_clipboard(item, true))
        else {
            return false;
        };
        self.attach_to_prompt(incoming, window, cx);
        true
    }

    fn attach_to_prompt(
        &mut self,
        incoming: Incoming,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fs = Some(self.app_state.fs.clone());
        attach(
            self,
            incoming,
            true,
            fs,
            window,
            cx,
            |this, attachments, window, cx| {
                let directory = match this.checkout_mode {
                    CheckoutMode::NewWorktree => None,
                    CheckoutMode::Local | CheckoutMode::ExistingWorktree => {
                        this.prompt_directory().map(Path::to_path_buf)
                    }
                };
                let written =
                    written_attachments(attachments, &mut this.prompt_images, directory.as_deref());
                insert_written(&this.prompt_editor, written, window, cx);
                hide_image_markers(&this.prompt_editor, &this.prompt_images, window, cx);
                window.focus(&this.prompt_editor.focus_handle(cx), cx);
                cx.notify();
            },
        );
    }

    fn enter_ahead(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.session_without_composer(window) else {
            return;
        };
        let has_draft = self
            .store
            .read(cx)
            .entry(id)
            .is_some_and(|stored| stored.draft.is_some());
        if self.early_enter.is_none() && has_draft {
            self.early_enter = Some(EarlyEnter {
                id,
                typed_after: String::new(),
            });
        }
        cx.stop_propagation();
    }

    /// The shown session if the keyboard is there but it is still being read.
    fn session_without_composer(&self, window: &Window) -> Option<ThreadId> {
        let load = self.session_load.as_ref()?;
        (self.session(load.id).is_none() && self.focus_handle.is_focused(window)).then_some(load.id)
    }

    fn write_ahead(
        &mut self,
        write: impl FnOnce(&mut String),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.session_without_composer(window) else {
            return;
        };
        if let Some(enter) = &mut self.early_enter {
            write(&mut enter.typed_after);
        } else if let Some(early) = self.early_drafts.get_mut(&id) {
            write(&mut early.text);
            let draft = early.text_without_images();
            self.store
                .update(cx, |store, cx| store.set_draft(id, draft, cx));
        } else {
            self.store.update(cx, |store, cx| {
                let draft = store.entry(id).and_then(|stored| stored.draft.clone());
                let mut draft = draft.unwrap_or_default();
                write(&mut draft);
                store.set_draft(id, draft, cx);
            });
        }
        cx.stop_propagation();
        let waits_for_rest = self
            .session_load
            .as_ref()
            .is_some_and(|load| load.waits_for_rest);
        if waits_for_rest {
            // Who types here does not go on to the next session.
            self.load_session(id, window, cx);
        }
    }

    /// Leaves what was typed in a session that is not shown any more in its draft.
    fn keep_early_enter(&mut self, cx: &mut Context<Self>) {
        if let Some(enter) = self.early_enter.take()
            && !enter.typed_after.is_empty()
        {
            if let Some(early) = self.early_drafts.get_mut(&enter.id) {
                early.text = format!("{}\n{}", early.text, enter.typed_after);
                let draft = early.text_without_images();
                self.store
                    .update(cx, |store, cx| store.set_draft(enter.id, draft, cx));
            } else {
                self.store.update(cx, |store, cx| {
                    let draft = store
                        .entry(enter.id)
                        .and_then(|stored| stored.draft.clone());
                    let draft = draft.unwrap_or_default();
                    store.set_draft(enter.id, format!("{draft}\n{}", enter.typed_after), cx);
                });
            }
        }
    }

    /// The model `stored` ran, if it was chosen and its agent listed it the last time.
    fn stored_model(&self, stored: &ThreadMetadata, cx: &App) -> Option<ThreadOption> {
        let models = &self.store.read(cx).model_catalog(stored.harness)?.models;
        let chosen = stored
            .choices
            .iter()
            .find(|chosen| chosen.option == models.id)?;
        lists_model(models, &chosen.value).then(|| ThreadOption {
            current: chosen.value.clone(),
            ..models.clone()
        })
    }

    /// Starts the agent of a session that already shows the end of its conversation, or says there
    /// that it is not installed.
    fn start_stored_agent(
        &mut self,
        id: ThreadId,
        command: Option<AgentCommand>,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.session(id) {
            let harness = session.harness;
            session
                .thread
                .clone()
                .update(cx, |thread, cx| match command {
                    Some(command) => thread.start_stored(command, cx),
                    None => thread.fail(missing_harness_message(harness).to_string(), cx),
                });
        }
    }

    fn let_agent_wait(&mut self, id: ThreadId, for_window: bool) {
        self.waiting_agent.retain(|waiting| waiting.id != id);
        self.waiting_agent.push(WaitingAgent { id, for_window });
    }

    fn start_waiting_agent(&mut self, cx: &mut Context<Self>) {
        if !self.harnesses_detected {
            return;
        }
        let waiting = std::mem::take(&mut self.waiting_agent);
        let (ready, still_waiting): (Vec<_>, Vec<_>) =
            waiting.into_iter().partition(|waiting| !waiting.for_window);
        self.waiting_agent = still_waiting;
        for waiting in ready {
            if let Some(harness) = self.session(waiting.id).map(|session| session.harness) {
                let command = self.agent_command(harness).cloned();
                self.start_stored_agent(waiting.id, command, cx);
            }
        }
    }

    fn restore_session_draft(
        &mut self,
        id: ThreadId,
        draft: ComposerDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.session(id) {
            let composer_area = session.view.read(cx).composer_area.clone();
            composer_area.update(cx, |composer_area, cx| {
                composer_area.restore_draft(draft, window, cx)
            });
        }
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
        let mut sessions = snapshot.sessions;
        // The shown session leads, then the ones not opened since the app started follow,
        // the one used last first.
        sessions.sort_by_key(|session| {
            let is_active = self.active_session == Some(session.id);
            let recency = self
                .recent_sessions
                .iter()
                .position(|recent| *recent == session.id)
                .unwrap_or(usize::MAX);
            (
                !is_active,
                recency,
                std::cmp::Reverse(session.last_interaction),
            )
        });
        let entries = sessions
            .into_iter()
            .filter_map(|session| {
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
        let selected = switcher.read(cx).selected_session();
        self.preview_session(selected, window, cx);
    }

    fn handle_session_switcher_event(
        &mut self,
        _: &Entity<SessionSwitcher>,
        event: &SessionSwitcherEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SessionSwitcherEvent::Preview(id) => self.preview_session(Some(*id), window, cx),
            SessionSwitcherEvent::Confirmed(id) => self.activate_session(Some(*id), window, cx),
            SessionSwitcherEvent::Dismissed => {
                let Some(open) = self.session_switcher.take() else {
                    return;
                };
                self.show_session(open.previous_session, true, window, cx);
                if let Some(id) = open.previous_session {
                    self.load_session(id, window, cx);
                }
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
        // A task that is already written keeps the choices made for it.
        if self.prompt_editor.read(cx).text(cx).trim().is_empty() {
            self.choose_as_in_last_session(cx);
        }
        self.leave_deleted_folder(false, cx);
        self.activate_session(None, window, cx);
    }

    fn choose_as_in_last_session(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.new_session_follows.take() else {
            return;
        };
        let session = self
            .session(id)
            .map(|session| (session.project.clone(), session.harness))
            .or_else(|| {
                let stored = self.store.read(cx).entry(id)?;
                Some((stored.project.clone(), stored.harness))
            });
        let Some((project, harness)) = session else {
            return;
        };
        if self.selected_folder.as_deref() != Some(project.as_ref()) {
            self.select_folder(project.to_path_buf(), cx);
        }
        if self.selected_harness != harness && self.is_installed(harness) {
            self.select_harness(harness, cx);
        }
    }

    fn step_session(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        let order = self
            .sessions_in_sidebar_order(cx)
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
        let Some(id) = order.get(next).copied() else {
            return;
        };
        let previous = self.content_on_screen();
        let kept = self.forget_unstarted_session(id, cx);
        self.visit_session(Some(id), window, cx);
        let missing = self.session(id).is_none();
        let hibernated = self
            .session(id)
            .is_some_and(|session| session.thread.read(cx).is_hibernated());
        if missing || hibernated {
            // Held down, the key passes many sessions, and their agents need not start.
            let task = cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(STEP_LOAD_DELAY).await;
                this.update_in(cx, |this, window, cx| this.load_session(id, window, cx))
                    .ok();
            });
            self.session_load = Some(SessionLoad {
                id,
                waits_for_rest: true,
                _task: task,
            });
            if missing {
                self.hold_content_of(previous, kept, STEP_LOAD_DELAY + CONTENT_HOLD, cx);
            }
        }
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

    /// Stops the session's agent and moves the session to the history, after asking when a turn
    /// would be lost.
    fn archive_session(&mut self, id: ThreadId, window: &mut Window, cx: &mut Context<Self>) {
        let detail = if self.store.read(cx).entry(id).is_some() {
            "The agent is still working. Closing the session stops it. The history keeps the \
             session."
        } else {
            "The agent is still starting. Closing the session stops it. What you wrote goes back \
             to the start page."
        };
        self.confirm_stopping(
            id,
            "Stop",
            detail,
            "Stop Agent",
            move |this, window, cx| {
                this.remove_session(id, window, cx);
                this.store
                    .update(cx, |store, cx| store.set_archived(id, true, cx));
            },
            window,
            cx,
        );
    }

    /// Runs `stop`, after asking when the session has a running turn.
    fn confirm_stopping(
        &mut self,
        id: ThreadId,
        verb: &str,
        detail: &str,
        button: &'static str,
        stop: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let running = self
            .session(id)
            .filter(|session| session.thread.read(cx).status.is_running());
        let Some(session) = running else {
            stop(self, window, cx);
            return;
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("{verb} “{}”?", session.title(cx)),
            Some(detail),
            &[button, "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                this.update_in(cx, stop)?;
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    fn visit_watched_session(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !window.is_window_active() || !window.is_visible() {
            return;
        }
        self.dismiss_seen_notification(window, cx);
        let Some(activity_id) = self
            .active_session
            .and_then(|id| self.session(id))
            .map(|session| session.activity_id)
        else {
            return;
        };
        mark_visited(activity_id, cx);
    }

    fn restore_session(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        self.store
            .update(cx, |store, cx| store.set_archived(id, false, cx));
    }

    fn name_session(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let Some(session) = self.session(id) else {
            return;
        };
        if session.history.title_override.is_some() {
            return;
        }
        let harness = session.harness;
        let thread = session.thread.clone();
        let Some(command) = self.agent_command(harness).cloned() else {
            return;
        };
        let Some(program) = session_titles::title_program(harness, &command) else {
            return;
        };
        let commands = self.services.commands.clone();
        thread.update(cx, |thread, cx| {
            if let Some(request) = thread.title_request_message() {
                thread.generate_title(harness, program, request, commands, cx);
            }
        });
    }

    fn rename_session(&mut self, id: ThreadId, title: SharedString, cx: &mut Context<Self>) {
        self.store.update(cx, |store, cx| {
            store.set_title_override(id, Some(title.clone()), cx)
        });
        if let Some(session) = self.session_mut(id) {
            session.history.title_override = Some(title);
            self.tell_agent_title(id, cx);
        }
        self.sync_sidebar(cx);
        cx.notify();
    }

    /// Hands the agent the title the user gave the session. Until the agent goes by it, the
    /// title is kept apart from the agent's own.
    fn tell_agent_title(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let Some(session) = self.session(id) else {
            return;
        };
        let Some(title) = session.history.title_override.clone() else {
            return;
        };
        let thread = session.thread.clone();
        let Some(renamed) =
            thread.update(cx, |thread, cx| thread.rename_session(title.clone(), cx))
        else {
            return;
        };
        cx.spawn(async move |this, cx| {
            renamed.await.context("naming the agent's session")?;
            this.update(cx, |this, cx| {
                // The thread may have gone on to another session, or the user to another title.
                if let Some(session) = this.session_mut(id)
                    && session.history.title_override.as_ref() == Some(&title)
                {
                    session.history.title_override = None;
                    let title = session.thread.read(cx).title.clone();
                    this.store.update(cx, |store, cx| {
                        store.set_title(id, title, cx);
                        store.set_title_override(id, None, cx);
                    });
                    this.sync_sidebar(cx);
                    cx.notify();
                }
            })
        })
        .detach_and_log_err(cx);
    }

    /// Deletes the session here and with its agent, after asking once, even when the turn runs.
    fn delete_session(&mut self, id: ThreadId, window: &mut Window, cx: &mut Context<Self>) {
        let running = self
            .session(id)
            .is_some_and(|session| session.thread.read(cx).status.is_running());
        let detail = if running {
            "The agent is still working. Deleting the session stops it. The conversation is \
             also deleted from the agent when the agent supports it."
        } else {
            "The conversation is also deleted from the agent when the agent supports it."
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            "Delete this session?",
            Some(detail),
            &["Delete", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                this.update_in(cx, |this, window, cx| {
                    let Some(stored) = this.store.read(cx).entry(id).cloned() else {
                        return;
                    };
                    let own_thread = this
                        .remove_session(id, window, cx)
                        .map(|session| session.thread);
                    this.store.update(cx, |store, cx| store.delete(id, cx));
                    let directory = stored.directory.clone();
                    let offer_worktree = stored.is_linked_worktree;
                    this.delete_from_agent(stored, own_thread, cx);
                    if offer_worktree {
                        this.offer_worktree_cleanup(directory, window, cx);
                    }
                })?;
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    fn offer_worktree_cleanup(
        &mut self,
        directory: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut sessions = self
            .sessions
            .iter()
            .map(|session| session.directory.clone())
            .collect::<Vec<_>>();
        let mut projects = self
            .sessions
            .iter()
            .map(|session| session.project.to_path_buf())
            .collect::<Vec<_>>();
        {
            let store = self.store.read(cx);
            for thread in store.entries() {
                sessions.push(thread.directory.clone());
                projects.push(thread.project.to_path_buf());
            }
        }
        projects.extend(self.folders.iter().cloned());
        projects.extend(self.selected_folder.iter().cloned());
        for window_handle in cx.windows() {
            projects.extend(folders_of_window(window_handle, cx));
        }
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        let lookup_fs = fs.clone();
        let lookup_git_binary = git_binary.clone();
        cx.spawn_in(window, async move |this, cx| {
            let worktree = cx
                .background_spawn(async move {
                    worktree::orphaned_worktree(
                        lookup_fs.as_ref(),
                        &directory,
                        &sessions,
                        &projects,
                        lookup_git_binary.as_deref(),
                    )
                    .await
                    .log_err()
                    .flatten()
                })
                .await;
            let Some(worktree) = worktree else {
                return anyhow::Ok(());
            };
            let ignored = cx
                .background_spawn({
                    let worktree = worktree.clone();
                    let git_binary = git_binary.clone();
                    async move { worktree::ignored_paths(&worktree, git_binary.as_deref()).await }
                })
                .await;
            let detail = cleanup_detail(&worktree, ignored);
            let Some(answer) = this
                .update_in(cx, |_, window, cx| {
                    window.prompt(
                        PromptLevel::Warning,
                        "This session is the only one in this worktree",
                        Some(&detail),
                        &["Delete Worktree", "Keep"],
                        cx,
                    )
                })
                .log_err()
            else {
                return anyhow::Ok(());
            };
            if answer.await == Ok(0) {
                let path = worktree.clone();
                let result = cx
                    .background_spawn(async move {
                        worktree::remove_worktree(fs.as_ref(), &path, git_binary.as_deref()).await
                    })
                    .await;
                this.update_in(cx, |this, _window, cx| match result {
                    Ok(()) => {
                        if let Some(folder) = this.selected_folder.clone() {
                            this.read_checkouts(folder, cx);
                        }
                    }
                    Err(error) => {
                        let problem =
                            format!("The worktree {} stays: {error:#}", worktree.display());
                        this.sidebar.update(cx, |sidebar, cx| {
                            sidebar.report_history_problem(problem.into(), cx)
                        });
                    }
                })
                .ok();
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    /// Has the agent delete what it stored of a session: one that runs already, or else one
    /// started for it.
    fn delete_from_agent(
        &mut self,
        stored: ThreadMetadata,
        own_thread: Option<Entity<AgentThread>>,
        cx: &mut Context<Self>,
    ) {
        if let Some(thread) = &own_thread {
            thread.update(cx, |thread, cx| thread.cancel(cx));
        }
        let running = own_thread
            .into_iter()
            .chain(
                self.sessions
                    .iter()
                    .filter(|session| session.harness == stored.harness)
                    .map(|session| session.thread.clone()),
            )
            .find_map(|thread| {
                let deleted = thread.read(cx).delete_session(&stored.session_id)?;
                Some((thread, deleted))
            });
        let command = self.agent_command(stored.harness).cloned();
        let launcher = self.services.launcher.clone();
        let fs = self.app_state.fs.clone();
        let executor = cx.background_executor().clone();
        let client_version = release_channel::AppVersion::global(cx).to_string();
        let harness = stored.harness;
        cx.spawn(async move |this, cx| {
            let result = if let Some((thread, deleted)) = running {
                let result = deleted.await;
                drop(thread);
                result
            } else if let Some(command) = command {
                let directory = if fs.is_dir(&stored.directory).await {
                    stored.directory
                } else {
                    launcher.home_directory()
                };
                let options = StartOptions {
                    harness,
                    command,
                    directory,
                    model: None,
                    effort: None,
                    mode: None,
                    client_version,
                };
                thread::delete_unloaded_session(options, stored.session_id, launcher, &executor)
                    .await
            } else {
                log::info!("{} is not installed to delete its session", harness.name());
                Ok(())
            };
            if let Err(error) = result {
                log::error!("deleting a session of {}: {error:#}", harness.name());
                this.update(cx, |this, cx| {
                    let problem = format!(
                        "{} still has the deleted session: {error:#}",
                        harness.name()
                    );
                    this.sidebar.update(cx, |sidebar, cx| {
                        sidebar.report_history_problem(problem.into(), cx)
                    });
                })
                .ok();
            }
        })
        .detach();
    }

    /// Stores the session as it is now, once the agent has given it an id.
    fn save_session(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let Some(session) = self.session(id) else {
            return;
        };
        let thread = session.thread.read(cx);
        let Some(session_id) = thread.session_id() else {
            return;
        };
        let session_id = SharedString::from(session_id.to_string());
        let title = Some(thread.title.clone()).filter(|title| title != thread::UNTITLED);
        let choices = thread.chosen_options();
        let history = session.history.clone();
        let stored = match self.store.read(cx).entry(id) {
            Some(stored) => ThreadMetadata {
                session_id,
                title: title.or_else(|| stored.title.clone()),
                title_override: history.title_override,
                interacted_at: history.last_interaction,
                archived: false,
                choices: if choices.is_empty() {
                    stored.choices.clone()
                } else {
                    choices
                },
                ..stored.clone()
            },
            None => ThreadMetadata {
                id,
                session_id,
                harness: session.harness,
                title,
                title_override: history.title_override,
                project: session.project.clone(),
                directory: session.directory.clone(),
                branch: session.branch.clone(),
                is_linked_worktree: session.worktree.is_some(),
                created_at: history.created_at,
                interacted_at: history.last_interaction,
                archived: false,
                choices,
                draft: None,
                lines_added: 0,
                lines_removed: 0,
            },
        };
        self.store.update(cx, |store, cx| store.save(stored, cx));
    }

    /// Keeps the end of the conversation, to show it at once when the session is opened again.
    fn save_transcript(&self, id: ThreadId, cx: &App) {
        let store = self.store.read(cx);
        if store.entry(id).is_some()
            && let Some(session) = self.session(id)
            && let Some(tail) = session.thread.read(cx).tail_to_store()
        {
            store.save_transcript(id, tail);
        }
    }

    /// Keeps the conversations whose turns end with the window. The others were kept when their
    /// last turn ended.
    fn save_running_transcripts(&self, cx: &App) {
        for session in &self.sessions {
            if session.thread.read(cx).status.is_running() {
                self.save_transcript(session.id, cx);
            }
        }
    }

    fn save_choices(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let Some(session) = self.session(id) else {
            return;
        };
        let thread = session.thread.read(cx);
        if thread.status == ThreadStatus::Starting {
            return;
        }
        let choices = thread.chosen_options();
        let is_new = self
            .store
            .read(cx)
            .entry(id)
            .is_some_and(|stored| stored.choices != choices);
        if is_new && !choices.is_empty() {
            self.store
                .update(cx, |store, cx| store.set_choices(id, choices, cx));
        }
    }

    /// Notes that the user wrote to the agent or answered it.
    fn touch_session(&mut self, id: ThreadId, wrote: bool, cx: &mut Context<Self>) {
        if let Some(session) = self.session_mut(id) {
            session.history.last_interaction = Utc::now();
            if wrote || self.store.read(cx).entry(id).is_some() {
                self.save_session(id, cx);
            }
        }
    }

    /// Keeps the stored session in step with the one the agent has open now.
    fn follow_session_change(
        &mut self,
        id: ThreadId,
        session_id: &SharedString,
        change: SessionChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match change {
            SessionChange::Started | SessionChange::Replaced => {
                let has_conversation = self
                    .session(id)
                    .is_some_and(|session| session.thread.read(cx).has_conversation());
                if self.store.read(cx).entry(id).is_some() {
                    self.store.update(cx, |store, cx| {
                        store.set_session_id(id, session_id.clone(), cx)
                    });
                } else if has_conversation {
                    self.save_session(id, cx);
                }
                self.tell_agent_title(id, cx);
            }
            SessionChange::Switched => self.follow_session_switch(id, session_id, window, cx),
        }
    }

    /// The agent of `id` went on to another conversation: the session it leaves stays in the
    /// list to be opened again, and the one it opens takes its place on screen.
    fn follow_session_switch(
        &mut self,
        id: ThreadId,
        session_id: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(harness) = self.session(id).map(|session| session.harness) else {
            return;
        };
        let store = self.store.read(cx);
        if store
            .entry(id)
            .is_some_and(|stored| stored.session_id == *session_id)
        {
            return;
        }
        let stored = store
            .entry_of_session(harness, session_id)
            .cloned()
            .filter(|stored| {
                self.session(stored.id)
                    .is_none_or(|session| !session.keeps_its_agent(cx))
            });
        let next_id = stored
            .as_ref()
            .map_or_else(ThreadId::new, |stored| stored.id);
        // One agent at a time goes on in a session.
        self.stop_agent(next_id, cx);
        self.recent_sessions.retain(|recent| *recent != next_id);
        let followed = |shown: &mut ThreadId| {
            if *shown == id {
                *shown = next_id;
            }
        };
        self.recent_sessions.iter_mut().for_each(followed);
        self.active_session.iter_mut().for_each(followed);
        self.new_session_follows.iter_mut().for_each(followed);
        if let Some(open) = &mut self.session_switcher {
            open.previous_session.iter_mut().for_each(followed);
        }
        let Some(session) = self.session_mut(id) else {
            return;
        };
        session.id = next_id;
        session.history = stored
            .as_ref()
            .map_or_else(SessionHistory::new, SessionHistory::from);
        let typed = session.view.read(cx).composer_area.read(cx).draft(cx);
        let thread = session.thread.clone();
        let mut left = ComposerDraft::default();
        for message in thread.update(cx, |thread, _| thread.take_left_messages()) {
            left.append(message.into());
        }
        if thread.read(cx).has_conversation() {
            self.save_session(next_id, cx);
        }
        // What the user is writing goes along to the session that is shown now, and what waited to
        // be sent stays with the one it was written for.
        self.store.update(cx, |store, cx| {
            store.set_draft(id, left.text_without_images(), cx)
        });
        if let Some(draft) = stored.and_then(|stored| stored.draft) {
            let mut draft = ComposerDraft::from(draft);
            draft.append(typed);
            self.restore_session_draft(next_id, draft, window, cx);
        }
        self.schedule_state_save(cx);
        self.sync_sidebar(cx);
        cx.notify();
    }

    /// The session that keeps the stored one `session_id` to its own agent, other than the one
    /// of `own_thread`.
    fn kept_session(
        &self,
        harness: Harness,
        session_id: &str,
        own_thread: EntityId,
        cx: &App,
    ) -> Option<ThreadId> {
        let stored = self
            .store
            .read(cx)
            .entry_of_session(harness, session_id)?
            .id;
        self.session(stored)
            .filter(|session| {
                session.thread.entity_id() != own_thread && session.keeps_its_agent(cx)
            })
            .map(|session| session.id)
    }

    fn running_sessions(&self, cx: &App) -> usize {
        self.sessions
            .iter()
            .filter(|session| session.thread.read(cx).status.is_running())
            .count()
    }

    fn has_unsent_messages(&self, cx: &App) -> bool {
        !self.prompt_editor.read(cx).text(cx).trim().is_empty()
            || self.sessions.iter().any(|session| {
                let composer_area = &session.view.read(cx).composer_area;
                composer_area.read(cx).has_unsent_messages(cx)
            })
    }

    fn clear_session_activity(&self, cx: &mut App) {
        self.notifications.dismiss_all(cx);
        cx.update_default_global::<AgentActivity, _>(|activity, _| {
            for session in &self.sessions {
                activity.remove_session(session.activity_id);
            }
        });
    }

    /// Returns whether the window may close now. Otherwise asks the user and
    /// closes the window once they agree.
    fn should_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.close_confirmed {
            return true;
        }
        let Some(answer) = self.ask_to_stop_agents(
            "Closing the window stops its agents. You can open their sessions again later.",
            "Stop and Close",
            window,
            cx,
        ) else {
            return true;
        };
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

    /// Asks whether the agents that work may be stopped, or returns `None` when none does. The
    /// user agrees with the first answer.
    fn ask_to_stop_agents(
        &self,
        detail: &str,
        button: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<oneshot::Receiver<usize>> {
        let message = match self.running_sessions(cx) {
            0 => return None,
            1 => "Stop the running agent?".to_string(),
            running => format!("Stop {running} running agents?"),
        };
        Some(window.prompt(
            PromptLevel::Warning,
            &message,
            Some(detail),
            &[button, "Cancel"],
            cx,
        ))
    }

    /// Ends the session's agent, and nothing else about the session.
    fn stop_agent(&mut self, id: ThreadId, cx: &mut Context<Self>) -> Option<AgentSession> {
        let index = self.sessions.iter().position(|session| session.id == id)?;
        let session = self.sessions.remove(index);
        if let Some(file) = session.thread.read(cx).shell_folder_file() {
            let file = file.to_path_buf();
            let fs = self.app_state.fs.clone();
            cx.background_spawn(async move { remove_shell_folder_file(fs.as_ref(), &file).await })
                .detach_and_log_err(cx);
        }
        let activity_id = session.activity_id;
        cx.update_default_global::<AgentActivity, _>(|activity, _| {
            activity.remove_session(activity_id)
        });
        self.watch_usage_of_live_sessions(cx);
        self.schedule_hibernation(cx);
        Some(session)
    }

    /// Ends the session's agent and shows another session if this one was shown.
    fn remove_session(
        &mut self,
        id: ThreadId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AgentSession> {
        self.save_state(cx);
        self.save_transcript(id, cx);
        // Nothing is stored of a session that never opened or that nobody wrote to.
        let returned = self
            .session(id)
            .filter(|_| self.store.read(cx).entry(id).is_none())
            .map(|session| session.unsent(cx))
            .filter(|unsent| !unsent.is_empty());
        let next = match returned {
            // The user sees where the text went.
            Some(unsent) => {
                self.add_to_prompt(unsent, window, cx);
                None
            }
            None => self.session_after_removal(id, cx),
        };
        let session = self.stop_agent(id, cx);
        // Only here: a session that merely starts again keeps what it told.
        self.notifications.forget(id, cx);
        self.recent_sessions.retain(|recent| *recent != id);
        if let Some(open) = &mut self.session_switcher
            && open.previous_session == Some(id)
        {
            open.previous_session = next;
        }
        if self.active_session == Some(id) {
            if self.sidebar.focus_handle(cx).contains_focused(window, cx) {
                self.show_session(next, true, window, cx);
            } else {
                self.activate_session(next, window, cx);
            }
        }
        self.sync_sidebar(cx);
        cx.notify();
        session
    }

    /// Puts a text and its images below the task on the start page.
    fn add_to_prompt(&mut self, text: ComposerDraft, window: &mut Window, cx: &mut Context<Self>) {
        let images = std::mem::take(&mut self.prompt_images);
        let mut draft = ComposerDraft::new(self.prompt_editor.read(cx).text(cx), images);
        draft.append(text);
        self.prompt_images = draft.images;
        self.prompt_editor.update(cx, |editor, cx| {
            editor.set_text(draft.text, window, cx);
            editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
        });
        hide_image_markers(&self.prompt_editor, &self.prompt_images, window, cx);
    }

    /// The session shown once `id` is gone: the nearest one of its project, below it before
    /// above it, or else the nearest one of the other projects. Only one whose agent runs, as
    /// closing a session is no reason to start an agent.
    fn session_after_removal(&self, id: ThreadId, cx: &App) -> Option<ThreadId> {
        let order = self.sessions_in_sidebar_order(cx);
        let position = order.iter().position(|session| session.id == id)?;
        let (above, below) = order.split_at(position);
        let (removed, below) = below.split_first()?;
        let nearest = || {
            below
                .iter()
                .chain(above.iter().rev())
                .filter(|session| self.session(session.id).is_some())
        };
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
        if let Some(id) = self.active_session {
            self.open_session_folder_for(id, window, cx);
        }
    }

    fn open_session_folder_for(
        &mut self,
        id: ThreadId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let directory = self
            .session(id)
            .map(|session| session.directory.clone())
            .or_else(|| {
                let stored = self.store.read(cx).entry(id)?;
                Some(stored.directory.clone())
            });
        if let Some(directory) = directory {
            open_in_editor::show_folder_in_editor(directory, window, cx);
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
        match code_window {
            Some(code_window) => {
                let agents_window = window.window_handle();
                // Deferred because this window is taken out while its action runs.
                cx.defer(move |cx| {
                    code_window
                        .update(cx, |_, window, cx| {
                            open_in_editor::show_editor_window(window, agents_window, cx)
                        })
                        .log_err();
                });
            }
            None => {
                let folder = self
                    .active_session()
                    .map(|session| session.directory.clone())
                    .or_else(|| self.selected_folder.clone());
                if let Some(folder) = folder {
                    open_in_editor::show_folder_in_editor(folder, window, cx);
                    return;
                }
                workspace::open_new(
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
                );
            }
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
        self.refused_worktree = None;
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
        if self.active_session.is_none() {
            self.start_composed_session(base_fetch, window, cx);
        }
    }

    /// Starts what the start page says, whether or not it is shown.
    fn start_composed_session(
        &mut self,
        base_fetch: BaseFetch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.starting {
            return;
        }
        if !self.harnesses_detected && self.agent_command(self.selected_harness).is_none() {
            self.start_when_detected = true;
            cx.notify();
            return;
        }
        self.failed_fetch = None;
        self.refused_worktree = None;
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
                        self.refused_worktree = Some(Err(problem.clone()));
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
        let effort = self.remembered_efforts.get(&harness).cloned();
        let shown_model = self.chosen_model_option(harness);
        let mode = self.start_modes.chosen(harness);
        let composed = self.prompt_editor.read(cx).text(cx);
        let message = Some(composed.clone())
            .filter(|prompt| !prompt.trim().is_empty())
            .map(|text| UserMessage {
                images: images_still_marked(self.prompt_images.clone(), &text),
                text: text.into(),
            });
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        let requested_worktree = match &checkout {
            CheckoutChoice::NewWorktree(request) => Some(request.clone()),
            CheckoutChoice::Local | CheckoutChoice::ExistingWorktree { .. } => None,
        };

        self.error = None;
        if matches!(&checkout, CheckoutChoice::Local) {
            self.add_started_session(
                folder.clone(),
                ResolvedCheckout {
                    directory: folder,
                    // As the start page knows it. The session reads it again on its own.
                    branch: self.checkouts.current_branch(),
                    is_linked_worktree: false,
                },
                harness,
                command,
                model,
                effort,
                mode,
                message,
                shown_model,
                composed,
                None,
                window,
                cx,
            );
            if let Some(folder) = self.selected_folder.clone() {
                self.select_folder(folder, cx);
            }
            cx.notify();
            return;
        }
        self.starting = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = async {
                let checkout = resolve_checkout(
                    &fs,
                    &folder,
                    checkout,
                    git_binary.as_deref(),
                    base_fetch,
                    cx,
                )
                .await?;
                this.update_in(cx, |this, window, cx| {
                    this.add_started_session(
                        folder.clone(),
                        checkout,
                        harness,
                        command,
                        model,
                        effort,
                        mode,
                        message,
                        shown_model,
                        composed,
                        requested_worktree.clone(),
                        window,
                        cx,
                    );
                })?;
                anyhow::Ok(())
            }
            .await;
            this.update(cx, |this, cx| {
                this.starting = false;
                if let Err(error) = result {
                    this.error = Some(format!("{error:#}").into());
                    this.refused_worktree = this
                        .worktree_form
                        .as_ref()
                        .filter(|_| this.checkout_mode == CheckoutMode::NewWorktree)
                        .map(|form| form.read(cx).request(cx));
                    let choices_are_unchanged = this.selected_folder.as_ref() == Some(&folder)
                        && this.refused_worktree.as_ref().is_some_and(|refused| {
                            refused.as_ref().ok() == requested_worktree.as_ref()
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

    /// Adds the session the start page asked for and takes the keyboard there.
    #[allow(clippy::too_many_arguments)]
    fn add_started_session(
        &mut self,
        project: PathBuf,
        checkout: ResolvedCheckout,
        harness: Harness,
        command: AgentCommand,
        model: Option<SharedString>,
        effort: Option<SharedString>,
        mode: Option<SharedString>,
        message: Option<UserMessage>,
        shown_model: Option<ThreadOption>,
        composed: String,
        requested_worktree: Option<NewWorktreeRequest>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let options = StartOptions {
            harness,
            command,
            directory: checkout.directory.clone(),
            model,
            effort,
            mode,
            client_version: release_channel::AppVersion::global(cx).to_string(),
        };
        let thread = match message {
            Some(message) => self.start_with_message(options, message, cx),
            None => self.start_thread(options, None, cx),
        };
        if let Some(shown_model) = shown_model {
            thread.update(cx, |thread, _| thread.show_model_until_loaded(shown_model));
        }
        let new_session = NewAgentSession {
            harness,
            project,
            directory: checkout.directory,
            branch: checkout.branch,
            is_linked_worktree: checkout.is_linked_worktree,
            thread,
        };
        if self.active_session.is_none() {
            self.add_session(new_session, window, cx);
        } else {
            // The user went on to another session and may be typing there.
            self.insert_session(
                ThreadId::new(),
                SessionHistory::new(),
                new_session,
                window,
                cx,
            );
            self.sync_sidebar(cx);
        }
        if self.prompt_editor.read(cx).text(cx) == composed {
            self.prompt_images.clear();
            self.prompt_editor
                .update(cx, |editor, cx| editor.set_text("", window, cx));
        }
        if requested_worktree.is_some()
            && let Some(form) = self.worktree_form.clone()
        {
            form.update(cx, |form, cx| form.start_over(window, cx));
            self.base_fetch_failed = false;
        }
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

    /// Starts an agent with a new session for `message` and its images.
    fn start_with_message(
        &self,
        options: StartOptions,
        message: UserMessage,
        cx: &mut Context<Self>,
    ) -> Entity<AgentThread> {
        let launcher = self.services.launcher.clone();
        let language_registry = self.app_state.languages.clone();
        cx.new(|cx| {
            AgentThread::start_with_message(options, message, launcher, Some(language_registry), cx)
        })
    }

    /// Starts an agent that goes on in `session`, which it stored.
    fn restore_thread(
        &self,
        options: StartOptions,
        session: PastSession,
        cx: &mut Context<Self>,
    ) -> Entity<AgentThread> {
        let launcher = self.services.launcher.clone();
        let language_registry = self.app_state.languages.clone();
        cx.new(|cx| AgentThread::restore(options, session, launcher, Some(language_registry), cx))
    }

    fn add_session(
        &mut self,
        new_session: NewAgentSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = ThreadId::new();
        self.insert_session(id, SessionHistory::new(), new_session, window, cx);
        self.activate_session(Some(id), window, cx);
    }

    /// Lists a session whose agent runs from now on.
    fn insert_session(
        &mut self,
        id: ThreadId,
        history: SessionHistory,
        new_session: NewAgentSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let thread = new_session.thread;
        let on_screen = self.active_session_on_screen(id);
        thread.update(cx, |thread, cx| thread.set_on_screen(on_screen, cx));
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
        let composer = view.read(cx).composer().clone();
        let harness = new_session.harness;
        let agents_window = cx.weak_entity();
        let window_handle = window.window_handle();
        thread.update(cx, |thread, cx| {
            let own_thread = cx.entity_id();
            thread.set_show_running_session(move |session_id, cx| {
                let running = agents_window
                    .read_with(cx, |this, cx| {
                        this.kept_session(harness, session_id, own_thread, cx)
                    })
                    .ok()
                    .flatten();
                if let Some(id) = running {
                    let agents_window = agents_window.clone();
                    cx.defer(move |cx| {
                        window_handle
                            .update(cx, |_, window, cx| {
                                agents_window.update(cx, |this, cx| {
                                    this.activate_session(Some(id), window, cx)
                                })
                            })
                            .log_err();
                    });
                }
                running.is_some()
            });
        });
        let activity_id = cx.update_default_global::<AgentActivity, _>(|activity, _| {
            activity.register_session(new_session.directory.clone())
        });
        // Workspace opening resolves symlinks, but the agent keeps the chosen path.
        let fs = self.app_state.fs.clone();
        let directory = new_session.directory.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(path) = fs.canonicalize(&directory).await
                && path != directory
            {
                cx.update_global::<AgentActivity, _>(|activity, _| {
                    activity.set_canonical_directory(activity_id, path)
                });
            }
        })
        .detach();
        // A program that cannot be launched fails before anything subscribes.
        if matches!(thread.read(cx).status, ThreadStatus::Failed(_)) {
            cx.update_default_global::<AgentActivity, _>(|activity, _| {
                activity.session_failed(activity_id)
            });
        }
        let subscriptions = vec![
            cx.subscribe_in(&thread, window, move |this, thread, event, window, cx| {
                let Some(id) = this.session_of(thread) else {
                    return;
                };
                this.note_session_worked(id, cx);
                this.notify_user(id, event, window, cx);
                if thread.read(cx).status == ThreadStatus::Idle {
                    this.schedule_hibernation(cx);
                }
                match event {
                    ThreadEvent::SpawnSession { prompt, title } => {
                        this.spawn_session(id, prompt.clone(), title.clone(), window, cx);
                        return;
                    }
                    ThreadEvent::NewEntry(row) | ThreadEvent::EntryUpdated(row) => {
                        this.read_subagent_checkouts(id, cx);
                        if let Some(file) = thread.update(cx, |thread, _| {
                            thread.shell_folder_of_finished_command(*row)
                        }) {
                            this.read_shell_folder(id, file, cx);
                        }
                        let entries = thread.read(cx).shown_entries();
                        if entries
                            .get(*row)
                            .is_some_and(thread::ThreadEntry::may_have_run_a_command)
                        {
                            this.read_checkout(id, CHECKOUT_MAX_AGE, cx);
                        }
                        return;
                    }
                    ThreadEvent::EntriesRemoved(_) | ThreadEvent::EntriesReset => return,
                    ThreadEvent::WorkingFolderMoved => {
                        this.read_subagent_checkouts(id, cx);
                        this.locate_working_folder(id, cx);
                        return;
                    }
                    ThreadEvent::SubagentRanCommand => {
                        this.read_checkout(id, CHECKOUT_MAX_AGE, cx);
                        return;
                    }
                    ThreadEvent::QueueChanged => {
                        this.schedule_state_save(cx);
                        return;
                    }
                    ThreadEvent::MessageSent => {
                        this.touch_session(id, true, cx);
                        this.name_session(id, cx);
                        this.schedule_state_save(cx);
                        return;
                    }
                    ThreadEvent::SessionChanged { session_id, change } => {
                        let model = thread.read(cx).chosen_model();
                        if let Some(session) = this.session_mut(id) {
                            session.opened_session = Some(session_id.clone());
                            session.model = model;
                        }
                        this.follow_session_change(id, session_id, *change, window, cx);
                        return;
                    }
                    ThreadEvent::OptionsChanged => {
                        this.note_session_model(id, cx);
                        this.save_choices(id, cx);
                    }
                    ThreadEvent::StatusChanged
                    | ThreadEvent::TitleChanged
                    | ThreadEvent::TurnFinished => {}
                }
                let status = matches!(event, ThreadEvent::StatusChanged)
                    .then(|| thread.read(cx).status.clone());
                if this.active_session == Some(id)
                    && status
                        .as_ref()
                        .is_some_and(|status| *status != ThreadStatus::Starting)
                {
                    this.log_agent_ready(matches!(status, Some(ThreadStatus::Failed(_))));
                }
                if let Some(status) = &status {
                    let turn_failed = thread.read(cx).last_turn_failed();
                    cx.update_default_global::<AgentActivity, _>(|activity, _| match status {
                        ThreadStatus::Starting => activity.session_starting(activity_id),
                        ThreadStatus::Working { .. } => activity.session_working(activity_id),
                        ThreadStatus::Idle if turn_failed => {
                            activity.session_turn_failed(activity_id)
                        }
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
                    this.read_checkout(id, Duration::ZERO, cx);
                }
                this.follow_turn(id, cx);
                if this.active_session == Some(id) {
                    this.visit_watched_session(window, cx);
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
                if matches!(status, Some(ThreadStatus::Working { .. })) {
                    this.touch_session(id, false, cx);
                }
                let thread = thread.read(cx);
                // While another session loads, the title may already be that one's.
                if thread.status != ThreadStatus::Starting {
                    let title = thread.title.clone();
                    // One that did not load knows of no changes, though there may be some.
                    let lines = thread.session_id().and_then(|_| changed_lines(thread));
                    this.store.update(cx, |store, cx| {
                        store.set_title(id, title, cx);
                        if let Some((added, removed)) = lines {
                            store.set_changed_lines(id, added, removed, cx);
                        }
                    });
                }
                let is_quiet = status.is_some_and(|status| !status.is_running());
                if is_quiet || matches!(event, ThreadEvent::TurnFinished) {
                    this.save_transcript(id, cx);
                }
                this.sync_changed_session(id, cx);
                let restarts = this
                    .session(id)
                    .is_some_and(|session| session.thread.read(cx).should_restart_for_approvals());
                if restarts {
                    this.restart_session(id, Unanswered::Leave, window, cx);
                }
                cx.notify();
            }),
            // A thread and its view change with every streamed word, so what they show elsewhere
            // is compared before anything else is redrawn.
            cx.observe(&thread, {
                let mut changed_files = thread.read(cx).changed_file_count();
                let mut has_loaded_changes = false;
                let project = new_session.project.clone();
                move |this, thread, cx| {
                    start_prompt::remember_commands(&thread, &project, cx);
                    let id = this.session_of(&thread);
                    if let Some(id) = id {
                        this.sync_changed_session(id, cx);
                    }
                    let previous = changed_files;
                    changed_files = thread.read(cx).changed_file_count();
                    if changed_files != previous
                        && id.is_some_and(|id| this.active_session == Some(id))
                    {
                        cx.notify();
                    }
                    let status = &thread.read(cx).status;
                    has_loaded_changes |= changed_files > previous;
                    if matches!(status, ThreadStatus::Working { .. }) {
                        // The end of the turn asks for all of its changes.
                        has_loaded_changes = false;
                    }
                    if !status.is_running()
                        && std::mem::take(&mut has_loaded_changes)
                        && let Some(id) = id
                    {
                        this.read_checkout(id, CHECKOUT_MAX_AGE, cx);
                    }
                }
            }),
            cx.subscribe(&composer, move |this, _, event: &EditorEvent, cx| {
                if matches!(event, EditorEvent::BufferEdited) {
                    this.note_session_worked(id, cx);
                    this.schedule_state_save(cx);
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
        let head_watch = self.watch_head(id, new_session.directory.clone(), cx);
        let project: Arc<Path> = new_session.project.into();
        let worktree = new_session
            .is_linked_worktree
            .then(|| session_worktree(&new_session.directory, new_session.branch.as_ref()));
        self.notifications.track(id, thread.read(cx));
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
                history,
                last_worked: cx.background_executor().now(),
                thread,
                view,
                model: None,
                opened_session: None,
                checkout_read: None,
                checkout_read_is_queued: false,
                #[cfg(test)]
                checkout_reads: 0,
                working: None,
                _working_head_watch: Task::ready(()),
                _head_watch: head_watch,
                changed_repositories: HashSet::default(),
                git_work: Task::ready(()),
                followed_turn: None,
                _subscriptions: subscriptions,
            },
        );
        self.follow_turn(id, cx);
        self.watch_usage_of_live_sessions(cx);
        self.schedule_hibernation(cx);
    }

    /// Reads the checkout again when its head moves, whoever moves it: a subagent, the user in a
    /// terminal or an editor.
    fn watch_head(&self, id: ThreadId, directory: PathBuf, cx: &mut Context<Self>) -> Task<()> {
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn({
                    let fs = fs.clone();
                    async move {
                        worktree::repository_for_folder(
                            fs.as_ref(),
                            &directory,
                            git_binary.as_deref(),
                        )
                        .await
                    }
                })
                .await;
            let Some(found) = found.log_err().flatten() else {
                return;
            };
            use futures::StreamExt as _;
            // The system reports events under resolved paths only.
            let git_directory = found.repository.path();
            let git_directory = fs
                .canonicalize(&git_directory)
                .await
                .log_err()
                .unwrap_or(git_directory);
            let (mut events, _watcher) = fs.watch(&git_directory, HEAD_WATCH_LATENCY).await;
            while let Some(events) = events.next().await {
                let is_head_moved = events
                    .iter()
                    .any(|event| event.path.file_name().is_some_and(|name| name == "HEAD"));
                if is_head_moved
                    && this
                        .update(cx, |this, cx| this.read_checkout(id, CHECKOUT_MAX_AGE, cx))
                        .is_err()
                {
                    break;
                }
            }
        })
    }

    fn read_checkout(&mut self, id: ThreadId, min_age: Duration, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let Some(session) = self.session(id) else {
            return;
        };
        let wait = match &session.checkout_read {
            Some(read) if !min_age.is_zero() => {
                if read.due > now {
                    return;
                }
                min_age.saturating_sub(now.saturating_duration_since(read.due))
            }
            Some(_) | None => Duration::ZERO,
        };
        let task = if wait.is_zero() {
            self.queue_checkout_read(id, cx);
            Task::ready(())
        } else {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |this, cx| this.queue_checkout_read(id, cx))
                    .ok();
            })
        };
        if let Some(session) = self.session_mut(id) {
            session.checkout_read = Some(CheckoutRead {
                due: now + wait,
                _task: task,
            });
        }
    }

    fn queue_checkout_read(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        if std::mem::replace(&mut session.checkout_read_is_queued, true) {
            return;
        }
        #[cfg(test)]
        {
            session.checkout_reads += 1;
        }
        let directory = session.directory.clone();
        let thread = session.thread.downgrade();
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        self.queue_git_work(id, cx, async move |this, cx| {
            let mut seen_repositories = this
                .update(cx, |this, _| {
                    this.session_mut(id)
                        .map(|session| {
                            session.checkout_read_is_queued = false;
                            session.changed_repositories.clone()
                        })
                        .unwrap_or_default()
                })
                .unwrap_or_default();
            let Ok(files) = thread.read_with(cx, |thread, _| thread.uncommitted_files()) else {
                return;
            };
            let Ok(hidden) = thread.read_with(cx, |thread, _| thread.hidden_files()) else {
                return;
            };
            let Ok(taken_back) = thread.read_with(cx, |thread, _| thread.taken_back()) else {
                return;
            };
            let heads = taken_back
                .iter()
                .map(|file| (file.path.clone(), file.head.clone()))
                .collect::<HashMap<_, _>>();
            let paths = files
                .iter()
                .map(|file| file.path.clone())
                .chain(hidden.iter().map(|file| file.path().to_path_buf()))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            let (mut committed_texts, seen_repositories, branch) = cx
                .background_spawn({
                    let fs = fs.clone();
                    let directory = directory.clone();
                    let git_binary = git_binary.clone();
                    async move {
                        let git_binary = git_binary.as_deref();
                        let committed = worktree::committed_files(
                            fs.as_ref(),
                            &directory,
                            git_binary,
                            &paths,
                            &heads,
                            &mut seen_repositories,
                        )
                        .await;
                        let branch = checked_out_branch(fs.as_ref(), &directory, git_binary).await;
                        (committed, seen_repositories, branch)
                    }
                })
                .await;
            this.update(cx, |this, _| {
                if let Some(session) = this.session_mut(id) {
                    session.changed_repositories = seen_repositories;
                }
            })
            .ok();
            let (uncommitted, committed, put_back) = cx
                .background_spawn({
                    let fs = fs.clone();
                    async move {
                        let mut uncommitted = Vec::new();
                        for file in hidden {
                            let Some(head) = committed_texts
                                .get(file.path())
                                .and_then(worktree::Committed::uncommitted_text)
                            else {
                                continue;
                            };
                            match worktree::text_on_disk(fs.as_ref(), file.path()).await {
                                Ok(disk) => uncommitted
                                    .extend(file.uncommitted_again(head, disk.as_deref())),
                                Err(error) => log::debug!("{error:#}"),
                            }
                        }
                        let committed = files
                            .into_iter()
                            .filter_map(|file| match committed_texts.remove(&file.path)? {
                                worktree::Committed::Whole(text) => {
                                    Some(file.as_committed(text.as_deref()))
                                }
                                worktree::Committed::Text(text) => file.committed_in(&text),
                                worktree::Committed::Unlike(_) => None,
                            })
                            .collect::<Vec<_>>();
                        let mut put_back = HashSet::new();
                        for file in taken_back {
                            match worktree::text_on_disk(fs.as_ref(), &file.path).await {
                                Ok(disk) if disk == file.before => {
                                    put_back.insert(file.path);
                                }
                                Ok(_) => {}
                                Err(error) => log::debug!("{error:#}"),
                            }
                        }
                        (uncommitted, committed, put_back)
                    }
                })
                .await;
            if !put_back.is_empty() {
                thread
                    .update(cx, |thread, cx| thread.note_put_back(&put_back, cx))
                    .ok();
            }
            if !uncommitted.is_empty() {
                thread
                    .update(cx, |thread, cx| thread.note_uncommitted(uncommitted, cx))
                    .ok();
            }
            if !committed.is_empty() {
                thread
                    .update(cx, |thread, cx| thread.note_committed(committed, cx))
                    .ok();
            }
            match branch {
                Ok(Some(branch)) => {
                    this.update(cx, |this, cx| this.set_branch(id, branch, cx))
                        .ok();
                }
                Ok(None) => {}
                Err(error) => {
                    log::debug!("reading the checkout of {}: {error:#}", directory.display())
                }
            }
            Self::find_working_folder(&this, id, cx).await;
            let Ok(Some(check)) = thread.read_with(cx, |thread, _| thread.command_check()) else {
                return;
            };
            let found = cx
                .background_spawn({
                    let directory = directory.clone();
                    async move {
                        check
                            .run(fs.as_ref(), &directory, git_binary.as_deref())
                            .await
                    }
                })
                .await;
            match found {
                Ok(found) => {
                    thread
                        .update(cx, |thread, cx| thread.note_command_changes(found, cx))
                        .ok();
                }
                Err(error) => log::warn!(
                    "looking for what commands changed in {}: {error:#}",
                    directory.display()
                ),
            }
        });
    }

    /// Runs `work` after the Git calls that the session already waits for, never beside them.
    fn queue_git_work(
        &mut self,
        id: ThreadId,
        cx: &mut Context<Self>,
        work: impl AsyncFnOnce(WeakEntity<Self>, &mut AsyncApp) + 'static,
    ) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        let previous = std::mem::replace(&mut session.git_work, Task::ready(()));
        session.git_work = cx.spawn(async move |this, cx| {
            previous.await;
            work(this, cx).await;
        });
    }

    /// Reads the checkout when a turn has ended, and remembers how it is when one starts.
    fn follow_turn(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        let turn = session.thread.read(cx).turn_started();
        let previous = std::mem::replace(&mut session.followed_turn, turn);
        if previous == turn {
            return;
        }
        // A new turn takes the place of a start that subagents in the background still need.
        if previous.is_some() || session.thread.read(cx).keeps_turn_start() {
            self.read_checkout(id, Duration::ZERO, cx);
        }
        let Some(session) = self.session(id) else {
            return;
        };
        let Some(turn) = session.thread.read(cx).turn_to_compare() else {
            return;
        };
        let directory = session.directory.clone();
        let thread = session.thread.downgrade();
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        self.queue_git_work(id, cx, async move |_, cx| {
            let start = cx
                .background_spawn({
                    let directory = directory.clone();
                    async move {
                        turn.read_checkouts(fs.as_ref(), &directory, git_binary.as_deref())
                            .await
                    }
                })
                .await;
            match start {
                Ok(start) => {
                    thread
                        .update(cx, |thread, _| thread.remember_turn_start(start))
                        .ok();
                }
                Err(error) => log::warn!(
                    "looking for changes in {} before a turn: {error:#}",
                    directory.display()
                ),
            }
        });
    }

    /// Remembers how the folder of a subagent is before it changes something there.
    fn read_subagent_checkouts(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let Some(session) = self.session(id) else {
            return;
        };
        let folders = session
            .thread
            .clone()
            .update(cx, |thread, _| thread.take_subagent_folders());
        if folders.is_empty() {
            return;
        }
        let thread = session.thread.downgrade();
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        self.queue_git_work(id, cx, async move |_, cx| {
            for folder in folders {
                let checkout = cx
                    .background_spawn({
                        let fs = fs.clone();
                        let git_binary = git_binary.clone();
                        let folder = folder.clone();
                        async move {
                            Checkout::read_all(fs.as_ref(), &folder, git_binary.as_deref()).await
                        }
                    })
                    .await;
                match checkout {
                    Ok(checkouts) => {
                        thread
                            .update(cx, |thread, _| {
                                thread.remember_subagent_checkouts(checkouts)
                            })
                            .ok();
                    }
                    Err(error) => log::warn!(
                        "looking for changes in {} before a subagent's work: {error:#}",
                        folder.display()
                    ),
                }
            }
        });
    }

    fn set_branch(&mut self, id: ThreadId, branch: Option<SharedString>, cx: &mut Context<Self>) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        if session.branch == branch {
            return;
        }
        session.branch = branch.clone();
        if session.worktree.is_some() {
            session.worktree = Some(session_worktree(&session.directory, branch.as_ref()));
        }
        let composer_area = session.view.read(cx).composer_area.clone();
        composer_area.update(cx, |composer_area, cx| {
            composer_area.set_branch(branch.clone(), cx)
        });
        self.store
            .update(cx, |store, cx| store.set_branch(id, branch, cx));
        self.sync_changed_session(id, cx);
        cx.notify();
    }

    /// Names where the agent works now. Unlike [`Self::read_checkout`] it asks Git for no status,
    /// so that it can follow every move during a turn.
    fn locate_working_folder(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        self.queue_git_work(id, cx, async move |this, cx| {
            Self::find_working_folder(&this, id, cx).await;
        });
    }

    async fn find_working_folder(this: &WeakEntity<Self>, id: ThreadId, cx: &mut AsyncApp) {
        let Ok(Some((fs, git_binary, directory, evidence, current))) =
            this.read_with(cx, |this, cx| {
                let session = this.session(id)?;
                let thread = session.thread.read(cx);
                Some((
                    this.app_state.fs.clone(),
                    this.services.git_binary.clone(),
                    session.directory.clone(),
                    thread.work_evidence().cloned(),
                    session
                        .working
                        .as_ref()
                        .map(|working| working.folder.clone()),
                ))
            })
        else {
            return;
        };
        let working = cx
            .background_spawn(async move {
                working_folder::locate(
                    fs.as_ref(),
                    &directory,
                    git_binary.as_deref(),
                    evidence.as_ref(),
                    current.as_deref(),
                )
                .await
            })
            .await;
        match working {
            Ok(working) => {
                this.update(cx, |this, cx| this.set_working_folder(id, working, cx))
                    .ok();
            }
            Err(error) => log::debug!("finding where the agent works: {error:#}"),
        }
    }

    /// Reads the folder that Claude Code's hook wrote after its last command.
    fn read_shell_folder(&mut self, id: ThreadId, file: PathBuf, cx: &mut Context<Self>) {
        let Some(session) = self.session(id) else {
            return;
        };
        let thread = session.thread.downgrade();
        let fs = self.app_state.fs.clone();
        self.queue_git_work(id, cx, async move |_, cx| {
            let written = cx
                .background_spawn(async move {
                    let written = fs.load(&file).await?;
                    // A command that runs no hook, as a rejected one, must not find it again.
                    remove_shell_folder_file(fs.as_ref(), &file).await.log_err();
                    anyhow::Ok(written)
                })
                .await;
            match written {
                Ok(folder) => {
                    let folder = folder.trim_end_matches('\n');
                    if !folder.is_empty() {
                        thread
                            .update(cx, |thread, cx| {
                                thread.note_reported_folder(folder.into(), cx)
                            })
                            .ok();
                    }
                }
                Err(error) => log::debug!("reading the folder of Claude's shell: {error:#}"),
            }
        });
    }

    fn set_working_folder(
        &mut self,
        id: ThreadId,
        working: Option<WorkingFolder>,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session(id) else {
            return;
        };
        if session.working == working {
            return;
        }
        let folder = working.as_ref().map(|working| working.folder.clone());
        let is_other_folder =
            session.working.as_ref().map(|working| &working.folder) != folder.as_ref();
        let composer_area = session.view.read(cx).composer_area.clone();
        composer_area.update(cx, |composer_area, cx| {
            composer_area.set_working_folder(working.clone(), cx)
        });
        let head_watch = is_other_folder.then(|| match folder {
            Some(folder) => self.watch_head(id, folder, cx),
            None => Task::ready(()),
        });
        if let Some(session) = self.session_mut(id) {
            session.working = working;
            if let Some(head_watch) = head_watch {
                session._working_head_watch = head_watch;
            }
        }
        self.sync_changed_session(id, cx);
        cx.notify();
    }

    /// Starts `prompt` in a new session beside `source`, with the same agent
    /// in the same checkout, as Kiro's `/spawn` asks.
    fn spawn_session(
        &mut self,
        source: ThreadId,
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
        let thread = session.thread.read(cx);
        let effort = thread.lasting_effort();
        // Not the default one, or work spawned by a session that asks would not ask.
        let mode = thread
            .unapplied_mode()
            .or_else(|| thread.access_option().map(|option| option.current.clone()));
        let thread = self.start_thread(
            StartOptions {
                harness,
                command,
                directory: directory.clone(),
                model,
                effort,
                mode,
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

    /// Gives the active session, when its agent failed or never started, a new one.
    fn retry_session(&mut self, _: &RetrySession, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.active_session() else {
            if let Some(id) = self.active_session {
                self.load_session(id, window, cx);
            }
            return;
        };
        if !is_alive(&session.thread.read(cx).status) {
            self.restart_session(session.id, Unanswered::SendAgain, window, cx);
        }
    }

    fn restart_session(
        &mut self,
        id: ThreadId,
        unanswered: Unanswered,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session(id) else {
            return;
        };
        let is_active = self.active_session == Some(id);
        let thread = session.thread.read(cx);
        let history = session.history.clone();
        let harness = session.harness;
        let project = session.project.to_path_buf();
        let directory = session.directory.clone();
        let branch = session.branch.clone();
        let is_linked_worktree = session.view.read(cx).is_linked_worktree();
        let mut command = if thread.has_agent_command() {
            thread.agent_command().clone()
        } else if let Some(command) = self.agent_command(harness) {
            command.clone()
        } else {
            self.detect_harnesses(cx);
            return;
        };
        if harness == Harness::Omp {
            thread::omp::set_approval_mode(&mut command, thread.approves_all_tools());
        }
        let unanswered = match unanswered {
            Unanswered::SendAgain => thread.unanswered_messages(),
            Unanswered::Leave => Vec::new(),
        };
        // In a conversation with answers the user decides whether the message is sent again, as the
        // agent may have worked on it already.
        let message = match unanswered.as_slice() {
            [message] if !thread.has_answers() => Some(message.clone()),
            _ => None,
        };
        let mut waiting = if message.is_none() {
            unanswered
        } else {
            Vec::new()
        };
        let model = session.model.clone();
        let effort = thread.lasting_effort();
        let shown = TranscriptTail::of(thread.shown_entries());
        let approval = thread.chosen_approval();
        let unapplied_mode = thread.unapplied_mode();
        let choices = match thread.chosen_options() {
            choices if choices.is_empty() => self
                .store
                .read(cx)
                .entry(id)
                .map(|stored| stored.choices.clone())
                .unwrap_or_default(),
            choices => choices,
        };
        // A stored conversation is never given up for a new session, even by an agent that does
        // not say that it can load it.
        // Except one the agent was never told of, as it did not get into its mode: going on in
        // it would leave the mode out.
        let stored = thread
            .stored_session()
            .or_else(|| {
                let stored = self.store.read(cx).entry(id)?;
                Some(PastSession::from(stored))
            })
            .filter(|_| unapplied_mode.is_none());
        let composer_area = session.view.read(cx).composer_area.clone();
        let draft = composer_area.read(cx).draft(cx);
        composer_area.update(cx, |composer_area, cx| {
            composer_area.suspend_queued_edit(cx)
        });
        let queue = session
            .thread
            .clone()
            .update(cx, |thread, cx| thread.take_queue(cx));
        let schedule = session
            .thread
            .clone()
            .update(cx, |thread, cx| thread.take_schedule(cx));
        if !waiting.is_empty() {
            waiting.extend(queue.iter().map(|queued| queued.message.clone()));
        }
        let options = StartOptions {
            harness,
            command,
            directory: directory.clone(),
            model,
            effort,
            mode: unapplied_mode.clone(),
            client_version: release_channel::AppVersion::global(cx).to_string(),
        };
        let thread = match (message, stored) {
            // A message the agent never answered is sent again, to a new session.
            (Some(message), _) => {
                let thread = self.start_with_message(options, message, cx);
                if unapplied_mode.is_none() {
                    thread.update(cx, |thread, _| thread.restore_options(approval));
                }
                thread
            }
            (None, Some(stored)) => {
                let thread = self.restore_thread(options, stored, cx);
                thread.update(cx, |thread, cx| {
                    thread.restore_options(choices);
                    thread.show_until_loaded(shown, cx);
                });
                thread
            }
            (None, None) => self.start_thread(options, None, cx),
        };
        if !waiting.is_empty() {
            thread.update(cx, |thread, cx| thread.restore_paused_messages(waiting, cx));
        } else if !queue.is_empty() {
            thread.update(cx, |thread, cx| thread.inherit_queue(queue, cx));
        }
        if !schedule.is_empty() {
            thread.update(cx, |thread, cx| thread.inherit_schedule(schedule, cx));
        }
        self.stop_agent(id, cx);
        self.insert_session(
            id,
            history,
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
        if let Some(session) = self.session(id) {
            let composer_area = session.view.read(cx).composer_area.clone();
            composer_area.update(cx, |composer_area, cx| {
                composer_area.restore_draft(draft, window, cx)
            });
        }
        if is_active {
            self.activate_session(Some(id), window, cx);
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        self.keep_models_fresh(cx);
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
        let content =
            AnyView::from(self.sidebar.clone()).cached(StyleRefinement::default().size_full());
        let panel = self.sidebar_presence.present_side_panel(
            "agents-sidebar",
            PanelEdge::Left,
            content,
            cx,
        );
        if self.sidebar_hidden {
            // It fades out over the content, which has its room already.
            let metrics = IslandMetrics::current(cx);
            return div()
                .absolute()
                .top_0()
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

    fn render_toggle_sidebar_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (name, icon, tooltip) = if self.sidebar_hidden {
            (
                "show-agents-sidebar",
                IconName::ThreadsSidebarLeftClosed,
                "Show Sidebar",
            )
        } else {
            (
                "hide-agents-sidebar",
                IconName::ThreadsSidebarLeftOpen,
                "Hide Sidebar",
            )
        };
        let wants_attention = self.sidebar_hidden && self.hidden_sidebar_wants_attention;
        div().debug_selector(move || name.into()).flex_none().child(
            IconButton::new(name, icon)
                .icon_size(IconSize::Small)
                .when(wants_attention, |this| {
                    this.indicator(Indicator::dot().color(Color::Accent))
                })
                .tooltip(Tooltip::for_action_title(tooltip, &ToggleSidebar))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_sidebar(&ToggleSidebar, window, cx)
                })),
        )
    }

    fn render_new_session_button(cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .debug_selector(|| "new-agent-session".into())
            .flex_none()
            .child(
                IconButton::new("new-agent-session", IconName::Plus)
                    .icon_size(IconSize::Small)
                    .tooltip(Tooltip::for_action_title("New Session", &NewSession))
                    .on_click(
                        cx.listener(|this, _, window, cx| {
                            this.new_session(&NewSession, window, cx)
                        }),
                    ),
            )
    }

    fn render_title_row(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.render_session_title(cx);
        let actions = self.render_session_actions(cx);
        let sidebar_width = (!self.sidebar_hidden).then(|| self.fitted_sidebar_width(window, cx));
        h_flex()
            .debug_selector(|| "agents-title-row".into())
            .relative()
            .flex_none()
            .w_full()
            .h(platform_title_bar::title_bar_extent(window, cx))
            .pr_2()
            .opacity(ui::frame_content_opacity(window.is_window_active()))
            .child(
                h_flex()
                    .flex_none()
                    .h_full()
                    .items_center()
                    .pl(window_controls_inset(window))
                    .gap_1()
                    .when_some(sidebar_width, |this, width| this.w(width))
                    .child(self.render_toggle_sidebar_button(cx))
                    .child(Self::render_new_session_button(cx)),
            )
            .children(title.map(|title| div().flex_initial().min_w_0().pl(px(14.)).child(title)))
            .child(div().flex_1().min_w_0())
            .child(h_flex().flex_none().gap_1().children(actions))
    }

    fn render_session_title(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (icon, title, project, branch) = match self.active_session() {
            Some(session) => {
                let (folder, branch) = session.shown_checkout();
                (session.harness.icon(), session.title(cx), folder, branch)
            }
            None => {
                let stored = self.store.read(cx).entry(self.active_session?)?;
                (
                    stored.harness.icon(),
                    stored.display_title(),
                    stored.project.as_ref(),
                    stored.branch.clone(),
                )
            }
        };
        let full_title = title.clone();
        let location = SharedString::from(folder_and_branch(project, branch.as_ref()));
        let title_fills = ToolbarWidgetColors::on_frame(cx);
        Some(
            h_flex()
                .id("agents-session-title")
                .debug_selector(|| "agents-session-header".into())
                .flex_initial()
                .min_w_0()
                .max_w(SESSION_TITLE_MAX_WIDTH)
                .h(ui::utils::title_bar_widget_height(cx))
                .px(px(8.))
                .gap(px(8.))
                .rounded(GLASS_RADIUS_MEDIUM)
                .cursor_pointer()
                .hover(|style| style.bg(title_fills.hover))
                .when(self.session_switcher.is_some(), |this| {
                    this.bg(title_fills.open)
                })
                .child(
                    div()
                        .flex_none()
                        .child(Icon::new(icon).size(IconSize::Medium).color(Color::Muted)),
                )
                .child(
                    div()
                        .min_w_0()
                        .child(Label::new(title).size(LabelSize::Default).truncate()),
                )
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .tooltip(move |_, cx| {
                    Tooltip::with_meta(full_title.clone(), None, location.clone(), cx)
                })
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(ToggleSessionSwitcher::default()), cx)
                })
                .into_any_element(),
        )
    }

    fn render_session_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.active_session?;
        // While a session is read, the buttons look as they did, but do nothing: what is on screen
        // is another session.
        let session = self.content_session();
        let view = self
            .active_session()
            .map(|session| session.view.downgrade());
        let changed_files =
            session.map_or(0, |session| session.thread.read(cx).changed_file_count());
        let review_open = session.is_some_and(|session| session.view.read(cx).review_open);
        let review_label = if changed_files == 0 {
            String::new()
        } else {
            changed_files.to_string()
        };
        Some(
            h_flex()
                .flex_none()
                .gap_1()
                .child(
                    div().debug_selector(|| "toggle-review".into()).child(
                        Button::new("toggle-review", review_label)
                            .style(ButtonStyle::Subtle)
                            .label_size(LabelSize::Default)
                            .corner_radius(GLASS_RADIUS_MEDIUM)
                            .toggle_state(review_open)
                            .start_icon(Icon::new(IconName::FileDiff).size(IconSize::Small))
                            .tooltip(Tooltip::for_action_title("Review Changes", &ToggleReview))
                            .on_click({
                                let view = view.clone();
                                move |_, window, cx| {
                                    let Some(view) = &view else { return };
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
                                .on_click(move |_, window, cx| {
                                    let Some(view) = &view else { return };
                                    view.update(cx, |view, cx| view.browse_files(window, cx))
                                        .ok();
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
                .child(Self::render_close_session_button(cx))
                .into_any_element(),
        )
    }

    fn render_harness_button(&self, harness: Harness, cx: &mut Context<Self>) -> AnyElement {
        let selected = harness == self.selected_harness;
        let missing = self.harnesses_detected && !self.is_installed(harness);
        let color = if selected {
            Color::Default
        } else {
            Color::Muted
        };
        let fills = row_fills(cx);
        let button =
            ui::ButtonLike::new(SharedString::from(format!("harness-{}", harness.program())))
                .style(ButtonStyle::Transparent)
                .size(ButtonSize::Default)
                .height(px(30.).into())
                .child(
                    h_flex()
                        .px(px(7.))
                        .gap(design::HARNESS_ICON_GAP)
                        .child(
                            Icon::new(harness.icon())
                                .size(IconSize::Medium)
                                .color(color),
                        )
                        .child(
                            Label::new(harness.name())
                                .size(LabelSize::Default)
                                .color(color),
                        ),
                )
                .aria_label(harness.name())
                .tab_index(1isize)
                .focus_ring()
                .when(missing, |this| {
                    this.tooltip(Tooltip::text(format!(
                        "{} is not installed. Install it with: {}",
                        harness.name(),
                        harness.install_hint()
                    )))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.select_harness(harness, cx)));
        div()
            .debug_selector(move || format!("harness-pill-{}", harness.program()))
            .flex()
            .items_center()
            .h(px(30.))
            .rounded(px(9.))
            .when(missing, |this| this.opacity(0.45))
            .when(selected, |this| this.bg(fills.open))
            .when(!selected, |this| {
                this.hover(move |style| style.bg(fills.hover))
            })
            .child(button)
            .into_any_element()
    }

    fn render_start_model_picker(
        &self,
        is_narrow: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let harness = self.selected_harness;
        let catalog = self.model_catalogs.get(&harness);
        let full_label = self.start_model_label(harness, catalog);
        let name = full_label.strip_prefix("Claude ").unwrap_or(&full_label);
        // A narrow window's card has no room for a long one.
        let limit = if is_narrow { 24 } else { 60 };
        let label = SharedString::from(util::truncate_and_trailoff(name, limit));
        let tooltip = format!("Model: {name}");
        let weak_this = cx.weak_entity();
        let builder = Self::start_model_menu_builder(weak_this.clone(), harness);
        let open_weak_this = weak_this;
        let is_refreshing = self.is_model_menu_refreshing.clone();
        div()
            .debug_selector(|| "start-page-model-picker".into())
            .child(
                PopoverMenu::new("start-page-model-menu")
                    .with_handle(self.model_menu.clone())
                    .anchor(Anchor::TopLeft)
                    .on_open(Rc::new(move |_window, cx| {
                        if is_refreshing.get() {
                            return;
                        }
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
                            .size(ButtonSize::Default)
                            .label_size(LabelSize::Default)
                            .color(Color::Default)
                            .truncate(true)
                            .tab_index(3isize)
                            .focus_ring(),
                        Tooltip::text(tooltip),
                    ),
            )
    }

    fn render_start_effort_picker(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let harness = self.selected_harness;
        let StartEffort { label, levels } = self.start_effort(harness, cx)?;
        let weak_this = cx.weak_entity();
        let builder = Self::start_effort_menu_builder(
            weak_this.clone(),
            harness,
            levels,
            self.effort_status(harness),
        );
        let is_refreshing = self.is_effort_menu_refreshing.clone();
        Some(
            div()
                .debug_selector(|| "start-page-effort-picker".into())
                .child(
                    PopoverMenu::new("start-page-effort-menu")
                        .with_handle(self.effort_menu.clone())
                        .anchor(Anchor::TopLeft)
                        .on_open(Rc::new(move |_window, cx| {
                            if is_refreshing.get() {
                                return;
                            }
                            let weak_this = weak_this.clone();
                            cx.defer(move |cx| {
                                weak_this
                                    .update(cx, |this, cx| this.ensure_effort_levels(cx))
                                    .ok();
                            });
                        }))
                        .menu(move |window, cx| builder(window, cx))
                        .trigger_with_tooltip(
                            Button::new("start-page-effort-picker-trigger", label)
                                .style(ButtonStyle::Subtle)
                                .size(ButtonSize::Default)
                                .label_size(LabelSize::Default)
                                .color(Color::Muted)
                                .truncate(true)
                                .tab_index(4isize)
                                .focus_ring()
                                .end_icon(
                                    Icon::new(IconName::ChevronDown)
                                        .size(IconSize::XSmall)
                                        .color(Color::Muted),
                                ),
                            Tooltip::text("Effort"),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_folder_chip(&self, is_narrow: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let label: SharedString = self
            .selected_folder
            .as_deref()
            .map(folder_name)
            .unwrap_or_else(|| "Choose a folder…".into());
        let folder_arrow = Icon::new(IconName::ChevronDown)
            .size(IconSize::XSmall)
            .color(Color::Placeholder);
        let full_path: SharedString = self
            .selected_folder
            .as_ref()
            .map(|folder| folder.to_string_lossy().to_string().into())
            .unwrap_or_else(|| "The folder the agent works in".into());
        let mut folders = self.folders.clone();
        for folder in self.session_folders(cx) {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        }
        let selected = self.selected_folder.clone();
        let this = cx.weak_entity();
        PopoverMenu::new("agent-folder-menu")
            .with_handle(self.folder_menu.clone())
            .anchor(Anchor::TopLeft)
            .trigger_with_tooltip(
                Button::new(
                    "agent-folder",
                    // A narrow window has no room for a long name beside the branch.
                    util::truncate_and_trailoff(&label, if is_narrow { 24 } else { 80 }),
                )
                .style(ButtonStyle::Subtle)
                .tab_index(5isize)
                .focus_ring()
                .label_size(LabelSize::Small)
                .color(Color::Placeholder)
                .start_icon(
                    Icon::new(IconName::Folder)
                        .size(IconSize::XSmall)
                        .color(Color::Placeholder),
                )
                .end_icon(folder_arrow),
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
            CheckoutMode::Local => match self.checkouts.current_branch() {
                Some(branch) => format!("Local · {branch}").into(),
                None => "Local".into(),
            },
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
        let worktrees = self
            .checkouts
            .worktrees
            .iter()
            .filter(|worktree| {
                self.selected_folder
                    .as_ref()
                    .is_none_or(|folder| !folder.starts_with(&worktree.path))
            })
            .cloned()
            .collect::<Vec<_>>();
        let selected_worktree = self.selected_worktree.clone();
        let this = cx.weak_entity();
        // The label is cut short when the row has no room for it.
        let tooltip = format!("Where the agent works: {label}");
        PopoverMenu::new("agent-checkout-menu")
            .with_handle(self.checkout_menu.clone())
            .anchor(Anchor::TopLeft)
            .trigger_with_tooltip(
                Button::new("agent-checkout", label)
                    .style(ButtonStyle::Subtle)
                    .truncate(true)
                    .tab_index(6isize)
                    .focus_ring()
                    .label_size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .start_icon(
                        Icon::new(IconName::GitBranch)
                            .size(IconSize::XSmall)
                            .color(Color::Placeholder),
                    )
                    .end_icon(
                        Icon::new(IconName::ChevronDown)
                            .size(IconSize::XSmall)
                            .color(Color::Placeholder),
                    ),
                Tooltip::text(tooltip),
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

    fn render_composer(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let harness_buttons = Harness::ALL
            .iter()
            .map(|harness| self.render_harness_button(*harness, cx))
            .collect::<Vec<_>>();
        let missing_harness = (self.harnesses_detected
            && !self.is_installed(self.selected_harness))
        .then(|| missing_harness_message(self.selected_harness));
        let is_repository = self.checkouts.is_repository;
        let is_narrow = window.viewport_size().width < px(900.);
        let mode_picker = self.render_start_mode_picker(cx).into_any_element();
        let model_picker = self
            .render_start_model_picker(is_narrow, cx)
            .into_any_element();
        let effort_picker = self.render_start_effort_picker(cx);
        let folder_chip = self.render_folder_chip(is_narrow, cx).into_any_element();
        let checkout_chip = is_repository.then(|| self.render_checkout_chip(cx).into_any_element());
        let worktree_form = self
            .worktree_form
            .clone()
            .filter(|_| self.checkout_mode == CheckoutMode::NewWorktree);
        let error = self.error.clone().filter(|error| {
            worktree_form.as_ref().is_none_or(|form| {
                let form = form.read(cx);
                let error: &str = error.as_ref();
                form.shown_branch_problem(cx).as_deref() != Some(error)
                    && form.shown_location_problem(cx).as_deref() != Some(error)
            })
        });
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

        let start_button = ui::ButtonLike::new("start-agent-session")
            .style(ButtonStyle::Transparent)
            .width(design::ROUND_BUTTON_SIDE)
            .height(design::ROUND_BUTTON_SIDE.into())
            .child(
                Icon::new(IconName::ArrowUp)
                    .size(IconSize::Medium)
                    .color(Color::Custom(gpui::white())),
            )
            .disabled(starting)
            .tab_index(2isize)
            .focus_ring()
            .aria_label(if starting { "Starting…" } else { "Start" })
            .when(starting, |this| this.tooltip(Tooltip::text("Starting…")))
            .when(!starting, |this| {
                this.tooltip(Tooltip::for_action_title_in(
                    "Start",
                    &StartSession,
                    &prompt_focus_handle,
                ))
            })
            .on_click(
                cx.listener(|this, _, window, cx| this.start_session(&StartSession, window, cx)),
            );
        let card = composer_card(cx)
            .debug_selector(|| "start-session-card".into())
            .capture_action(cx.listener(|this, _: &editor::actions::Paste, window, cx| {
                if this.paste_into_prompt(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .children(
                attached_images_strip(&self.prompt_images, &self.prompt_editor, cx)
                    .map(|strip| strip.px(px(12.)).pt(px(12.))),
            )
            .children(
                attached_files_strip(
                    &self.prompt_editor,
                    self.prompt_directory().unwrap_or(Path::new("")),
                    Rc::new(|path, window, cx| {
                        open_in_editor::show_file_in_editor(path, window, cx)
                    }),
                    cx,
                )
                .map(|strip| strip.px(px(12.)).pt(px(12.))),
            )
            .child(
                start_prompt::capture_keys(&self.start_prompt, div())
                    .key_context("AgentPrompt")
                    .track_focus(&prompt_focus_handle)
                    .px(px(15.))
                    .pt(px(12.))
                    .pb(px(6.))
                    .child(text_field(&self.prompt_editor, AgentText::Message, cx)),
            )
            .child(
                h_flex()
                    .px(px(8.))
                    .pb(px(8.))
                    .pt(px(2.))
                    .gap(px(2.))
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .min_w_0()
                            .items_center()
                            .gap(px(2.))
                            .child(attach_button(cx.listener(|_, _, window, cx| {
                                pick_files(window, cx, |this: &mut Self, paths, window, cx| {
                                    this.attach_to_prompt(Incoming::Files(paths), window, cx)
                                })
                            })))
                            .child(mode_picker),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .gap(px(2.))
                            .child(model_picker)
                            .children(
                                effort_picker
                                    .map(|picker| div().ml(design::EFFORT_PULL).child(picker)),
                            )
                            .child(
                                div()
                                    .debug_selector(|| "start-agent-session".into())
                                    .ml(px(6.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .size(design::ROUND_BUTTON_SIDE)
                                            .rounded_full()
                                            .bg(cx.theme().colors().text_accent)
                                            .child(start_button),
                                    ),
                            ),
                    ),
            );
        let card = accept_file_drops(
            card,
            cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.attach_to_prompt(Incoming::Files(paths.paths().to_vec()), window, cx)
            }),
        );

        let card = start_prompt::with_list(&self.start_prompt, card);

        let location = h_flex()
            .w_full()
            .h(px(30.))
            .px(px(9.))
            .gap(px(2.))
            .items_center()
            .child(
                // The branch gives way, so that a short name stays whole.
                div()
                    .flex_none()
                    .debug_selector(|| "agent-folder".into())
                    .child(folder_chip),
            )
            .children(checkout_chip.map(|chip| {
                div()
                    .min_w_0()
                    .debug_selector(|| "agent-checkout".into())
                    .child(chip)
            }));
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
            .px(design::COLUMN_MARGIN)
            .child(
                design::column()
                    .flex_col()
                    .pb(START_PAGE_BOTTOM_SPACE)
                    .child(
                        div()
                            .px(design::COLUMN_INSET)
                            .pb(px(16.))
                            .child(Headline::new("New session").size(HeadlineSize::XLarge)),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap(px(4.))
                            .px(px(8.))
                            .pb(px(10.))
                            .children(harness_buttons),
                    )
                    .child(card)
                    .child(location)
                    .children(worktree_card.map(|card| div().pt(px(12.)).child(card)))
                    .when_some(missing_harness, |this, warning| {
                        this.child(
                            h_flex()
                                .debug_selector(|| "missing-harness".into())
                                .pt(px(12.))
                                .px(px(8.))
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
                    .when_some(error, |this, error| {
                        this.child(
                            h_flex()
                                .debug_selector(|| "start-session-error".into())
                                .pt(px(12.))
                                .px(px(8.))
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

    fn render_close_session_button(cx: &mut Context<Self>) -> impl IntoElement {
        CloseButton::new("close-session", CloseButtonSize::Header)
            .icon_color(Color::Default)
            .aria_label("Stop and close session")
            .tooltip(Tooltip::for_action_title(
                "Stop and Close Session",
                &CloseSession,
            ))
            .on_click(
                cx.listener(|this, _, window, cx| this.close_session(&CloseSession, window, cx)),
            )
    }
}

#[derive(Clone, Copy)]
enum Unanswered {
    SendAgain,
    Leave,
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

async fn load_folder_repository(
    fs: &Arc<dyn Fs>,
    folder: &Path,
    git_binary: Option<&Path>,
    cx: &AsyncApp,
) -> anyhow::Result<Option<worktree::FolderRepository>> {
    let fs = fs.clone();
    let folder = folder.to_path_buf();
    let git_binary = git_binary.map(Path::to_path_buf);
    cx.background_spawn(async move {
        worktree::repository_for_folder(fs.as_ref(), &folder, git_binary.as_deref()).await
    })
    .await
}

async fn remove_shell_folder_file(fs: &dyn Fs, file: &Path) -> anyhow::Result<()> {
    let options = RemoveOptions {
        recursive: false,
        ignore_if_not_exists: true,
    };
    fs.remove_file(file, options).await
}

/// The branch checked out in `folder`. A folder outside git, or a repository
/// git cannot read, still starts a session; it just shows no branch.
async fn local_branch(
    fs: &Arc<dyn Fs>,
    folder: &Path,
    git_binary: Option<&Path>,
    cx: &AsyncApp,
) -> Option<SharedString> {
    let fs = fs.clone();
    let folder = folder.to_path_buf();
    let git_binary = git_binary.map(Path::to_path_buf);
    cx.background_spawn(async move {
        checked_out_branch(fs.as_ref(), &folder, git_binary.as_deref())
            .await
            .log_err()?
            .flatten()
    })
    .await
}

/// `None` when `folder` is in no checkout, `Some(None)` when its head is detached.
async fn checked_out_branch(
    fs: &dyn Fs,
    folder: &Path,
    git_binary: Option<&Path>,
) -> anyhow::Result<Option<Option<SharedString>>> {
    let Some(repository) = worktree::repository_for_folder(fs, folder, git_binary).await? else {
        return Ok(None);
    };
    let work_directory = fs.canonicalize(&repository.work_directory).await?;
    Ok(worktree::list_worktrees(repository.repository.as_ref())
        .await?
        .into_iter()
        .find(|worktree| {
            worktree.path == work_directory || worktree.path == repository.work_directory
        })
        .map(|worktree| worktree.branch.map(Into::into)))
}

async fn resolve_checkout(
    fs: &Arc<dyn Fs>,
    folder: &Path,
    checkout: CheckoutChoice,
    git_binary: Option<&Path>,
    base_fetch: BaseFetch,
    cx: &mut AsyncApp,
) -> anyhow::Result<ResolvedCheckout> {
    match checkout {
        CheckoutChoice::Local => Ok(ResolvedCheckout {
            directory: folder.to_path_buf(),
            branch: local_branch(fs, folder, git_binary, cx).await,
            is_linked_worktree: false,
        }),
        CheckoutChoice::NewWorktree(request) => {
            // The session keeps the folder's place inside the repository when the
            // form's repository is the folder's; a repository chosen apart from the
            // folder starts the session at the worktree's root.
            let folder_repository = load_folder_repository(fs, folder, git_binary, cx)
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
                        load_folder_repository(fs, &request.repository, git_binary, cx)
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
                worktree::create_worktree_or_roll_back(fs.as_ref(), &repository, &request).await?;
            Ok(ResolvedCheckout {
                directory: worktree::present_session_directory(fs.as_ref(), &repository, &worktree)
                    .await,
                branch: Some(request.branch_name().to_string().into()),
                is_linked_worktree: true,
            })
        }
        CheckoutChoice::ExistingWorktree { path } => {
            let repository = load_folder_repository(fs, folder, git_binary, cx)
                .await?
                .ok_or_else(|| {
                    anyhow::anyhow!("{} is not in a git repository", folder.display())
                })?;
            let worktrees =
                worktree::list_present_worktrees(fs.as_ref(), repository.repository.as_ref())
                    .await?;
            let entry = worktrees
                .into_iter()
                .find(|worktree| worktree.path == path)
                .ok_or_else(|| anyhow::anyhow!("{} is no longer a worktree", path.display()))?;
            Ok(ResolvedCheckout {
                directory: worktree::present_session_directory(
                    fs.as_ref(),
                    &repository,
                    &entry.path,
                )
                .await,
                branch: entry.branch.map(Into::into),
                is_linked_worktree: !entry.is_main,
            })
        }
    }
}

impl AgentsWindow {
    /// The active session, or the page that starts one.
    fn render_content(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let content = self.render_content_on_screen(window, cx);
        if self.held_content.is_none() {
            return content;
        }
        // The title is that of the session being read, so nothing may be sent to or answered in
        // the one that is still on screen. The keyboard has left it already.
        div()
            .relative()
            .size_full()
            .child(content)
            .child(
                div()
                    .id("held-agents-content")
                    .absolute()
                    .inset_0()
                    .occlude(),
            )
            .into_any_element()
    }

    fn render_content_on_screen(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(session) = self.content_session() {
            session
                .view
                .read(cx)
                .set_room(self.content_width(window, cx));
            // Not cached: a cached view draws all views in it again with it, and this one only
            // places the transcript, the composer and the inspector, which are cached.
            return div()
                .size_full()
                .child(session.view.clone())
                .into_any_element();
        }
        let is_stored = self
            .active_session
            .is_some_and(|id| self.store.read(cx).entry(id).is_some());
        if is_stored && self.content_on_screen().is_none() {
            // Its conversation is still being read.
            let page = v_flex().size_full().into_any_element();
            return ui::island(page, cx).into_any_element();
        }
        let start_page = self.render_composer(window, cx).into_any_element();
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

struct AgentsTitleRow {
    agents_window: WeakEntity<AgentsWindow>,
    _redraw_with_window: Subscription,
    #[cfg(test)]
    render_count: usize,
}

impl AgentsTitleRow {
    fn new(agents_window: &Entity<AgentsWindow>, cx: &mut Context<Self>) -> Self {
        Self {
            agents_window: agents_window.downgrade(),
            _redraw_with_window: cx.observe(agents_window, |_, _, cx| cx.notify()),
            #[cfg(test)]
            render_count: 0,
        }
    }
}

impl Render for AgentsTitleRow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.render_count += 1;
        }
        match self.agents_window.upgrade() {
            Some(agents_window) => agents_window.update(cx, |this, cx| {
                this.render_title_row(window, cx).into_any_element()
            }),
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
        let title_row = AnyView::from(self.title_row.clone()).cached(
            StyleRefinement::default()
                .flex_none()
                .w_full()
                .h(platform_title_bar::title_bar_extent(window, cx)),
        );
        let colors = cx.theme().colors();
        let mut key_context = KeyContext::new_with_defaults();
        key_context.add("AgentsWindow");
        if self.active_session.is_none() {
            key_context.add("composer");
        }

        v_flex()
            .key_context(key_context)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::start_session))
            .on_action(cx.listener(Self::new_session))
            .on_action(cx.listener(Self::close_session))
            .on_action(cx.listener(Self::open_session_folder))
            .on_action(cx.listener(Self::retry_session))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::toggle_history))
            .on_action(cx.listener(Self::focus_session_filter))
            .on_action(cx.listener(Self::toggle_session_switcher))
            .on_action(cx.listener(Self::rename_selected_session))
            .on_action(cx.listener(Self::toggle_review))
            .on_action(cx.listener(Self::stop_turn))
            .on_key_down(cx.listener(Self::type_ahead))
            .when(self.session_load.is_some(), |this| {
                // The Edit menu has Paste, too.
                this.on_action(cx.listener(|this, _: &editor::actions::Paste, window, cx| {
                    this.paste_ahead(window, cx)
                }))
            })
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
            .debug_selector(|| "agents-window-frame".into())
            .bg(colors.background)
            .text_color(colors.text)
            .font(ui_font)
            .child(ui::frame_image_layer(Corners::default()))
            // Painted first so the header's buttons sit above it and get the
            // clicks.
            .child(drag_area)
            .child(title_row)
            .child(
                h_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px(metrics.column_gap)
                    .pb(metrics.gap)
                    .gap(metrics.column_gap)
                    .children(sidebar)
                    .child(
                        div()
                            .debug_selector(|| "agents-window-content".into())
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .map(|this| {
                                let content = AnyView::from(self.content.clone());
                                if self.active_session.is_some() {
                                    // The parts of a chat are kept from the frame before one by
                                    // one, which GPUI cannot do inside of a view that is itself
                                    // kept.
                                    this.child(content)
                                } else {
                                    this.child(
                                        content.cached(StyleRefinement::default().size_full()),
                                    )
                                }
                            }),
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
            .children(self.render_open_timer(cx))
    }
}

/// Where the contents of the title row start, to keep clear of the window's buttons.
fn window_controls_inset(window: &Window) -> Pixels {
    let hides_controls = window.is_fullscreen() || window.is_simple_fullscreen();
    match PlatformStyle::platform() {
        PlatformStyle::Mac if !hides_controls => px(TRAFFIC_LIGHT_PADDING),
        PlatformStyle::Mac | PlatformStyle::Linux | PlatformStyle::Windows => px(8.),
    }
}

fn cleanup_detail(worktree: &Path, ignored: anyhow::Result<Vec<String>>) -> String {
    const NAMED: usize = 10;
    let mut detail = format!("{}\nIts branch stays.", worktree.display());
    match ignored {
        Ok(ignored) if ignored.is_empty() => {}
        Ok(ignored) => {
            detail.push_str("\n\nThese files are ignored by git and will be deleted too:");
            for path in ignored.iter().take(NAMED) {
                detail.push('\n');
                detail.push_str(path);
            }
            if ignored.len() > NAMED {
                detail.push_str(&format!("\nand {} more", ignored.len() - NAMED));
            }
        }
        Err(error) => {
            log::warn!("listing the ignored files of a worktree: {error:#}");
            detail.push_str("\n\nFiles that git ignores will be deleted too.");
        }
    }
    detail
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

#[cfg(test)]
fn session_subtitle(session: &AgentSession) -> String {
    let (folder, branch) = session.shown_checkout();
    folder_and_branch(folder, branch.as_ref())
}

fn folder_and_branch(project: &Path, branch: Option<&SharedString>) -> String {
    let mut parts = vec![folder_name(project).to_string()];
    if let Some(branch) = branch {
        parts.push(branch.to_string());
    }
    parts.join(" · ")
}

pub(crate) fn floating_card(cx: &App) -> Div {
    let fill = cx
        .theme()
        .colors()
        .editor_background
        .alpha(1.)
        .blend(ui::raised_fill(cx));
    composer_card(cx).bg(fill)
}

pub(crate) fn composer_card(cx: &App) -> Div {
    ui::raised_card(design::CARD_RADIUS, cx)
        .border_color(design::composer_border(cx))
        .v_flex()
        .w_full()
}

#[cfg(test)]
fn unanswered_texts(entries: &[thread::ThreadEntry]) -> Vec<&SharedString> {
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
        return Vec::new();
    }
    entries
        .iter()
        .filter_map(|entry| match entry {
            ThreadEntry::User { text } => Some(text),
            _ => None,
        })
        .collect()
}

/// The message a failed session starts again with: its only one, as long as the agent never
/// answered it, since a session that got further has a history a new agent would not know.
#[cfg(test)]
fn unanswered_prompt(entries: &[thread::ThreadEntry]) -> Option<String> {
    let texts = unanswered_texts(entries);
    let [text] = texts.as_slice() else {
        return None;
    };
    Some(text.to_string())
}

fn worktree_label(worktree: &WorktreeEntry) -> SharedString {
    let branch = worktree.branch.as_deref().unwrap_or("detached");
    format!("{branch} — {}", worktree.path.display()).into()
}

/// When the user last signed in to `harness` or out of it, if a file tells that.
fn sign_in_changed_at(harness: Harness, environment: &UsageEnvironment) -> Option<DateTime<Utc>> {
    let files = match harness {
        Harness::Codex => {
            let home = environment.codex_home.clone();
            vec![
                home.unwrap_or_else(|| environment.home.join(".codex"))
                    .join("auth.json"),
            ]
        }
        Harness::Omp => {
            let agent = environment.home.join(".omp/agent");
            vec![agent.join("agent.db"), agent.join("agent.db-wal")]
        }
        // Their own sessions tell of another account: Claude Code keeps its sign-in in the
        // Keychain, and Kiro in a database that changes all the time.
        Harness::ClaudeCode | Harness::KiroCli => Vec::new(),
    };
    files
        .iter()
        .filter_map(|file| file.metadata().ok()?.modified().ok())
        .max()
        .map(DateTime::<Utc>::from)
}

fn lists_model(models: &ThreadOption, model: &str) -> bool {
    models
        .choices
        .iter()
        .any(|choice| choice.value == model || choice.name == model)
}

fn folder_name(path: &Path) -> SharedString {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
        .into()
}

#[cfg(feature = "test-support")]
pub mod test_support;

#[cfg(feature = "bench-support")]
pub mod bench_support;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod command_changes_tests;
#[cfg(test)]
mod flicker_tests;
#[cfg(test)]
mod saved_sessions_tests;
#[cfg(test)]
mod window_swap_tests;
#[cfg(test)]
mod working_folder_tests;
#[cfg(test)]
mod worktree_scenario_tests;
