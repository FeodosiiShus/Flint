use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use chrono::{DateTime, Utc};

use fs::Fs;

use fuzzy_nucleo::{StringMatch, StringMatchCandidate, match_strings};
use gpui::{
    Action, AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    Subscription, Task, TaskExt, WeakEntity, Window, actions, px,
};

use picker::{
    Picker, PickerDelegate, ScrollBehavior,
    highlighted_match_with_paths::{HighlightedMatch, HighlightedMatchWithPaths},
};
use project::{Worktree, git_store::Repository};
use settings::{DefaultOpenBehavior, Settings, WorktreeId};

use ui::{
    CloseButton, CloseButtonSize, ContextMenu, Divider, HighlightedLabel, KeyBinding, ListItem,
    ListItemSpacing, ListSubHeader, PopoverMenu, PopoverMenuHandle, ReadyGate, TintColor, Tooltip,
    prelude::*,
};
use util::{ResultExt, paths::PathExt};
use workspace::{
    HistoryManager, ModalView, MultiWorkspace, OpenMode, OpenOptions, OpenVisible, PathList,
    RecentWorkspace, Workspace, WorkspaceDb, WorkspaceId, notifications::DetachAndPromptErr,
    with_active_or_new_workspace,
};
use zed_actions::OpenRecent;

actions!(
    recent_projects,
    [ToggleActionsMenu, RemoveSelected, AddToWorkspace,]
);

pub const RECENT_PROJECTS_DEBUG_SELECTOR: &str = "recent_projects";

#[derive(Clone, Debug)]
pub struct RecentProjectEntry {
    pub name: SharedString,
    pub full_path: SharedString,
    pub paths: Vec<PathBuf>,
    pub workspace_id: WorkspaceId,
    pub timestamp: DateTime<Utc>,
}

#[derive(Clone, Debug)]
struct OpenFolderEntry {
    worktree_id: WorktreeId,
    name: SharedString,
    path: PathBuf,
    branch: Option<SharedString>,
    is_active: bool,
}

/// A project the current window holds, listed under IntelliJ's "Open Projects". Every
/// worktree checkout is a project of its own.
#[derive(Clone, Debug)]
pub struct OpenProjectEntry {
    workspace: WeakEntity<Workspace>,
    paths: PathList,
}

/// The projects of a window, in the order of their project tabs.
pub fn open_projects_of(multi_workspace: &MultiWorkspace, cx: &App) -> Vec<OpenProjectEntry> {
    multi_workspace
        .project_tabs(cx)
        .into_iter()
        .map(|tab| OpenProjectEntry {
            paths: PathList::new(&tab.workspace.read(cx).root_paths(cx)),
            workspace: tab.workspace.downgrade(),
        })
        .collect()
}

#[derive(Clone, Debug)]
enum ProjectPickerEntry {
    Header(SharedString),
    /// A currently open folder from the active workspace's "Current Folders" section.
    ///
    /// `index` points into `RecentProjectsDelegate::open_folders`, and `positions` stores the
    /// fuzzy-match highlight positions for rendering the folder name.
    OpenFolder {
        index: usize,
        positions: Vec<usize>,
    },
    /// A project of the current window from the "Open Projects" section.
    ///
    /// These entries come from `RecentProjectsDelegate::open_projects`, not from the
    /// recent-project database. Confirming one activates that project, while secondary confirm
    /// moves it to a new window when the window holds several projects.
    OpenProject(StringMatch),
    /// A workspace from the recent-project database's "Recent Projects" section.
    ///
    /// The match's `candidate_id` indexes into `RecentProjectsDelegate::workspaces`. Confirming
    /// one opens that recent workspace in either the current window or a new window, depending on
    /// whether the picker was invoked for new-window behavior and whether this was a primary or
    /// secondary confirm.
    RecentProject(StringMatch),
}

/// Identifies a project of the list while its rows change.
#[derive(Clone, PartialEq)]
enum ProjectIdentity {
    OpenFolder(WorktreeId),
    OpenProject(WeakEntity<Workspace>),
    RecentProject(WorkspaceId),
}

fn is_selectable_entry(entry: &ProjectPickerEntry) -> bool {
    matches!(
        entry,
        ProjectPickerEntry::OpenFolder { .. }
            | ProjectPickerEntry::OpenProject(_)
            | ProjectPickerEntry::RecentProject(_)
    )
}

pub async fn get_recent_projects(
    current_workspace_id: Option<WorkspaceId>,
    limit: Option<usize>,
    fs: Arc<dyn fs::Fs>,
    db: &WorkspaceDb,
) -> Vec<RecentProjectEntry> {
    let workspaces = db
        .recent_project_workspaces(fs.as_ref())
        .await
        .unwrap_or_default();

    let filtered: Vec<_> = workspaces
        .into_iter()
        .filter(|workspace| Some(workspace.workspace_id) != current_workspace_id)
        .collect();

    let mut all_paths: Vec<PathBuf> = filtered
        .iter()
        .flat_map(|workspace| workspace.identity_paths.paths().iter().cloned())
        .collect();
    all_paths.sort_unstable();
    all_paths.dedup();
    let path_details =
        util::disambiguate::compute_disambiguation_details(&all_paths, |path, detail| {
            project::path_suffix(path, detail)
        });
    let path_detail_map: std::collections::HashMap<PathBuf, usize> =
        all_paths.into_iter().zip(path_details).collect();

    let entries: Vec<RecentProjectEntry> = filtered
        .into_iter()
        .map(|workspace| {
            let paths: Vec<PathBuf> = workspace.paths.paths().to_vec();
            let ordered_paths: Vec<&PathBuf> = workspace.identity_paths.ordered_paths().collect();

            let name = ordered_paths
                .iter()
                .map(|p| {
                    let detail = path_detail_map.get(*p).copied().unwrap_or(0);
                    project::path_suffix(p, detail)
                })
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");

            let full_path = ordered_paths
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("\n");

            RecentProjectEntry {
                name: SharedString::from(name),
                full_path: SharedString::from(full_path),
                paths,
                workspace_id: workspace.workspace_id,
                timestamp: workspace.timestamp,
            }
        })
        .collect();

    match limit {
        Some(n) => entries.into_iter().take(n).collect(),
        None => entries,
    }
}

pub async fn delete_recent_project(workspace_id: WorkspaceId, db: &WorkspaceDb) {
    db.delete_workspace_by_id(workspace_id).await.log_err();
}

fn get_open_folders(workspace: &Workspace, cx: &App) -> Vec<OpenFolderEntry> {
    let project = workspace.project().read(cx);
    let visible_worktrees: Vec<_> = project.visible_worktrees(cx).collect();

    if visible_worktrees.len() <= 1 {
        return Vec::new();
    }

    let active_worktree_id = if let Some(repo) = project.active_repository(cx) {
        let repo = repo.read(cx);
        let repo_path = &repo.work_directory_abs_path;
        project.visible_worktrees(cx).find_map(|worktree| {
            let worktree_path = worktree.read(cx).abs_path();
            (worktree_path == *repo_path || worktree_path.starts_with(repo_path.as_ref()))
                .then(|| worktree.read(cx).id())
        })
    } else {
        project
            .visible_worktrees(cx)
            .next()
            .map(|wt| wt.read(cx).id())
    };

    let mut all_paths: Vec<PathBuf> = visible_worktrees
        .iter()
        .map(|wt| wt.read(cx).abs_path().to_path_buf())
        .collect();
    all_paths.sort_unstable();
    all_paths.dedup();
    let path_details =
        util::disambiguate::compute_disambiguation_details(&all_paths, |path, detail| {
            project::path_suffix(path, detail)
        });
    let path_detail_map: std::collections::HashMap<PathBuf, usize> =
        all_paths.into_iter().zip(path_details).collect();

    let git_store = project.git_store().read(cx);
    let repositories: Vec<_> = git_store.repositories().values().cloned().collect();

    let mut entries: Vec<OpenFolderEntry> = visible_worktrees
        .into_iter()
        .map(|worktree| {
            let worktree_ref = worktree.read(cx);
            let worktree_id = worktree_ref.id();
            let path = worktree_ref.abs_path().to_path_buf();
            let detail = path_detail_map.get(&path).copied().unwrap_or(0);
            let name = SharedString::from(project::path_suffix(&path, detail));
            let branch = get_branch_for_worktree(worktree_ref, &repositories, cx);
            let is_active = active_worktree_id == Some(worktree_id);
            OpenFolderEntry {
                worktree_id,
                name,
                path,
                branch,
                is_active,
            }
        })
        .collect();

    entries.sort_by_key(|entry| entry.name.to_lowercase());
    entries
}

fn get_branch_for_worktree(
    worktree: &Worktree,
    repositories: &[Entity<Repository>],
    cx: &App,
) -> Option<SharedString> {
    let worktree_abs_path = worktree.abs_path();
    repositories
        .iter()
        .filter(|repo| {
            let repo_path = &repo.read(cx).work_directory_abs_path;
            *repo_path == worktree_abs_path || worktree_abs_path.starts_with(repo_path.as_ref())
        })
        .max_by_key(|repo| repo.read(cx).work_directory_abs_path.as_os_str().len())
        .and_then(|repo| {
            repo.read(cx)
                .branch
                .as_ref()
                .map(|branch| SharedString::from(branch.name().to_string()))
        })
}

pub(crate) fn default_open_in_new_window(cx: &App) -> bool {
    matches!(
        workspace::WorkspaceSettings::get_global(cx).default_open_behavior,
        DefaultOpenBehavior::NewWindow
    )
}

