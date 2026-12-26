#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1863 lines")
)]
use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use chrono::{DateTime, Utc};
use editor::{Editor, EditorEvent};
use gpui::{
    App, AppContext as _, BorderStyle, Bounds, ClickEvent, ClipboardItem, Context, Empty, Entity,
    EventEmitter, FocusHandle, Focusable, KeyContext, ListAlignment, ListOffset, ListState,
    MouseButton, MouseDownEvent, Orbit, Render, SharedString, Subscription, Task, Window, canvas,
    fill, list, point, quad, size,
};
use menu::{
    Cancel, Confirm, SelectChild, SelectFirst, SelectLast, SelectNext, SelectParent, SelectPrevious,
};
use theme::ActiveTheme as _;
use ui::{
    ActivityIndicator, ActivityIndicatorKind, AgentThreadStatus, CloseButton, CloseButtonSize,
    ContextMenu, GLASS_RADIUS_SMALL, HighlightedLabel, ScrollAxes, Scrollbars, SurfaceMotion,
    SurfacePresence, ThreadItem, ThreadItemWorktreeInfo, TintColor, ToolbarWidgetColors, Tooltip,
    WithScrollbar as _, WorktreeKind, prelude::*, right_click_menu,
};
use zed_actions::editor::{MoveDown, MoveUp};

use crate::{
    ArchiveSelectedSession, RenameSelectedSession, ToggleHistory,
    harness::Harness,
    history::{HistoryEvent, HistoryView},
    session_worktree,
    text_style::{AgentText, text_field},
    thread_store::{ThreadId, ThreadMetadata, ThreadStore},
};

/// How long a row that joined the list may still fade in when it is drawn.
const JOINED_ROW_LIFETIME: Duration = Duration::from_millis(300);
const LIST_OVERDRAW: Pixels = px(400.);
/// What the rows keep free at each side, beside the gap of the window's frame.
const SIDE_INSET: Pixels = px(4.);
const RING_PERIOD: Duration = Duration::from_millis(900);
const RING_ARC_DOTS: usize = 10;
const RING_ARC_STEP: f32 = 0.18;
const PROJECT_HEADER_HEIGHT: Pixels = px(38.);

/// The checkout of a session that works in a linked worktree.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SessionWorktree {
    pub name: SharedString,
    /// `None` when the worktree's folder is already named after its branch.
    pub branch: Option<SharedString>,
    pub full_path: SharedString,
}

/// Everything the sidebar draws about one session, compared to decide whether to redraw.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SessionSummary {
    pub id: ThreadId,
    pub project: Arc<Path>,
    pub harness: Harness,
    pub title: SharedString,
    pub status: AgentThreadStatus,
    pub activity: Option<ActivityIndicatorKind>,
    pub worktree: Option<SessionWorktree>,
    pub lines_added: usize,
    pub lines_removed: usize,
    pub last_interaction: DateTime<Utc>,
}

impl SessionSummary {
    /// A session whose agent is not running.
    pub(crate) fn stored(thread: &ThreadMetadata) -> Self {
        Self {
            id: thread.id,
            project: thread.project.clone(),
            harness: thread.harness,
            title: thread.display_title(),
            status: AgentThreadStatus::Completed,
            activity: None,
            worktree: thread
                .is_linked_worktree
                .then(|| session_worktree(&thread.directory, thread.branch.as_ref())),
            lines_added: thread.lines_added,
            lines_removed: thread.lines_removed,
            last_interaction: thread.interacted_at,
        }
    }
}

/// The sessions the sidebar lists, in its order: grouped by project, newest interaction first.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SidebarSnapshot {
    pub sessions: Vec<SessionSummary>,
    pub active_session: Option<ThreadId>,
}

impl SidebarSnapshot {
    /// The projects of the sessions with what to call them: the folder's name, preceded by as
    /// much of its path as tells it from the others.
    pub(crate) fn project_labels(&self) -> Vec<(Arc<Path>, SharedString)> {
        let projects = self
            .sessions
            .chunk_by(|session, next| session.project == next.project)
            .filter_map(|sessions| Some(sessions.first()?.project.clone()))
            .collect::<Vec<Arc<Path>>>();
        let details =
            util::disambiguate::compute_disambiguation_details(&projects, |project, detail| {
                project::path_suffix(project, detail)
            });
        projects
            .into_iter()
            .zip(details)
            .map(|(project, detail)| {
                let label = match project::path_suffix(&project, detail) {
                    // The root folder has no name of its own.
                    suffix if suffix.is_empty() => project.to_string_lossy().into_owned(),
                    suffix => suffix,
                };
                (project, label.into())
            })
            .collect()
    }
}

/// What the user asked for. The window owns the sessions, and it may be updating the sidebar at
/// that moment, so the sidebar emits requests instead of calling it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum AgentsSidebarEvent {
    Activate(ThreadId),
    Stop(ThreadId),
    Archive(ThreadId),
    Restore(ThreadId),
    Delete(ThreadId),
    Rename { id: ThreadId, title: SharedString },
    OpenFolder(ThreadId),
    NewSession { project: Option<Arc<Path>> },
    ToggleHistory,
    CollapsedProjectsChanged,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum EntryId {
    Project(Arc<Path>),
    Session(ThreadId),
}

struct ProjectHeader {
    project: Arc<Path>,
    label: SharedString,
    highlight_positions: Vec<usize>,
    has_running_sessions: bool,
    waiting_session_count: usize,
    has_failed_sessions: bool,
    has_notifications: bool,
}

struct SessionEntry {
    summary: SessionSummary,
    timestamp: SharedString,
    highlight_positions: Vec<usize>,
    worktree_highlight_positions: Vec<usize>,
}

enum ListEntry {
    ProjectHeader(ProjectHeader),
    Session(SessionEntry),
}

impl ListEntry {
    fn id(&self) -> EntryId {
        match self {
            ListEntry::ProjectHeader(header) => EntryId::Project(header.project.clone()),
            ListEntry::Session(session) => EntryId::Session(session.summary.id),
        }
    }
}

/// The title of a session being edited in its row.
struct Renaming {
    id: ThreadId,
    editor: Entity<Editor>,
    previous_focus: Option<FocusHandle>,
    _subscription: Subscription,
}

/// The list of sessions beside the active one.
///
/// It derives its whole list from the snapshot, the filter and the collapsed projects on every
/// change, so there is no incremental state to keep in step with the sessions.
pub(crate) struct AgentsSidebar {
    focus_handle: FocusHandle,
    filter_editor: Entity<Editor>,
    list_state: ListState,
    snapshot: SidebarSnapshot,
    entries: Vec<ListEntry>,
    selection: Option<EntryId>,
    last_clicked: Option<EntryId>,
    history_closed_by_click: bool,
    hovered_session: Option<ThreadId>,
    collapsed_projects: HashSet<Arc<Path>>,
    renaming: Option<Renaming>,
    /// The past sessions, while they are shown in place of the list.
    history: Option<(Entity<HistoryView>, Subscription)>,
    problem: Option<SharedString>,
    /// How far the row of each session that joined an already filled list has come in.
    joined: HashMap<ThreadId, SurfacePresence>,
    _settle_joined: Task<()>,
    reveal_active_session: bool,
    update_scheduled: bool,
    #[cfg(test)]
    pub(crate) render_count: usize,
    #[cfg(test)]
    pub(crate) rebuilds: usize,
}

