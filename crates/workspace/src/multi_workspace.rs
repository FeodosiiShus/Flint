#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2569 lines")
)]
use anyhow::{Context as _, Result};
use fs::Fs;

use gpui::{
    AnyView, App, Context, DragMoveEvent, Entity, EntityId, EventEmitter, FocusHandle, Focusable,
    ManagedView, MouseButton, Pixels, Render, Subscription, Task, TaskExt, WeakEntity, Window,
    WindowHandle, WindowId, actions, deferred, px,
};
pub use project::ProjectGroupKey;
use project::{Project, Worktree, lsp_store::PauseScope, project_settings::ProjectSettings};
pub use settings::SidebarSide;
use settings::{DefaultOpenBehavior, Settings as _};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use theme::ClientDecorationsExt as _;
use ui::{PanelEdge, ResizeHandle, SurfaceMotion, SurfacePresence, prelude::*};
use util::ResultExt;
use util::path_list::PathList;
use util::paths::PathExt as _;

use crate::{
    CloseIntent, CloseWindow, DockPosition, Event as WorkspaceEvent, Item, ModalView, OpenMode,
    OpenOptions, OpenResult, Panel, Workspace, WorkspaceId, WorkspaceSettings,
    client_side_decorations, persistence::model::MultiWorkspaceState,
};

actions!(
    multi_workspace,
    [
        /// Toggles the workspace switcher sidebar.
        ToggleWorkspaceSidebar,
        /// Closes the workspace sidebar.
        CloseWorkspaceSidebar,
        /// Moves focus to or from the workspace sidebar without closing it.
        FocusWorkspaceSidebar,
        /// Switches to the next project in this window.
        NextProject,
        /// Switches to the previous project in this window.
        PreviousProject,
        /// Moves the active project up in the sidebar.
        MoveProjectUp,
        /// Moves the active project down in the sidebar.
        MoveProjectDown,
        /// Moves the active project from this window to a new window.
        MoveProjectToNewWindow,
    ]
);

#[derive(Default)]
pub struct SidebarRenderState {
    pub open: bool,
    pub side: SidebarSide,
}

const BACKGROUND_LANGUAGE_SERVERS_CHECK_INTERVAL: Duration = Duration::from_secs(60);
/// How much longer the servers run that take long to load a project again: two hours by default.
const SLOW_LANGUAGE_SERVER_TIMEOUT_FACTOR: u32 = 12;

fn background_language_server_timeout(cx: &App) -> Option<Duration> {
    ProjectSettings::get_global(cx)
        .global_lsp_settings
        .background_timeout()
}

fn resume_language_servers(workspace: &Entity<Workspace>, cx: &mut App) {
    let lsp_store = workspace.read(cx).project().read(cx).lsp_store();
    lsp_store.update(cx, |lsp_store, cx| lsp_store.resume_language_servers(cx));
}

fn pause_language_servers(workspace: &Entity<Workspace>, scope: PauseScope, cx: &mut App) -> bool {
    let lsp_store = workspace.read(cx).project().read(cx).lsp_store();
    lsp_store.update(cx, |lsp_store, cx| {
        lsp_store.pause_language_servers(scope, cx)
    })
}

#[cfg(test)]
pub(crate) struct MemoryShortageForTest;

#[cfg(test)]
impl gpui::Global for MemoryShortageForTest {}

#[cfg(test)]
fn is_memory_short(cx: &App) -> bool {
    cx.has_global::<MemoryShortageForTest>()
}