pub fn init(cx: &mut App) {
    cx.on_action(|open_recent: &OpenRecent, cx| {
        let create_new_window = open_recent.create_new_window;

        match cx
            .active_window()
            .and_then(|w| w.downcast::<MultiWorkspace>())
        {
            Some(multi_workspace) => {
                cx.defer(move |cx| {
                    multi_workspace
                        .update(cx, |multi_workspace, window, cx| {
                            let open_projects = open_projects_of(multi_workspace, cx);

                            let workspace = multi_workspace.workspace().clone();
                            workspace.update(cx, |workspace, cx| {
                                let Some(recent_projects) =
                                    workspace.active_modal::<RecentProjects>(cx)
                                else {
                                    let focus_handle = workspace.focus_handle(cx);
                                    RecentProjects::open(
                                        workspace,
                                        create_new_window,
                                        open_projects,
                                        window,
                                        focus_handle,
                                        cx,
                                    );
                                    return;
                                };

                                recent_projects.update(cx, |recent_projects, cx| {
                                    recent_projects
                                        .picker
                                        .update(cx, |picker, cx| picker.cycle_selection(window, cx))
                                });
                            });
                        })
                        .log_err();
                });
            }
            None => {
                with_active_or_new_workspace(cx, move |workspace, window, cx| {
                    let Some(recent_projects) = workspace.active_modal::<RecentProjects>(cx) else {
                        let focus_handle = workspace.focus_handle(cx);
                        RecentProjects::open(
                            workspace,
                            create_new_window,
                            Vec::new(),
                            window,
                            focus_handle,
                            cx,
                        );
                        return;
                    };

                    recent_projects.update(cx, |recent_projects, cx| {
                        recent_projects
                            .picker
                            .update(cx, |picker, cx| picker.cycle_selection(window, cx))
                    });
                });
            }
        }
    });
}

pub struct RecentProjects {
    pub picker: Entity<Picker<RecentProjectsDelegate>>,
    gate: ReadyGate,
    _subscriptions: Vec<Subscription>,
}

impl ModalView for RecentProjects {
    fn on_before_dismiss(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> workspace::DismissDecision {
        let submenu_focused = self.picker.update(cx, |picker, cx| {
            picker.delegate.actions_menu_handle.is_focused(window, cx)
        });
        workspace::DismissDecision::Dismiss(!submenu_focused)
    }

    fn surface_ready(&self) -> bool {
        self.gate.is_revealed()
    }
}

impl RecentProjects {
    fn new(
        delegate: RecentProjectsDelegate,
        fs: Arc<dyn Fs>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let picker = cx.new(|cx| {
            Picker::list(delegate, window, cx)
                .list_measure_all()
                .initial_width(rems(42.))
                .show_scrollbar(true)
        });

        let picker_focus_handle = picker.focus_handle(cx);
        picker.update(cx, |picker, _| {
            picker.delegate.focus_handle = picker_focus_handle;
        });

        let subscriptions = vec![cx.subscribe(&picker, |_, _, _, cx| cx.emit(DismissEvent))];

        // We do not want to block the UI on a potentially lengthy call to DB, so we're gonna swap
        // out workspace locations once the future runs to completion.
        let db = WorkspaceDb::global(cx);
        cx.spawn_in(window, async move |this, cx| {
            let workspaces = db
                .recent_project_workspaces(fs.as_ref())
                .await
                .log_err()
                .unwrap_or_default();
            this.update_in(cx, move |this, window, cx| {
                this.picker.update(cx, move |picker, cx| {
                    let selected = picker.delegate.selected_project();
                    picker.delegate.set_workspaces(workspaces);
                    picker.update_matches(picker.query(cx), window, cx);
                    if let Some(selected) = selected
                        && let Some(index) = picker.delegate.index_of_project(&selected)
                    {
                        picker.set_selected_index(index, None, true, window, cx);
                    }
                });
                this.gate.reveal_when(true);
                cx.notify();
            })
            .ok();
        })
        .detach();
        Self {
            picker,
            gate: ReadyGate::new(cx),
            _subscriptions: subscriptions,
        }
    }

    pub fn open(
        workspace: &mut Workspace,
        create_new_window: Option<bool>,
        open_projects: Vec<OpenProjectEntry>,
        window: &mut Window,
        focus_handle: FocusHandle,
        cx: &mut Context<Workspace>,
    ) {
        let weak = cx.entity().downgrade();
        let open_folders = get_open_folders(workspace, cx);
        let fs = workspace.app_state().fs.clone();

        let create_new_window = create_new_window.unwrap_or_else(|| default_open_in_new_window(cx));

        workspace.toggle_modal(window, cx, |window, cx| {
            let delegate = RecentProjectsDelegate::new(
                weak,
                create_new_window,
                focus_handle,
                open_folders,
                open_projects,
            );

            Self::new(delegate, fs, window, cx)
        })
    }

    fn handle_toggle_open_menu(
        &mut self,
        _: &ToggleActionsMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picker.update(cx, |picker, cx| {
            let menu_handle = &picker.delegate.actions_menu_handle;
            if menu_handle.is_deployed() {
                menu_handle.hide(cx);
            } else {
                menu_handle.show(window, cx);
            }
        });
    }

    fn handle_remove_selected(
        &mut self,
        _: &RemoveSelected,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picker.update(cx, |picker, cx| {
            let ix = picker.delegate.selected_index;

            match picker.delegate.filtered_entries.get(ix) {
                Some(ProjectPickerEntry::OpenFolder { index, .. }) => {
                    if let Some(worktree_id) = picker
                        .delegate
                        .open_folders
                        .get(*index)
                        .map(|f| f.worktree_id)
                    {
                        RecentProjectsDelegate::remove_open_folder(picker, worktree_id, window, cx);
                    }
                }
                Some(ProjectPickerEntry::OpenProject(hit)) => {
                    let candidate_id = hit.candidate_id;
                    picker.delegate.close_open_project(candidate_id, window, cx);
                    let query = picker.query(cx);
                    picker.update_matches(query, window, cx);
                }
                Some(ProjectPickerEntry::RecentProject(_)) => {
                    picker.delegate.delete_recent_project(ix, window, cx);
                }
                _ => {}
            }
        });
    }

    fn handle_add_to_workspace(
        &mut self,
        _: &AddToWorkspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picker.update(cx, |picker, cx| {
            let ix = picker.delegate.selected_index;

            if let Some(ProjectPickerEntry::RecentProject(hit)) =
                picker.delegate.filtered_entries.get(ix)
            {
                if let Some(workspace) = picker.delegate.workspaces.get(hit.candidate_id) {
                    let paths_to_add = workspace.paths.paths().to_vec();
                    picker
                        .delegate
                        .add_paths_to_project(paths_to_add, window, cx);
                }
            }
        });
    }
}

impl EventEmitter<DismissEvent> for RecentProjects {}

impl Focusable for RecentProjects {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.picker.focus_handle(cx)
    }
}

impl Render for RecentProjects {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .debug_selector(|| RECENT_PROJECTS_DEBUG_SELECTOR.into())
            .key_context("RecentProjects")
            .on_action(cx.listener(Self::handle_toggle_open_menu))
            .on_action(cx.listener(Self::handle_remove_selected))
            .on_action(cx.listener(Self::handle_add_to_workspace))
            .child(self.picker.clone())
    }
}

pub struct RecentProjectsDelegate {
    workspace: WeakEntity<Workspace>,
    open_folders: Vec<OpenFolderEntry>,
    open_projects: Vec<OpenProjectEntry>,
    workspaces: Vec<RecentWorkspace>,
    filtered_entries: Vec<ProjectPickerEntry>,
    selected_index: usize,
    create_new_window: bool,
    snap_selection_to_first_non_header_match: bool,
    focus_handle: FocusHandle,
    actions_menu_handle: PopoverMenuHandle<ContextMenu>,
}

impl RecentProjectsDelegate {
    fn new(
        workspace: WeakEntity<Workspace>,
        create_new_window: bool,
        focus_handle: FocusHandle,
        open_folders: Vec<OpenFolderEntry>,
        open_projects: Vec<OpenProjectEntry>,
    ) -> Self {
        Self {
            workspace,
            open_folders,
            open_projects,
            workspaces: Vec::new(),
            filtered_entries: Vec::new(),
            selected_index: 0,
            create_new_window,
            snap_selection_to_first_non_header_match: true,
            focus_handle,
            actions_menu_handle: PopoverMenuHandle::default(),
        }
    }

    pub fn set_workspaces(&mut self, workspaces: Vec<RecentWorkspace>) {
        self.workspaces = workspaces;
    }

    fn project_identity(&self, entry: &ProjectPickerEntry) -> Option<ProjectIdentity> {
        match entry {
            ProjectPickerEntry::Header(_) => None,
            ProjectPickerEntry::OpenFolder { index, .. } => self
                .open_folders
                .get(*index)
                .map(|folder| ProjectIdentity::OpenFolder(folder.worktree_id)),
            ProjectPickerEntry::OpenProject(hit) => self
                .open_projects
                .get(hit.candidate_id)
                .map(|project| ProjectIdentity::OpenProject(project.workspace.clone())),
            ProjectPickerEntry::RecentProject(hit) => self
                .workspaces
                .get(hit.candidate_id)
                .map(|workspace| ProjectIdentity::RecentProject(workspace.workspace_id)),
        }
    }

    fn selected_project(&self) -> Option<ProjectIdentity> {
        self.project_identity(self.filtered_entries.get(self.selected_index)?)
    }

    fn index_of_project(&self, project: &ProjectIdentity) -> Option<usize> {
        self.filtered_entries
            .iter()
            .position(|entry| self.project_identity(entry).as_ref() == Some(project))
    }
}
impl EventEmitter<DismissEvent> for RecentProjectsDelegate {}
impl PickerDelegate for RecentProjectsDelegate {
    type ListItem = AnyElement;