impl EventEmitter<AgentsSidebarEvent> for AgentsSidebar {}

impl Focusable for AgentsSidebar {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl AgentsSidebar {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        cx.on_focus_in(&focus_handle, window, Self::focus_in)
            .detach();
        let filter_editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Search sessions", window, cx);
            editor
        });
        cx.subscribe(&filter_editor, |this, _, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::BufferEdited) {
                this.selection = None;
                this.update_entries(cx);
                if this.has_filter_query(cx) {
                    this.select_first_session();
                }
            }
        })
        .detach();
        Self {
            focus_handle,
            filter_editor,
            list_state: ListState::new(0, ListAlignment::Top, LIST_OVERDRAW),
            snapshot: SidebarSnapshot::default(),
            entries: Vec::new(),
            selection: None,
            last_clicked: None,
            history_closed_by_click: false,
            hovered_session: None,
            collapsed_projects: HashSet::new(),
            renaming: None,
            history: None,
            problem: None,
            joined: HashMap::new(),
            _settle_joined: Task::ready(()),
            reveal_active_session: false,
            update_scheduled: false,
            #[cfg(test)]
            render_count: 0,
            #[cfg(test)]
            rebuilds: 0,
        }
    }

    pub(crate) fn summary(&self, id: ThreadId) -> Option<&SessionSummary> {
        self.snapshot
            .sessions
            .iter()
            .find(|session| session.id == id)
    }

    pub(crate) fn shows_history(&self) -> bool {
        self.history.is_some()
    }

    #[cfg(test)]
    pub(crate) fn history_view(&self) -> Option<Entity<HistoryView>> {
        self.history.as_ref().map(|(history, _)| history.clone())
    }

    #[cfg(test)]
    pub(crate) fn reported_problem(&self, cx: &App) -> Option<SharedString> {
        self.history
            .as_ref()
            .and_then(|(history, _)| history.read(cx).reported_problem())
            .or_else(|| self.problem.clone())
    }

    pub(crate) fn rename_session(
        &mut self,
        id: ThreadId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_renaming(id, window, cx);
    }

    fn session_menu(
        &self,
        id: ThreadId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ContextMenu> {
        let title = self
            .summary(id)
            .map(|session| session.title.clone())
            .unwrap_or_default();
        let sidebar = cx.weak_entity();
        ContextMenu::build(window, cx, move |menu, _, _| {
            let rename = sidebar.clone();
            let open = sidebar.clone();
            let close = sidebar.clone();
            menu.entry("Rename", None, move |window, cx| {
                rename
                    .update(cx, |this, cx| this.start_renaming(id, window, cx))
                    .ok();
            })
            .entry("Open Folder in Editor", None, move |_, cx| {
                open.update(cx, |_, cx| cx.emit(AgentsSidebarEvent::OpenFolder(id)))
                    .ok();
            })
            .entry("Copy Title", None, move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(title.to_string()));
            })
            .separator()
            .entry("Close Session", None, move |_, cx| {
                close
                    .update(cx, |_, cx| cx.emit(AgentsSidebarEvent::Archive(id)))
                    .ok();
            })
        })
    }

    pub(crate) fn set_snapshot(&mut self, snapshot: SidebarSnapshot, cx: &mut Context<Self>) {
        if self.snapshot == snapshot {
            return;
        }
        let ids_of = |snapshot: &SidebarSnapshot| {
            snapshot
                .sessions
                .iter()
                .map(|session| session.id)
                .collect::<HashSet<_>>()
        };
        if !self.joined.is_empty() {
            let listed = ids_of(&snapshot);
            self.joined.retain(|id, _| listed.contains(id));
        }
        if !self.snapshot.sessions.is_empty() {
            let known = ids_of(&self.snapshot);
            let mut has_joined = false;
            for session in &snapshot.sessions {
                if !known.contains(&session.id) {
                    let mut presence = SurfacePresence::new();
                    presence.show();
                    self.joined.insert(session.id, presence);
                    has_joined = true;
                }
            }
            if has_joined {
                // A row out of sight starts its motion only when it is scrolled to.
                self._settle_joined = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(JOINED_ROW_LIFETIME).await;
                    this.update(cx, |this, cx| {
                        this.joined.clear();
                        cx.notify();
                    })
                    .ok();
                });
            }
        }
        if snapshot.active_session != self.snapshot.active_session {
            self.reveal_active_session = snapshot.active_session.is_some();
        }
        self.snapshot = snapshot;
        if let Some(Renaming { id, .. }) = self.renaming
            && self.summary(id).is_none()
        {
            self.renaming = None;
        }
        self.schedule_update_entries(cx);
    }

    /// Rebuilds the list once for all the changes of one update.
    fn schedule_update_entries(&mut self, cx: &mut Context<Self>) {
        if self.update_scheduled {
            return;
        }
        self.update_scheduled = true;
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            this.update(cx, |this, cx| {
                if !this.update_scheduled {
                    return;
                }
                this.update_scheduled = false;
                this.update_entries(cx);
            })
            .ok();
        });
    }

    /// Rebuilds the list for a frame that is drawn before anything else runs.
    pub(crate) fn update_entries_now(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.update_scheduled) {
            self.update_entries(cx);
        }
    }

    fn update_entries(&mut self, cx: &mut Context<Self>) {
        #[cfg(test)]
        {
            self.rebuilds += 1;
        }
        let previous_ids = self.entries.iter().map(ListEntry::id).collect::<Vec<_>>();
        let previous_selection = self.selected_index();
        self.rebuild_entries(cx);
        // Preserve measurements for unchanged entries so sticky headers do not flicker.
        let ids = self.entries.iter().map(ListEntry::id).collect::<Vec<_>>();
        splice_changed_items(&self.list_state, &previous_ids, &ids);

        if self.selection.is_some() && self.selected_index().is_none() {
            // The selected row is gone, so the row that took its place is selected.
            self.selection = previous_selection
                .and_then(|index| self.entries.get(index).or_else(|| self.entries.last()))
                .map(ListEntry::id);
        }
        if std::mem::take(&mut self.reveal_active_session)
            && let Some(active) = self.snapshot.active_session
            && let Some(index) = self.index_of(&EntryId::Session(active))
        {
            self.reveal_entry(index);
        }
        cx.notify();
    }

    fn rebuild_entries(&mut self, cx: &App) {
        let query = self.filter_editor.read(cx).text(cx);
        let query = query.trim();
        let now = Utc::now();

        let mut entries = Vec::new();
        let projects = self
            .snapshot
            .sessions
            .chunk_by(|session, next| session.project == next.project);
        for ((project, label), sessions) in self.snapshot.project_labels().into_iter().zip(projects)
        {
            let sessions = sessions.iter();
            let header_match = fuzzy_match_positions(query, &label);

            let mut rows = Vec::new();
            if !query.is_empty() || !self.collapsed_projects.contains(&project) {
                for session in sessions.clone() {
                    let title_match = fuzzy_match_positions(query, &session.title);
                    let worktree_match = session
                        .worktree
                        .as_ref()
                        .and_then(|worktree| fuzzy_match_positions(query, &worktree.name));
                    let branch_matches = session
                        .worktree
                        .as_ref()
                        .and_then(|worktree| worktree.branch.as_ref())
                        .is_some_and(|branch| fuzzy_match_positions(query, branch).is_some());
                    if header_match.is_none()
                        && title_match.is_none()
                        && worktree_match.is_none()
                        && !branch_matches
                    {
                        continue;
                    }
                    rows.push(ListEntry::Session(SessionEntry {
                        timestamp: format_timestamp(session.last_interaction, now).into(),
                        highlight_positions: title_match.unwrap_or_default(),
                        worktree_highlight_positions: worktree_match.unwrap_or_default(),
                        summary: session.clone(),
                    }));
                }
                if rows.is_empty() {
                    continue;
                }
            }

            entries.push(ListEntry::ProjectHeader(ProjectHeader {
                label,
                highlight_positions: header_match.unwrap_or_default(),
                has_running_sessions: sessions
                    .clone()
                    .any(|session| session.status == AgentThreadStatus::Running),
                waiting_session_count: sessions
                    .clone()
                    .filter(|session| session.status == AgentThreadStatus::WaitingForConfirmation)
                    .count(),
                has_failed_sessions: sessions
                    .clone()
                    .any(|session| session.status == AgentThreadStatus::Error),
                has_notifications: sessions
                    .clone()
                    .any(|session| session.activity == Some(ActivityIndicatorKind::Completed)),
                project,
            }));
            entries.append(&mut rows);
        }
        self.entries = entries;
    }

    /// Brings the rows' relative times up to date, redrawing only when one reads differently.
    pub(crate) fn refresh_timestamps(&mut self, now: DateTime<Utc>, cx: &mut Context<Self>) {
        if let Some((history, _)) = &self.history {
            history.update(cx, |history, cx| history.refresh_timestamps(now, cx));
        }
        let mut changed = false;
        for entry in &mut self.entries {
            if let ListEntry::Session(session) = entry {
                let timestamp = format_timestamp(session.summary.last_interaction, now);
                if session.timestamp != timestamp {
                    session.timestamp = timestamp.into();
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn index_of(&self, id: &EntryId) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id() == *id)
    }

    fn selected_index(&self) -> Option<usize> {
        self.index_of(self.selection.as_ref()?)
    }

    fn select_index(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selection = self.entries.get(index).map(ListEntry::id);
        self.reveal_entry(index);
        cx.notify();
    }

    fn select_first_session(&mut self) {
        self.selection = self
            .entries
            .iter()
            .find(|entry| matches!(entry, ListEntry::Session(_)))
            .or_else(|| self.entries.first())
            .map(ListEntry::id);
    }

    /// Scrolls the entry into view, clear of the sticky header that covers the top of the list.
    fn reveal_entry(&self, index: usize) {
        // Rows that were never laid out count as having no height, so scrolling past them by
        // pixels ends short of the row. The row before it leaves room for the header.
        let row_before = ListOffset {
            item_ix: index.saturating_sub(1),
            offset_in_item: px(0.),
        };
        let scroll_top = self.list_state.logical_scroll_top().item_ix;
        let is_measured = |item| self.list_state.bounds_for_item(item).is_some();
        // A new row can be in view, though it was not laid out yet.
        let is_past_view = (scroll_top..=index)
            .find(|item| !is_measured(*item))
            .and_then(|item| self.list_state.bounds_for_item(item.checked_sub(1)?))
            .is_some_and(|last| last.bottom() >= self.list_state.viewport_bounds().bottom());
        if is_past_view {
            self.list_state.scroll_to(row_before);
            return;
        }
        self.list_state.scroll_to_reveal_item(index);
        let revealed = self.list_state.logical_scroll_top();
        let is_session = matches!(self.entries.get(index), Some(ListEntry::Session(_)));
        if is_session && revealed.item_ix == index {
            self.list_state.scroll_to(row_before);
            if is_measured(row_before.item_ix) {
                self.list_state.scroll_to(revealed);
                self.list_state.scroll_by(-PROJECT_HEADER_HEIGHT);
            }
        } else if is_session && let Some(row) = self.list_state.bounds_for_item(index) {
            // The header is taller than a row, so the row before does not always clear it.
            let covered =
                self.list_state.viewport_bounds().top() + PROJECT_HEADER_HEIGHT - row.top();
            if covered > px(0.) {
                self.list_state.scroll_by(-covered);
            }
        }
    }

    fn toggle_project(&mut self, project: &Arc<Path>, cx: &mut Context<Self>) {
        self.set_project_collapsed(project, !self.collapsed_projects.contains(project), cx);
    }

    fn set_project_collapsed(
        &mut self,
        project: &Arc<Path>,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) {
        if collapsed {
            self.collapsed_projects.insert(project.clone());
        } else {
            self.collapsed_projects.remove(project);
        }
        cx.emit(AgentsSidebarEvent::CollapsedProjectsChanged);
        self.update_entries(cx);
    }

    pub(crate) fn collapsed_projects(&self) -> &HashSet<Arc<Path>> {
        &self.collapsed_projects
    }

    pub(crate) fn restore_collapsed_projects(
        &mut self,
        projects: &[PathBuf],
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        for project in projects {
            changed |= self.collapsed_projects.insert(project.as_path().into());
        }
        if changed {
            self.update_entries(cx);
        }
    }

    fn has_filter_query(&self, cx: &App) -> bool {
        !self.filter_editor.read(cx).text(cx).trim().is_empty()
    }

    fn clear_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.filter_editor.update(cx, |editor, cx| {
            if editor.text(cx).is_empty() {
                return false;
            }
            editor.set_text("", window, cx);
            true
        })
    }

    pub(crate) fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((history, _)) = &self.history {
            history.update(cx, |history, cx| history.focus_filter(window, cx));
            return;
        }
        self.selection = None;
        window.focus(&self.filter_editor.focus_handle(cx), cx);
        cx.notify();
    }

    fn focus_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_handle.is_focused(window) && self.selection.is_none() {
            self.focus_filter(window, cx);
        }
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        let searching = self.filter_editor.focus_handle(cx).is_focused(window);
        if self.clear_filter(window, cx) {
            self.selection = None;
            return;
        }
        if searching {
            self.select_first_session();
            if self.selection.is_some() {
                window.focus(&self.focus_handle, cx);
                cx.notify();
            }
        } else {
            self.focus_filter(window, cx);
        }
    }

    fn editor_move_down(&mut self, _: &MoveDown, window: &mut Window, cx: &mut Context<Self>) {
        self.select_next(&SelectNext, window, cx);
    }

    fn editor_move_up(&mut self, _: &MoveUp, window: &mut Window, cx: &mut Context<Self>) {
        self.select_previous(&SelectPrevious, window, cx);
    }

    fn select_next(&mut self, _: &SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        if self.entries.is_empty() {
            return;
        }
        let next = match self.selected_index() {
            Some(index) if index + 1 < self.entries.len() => index + 1,
            Some(_) | None => 0,
        };
        self.select_index(next, cx);
        window.focus(&self.focus_handle, cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.entries.len().checked_sub(1) else {
            return;
        };
        match self.selected_index() {
            Some(0) => self.focus_filter(window, cx),
            Some(index) => {
                self.select_index(index - 1, cx);
                window.focus(&self.focus_handle, cx);
            }
            None => {
                self.select_index(last, cx);
                window.focus(&self.focus_handle, cx);
            }
        }
    }

    fn select_first(&mut self, _: &SelectFirst, _: &mut Window, cx: &mut Context<Self>) {
        if !self.entries.is_empty() {
            self.select_index(0, cx);
        }
    }

    fn select_last(&mut self, _: &SelectLast, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(last) = self.entries.len().checked_sub(1) {
            self.select_index(last, cx);
        }
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        match self.selection.clone() {
            Some(EntryId::Project(project)) => {
                if !self.has_filter_query(cx) {
                    self.toggle_project(&project, cx);
                }
            }
            Some(EntryId::Session(id)) => self.activate(id, cx),
            None => self.select_next(&SelectNext, window, cx),
        }
    }

    fn activate(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        self.selection = None;
        cx.emit(AgentsSidebarEvent::Activate(id));
        cx.notify();
    }

    fn expand_selected_entry(&mut self, _: &SelectChild, _: &mut Window, cx: &mut Context<Self>) {
        let Some(EntryId::Project(project)) = self.selection.clone() else {
            return;
        };
        if self.collapsed_projects.contains(&project) {
            self.set_project_collapsed(&project, false, cx);
        } else if let Some(index) = self.selected_index()
            && index + 1 < self.entries.len()
        {
            self.select_index(index + 1, cx);
        }
    }

    fn collapse_selected_entry(
        &mut self,
        _: &SelectParent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project = match &self.selection {
            Some(EntryId::Project(project)) => project.clone(),
            Some(EntryId::Session(id)) => match self.summary(*id) {
                Some(session) => session.project.clone(),
                None => return,
            },
            None => return,
        };
        self.selection = Some(EntryId::Project(project.clone()));
        self.set_project_collapsed(&project, true, cx);
    }

    fn archive_selected_session(
        &mut self,
        _: &ArchiveSelectedSession,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(EntryId::Session(id)) = self.selection {
            cx.emit(AgentsSidebarEvent::Archive(id));
        }
    }

    fn rename_selected_session(
        &mut self,
        _: &RenameSelectedSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(EntryId::Session(id)) = self.selection {
            self.start_renaming(id, window, cx);
        }
    }

    fn start_renaming(&mut self, id: ThreadId, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .renaming
            .as_ref()
            .is_some_and(|renaming| renaming.id == id)
        {
            return;
        }
        self.finish_renaming(true, window, cx);
        let Some(title) = self.summary(id).map(|session| session.title.clone()) else {
            return;
        };
        self.reveal_session_row(id, window, cx);
        let previous_focus = window.focused(cx);
        let editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_text(title, window, cx);
            editor.select_all(&editor::actions::SelectAll, window, cx);
            editor
        });
        window.focus(&editor.focus_handle(cx), cx);
        let subscription = cx.subscribe_in(
            &editor,
            window,
            |this, _, event: &EditorEvent, window, cx| {
                if matches!(event, EditorEvent::Blurred) {
                    this.finish_renaming(true, window, cx);
                }
            },
        );
        self.renaming = Some(Renaming {
            id,
            editor,
            previous_focus,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn reveal_session_row(&mut self, id: ThreadId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.summary(id).map(|session| session.project.clone()) else {
            return;
        };
        let row = EntryId::Session(id);
        if self.index_of(&row).is_none() {
            self.set_project_collapsed(&project, false, cx);
        }
        if self.index_of(&row).is_none() {
            self.clear_filter(window, cx);
            self.update_entries(cx);
        }
        let Some(index) = self.index_of(&row) else {
            return;
        };
        let scroll_top = self.list_state.logical_scroll_top().item_ix;
        let is_measured_up_to_row =
            (scroll_top..=index).all(|item| self.list_state.bounds_for_item(item).is_some());
        if is_measured_up_to_row {
            self.reveal_entry(index);
        } else {
            self.list_state.scroll_to(ListOffset {
                item_ix: index.saturating_sub(1),
                offset_in_item: px(0.),
            });
        }
    }

    /// Ends editing a title, which is kept as it was if `accept` is false or nothing is left of
    /// it. The keyboard goes back to where it was, unless it has already moved on.
    fn finish_renaming(&mut self, accept: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(renaming) = self.renaming.take() else {
            return;
        };
        let title = renaming.editor.read(cx).text(cx).trim().to_string();
        let is_changed = self
            .summary(renaming.id)
            .is_some_and(|session| session.title != title);
        if accept && is_changed && !title.is_empty() {
            cx.emit(AgentsSidebarEvent::Rename {
                id: renaming.id,
                title: title.into(),
            });
        }
        if renaming.editor.focus_handle(cx).is_focused(window) {
            window.focus(
                &renaming
                    .previous_focus
                    .unwrap_or_else(|| self.focus_handle.clone()),
                cx,
            );
        }
        cx.notify();
    }

    /// Shows the past sessions in place of the list, or the list again. Returns whether they
    /// are shown now.
    pub(crate) fn toggle_history(
        &mut self,
        store: &Entity<ThreadStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.last_clicked = None;
        cx.notify();
        if self.history.take().is_some() {
            return false;
        }
        self.finish_renaming(true, window, cx);
        let problem = self.problem.take();
        let history = cx.new(|cx| HistoryView::new(store, window, cx));
        if let Some(problem) = problem {
            history.update(cx, |history, cx| history.report_problem(problem, cx));
        }
        history.update(cx, |history, cx| history.focus_filter(window, cx));
        let subscription = cx.subscribe(&history, |_, _, event: &HistoryEvent, cx| {
            cx.emit(match event {
                HistoryEvent::Open(id) => AgentsSidebarEvent::Activate(*id),
                HistoryEvent::Archive(id) => AgentsSidebarEvent::Archive(*id),
                HistoryEvent::Restore(id) => AgentsSidebarEvent::Restore(*id),
                HistoryEvent::Delete(id) => AgentsSidebarEvent::Delete(*id),
                HistoryEvent::Closed => AgentsSidebarEvent::ToggleHistory,
            })
        });
        self.history = Some((history, subscription));
        true
    }

    pub(crate) fn close_history(&mut self, cx: &mut Context<Self>) {
        if self.history.take().is_some() {
            self.last_clicked = None;
            self.history_closed_by_click = true;
            cx.notify();
        }
    }

    /// Says in the history, where the user asked for it, what went wrong.
    pub(crate) fn report_history_problem(&mut self, problem: SharedString, cx: &mut Context<Self>) {
        if let Some((history, _)) = &self.history {
            history.update(cx, |history, cx| history.report_problem(problem, cx));
        } else {
            self.problem = Some(problem);
            cx.notify();
        }
    }

    fn new_session_in(&mut self, project: Arc<Path>, cx: &mut Context<Self>) {
        self.selection = None;
        self.set_project_collapsed(&project, false, cx);
        cx.emit(AgentsSidebarEvent::NewSession {
            project: Some(project),
        });
    }

    fn dispatch_context(&self, window: &Window, cx: &App) -> KeyContext {
        let mut context = KeyContext::new_with_defaults();
        context.add("AgentsSidebar");
        context.add("menu");
        context.add(if self.renaming.is_some() {
            "renaming"
        } else if self.filter_editor.focus_handle(cx).is_focused(window) {
            "searching"
        } else {
            "not_searching"
        });
        context
    }

    fn render_list_entry(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(entry) = self.entries.get(index) else {
            return Empty.into_any_element();
        };
        let has_keyboard_cursor = self.has_keyboard_cursor(&entry.id(), window, cx);
        match entry {
            ListEntry::ProjectHeader(header) => {
                self.render_project_header(header, false, has_keyboard_cursor, cx)
            }
            ListEntry::Session(session) => self.render_session(session, has_keyboard_cursor, cx),
        }
    }

    fn has_keyboard_cursor(&self, id: &EntryId, window: &Window, cx: &App) -> bool {
        self.selection.as_ref() == Some(id) && self.focus_handle.contains_focused(window, cx)
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn render_project_header(
        &self,
        header: &ProjectHeader,
        is_sticky: bool,
        has_keyboard_cursor: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let has_filter = self.has_filter_query(cx);
        let is_collapsed = self.collapsed_projects.contains(&header.project) && !has_filter;
        let prefix = if is_sticky { "sticky-" } else { "" };
        let path = header.project.to_string_lossy();
        let id = SharedString::from(format!("{prefix}agent-project-{path}"));
        let new_session_id = SharedString::from(format!("{prefix}agent-project-new-{path}"));
        let waiting_id = SharedString::from(format!("{prefix}agent-project-waiting-{path}"));
        let label = if header.highlight_positions.is_empty() {
            Label::new(header.label.clone())
                .size(LabelSize::Small)
                .color(Color::Placeholder)
                .truncate()
                .into_any_element()
        } else {
            HighlightedLabel::new(header.label.clone(), header.highlight_positions.clone())
                .size(LabelSize::Small)
                .color(Color::Placeholder)
                .truncate()
                .into_any_element()
        };
        // What needs the user comes first.
        let status = if header.waiting_session_count > 0 {
            let message = if header.waiting_session_count == 1 {
                "1 session is waiting for you".to_string()
            } else {
                format!(
                    "{} sessions are waiting for you",
                    header.waiting_session_count
                )
            };
            Some((
                "waiting",
                div()
                    .id(waiting_id)
                    .child(
                        Icon::new(IconName::Warning)
                            .size(IconSize::XSmall)
                            .color(Color::Warning),
                    )
                    .tooltip(Tooltip::text(message))
                    .into_any_element(),
            ))
        } else if header.has_failed_sessions {
            Some((
                "failed",
                ActivityIndicator::new(ActivityIndicatorKind::Failed)
                    .size(IconSize::XSmall)
                    .into_any_element(),
            ))
        } else if header.has_running_sessions {
            Some((
                "running",
                ActivityIndicator::new(ActivityIndicatorKind::Running)
                    .size(IconSize::XSmall)
                    .into_any_element(),
            ))
        } else if header.has_notifications {
            Some((
                "finished",
                Icon::new(IconName::Check)
                    .size(IconSize::XSmall)
                    .color(Color::Success)
                    .into_any_element(),
            ))
        } else {
            None
        };
        let status = status.filter(|_| is_collapsed).map(|(mark, icon)| {
            let selector = format!("{prefix}agent-project-{mark}-{path}");
            div()
                .flex_none()
                .debug_selector(move || selector)
                .child(icon)
        });
        let fills = row_fills(cx);
        let focus_border = colors.panel_focused_border;

        let row = h_flex()
            .id(id.clone())
            .debug_selector({
                let id = id.clone();
                move || id.to_string()
            })
            .group(id.clone())
            .h_full()
            .w_full()
            .pl(px(8.))
            .pr(px(4.))
            .gap(px(4.))
            .rounded(GLASS_RADIUS_SMALL)
            .border_1()
            .border_color(if has_keyboard_cursor {
                focus_border
            } else {
                gpui::transparent_black()
            })
            .when(!has_filter, |this| {
                this.cursor_pointer()
                    .hover(move |style| style.bg(fills.hover))
                    .active(move |style| style.bg(fills.open))
            })
            .child(
                h_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(label)
                    .children(status)
                    .when(!has_filter, |this| {
                        this.child(
                            div()
                                .flex_none()
                                .when(!has_keyboard_cursor && !is_collapsed, |this| {
                                    this.visible_on_hover(id.clone())
                                })
                                .child(
                                    Icon::new(if is_collapsed {
                                        IconName::ChevronRight
                                    } else {
                                        IconName::ChevronDown
                                    })
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .debug_selector({
                        let new_session_id = new_session_id.clone();
                        move || new_session_id.to_string()
                    })
                    .child(
                        IconButton::new(new_session_id, IconName::Plus)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .when(!has_keyboard_cursor, |this| {
                                this.visible_on_hover(id.clone())
                            })
                            .tooltip(Tooltip::text(format!("New Session in {}", header.label)))
                            .on_click(cx.listener({
                                let project = header.project.clone();
                                move |this, _, _, cx| this.new_session_in(project.clone(), cx)
                            })),
                    )
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
            )
            .tooltip(Tooltip::text(path.into_owned()))
            .when(!has_filter, |this| {
                this.on_click(cx.listener({
                    let project = header.project.clone();
                    move |this, event: &ClickEvent, _, cx| {
                        let clicked = EntryId::Project(project.clone());
                        let same = this.last_clicked.as_ref() == Some(&clicked);
                        this.last_clicked = Some(clicked);
                        if event.click_count() == 2 && !same {
                            return;
                        }
                        this.selection = None;
                        this.toggle_project(&project, cx);
                    }
                }))
            });

        div()
            .flex_none()
            .w_full()
            .h(PROJECT_HEADER_HEIGHT)
            .px(SIDE_INSET)
            .pt(px(16.))
            .pb(px(6.))
            .line_height(px(16.))
            .block_mouse_except_scroll()
            .child(row)
            .into_any_element()
    }

    fn render_sticky_header(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let scroll_top = self.list_state.logical_scroll_top();
        let (header_index, header) = self
            .entries
            .iter()
            .enumerate()
            .take(scroll_top.item_ix + 1)
            .rev()
            .find_map(|(index, entry)| match entry {
                ListEntry::ProjectHeader(header) => Some((index, header)),
                ListEntry::Session(_) => None,
            })?;
        if header_index == scroll_top.item_ix && scroll_top.offset_in_item <= px(0.) {
            return None;
        }

        let has_keyboard_cursor =
            self.has_keyboard_cursor(&EntryId::Project(header.project.clone()), window, cx);
        // The next project's header pushes this one out of view.
        let top_offset = self
            .entries
            .iter()
            .enumerate()
            .skip(header_index + 1)
            .find(|(_, entry)| matches!(entry, ListEntry::ProjectHeader(_)))
            .and_then(|(next_index, _)| {
                let bounds = self.list_state.bounds_for_item(next_index)?;
                let top = bounds.top() - self.list_state.viewport_bounds().top();
                (top < PROJECT_HEADER_HEIGHT).then_some(top - PROJECT_HEADER_HEIGHT)
            })
            .unwrap_or(px(0.));

        Some(
            div()
                .debug_selector(|| "agents-sidebar-sticky-header".into())
                .absolute()
                .top(top_offset)
                .left_0()
                .w_full()
                .bg(cx.theme().colors().background)
                .child(ui::frame_image_layer(gpui::Corners::default()))
                .child(self.render_project_header(header, true, has_keyboard_cursor, cx))
                .into_any_element(),
        )
    }

    fn render_session(
        &self,
        session: &SessionEntry,
        has_keyboard_cursor: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let summary = &session.summary;
        let id = summary.id;
        let selected = self.snapshot.active_session == Some(id);
        let is_hovered = self.hovered_session == Some(id);
        let renaming = self.renaming.as_ref().filter(|renaming| renaming.id == id);
        let item = session_item(
            id.element("agent-session"),
            summary,
            session.worktree_highlight_positions.clone(),
        )
        .one_line(true)
        .fills(row_fills(cx))
        .when_some(summary.activity, |this, activity| {
            this.status_slot(render_activity(id, activity))
        })
        .timestamp(session.timestamp.clone())
        .highlight_positions(session.highlight_positions.clone())
        .selected(selected)
        .focused(has_keyboard_cursor)
        .hovered(is_hovered)
        .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
            if *is_hovered {
                this.hovered_session = Some(id);
            } else if this.hovered_session == Some(id) {
                this.hovered_session = None;
            }
            cx.notify();
        }))
        .when(is_hovered && renaming.is_none(), |this| {
            this.action_slot(self.render_session_action(summary, cx))
        })
        .when_some(renaming, |this, renaming| {
            this.title_slot(self.render_title_editor(&renaming.editor, cx))
        })
        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            let clicked = EntryId::Session(id);
            let paired = this.last_clicked.as_ref() == Some(&clicked);
            this.last_clicked = Some(clicked);
            if event.click_count() == 2 {
                if paired {
                    this.start_renaming(id, window, cx);
                }
            } else {
                this.activate(id, cx);
            }
        }));

        let sidebar = cx.weak_entity();
        let row = div().px(SIDE_INSET).pb(px(2.)).child(
            right_click_menu(SharedString::from(format!("agent-session-row-menu-{id}")))
                .trigger(move |_, _, _| {
                    div()
                        .debug_selector(move || format!("agent-session-row-{id}"))
                        .child(item)
                })
                .maybe_menu(move |window, cx| {
                    sidebar
                        .update(cx, |this, cx| this.session_menu(id, window, cx))
                        .ok()
                }),
        );
        match self.joined.get(&id) {
            Some(presence) => {
                presence.present("agent-session-row", SurfaceMotion::ROW, true, row, cx)
            }
            None => row.into_any_element(),
        }
    }

    fn render_title_editor(
        &self,
        editor: &Entity<Editor>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .debug_selector(|| "agent-session-title-editor".into())
            .flex_1()
            .min_w_0()
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.finish_renaming(true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Cancel, window, cx| this.finish_renaming(false, window, cx)),
            )
            // A click in the title places the cursor instead of opening the session.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(text_field(editor, AgentText::Body, cx))
    }

    fn render_session_action(
        &self,
        summary: &SessionSummary,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = summary.id;
        match summary.status {
            AgentThreadStatus::Running | AgentThreadStatus::WaitingForConfirmation => div()
                .debug_selector(move || format!("agent-session-stop-{id}"))
                .child(
                    IconButton::new(id.element("stop-agent-session"), IconName::Stop)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Error)
                        .style(ButtonStyle::Tinted(TintColor::Error))
                        .tooltip(Tooltip::text("Stop"))
                        .on_click(
                            cx.listener(move |_, _, _, cx| cx.emit(AgentsSidebarEvent::Stop(id))),
                        ),
                )
                .into_any_element(),
            AgentThreadStatus::Completed | AgentThreadStatus::Error => {
                div()
                    .debug_selector(move || format!("agent-session-archive-{id}"))
                    .child(
                        IconButton::new(id.element("archive-agent-session"), IconName::Archive)
                            .icon_size(IconSize::Small)
                            .tooltip(Tooltip::for_action_title_in(
                                "Archive Session",
                                &ArchiveSelectedSession,
                                &self.focus_handle,
                            ))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(AgentsSidebarEvent::Archive(id))
                            })),
                    )
                    .into_any_element()
            }
        }
    }

    fn render_filter(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let clear = CloseButton::new("clear-session-filter", CloseButtonSize::Inline)
            .aria_label("Clear search")
            .tooltip(Tooltip::text("Clear Search"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.clear_filter(window, cx);
                this.focus_filter(window, cx);
            }));
        search_field(&self.filter_editor, Some(clear), window, cx)
            .mx(SIDE_INSET)
            .debug_selector(|| "agents-sidebar-filter".into())
    }

    fn render_bottom_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let shows_history = self.history.is_some();
        h_flex().flex_none().pl(px(1.)).pr_2().pb_2().pt_1().child(
            div()
                .debug_selector(|| "toggle-agents-history".into())
                .child(
                    Button::new("toggle-agents-history", "History")
                        .style(ButtonStyle::Subtle)
                        .size(ButtonSize::Medium)
                        .label_size(LabelSize::Default)
                        .color(Color::Muted)
                        .start_icon(
                            Icon::new(IconName::Clock)
                                .size(IconSize::Medium)
                                .color(Color::Muted),
                        )
                        .toggle_state(shows_history)
                        .aria_label("History")
                        .tooltip(Tooltip::for_action_title(
                            if shows_history {
                                "Hide History"
                            } else {
                                "Show History"
                            },
                            &ToggleHistory,
                        ))
                        .on_click(
                            cx.listener(|_, _, _, cx| cx.emit(AgentsSidebarEvent::ToggleHistory)),
                        ),
                ),
        )
    }

    fn render_list(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(self.render_filter(window, cx))
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        list(
                            self.list_state.clone(),
                            cx.processor(Self::render_list_entry),
                        )
                        .size_full()
                        .pb_2(),
                    )
                    .children(self.render_message(cx))
                    .children(self.render_sticky_header(window, cx))
                    .custom_scrollbars(
                        Scrollbars::new(ScrollAxes::Vertical)
                            .tracked_scroll_handle(&self.list_state),
                        window,
                        cx,
                    ),
            )
    }

    fn render_problem(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let problem = self.problem.clone()?;
        Some(
            h_flex()
                .debug_selector(|| "agents-sidebar-problem".into())
                .flex_none()
                .items_start()
                .px_3()
                .py_2()
                .gap_1p5()
                .child(
                    Icon::new(IconName::Warning)
                        .size(IconSize::Small)
                        .color(Color::Warning),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Label::new(problem).size(LabelSize::Small)),
                )
                .child(
                    CloseButton::new("dismiss-sidebar-problem", CloseButtonSize::Inline)
                        .aria_label("Dismiss")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.problem = None;
                            cx.notify();
                        })),
                ),
        )
    }

    fn render_message(&self, cx: &App) -> Option<AnyElement> {
        if !self.entries.is_empty() {
            return None;
        }
        let (selector, message) = if self.has_filter_query(cx) {
            (
                "agents-sidebar-no-results",
                "No sessions match your search.",
            )
        } else if self.snapshot.sessions.is_empty() {
            ("agents-sidebar-empty", "Sessions you start appear here.")
        } else {
            // The first sessions are in the snapshot, and the list follows within this update.
            return None;
        };
        Some(
            div()
                .debug_selector(move || selector.into())
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .px_4()
                .py_4()
                .child(
                    Label::new(message)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
        )
    }
}