/// Whether macOS itself reports that memory is short, as Activity Monitor shows in yellow or red.
#[cfg(all(target_os = "macos", not(test)))]
fn is_memory_short(_: &App) -> bool {
    const PRESSURE_WARNING: libc::c_int = 2;
    let mut level: libc::c_int = 0;
    let mut size = std::mem::size_of_val(&level);
    // SAFETY: the name is a C string, and `size` is the size of `level`, which the call fills.
    let status = unsafe {
        libc::sysctlbyname(
            c"kern.memorystatus_vm_pressure_level".as_ptr(),
            (&raw mut level).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    status == 0 && level >= PRESSURE_WARNING
}

#[cfg(all(not(target_os = "macos"), not(test)))]
fn is_memory_short(_: &App) -> bool {
    false
}

/// Stops the slow servers of background projects beyond the number that the settings allow, over
/// all windows. The projects that were shown last keep theirs, and nobody waits for a slow server
/// after a short look at other projects. While memory is short, the project that was left longest
/// ago loses its servers, one at a time until there is enough again.
fn limit_slow_language_servers_in_background(cx: &mut App) {
    let Some(timeout) = background_language_server_timeout(cx) else {
        return;
    };
    let now = cx.background_executor().now();
    let limit = ProjectSettings::get_global(cx)
        .global_lsp_settings
        .max_slow_servers_in_background as usize;
    let mut hidden_projects = cx
        .windows()
        .into_iter()
        .filter_map(|window| window.downcast::<MultiWorkspace>())
        .filter_map(|window| window.read(cx).ok())
        .flat_map(|multi_workspace| &multi_workspace.held)
        .filter_map(|held| Some((held.hidden_since?, held.workspace.clone())))
        .collect::<Vec<_>>();
    hidden_projects.sort_by_key(|(hidden_since, _)| std::cmp::Reverse(*hidden_since));
    let slow_server_count = |workspace: &Entity<Workspace>, cx: &App| {
        let lsp_store = workspace.read(cx).project().read(cx).lsp_store();
        lsp_store.read(cx).slow_server_count()
    };
    let mut running = 0;
    for (hidden_since, workspace) in &hidden_projects {
        running += slow_server_count(workspace, cx);
        if running > limit && now.saturating_duration_since(*hidden_since) >= timeout {
            pause_language_servers(workspace, PauseScope::SlowServers, cx);
        }
    }

    if is_memory_short(cx) {
        for (hidden_since, workspace) in hidden_projects.iter().rev() {
            if now.saturating_duration_since(*hidden_since) >= timeout
                && slow_server_count(workspace, cx) > 0
                && pause_language_servers(workspace, PauseScope::SlowServers, cx)
            {
                break;
            }
        }
    }
}

pub enum MultiWorkspaceEvent {
    ActiveWorkspaceChanged {
        source_workspace: Option<WeakEntity<Workspace>>,
    },
    WorkspaceAdded(Entity<Workspace>),
    WorkspaceRemoved(EntityId),
    ProjectGroupsChanged,
}

pub enum SidebarEvent {
    SerializeNeeded,
}

pub trait Sidebar: Focusable + Render + EventEmitter<SidebarEvent> + Sized {
    fn width(&self, cx: &App) -> Pixels;
    fn set_width(&mut self, width: Option<Pixels>, cx: &mut Context<Self>);
    fn side(&self, _cx: &App) -> SidebarSide;

    /// Makes focus reset back to the search editor upon toggling the sidebar from outside
    fn prepare_for_focus(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}
    /// Activates the next or previous project.
    fn cycle_project(&mut self, _forward: bool, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// Return an opaque JSON blob of sidebar-specific state to persist.
    fn serialized_state(&self, _cx: &App) -> Option<String> {
        None
    }

    /// Restore sidebar state from a previously-serialized blob.
    fn restore_serialized_state(
        &mut self,
        _state: &str,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }
}

pub trait SidebarHandle: 'static + Send + Sync {
    fn width(&self, cx: &App) -> Pixels;
    fn set_width(&self, width: Option<Pixels>, cx: &mut App);
    fn focus_handle(&self, cx: &App) -> FocusHandle;
    fn focus(&self, window: &mut Window, cx: &mut App);
    fn prepare_for_focus(&self, window: &mut Window, cx: &mut App);
    fn to_any(&self) -> AnyView;
    fn entity_id(&self) -> EntityId;
    fn cycle_project(&self, forward: bool, window: &mut Window, cx: &mut App);

    fn side(&self, cx: &App) -> SidebarSide;
    fn serialized_state(&self, cx: &App) -> Option<String>;
    fn restore_serialized_state(&self, state: &str, window: &mut Window, cx: &mut App);
}

#[derive(Clone)]
pub struct DraggedSidebar;

impl Render for DraggedSidebar {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

impl<T: Sidebar> SidebarHandle for Entity<T> {
    fn width(&self, cx: &App) -> Pixels {
        self.read(cx).width(cx)
    }

    fn set_width(&self, width: Option<Pixels>, cx: &mut App) {
        self.update(cx, |this, cx| this.set_width(width, cx))
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.read(cx).focus_handle(cx)
    }

    fn focus(&self, window: &mut Window, cx: &mut App) {
        let handle = self.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn prepare_for_focus(&self, window: &mut Window, cx: &mut App) {
        self.update(cx, |this, cx| this.prepare_for_focus(window, cx));
    }

    fn to_any(&self) -> AnyView {
        self.clone().into()
    }

    fn entity_id(&self) -> EntityId {
        Entity::entity_id(self)
    }

    fn cycle_project(&self, forward: bool, window: &mut Window, cx: &mut App) {
        let entity = self.clone();
        window.defer(cx, move |window, cx| {
            entity.update(cx, |this, cx| {
                this.cycle_project(forward, window, cx);
            });
        });
    }

    fn side(&self, cx: &App) -> SidebarSide {
        self.read(cx).side(cx)
    }

    fn serialized_state(&self, cx: &App) -> Option<String> {
        self.read(cx).serialized_state(cx)
    }

    fn restore_serialized_state(&self, state: &str, window: &mut Window, cx: &mut App) {
        self.update(cx, |this, cx| {
            this.restore_serialized_state(state, window, cx)
        })
    }
}

#[derive(Clone)]
pub struct ProjectGroup {
    pub key: ProjectGroupKey,
    pub workspaces: Vec<Entity<Workspace>>,
    pub expanded: bool,
}

pub struct SerializedProjectGroupState {
    pub key: ProjectGroupKey,
    pub expanded: bool,
}

#[derive(Clone)]
pub struct ProjectGroupState {
    pub key: ProjectGroupKey,
    pub expanded: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RemovalIntent {
    KeepProject,
    CloseProject,
}

/// Which workspace takes over the window when the displayed one is removed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ReplacementPolicy {
    /// Another workspace of the same project group, then the nearest project group.
    ProjectGroups,
    /// The neighbouring project tab, else an empty workspace.
    ProjectTabs,
}

/// One button of the project tab strip in the title bar.
#[derive(Clone, Debug)]
pub struct ProjectTab {
    pub workspace: Entity<Workspace>,
    pub title: SharedString,
    pub path: Arc<Path>,
}

/// One row per workspace held by this window. The displayed workspace is
/// always one of these rows. `pinned` records whether the workspace survives
/// being navigated away from; `activated_at` records when it was last
/// displayed.
struct HeldWorkspace {
    workspace: Entity<Workspace>,
    pinned: bool,
    activated_at: Option<u64>,
    /// When the workspace went to the background, `None` while it is displayed.
    hidden_since: Option<Instant>,
}

pub struct MultiWorkspace {
    window_id: WindowId,
    held: Vec<HeldWorkspace>,
    project_groups: Vec<ProjectGroupState>,
    /// Source of truth for which workspace is presented in this window, shared
    /// with each member `Workspace` so they can tell whether they own the
    /// platform window's title and edited indicator. This only exists to prevent
    /// Workspaces from having to read their parent MultiWorkspace to check
    /// chrome ownership, as that might cause a double lease. Kept in sync with
    /// `active_workspace`.
    active_workspace_id: Rc<Cell<EntityId>>,
    sidebar: Option<Box<dyn SidebarHandle>>,
    sidebar_presence: SurfacePresence,
    sidebar_overlay: Option<AnyView>,
    pending_removal_tasks: Vec<Task<()>>,
    _serialize_task: Option<Task<()>>,
    _pause_language_servers: Task<()>,
    _subscriptions: Vec<Subscription>,
    previous_focus_handle: Option<FocusHandle>,
}

impl EventEmitter<MultiWorkspaceEvent> for MultiWorkspace {}

impl MultiWorkspace {
    pub fn sidebar_side(&self, cx: &App) -> SidebarSide {
        self.sidebar
            .as_ref()
            .map_or(SidebarSide::Left, |s| s.side(cx))
    }

    pub fn sidebar_render_state(&self, cx: &App) -> SidebarRenderState {
        SidebarRenderState {
            open: self.sidebar_open() && self.multi_workspace_enabled(),
            side: self.sidebar_side(cx),
        }
    }

    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let release_subscription = cx.on_release(|this: &mut MultiWorkspace, _cx| {
            if let Some(task) = this._serialize_task.take() {
                task.detach();
            }
            for task in std::mem::take(&mut this.pending_removal_tasks) {
                task.detach();
            }
        });
        Self::subscribe_to_workspace(&workspace, window, cx);
        let weak_self = cx.weak_entity();
        let active_workspace_id = Rc::new(Cell::new(workspace.entity_id()));
        workspace.update(cx, |workspace, _cx| {
            workspace.set_multi_workspace(weak_self, active_workspace_id.clone());
        });
        // A background tab can be moved to a window of its own, where it is displayed.
        resume_language_servers(&workspace, cx);
        Self {
            window_id: window.window_handle().window_id(),
            held: vec![HeldWorkspace {
                workspace,
                pinned: false,
                activated_at: Some(0),
                hidden_since: None,
            }],
            project_groups: Vec::new(),
            active_workspace_id,
            sidebar: None,
            sidebar_presence: SurfacePresence::new(),
            sidebar_overlay: None,
            pending_removal_tasks: Vec::new(),
            _serialize_task: None,
            _pause_language_servers: Self::pause_language_servers_periodically(cx),
            _subscriptions: vec![release_subscription],
            previous_focus_handle: None,
        }
    }

    pub fn register_sidebar<T: Sidebar>(&mut self, sidebar: Entity<T>, cx: &mut Context<Self>) {
        self._subscriptions
            .push(cx.observe(&sidebar, |_this, _, cx| {
                cx.notify();
            }));
        self._subscriptions
            .push(cx.subscribe(&sidebar, |this, _, event, cx| match event {
                SidebarEvent::SerializeNeeded => {
                    this.serialize(cx);
                }
            }));
        self.sidebar = Some(Box::new(sidebar));
    }

    pub fn sidebar(&self) -> Option<&dyn SidebarHandle> {
        self.sidebar.as_deref()
    }

    pub fn set_sidebar_overlay(&mut self, overlay: Option<AnyView>, cx: &mut Context<Self>) {
        self.sidebar_overlay = overlay;
        cx.notify();
    }

    pub fn sidebar_open(&self) -> bool {
        self.sidebar_presence.is_shown()
    }

    pub fn multi_workspace_enabled(&self) -> bool {
        self.sidebar.is_some()
    }

    /// Whether opening or switching to another project keeps the current one open in this
    /// window, as a project tab, instead of replacing it or opening a new window.
    pub fn retains_workspaces(&self, cx: &App) -> bool {
        self.sidebar.is_some()
            || WorkspaceSettings::get_global(cx).default_open_behavior
                == DefaultOpenBehavior::ExistingWindow
    }

    pub fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multi_workspace_enabled() {
            return;
        }

        if self.sidebar_open() {
            self.close_sidebar(window, cx);
        } else {
            self.previous_focus_handle = window.focused(cx);
            self.open_sidebar(cx);
            if let Some(sidebar) = &self.sidebar {
                sidebar.prepare_for_focus(window, cx);
                sidebar.focus(window, cx);
            }
        }
    }

    pub fn close_sidebar_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multi_workspace_enabled() {
            return;
        }

        if self.sidebar_open() {
            self.close_sidebar(window, cx);
        }
    }

    pub fn focus_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multi_workspace_enabled() {
            return;
        }

        if self.sidebar_open() {
            let sidebar_is_focused = self
                .sidebar
                .as_ref()
                .is_some_and(|s| s.focus_handle(cx).contains_focused(window, cx));

            if sidebar_is_focused {
                self.restore_previous_focus(false, window, cx);
            } else {
                self.previous_focus_handle = window.focused(cx);
                if let Some(sidebar) = &self.sidebar {
                    sidebar.prepare_for_focus(window, cx);
                    sidebar.focus(window, cx);
                }
            }
        } else {
            self.previous_focus_handle = window.focused(cx);
            self.open_sidebar(cx);
            if let Some(sidebar) = &self.sidebar {
                sidebar.prepare_for_focus(window, cx);
                sidebar.focus(window, cx);
            }
        }
    }

    pub fn open_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_presence.show();
        self.sidebar_opened(cx);
    }

    /// Opens the sidebar the window had open when it was saved.
    pub(crate) fn restore_open_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_presence.show_at_once();
        self.sidebar_opened(cx);
    }

    fn sidebar_opened(&mut self, cx: &mut Context<Self>) {
        self.retain_active_workspace(cx);
        let sidebar_focus_handle = self.sidebar.as_ref().map(|s| s.focus_handle(cx));
        for workspace in self.workspaces().cloned().collect::<Vec<_>>() {
            workspace.update(cx, |workspace, _cx| {
                workspace.set_sidebar_focus_handle(sidebar_focus_handle.clone());
            });
        }
        self.serialize(cx);
        cx.notify();
    }

    pub fn close_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_presence.hide(
            SurfaceMotion::side_panel(panel_edge(self.sidebar_side(cx))),
            cx,
        );
        for workspace in self.workspaces().cloned().collect::<Vec<_>>() {
            workspace.update(cx, |workspace, _cx| {
                workspace.set_sidebar_focus_handle(None);
            });
        }
        let sidebar_has_focus = self
            .sidebar
            .as_ref()
            .is_some_and(|s| s.focus_handle(cx).contains_focused(window, cx));
        if sidebar_has_focus {
            self.restore_previous_focus(true, window, cx);
        } else {
            self.previous_focus_handle.take();
        }
        self.serialize(cx);
        cx.notify();
    }

    fn restore_previous_focus(&mut self, clear: bool, window: &mut Window, cx: &mut Context<Self>) {
        let focus_handle = if clear {
            self.previous_focus_handle.take()
        } else {
            self.previous_focus_handle.clone()
        };

        if let Some(previous_focus) = focus_handle {
            previous_focus.focus(window, cx);
        } else {
            let pane = self.workspace().read(cx).active_pane().clone();
            window.focus(&pane.read(cx).focus_handle(cx), cx);
        }
    }

    pub fn close_window(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        let Some(window_handle) = window.window_handle().downcast::<Self>() else {
            log::error!("cannot close a window whose root is not a MultiWorkspace");
            return;
        };
        cx.spawn(async move |_, cx| {
            if !crate::prepare_window_to_close(window_handle, CloseIntent::CloseWindow, cx)
                .await
                .context("preparing the window to close")?
            {
                return anyhow::Ok(());
            }

            crate::flush_windows_serialization(&[window_handle], cx).await;

            window_handle
                .update(cx, |_, window, _cx| {
                    window.remove_window();
                })
                .context("removing the closed window")?;

            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    fn subscribe_to_workspace(
        workspace: &Entity<Workspace>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let project = workspace.read(cx).project().clone();
        cx.subscribe_in(&project, window, {
            let workspace = workspace.downgrade();
            move |this, _project, event, _window, cx| match event {
                project::Event::WorktreePathsChanged { old_worktree_paths } => {
                    if let Some(workspace) = workspace.upgrade() {
                        let old_key = ProjectGroupKey::from_worktree_paths(old_worktree_paths);
                        this.handle_project_group_key_change(&workspace, &old_key, cx);
                    }
                }
                _ => {}
            }
        })
        .detach();

        cx.subscribe_in(workspace, window, |this, workspace, event, window, cx| {
            if let WorkspaceEvent::Activate = event {
                this.activate(workspace.clone(), None, window, cx);
            }
        })
        .detach();
    }

    fn handle_project_group_key_change(
        &mut self,
        workspace: &Entity<Workspace>,
        old_key: &ProjectGroupKey,
        cx: &mut Context<Self>,
    ) {
        if !self.is_workspace_retained(workspace) {
            return;
        }

        let new_key = workspace.read(cx).project_group_key(cx);
        if new_key.path_list().paths().is_empty() {
            return;
        }

        // The Project already emitted WorktreePathsChanged which the
        // sidebar handles for thread migration.
        self.rekey_project_group(old_key, &new_key, cx);
        self.serialize(cx);
        cx.notify();
    }

    fn held_index(&self, workspace: &Entity<Workspace>) -> Option<usize> {
        self.held
            .iter()
            .position(|held| held.workspace == *workspace)
    }

    pub fn is_workspace_retained(&self, workspace: &Entity<Workspace>) -> bool {
        self.held
            .iter()
            .any(|held| held.pinned && held.workspace == *workspace)
    }

    pub fn active_workspace_is_retained(&self) -> bool {
        self.held[self.displayed_index()].pinned
    }

    /// The displayed workspace is the most recently activated row.
    fn displayed_index(&self) -> usize {
        self.held
            .iter()
            .enumerate()
            .max_by_key(|(_, held)| held.activated_at)
            .expect("a window always holds at least one workspace")
            .0
    }

    /// Ensures a project group exists for `key`, creating one if needed.
    fn ensure_project_group_state(&mut self, key: ProjectGroupKey) {
        if key.path_list().paths().is_empty() {
            return;
        }

        if self.project_groups.iter().any(|group| group.key == key) {
            return;
        }

        self.project_groups.insert(
            0,
            ProjectGroupState {
                key,
                expanded: true,
            },
        );
    }

    /// Transitions a project group from `old_key` to `new_key`.
    ///
    /// On collision (both keys have groups), the active workspace's
    /// Re-keys a project group from `old_key` to `new_key`, handling
    /// collisions. When two groups collide, the active workspace's
    /// group always wins. Otherwise the old key's state is preserved
    /// — it represents the group the user or system just acted on.
    /// The losing group is removed, and the winner is re-keyed in
    /// place to preserve sidebar order.
    fn rekey_project_group(
        &mut self,
        old_key: &ProjectGroupKey,
        new_key: &ProjectGroupKey,
        cx: &App,
    ) {
        if old_key == new_key {
            return;
        }

        if new_key.path_list().paths().is_empty() {
            return;
        }

        let old_key_exists = self.project_groups.iter().any(|g| g.key == *old_key);
        let new_key_exists = self.project_groups.iter().any(|g| g.key == *new_key);

        if !old_key_exists {
            self.ensure_project_group_state(new_key.clone());
            return;
        }

        if new_key_exists {
            let active_key = self.workspace().read(cx).project_group_key(cx);
            if active_key == *new_key {
                self.project_groups.retain(|g| g.key != *old_key);
            } else {
                self.project_groups.retain(|g| g.key != *new_key);
                if let Some(group) = self.project_groups.iter_mut().find(|g| g.key == *old_key) {
                    group.key = new_key.clone();
                }
            }
        } else {
            if let Some(group) = self.project_groups.iter_mut().find(|g| g.key == *old_key) {
                group.key = new_key.clone();
            }
        }

        // If another retained workspace still has the old key (e.g. a
        // linked worktree workspace), re-create the old group so it
        // remains reachable in the sidebar.
        let other_workspace_needs_old_key = self
            .held
            .iter()
            .any(|held| held.pinned && held.workspace.read(cx).project_group_key(cx) == *old_key);
        if other_workspace_needs_old_key {
            self.ensure_project_group_state(old_key.clone());
        }
    }

    /// Ensures `workspace` has a row in `held`, registering it on first
    /// insert, and returns the row's index.
    fn hold(
        &mut self,
        workspace: Entity<Workspace>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> usize {
        if let Some(index) = self.held_index(&workspace) {
            return index;
        }
        self.register_workspace(&workspace, window, cx);
        self.held.push(HeldWorkspace {
            workspace,
            pinned: false,
            activated_at: None,
            hidden_since: Some(cx.background_executor().now()),
        });
        self.held.len() - 1
    }

    /// Pins the row so the workspace survives navigating away, recording
    /// `group` as the project group it was pinned under. No-op if already
    /// pinned.
    fn pin(&mut self, index: usize, group: ProjectGroupKey, cx: &mut Context<Self>) {
        if self.held[index].pinned {
            return;
        }
        self.held[index].pinned = true;
        self.ensure_project_group_state(group);
        cx.emit(MultiWorkspaceEvent::WorkspaceAdded(
            self.held[index].workspace.clone(),
        ));
    }

    fn register_workspace(
        &mut self,
        workspace: &Entity<Workspace>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        Self::subscribe_to_workspace(workspace, window, cx);
        let weak_self = cx.weak_entity();
        let active_workspace_id = self.active_workspace_id.clone();
        workspace.update(cx, |workspace, _cx| {
            workspace.set_multi_workspace(weak_self, active_workspace_id);
        });

        let entity = cx.entity();
        cx.defer({
            let workspace = workspace.clone();
            move |cx| {
                entity.update(cx, |this, cx| {
                    this.sync_sidebar_to_workspace(&workspace, cx);
                })
            }
        });
    }

    pub fn project_group_key_for_workspace(
        &self,
        workspace: &Entity<Workspace>,
        cx: &App,
    ) -> ProjectGroupKey {
        workspace.read(cx).project_group_key(cx)
    }

    pub fn restore_project_groups(
        &mut self,
        groups: Vec<SerializedProjectGroupState>,
        _cx: &mut Context<Self>,
    ) {
        let mut restored: Vec<ProjectGroupState> = Vec::new();
        for SerializedProjectGroupState { key, expanded } in groups {
            if key.path_list().paths().is_empty() {
                continue;
            }
            if restored.iter().any(|group| group.key == key) {
                continue;
            }
            restored.push(ProjectGroupState { key, expanded });
        }
        for existing in std::mem::take(&mut self.project_groups) {
            if !restored.iter().any(|group| group.key == existing.key) {
                restored.push(existing);
            }
        }
        self.project_groups = restored;
    }

    pub fn project_group_keys(&self) -> Vec<ProjectGroupKey> {
        self.project_groups
            .iter()
            .map(|group| group.key.clone())
            .collect()
    }

    pub fn project_groups(&self, cx: &App) -> Vec<ProjectGroup> {
        self.project_groups
            .iter()
            .map(|group| ProjectGroup {
                key: group.key.clone(),
                workspaces: self.workspaces_for_project_group(&group.key, cx),
                expanded: group.expanded,
            })
            .collect()
    }

    pub fn last_active_workspace_for_group(
        &self,
        key: &ProjectGroupKey,
        cx: &App,
    ) -> Option<Entity<Workspace>> {
        self.held
            .iter()
            .filter(|held| held.workspace.read(cx).project_group_key(cx) == *key)
            .filter_map(|held| Some((held.activated_at?, &held.workspace)))
            .max_by_key(|(activated_at, _)| *activated_at)
            .map(|(_, workspace)| workspace.clone())
    }

    pub fn group_state_by_key(&self, key: &ProjectGroupKey) -> Option<&ProjectGroupState> {
        self.project_groups.iter().find(|group| group.key == *key)
    }

    pub fn group_state_by_key_mut(
        &mut self,
        key: &ProjectGroupKey,
    ) -> Option<&mut ProjectGroupState> {
        self.project_groups
            .iter_mut()
            .find(|group| group.key == *key)
    }

    pub fn set_all_groups_expanded(&mut self, expanded: bool) {
        for group in &mut self.project_groups {
            group.expanded = expanded;
        }
    }

    pub fn move_project_group_up(&mut self, key: &ProjectGroupKey, cx: &mut Context<Self>) -> bool {
        let Some(index) = self
            .project_groups
            .iter()
            .position(|group| group.key == *key)
        else {
            return false;
        };
        if index == 0 {
            return false;
        }
        self.project_groups.swap(index - 1, index);
        cx.emit(MultiWorkspaceEvent::ProjectGroupsChanged);
        self.serialize(cx);
        cx.notify();
        true
    }

    pub fn move_project_group_down(
        &mut self,
        key: &ProjectGroupKey,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(index) = self
            .project_groups
            .iter()
            .position(|group| group.key == *key)
        else {
            return false;
        };
        if index + 1 >= self.project_groups.len() {
            return false;
        }
        self.project_groups.swap(index, index + 1);
        cx.emit(MultiWorkspaceEvent::ProjectGroupsChanged);
        self.serialize(cx);
        cx.notify();
        true
    }

    pub fn workspaces_for_project_group(
        &self,
        key: &ProjectGroupKey,
        cx: &App,
    ) -> Vec<Entity<Workspace>> {
        self.held
            .iter()
            .filter(|held| held.pinned)
            .map(|held| held.workspace.clone())
            .filter(|workspace| workspace.read(cx).project_group_key(cx) == *key)
            .collect()
    }

    pub fn remove_project_group(
        &mut self,
        group_key: &ProjectGroupKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<bool>> {
        // The active workspace can remain unpinned while the sidebar is
        // closed. Pin it first: this puts it in the removal set below, and
        // stops `activate` from pinning it while switching to the
        // replacement, which would recreate the project group row this
        // function just deleted.
        let active_workspace = self.workspace().clone();
        if active_workspace.read(cx).project_group_key(cx) == *group_key
            && !self.is_workspace_retained(&active_workspace)
        {
            let index = self.hold(active_workspace, window, cx);
            self.pin(index, group_key.clone(), cx);
        }

        let workspaces = self.workspaces_for_project_group(group_key, cx);

        let task = self.remove(workspaces, RemovalIntent::CloseProject, window, cx);

        self.project_groups.retain(|group| group.key != *group_key);
        cx.emit(MultiWorkspaceEvent::ProjectGroupsChanged);

        task
    }

    /// Returns the nearest retained workspace outside the project group at
    /// `group_index`.
    ///
    /// Searches project groups by increasing distance, preferring the following
    /// group over the preceding group at equal distances. Within each group,
    /// prefers its last active workspace before falling back to any retained
    /// workspace. Workspaces in `excluded_workspaces` are ignored by both
    /// lookups.
    ///
    /// The `group_index` must identify a project group that is still present in
    /// [`Self::project_groups`].
    /// The keys of the other project groups, nearest first, preferring the
    /// following group over the preceding group at equal distances. Without an
    /// index, every group key in display order.
    fn neighbor_group_keys(&self, group_index: Option<usize>) -> Vec<ProjectGroupKey> {
        let Some(index) = group_index else {
            return self
                .project_groups
                .iter()
                .map(|group| group.key.clone())
                .collect();
        };

        (1..self.project_groups.len())
            .flat_map(|distance| [index.checked_add(distance), index.checked_sub(distance)])
            .flatten()
            .filter_map(|index| self.project_groups.get(index))
            .map(|group| group.key.clone())
            .collect()
    }

    #[cfg(test)]
    pub(super) fn nearest_retained_workspace(
        &self,
        group_index: usize,
        excluded_workspaces: &[Entity<Workspace>],
        cx: &App,
    ) -> Option<Entity<Workspace>> {
        self.neighbor_group_keys(Some(group_index))
            .into_iter()
            .find_map(|key| self.live_member_for_group(&key, excluded_workspaces, cx))
    }

    /// Goes through sqlite: serialize -> close -> open new window
    /// This avoids issues with pending tasks having the wrong window
    pub fn open_project_group_in_new_window(
        &mut self,
        key: &ProjectGroupKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let paths: Vec<PathBuf> = key.path_list().ordered_paths().cloned().collect();
        if paths.is_empty() {
            return Task::ready(Ok(()));
        }

        let app_state = self.workspace().read(cx).app_state().clone();

        let workspaces: Vec<_> = self.workspaces_for_project_group(key, cx);
        let mut serialization_tasks = Vec::new();
        for workspace in &workspaces {
            serialization_tasks.push(workspace.update(cx, |workspace, inner_cx| {
                workspace.flush_serialization(window, inner_cx)
            }));
        }

        let remove_task = self.remove_project_group(key, window, cx);

        cx.spawn(async move |_this, cx| {
            futures::future::join_all(serialization_tasks).await;

            let removed = remove_task.await?;
            if !removed {
                return Ok(());
            }

            cx.update(|cx| {
                Workspace::new_local(paths, app_state, None, None, None, OpenMode::NewWindow, cx)
            })
            .await?;

            Ok(())
        })
    }

    pub fn workspace_for_paths(&self, path_list: &PathList, cx: &App) -> Option<Entity<Workspace>> {
        self.workspaces()
            .find(|workspace| PathList::new(&workspace.read(cx).root_paths(cx)) == *path_list)
            .cloned()
    }

    /// A window other than `excluded_window` that already holds a workspace for exactly
    /// `path_list`, with that workspace, so a project is focused instead of opened twice.
    pub fn workspace_in_other_window(
        path_list: &PathList,
        excluded_window: WindowId,
        cx: &App,
    ) -> Option<(WindowHandle<MultiWorkspace>, Entity<Workspace>)> {
        cx.windows()
            .into_iter()
            .filter_map(|window| window.downcast::<MultiWorkspace>())
            .filter(|window| window.window_id() != excluded_window)
            .find_map(|window| {
                let workspace = window.read(cx).ok()?.workspace_for_paths(path_list, cx)?;
                Some((window, workspace))
            })
    }

    pub fn find_or_create_workspace(
        &mut self,
        paths: PathList,
        provisional_project_group_key: Option<ProjectGroupKey>,
        init: Option<Box<dyn FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + Send>>,
        open_mode: OpenMode,
        source_workspace: Option<WeakEntity<Workspace>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<Entity<Workspace>>> {
        self.find_or_create_local_workspace(
            paths,
            provisional_project_group_key,
            init,
            open_mode,
            source_workspace,
            window,
            cx,
        )
    }

    /// Finds an existing workspace in this multi-workspace whose paths match,
    /// or creates a new one (deserializing its saved state from the database).
    /// Never searches other windows or matches workspaces with a superset of
    /// the requested paths.
    pub fn find_or_create_local_workspace(
        &mut self,
        path_list: PathList,
        project_group: Option<ProjectGroupKey>,
        init: Option<Box<dyn FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + Send>>,
        open_mode: OpenMode,
        source_workspace: Option<WeakEntity<Workspace>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<Entity<Workspace>>> {
        if let Some(workspace) = self.workspace_for_paths(&path_list, cx) {
            self.activate(workspace.clone(), source_workspace, window, cx);
            return Task::ready(Ok(workspace));
        }

        let paths = path_list.paths().to_vec();
        let app_state = self.workspace().read(cx).app_state().clone();
        let requesting_window = window.window_handle().downcast::<MultiWorkspace>();
        let fs = <dyn Fs>::global(cx);

        cx.spawn(async move |_this, cx| {
            let effective_path_list = if let Some(project_group) = project_group {
                let metadata_tasks: Vec<_> = paths
                    .iter()
                    .map(|path| fs.metadata(path.as_path()))
                    .collect();
                let metadata_results = futures::future::join_all(metadata_tasks).await;
                // Only fall back when every path is definitely absent; real
                // filesystem errors should not be treated as "missing".
                let all_paths_missing = !paths.is_empty()
                    && metadata_results
                        .into_iter()
                        // Ok(None) means the path is definitely absent
                        .all(|result| matches!(result, Ok(None)));

                if all_paths_missing {
                    project_group.path_list().clone()
                } else {
                    PathList::new(&paths)
                }
            } else {
                PathList::new(&paths)
            };

            if let Some(requesting_window) = requesting_window
                && let Some(workspace) = requesting_window
                    .update(cx, |multi_workspace, window, cx| {
                        multi_workspace
                            .workspace_for_paths(&effective_path_list, cx)
                            .inspect(|workspace| {
                                multi_workspace.activate(
                                    workspace.clone(),
                                    source_workspace.clone(),
                                    window,
                                    cx,
                                );
                            })
                    })
                    .ok()
                    .flatten()
            {
                return Ok(workspace);
            }

            let result = cx
                .update(|cx| {
                    Workspace::new_local(
                        effective_path_list.paths().to_vec(),
                        app_state,
                        requesting_window,
                        None,
                        init,
                        open_mode,
                        cx,
                    )
                })
                .await?;
            Ok(result.workspace)
        })
    }

    pub fn workspace(&self) -> &Entity<Workspace> {
        &self.held[self.displayed_index()].workspace
    }

    pub fn workspaces(&self) -> impl Iterator<Item = &Entity<Workspace>> {
        self.held.iter().map(|held| &held.workspace)
    }

    /// Adds a workspace to this window as persistent without changing which
    /// workspace is active. Unlike `activate()`, this always inserts into the
    /// persistent list regardless of sidebar state — it's used for system-
    /// initiated additions like deserialization and worktree discovery.
    pub fn add(&mut self, workspace: Entity<Workspace>, window: &Window, cx: &mut Context<Self>) {
        if self.is_workspace_retained(&workspace) {
            return;
        }
        let key = workspace.read(cx).project_group_key(cx);
        let index = self.hold(workspace.clone(), window, cx);
        self.pin(index, key, cx);
        // A project that was never shown, such as one of several restored tabs, starts its
        // servers when the user opens it.
        if index != self.displayed_index() && background_language_server_timeout(cx).is_some() {
            pause_language_servers(&workspace, PauseScope::AllServers, cx);
        }
        cx.notify();
    }

    fn pause_language_servers_periodically(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(BACKGROUND_LANGUAGE_SERVERS_CHECK_INTERVAL)
                    .await;
                let checked = this.update(cx, |this, cx| {
                    this.pause_language_servers_in_background(cx);
                });
                if checked.is_err() {
                    return;
                }
                cx.update(limit_slow_language_servers_in_background);
            }
        })
    }

    fn pause_language_servers_in_background(&self, cx: &mut Context<Self>) {
        let Some(timeout) = background_language_server_timeout(cx) else {
            return;
        };
        let now = cx.background_executor().now();
        for held in &self.held {
            let Some(hidden_since) = held.hidden_since else {
                continue;
            };
            let hidden_for = now.saturating_duration_since(hidden_since);
            if hidden_for >= timeout * SLOW_LANGUAGE_SERVER_TIMEOUT_FACTOR {
                pause_language_servers(&held.workspace, PauseScope::AllServers, cx);
            } else if hidden_for >= timeout {
                pause_language_servers(&held.workspace, PauseScope::FastServers, cx);
            }
        }
    }

    /// Ensures the workspace is in the multiworkspace and makes it the active one.
    pub fn activate(
        &mut self,
        workspace: Entity<Workspace>,
        source_workspace: Option<WeakEntity<Workspace>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let visible_worktree_paths = workspace
            .read(cx)
            .visible_worktrees(cx)
            .map(|worktree| worktree.read(cx).abs_path().as_ref().to_path_buf())
            .collect::<Vec<PathBuf>>();
        if cx.has_global::<crate::AgentActivity>() {
            cx.update_global::<crate::AgentActivity, _>(|activity, _| {
                for path in &visible_worktree_paths {
                    activity.visit_project(path);
                }
                activity.visit_workspace_sessions(workspace.entity_id());
            });
        }
        if self.workspace() == &workspace {
            self.focus_active_workspace(window, cx);
            return;
        }

        let old_active_workspace = self.workspace().clone();
        let old_active_was_retained = self.active_workspace_is_retained();
        let should_retain_workspaces = self.retains_workspaces(cx);
        // Dropping unsaved edits needs a save prompt, which only the callers that replace a
        // project can show, so a workspace with unsaved edits is kept in the window instead.
        let retain_old_active = !old_active_was_retained
            && (should_retain_workspaces
                || old_active_workspace
                    .read(cx)
                    .items(cx)
                    .any(|item| item.is_dirty(cx)));

        if retain_old_active {
            let key = old_active_workspace.read(cx).project_group_key(cx);
            let index = self.hold(old_active_workspace.clone(), window, cx);
            self.pin(index, key, cx);
        }

        let displayed = self.hold(workspace.clone(), window, cx);
        if should_retain_workspaces {
            let key = workspace.read(cx).project_group_key(cx);
            self.pin(displayed, key, cx);
        }

        // Publish the new active workspace before anyone reads the shared cell
        // to decide who owns the window chrome.
        self.active_workspace_id.set(workspace.entity_id());

        let stamp = self
            .held
            .iter()
            .filter_map(|held| held.activated_at)
            .max()
            .map_or(0, |max| max + 1);
        self.held[displayed].activated_at = Some(stamp);
        self.held[displayed].hidden_since = None;
        if let Some(index) = self.held_index(&old_active_workspace) {
            self.held[index].hidden_since = Some(cx.background_executor().now());
        }
        resume_language_servers(&workspace, cx);

        if !old_active_was_retained && !retain_old_active {
            self.detach_workspace(&old_active_workspace, cx);
        }

        // The platform window is shared across all workspaces in this window.
        // The previously-active workspace left the title and edited indicator
        // reflecting its own state, so re-apply them from the newly-active
        // workspace (which is now the chrome owner per `owns_window_chrome`).
        workspace.update(cx, |workspace, cx| {
            workspace.refresh_window_state(window, cx);
            workspace.publish_background_images(window, cx);
        });

        cx.emit(MultiWorkspaceEvent::ActiveWorkspaceChanged { source_workspace });
        self.serialize(cx);
        self.focus_active_workspace(window, cx);
        cx.notify();
    }

    /// Promotes the currently active workspace to persistent if it is
    /// transient, so it is retained across workspace switches even when
    /// the sidebar is closed. No-op if the workspace is already persistent.
    pub fn retain_active_workspace(&mut self, cx: &mut Context<Self>) {
        let index = self.displayed_index();
        if self.held[index].pinned {
            return;
        }
        let key = self.held[index].workspace.read(cx).project_group_key(cx);
        self.pin(index, key, cx);
        self.serialize(cx);
        cx.notify();
    }

    /// Drops the empty workspace a project was opened over once that project is shown, since
    /// an empty workspace has no project tab to reach it by.
    pub(crate) fn detach_replaced_empty_workspace(
        &mut self,
        empty_workspace: &Entity<Workspace>,
        cx: &mut Context<Self>,
    ) {
        if self.held_index(empty_workspace).is_some() && self.workspace() != empty_workspace {
            self.detach_workspace(empty_workspace, cx);
        }
    }

    /// Detaches a workspace: clears session state, DB binding, cached
    /// group key, and emits `WorkspaceRemoved`. The DB row is preserved
    /// so the workspace still appears in the recent-projects list.
    fn detach_workspace(&mut self, workspace: &Entity<Workspace>, cx: &mut Context<Self>) {
        if let Some(index) = self.held_index(workspace) {
            assert_ne!(
                index,
                self.displayed_index(),
                "the displayed workspace must be re-pointed before it is detached"
            );
            self.held.remove(index);
        }
        cx.emit(MultiWorkspaceEvent::WorkspaceRemoved(workspace.entity_id()));
        workspace.update(cx, |workspace, _cx| {
            workspace.session_id.take();
            workspace._schedule_serialize_workspace.take();
            workspace._serialize_workspace_task.take();
        });

        if let Some(workspace_id) = workspace.read(cx).database_id() {
            let db = crate::persistence::WorkspaceDb::global(cx);
            self.pending_removal_tasks.retain(|task| !task.is_ready());
            self.pending_removal_tasks
                .push(cx.background_spawn(async move {
                    db.set_session_binding(workspace_id, None, None)
                        .await
                        .log_err();
                }));
        }
    }

    fn sync_sidebar_to_workspace(&self, workspace: &Entity<Workspace>, cx: &mut Context<Self>) {
        if self.sidebar_open() {
            let sidebar_focus_handle = self.sidebar.as_ref().map(|s| s.focus_handle(cx));
            workspace.update(cx, |workspace, _| {
                workspace.set_sidebar_focus_handle(sidebar_focus_handle);
            });
        }
    }

    pub fn serialize(&mut self, cx: &mut Context<Self>) {
        self._serialize_task = Some(cx.spawn(async move |this, cx| {
            let Ok(task) = this.update(cx, |this, cx| this.serialize_now(cx)) else {
                return;
            };
            task.await;
        }));
    }

    fn serialize_now(&mut self, cx: &mut Context<Self>) -> impl Future<Output = ()> + use<> {
        let state = MultiWorkspaceState {
            active_workspace_id: self.workspace().read(cx).database_id(),
            project_groups: self
                .project_groups
                .iter()
                .map(|group| {
                    crate::persistence::model::SerializedProjectGroup::from_group(
                        &group.key,
                        group.expanded,
                    )
                })
                .collect::<Vec<_>>(),
            sidebar_open: self.sidebar_open(),
            sidebar_state: self.sidebar.as_ref().and_then(|s| s.serialized_state(cx)),
            workspace_order: self
                .held
                .iter()
                .filter_map(|held| held.workspace.read(cx).database_id())
                .collect(),
        };
        let window_id = self.window_id;
        let kvp = db::kvp::KeyValueStore::global(cx);
        async move {
            crate::persistence::write_multi_workspace_state(&kvp, window_id, state).await;
        }
    }

    /// Used by the quit handler to ensure pending DB writes
    /// complete before the process exits.
    pub fn flush_serialization(&mut self, cx: &mut Context<Self>) -> Task<()> {
        self._serialize_task.take();
        let serialization = self.serialize_now(cx);
        cx.background_spawn(serialization)
    }

    pub fn flush_pending_serialization(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Task<()>> {
        let mut tasks = Vec::new();
        for workspace in self.workspaces() {
            tasks.push(workspace.update(cx, |workspace, cx| {
                workspace.flush_serialization(window, cx)
            }));
        }
        tasks.append(&mut self.take_pending_removal_tasks());
        tasks.push(self.flush_serialization(cx));
        tasks
    }

    pub fn focus_active_workspace(&self, window: &mut Window, cx: &mut App) {
        let focus_handle = self.workspace().read(cx).fallback_focus_handle(window, cx);
        window.focus(&focus_handle, cx);
    }

    pub fn panel<T: Panel>(&self, cx: &App) -> Option<Entity<T>> {
        self.workspace().read(cx).panel::<T>(cx)
    }

    pub fn active_modal<V: ManagedView + 'static>(&self, cx: &App) -> Option<Entity<V>> {
        self.workspace().read(cx).active_modal::<V>(cx)
    }

    pub fn add_panel<T: Panel>(
        &mut self,
        panel: Entity<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.workspace().update(cx, |workspace, cx| {
            workspace.add_panel(panel, window, cx);
        });
    }

    pub fn focus_panel<T: Panel>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<T>> {
        self.workspace()
            .update(cx, |workspace, cx| workspace.focus_panel::<T>(window, cx))
    }

    // used in a test
    pub fn toggle_modal<V: ModalView, B>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        build: B,
    ) where
        B: FnOnce(&mut Window, &mut gpui::Context<V>) -> V,
    {
        self.workspace().update(cx, |workspace, cx| {
            workspace.toggle_modal(window, cx, build);
        });
    }

    pub fn toggle_dock(
        &mut self,
        dock_side: DockPosition,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.workspace().update(cx, |workspace, cx| {
            workspace.toggle_dock(dock_side, window, cx);
        });
    }

    pub fn active_item_as<I: 'static>(&self, cx: &App) -> Option<Entity<I>> {
        self.workspace().read(cx).active_item_as::<I>(cx)
    }

    pub fn items_of_type<'a, T: Item>(
        &'a self,
        cx: &'a App,
    ) -> impl 'a + Iterator<Item = Entity<T>> {
        self.workspace().read(cx).items_of_type::<T>(cx)
    }

    pub fn database_id(&self, cx: &App) -> Option<WorkspaceId> {
        self.workspace().read(cx).database_id()
    }

    pub fn take_pending_removal_tasks(&mut self) -> Vec<Task<()>> {
        let tasks: Vec<Task<()>> = std::mem::take(&mut self.pending_removal_tasks)
            .into_iter()
            .filter(|task| !task.is_ready())
            .collect();
        tasks
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn test_expand_all_groups(&mut self) {
        self.set_all_groups_expanded(true);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn assert_project_group_key_integrity(&self, cx: &App) -> anyhow::Result<()> {
        let mut retained_ids: collections::HashSet<EntityId> = Default::default();
        for workspace in self
            .held
            .iter()
            .filter(|held| held.pinned)
            .map(|held| &held.workspace)
        {
            anyhow::ensure!(
                retained_ids.insert(workspace.entity_id()),
                "workspace {:?} is retained more than once",
                workspace.entity_id(),
            );

            let live_key = workspace.read(cx).project_group_key(cx);
            anyhow::ensure!(
                self.project_groups
                    .iter()
                    .any(|group| group.key == live_key),
                "workspace {:?} has live key {:?} but no project-group metadata",
                workspace.entity_id(),
                live_key,
            );
        }
        Ok(())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_random_database_id(&mut self, cx: &mut Context<Self>) {
        self.workspace().update(cx, |workspace, _cx| {
            workspace.set_random_database_id();
        });
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn test_new(project: Entity<Project>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let workspace = cx.new(|cx| Workspace::test_new(project, window, cx));
        Self::new(workspace, window, cx)
    }

    /// Registers a placeholder sidebar, for tests of the sidebar actions. Flint ships no
    /// sidebar, so every other test runs without one, like the app.
    #[cfg(any(test, feature = "test-support"))]
    pub fn test_register_sidebar(&mut self, cx: &mut Context<Self>) {
        let sidebar = cx.new(TestSidebar::new);
        self.register_sidebar(sidebar, cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn test_add_workspace(
        &mut self,
        project: Entity<Project>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Workspace> {
        let workspace = cx.new(|cx| Workspace::test_new(project, window, cx));
        self.activate(workspace.clone(), None, window, cx);
        workspace
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn test_add_project_group(&mut self, group: ProjectGroup) {
        self.project_groups.push(ProjectGroupState {
            key: group.key,
            expanded: group.expanded,
        });
    }

    #[cfg(any(test, feature = "test-support"))]
    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    pub fn create_test_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let app_state = self.workspace().read(cx).app_state().clone();
        let project = Project::local(
            app_state.client.clone(),
            app_state.node_runtime.clone(),
            app_state.user_store.clone(),
            app_state.languages.clone(),
            app_state.fs.clone(),
            None,
            project::LocalProjectFlags::default(),
            cx,
        );
        let new_workspace = cx.new(|cx| Workspace::new(None, project, app_state, window, cx));
        self.activate(new_workspace.clone(), None, window, cx);

        let weak_workspace = new_workspace.downgrade();
        let db = crate::persistence::WorkspaceDb::global(cx);
        cx.spawn_in(window, async move |this, cx| {
            let workspace_id = db.next_id().await.unwrap();
            let workspace = weak_workspace.upgrade().unwrap();
            let task: Task<()> = this
                .update_in(cx, |this, window, cx| {
                    let session_id = workspace.read(cx).session_id();
                    let window_id = window.window_handle().window_id().as_u64();
                    workspace.update(cx, |workspace, _cx| {
                        workspace.set_database_id(workspace_id);
                    });
                    this.serialize(cx);
                    let db = db.clone();
                    cx.background_spawn(async move {
                        db.set_session_binding(workspace_id, session_id, Some(window_id))
                            .await
                            .log_err();
                    })
                })
                .unwrap();
            task.await
        })
    }

    /// Assigns random database IDs to all retained workspaces, flushes
    /// workspace serialization (SQLite) and multi-workspace state (KVP),
    /// and writes session bindings so the serialized data can be read
    /// back by `last_session_workspace_locations` +
    /// `read_serialized_multi_workspaces`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn flush_all_serialization(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Task<()>> {
        for workspace in self.workspaces() {
            workspace.update(cx, |ws, _cx| {
                if ws.database_id().is_none() {
                    ws.set_random_database_id();
                }
            });
        }

        let session_id = self.workspace().read(cx).session_id();
        let window_id_u64 = window.window_handle().window_id().as_u64();

        let mut tasks: Vec<Task<()>> = Vec::new();
        for workspace in self.workspaces() {
            let flush = workspace.update(cx, |ws, cx| ws.flush_serialization(window, cx));
            if let Some(db_id) = workspace.read(cx).database_id() {
                let db = crate::persistence::WorkspaceDb::global(cx);
                let session_id = session_id.clone();
                // Every test workspace has a session of its own, so the binding to the
                // window's session is written after the workspace saved its own one.
                tasks.push(cx.background_spawn(async move {
                    flush.await;
                    db.set_session_binding(db_id, session_id, Some(window_id_u64))
                        .await
                        .log_err();
                }));
            } else {
                tasks.push(flush);
            }
        }
        tasks.push(self.flush_serialization(cx));
        tasks
    }

    /// The best replacement candidate within one project group: its most
    /// recently displayed member, else its first pinned member, skipping
    /// `excluding`.
    fn live_member_for_group(
        &self,
        key: &ProjectGroupKey,
        excluding: &[Entity<Workspace>],
        cx: &App,
    ) -> Option<Entity<Workspace>> {
        let available = |workspace: &Entity<Workspace>| !excluding.contains(workspace);
        self.last_active_workspace_for_group(key, cx)
            .filter(&available)
            .or_else(|| {
                self.held
                    .iter()
                    .filter(|held| held.pinned)
                    .map(|held| held.workspace.clone())
                    .filter(|workspace| workspace.read(cx).project_group_key(cx) == *key)
                    .find(available)
            })
    }

    /// Removes one or more workspaces from this multi-workspace.
    ///
    /// Every workspace is first asked for consent (save prompts); no state
    /// changes until all consent. The rows are then deleted and, when the
    /// displayed workspace was among them, a replacement is chosen from what
    /// remains: another workspace in the same project, then a workspace in the
    /// nearest neighboring project, then an empty workspace. When the intent is
    /// `KeepProject` and the project has no other workspace, its root worktrees
    /// are reopened afterwards; the same applies to the adjacent local project
    /// when nothing at all remains.
    ///
    /// Returns `true` if any workspaces were actually removed.
    pub fn remove(
        &mut self,
        workspaces: impl IntoIterator<Item = Entity<Workspace>>,
        intent: RemovalIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<bool>> {
        self.remove_workspaces(
            workspaces.into_iter().collect(),
            intent,
            ReplacementPolicy::ProjectGroups,
            window,
            cx,
        )
    }

    fn remove_workspaces(
        &mut self,
        workspaces: Vec<Entity<Workspace>>,
        intent: RemovalIntent,
        policy: ReplacementPolicy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<bool>> {
        if workspaces.is_empty() {
            return Task::ready(Ok(false));
        }

        let original_active = self.workspace().clone();
        let group_key = original_active.read(cx).project_group_key(cx);

        // Record the neighborhood of the project as the user sees it now:
        // callers like `remove_project_group` delete the project row itself
        // before the removal task runs.
        let group_index = self
            .project_groups
            .iter()
            .position(|group| group.key == group_key);
        let neighbor_keys = self.neighbor_group_keys(group_index);
        let adjacent_key = group_index.and_then(|index| {
            self.project_groups
                .get(index + 1)
                .or_else(|| {
                    index
                        .checked_sub(1)
                        .and_then(|previous| self.project_groups.get(previous))
                })
                .map(|group| group.key.clone())
        });

        cx.spawn_in(window, async move |this, cx| {
            // Consent phase: run the standard close lifecycle for every
            // workspace being removed. Prompts only; no state changes.
            for workspace in &workspaces {
                let should_continue = workspace
                    .update_in(cx, |workspace, window, cx| {
                        workspace.prepare_to_close(CloseIntent::ReplaceWindow, window, cx)
                    })?
                    .await?;

                if !should_continue {
                    return Ok(false);
                }
            }

            // Edit phase: one synchronous update. Delete the rows, then pick
            // the replacement from the rows that actually remain.
            let (removed_any, reopen_key) = this.update_in(cx, |this, window, cx| {
                let mut removed_any = false;
                let displayed_workspace = this.workspace().clone();
                let removed_keys: Vec<ProjectGroupKey> = workspaces
                    .iter()
                    .map(|workspace| workspace.read(cx).project_group_key(cx))
                    .collect();
                // The neighbouring tab is looked up before any row is deleted, so it is the
                // tab that sat next to the closed one.
                let tab_neighbor = (policy == ReplacementPolicy::ProjectTabs)
                    .then(|| this.project_tab_neighbor(&displayed_workspace, &workspaces, cx))
                    .flatten();

                for workspace in &workspaces {
                    if *workspace == displayed_workspace {
                        continue;
                    }
                    if this.held_index(workspace).is_some() {
                        this.detach_workspace(workspace, cx);
                        removed_any = true;
                    }
                }

                let mut reopen_key = None;
                if workspaces.contains(&displayed_workspace) {
                    let doomed = std::slice::from_ref(&displayed_workspace);

                    let replacement = match policy {
                        ReplacementPolicy::ProjectTabs => tab_neighbor,
                        ReplacementPolicy::ProjectGroups => {
                            let same_group = this
                                .held
                                .iter()
                                .filter(|held| held.pinned && held.workspace != displayed_workspace)
                                .map(|held| held.workspace.clone())
                                .find(|workspace| {
                                    workspace.read(cx).project_group_key(cx) == group_key
                                });
                            if intent == RemovalIntent::KeepProject
                                && same_group.is_none()
                                && !group_key.path_list().is_empty()
                            {
                                reopen_key = Some(group_key.clone());
                            }
                            let replacement = same_group.or_else(|| {
                                neighbor_keys
                                    .iter()
                                    .find_map(|key| this.live_member_for_group(key, doomed, cx))
                            });
                            if replacement.is_none() && reopen_key.is_none() {
                                reopen_key = adjacent_key
                                    .clone()
                                    .filter(|key| !key.path_list().is_empty());
                            }
                            replacement
                        }
                    };
                    let replacement = replacement.unwrap_or_else(|| {
                        let app_state = displayed_workspace.read(cx).app_state().clone();
                        let project = Project::local(
                            app_state.client.clone(),
                            app_state.node_runtime.clone(),
                            app_state.user_store.clone(),
                            app_state.languages.clone(),
                            app_state.fs.clone(),
                            None,
                            project::LocalProjectFlags::default(),
                            cx,
                        );
                        cx.new(|cx| Workspace::new(None, project, app_state, window, cx))
                    });

                    this.activate(replacement, None, window, cx);
                    this.detach_workspace(&displayed_workspace, cx);
                    removed_any = true;
                } else if *this.workspace() != original_active
                    && !workspaces.contains(&original_active)
                {
                    // Prompting switched the display away from where the user
                    // was; go back.
                    this.activate(original_active.clone(), None, window, cx);
                }

                if policy == ReplacementPolicy::ProjectTabs {
                    // A closed tab takes its project group along unless another tab still
                    // belongs to it, so a later close never reopens a project the user closed.
                    let held_keys: Vec<ProjectGroupKey> = this
                        .held
                        .iter()
                        .map(|held| held.workspace.read(cx).project_group_key(cx))
                        .collect();
                    let groups_before = this.project_groups.len();
                    this.project_groups.retain(|group| {
                        !removed_keys.contains(&group.key) || held_keys.contains(&group.key)
                    });
                    if this.project_groups.len() != groups_before {
                        cx.emit(MultiWorkspaceEvent::ProjectGroupsChanged);
                    }
                }

                if removed_any {
                    this.serialize(cx);
                    cx.notify();
                }

                (removed_any, reopen_key)
            })?;

            if let Some(key) = reopen_key {
                this.update_in(cx, |this, window, cx| {
                    this.find_or_create_local_workspace(
                        key.path_list().clone(),
                        Some(key),
                        None,
                        OpenMode::Activate,
                        None,
                        window,
                        cx,
                    )
                })?
                .await?;
            }

            Ok(removed_any)
        })
    }

    /// The workspaces shown as project tabs, in strip order: every held workspace whose
    /// project has a visible worktree.
    fn project_tab_workspaces<'a>(
        &'a self,
        cx: &'a App,
    ) -> impl Iterator<Item = &'a Entity<Workspace>> + 'a {
        self.held
            .iter()
            .map(|held| &held.workspace)
            .filter(|workspace| {
                workspace
                    .read(cx)
                    .project()
                    .read(cx)
                    .visible_worktrees(cx)
                    .next()
                    .is_some()
            })
    }

    /// The project tabs of this window in strip order.
    ///
    /// Like IntelliJ's `PlatformFrameTitleBuilder.getProjectTitle`, a tab is titled with the
    /// project name, and with `name [~/path]` when another project has the same name.
    pub fn project_tabs(&self, cx: &App) -> Vec<ProjectTab> {
        let tabs: Vec<(Entity<Workspace>, SharedString, Arc<Path>)> = self
            .project_tab_workspaces(cx)
            .filter_map(|workspace| {
                let worktree = project_title_worktree(workspace.read(cx).project().read(cx), cx)?;
                let worktree = worktree.read(cx);
                let path = worktree.abs_path();
                let name = worktree
                    .root_name()
                    .file_name()
                    .map(|name| SharedString::from(name.to_string()))
                    .unwrap_or_else(|| {
                        SharedString::from(path.compact().to_string_lossy().into_owned())
                    });
                Some((workspace.clone(), name, path))
            })
            .collect();

        let full_path = |path: &Path| path.compact().to_string_lossy().into_owned();
        let parent_folder = |path: &Path, name: &str| {
            path.parent()
                .and_then(|parent| parent.file_name())
                .filter(|parent| *parent != name)
                .map(|parent| parent.to_string_lossy().into_owned())
                .unwrap_or_else(|| full_path(path))
        };

        tabs.iter()
            .map(|(workspace, name, path)| {
                let same_named = || tabs.iter().filter(|(_, other_name, _)| other_name == name);
                let title = if same_named().count() > 1 {
                    let mut suffix = parent_folder(path, name);
                    let is_ambiguous = same_named()
                        .filter(|(_, _, other_path)| parent_folder(other_path, name) == suffix)
                        .count()
                        > 1;
                    if is_ambiguous {
                        suffix = full_path(path);
                    }
                    SharedString::from(format!("{name} [{suffix}]"))
                } else {
                    name.clone()
                };
                ProjectTab {
                    workspace: workspace.clone(),
                    title,
                    path: path.clone(),
                }
            })
            .collect()
    }

    /// The tab that takes over when `workspace` closes: the next project tab, else the
    /// previous one, else any other workspace this window holds.
    fn project_tab_neighbor(
        &self,
        workspace: &Entity<Workspace>,
        excluding: &[Entity<Workspace>],
        cx: &App,
    ) -> Option<Entity<Workspace>> {
        let tabs: Vec<&Entity<Workspace>> = self.project_tab_workspaces(cx).collect();
        let is_candidate = |candidate: &&&Entity<Workspace>| {
            **candidate != workspace && !excluding.contains(**candidate)
        };
        let tab_neighbor = match tabs.iter().position(|tab| *tab == workspace) {
            Some(index) => tabs
                .iter()
                .skip(index + 1)
                .find(is_candidate)
                .or_else(|| tabs.iter().take(index).rev().find(is_candidate)),
            None => tabs.iter().find(is_candidate),
        };
        tab_neighbor.map(|tab| (*tab).clone()).or_else(|| {
            self.held
                .iter()
                .map(|held| &held.workspace)
                .find(|candidate| *candidate != workspace && !excluding.contains(candidate))
                .cloned()
        })
    }

    /// Closes one project tab, asking to save its changes first, and switches to the
    /// neighbouring tab. Closing the last project leaves an empty workspace in the window.
    pub fn close_workspace(
        &mut self,
        workspace: &Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<bool>> {
        if self.held_index(workspace).is_none() {
            return Task::ready(Ok(false));
        }
        self.remove_workspaces(
            vec![workspace.clone()],
            RemovalIntent::CloseProject,
            ReplacementPolicy::ProjectTabs,
            window,
            cx,
        )
    }

    /// Closes every project of this window except `workspace`, which becomes the active one.
    pub fn close_other_workspaces(
        &mut self,
        workspace: &Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<bool>> {
        if self.held_index(workspace).is_none() {
            return Task::ready(Ok(false));
        }
        let others: Vec<Entity<Workspace>> = self
            .held
            .iter()
            .map(|held| held.workspace.clone())
            .filter(|other| other != workspace)
            .collect();
        self.activate(workspace.clone(), None, window, cx);
        self.remove_workspaces(
            others,
            RemovalIntent::CloseProject,
            ReplacementPolicy::ProjectTabs,
            window,
            cx,
        )
    }

    /// Moves one project of this window to a new window, like IntelliJ's
    /// "Move Tab to New Window". The project is saved, removed from this window and reopened
    /// from the database, so pending tasks never end up in the wrong window.
    pub fn move_workspace_to_new_window(
        &mut self,
        workspace: &Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let paths: Vec<PathBuf> = workspace
            .read(cx)
            .root_paths(cx)
            .iter()
            .map(|path| path.to_path_buf())
            .collect();
        let has_other_project_tabs = self
            .project_tab_workspaces(cx)
            .any(|project_tab| project_tab != workspace);
        if paths.is_empty() || self.held_index(workspace).is_none() || !has_other_project_tabs {
            return Task::ready(Ok(()));
        }
        let app_state = workspace.read(cx).app_state().clone();
        let serialization = workspace.update(cx, |workspace, cx| {
            workspace.flush_serialization(window, cx)
        });
        let remove_task = self.remove_workspaces(
            vec![workspace.clone()],
            RemovalIntent::KeepProject,
            ReplacementPolicy::ProjectTabs,
            window,
            cx,
        );

        cx.spawn(async move |_this, cx| {
            serialization.await;
            if !remove_task.await? {
                return Ok(());
            }
            cx.update(|cx| {
                Workspace::new_local(paths, app_state, None, None, None, OpenMode::NewWindow, cx)
            })
            .await?;
            Ok(())
        })
    }

    /// Moves the `dragged` project tab to the place of the `target` tab.
    pub fn move_workspace_to_tab_of(
        &mut self,
        dragged: &Entity<Workspace>,
        target: &Entity<Workspace>,
        cx: &mut Context<Self>,
    ) {
        let (Some(from), Some(to)) = (self.held_index(dragged), self.held_index(target)) else {
            return;
        };
        if from == to {
            return;
        }
        let row = self.held.remove(from);
        self.held.insert(to, row);
        self.serialize(cx);
        cx.notify();
    }

    /// Activates the next or previous project tab, wrapping around, like IntelliJ's
    /// Next and Previous Project Window.
    pub fn cycle_workspace(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let tabs: Vec<Entity<Workspace>> = self.project_tab_workspaces(cx).cloned().collect();
        let active = self.workspace().clone();
        let next = match tabs.iter().position(|tab| *tab == active) {
            Some(index) => {
                let count = tabs.len();
                let next_index = if forward {
                    (index + 1) % count
                } else {
                    (index + count - 1) % count
                };
                tabs.get(next_index).filter(|tab| **tab != active).cloned()
            }
            None if forward => tabs.first().cloned(),
            None => tabs.last().cloned(),
        };
        if let Some(next) = next {
            self.activate(next, None, window, cx);
        }
    }

    /// Puts the restored workspaces back in the order of their project tabs.
    pub fn restore_workspace_order(&mut self, order: &[WorkspaceId], cx: &mut Context<Self>) {
        if order.is_empty() {
            return;
        }
        let position = |held: &HeldWorkspace| {
            held.workspace
                .read(cx)
                .database_id()
                .and_then(|id| order.iter().position(|ordered| *ordered == id))
                .unwrap_or(usize::MAX)
        };
        let mut rows: Vec<(usize, HeldWorkspace)> = std::mem::take(&mut self.held)
            .into_iter()
            .map(|held| (position(&held), held))
            .collect();
        rows.sort_by_key(|(position, _)| *position);
        self.held = rows.into_iter().map(|(_, held)| held).collect();
        cx.notify();
    }

    pub fn open_project(
        &mut self,
        paths: Vec<PathBuf>,
        open_mode: OpenMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<Entity<Workspace>>> {
        if self.retains_workspaces(cx) {
            let empty_workspace = if self
                .workspace()
                .read(cx)
                .project()
                .read(cx)
                .visible_worktrees(cx)
                .next()
                .is_none()
            {
                Some(self.workspace().clone())
            } else {
                None
            };
            let app_state = self.workspace().read(cx).app_state().clone();
            let this_window = window.window_handle().downcast::<MultiWorkspace>();

            cx.spawn_in(window, async move |this, cx| {
                if let Some(empty_workspace) = empty_workspace.as_ref() {
                    let should_continue = empty_workspace
                        .update_in(cx, |workspace, window, cx| {
                            workspace.prepare_to_close(CloseIntent::ReplaceWindow, window, cx)
                        })?
                        .await?;
                    if !should_continue {
                        return Ok(empty_workspace.clone());
                    }
                }

                // `open_paths` focuses a project that is already open in any window, opens
                // files in the active project, and adds a new project to this window.
                let OpenResult {
                    workspace: new_workspace,
                    ..
                } = cx
                    .update(|_, cx| {
                        crate::open_paths(
                            &paths,
                            app_state,
                            OpenOptions {
                                requesting_window: this_window,
                                open_mode: OpenMode::Activate,
                                ..OpenOptions::default()
                            },
                            cx,
                        )
                    })?
                    .await?;

                if let Some(empty_workspace) = empty_workspace {
                    this.update(cx, |this, cx| {
                        this.detach_replaced_empty_workspace(&empty_workspace, cx);
                    })?;
                }

                Ok(new_workspace)
            })
        } else {
            let workspace = self.workspace().clone();
            cx.spawn_in(window, async move |this, cx| {
                let should_continue = workspace
                    .update_in(cx, |workspace, window, cx| {
                        workspace.prepare_to_close(crate::CloseIntent::ReplaceWindow, window, cx)
                    })?
                    .await?;
                if !should_continue {
                    return Ok(workspace);
                }
                let new_workspace = workspace
                    .update_in(cx, |workspace, window, cx| {
                        workspace.open_workspace_for_paths(open_mode, paths, window, cx)
                    })?
                    .await?;
                // The user already answered the save prompt, so the replaced project leaves
                // the window even when it still has unsaved edits.
                this.update(cx, |this, cx| {
                    if new_workspace != workspace
                        && *this.workspace() != workspace
                        && this.held_index(&workspace).is_some()
                    {
                        this.detach_workspace(&workspace, cx);
                    }
                })?;
                Ok(new_workspace)
            })
        }
    }
}

/// The worktree that names a project: the one holding its active repository, else its first
/// visible worktree, the same choice the title bar makes.
fn project_title_worktree(project: &Project, cx: &App) -> Option<Entity<Worktree>> {
    if let Some(repository) = project.active_repository(cx) {
        let repository_path = repository.read(cx).work_directory_abs_path.clone();
        let repository_worktree = project.visible_worktrees(cx).find(|worktree| {
            let worktree_path = worktree.read(cx).abs_path();
            worktree_path == repository_path || worktree_path.starts_with(repository_path.as_ref())
        });
        if repository_worktree.is_some() {
            return repository_worktree;
        }
    }
    project.visible_worktrees(cx).next()
}

#[cfg(any(test, feature = "test-support"))]
struct TestSidebar {
    focus_handle: FocusHandle,
}

#[cfg(any(test, feature = "test-support"))]
impl TestSidebar {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Focusable for TestSidebar {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(any(test, feature = "test-support"))]
impl EventEmitter<SidebarEvent> for TestSidebar {}

#[cfg(any(test, feature = "test-support"))]
impl Render for TestSidebar {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().debug_selector(|| "test_sidebar".into())
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Sidebar for TestSidebar {
    fn width(&self, _cx: &App) -> Pixels {
        px(0.)
    }

    fn set_width(&mut self, _width: Option<Pixels>, _cx: &mut Context<Self>) {}

    fn side(&self, _cx: &App) -> SidebarSide {
        SidebarSide::Left
    }
}

fn panel_edge(side: SidebarSide) -> PanelEdge {
    match side {
        SidebarSide::Left => PanelEdge::Left,
        SidebarSide::Right => PanelEdge::Right,
    }
}

pub const WINDOW_FRAME_DEBUG_SELECTOR: &str = "window_frame";

impl Render for MultiWorkspace {
    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let multi_workspace_enabled = self.multi_workspace_enabled();
        let sidebar_side = self.sidebar_side(cx);
        let sidebar_on_right = sidebar_side == SidebarSide::Right;

        let sidebar_open = self.sidebar_open();
        let sidebar: Option<AnyElement> =
            if multi_workspace_enabled && self.sidebar_presence.is_mounted() {
                self.sidebar.as_ref().map(|sidebar_handle| {
                    let weak = cx.weak_entity();

                    let sidebar_width = sidebar_handle.width(cx);
                    let handle = ResizeHandle::between_columns("sidebar-resize-handle")
                        .on_drag(DraggedSidebar, |dragged, _, _, cx| {
                            cx.stop_propagation();
                            cx.new(|_| dragged.clone())
                        })
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_mouse_up(MouseButton::Left, move |event, _, cx| {
                            if event.click_count == 2 {
                                weak.update(cx, |this, cx| {
                                    if let Some(sidebar) = this.sidebar.as_mut() {
                                        sidebar.set_width(None, cx);
                                    }
                                    this.serialize(cx);
                                })
                                .ok();
                                cx.stop_propagation();
                            } else {
                                weak.update(cx, |this, cx| {
                                    this.serialize(cx);
                                })
                                .ok();
                            }
                        });
                    let resize_handle = deferred(
                        div()
                            .debug_selector(|| "sidebar-resize-handle".into())
                            .absolute()
                            .when(!sidebar_on_right, |el| {
                                el.right(-ResizeHandle::GRAB_WIDTH / 2.)
                            })
                            .when(sidebar_on_right, |el| {
                                el.left(-ResizeHandle::GRAB_WIDTH / 2.)
                            })
                            .top(px(0.))
                            .h_full()
                            .w(ResizeHandle::GRAB_WIDTH)
                            .child(handle),
                    );

                    div()
                        .id("sidebar-container")
                        .relative()
                        .h_full()
                        .w(if sidebar_open {
                            sidebar_width
                        } else {
                            Pixels::ZERO
                        })
                        .flex_shrink_0()
                        .child(self.sidebar_presence.present_side_panel(
                            "sidebar",
                            panel_edge(sidebar_side),
                            sidebar_handle.to_any(),
                            cx,
                        ))
                        .when(sidebar_open, |this| this.child(resize_handle))
                        .into_any_element()
                })
            } else {
                None
            };

        let (left_sidebar, right_sidebar) = if sidebar_on_right {
            (None, sidebar)
        } else {
            (sidebar, None)
        };

        let ui_font = theme_settings::setup_ui_font(window, cx);
        let text_color = cx.theme().colors().text;

        // Like IntelliJ's frame background painter, the window paints the frame colour and the
        // Editor and Tools image once behind the whole layout, so no space between or around
        // the islands can show the window's black clear colour, whatever the window size.
        let frame_background = cx.theme().colors().background;
        let client_tiling = match window.window_decorations() {
            gpui::Decorations::Server => None,
            gpui::Decorations::Client { tiling } => Some(tiling),
        };
        let frame_image = ui::frame_image_layer(
            client_tiling
                .map(theme::client_decoration_corner_radii)
                .unwrap_or_default(),
        );

        let has_several_project_tabs = self.project_tab_workspaces(cx).nth(1).is_some();
        let workspace = self.workspace().clone();
        let workspace_key_context = workspace.update(cx, |workspace, cx| workspace.key_context(cx));
        let root = workspace.update(cx, |workspace, cx| workspace.actions(h_flex(), window, cx));

        client_side_decorations(
            root.key_context(workspace_key_context)
                .debug_selector(|| WINDOW_FRAME_DEBUG_SELECTOR.into())
                .relative()
                .size_full()
                .bg(frame_background)
                .when_some(client_tiling, |root, tiling| {
                    root.rounded_client_corners(tiling)
                })
                .child(frame_image)
                .font(ui_font)
                .text_color(text_color)
                .on_action(cx.listener(Self::close_window))
                .on_action(cx.listener(|this: &mut Self, _: &NextProject, window, cx| {
                    this.cycle_workspace(true, window, cx);
                }))
                .on_action(
                    cx.listener(|this: &mut Self, _: &PreviousProject, window, cx| {
                        this.cycle_workspace(false, window, cx);
                    }),
                )
                .when(has_several_project_tabs, |el| {
                    el.on_action(cx.listener(
                        |this: &mut Self, _: &MoveProjectToNewWindow, window, cx| {
                            let workspace = this.workspace().clone();
                            this.move_workspace_to_new_window(&workspace, window, cx)
                                .detach_and_log_err(cx);
                        },
                    ))
                })
                .when(self.multi_workspace_enabled(), |this| {
                    this.on_action(cx.listener(
                        |this: &mut Self, _: &ToggleWorkspaceSidebar, window, cx| {
                            this.toggle_sidebar(window, cx);
                        },
                    ))
                    .on_action(cx.listener(
                        |this: &mut Self, _: &CloseWorkspaceSidebar, window, cx| {
                            this.close_sidebar_action(window, cx);
                        },
                    ))
                    .on_action(cx.listener(
                        |this: &mut Self, _: &FocusWorkspaceSidebar, window, cx| {
                            this.focus_sidebar(window, cx);
                        },
                    ))
                    .on_action(
                        cx.listener(|this: &mut Self, _: &MoveProjectUp, _window, cx| {
                            let key = this.project_group_key_for_workspace(this.workspace(), cx);
                            this.move_project_group_up(&key, cx);
                        }),
                    )
                    .on_action(cx.listener(
                        |this: &mut Self, _: &MoveProjectDown, _window, cx| {
                            let key = this.project_group_key_for_workspace(this.workspace(), cx);
                            this.move_project_group_down(&key, cx);
                        },
                    ))
                })
                .when(
                    self.sidebar_open() && self.multi_workspace_enabled(),
                    |this| {
                        this.on_drag_move(cx.listener(
                            move |this: &mut Self,
                                  e: &DragMoveEvent<DraggedSidebar>,
                                  window,
                                  cx| {
                                if let Some(sidebar) = &this.sidebar {
                                    let new_width = if sidebar_on_right {
                                        window.bounds().size.width - e.event.position.x
                                    } else {
                                        e.event.position.x
                                    };
                                    sidebar.set_width(Some(new_width), cx);
                                }
                            },
                        ))
                    },
                )
                .children(left_sidebar)
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .size_full()
                        .overflow_hidden()
                        .child(self.workspace().clone()),
                )
                .children(right_sidebar)
                .child(self.workspace().read(cx).modal_layer.clone())
                .children(self.sidebar_overlay.as_ref().map(|view| {
                    deferred(
                        div().absolute().size_full().inset_0().occlude().child(
                            v_flex()
                                .h(px(0.0))
                                .top(ui::DIALOG_TOP_OFFSET)
                                .items_center()
                                .child(h_flex().occlude().child(view.clone()).on_mouse_down(
                                    MouseButton::Left,
                                    |_, _, cx| {
                                        cx.stop_propagation();
                                    },
                                )),
                        ),
                    )
                    .with_priority(2)
                })),
            window,
            cx,
        )
    }
}