    fn name() -> &'static str {
        "recent projects"
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        "Search projects…".into()
    }

    fn match_count(&self) -> usize {
        self.filtered_entries.len()
    }

    fn selected_index(&self) -> usize {
        self.selected_index
    }

    fn set_selected_index(
        &mut self,
        ix: usize,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) {
        self.selected_index = ix;
    }

    fn can_select(&self, ix: usize, _window: &mut Window, _cx: &mut Context<Picker<Self>>) -> bool {
        matches!(
            self.filtered_entries.get(ix),
            Some(
                ProjectPickerEntry::OpenFolder { .. }
                    | ProjectPickerEntry::OpenProject(_)
                    | ProjectPickerEntry::RecentProject(_)
            )
        )
    }

    fn update_matches(
        &mut self,
        query: String,
        _: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> gpui::Task<()> {
        let query = query.trim_start();
        let case = fuzzy_nucleo::Case::smart_if_uppercase_in(query);
        let is_empty_query = query.is_empty();

        let folder_matches = if self.open_folders.is_empty() {
            Vec::new()
        } else {
            let candidates: Vec<_> = self
                .open_folders
                .iter()
                .enumerate()
                .map(|(id, folder)| StringMatchCandidate::new(id, folder.name.as_ref()))
                .collect();

            match_strings(
                &candidates,
                query,
                case,
                fuzzy_nucleo::LengthPenalty::On,
                100,
            )
        };

        let open_project_candidates: Vec<_> = self
            .open_projects
            .iter()
            .enumerate()
            .map(|(id, open_project)| {
                let combined_string = open_project
                    .paths
                    .ordered_paths()
                    .map(|path| path.compact().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .concat();
                StringMatchCandidate::new(id, &combined_string)
            })
            .collect();

        let open_project_matches = match_strings(
            &open_project_candidates,
            query,
            case,
            fuzzy_nucleo::LengthPenalty::On,
            100,
        );

        // Build candidates for recent projects (not current, not sibling, not open folder)
        let recent_candidates: Vec<_> = self
            .workspaces
            .iter()
            .enumerate()
            .filter(|(_, workspace)| self.is_valid_recent_candidate(workspace, cx))
            .map(|(id, workspace)| {
                let combined_string = workspace
                    .identity_paths
                    .ordered_paths()
                    .map(|path| path.compact().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .concat();
                StringMatchCandidate::new(id, &combined_string)
            })
            .collect();

        let recent_matches = match_strings(
            &recent_candidates,
            query,
            case,
            fuzzy_nucleo::LengthPenalty::On,
            100,
        );

        let mut entries = Vec::new();

        if !self.open_folders.is_empty() {
            let matched_folders: Vec<_> = if is_empty_query {
                (0..self.open_folders.len())
                    .map(|i| (i, Vec::new()))
                    .collect()
            } else {
                folder_matches
                    .iter()
                    .map(|m| (m.candidate_id, m.positions.clone()))
                    .collect()
            };

            if !matched_folders.is_empty() {
                entries.push(ProjectPickerEntry::Header(SharedString::new_static(
                    "Current Folders",
                )));
                for (index, positions) in matched_folders {
                    entries.push(ProjectPickerEntry::OpenFolder { index, positions });
                }
            }
        }

        let has_projects_to_show = if is_empty_query {
            !open_project_candidates.is_empty()
        } else {
            !open_project_matches.is_empty()
        };

        if has_projects_to_show {
            // `project.widget.open.projects`
            entries.push(ProjectPickerEntry::Header(SharedString::new_static(
                "Open Projects",
            )));

            if is_empty_query {
                for id in 0..self.open_projects.len() {
                    entries.push(ProjectPickerEntry::OpenProject(StringMatch {
                        candidate_id: id,
                        score: 0.0,
                        positions: Vec::new(),
                        string: Default::default(),
                    }));
                }
            } else {
                for m in open_project_matches {
                    entries.push(ProjectPickerEntry::OpenProject(m));
                }
            }
        }

        let has_recent_to_show = if is_empty_query {
            !recent_candidates.is_empty()
        } else {
            !recent_matches.is_empty()
        };

        if has_recent_to_show {
            entries.push(ProjectPickerEntry::Header(SharedString::new_static(
                "Recent Projects",
            )));

            if is_empty_query {
                for (id, workspace) in self.workspaces.iter().enumerate() {
                    if self.is_valid_recent_candidate(workspace, cx) {
                        entries.push(ProjectPickerEntry::RecentProject(StringMatch {
                            candidate_id: id,
                            score: 0.0,
                            positions: Vec::new(),
                            string: Default::default(),
                        }));
                    }
                }
            } else {
                for m in recent_matches {
                    entries.push(ProjectPickerEntry::RecentProject(m));
                }
            }
        }

        self.filtered_entries = entries;

        if self.snap_selection_to_first_non_header_match {
            self.selected_index = self
                .filtered_entries
                .iter()
                .position(|e| !matches!(e, ProjectPickerEntry::Header(_)))
                .unwrap_or(0);
        }
        self.snap_selection_to_first_non_header_match = true;
        Task::ready(())
    }

    fn confirm(&mut self, secondary: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        match self.filtered_entries.get(self.selected_index) {
            Some(ProjectPickerEntry::OpenFolder { index, .. }) => {
                let Some(folder) = self.open_folders.get(*index) else {
                    return;
                };
                let worktree_id = folder.worktree_id;
                if let Some(workspace) = self.workspace.upgrade() {
                    workspace.update(cx, |workspace, cx| {
                        let git_store = workspace.project().read(cx).git_store().clone();
                        git_store.update(cx, |git_store, cx| {
                            git_store.set_active_repo_for_worktree(worktree_id, cx);
                        });
                    });
                }
                cx.emit(DismissEvent);
            }
            Some(ProjectPickerEntry::OpenProject(selected_match)) => {
                let Some(open_project) = self.open_projects.get(selected_match.candidate_id) else {
                    return;
                };

                if secondary && self.open_projects.len() >= 2 {
                    move_open_project_to_new_window(open_project.workspace.clone(), window, cx);
                    cx.emit(DismissEvent);
                    return;
                }

                if let Some(handle) = window.window_handle().downcast::<MultiWorkspace>()
                    && let Some(workspace) = open_project.workspace.upgrade()
                {
                    // The picker lives in the active workspace, which `activate` updates.
                    cx.defer(move |cx| {
                        handle
                            .update(cx, |multi_workspace, window, cx| {
                                multi_workspace.activate(workspace, None, window, cx);
                            })
                            .log_err();
                    });
                }
                cx.emit(DismissEvent);
            }
            Some(ProjectPickerEntry::RecentProject(selected_match)) => {
                let candidate_id = selected_match.candidate_id;
                self.open_recent_projects(candidate_id, secondary, window, cx);
            }
            _ => {}
        }
    }

    fn dismissed(&mut self, _window: &mut Window, _: &mut Context<Picker<Self>>) {}

    fn no_matches_text(&self, _window: &mut Window, _cx: &mut App) -> Option<SharedString> {
        let text = if self.workspaces.is_empty() && self.open_folders.is_empty() {
            SharedString::new_static("Recently opened projects will show up here")
        } else {
            SharedString::new_static("No matches")
        };
        Some(text)
    }

    fn render_match(
        &self,
        ix: usize,
        selected: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        match self.filtered_entries.get(ix)? {
            ProjectPickerEntry::Header(title) => Some(
                v_flex()
                    .w_full()
                    .gap_1()
                    .when(ix > 0, |this| this.mt_1().child(Divider::horizontal()))
                    .child(ListSubHeader::new(title.clone()).inset(true))
                    .into_any_element(),
            ),
            ProjectPickerEntry::OpenFolder { index, positions } => {
                let folder = self.open_folders.get(*index)?;
                let name = folder.name.clone();
                let path = folder.path.compact();
                let branch = folder.branch.clone();
                let is_active = folder.is_active;
                let worktree_id = folder.worktree_id;
                let positions = positions.clone();

                let secondary_actions = h_flex()
                    .gap_1()
                    .child(
                        CloseButton::new(
                            ("remove-folder", worktree_id.to_usize()),
                            CloseButtonSize::Inline,
                        )
                        .tooltip({
                            let focus_handle = self.focus_handle.clone();
                            move |_, cx| {
                                Tooltip::for_action_in(
                                    "Remove Folder from Project",
                                    &RemoveSelected,
                                    &focus_handle,
                                    cx,
                                )
                            }
                        })
                        .on_click(cx.listener(
                            move |picker, _, window, cx| {
                                RecentProjectsDelegate::remove_open_folder(
                                    picker,
                                    worktree_id,
                                    window,
                                    cx,
                                );
                            },
                        )),
                    )
                    .into_any_element();

                Some(
                    ListItem::new(ix)
                        .toggle_state(selected)
                        .inset(true)
                        .spacing(ListItemSpacing::Sparse)
                        .child(
                            h_flex()
                                .id("open_folder_item")
                                .w_full()
                                .min_w_0()
                                .gap_2p5()
                                .child(
                                    v_flex()
                                        .min_w_0()
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .child(HighlightedLabel::new(
                                                    name.to_string(),
                                                    positions,
                                                ))
                                                .when_some(branch, |this, branch| {
                                                    this.child(
                                                        Label::new(branch)
                                                            .color(Color::Muted)
                                                            .truncate(),
                                                    )
                                                })
                                                .when(is_active, |this| {
                                                    this.child(
                                                        Icon::new(IconName::Check)
                                                            .size(IconSize::Small)
                                                            .color(Color::Accent),
                                                    )
                                                }),
                                        )
                                        .child(
                                            Label::new(path.to_string_lossy().to_string())
                                                .size(LabelSize::Small)
                                                .color(Color::Muted),
                                        ),
                                ),
                        )
                        .end_slot(secondary_actions)
                        .show_end_slot_on_hover()
                        .into_any_element(),
                )
            }
            ProjectPickerEntry::OpenProject(hit) => {
                let open_project = self.open_projects.get(hit.candidate_id)?;
                let is_active = self.is_active_open_project(open_project);
                let paths = &open_project.paths;
                let ordered_paths: Vec<_> = paths
                    .ordered_paths()
                    .map(|p| p.compact().to_string_lossy().to_string())
                    .collect();
                let tooltip_path: SharedString = ordered_paths.join("\n").into();

                let mut path_start_offset = 0;
                let (match_labels, path_highlights): (Vec<_>, Vec<_>) = paths
                    .ordered_paths()
                    .map(|p| p.compact())
                    .map(|path| {
                        let highlighted_text =
                            highlights_for_path(path.as_ref(), &hit.positions, path_start_offset);
                        path_start_offset += highlighted_text.1.text.len();
                        highlighted_text
                    })
                    .unzip();

                let highlighted_match = HighlightedMatchWithPaths {
                    prefix: None,
                    match_label: HighlightedMatch::join(match_labels.into_iter().flatten(), ", "),
                    paths: path_highlights,
                    active: is_active,
                };

                let project_workspace = open_project.workspace.clone();
                let candidate_id = hit.candidate_id;
                let has_several_projects = self.open_projects.len() >= 2;
                let secondary_actions = h_flex()
                    .gap_0p5()
                    .when(has_several_projects, |this| {
                        this.child(
                            IconButton::new("move_to_new_window", IconName::ArrowUpRight)
                                .icon_size(IconSize::Small)
                                .tooltip({
                                    let focus_handle = self.focus_handle.clone();
                                    move |_, cx| {
                                        Tooltip::for_action_in(
                                            "Open in New Window",
                                            &menu::SecondaryConfirm,
                                            &focus_handle,
                                            cx,
                                        )
                                    }
                                })
                                .on_click({
                                    cx.listener(move |_picker, _, window, cx| {
                                        cx.stop_propagation();
                                        window.prevent_default();
                                        move_open_project_to_new_window(
                                            project_workspace.clone(),
                                            window,
                                            cx,
                                        );
                                        cx.emit(DismissEvent);
                                    })
                                }),
                        )
                    })
                    .child(
                        CloseButton::new("remove_open_project", CloseButtonSize::Inline)
                            .tooltip({
                                let focus_handle = self.focus_handle.clone();
                                move |_, cx| {
                                    // `action.CloseProject.text`
                                    Tooltip::for_action_in(
                                        "Close Project",
                                        &RemoveSelected,
                                        &focus_handle,
                                        cx,
                                    )
                                }
                            })
                            .on_click({
                                cx.listener(move |picker, _, window, cx| {
                                    cx.stop_propagation();
                                    window.prevent_default();
                                    picker.delegate.close_open_project(candidate_id, window, cx);
                                    let query = picker.query(cx);
                                    picker.update_matches(query, window, cx);
                                })
                            }),
                    )
                    .into_any_element();

                Some(
                    ListItem::new(ix)
                        .inset(true)
                        .toggle_state(selected)
                        .spacing(ListItemSpacing::Sparse)
                        .child(
                            h_flex()
                                .id("open_project_info_container")
                                .w_full()
                                .min_w_0()
                                .gap_2p5()
                                .child(highlighted_match.render(window, cx))
                                .tooltip(Tooltip::text(tooltip_path)),
                        )
                        .end_slot(secondary_actions)
                        .show_end_slot_on_hover()
                        .into_any_element(),
                )
            }
            ProjectPickerEntry::RecentProject(hit) => {
                let workspace = self.workspaces.get(hit.candidate_id)?;
                let raw_paths = &workspace.paths;
                let identity_paths = &workspace.identity_paths;
                let paths_to_add = raw_paths.paths().to_vec();
                let ordered_paths: Vec<_> = identity_paths
                    .ordered_paths()
                    .map(|p| p.compact().to_string_lossy().to_string())
                    .collect();
                let tooltip_path: SharedString = ordered_paths.join("\n").into();

                let mut path_start_offset = 0;
                let (match_labels, paths): (Vec<_>, Vec<_>) = identity_paths
                    .ordered_paths()
                    .map(|p| p.compact())
                    .map(|path| {
                        let highlighted_text =
                            highlights_for_path(path.as_ref(), &hit.positions, path_start_offset);
                        path_start_offset += highlighted_text.1.text.len();
                        highlighted_text
                    })
                    .unzip();

                let tooltip_title = if paths.len() > 1 {
                    "Add Folders to this Project"
                } else {
                    "Add Folder to this Project"
                };

                let highlighted_match = HighlightedMatchWithPaths {
                    prefix: None,
                    match_label: HighlightedMatch::join(match_labels.into_iter().flatten(), ", "),
                    paths,
                    active: false,
                };

                let focus_handle = self.focus_handle.clone();
                let secondary_confirm_tooltip = if self.create_new_window {
                    "Open Project in This Window"
                } else {
                    "Open Project in New Window"
                };
                let primary_confirm_tooltip = if self.create_new_window {
                    "Open Project in New Window"
                } else {
                    "Open Project in This Window"
                };
                let secondary_confirm_icon = if self.create_new_window {
                    IconName::ThisWindow
                } else {
                    IconName::ArrowUpRight
                };

                let secondary_actions = h_flex()
                    .gap_px()
                    .child(
                        IconButton::new("add_to_workspace", IconName::FolderInclude)
                            .icon_size(IconSize::Small)
                            .tooltip({
                                let focus_handle = self.focus_handle.clone();
                                move |_, cx| {
                                    Tooltip::with_meta_in(
                                        tooltip_title,
                                        Some(&AddToWorkspace),
                                        "As a multi-root folder",
                                        &focus_handle,
                                        cx,
                                    )
                                }
                            })
                            .on_click({
                                cx.listener(move |picker, _event, window, cx| {
                                    cx.stop_propagation();
                                    window.prevent_default();
                                    picker.delegate.add_paths_to_project(
                                        paths_to_add.clone(),
                                        window,
                                        cx,
                                    );
                                })
                            }),
                    )
                    .child(
                        IconButton::new("alternate_open", secondary_confirm_icon)
                            .icon_size(IconSize::Small)
                            .tooltip({
                                move |_, cx| {
                                    Tooltip::for_action_in(
                                        secondary_confirm_tooltip,
                                        &menu::SecondaryConfirm,
                                        &focus_handle,
                                        cx,
                                    )
                                }
                            })
                            .on_click(cx.listener(move |this, _event, window, cx| {
                                cx.stop_propagation();
                                window.prevent_default();
                                this.delegate.set_selected_index(ix, window, cx);
                                this.delegate.confirm(true, window, cx);
                            })),
                    )
                    .child(
                        CloseButton::new("delete", CloseButtonSize::Inline)
                            .tooltip({
                                let focus_handle = self.focus_handle.clone();
                                move |_, cx| {
                                    Tooltip::for_action_in(
                                        "Remove from Recent Projects",
                                        &RemoveSelected,
                                        &focus_handle,
                                        cx,
                                    )
                                }
                            })
                            .on_click(cx.listener(move |this, _event, window, cx| {
                                cx.stop_propagation();
                                window.prevent_default();
                                this.delegate.delete_recent_project(ix, window, cx)
                            })),
                    )
                    .into_any_element();

                Some(
                    ListItem::new(ix)
                        .toggle_state(selected)
                        .inset(true)
                        .spacing(ListItemSpacing::Sparse)
                        .child(
                            h_flex()
                                .id("project_info_container")
                                .w_full()
                                .min_w_0()
                                .gap_2p5()
                                .flex_grow_1()
                                .child(highlighted_match.render(window, cx))
                                .tooltip(move |_, cx| {
                                    Tooltip::with_meta(
                                        primary_confirm_tooltip,
                                        None,
                                        tooltip_path.clone(),
                                        cx,
                                    )
                                }),
                        )
                        .end_slot(secondary_actions)
                        .show_end_slot_on_hover()
                        .into_any_element(),
                )
            }
        }
    }

    fn render_footer(&self, _: &mut Window, cx: &mut Context<Picker<Self>>) -> Option<AnyElement> {
        let focus_handle = self.focus_handle.clone();

        let is_already_open_entry = matches!(
            self.filtered_entries.get(self.selected_index),
            Some(ProjectPickerEntry::OpenFolder { .. } | ProjectPickerEntry::OpenProject(_))
        );

        let show_move_to_new_window = match self.filtered_entries.get(self.selected_index) {
            Some(ProjectPickerEntry::OpenProject(hit)) => {
                self.open_projects.len() >= 2 && self.open_projects.get(hit.candidate_id).is_some()
            }
            _ => false,
        };

        let selected_entry = self.filtered_entries.get(self.selected_index);

        let is_current_workspace_entry =
            if let Some(ProjectPickerEntry::OpenProject(hit)) = selected_entry {
                self.open_projects
                    .get(hit.candidate_id)
                    .is_some_and(|open_project| self.is_active_open_project(open_project))
            } else {
                false
            };

        let secondary_footer_actions: Option<AnyElement> = match selected_entry {
            Some(ProjectPickerEntry::OpenFolder { .. }) => Some(
                Button::new("remove_selected", "Remove Folder")
                    .key_binding(KeyBinding::for_action_in(
                        &RemoveSelected,
                        &focus_handle,
                        cx,
                    ))
                    .on_click(|_, window, cx| {
                        window.dispatch_action(RemoveSelected.boxed_clone(), cx)
                    })
                    .into_any_element(),
            ),
            Some(ProjectPickerEntry::OpenProject(_)) if !is_current_workspace_entry => Some(
                Button::new("remove_selected", "Close Project")
                    .key_binding(KeyBinding::for_action_in(
                        &RemoveSelected,
                        &focus_handle,
                        cx,
                    ))
                    .on_click(|_, window, cx| {
                        window.dispatch_action(RemoveSelected.boxed_clone(), cx)
                    })
                    .into_any_element(),
            ),
            Some(ProjectPickerEntry::RecentProject(_)) => Some(
                Button::new("delete_recent", "Remove")
                    .key_binding(KeyBinding::for_action_in(
                        &RemoveSelected,
                        &focus_handle,
                        cx,
                    ))
                    .on_click(|_, window, cx| {
                        window.dispatch_action(RemoveSelected.boxed_clone(), cx)
                    })
                    .into_any_element(),
            ),
            _ => None,
        };

        Some(
            h_flex()
                .flex_1()
                .p_1p5()
                .gap_1()
                .justify_end()
                .border_t_1()
                .border_color(cx.theme().colors().border_variant)
                .when_some(secondary_footer_actions, |this, actions| {
                    this.child(actions)
                })
                .map(|this| {
                    if is_already_open_entry {
                        this.when(show_move_to_new_window, |this| {
                            this.child({
                                let open_projects = self.open_projects.clone();
                                let selected_index = self.selected_index;
                                let filtered_entries = self.filtered_entries.clone();
                                Button::new("move_to_new_window", "New Window")
                                    .key_binding(KeyBinding::for_action_in(
                                        &menu::SecondaryConfirm,
                                        &focus_handle,
                                        cx,
                                    ))
                                    .on_click(move |_, window, cx| {
                                        let open_project =
                                            match filtered_entries.get(selected_index) {
                                                Some(ProjectPickerEntry::OpenProject(hit)) => {
                                                    open_projects.get(hit.candidate_id).cloned()
                                                }
                                                _ => None,
                                            };
                                        if let Some(open_project) = open_project {
                                            move_open_project_to_new_window(
                                                open_project.workspace,
                                                window,
                                                cx,
                                            );
                                        }
                                    })
                            })
                        })
                        .child(
                            Button::new("activate", "Activate")
                                .key_binding(KeyBinding::for_action_in(
                                    &menu::Confirm,
                                    &focus_handle,
                                    cx,
                                ))
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(menu::Confirm.boxed_clone(), cx)
                                }),
                        )
                    } else if self.create_new_window {
                        this.child(
                            Button::new("open_here", "This Window")
                                .key_binding(KeyBinding::for_action_in(
                                    &menu::SecondaryConfirm,
                                    &focus_handle,
                                    cx,
                                ))
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(menu::SecondaryConfirm.boxed_clone(), cx)
                                }),
                        )
                        .child(
                            Button::new("open_new_window", "Open")
                                .key_binding(KeyBinding::for_action_in(
                                    &menu::Confirm,
                                    &focus_handle,
                                    cx,
                                ))
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(menu::Confirm.boxed_clone(), cx)
                                }),
                        )
                    } else {
                        this.child(
                            Button::new("open_new_window", "New Window")
                                .key_binding(KeyBinding::for_action_in(
                                    &menu::SecondaryConfirm,
                                    &focus_handle,
                                    cx,
                                ))
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(menu::SecondaryConfirm.boxed_clone(), cx)
                                }),
                        )
                        .child(
                            Button::new("open_here", "Open")
                                .key_binding(KeyBinding::for_action_in(
                                    &menu::Confirm,
                                    &focus_handle,
                                    cx,
                                ))
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(menu::Confirm.boxed_clone(), cx)
                                }),
                        )
                    }
                })
                .child(Divider::vertical())
                .child(
                    PopoverMenu::new("actions-menu-popover")
                        .with_handle(self.actions_menu_handle.clone())
                        .anchor(gpui::Anchor::BottomRight)
                        .offset(gpui::Point {
                            x: px(0.0),
                            y: px(-2.0),
                        })
                        .trigger(
                            Button::new("actions-trigger", "Actions")
                                .selected_style(ButtonStyle::Tinted(TintColor::Accent))
                                .key_binding(KeyBinding::for_action_in(
                                    &ToggleActionsMenu,
                                    &focus_handle,
                                    cx,
                                )),
                        )
                        .menu({
                            let focus_handle = focus_handle.clone();
                            let workspace_handle = self.workspace.clone();
                            let create_new_window = self.create_new_window;
                            let open_action = workspace::Open {
                                create_new_window: Some(create_new_window),
                            };
                            let show_add_to_workspace = match selected_entry {
                                Some(ProjectPickerEntry::RecentProject(hit)) => {
                                    self.workspaces.get(hit.candidate_id).is_some()
                                }
                                _ => false,
                            };

                            move |window, cx| {
                                Some(ContextMenu::build(window, cx, {
                                    let focus_handle = focus_handle.clone();
                                    let workspace_handle = workspace_handle.clone();
                                    let open_action = open_action.clone();
                                    move |menu, _, _| {
                                        menu.context(focus_handle)
                                            .when(show_add_to_workspace, |menu| {
                                                menu.action(
                                                    "Add Folder to this Project",
                                                    AddToWorkspace.boxed_clone(),
                                                )
                                                .separator()
                                            })
                                            .entry(
                                                "Open Local Folders",
                                                Some(open_action.boxed_clone()),
                                                {
                                                    let workspace_handle = workspace_handle.clone();
                                                    move |window, cx| {
                                                        open_local_project(
                                                            workspace_handle.clone(),
                                                            create_new_window,
                                                            window,
                                                            cx,
                                                        );
                                                    }
                                                },
                                            )
                                    }
                                }))
                            }
                        }),
                )
                .into_any(),
        )
    }
}