impl Render for AgentsSidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.render_count += 1;
        }
        let list = match &self.history {
            Some((history, _)) => history.clone().into_any_element(),
            None => self.render_list(window, cx).into_any_element(),
        };
        ui::fade_hover(v_flex(), cx)
            .size_full()
            .uncovered_surface(cx)
            .child(
                v_flex()
                    .id("agents-sidebar")
                    .capture_any_mouse_down(cx.listener(
                        |this, event: &MouseDownEvent, window, _| {
                            if event.click_count == 1 {
                                this.history_closed_by_click = false;
                            } else if this.history_closed_by_click {
                                window.prevent_default();
                            }
                        },
                    ))
                    .track_focus(&self.focus_handle)
                    .when(self.history.is_none(), |this| {
                        this.key_context(self.dispatch_context(window, cx))
                            .on_action(cx.listener(Self::select_next))
                            .on_action(cx.listener(Self::select_previous))
                            .on_action(cx.listener(Self::select_first))
                            .on_action(cx.listener(Self::select_last))
                            .on_action(cx.listener(Self::editor_move_down))
                            .on_action(cx.listener(Self::editor_move_up))
                            .on_action(cx.listener(Self::confirm))
                            .on_action(cx.listener(Self::cancel))
                            .on_action(cx.listener(Self::expand_selected_entry))
                            .on_action(cx.listener(Self::collapse_selected_entry))
                            .on_action(cx.listener(Self::archive_selected_session))
                            .on_action(cx.listener(Self::rename_selected_session))
                    })
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .child(self.render_bottom_bar(cx)),
            )
            .children(self.render_problem(cx))
    }
}