// Compute the highlighted text for the name and path
pub(crate) fn highlights_for_path(
    path: &Path,
    match_positions: &[usize],
    path_start_offset: usize,
) -> (Option<HighlightedMatch>, HighlightedMatch) {
    let path_string = path.to_string_lossy();
    let path_text = path_string.to_string();
    let path_byte_len = path_text.len();
    // Get the subset of match highlight positions that line up with the given path.
    // Also adjusts them to start at the path start
    let path_positions = match_positions
        .iter()
        .copied()
        .skip_while(|position| *position < path_start_offset)
        .take_while(|position| *position < path_start_offset + path_byte_len)
        .map(|position| position - path_start_offset)
        .collect::<Vec<_>>();

    // Again subset the highlight positions to just those that line up with the file_name
    // again adjusted to the start of the file_name
    let file_name_text_and_positions = path.file_name().map(|file_name| {
        let file_name_text = file_name.to_string_lossy().into_owned();
        let file_name_start_byte = path_byte_len - file_name_text.len();
        let highlight_positions = path_positions
            .iter()
            .copied()
            .skip_while(|position| *position < file_name_start_byte)
            .take_while(|position| *position < file_name_start_byte + file_name_text.len())
            .map(|position| position - file_name_start_byte)
            .collect::<Vec<_>>();
        HighlightedMatch {
            text: file_name_text,
            highlight_positions,
            color: Color::Default,
        }
    });

    (
        file_name_text_and_positions,
        HighlightedMatch {
            text: path_text,
            highlight_positions: path_positions,
            color: Color::Default,
        },
    )
}

fn move_open_project_to_new_window(
    workspace: WeakEntity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(handle) = window.window_handle().downcast::<MultiWorkspace>()
        && let Some(workspace) = workspace.upgrade()
    {
        cx.defer(move |cx| {
            handle
                .update(cx, |multi_workspace, window, cx| {
                    multi_workspace
                        .move_workspace_to_new_window(&workspace, window, cx)
                        .detach_and_log_err(cx);
                })
                .log_err();
        });
    }
}

fn open_local_project(
    workspace: WeakEntity<Workspace>,
    create_new_window: bool,
    window: &mut Window,
    cx: &mut App,
) {
    use gpui::PathPromptOptions;
    use project::DirectoryLister;

    let Some(workspace) = workspace.upgrade() else {
        return;
    };

    let paths = workspace.update(cx, |workspace, cx| {
        workspace.prompt_for_open_path(
            PathPromptOptions {
                files: true,
                directories: true,
                multiple: true,
                prompt: None,
            },
            DirectoryLister::Local(
                workspace.project().clone(),
                workspace.app_state().fs.clone(),
            ),
            window,
            cx,
        )
    });

    let multi_workspace_handle = window.window_handle().downcast::<MultiWorkspace>();
    window
        .spawn(cx, async move |cx| {
            let Some(paths) = paths.await.log_err().flatten() else {
                return;
            };
            if !create_new_window {
                if let Some(handle) = multi_workspace_handle {
                    if let Some(task) = handle
                        .update(cx, |multi_workspace, window, cx| {
                            multi_workspace.open_project(paths, OpenMode::Activate, window, cx)
                        })
                        .log_err()
                    {
                        task.await.log_err();
                    }
                    return;
                }
            }
            if let Some(task) = workspace
                .update_in(cx, |workspace, window, cx| {
                    workspace.open_workspace_for_paths(OpenMode::NewWindow, paths, window, cx)
                })
                .log_err()
            {
                task.await.log_err();
            }
        })
        .detach();
}

impl RecentProjectsDelegate {
    fn open_recent_projects(
        &mut self,
        candidate_id: usize,
        secondary: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let Some(candidate_workspace) = self.workspaces.get(candidate_id) else {
            return;
        };

        let replace_current_window = self.create_new_window == secondary;
        let candidate_workspace_id = candidate_workspace.workspace_id;
        let candidate_workspace_paths = candidate_workspace.paths.clone();

        workspace.update(cx, |workspace, cx| {
            if workspace.database_id() == Some(candidate_workspace_id) {
                return;
            }
            let paths = candidate_workspace_paths.paths().to_vec();
            if replace_current_window {
                if let Some(handle) = window.window_handle().downcast::<MultiWorkspace>() {
                    cx.defer(move |cx| {
                        if let Some(task) = handle
                            .update(cx, |multi_workspace, window, cx| {
                                multi_workspace.open_project(paths, OpenMode::Activate, window, cx)
                            })
                            .log_err()
                        {
                            task.detach_and_log_err(cx);
                        }
                    });
                }
            } else {
                workspace
                    .open_workspace_for_paths(OpenMode::NewWindow, paths, window, cx)
                    .detach_and_prompt_err("Failed to open project", window, cx, |_, _, _| None);
            }
        });
        cx.emit(DismissEvent);
    }