/// Splices only the rows of a list that came, went or moved, so that the others keep their
/// measurements and their place on screen.
pub(crate) fn splice_changed_items<Id: Eq + Hash>(
    list_state: &ListState,
    previous: &[Id],
    current: &[Id],
) {
    if previous == current {
        return;
    }
    let is_at_start = {
        let top = list_state.logical_scroll_top();
        top.item_ix == 0 && top.offset_in_item <= px(0.)
    };
    let mut previous_end = previous.len();
    let mut current_end = current.len();
    let mut has_changed = false;
    // From the end, so that the rows before a change are still where they were.
    let kept = kept_items(previous, current);
    for (previous_index, current_index) in kept
        .into_iter()
        .rev()
        .map(|(previous, current)| (Some(previous), Some(current)))
        .chain([(None, None)])
    {
        let previous_start = previous_index.map_or(0, |index| index + 1);
        let current_start = current_index.map_or(0, |index| index + 1);
        if previous_start < previous_end || current_start < current_end {
            list_state.splice(previous_start..previous_end, current_end - current_start);
            has_changed = true;
        }
        previous_end = previous_index.unwrap_or_default();
        current_end = current_index.unwrap_or_default();
    }
    if has_changed && is_at_start && !list_state.is_following_tail() {
        list_state.scroll_to(ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
    }
}

/// Where the most rows that are in both lists in the same order are in each of them: when one
/// row moved, all the others.
fn kept_items<Id: Eq + Hash>(previous: &[Id], current: &[Id]) -> Vec<(usize, usize)> {
    // Most changes touch a few rows of a long list.
    let equal_rows = |rows: &mut dyn Iterator<Item = (&Id, &Id)>| {
        rows.take_while(|(previous, current)| previous == current)
            .count()
    };
    let before = equal_rows(&mut previous.iter().zip(current));
    let after = equal_rows(
        &mut previous
            .iter()
            .skip(before)
            .rev()
            .zip(current.iter().skip(before).rev()),
    );
    let places = previous
        .iter()
        .enumerate()
        .take(previous.len() - after)
        .skip(before)
        .map(|(index, id)| (id, index))
        .collect::<HashMap<_, _>>();
    let in_both = current
        .iter()
        .enumerate()
        .take(current.len() - after)
        .skip(before)
        .filter_map(|(index, id)| Some((*places.get(id)?, index)))
        .collect::<Vec<_>>();
    // The longest increasing subsequence of the previous places. `ends` holds, for each length,
    // the row with the lowest place that such a sequence can end with.
    let mut ends: Vec<usize> = Vec::new();
    let mut row_before = vec![None; in_both.len()];
    for (row, (place, _)) in in_both.iter().enumerate() {
        let length = ends.partition_point(|end| {
            in_both
                .get(*end)
                .is_some_and(|(end_place, _)| end_place < place)
        });
        if let Some(row_before) = row_before.get_mut(row) {
            *row_before = length
                .checked_sub(1)
                .and_then(|length| ends.get(length).copied());
        }
        match ends.get_mut(length) {
            Some(end) => *end = row,
            None => ends.push(row),
        }
    }
    let mut kept = Vec::with_capacity(ends.len());
    let mut row = ends.last().copied();
    while let Some(index) = row {
        kept.extend(in_both.get(index).copied());
        row = row_before.get(index).copied().flatten();
    }
    kept.reverse();
    let unchanged_start = (0..before).map(|index| (index, index));
    let unchanged_end = (0..after)
        .rev()
        .map(|index| (previous.len() - 1 - index, current.len() - 1 - index));
    unchanged_start.chain(kept).chain(unchanged_end).collect()
}

/// The field above a list that searches it. `clear` shows while something is typed.
pub(crate) fn search_field(
    editor: &Entity<Editor>,
    clear: Option<CloseButton>,
    window: &Window,
    cx: &App,
) -> Div {
    let is_focused = editor.focus_handle(cx).is_focused(window);
    ui::field(cx)
        .h(ui::SEARCH_FIELD_HEIGHT)
        .mx_2()
        .mb_1()
        .when(is_focused, |this| {
            this.child(ui::field_focus_ring(
                ("search-field-focus", editor.entity_id()),
                ui::GLASS_RADIUS_MEDIUM,
                gpui::transparent_black(),
                cx,
            ))
        })
        .child(
            Icon::new(IconName::MagnifyingGlass)
                .size(IconSize::Small)
                .color(Color::Muted),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(text_field(editor, AgentText::Body, cx)),
        )
        .when(!editor.read(cx).text(cx).trim().is_empty(), |this| {
            this.children(clear)
        })
}

/// The fills of the sidebar's rows. The active session is marked in the colour of a control in
/// use rather than of a selection, since the keyboard is in the session and not in the list.
pub(crate) fn row_fills(cx: &App) -> ToolbarWidgetColors {
    let (hover, open) = if cx.theme().appearance().is_light() {
        (0.04, 0.08)
    } else {
        (0.05, 0.09)
    };
    ui::light_fills(hover, open, cx)
}

/// What every list of sessions shows about one of them.
pub(crate) fn session_item(
    id: impl Into<ElementId>,
    session: &SessionSummary,
    worktree_highlight_positions: Vec<usize>,
) -> ThreadItem {
    let worktrees = session
        .worktree
        .iter()
        .map(|worktree| ThreadItemWorktreeInfo {
            worktree_name: Some(worktree.name.clone()),
            branch_name: worktree.branch.clone(),
            full_path: worktree.full_path.clone(),
            highlight_positions: worktree_highlight_positions.clone(),
            kind: WorktreeKind::Linked,
        })
        .collect();
    ThreadItem::new(id, session.title.clone())
        .rounded(true)
        // Rows lie on glass or over a picture, so a long title is cut short like the project
        // panel's instead of fading into a solid colour.
        .base_bg(gpui::transparent_black())
        .icon(session.harness.icon())
        .status(session.status)
        .worktrees(worktrees)
        .when(
            session.lines_added > 0 || session.lines_removed > 0,
            |this| {
                this.added(session.lines_added)
                    .removed(session.lines_removed)
            },
        )
}

/// The glyph the title bar's project tabs show for the same activity.
fn render_activity(id: ThreadId, activity: ActivityIndicatorKind) -> impl IntoElement {
    let label = match activity {
        ActivityIndicatorKind::Running => "snake",
        ActivityIndicatorKind::Completed => "completed",
        ActivityIndicatorKind::NeedsAttention => "attention",
        ActivityIndicatorKind::Failed => "failed",
        ActivityIndicatorKind::Closed => "closed",
    };
    div()
        .debug_selector(move || format!("agent-session-{label}-{id}"))
        .map(|this| match activity {
            ActivityIndicatorKind::Running => this.child(turning_ring()),
            ActivityIndicatorKind::Completed
            | ActivityIndicatorKind::NeedsAttention
            | ActivityIndicatorKind::Failed
            | ActivityIndicatorKind::Closed => {
                this.child(ActivityIndicator::new(activity).size(IconSize::XSmall))
            }
        })
}

/// A ring with a bright arc going round it. The arc is dots the renderer moves on their orbit,
/// so that a working session asks for no frames of its own.
fn turning_ring() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |bounds, _, window, cx| {
            let side = bounds.size.width;
            let stroke = px(1.5);
            let color = Color::Muted.color(cx);
            window.paint_quad(quad(
                bounds,
                side / 2.,
                gpui::transparent_black(),
                stroke,
                color.opacity(0.25),
                BorderStyle::Solid,
            ));
            let radius = (side - stroke) / 2.;
            let dot = Bounds::new(
                bounds.center() - point(stroke / 2., stroke / 2.),
                size(stroke, stroke),
            );
            for index in 0..RING_ARC_DOTS {
                let phase = index as f32 * RING_ARC_STEP;
                if cx.reduce_motion() {
                    let offset = point(radius * phase.cos(), radius * phase.sin());
                    window.paint_quad(
                        fill(Bounds::new(dot.origin + offset, dot.size), color)
                            .corner_radii(stroke / 2.),
                    );
                } else {
                    window.paint_orbiting_quad(
                        fill(dot, color).corner_radii(stroke / 2.),
                        Orbit {
                            radius: point(radius, radius),
                            period: RING_PERIOD,
                            phase,
                        },
                    );
                }
            }
        },
    )
    .flex_none()
    .size(IconSize::XSmall.rems())
}