    fn add_paths_to_project(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let open_paths_task = workspace.update(cx, |workspace, cx| {
            workspace.open_paths(
                paths,
                OpenOptions {
                    visible: Some(OpenVisible::All),
                    ..Default::default()
                },
                None,
                window,
                cx,
            )
        });
        cx.spawn_in(window, async move |picker, cx| {
            let _result = open_paths_task.await;
            picker
                .update_in(cx, |picker, window, cx| {
                    let Some(workspace) = picker.delegate.workspace.upgrade() else {
                        return;
                    };
                    picker.delegate.open_folders = get_open_folders(workspace.read(cx), cx);
                    let query = picker.query(cx);
                    picker.update_matches(query, window, cx);
                })
                .ok();
        })
        .detach();
    }

    /// Returns the new selection index after the entry at `deleted_index`
    /// is removed.
    ///
    /// - Prefers the nearest entry matching `prefer_section` so the user
    ///   stays in the same section they were navigating.
    /// - Falls back to any other selectable entry so the picker doesn't
    ///   land on a header.
    fn replacement_index_after_deletion(
        &self,
        deleted_index: usize,
        prefer_previous: bool,
        prefer_section: fn(&ProjectPickerEntry) -> bool,
    ) -> Option<usize> {
        let replacement_index = |matches_entry: fn(&ProjectPickerEntry) -> bool| {
            let next_index = self
                .filtered_entries
                .iter()
                .enumerate()
                .skip(deleted_index)
                .find_map(|(index, entry)| matches_entry(entry).then_some(index));
            let previous_index = self
                .filtered_entries
                .iter()
                .enumerate()
                .take(deleted_index.min(self.filtered_entries.len()))
                .rev()
                .find_map(|(index, entry)| matches_entry(entry).then_some(index));

            if prefer_previous {
                previous_index.or(next_index)
            } else {
                next_index.or(previous_index)
            }
        };

        replacement_index(prefer_section).or_else(|| replacement_index(is_selectable_entry))
    }

    fn update_picker_after_recent_project_deletion(
        picker: &mut Picker<Self>,
        deleted_index: usize,
        workspaces: Vec<RecentWorkspace>,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        let prefer_previous = picker.is_scrolled_to_end() == Some(true);
        picker.delegate.set_workspaces(workspaces);
        picker.delegate.snap_selection_to_first_non_header_match = false;
        picker.update_matches_with_options(
            picker.query(cx),
            ScrollBehavior::PreserveOffset,
            window,
            cx,
        );
        if let Some(replacement_index) = picker.delegate.replacement_index_after_deletion(
            deleted_index,
            prefer_previous,
            |entry| matches!(entry, ProjectPickerEntry::RecentProject(_)),
        ) {
            picker.set_selected_index(replacement_index, None, false, window, cx);
        }
    }

    fn delete_recent_project(
        &self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        if let Some(ProjectPickerEntry::RecentProject(selected_match)) =
            self.filtered_entries.get(ix)
        {
            let Some(recent_workspace) = self.workspaces.get(selected_match.candidate_id).cloned()
            else {
                return;
            };
            let fs = self
                .workspace
                .upgrade()
                .map(|ws| ws.read(cx).app_state().fs.clone());
            let db = WorkspaceDb::global(cx);
            cx.spawn_in(window, async move |this, cx| {
                let Some(fs) = fs else { return };
                let deleted_workspace_ids = db
                    .delete_recent_workspace_group(&recent_workspace)
                    .await
                    .log_err()
                    .unwrap_or_default();
                let workspaces = db
                    .recent_project_workspaces(fs.as_ref())
                    .await
                    .unwrap_or_default();
                this.update_in(cx, move |picker, window, cx| {
                    Self::update_picker_after_recent_project_deletion(
                        picker, ix, workspaces, window, cx,
                    );
                    // After deleting a project, we want to update the history manager to reflect the change.
                    // But we do not emit a update event when user opens a project, because it's handled in `workspace::load_workspace`.
                    if let Some(history_manager) = HistoryManager::global(cx) {
                        history_manager.update(cx, |this, cx| {
                            for workspace_id in &deleted_workspace_ids {
                                this.delete_history(*workspace_id, cx);
                            }
                        });
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    fn remove_open_folder(
        picker: &mut Picker<Self>,
        worktree_id: WorktreeId,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        let Some(workspace) = picker.delegate.workspace.upgrade() else {
            return;
        };

        workspace.update(cx, |workspace, cx| {
            let project = workspace.project().clone();
            project.update(cx, |project, cx| {
                project.remove_worktree(worktree_id, cx);
            });
        });

        let weak_workspace = workspace.downgrade();
        let paths = PathList::new(&workspace.read(cx).root_paths(cx));
        if let Some(open_project) = picker
            .delegate
            .open_projects
            .iter_mut()
            .find(|open_project| open_project.workspace == weak_workspace)
        {
            open_project.paths = paths;
        }

        picker.delegate.open_folders = get_open_folders(workspace.read(cx), cx);
        let query = picker.query(cx);
        picker.update_matches(query, window, cx);
    }

    fn close_open_project(
        &mut self,
        candidate_id: usize,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        if candidate_id >= self.open_projects.len() {
            return;
        }
        let open_project = self.open_projects.remove(candidate_id);
        if let Some(handle) = window.window_handle().downcast::<MultiWorkspace>()
            && let Some(workspace) = open_project.workspace.upgrade()
        {
            cx.defer(move |cx| {
                handle
                    .update(cx, |multi_workspace, window, cx| {
                        multi_workspace
                            .close_workspace(&workspace, window, cx)
                            .detach_and_log_err(cx);
                    })
                    .log_err();
            });
        }
    }

    fn is_current_workspace(
        &self,
        workspace_id: WorkspaceId,
        cx: &mut Context<Picker<Self>>,
    ) -> bool {
        if let Some(workspace) = self.workspace.upgrade() {
            let workspace = workspace.read(cx);
            if Some(workspace_id) == workspace.database_id() {
                return true;
            }
        }

        false
    }

    fn is_active_open_project(&self, open_project: &OpenProjectEntry) -> bool {
        open_project.workspace == self.workspace
    }

    fn is_open_in_this_window(&self, workspace: &RecentWorkspace) -> bool {
        self.open_projects
            .iter()
            .any(|open_project| open_project.paths == workspace.paths)
    }

    fn is_open_folder(&self, workspace: &RecentWorkspace) -> bool {
        if self.open_folders.is_empty() {
            return false;
        }

        workspace.paths.paths().iter().any(|workspace_path| {
            self.open_folders
                .iter()
                .any(|open_folder| workspace_path == &open_folder.path)
        })
    }

    fn is_valid_recent_candidate(
        &self,
        workspace: &RecentWorkspace,
        cx: &mut Context<Picker<Self>>,
    ) -> bool {
        !self.is_current_workspace(workspace.workspace_id, cx)
            && !self.is_open_in_this_window(workspace)
            && !self.is_open_folder(workspace)
    }
}

#[cfg(test)]
mod recent_projects_extra_tests;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::{TestAppContext, UpdateGlobal, VisualTestContext};

    use serde_json::json;
    use settings::SettingsStore;
    use util::path;
    use workspace::{AppState, PathList, SerializedWorkspaceLocation, open_paths};

    use super::*;

    // Test picker for the empty query:
    //
    //   [0] Header("Current Folders")
    //   [1] OpenFolder(0)
    //   [2] OpenFolder(1)
    //   [3] Header("Open Projects")
    //   [4] OpenProject(0)
    //   [5] OpenProject(1)
    //   [6] Header("Recent Projects")
    //   [7..=26] RecentProject(0..=19)
    //
    const RECENT_PROJECT_COUNT: usize = 20;
    const FIRST_RECENT_PROJECT: usize = 7;
    const LAST_RECENT_PROJECT: usize = FIRST_RECENT_PROJECT + RECENT_PROJECT_COUNT - 1;

    fn open_folder(index: usize) -> OpenFolderEntry {
        OpenFolderEntry {
            worktree_id: WorktreeId::from_usize(index),
            name: format!("project-folder-{index}").into(),
            path: PathBuf::from(format!("/current/project-folder-{index}")),
            branch: None,
            is_active: false,
        }
    }

    fn open_project(index: usize) -> OpenProjectEntry {
        OpenProjectEntry {
            workspace: WeakEntity::new_invalid(),
            paths: PathList::new(&[PathBuf::from(format!("/this-window/project-{index}"))]),
        }
    }

    fn recent_workspace(index: usize) -> RecentWorkspace {
        let paths = PathList::new(&[PathBuf::from(format!("/recent/project-{index:02}"))]);
        RecentWorkspace {
            workspace_id: WorkspaceId::from_i64(index as i64),
            location: SerializedWorkspaceLocation::Local,
            paths: paths.clone(),
            identity_paths: paths,
            timestamp: Utc::now(),
        }
    }

    fn recent_workspaces() -> Vec<RecentWorkspace> {
        (0..RECENT_PROJECT_COUNT).map(recent_workspace).collect()
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn build_picker(
        cx: &mut TestAppContext,
    ) -> (
        Entity<Picker<RecentProjectsDelegate>>,
        &mut VisualTestContext,
    ) {
        init_test(cx);
        let (picker, cx) = cx.add_window_view(|window, cx| {
            let mut delegate = RecentProjectsDelegate::new(
                WeakEntity::new_invalid(),
                false,
                cx.focus_handle(),
                vec![open_folder(0), open_folder(1)],
                vec![open_project(0), open_project(1)],
            );
            delegate.set_workspaces(recent_workspaces());
            Picker::list(delegate, window, cx)
                .list_measure_all()
                .show_scrollbar(true)
                .max_height(Rems::from_pixels(px(240.0), window))
        });
        draw(cx);
        (picker, cx)
    }

    fn scroll_to_and_select(
        picker: &Entity<Picker<RecentProjectsDelegate>>,
        cx: &mut VisualTestContext,
        index: usize,
    ) -> usize {
        picker.update_in(cx, |picker, window, cx| {
            picker.set_selected_index(index, None, true, window, cx);
        });
        draw(cx);
        picker.update(cx, |picker, _| picker.logical_scroll_top_index())
    }

    fn delete_recent_project_in_picker(
        picker: &Entity<Picker<RecentProjectsDelegate>>,
        cx: &mut VisualTestContext,
        index: usize,
    ) {
        picker.update_in(cx, |picker, window, cx| {
            let Some(ProjectPickerEntry::RecentProject(hit)) =
                picker.delegate.filtered_entries.get(index)
            else {
                panic!("expected entry at {index} to be a recent project");
            };
            let mut workspaces = picker.delegate.workspaces.clone();
            workspaces.remove(hit.candidate_id);
            RecentProjectsDelegate::update_picker_after_recent_project_deletion(
                picker, index, workspaces, window, cx,
            );
        });
    }

    #[track_caller]
    fn assert_scroll_top_is(
        picker: &Entity<Picker<RecentProjectsDelegate>>,
        cx: &mut VisualTestContext,
        expected: usize,
        phase: &str,
    ) {
        picker.update(cx, |picker, _| {
            assert_eq!(
                picker.logical_scroll_top_index(),
                expected,
                "scroll top should remain at {expected} ({phase})"
            );
            assert_selected_entry_is_recent_project(picker);
        });
    }

    #[track_caller]
    fn assert_pinned_to_bottom(
        picker: &Entity<Picker<RecentProjectsDelegate>>,
        cx: &mut VisualTestContext,
        phase: &str,
    ) {
        picker.update(cx, |picker, _| {
            assert_eq!(
                picker.is_scrolled_to_end(),
                Some(true),
                "picker should remain pinned to the bottom ({phase})"
            );
            assert!(
                picker.logical_scroll_top_index() > 0,
                "picker should not jump to the top while pinned to the bottom ({phase})"
            );
            assert_selected_entry_is_recent_project(picker);
        });
    }

    #[track_caller]
    fn assert_selected_entry_is_recent_project(picker: &Picker<RecentProjectsDelegate>) {
        assert!(matches!(
            picker
                .delegate
                .filtered_entries
                .get(picker.delegate.selected_index),
            Some(ProjectPickerEntry::RecentProject(_))
        ));
    }

    #[gpui::test]
    fn deleting_top_recent_project_preserves_scroll_position(cx: &mut TestAppContext) {
        let target = FIRST_RECENT_PROJECT;
        let (picker, cx) = build_picker(cx);
        // From the bottom of the list, selecting the first recent project scrolls up to it, so
        // it is the top row whatever the height of a row.
        scroll_to_and_select(&picker, cx, LAST_RECENT_PROJECT);
        let scroll_top = scroll_to_and_select(&picker, cx, target);
        assert!(
            scroll_top > 0,
            "test should start scrolled away from the top"
        );

        delete_recent_project_in_picker(&picker, cx, target);
        assert_scroll_top_is(&picker, cx, scroll_top, "after delete");

        // The picker re-runs layout on the next frame; the scroll position
        // must still be preserved after that redraw.
        draw(cx);
        assert_scroll_top_is(&picker, cx, scroll_top, "after redraw");
    }

    #[gpui::test]
    fn deleting_middle_recent_project_preserves_scroll_position(cx: &mut TestAppContext) {
        let target = FIRST_RECENT_PROJECT + RECENT_PROJECT_COUNT / 2;
        let (picker, cx) = build_picker(cx);
        let scroll_top = scroll_to_and_select(&picker, cx, target);
        assert!(
            scroll_top > 0,
            "test should start scrolled away from the top"
        );

        delete_recent_project_in_picker(&picker, cx, target);
        assert_scroll_top_is(&picker, cx, scroll_top, "after delete");

        draw(cx);
        assert_scroll_top_is(&picker, cx, scroll_top, "after redraw");
    }

    #[gpui::test]
    fn deleting_last_recent_project_preserves_scroll_position(cx: &mut TestAppContext) {
        let target = LAST_RECENT_PROJECT;
        let (picker, cx) = build_picker(cx);
        scroll_to_and_select(&picker, cx, target);

        picker.update(cx, |picker, _| {
            assert_eq!(
                picker.is_scrolled_to_end(),
                Some(true),
                "selecting the last entry should leave the picker pinned to the bottom"
            );
        });

        delete_recent_project_in_picker(&picker, cx, target);
        assert_pinned_to_bottom(&picker, cx, "after delete");

        draw(cx);
        assert_pinned_to_bottom(&picker, cx, "after redraw");
    }

    #[gpui::test]
    async fn test_open_local_project_reuses_multi_workspace_window(cx: &mut TestAppContext) {
        let app_state = init_test(cx);

        // Disable system path prompts so the injected mock is used.
        cx.update(|cx| {
            SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.workspace.use_system_path_prompts = Some(false);
                });
            });
        });

        app_state
            .fs
            .as_fake()
            .insert_tree(
                path!("/initial-project"),
                json!({ "src": { "main.rs": "" } }),
            )
            .await;
        app_state
            .fs
            .as_fake()
            .insert_tree(path!("/new-project"), json!({ "lib": { "mod.rs": "" } }))
            .await;

        cx.update(|cx| {
            open_paths(
                &[PathBuf::from(path!("/initial-project"))],
                app_state.clone(),
                workspace::OpenOptions::default(),
                cx,
            )
        })
        .await
        .unwrap();

        let initial_window_count = cx.update(|cx| cx.windows().len());
        assert_eq!(initial_window_count, 1);

        let multi_workspace = cx.update(|cx| cx.windows()[0].downcast::<MultiWorkspace>().unwrap());
        cx.run_until_parked();

        let workspace = multi_workspace
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();

        // Set up the prompt mock to return the new project path.
        workspace.update(cx, |workspace, _cx| {
            workspace.set_prompt_for_open_path(Box::new(|_, _, _, _| {
                let (tx, rx) = futures::channel::oneshot::channel();
                tx.send(Some(vec![PathBuf::from(path!("/new-project"))]))
                    .ok();
                rx
            }));
        });

        // Call open_local_project with create_new_window: false.
        let weak_workspace = workspace.downgrade();
        multi_workspace
            .update(cx, |_, window, cx| {
                open_local_project(weak_workspace, false, window, cx);
            })
            .unwrap();

        cx.run_until_parked();

        // Should NOT have opened a new window.
        let final_window_count = cx.update(|cx| cx.windows().len());
        assert_eq!(
            final_window_count, initial_window_count,
            "open_local_project with create_new_window=false should reuse the current multi-workspace window"
        );
    }

    #[gpui::test]
    async fn test_open_local_project_new_window_creates_new_window(cx: &mut TestAppContext) {
        let app_state = init_test(cx);

        // Disable system path prompts so the injected mock is used.
        cx.update(|cx| {
            SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.workspace.use_system_path_prompts = Some(false);
                });
            });
        });

        app_state
            .fs
            .as_fake()
            .insert_tree(
                path!("/initial-project"),
                json!({ "src": { "main.rs": "" } }),
            )
            .await;
        app_state
            .fs
            .as_fake()
            .insert_tree(path!("/new-project"), json!({ "lib": { "mod.rs": "" } }))
            .await;

        cx.update(|cx| {
            open_paths(
                &[PathBuf::from(path!("/initial-project"))],
                app_state.clone(),
                workspace::OpenOptions::default(),
                cx,
            )
        })
        .await
        .unwrap();

        let initial_window_count = cx.update(|cx| cx.windows().len());
        assert_eq!(initial_window_count, 1);

        let multi_workspace = cx.update(|cx| cx.windows()[0].downcast::<MultiWorkspace>().unwrap());
        cx.run_until_parked();

        let workspace = multi_workspace
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();

        // Set up the prompt mock to return the new project path.
        workspace.update(cx, |workspace, _cx| {
            workspace.set_prompt_for_open_path(Box::new(|_, _, _, _| {
                let (tx, rx) = futures::channel::oneshot::channel();
                tx.send(Some(vec![PathBuf::from(path!("/new-project"))]))
                    .ok();
                rx
            }));
        });

        // Call open_local_project with create_new_window: true.
        let weak_workspace = workspace.downgrade();
        multi_workspace
            .update(cx, |_, window, cx| {
                open_local_project(weak_workspace, true, window, cx);
            })
            .unwrap();

        cx.run_until_parked();