/// The byte offsets in `candidate` of the first case-insensitive occurrence of `query`.
pub(crate) fn fuzzy_match_positions(query: &str, candidate: &str) -> Option<Vec<usize>> {
    let query = query.chars().collect::<Vec<_>>();
    if query.is_empty() {
        return Some(Vec::new());
    }
    let candidate = candidate.char_indices().collect::<Vec<_>>();
    candidate
        .windows(query.len())
        .find(|window| {
            window
                .iter()
                .zip(&query)
                .all(|((_, character), wanted)| character.to_lowercase().eq(wanted.to_lowercase()))
        })
        .map(|window| window.iter().map(|(offset, _)| *offset).collect())
}

pub(crate) fn format_timestamp(time: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let duration = now.signed_duration_since(time);
    let minutes = duration.num_minutes();
    let hours = duration.num_hours();
    let days = duration.num_days();
    if minutes < 60 {
        format!("{}m", minutes.max(1))
    } else if hours < 24 {
        format!("{hours}h")
    } else if days < 7 {
        format!("{days}d")
    } else if days < 28 {
        format!("{}w", days / 7)
    } else {
        format!("{}mo", (days / 30).max(1))
    }
}

/// The payload of a drag on the sidebar's edge.
#[derive(Clone)]
pub(crate) struct DraggedAgentsSidebar;

impl Render for DraggedAgentsSidebar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
mod look_tests;