        // Should have opened a new window.
        let final_window_count = cx.update(|cx| cx.windows().len());
        assert_eq!(
            final_window_count,
            initial_window_count + 1,
            "open_local_project with create_new_window=true should open a new window"
        );
    }

    fn init_test(cx: &mut TestAppContext) -> Arc<AppState> {
        cx.update(|cx| {
            let state = AppState::test(cx);
            crate::init(cx);
            editor::init(cx);
            state
        })
    }

    #[gpui::test]
    async fn test_remove_open_folder_updates_its_open_project_entry(cx: &mut TestAppContext) {
        // Regression test: removing a folder from the active project while the
        // picker is open must update its "Open Projects" entry so it no longer
        // lists the removed folder.
        let app_state = init_test(cx);
        app_state
            .fs
            .as_fake()
            .insert_tree(path!("/a"), json!({ "1.txt": "" }))
            .await;
        app_state
            .fs
            .as_fake()
            .insert_tree(path!("/b"), json!({ "2.txt": "" }))
            .await;

        cx.update(|cx| {
            open_paths(
                &[PathBuf::from(path!("/a")), PathBuf::from(path!("/b"))],
                app_state,
                workspace::OpenOptions::default(),
                cx,
            )
        })
        .await
        .unwrap();
        cx.run_until_parked();

        let mw = cx.update(|cx| cx.windows()[0].downcast::<MultiWorkspace>().unwrap());
        let (workspace, open_projects, fh) = mw
            .read_with(cx, |mw, cx| {
                let ws = mw.workspace().clone();
                (
                    ws.clone(),
                    open_projects_of(mw, cx),
                    ws.read(cx).focus_handle(cx),
                )
            })
            .unwrap();

        assert_eq!(
            open_projects
                .first()
                .map(|open_project| open_project.paths.paths().len()),
            Some(2),
            "the open project should span both folders before removal"
        );

        let recent_projects: Entity<RecentProjects> = cx.update(|cx| {
            let window = cx.windows()[0];
            window
                .update(cx, |_, window, cx| {
                    workspace.update(cx, |workspace, cx| {
                        RecentProjects::open(workspace, Some(false), open_projects, window, fh, cx);
                        workspace.active_modal::<RecentProjects>(cx)
                    })
                })
                .unwrap()
                .expect("the recent projects modal should open")
        });
        cx.run_until_parked();

        let picker: Entity<Picker<RecentProjectsDelegate>> = cx.update(|cx| {
            let window = cx.windows()[0];
            window
                .update(cx, |_, _window, cx| recent_projects.read(cx).picker.clone())
                .unwrap()
        });
        cx.run_until_parked();

        let a_worktree_id = workspace
            .read_with(cx, |workspace, cx| {
                workspace
                    .project()
                    .read(cx)
                    .visible_worktrees(cx)
                    .find(|wt| wt.read(cx).abs_path().ends_with("a"))
                    .map(|wt| wt.read(cx).id())
            })
            .expect("a worktree should exist");

        cx.update(|cx| {
            let window = cx.windows()[0];
            window
                .update(cx, |_, window, cx| {
                    picker.update(cx, |picker, cx| {
                        RecentProjectsDelegate::remove_open_folder(
                            picker,
                            a_worktree_id,
                            window,
                            cx,
                        );
                    });
                })
                .unwrap();
        });
        cx.run_until_parked();

        let projects_after =
            picker.read_with(cx, |picker, _| picker.delegate.open_projects.clone());
        assert!(
            !projects_after.iter().any(|open_project| open_project
                .paths
                .paths()
                .iter()
                .any(|path| path.ends_with("a"))),
            "the removed folder should no longer appear in any Open Projects entry, got {projects_after:?}"
        );
    }

    #[gpui::test]
    async fn test_open_projects_lists_every_project_of_the_window_and_activates_one(
        cx: &mut TestAppContext,
    ) {
        let app_state = init_test(cx);
        app_state
            .fs
            .as_fake()
            .insert_tree(path!("/first"), json!({ "1.txt": "" }))
            .await;
        app_state
            .fs
            .as_fake()
            .insert_tree(path!("/second"), json!({ "2.txt": "" }))
            .await;

        for path in [path!("/first"), path!("/second")] {
            cx.update(|cx| {
                open_paths(
                    &[PathBuf::from(path)],
                    app_state.clone(),
                    workspace::OpenOptions::default(),
                    cx,
                )
            })
            .await
            .unwrap();
            cx.run_until_parked();
        }
        assert_eq!(
            cx.update(|cx| cx.windows().len()),
            1,
            "both projects open in the same window"
        );

        let mw = cx.update(|cx| cx.windows()[0].downcast::<MultiWorkspace>().unwrap());
        let (first_workspace, second_workspace) = mw
            .read_with(cx, |mw, _| {
                let workspaces: Vec<_> = mw.workspaces().cloned().collect();
                (workspaces[0].clone(), workspaces[1].clone())
            })
            .unwrap();
        let (open_projects, fh) = mw
            .read_with(cx, |mw, cx| {
                (
                    open_projects_of(mw, cx),
                    second_workspace.read(cx).focus_handle(cx),
                )
            })
            .unwrap();

        let recent_projects: Entity<RecentProjects> = mw
            .update(cx, |_, window, cx| {
                second_workspace.update(cx, |workspace, cx| {
                    RecentProjects::open(workspace, Some(false), open_projects, window, fh, cx);
                    workspace.active_modal::<RecentProjects>(cx)
                })
            })
            .unwrap()
            .expect("the recent projects modal should open");
        cx.run_until_parked();
        let picker = mw
            .update(cx, |_, _, cx| recent_projects.read(cx).picker.clone())
            .unwrap();

        let first_project_index = picker.read_with(cx, |picker, _| {
            let entries = &picker.delegate.filtered_entries;
            assert!(
                matches!(
                    entries.first(),
                    Some(ProjectPickerEntry::Header(title)) if title == "Open Projects"
                ),
                "the window's projects come first, under IntelliJ's Open Projects"
            );
            let open_projects: Vec<_> = entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| match entry {
                    ProjectPickerEntry::OpenProject(hit) => Some((index, hit.candidate_id)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                open_projects.len(),
                2,
                "every project of the window is listed"
            );
            let first_workspace = first_workspace.downgrade();
            open_projects
                .into_iter()
                .find(|(_, candidate_id)| {
                    picker.delegate.open_projects[*candidate_id].workspace == first_workspace
                })
                .map(|(index, _)| index)
                .expect("the first project is listed")
        });

        mw.update(cx, |_, window, cx| {
            picker.update(cx, |picker, cx| {
                picker
                    .delegate
                    .set_selected_index(first_project_index, window, cx);
                picker.delegate.confirm(false, window, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();

        mw.read_with(cx, |mw, _| {
            assert_eq!(
                mw.workspace(),
                &first_workspace,
                "choosing an open project switches to it"
            );
            assert_eq!(mw.workspaces().count(), 2);
        })
        .unwrap();
    }

    async fn open_two_projects_and_the_picker<'a>(
        cx: &'a mut TestAppContext,
    ) -> (
        Entity<MultiWorkspace>,
        Entity<RecentProjects>,
        &'a mut VisualTestContext,
    ) {
        let app_state = init_test(cx);
        cx.update(|cx| {
            cx.bind_keys([
                gpui::KeyBinding::new("down", menu::SelectNext, None),
                gpui::KeyBinding::new("enter", menu::Confirm, None),
            ])
        });
        for path in [path!("/first"), path!("/second"), path!("/closed")] {
            app_state
                .fs
                .as_fake()
                .insert_tree(path, json!({ "1.txt": "" }))
                .await;
            cx.update(|cx| {
                open_paths(
                    &[PathBuf::from(path)],
                    app_state.clone(),
                    workspace::OpenOptions::default(),
                    cx,
                )
            })
            .await
            .unwrap();
            // Until the project is saved, so that it is a recent one once it is closed.
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
        }

        let window = cx.update(|cx| cx.windows()[0].downcast::<MultiWorkspace>().unwrap());
        let multi_workspace = window.root(cx).unwrap();
        let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
        multi_workspace.update_in(cx, |multi_workspace, window, cx| {
            let workspaces: Vec<_> = multi_workspace.workspaces().cloned().collect();
            multi_workspace.activate(workspaces[0].clone(), None, window, cx);
            multi_workspace
                .close_workspace(&workspaces[2], window, cx)
                .detach_and_log_err(cx);
        });
        cx.run_until_parked();

        let recent_projects = multi_workspace.update_in(cx, |multi_workspace, window, cx| {
            let open_projects = open_projects_of(multi_workspace, cx);
            multi_workspace.workspace().update(cx, |workspace, cx| {
                let focus_handle = workspace.focus_handle(cx);
                RecentProjects::open(
                    workspace,
                    Some(false),
                    open_projects,
                    window,
                    focus_handle,
                    cx,
                );
                workspace.active_modal::<RecentProjects>(cx).unwrap()
            })
        });
        (multi_workspace, recent_projects, cx)
    }

    #[gpui::test]
    async fn a_project_selected_while_the_list_loads_stays_selected(cx: &mut TestAppContext) {
        let (multi_workspace, recent_projects, cx) = open_two_projects_and_the_picker(cx).await;
        let selected_project = |cx: &mut VisualTestContext| {
            recent_projects.read_with(cx, |recent_projects, cx| {
                let delegate = &recent_projects.picker.read(cx).delegate;
                match delegate.filtered_entries.get(delegate.selected_index) {
                    Some(ProjectPickerEntry::OpenProject(hit)) => hit.candidate_id,
                    entry => panic!("an open project is selected, not {entry:?}"),
                }
            })
        };
        assert_eq!(selected_project(cx), 0);

        // `simulate_keystrokes` would let the list finish loading first.
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.dispatch_keystroke(gpui::Keystroke::parse("down").unwrap(), cx);
        });
        assert_eq!(selected_project(cx), 1);

        cx.run_until_parked();
        assert_eq!(
            selected_project(cx),
            1,
            "loading the list moved the selection"
        );

        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        multi_workspace.read_with(cx, |multi_workspace, _| {
            assert_eq!(
                Some(multi_workspace.workspace()),
                multi_workspace.workspaces().nth(1),
                "Enter opens the project that was selected"
            );
        });
    }

    #[gpui::test]
    async fn the_dialog_has_its_final_size_in_the_first_frame_that_shows_it(
        cx: &mut TestAppContext,
    ) {
        let (_multi_workspace, recent_projects, cx) = open_two_projects_and_the_picker(cx).await;
        let shown_height = |cx: &mut VisualTestContext| {
            draw(cx);
            let dialog = cx
                .debug_bounds(RECENT_PROJECTS_DEBUG_SELECTOR)
                .expect("the dialog is laid out");
            cx.update(|window, _| {
                let center = dialog.scale(window.scale_factor()).center();
                window
                    .painted_backdrops()
                    .iter()
                    .any(|backdrop| backdrop.opacity > 0. && backdrop.bounds.contains(&center))
            })
            .then_some(dialog.size.height)
        };

        let mut film = vec![shown_height(cx)];
        while cx.executor().tick() {
            film.push(shown_height(cx));
        }
        assert!(
            recent_projects.read_with(cx, |recent_projects, cx| {
                recent_projects
                    .picker
                    .read(cx)
                    .delegate
                    .filtered_entries
                    .iter()
                    .any(|entry| matches!(entry, ProjectPickerEntry::RecentProject(_)))
            }),
            "the closed project arrived in the list"
        );
        let last = film.last().copied().flatten().expect("the dialog is shown");
        assert!(
            film.iter().flatten().all(|height| *height == last),
            "the dialog changes its size after it appears: {film:?}"
        );
    }
}
