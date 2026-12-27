#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 3395 lines")
)]
use std::path::{Path, PathBuf};
use std::sync::Arc;

use collections::{HashMap, HashSet};
use fs::Fs;
use fuzzy::StringMatchCandidate;
use git::repository::Worktree as GitWorktree;
use gpui::{
    Action, AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, Modifiers, ModifiersChangedEvent, ParentElement, PromptLevel,
    Render, SharedString, Styled, Subscription, Task, TaskExt, WeakEntity, Window, actions,
};
use picker::{Picker, PickerDelegate, PickerEditorPosition};
use project::{Project, git_store::RepositoryEvent, repo_identity_path_if_local};
use ui::{
    Button, CloseButton, CloseButtonSize, CommonAnimationExt as _, Divider, HighlightedLabel,
    IconButton, KeyBinding, ListItem, ListItemSpacing, ListSubHeader, Tooltip, prelude::*,
};
use util::{ResultExt as _, paths::PathExt};
use workspace::{ModalView, MultiWorkspace, RemovalIntent, Workspace, dock::DockPosition};

use crate::notifications::show_error_toast;
use crate::worktree_dialog::{BranchMode, NewWorktreePrefill};
use crate::worktree_service::{DefaultBranch, WorktreeCreateTarget, worktree_create_targets};
use zed_actions::{
    CreateWorktree, NewWorktreeBranchTarget, OpenWorktreeInNewWindow, SwitchWorktree,
};

actions!(
    worktree_picker,
    [
        /// Deletes the selected git worktree.
        DeleteWorktree,
        /// Force deletes the selected git worktree.
        ForceDeleteWorktree
    ]
);

pub struct WorktreePicker {
    picker: Entity<Picker<WorktreePickerDelegate>>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl WorktreePicker {
    pub fn new(
        project: Entity<Project>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focused_dock = workspace
            .upgrade()
            .and_then(|workspace| workspace.read(cx).focused_dock_position(window, cx));
        Self::new_inner(project, workspace, focused_dock, false, window, cx)
    }

    pub fn new_modal(
        project: Entity<Project>,
        workspace: WeakEntity<Workspace>,
        focused_dock: Option<DockPosition>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_inner(project, workspace, focused_dock, true, window, cx)
    }

    fn new_inner(
        project: Entity<Project>,
        workspace: WeakEntity<Workspace>,
        focused_dock: Option<DockPosition>,
        show_footer: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let project_ref = project.read(cx);

        let active_worktree_paths: HashSet<PathBuf> = project_ref
            .visible_worktrees(cx)
            .map(|wt| wt.read(cx).abs_path().to_path_buf())
            .collect();

        let project_worktree_paths = active_worktree_paths.clone();

        let has_multiple_repositories = project_ref.repositories(cx).len() > 1;
        let repository = project_ref.active_repository(cx);
        let repository_identity_path = repository.as_ref().and_then(|repository| {
            let repository = repository.read(cx);
            repo_identity_path_if_local(&repository.common_dir_abs_path, repository.path_style)
                .map(Path::to_path_buf)
        });

        let current_branch_name = repository.as_ref().and_then(|repo| {
            repo.read(cx)
                .branch
                .as_ref()
                .map(|branch| branch.name().to_string())
        });

        let all_worktrees_request = repository
            .clone()
            .map(|repository| repository.update(cx, |repository, _| repository.worktrees()));

        let default_branch_request = repository.clone().map(|repository| {
            repository.update(cx, |repository, _| repository.default_branch(true))
        });

        let branches_request = repository
            .clone()
            .map(|repository| repository.update(cx, |repository, _| repository.branches()));

        let initial_matches = vec![WorktreeEntry::CreateFromCurrentBranch];

        let delegate = WorktreePickerDelegate {
            matches: initial_matches,
            all_worktrees: Vec::new(),
            repository_identity_path,
            project_worktree_paths,
            selected_index: 0,
            project,
            workspace,
            focused_dock,
            current_branch_name,
            default_branch: None,
            has_multiple_repositories,
            focus_handle: cx.focus_handle(),
            show_footer,
            modifiers: Modifiers::default(),
            active_worktree_paths,
            hovered_delete_index: None,
            deleting_worktree_paths: HashSet::default(),
            resolved_paths: HashMap::default(),
        };
        let fs = delegate.project.read(cx).fs().clone();

        let picker = cx.new(|cx| {
            Picker::list(delegate, window, cx)
                .list_measure_all()
                .show_scrollbar(true)
                .embedded()
        });

        let picker_focus_handle = picker.focus_handle(cx);
        picker.update(cx, |picker, _| {
            picker.delegate.focus_handle = picker_focus_handle;
        });

        let mut subscriptions = Vec::new();

        {
            let picker_handle = picker.downgrade();
            cx.spawn_in(window, async move |_this, cx| {
                let all_worktrees: Vec<_> = match all_worktrees_request {
                    Some(req) => match req.await {
                        Ok(Ok(worktrees)) => {
                            worktrees.into_iter().filter(|wt| !wt.is_bare).collect()
                        }
                        Ok(Err(err)) => {
                            log::warn!("WorktreePicker: git worktree list failed: {err}");
                            return anyhow::Ok(());
                        }
                        Err(_) => {
                            log::warn!("WorktreePicker: worktree request was cancelled");
                            return anyhow::Ok(());
                        }
                    },
                    None => Vec::new(),
                };

                let default_branch = match default_branch_request {
                    Some(req) => req.await.ok().and_then(Result::ok).flatten(),
                    None => None,
                };

                let branches = match branches_request {
                    Some(req) => req
                        .await
                        .ok()
                        .and_then(|result| result.log_err())
                        .map(|scan| scan.branches)
                        .unwrap_or_default(),
                    None => Vec::new(),
                };

                let project_paths = picker_handle.update_in(cx, |picker, window, cx| {
                    picker.delegate.refresh_project_worktree_paths(window, cx);
                    picker.delegate.project_worktree_paths.clone()
                })?;
                let resolved_paths = cx
                    .background_spawn(resolve_symlinked_paths(fs, project_paths))
                    .await;

                picker_handle.update_in(cx, |picker, window, cx| {
                    picker.delegate.all_worktrees = all_worktrees;
                    picker.delegate.default_branch =
                        default_branch.and_then(|name| DefaultBranch::resolve(&name, &branches));
                    picker.delegate.resolved_paths = resolved_paths;
                    picker.delegate.refresh_project_worktree_paths(window, cx);
                    picker.refresh(window, cx);
                })?;

                anyhow::Ok(())
            })
            .detach_and_log_err(cx);
        }

        if let Some(repo) = &repository {
            let picker_entity = picker.downgrade();
            subscriptions.push(cx.subscribe_in(
                repo,
                window,
                move |_this, repo, event: &RepositoryEvent, window, cx| {
                    if matches!(event, RepositoryEvent::GitWorktreeListChanged) {
                        let worktrees_request = repo.update(cx, |repo, _| repo.worktrees());
                        let picker = picker_entity.clone();
                        cx.spawn_in(window, async move |_, cx| {
                            let all_worktrees: Vec<_> = worktrees_request
                                .await??
                                .into_iter()
                                .filter(|wt| !wt.is_bare)
                                .collect();
                            picker.update_in(cx, |picker, window, cx| {
                                picker.delegate.all_worktrees = all_worktrees;
                                picker.delegate.refresh_project_worktree_paths(window, cx);
                                picker.refresh(window, cx);
                            })?;
                            anyhow::Ok(())
                        })
                        .detach_and_log_err(cx);
                    }
                },
            ));
        }

        subscriptions.push(cx.subscribe(&picker, |_, _, _, cx| {
            cx.emit(DismissEvent);
        }));

        Self {
            focus_handle: picker.focus_handle(cx),
            picker,
            _subscriptions: subscriptions,
        }
    }

    fn handle_modifiers_changed(
        &mut self,
        ev: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picker.update(cx, |picker, cx| {
            picker.delegate.modifiers = ev.modifiers;
            cx.notify();
        });
    }
}

impl Focusable for WorktreePicker {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ModalView for WorktreePicker {}
impl EventEmitter<DismissEvent> for WorktreePicker {}

impl Render for WorktreePicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .key_context("WorktreePicker")
            .popup_surface(cx)
            .child(self.picker.clone())
            .on_modifiers_changed(cx.listener(Self::handle_modifiers_changed))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| {
                cx.emit(DismissEvent);
            }))
            .on_action(cx.listener(|this, _: &DeleteWorktree, window, cx| {
                this.picker.update(cx, |picker, cx| {
                    let ix = picker.delegate.selected_index;
                    picker.delegate.delete_worktree(ix, false, window, cx);
                });
            }))
            .on_action(cx.listener(|this, _: &ForceDeleteWorktree, window, cx| {
                this.picker.update(cx, |picker, cx| {
                    let ix = picker.delegate.selected_index;
                    picker.delegate.delete_worktree(ix, true, window, cx);
                });
            }))
    }
}

#[derive(Clone, Debug, PartialEq)]
enum WorktreeEntry {
    CreateFromCurrentBranch,
    CreateFromDefaultBranch {
        default_branch: DefaultBranch,
    },
    Separator,
    SectionHeader(SharedString),
    Worktree {
        worktree: GitWorktree,
        positions: Vec<usize>,
    },
    CreateNamed {
        name: String,
        from_branch: Option<DefaultBranch>,
        disabled_reason: Option<String>,
    },
}

struct WorktreePickerDelegate {
    matches: Vec<WorktreeEntry>,
    all_worktrees: Vec<GitWorktree>,
    repository_identity_path: Option<PathBuf>,
    project_worktree_paths: HashSet<PathBuf>,
    active_worktree_paths: HashSet<PathBuf>,
    selected_index: usize,
    project: Entity<Project>,
    workspace: WeakEntity<Workspace>,
    focused_dock: Option<DockPosition>,
    current_branch_name: Option<String>,
    default_branch: Option<DefaultBranch>,
    has_multiple_repositories: bool,
    focus_handle: FocusHandle,
    show_footer: bool,
    modifiers: Modifiers,
    hovered_delete_index: Option<usize>,
    deleting_worktree_paths: HashSet<PathBuf>,
    resolved_paths: HashMap<PathBuf, PathBuf>,
}

async fn resolve_symlinked_paths(
    fs: Arc<dyn Fs>,
    paths: HashSet<PathBuf>,
) -> HashMap<PathBuf, PathBuf> {
    let mut resolved_paths = HashMap::default();
    for path in paths {
        if let Some(resolved) = fs.canonicalize(&path).await.log_err()
            && resolved != path
        {
            resolved_paths.insert(path, resolved);
        }
    }
    resolved_paths
}

fn worktree_name_anchor<'a>(
    worktrees: &'a [GitWorktree],
    repository_identity_path: Option<&'a Path>,
) -> Option<&'a Path> {
    worktrees
        .iter()
        .find(|worktree| worktree.is_main)
        .map(|worktree| worktree.path.as_path())
        .or(repository_identity_path)
}

fn remove_worktree_command(path: &Path, force: bool) -> String {
    if force {
        format!("worktree remove --force {}", path.display())
    } else {
        format!("worktree remove {}", path.display())
    }
}

struct WorktreeRemoveForceDeletePrompt {
    required_error_substrings: &'static [&'static str],
    message: fn(&str) -> String,
}

impl WorktreeRemoveForceDeletePrompt {
    fn matches(&self, normalized_error_message: &str) -> bool {
        self.required_error_substrings
            .iter()
            .all(|substring| normalized_error_message.contains(substring))
    }
}

const WORKTREE_REMOVE_FORCE_DELETE_PROMPTS: &[WorktreeRemoveForceDeletePrompt] =
    &[WorktreeRemoveForceDeletePrompt {
        required_error_substrings: &[
            "contains modified or untracked files",
            "use --force to delete it",
        ],
        message: dirty_worktree_force_delete_prompt,
    }];

fn dirty_worktree_force_delete_prompt(display_name: &str) -> String {
    format!("Worktree \"{display_name}\" contains modified or untracked files. Force delete it?")
}

fn force_delete_prompt_for_worktree_remove_error(
    error: &anyhow::Error,
    display_name: &str,
) -> Option<String> {
    let normalized_error_message = error.to_string().to_lowercase();
    WORKTREE_REMOVE_FORCE_DELETE_PROMPTS
        .iter()
        .find(|prompt| prompt.matches(&normalized_error_message))
        .map(|prompt| (prompt.message)(display_name))
}

/// The picker names a worktree after the query, with spaces turned into dashes.
fn worktree_name_from_query(query: &str) -> String {
    query.replace(' ', "-")
}

/// Why the query cannot name a new worktree, if it cannot.
fn create_named_disabled_reason(
    name: &str,
    has_multiple_repositories: bool,
    worktrees: &[GitWorktree],
    name_anchor: Option<&Path>,
) -> Option<String> {
    if has_multiple_repositories {
        return Some(
            "Cannot create a named worktree in a project with multiple repositories".into(),
        );
    }
    // The name becomes folders below the worktree directory; `.` and `..` would put the worktree
    // somewhere else.
    if name
        .split(['/', '\\'])
        .any(|component| component == "." || component == "..")
    {
        return Some("A worktree name cannot contain . or .. folders".into());
    }
    if worktrees
        .iter()
        .any(|worktree| worktree.directory_name(name_anchor) == name)
    {
        return Some("A worktree with this name already exists".into());
    }
    None
}

/// The rows without a query: the create entries, then the worktrees by name, those open in this
/// window grouped first when there are several.
fn unfiltered_entries(
    mut entries: Vec<WorktreeEntry>,
    worktrees: Vec<GitWorktree>,
    project_paths: &HashSet<PathBuf>,
    name_anchor: Option<&Path>,
) -> Vec<WorktreeEntry> {
    if worktrees.is_empty() {
        return entries;
    }
    let sort_by_name = |left: &GitWorktree, right: &GitWorktree| {
        left.directory_name(name_anchor)
            .cmp(&right.directory_name(name_anchor))
    };
    let (mut open_here, mut others): (Vec<_>, Vec<_>) = worktrees
        .into_iter()
        .partition(|worktree| project_paths.contains(&worktree.path));
    open_here.sort_by(sort_by_name);
    others.sort_by(sort_by_name);
    let worktree_entry = |worktree| WorktreeEntry::Worktree {
        worktree,
        positions: Vec::new(),
    };

    entries.push(WorktreeEntry::Separator);
    if open_here.len() > 1 {
        entries.push(WorktreeEntry::SectionHeader(SharedString::new_static(
            "This Window",
        )));
        entries.extend(open_here.into_iter().map(worktree_entry));
        if !others.is_empty() {
            entries.push(WorktreeEntry::Separator);
        }
        entries.extend(others.into_iter().map(worktree_entry));
    } else {
        entries.extend(open_here.into_iter().chain(others).map(worktree_entry));
    }
    entries
}

/// The rows for a query: the matching worktrees, then the entry creating one named after it,
/// from the default branch when there is one.
fn filtered_entries(
    matched_worktrees: Vec<(GitWorktree, Vec<usize>)>,
    name: String,
    default_branch: Option<DefaultBranch>,
    disabled_reason: Option<String>,
) -> Vec<WorktreeEntry> {
    let mut entries: Vec<WorktreeEntry> = matched_worktrees
        .into_iter()
        .map(|(worktree, positions)| WorktreeEntry::Worktree {
            worktree,
            positions,
        })
        .collect();
    if !entries.is_empty() {
        entries.push(WorktreeEntry::Separator);
    }
    entries.push(WorktreeEntry::CreateNamed {
        name,
        from_branch: default_branch,
        disabled_reason,
    });
    entries
}

/// While filtering, the first matching worktree is selected, else the create entry.
fn selected_index_while_filtering(entries: &[WorktreeEntry]) -> usize {
    entries
        .iter()
        .position(|entry| matches!(entry, WorktreeEntry::Worktree { .. }))
        .or_else(|| {
            entries
                .iter()
                .position(|entry| matches!(entry, WorktreeEntry::CreateNamed { .. }))
        })
        .unwrap_or(0)
}

/// What the New Worktree dialog starts with for a create entry, or `None` for an entry that
/// does not create a worktree or cannot right now.
fn dialog_prefill_for(
    entry: &WorktreeEntry,
    current_branch: Option<&str>,
) -> Option<NewWorktreePrefill> {
    let current_branch = || current_branch.unwrap_or("HEAD").to_string();
    let (branch_name, git_ref) = match entry {
        WorktreeEntry::CreateFromCurrentBranch => (None, Some(current_branch())),
        WorktreeEntry::CreateFromDefaultBranch { default_branch } => {
            (None, Some(default_branch.display_name()))
        }
        WorktreeEntry::CreateNamed {
            name,
            from_branch,
            disabled_reason: None,
        } => (
            Some(name.clone()),
            Some(
                from_branch
                    .as_ref()
                    .map(DefaultBranch::display_name)
                    .unwrap_or_else(current_branch),
            ),
        ),
        WorktreeEntry::CreateNamed {
            disabled_reason: Some(_),
            ..
        }
        | WorktreeEntry::Separator
        | WorktreeEntry::SectionHeader(_)
        | WorktreeEntry::Worktree { .. } => return None,
    };
    Some(NewWorktreePrefill {
        repository: None,
        mode: Some(BranchMode::New),
        branch_name,
        git_ref,
    })
}

/// The main worktree and the worktrees open in this window cannot be deleted from the picker.
fn can_delete_worktree(worktree: &GitWorktree, project_paths: &HashSet<PathBuf>) -> bool {
    !worktree.is_main && !project_paths.contains(&worktree.path)
}

struct DeleteWorktreeTooltip {
    picker: WeakEntity<Picker<WorktreePickerDelegate>>,
    focus_handle: FocusHandle,
    delete_index: usize,
    _subscription: Subscription,
}

impl DeleteWorktreeTooltip {
    fn new(
        picker: Entity<Picker<WorktreePickerDelegate>>,
        focus_handle: FocusHandle,
        delete_index: usize,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(&picker, |_, _, cx| cx.notify());
        Self {
            picker: picker.downgrade(),
            focus_handle,
            delete_index,
            _subscription: subscription,
        }
    }
}

impl Render for DeleteWorktreeTooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let force_delete = self
            .picker
            .read_with(cx, |picker, _| {
                picker
                    .delegate
                    .is_force_delete_hovering_index(self.delete_index)
            })
            .unwrap_or(false);

        if force_delete {
            Tooltip::for_action_in(
                "Force Delete Worktree",
                &ForceDeleteWorktree,
                &self.focus_handle,
                cx,
            )
            .into_any_element()
        } else {
            Tooltip::with_meta_in(
                "Delete Worktree",
                Some(&DeleteWorktree),
                concat!("Hold ", ui::alt_key_name!(), " to force delete"),
                &self.focus_handle,
                cx,
            )
            .into_any_element()
        }
    }
}

impl WorktreePickerDelegate {
    /// What the New Worktree dialog starts with for a create entry, or `None` for an entry that
    /// does not create a worktree or cannot right now.
    fn dialog_prefill(&self, entry: &WorktreeEntry) -> Option<NewWorktreePrefill> {
        dialog_prefill_for(entry, self.current_branch_name.as_deref())
    }

    fn worktree_name_anchor(&self) -> Option<&Path> {
        worktree_name_anchor(
            &self.all_worktrees,
            self.repository_identity_path.as_deref(),
        )
    }

    fn build_fixed_entries(&self) -> Vec<WorktreeEntry> {
        worktree_create_targets(
            self.has_multiple_repositories,
            self.default_branch.clone(),
            self.current_branch_name.as_deref(),
        )
        .into_iter()
        .map(|target| match target {
            WorktreeCreateTarget::CurrentBranch => WorktreeEntry::CreateFromCurrentBranch,
            WorktreeCreateTarget::DefaultBranch(default_branch) => {
                WorktreeEntry::CreateFromDefaultBranch { default_branch }
            }
        })
        .collect()
    }

    fn all_repo_worktrees(&self) -> &[GitWorktree] {
        &self.all_worktrees
    }

    fn creation_blocked_reason(&self, cx: &App) -> Option<SharedString> {
        let project = self.project.read(cx);
        if project.is_via_collab() {
            Some(SharedString::new_static(
                "Worktree creation is not supported in collaborative projects",
            ))
        } else if project.repositories(cx).is_empty() {
            Some(SharedString::new_static(
                "Requires a Git repository in the project",
            ))
        } else {
            None
        }
    }

    fn entry_can_create(&self, entry: &WorktreeEntry, cx: &App) -> bool {
        match entry {
            WorktreeEntry::CreateFromCurrentBranch
            | WorktreeEntry::CreateFromDefaultBranch { .. } => {
                self.creation_blocked_reason(cx).is_none()
            }
            WorktreeEntry::CreateNamed {
                disabled_reason: None,
                ..
            } => self.creation_blocked_reason(cx).is_none(),
            _ => false,
        }
    }

    fn selected_entry_can_create(&self, cx: &App) -> bool {
        self.matches
            .get(self.selected_index)
            .is_some_and(|entry| self.entry_can_create(entry, cx))
    }

    fn can_delete_worktree(&self, worktree: &GitWorktree) -> bool {
        can_delete_worktree(worktree, &self.project_worktree_paths)
    }

    fn refresh_project_worktree_paths(&mut self, window: &mut Window, cx: &mut App) {
        let mut paths: HashSet<PathBuf> = self
            .project
            .read(cx)
            .visible_worktrees(cx)
            .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
            .collect();
        self.active_worktree_paths = paths.clone();

        if let Some(multi_workspace) = window.root::<MultiWorkspace>().flatten()
            && let Some(workspace) = self.workspace.upgrade()
        {
            let group_key = workspace.read(cx).project_group_key(cx);
            for group_workspace in multi_workspace
                .read(cx)
                .workspaces_for_project_group(&group_key, cx)
            {
                for worktree in group_workspace
                    .read(cx)
                    .project()
                    .read(cx)
                    .visible_worktrees(cx)
                {
                    paths.insert(worktree.read(cx).abs_path().to_path_buf());
                }
            }
        }

        self.project_worktree_paths = paths;

        for paths in [
            &mut self.active_worktree_paths,
            &mut self.project_worktree_paths,
        ] {
            let resolved: Vec<PathBuf> = paths
                .iter()
                .filter_map(|path| self.resolved_paths.get(path).cloned())
                .collect();
            paths.extend(resolved);
        }
    }

    fn is_force_delete_hovering_index(&self, index: usize) -> bool {
        self.modifiers.alt && self.hovered_delete_index == Some(index)
    }

    fn delete_worktree(
        &mut self,
        ix: usize,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        let Some(entry) = self.matches.get(ix) else {
            return;
        };
        let WorktreeEntry::Worktree { worktree, .. } = entry else {
            return;
        };
        if !self.can_delete_worktree(worktree)
            || self.deleting_worktree_paths.contains(&worktree.path)
        {
            return;
        }

        let repo = self.project.read(cx).active_repository(cx);
        let Some(repo) = repo else {
            return;
        };
        let path = worktree.path.clone();
        let display_name = worktree.directory_name(self.worktree_name_anchor());
        let workspace = self.workspace.clone();

        self.deleting_worktree_paths.insert(path.clone());
        if self.hovered_delete_index == Some(ix) {
            self.hovered_delete_index = None;
        }
        cx.notify();

        cx.spawn_in(window, async move |picker, cx| {
            let initial_result = match repo
                .update(cx, |repo, _| repo.remove_worktree(path.clone(), force))
                .await
            {
                Ok(result) => result,
                Err(error) => {
                    picker.update_in(cx, |picker, _window, cx| {
                        if picker.delegate.deleting_worktree_paths.remove(&path) {
                            cx.notify();
                        }
                    })?;
                    return Err(error.into());
                }
            };

            let (result, attempted_force) = match initial_result {
                Ok(()) => (Ok(()), force),
                Err(error) => {
                    log::error!("Failed to remove worktree: {}", error);

                    let force_delete_prompt = (!force)
                        .then(|| {
                            force_delete_prompt_for_worktree_remove_error(&error, &display_name)
                        })
                        .flatten();

                    if let Some(prompt_message) = force_delete_prompt {
                        picker.update_in(cx, |picker, _window, cx| {
                            if picker.delegate.deleting_worktree_paths.remove(&path) {
                                cx.notify();
                            }
                        })?;

                        let answer = cx.update(|window, cx| {
                            window.prompt(
                                PromptLevel::Warning,
                                &prompt_message,
                                None,
                                &["Force Delete", "Cancel"],
                                cx,
                            )
                        })?;

                        if answer.await != Ok(0) {
                            return Ok(());
                        }

                        let should_retry = picker.update_in(cx, |picker, _window, cx| {
                            let worktree_still_exists = picker
                                .delegate
                                .all_worktrees
                                .iter()
                                .any(|worktree| worktree.path == path);
                            if !worktree_still_exists
                                || !picker.delegate.deleting_worktree_paths.insert(path.clone())
                            {
                                return false;
                            }
                            cx.notify();
                            true
                        })?;

                        if !should_retry {
                            return Ok(());
                        }

                        let retry = match repo
                            .update(cx, |repo, _| repo.remove_worktree(path.clone(), true))
                            .await
                        {
                            Ok(result) => result,
                            Err(error) => {
                                picker.update_in(cx, |picker, _window, cx| {
                                    if picker.delegate.deleting_worktree_paths.remove(&path) {
                                        cx.notify();
                                    }
                                })?;
                                return Err(error.into());
                            }
                        };

                        if let Err(error) = &retry {
                            log::error!("Failed to force remove worktree: {error}");
                        }

                        (retry, true)
                    } else {
                        (Err(error), force)
                    }
                }
            };

            if let Err(error) = result {
                picker.update_in(cx, |picker, _window, cx| {
                    if picker.delegate.deleting_worktree_paths.remove(&path) {
                        cx.notify();
                    }
                })?;

                if let Some(workspace) = workspace.upgrade() {
                    cx.update(|_window, cx| {
                        show_error_toast(
                            workspace,
                            remove_worktree_command(&path, attempted_force),
                            error,
                            cx,
                        )
                    })?;
                }

                return Ok(());
            }

            picker.update_in(cx, |picker, _window, cx| {
                picker.delegate.deleting_worktree_paths.remove(&path);
                picker.delegate.matches.retain(|e| {
                    !matches!(e, WorktreeEntry::Worktree { worktree, .. } if worktree.path == path)
                });
                picker.delegate.all_worktrees.retain(|w| w.path != path);
                if picker.delegate.matches.is_empty() {
                    picker.delegate.selected_index = 0;
                } else if picker.delegate.selected_index >= picker.delegate.matches.len() {
                    picker.delegate.selected_index = picker.delegate.matches.len() - 1;
                }
                picker.delegate.hovered_delete_index = None;
                cx.notify();
            })?;

            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    /// Finds the workspace in this window (other than the picker's own
    /// workspace) that has `worktree_path` open as a visible worktree.
    fn workspace_for_open_worktree(
        &self,
        worktree_path: &Path,
        window: &Window,
        cx: &App,
    ) -> Option<Entity<Workspace>> {
        if self.active_worktree_paths.contains(worktree_path) {
            return None;
        }
        let multi_workspace = window.root::<MultiWorkspace>().flatten()?;
        let workspace = self.workspace.upgrade()?;
        let group_key = workspace.read(cx).project_group_key(cx);
        multi_workspace
            .read(cx)
            .workspaces_for_project_group(&group_key, cx)
            .into_iter()
            .find(|group_workspace| {
                *group_workspace != workspace
                    && group_workspace
                        .read(cx)
                        .project()
                        .read(cx)
                        .visible_worktrees(cx)
                        .any(|worktree| {
                            let abs_path = worktree.read(cx).abs_path();
                            abs_path.as_ref() == worktree_path
                                || self
                                    .resolved_paths
                                    .get(abs_path.as_ref())
                                    .is_some_and(|resolved| resolved == worktree_path)
                        })
            })
    }

    fn remove_worktree_from_window(
        &mut self,
        worktree_path: &Path,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        if self.deleting_worktree_paths.contains(worktree_path) {
            return;
        }
        let Some(workspace_to_remove) = self.workspace_for_open_worktree(worktree_path, window, cx)
        else {
            return;
        };
        let Some(window_handle) = window.window_handle().downcast::<MultiWorkspace>() else {
            return;
        };

        cx.spawn_in(window, async move |picker, cx| {
            let removed = window_handle
                .update(cx, |multi_workspace, window, cx| {
                    multi_workspace.remove(
                        [workspace_to_remove.clone()],
                        RemovalIntent::CloseProject,
                        window,
                        cx,
                    )
                })?
                .await?;

            if removed {
                picker.update_in(cx, |picker, window, cx| {
                    picker.delegate.refresh_project_worktree_paths(window, cx);
                    picker.refresh(window, cx);
                })?;
            }

            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    fn sync_selected_index(&mut self, has_query: bool) {
        if has_query {
            self.selected_index = selected_index_while_filtering(&self.matches);
        }
    }
}

impl PickerDelegate for WorktreePickerDelegate {
    type ListItem = AnyElement;

    fn name() -> &'static str {
        "worktree picker"
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        "Select or type to create a worktree…".into()
    }

    fn editor_position(&self) -> PickerEditorPosition {
        PickerEditorPosition::Start
    }

    fn match_count(&self) -> usize {
        self.matches.len()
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

    fn can_select(&self, ix: usize, _window: &mut Window, cx: &mut Context<Picker<Self>>) -> bool {
        let Some(entry) = self.matches.get(ix) else {
            return false;
        };
        match entry {
            WorktreeEntry::Separator | WorktreeEntry::SectionHeader(_) => false,
            WorktreeEntry::Worktree { .. } => true,
            WorktreeEntry::CreateFromCurrentBranch
            | WorktreeEntry::CreateFromDefaultBranch { .. }
            | WorktreeEntry::CreateNamed { .. } => self.entry_can_create(entry, cx),
        }
    }

    fn update_matches(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        let repo_worktrees = self.all_repo_worktrees().to_vec();

        let normalized_query = worktree_name_from_query(&query);
        let worktree_name_anchor = self.worktree_name_anchor().map(Path::to_path_buf);
        let create_named_disabled_reason = create_named_disabled_reason(
            &normalized_query,
            self.has_multiple_repositories,
            &self.all_worktrees,
            worktree_name_anchor.as_deref(),
        );

        let default_branch = (!self.has_multiple_repositories)
            .then(|| self.default_branch.clone())
            .flatten();

        if query.is_empty() {
            self.matches = unfiltered_entries(
                self.build_fixed_entries(),
                repo_worktrees,
                &self.project_worktree_paths,
                worktree_name_anchor.as_deref(),
            );
            self.sync_selected_index(false);
            return Task::ready(());
        }

        let candidates: Vec<_> = repo_worktrees
            .iter()
            .enumerate()
            .map(|(ix, worktree)| {
                StringMatchCandidate::new(
                    ix,
                    // Spaces and dashes match each other, as in a new worktree's name.
                    &worktree_name_from_query(
                        &worktree.directory_name(worktree_name_anchor.as_deref()),
                    ),
                )
            })
            .collect();

        let executor = cx.background_executor().clone();

        let match_query = normalized_query.clone();
        let task = cx.background_executor().spawn(async move {
            fuzzy::match_strings(
                &candidates,
                &match_query,
                true,
                true,
                10000,
                &Default::default(),
                executor,
            )
            .await
        });

        let repo_worktrees_clone = repo_worktrees;
        cx.spawn_in(window, async move |picker, cx| {
            let fuzzy_matches = task.await;

            picker
                .update_in(cx, |picker, _window, cx| {
                    let matched_worktrees = fuzzy_matches
                        .iter()
                        .filter_map(|candidate| {
                            let worktree = repo_worktrees_clone.get(candidate.candidate_id)?;
                            Some((worktree.clone(), candidate.positions.clone()))
                        })
                        .collect();
                    picker.delegate.matches = filtered_entries(
                        matched_worktrees,
                        normalized_query,
                        default_branch,
                        create_named_disabled_reason,
                    );
                    picker.delegate.sync_selected_index(true);

                    cx.notify();
                })
                .log_err();
        })
    }

    fn confirm(&mut self, secondary: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let Some(entry) = self.matches.get(self.selected_index) else {
            return;
        };

        // Enter fills in the New Worktree dialog with the entry, where the branch, folder and
        // location can still change; the secondary confirm creates the worktree right away.
        if !secondary && let Some(prefill) = self.dialog_prefill(entry) {
            if self.creation_blocked_reason(cx).is_some() {
                return;
            }
            if let Some(workspace) = self.workspace.upgrade() {
                window.defer(cx, move |window, cx| {
                    workspace.update(cx, |workspace, cx| {
                        crate::worktree_dialog::open_new_worktree_dialog(
                            workspace, prefill, window, cx,
                        );
                    });
                });
            }
            cx.emit(DismissEvent);
            return;
        }

        match entry {
            WorktreeEntry::Separator | WorktreeEntry::SectionHeader(_) => return,
            WorktreeEntry::CreateFromCurrentBranch => {
                if self.creation_blocked_reason(cx).is_some() {
                    return;
                }
                if let Some(workspace) = self.workspace.upgrade() {
                    workspace.update(cx, |workspace, cx| {
                        crate::worktree_service::handle_create_worktree(
                            workspace,
                            &CreateWorktree {
                                worktree_name: None,
                                branch_target: NewWorktreeBranchTarget::CurrentBranch,
                            },
                            window,
                            self.focused_dock,
                            cx,
                        );
                    });
                }
            }
            WorktreeEntry::CreateFromDefaultBranch { default_branch } => {
                if self.creation_blocked_reason(cx).is_some() {
                    return;
                }
                if let Some(workspace) = self.workspace.upgrade() {
                    workspace.update(cx, |workspace, cx| {
                        crate::worktree_service::handle_create_worktree(
                            workspace,
                            &CreateWorktree {
                                worktree_name: None,
                                branch_target: default_branch.branch_target(),
                            },
                            window,
                            self.focused_dock,
                            cx,
                        );
                    });
                }
            }
            WorktreeEntry::Worktree { worktree, .. } => {
                if self.deleting_worktree_paths.contains(&worktree.path) {
                    return;
                }

                let is_current = self.active_worktree_paths.contains(&worktree.path);

                if !is_current {
                    if secondary {
                        window.dispatch_action(
                            Box::new(OpenWorktreeInNewWindow {
                                path: worktree.path.clone(),
                            }),
                            cx,
                        );
                    } else {
                        if let Some(workspace) = self.workspace.upgrade() {
                            workspace.update(cx, |workspace, cx| {
                                crate::worktree_service::handle_switch_worktree(
                                    workspace,
                                    &SwitchWorktree {
                                        path: worktree.path.clone(),
                                        display_name: worktree
                                            .directory_name(self.worktree_name_anchor()),
                                    },
                                    window,
                                    self.focused_dock,
                                    cx,
                                );
                            });
                        }
                    }
                }
            }
            WorktreeEntry::CreateNamed {
                name,
                from_branch,
                disabled_reason: None,
            } => {
                if self.creation_blocked_reason(cx).is_some() {
                    return;
                }
                let branch_target = match from_branch {
                    Some(branch) => branch.branch_target(),
                    None => NewWorktreeBranchTarget::CurrentBranch,
                };
                if let Some(workspace) = self.workspace.upgrade() {
                    workspace.update(cx, |workspace, cx| {
                        crate::worktree_service::handle_create_worktree(
                            workspace,
                            &CreateWorktree {
                                worktree_name: Some(name.clone()),
                                branch_target,
                            },
                            window,
                            self.focused_dock,
                            cx,
                        );
                    });
                }
            }
            WorktreeEntry::CreateNamed {
                disabled_reason: Some(_),
                ..
            } => {
                return;
            }
        }

        cx.emit(DismissEvent);
    }

    fn dismissed(&mut self, _window: &mut Window, _cx: &mut Context<Picker<Self>>) {}

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn render_match(
        &self,
        ix: usize,
        selected: bool,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        let entry = self.matches.get(ix)?;

        match entry {
            WorktreeEntry::Separator => Some(
                div()
                    .py(DynamicSpacing::Base04.rems(cx))
                    .child(Divider::horizontal())
                    .into_any_element(),
            ),
            WorktreeEntry::SectionHeader(label) => Some(
                ListSubHeader::new(label.clone())
                    .inset(true)
                    .into_any_element(),
            ),
            WorktreeEntry::CreateFromCurrentBranch => {
                let branch_label = WorktreeCreateTarget::CurrentBranch.branch_label(
                    self.has_multiple_repositories,
                    self.current_branch_name.as_deref(),
                );

                let label = format!("Create new worktree based on {branch_label}");

                let item = create_new_list_item(
                    SharedString::new_static("create-from-current"),
                    label.into(),
                    self.creation_blocked_reason(cx),
                    selected,
                );

                Some(item.into_any_element())
            }
            WorktreeEntry::CreateFromDefaultBranch { default_branch } => {
                let branch_label = WorktreeCreateTarget::DefaultBranch(default_branch.clone())
                    .branch_label(
                        self.has_multiple_repositories,
                        self.current_branch_name.as_deref(),
                    );
                let label = format!("Create new worktree based on {branch_label}");

                let item = create_new_list_item(
                    SharedString::new_static("create-from-main"),
                    label.into(),
                    self.creation_blocked_reason(cx),
                    selected,
                );

                Some(item.into_any_element())
            }
            WorktreeEntry::Worktree {
                worktree,
                positions,
            } => {
                let display_name = worktree.directory_name(self.worktree_name_anchor());
                let first_line = display_name.lines().next().unwrap_or(&display_name);
                let positions: Vec<_> = positions
                    .iter()
                    .copied()
                    .filter(|&pos| pos < first_line.len())
                    .collect();
                let path = worktree.path.compact().to_string_lossy().to_string();
                let sha = worktree.sha.chars().take(7).collect::<String>();

                let is_current = self.active_worktree_paths.contains(&worktree.path);
                let is_deleting = self.deleting_worktree_paths.contains(&worktree.path);
                let can_delete = self.can_delete_worktree(worktree);
                let can_remove_from_window =
                    !is_current && self.project_worktree_paths.contains(&worktree.path);

                let entry_icon = if is_current {
                    IconName::Check
                } else {
                    IconName::GitWorktree
                };
                let picker = cx.entity();

                Some(
                    ListItem::new(SharedString::from(format!("worktree-{ix}")))
                        .inset(true)
                        .spacing(ListItemSpacing::Sparse)
                        .toggle_state(selected)
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2p5()
                                .child(
                                    Icon::new(entry_icon)
                                        .color(if is_current {
                                            Color::Accent
                                        } else {
                                            Color::Muted
                                        })
                                        .size(IconSize::Small),
                                )
                                .child(
                                    v_flex()
                                        .w_full()
                                        .min_w_0()
                                        .child(
                                            HighlightedLabel::new(first_line.to_owned(), positions)
                                                .truncate(),
                                        )
                                        .child(
                                            h_flex()
                                                .w_full()
                                                .min_w_0()
                                                .gap_1p5()
                                                .when_some(
                                                    worktree.branch_name().map(|b| b.to_string()),
                                                    |this, branch| {
                                                        this.child(
                                                            Label::new(branch)
                                                                .size(LabelSize::Small)
                                                                .color(Color::Muted),
                                                        )
                                                        .child(
                                                            Label::new("\u{2022}")
                                                                .alpha(0.5)
                                                                .color(Color::Muted)
                                                                .size(LabelSize::Small),
                                                        )
                                                    },
                                                )
                                                .when(!sha.is_empty(), |this| {
                                                    this.child(
                                                        Label::new(sha)
                                                            .size(LabelSize::Small)
                                                            .color(Color::Muted),
                                                    )
                                                    .child(
                                                        Label::new("\u{2022}")
                                                            .alpha(0.5)
                                                            .color(Color::Muted)
                                                            .size(LabelSize::Small),
                                                    )
                                                })
                                                .child(
                                                    Label::new(path)
                                                        .truncate_start()
                                                        .color(Color::Muted)
                                                        .size(LabelSize::Small)
                                                        .flex_1(),
                                                ),
                                        ),
                                ),
                        )
                        .when(is_deleting, |this| {
                            this.end_slot(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Icon::new(IconName::LoadCircle)
                                            .size(IconSize::Small)
                                            .color(Color::Muted)
                                            .with_rotate_animation(2),
                                    )
                                    .child(
                                        Label::new("Deleting…")
                                            .size(LabelSize::Small)
                                            .color(Color::Muted),
                                    ),
                            )
                        })
                        .when(!is_deleting && !is_current, |this| {
                            let open_in_new_window_button =
                                IconButton::new(("open-new-window", ix), IconName::ArrowUpRight)
                                    .icon_size(IconSize::Small)
                                    .tooltip(Tooltip::text("Open in New Window"))
                                    .on_click(cx.listener(move |picker, _, window, cx| {
                                        let Some(entry) = picker.delegate.matches.get(ix) else {
                                            return;
                                        };
                                        if let WorktreeEntry::Worktree { worktree, .. } = entry {
                                            if picker
                                                .delegate
                                                .deleting_worktree_paths
                                                .contains(&worktree.path)
                                            {
                                                return;
                                            }
                                            window.dispatch_action(
                                                Box::new(OpenWorktreeInNewWindow {
                                                    path: worktree.path.clone(),
                                                }),
                                                cx,
                                            );
                                            cx.emit(DismissEvent);
                                        }
                                    }));

                            let focus_handle_delete = self.focus_handle.clone();
                            let force_delete = self.is_force_delete_hovering_index(ix);
                            let delete_button = div()
                                .id(("delete-worktree-hover", ix))
                                .on_hover(cx.listener(move |picker, hovered: &bool, _, cx| {
                                    if *hovered {
                                        picker.delegate.hovered_delete_index = Some(ix);
                                    } else if picker.delegate.hovered_delete_index == Some(ix) {
                                        picker.delegate.hovered_delete_index = None;
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    IconButton::new(("delete-worktree", ix), IconName::Trash)
                                        .icon_size(IconSize::Small)
                                        .when(force_delete, |this| this.icon_color(Color::Error))
                                        .tooltip(move |_, cx| {
                                            cx.new(|cx| {
                                                DeleteWorktreeTooltip::new(
                                                    picker.clone(),
                                                    focus_handle_delete.clone(),
                                                    ix,
                                                    cx,
                                                )
                                            })
                                            .into()
                                        })
                                        .on_click(cx.listener(move |picker, _, window, cx| {
                                            let force = picker.delegate.modifiers.alt;
                                            picker.delegate.delete_worktree(ix, force, window, cx);
                                        })),
                                );

                            this.end_slot(
                                h_flex()
                                    .gap_0p5()
                                    .child(open_in_new_window_button)
                                    .when(can_remove_from_window, |this| {
                                        let worktree_path = worktree.path.clone();
                                        this.child(
                                            CloseButton::new(
                                                ("remove-worktree-from-window", ix),
                                                CloseButtonSize::Inline,
                                            )
                                            .tooltip(Tooltip::text("Remove Worktree from Window"))
                                            .on_click(
                                                cx.listener(move |picker, _, window, cx| {
                                                    picker.delegate.remove_worktree_from_window(
                                                        &worktree_path,
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            ),
                                        )
                                    })
                                    .when(can_delete, |this| this.child(delete_button)),
                            )
                            .show_end_slot_on_hover()
                        })
                        .into_any_element(),
                )
            }
            WorktreeEntry::CreateNamed {
                name,
                from_branch,
                disabled_reason,
            } => {
                let branch_label = from_branch
                    .as_ref()
                    .map(DefaultBranch::display_name)
                    .unwrap_or_else(|| {
                        self.current_branch_name
                            .clone()
                            .unwrap_or_else(|| "HEAD".to_string())
                    });
                let label = format!("Create \"{name}\" based on {branch_label}");
                let element_id = match from_branch {
                    Some(branch) => format!("create-named-from-{}", branch.display_name()),
                    None => "create-named-from-current".to_string(),
                };

                let disabled_tooltip = disabled_reason
                    .clone()
                    .map(SharedString::from)
                    .or_else(|| self.creation_blocked_reason(cx));
                let item = create_new_list_item(
                    element_id.into(),
                    label.into(),
                    disabled_tooltip,
                    selected,
                );

                Some(item.into_any_element())
            }
        }
    }

    fn render_footer(&self, _: &mut Window, cx: &mut Context<Picker<Self>>) -> Option<AnyElement> {
        if !self.show_footer {
            return None;
        }

        let focus_handle = self.focus_handle.clone();
        let selected_entry = self.matches.get(self.selected_index);

        let is_creating = selected_entry.is_some_and(|e| {
            matches!(
                e,
                WorktreeEntry::CreateFromCurrentBranch
                    | WorktreeEntry::CreateFromDefaultBranch { .. }
                    | WorktreeEntry::CreateNamed { .. }
            )
        });

        let can_create = self.selected_entry_can_create(cx);

        let is_existing_worktree =
            selected_entry.is_some_and(|e| matches!(e, WorktreeEntry::Worktree { .. }));

        let can_delete = selected_entry.is_some_and(|e| {
            matches!(e, WorktreeEntry::Worktree { worktree, .. } if self.can_delete_worktree(worktree))
        });

        let is_current = selected_entry.is_some_and(|e| {
            matches!(e, WorktreeEntry::Worktree { worktree, .. } if self.project_worktree_paths.contains(&worktree.path))
        });

        let is_deleting = selected_entry.is_some_and(|e| {
            matches!(e, WorktreeEntry::Worktree { worktree, .. } if self.deleting_worktree_paths.contains(&worktree.path))
        });

        let footer = h_flex()
            .w_full()
            .p_1p5()
            .gap_0p5()
            .justify_end()
            .border_t_1()
            .border_color(cx.theme().colors().border_variant);

        if is_creating {
            Some(
                footer
                    .child(
                        Button::new("create-worktree-now", "Create Now")
                            .disabled(!can_create)
                            .key_binding(
                                KeyBinding::for_action_in(
                                    &menu::SecondaryConfirm,
                                    &focus_handle,
                                    cx,
                                )
                                .map(|kb| kb.size(rems_from_px(12_f32))),
                            )
                            .on_click(|_, window, cx| {
                                window.dispatch_action(menu::SecondaryConfirm.boxed_clone(), cx)
                            }),
                    )
                    .child(
                        Button::new("create-worktree", "Create…")
                            .disabled(!can_create)
                            .key_binding(
                                KeyBinding::for_action_in(&menu::Confirm, &focus_handle, cx)
                                    .map(|kb| kb.size(rems_from_px(12_f32))),
                            )
                            .on_click(|_, window, cx| {
                                window.dispatch_action(menu::Confirm.boxed_clone(), cx)
                            }),
                    )
                    .into_any(),
            )
        } else if is_existing_worktree {
            Some(
                footer
                    .child(
                        h_flex()
                            .gap_0p5()
                            .when(is_deleting, |this| {
                                this.child(
                                    Button::new("delete-worktree", "Deleting…")
                                        .loading(true)
                                        .disabled(true),
                                )
                            })
                            .when(!is_deleting && can_delete, |this| {
                                let focus_handle = focus_handle.clone();
                                this.child(
                                    Button::new("delete-worktree", "Delete")
                                        .key_binding(
                                            KeyBinding::for_action_in(
                                                &DeleteWorktree,
                                                &focus_handle,
                                                cx,
                                            )
                                            .map(|kb| kb.size(rems_from_px(12_f32))),
                                        )
                                        .on_click(|_, window, cx| {
                                            window.dispatch_action(DeleteWorktree.boxed_clone(), cx)
                                        }),
                                )
                            })
                            .when(!is_deleting && !is_current, |this| {
                                let focus_handle = focus_handle.clone();
                                this.child(
                                    Button::new("open-in-new-window", "Open in New Window")
                                        .key_binding(
                                            KeyBinding::for_action_in(
                                                &menu::SecondaryConfirm,
                                                &focus_handle,
                                                cx,
                                            )
                                            .map(|kb| kb.size(rems_from_px(12_f32))),
                                        )
                                        .on_click(|_, window, cx| {
                                            window.dispatch_action(
                                                menu::SecondaryConfirm.boxed_clone(),
                                                cx,
                                            )
                                        }),
                                )
                            })
                            .when(!is_deleting, |this| {
                                this.child(
                                    Button::new("open-worktree", "Open")
                                        .key_binding(
                                            KeyBinding::for_action_in(
                                                &menu::Confirm,
                                                &focus_handle,
                                                cx,
                                            )
                                            .map(|kb| kb.size(rems_from_px(12_f32))),
                                        )
                                        .on_click(|_, window, cx| {
                                            window.dispatch_action(menu::Confirm.boxed_clone(), cx)
                                        }),
                                )
                            }),
                    )
                    .into_any(),
            )
        } else {
            None
        }
    }
}

fn create_new_list_item(
    id: SharedString,
    label: SharedString,
    disabled_tooltip: Option<SharedString>,
    selected: bool,
) -> AnyElement {
    let is_disabled = disabled_tooltip.is_some();

    ListItem::new(id)
        .inset(true)
        .spacing(ListItemSpacing::Sparse)
        .toggle_state(selected)
        .disabled(is_disabled)
        .child(
            h_flex()
                .w_full()
                .gap_2p5()
                .child(
                    Icon::new(IconName::Plus)
                        .map(|this| {
                            if is_disabled {
                                this.color(Color::Disabled)
                            } else {
                                this.color(Color::Muted)
                            }
                        })
                        .size(IconSize::Small),
                )
                .child(Label::new(label).when(is_disabled, |this| this.color(Color::Disabled))),
        )
        .when_some(disabled_tooltip, |this, reason| {
            this.tooltip(Tooltip::text(reason))
        })
        .into_any_element()
}

#[cfg(test)]
#[path = "worktree_creation_tests.rs"]
mod worktree_creation_tests;

#[cfg(test)]
mod issue_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use fs::FakeFs;
    use gpui::{AppContext, TestAppContext, VisualTestContext};
    use project::project_settings::ProjectSettings;
    use project::{Project, WorktreeSettings};
    use serde_json::json;
    use settings::Settings as _;
    use settings::SettingsStore;
    use util::path;
    use workspace::MultiWorkspace;

    fn init_test(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
            ProjectSettings::register(cx);
            WorktreeSettings::register(cx);
        });
    }

    #[test]
    fn test_bare_repository_worktree_uses_generated_name() {
        let worktree = GitWorktree {
            path: PathBuf::from("/worktrees/zed/plum-warbler/zed"),
            ref_name: None,
            sha: "8166e3d".into(),
            is_main: false,
            is_bare: false,
        };
        let worktrees = [worktree.clone()];
        let name_anchor = worktree_name_anchor(&worktrees, Some(Path::new("/repos/zed")));

        assert_eq!(worktree.directory_name(name_anchor), "plum-warbler");
    }

    fn linked_worktree(path: &str, branch: Option<&str>) -> GitWorktree {
        GitWorktree {
            path: PathBuf::from(path),
            ref_name: branch.map(|branch| format!("refs/heads/{branch}").into()),
            sha: "8166e3d".into(),
            is_main: false,
            is_bare: false,
        }
    }

    fn main_worktree(path: &str) -> GitWorktree {
        GitWorktree {
            is_main: true,
            ..linked_worktree(path, Some("main"))
        }
    }

    fn origin(branch: &str) -> DefaultBranch {
        DefaultBranch::Remote(crate::worktree_service::RemoteBranchName {
            remote_name: "origin".to_string(),
            branch_name: branch.to_string(),
        })
    }

    fn describe(entries: &[WorktreeEntry]) -> Vec<String> {
        entries
            .iter()
            .map(|entry| match entry {
                WorktreeEntry::CreateFromCurrentBranch => "create from current".to_string(),
                WorktreeEntry::CreateFromDefaultBranch { default_branch } => {
                    format!("create from {}", default_branch.display_name())
                }
                WorktreeEntry::Separator => "---".to_string(),
                WorktreeEntry::SectionHeader(title) => format!("# {title}"),
                WorktreeEntry::Worktree { worktree, .. } => worktree.path.display().to_string(),
                WorktreeEntry::CreateNamed {
                    name,
                    from_branch,
                    disabled_reason,
                } => format!(
                    "create {name} from {} ({})",
                    from_branch
                        .as_ref()
                        .map_or("current".to_string(), DefaultBranch::display_name),
                    disabled_reason.as_deref().unwrap_or("enabled")
                ),
            })
            .collect()
    }

    #[test]
    fn the_name_anchor_is_the_main_worktree_or_else_the_repository() {
        let main = main_worktree("/repos/zed");
        let linked = linked_worktree("/worktrees/zed/plum/zed", None);
        let identity = Some(Path::new("/repos/identity"));
        assert_eq!(
            worktree_name_anchor(&[linked.clone(), main], identity),
            Some(Path::new("/repos/zed"))
        );
        assert_eq!(
            worktree_name_anchor(std::slice::from_ref(&linked), identity),
            Some(Path::new("/repos/identity"))
        );
        assert_eq!(worktree_name_anchor(&[linked], None), None);
        assert_eq!(worktree_name_anchor(&[], None), None);
    }

    #[test]
    fn remove_commands_quote_nothing_and_add_force_only_when_asked() {
        for (path, force, command) in [
            ("/w/a", false, "worktree remove /w/a"),
            ("/w/a", true, "worktree remove --force /w/a"),
            ("/w/мой проект", false, "worktree remove /w/мой проект"),
            ("/w/-dash", true, "worktree remove --force /w/-dash"),
        ] {
            assert_eq!(remove_worktree_command(Path::new(path), force), command);
        }
    }

    #[test]
    fn a_dirty_worktree_removal_offers_to_force_delete_it() {
        let dirty = anyhow::anyhow!(
            "fatal: '/w/feature' contains modified or untracked files, use --force to delete it"
        );
        assert_eq!(
            force_delete_prompt_for_worktree_remove_error(&dirty, "feature").as_deref(),
            Some("Worktree \"feature\" contains modified or untracked files. Force delete it?")
        );
        let shouting = anyhow::anyhow!(
            "FATAL: '/w/x' CONTAINS MODIFIED OR UNTRACKED FILES, USE --FORCE TO DELETE IT"
        );
        assert!(force_delete_prompt_for_worktree_remove_error(&shouting, "x").is_some());
        assert_eq!(
            force_delete_prompt_for_worktree_remove_error(&dirty, "мой \"проект\"").as_deref(),
            Some(
                "Worktree \"мой \"проект\"\" contains modified or untracked files. Force delete it?"
            )
        );
    }

    #[test]
    fn other_removal_errors_offer_no_force_delete() {
        for message in [
            "",
            "fatal: '/w/x' is a main working tree",
            "fatal: '/w/x' contains modified or untracked files",
            "use --force to delete it",
            "fatal: '/w/x' is locked; use 'unlock' to override, or 'remove -f -f'",
            "fatal: not a git repository",
        ] {
            let error = anyhow::anyhow!("{message}");
            assert_eq!(
                force_delete_prompt_for_worktree_remove_error(&error, "x"),
                None,
                "{message:?}"
            );
        }
    }

    #[test]
    fn spaces_in_the_query_become_dashes_in_the_worktree_name() {
        for (query, name) in [
            ("", ""),
            ("fix", "fix"),
            ("fix login bug", "fix-login-bug"),
            (" lead", "-lead"),
            ("a  b", "a--b"),
            ("ветка фикс", "ветка-фикс"),
            ("tab\tstays", "tab\tstays"),
        ] {
            assert_eq!(worktree_name_from_query(query), name, "{query:?}");
        }
    }

    #[test]
    fn a_named_worktree_is_refused_in_several_repositories_first() {
        let worktrees = [linked_worktree("/worktrees/zed/taken/zed", None)];
        let anchor = Some(Path::new("/repos/zed"));
        assert_eq!(
            create_named_disabled_reason("taken", true, &worktrees, anchor).as_deref(),
            Some("Cannot create a named worktree in a project with multiple repositories")
        );
        assert_eq!(
            create_named_disabled_reason("taken", false, &worktrees, anchor).as_deref(),
            Some("A worktree with this name already exists")
        );
        assert_eq!(
            create_named_disabled_reason("free", false, &worktrees, anchor),
            None
        );
        assert_eq!(
            create_named_disabled_reason("Taken", false, &worktrees, anchor),
            None,
            "names compare exactly"
        );
    }

    #[test]
    fn a_named_worktree_cannot_climb_out_of_the_worktree_directory() {
        for name in ["..", ".", "../x", "a/../../b", "a/./b", "x/..", "..\\x"] {
            assert_eq!(
                create_named_disabled_reason(name, false, &[], None).as_deref(),
                Some("A worktree name cannot contain . or .. folders"),
                "{name:?}"
            );
        }
        for name in ["...", "a..b", ".hidden", "a/b", "v1.0", "-x", "мой"] {
            assert_eq!(
                create_named_disabled_reason(name, false, &[], None),
                None,
                "{name:?}"
            );
        }
    }

    #[test]
    fn without_worktrees_only_the_create_entries_are_listed() {
        let entries = unfiltered_entries(
            vec![WorktreeEntry::CreateFromCurrentBranch],
            Vec::new(),
            &HashSet::default(),
            None,
        );
        assert_eq!(describe(&entries), ["create from current"]);
        assert!(unfiltered_entries(Vec::new(), Vec::new(), &HashSet::default(), None).is_empty());
    }

    #[test]
    fn worktrees_are_listed_by_name_after_a_separator() {
        let entries = unfiltered_entries(
            vec![
                WorktreeEntry::CreateFromDefaultBranch {
                    default_branch: origin("main"),
                },
                WorktreeEntry::CreateFromCurrentBranch,
            ],
            vec![
                linked_worktree("/w/zeta", None),
                linked_worktree("/w/alpha", None),
                linked_worktree("/w/мой", None),
            ],
            &HashSet::default(),
            None,
        );
        assert_eq!(
            describe(&entries),
            [
                "create from origin/main",
                "create from current",
                "---",
                "/w/alpha",
                "/w/zeta",
                "/w/мой"
            ]
        );
    }

    #[test]
    fn a_single_worktree_open_here_leads_without_a_header() {
        let mut open = HashSet::default();
        open.insert(PathBuf::from("/w/zeta"));
        let entries = unfiltered_entries(
            Vec::new(),
            vec![
                linked_worktree("/w/alpha", None),
                linked_worktree("/w/zeta", None),
            ],
            &open,
            None,
        );
        assert_eq!(describe(&entries), ["---", "/w/zeta", "/w/alpha"]);
    }

    #[test]
    fn several_worktrees_open_here_get_their_own_section() {
        let mut open = HashSet::default();
        open.insert(PathBuf::from("/w/b"));
        open.insert(PathBuf::from("/w/a"));
        let entries = unfiltered_entries(
            Vec::new(),
            vec![
                linked_worktree("/w/c", None),
                linked_worktree("/w/b", None),
                linked_worktree("/w/a", None),
            ],
            &open,
            None,
        );
        assert_eq!(
            describe(&entries),
            ["---", "# This Window", "/w/a", "/w/b", "---", "/w/c"]
        );

        let only_open = unfiltered_entries(
            Vec::new(),
            vec![linked_worktree("/w/b", None), linked_worktree("/w/a", None)],
            &open,
            None,
        );
        assert_eq!(
            describe(&only_open),
            ["---", "# This Window", "/w/a", "/w/b"],
            "no trailing separator without other worktrees"
        );
    }

    #[test]
    fn the_main_worktree_sorts_by_its_display_name() {
        let entries = unfiltered_entries(
            Vec::new(),
            vec![
                linked_worktree("/w/zzz", None),
                main_worktree("/repos/app"),
                linked_worktree("/w/aaa", None),
            ],
            &HashSet::default(),
            Some(Path::new("/repos/app")),
        );
        assert_eq!(
            describe(&entries),
            ["---", "/w/aaa", "/repos/app", "/w/zzz"],
            "the main worktree is named \"main worktree\""
        );
    }

    #[test]
    fn a_query_lists_matches_then_the_entry_naming_a_new_worktree() {
        let entries = filtered_entries(
            vec![(linked_worktree("/w/fix", None), vec![0, 1, 2])],
            "fix".to_string(),
            Some(origin("main")),
            None,
        );
        assert_eq!(
            describe(&entries),
            ["/w/fix", "---", "create fix from origin/main (enabled)"]
        );
        assert_eq!(
            entries.first(),
            Some(&WorktreeEntry::Worktree {
                worktree: linked_worktree("/w/fix", None),
                positions: vec![0, 1, 2],
            })
        );

        let nothing_matched = filtered_entries(
            Vec::new(),
            "new-idea".to_string(),
            None,
            Some("A worktree with this name already exists".to_string()),
        );
        assert_eq!(
            describe(&nothing_matched),
            ["create new-idea from current (A worktree with this name already exists)"]
        );
    }

    #[test]
    fn filtering_selects_the_first_worktree_then_the_create_entry() {
        let worktree = WorktreeEntry::Worktree {
            worktree: linked_worktree("/w/a", None),
            positions: Vec::new(),
        };
        let create = WorktreeEntry::CreateNamed {
            name: "a".to_string(),
            from_branch: None,
            disabled_reason: None,
        };
        assert_eq!(selected_index_while_filtering(&[]), 0);
        assert_eq!(
            selected_index_while_filtering(&[WorktreeEntry::Separator, create.clone()]),
            1
        );
        assert_eq!(
            selected_index_while_filtering(&[
                WorktreeEntry::Separator,
                create.clone(),
                worktree.clone()
            ]),
            2
        );
        assert_eq!(
            selected_index_while_filtering(&[worktree, WorktreeEntry::Separator, create]),
            0
        );
        assert_eq!(
            selected_index_while_filtering(&[
                WorktreeEntry::Separator,
                WorktreeEntry::SectionHeader(SharedString::new_static("x"))
            ]),
            0
        );
    }

    #[test]
    fn create_entries_fill_in_the_dialog_with_their_branch() {
        let prefill = |entry: &WorktreeEntry, current: Option<&str>| {
            dialog_prefill_for(entry, current)
                .map(|prefill| (prefill.mode, prefill.branch_name, prefill.git_ref))
        };
        let new = Some(BranchMode::New);
        assert_eq!(
            prefill(&WorktreeEntry::CreateFromCurrentBranch, Some("feature/x")),
            Some((new, None, Some("feature/x".to_string())))
        );
        assert_eq!(
            prefill(&WorktreeEntry::CreateFromCurrentBranch, None),
            Some((new, None, Some("HEAD".to_string()))),
            "a detached HEAD starts from HEAD as the entry says"
        );
        assert_eq!(
            prefill(
                &WorktreeEntry::CreateFromDefaultBranch {
                    default_branch: origin("main")
                },
                Some("feature/x")
            ),
            Some((new, None, Some("origin/main".to_string())))
        );
        let named = |from_branch| WorktreeEntry::CreateNamed {
            name: "spike".to_string(),
            from_branch,
            disabled_reason: None,
        };
        assert_eq!(
            prefill(&named(Some(origin("develop"))), Some("feature/x")),
            Some((
                new,
                Some("spike".to_string()),
                Some("origin/develop".to_string())
            ))
        );
        assert_eq!(
            prefill(&named(None), Some("feature/x")),
            Some((
                new,
                Some("spike".to_string()),
                Some("feature/x".to_string())
            ))
        );
        assert_eq!(
            dialog_prefill_for(&named(None), None).and_then(|prefill| prefill.repository),
            None
        );
    }

    #[test]
    fn rows_that_create_nothing_fill_in_no_dialog() {
        for entry in [
            WorktreeEntry::Separator,
            WorktreeEntry::SectionHeader(SharedString::new_static("This Window")),
            WorktreeEntry::Worktree {
                worktree: linked_worktree("/w/a", None),
                positions: Vec::new(),
            },
            WorktreeEntry::CreateNamed {
                name: "taken".to_string(),
                from_branch: None,
                disabled_reason: Some("A worktree with this name already exists".to_string()),
            },
        ] {
            assert_eq!(dialog_prefill_for(&entry, Some("main")), None, "{entry:?}");
        }
    }

    #[test]
    fn only_linked_worktrees_closed_in_this_window_can_be_deleted() {
        let mut open = HashSet::default();
        open.insert(PathBuf::from("/w/open"));
        assert!(can_delete_worktree(
            &linked_worktree("/w/closed", None),
            &open
        ));
        assert!(!can_delete_worktree(
            &linked_worktree("/w/open", None),
            &open
        ));
        assert!(!can_delete_worktree(&main_worktree("/repos/app"), &open));
        assert!(!can_delete_worktree(
            &main_worktree("/repos/app"),
            &HashSet::default()
        ));
    }

    async fn init_worktree_picker_test(
        cx: &mut TestAppContext,
    ) -> (
        Arc<FakeFs>,
        Entity<WorktreePicker>,
        Entity<project::git_store::Repository>,
        PathBuf,
        VisualTestContext,
    ) {
        init_test(cx);

        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/root"),
            json!({
                "project": {
                    ".git": {},
                    "file.txt": "buffer_text",
                },
                "worktrees": {},
            }),
        )
        .await;
        fs.set_head_for_repo(
            path!("/root/project/.git").as_ref(),
            &[("file.txt", "buffer_text".to_string())],
            "deadbeef",
        );
        fs.insert_branches(
            path!("/root/project/.git").as_ref(),
            &["main", "origin/main"],
        );

        let project = Project::test(fs.clone(), [path!("/root/project").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let repository = project.read_with(cx, |project, cx| {
            project.repositories(cx).values().next().unwrap().clone()
        });
        let worktree_path = PathBuf::from(path!("/root/worktrees/dirty-wt"));

        cx.update(|cx| {
            repository.update(cx, |repository, _| {
                repository.create_worktree(
                    git::repository::CreateWorktreeTarget::NewBranch {
                        branch_name: "dirty-wt".to_string(),
                        base_sha: Some("deadbeef".to_string()),
                    },
                    worktree_path.clone(),
                )
            })
        })
        .await
        .unwrap()
        .unwrap();

        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();

        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);

        let worktree_picker = cx.update(|window, cx| {
            cx.new(|cx| WorktreePicker::new(project, workspace.downgrade(), window, cx))
        });

        cx.run_until_parked();

        (fs, worktree_picker, repository, worktree_path, cx)
    }

    fn worktree_index(
        worktree_picker: &Entity<WorktreePicker>,
        worktree_path: &Path,
        cx: &mut VisualTestContext,
    ) -> usize {
        worktree_picker.update(cx, |worktree_picker, cx| {
            worktree_picker.picker.update(cx, |picker, _| {
                picker
                    .delegate
                    .matches
                    .iter()
                    .position(|entry| {
                        matches!(entry, WorktreeEntry::Worktree { worktree, .. } if worktree.path == *worktree_path)
                    })
                    .expect("worktree should appear in picker")
            })
        })
    }

    fn picker_contains_worktree(
        worktree_picker: &Entity<WorktreePicker>,
        worktree_path: &Path,
        cx: &mut VisualTestContext,
    ) -> bool {
        worktree_picker.update(cx, |worktree_picker, cx| {
            worktree_picker.picker.update(cx, |picker, _| {
                picker.delegate.all_worktrees.iter().any(|worktree| {
                    worktree.path == *worktree_path
                }) && picker.delegate.matches.iter().any(|entry| {
                    matches!(entry, WorktreeEntry::Worktree { worktree, .. } if worktree.path == *worktree_path)
                })
            })
        })
    }

    fn deleting_worktree_paths(
        worktree_picker: &Entity<WorktreePicker>,
        cx: &mut VisualTestContext,
    ) -> HashSet<PathBuf> {
        worktree_picker.update(cx, |worktree_picker, cx| {
            worktree_picker.picker.update(cx, |picker, _| {
                picker.delegate.deleting_worktree_paths.clone()
            })
        })
    }

    async fn repo_contains_worktree(
        repository: &Entity<project::git_store::Repository>,
        worktree_path: &Path,
        cx: &mut VisualTestContext,
    ) -> bool {
        let worktrees = repository
            .update(cx, |repository, _| repository.worktrees())
            .await
            .unwrap()
            .unwrap();
        worktrees
            .iter()
            .any(|worktree| worktree.path == *worktree_path)
    }

    #[gpui::test]
    async fn test_a_query_with_spaces_finds_the_dashed_worktree(cx: &mut TestAppContext) {
        let (_, worktree_picker, _repository, worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;

        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.set_query("dirty wt", window, cx);
            })
        });
        cx.run_until_parked();

        assert!(picker_contains_worktree(
            &worktree_picker,
            &worktree_path,
            &mut cx
        ));
    }

    #[gpui::test]
    async fn test_delete_worktree_marks_row_pending_immediately(cx: &mut TestAppContext) {
        let (_, worktree_picker, _repository, worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;

        let index = worktree_index(&worktree_picker, &worktree_path, &mut cx);
        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.delete_worktree(index, false, window, cx);
            })
        });

        let pending_paths = deleting_worktree_paths(&worktree_picker, &mut cx);
        assert_eq!(pending_paths.len(), 1);
        assert!(pending_paths.contains(&worktree_path));

        cx.run_until_parked();
    }
    #[gpui::test]
    async fn test_refresh_project_worktree_paths_recomputes_active_paths(cx: &mut TestAppContext) {
        let (_fs, worktree_picker, _repository, _worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;

        let stale_path = PathBuf::from("/tmp/stale-worktree");
        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker
                    .delegate
                    .active_worktree_paths
                    .insert(stale_path.clone());
                picker
                    .delegate
                    .project_worktree_paths
                    .insert(stale_path.clone());
                picker.delegate.refresh_project_worktree_paths(window, cx);
            });
        });

        worktree_picker.update(&mut cx, |worktree_picker, cx| {
            worktree_picker.picker.update(cx, |picker, _| {
                assert!(
                    !picker.delegate.active_worktree_paths.contains(&stale_path),
                    "stale active worktree path should be removed during refresh"
                );
                assert!(
                    !picker.delegate.project_worktree_paths.contains(&stale_path),
                    "stale project worktree path should be removed during refresh"
                );
            });
        });
    }

    async fn picker_for_branches(
        branches: &[&str],
        configure: impl FnOnce(&FakeFs),
        cx: &mut TestAppContext,
    ) -> (
        Arc<FakeFs>,
        Entity<WorktreePicker>,
        Entity<project::git_store::Repository>,
        VisualTestContext,
    ) {
        init_test(cx);
        cx.update(|cx| {
            workspace::WorkspaceSettings::register(cx);
            cx.set_global(db::AppDatabase::test_new());
        });
        let fs = FakeFs::new(cx.executor());
        cx.update(|cx| <dyn fs::Fs>::set_global(fs.clone(), cx));
        fs.insert_tree(
            path!("/root"),
            json!({ "project": { ".git": {}, "file.txt": "" }, "worktrees": {} }),
        )
        .await;
        fs.insert_branches(path!("/root/project/.git").as_ref(), branches);
        configure(&fs);
        let project = Project::test(fs.clone(), [path!("/root/project").as_ref()], cx).await;
        cx.executor().run_until_parked();
        let repository = project.read_with(cx, |project, cx| {
            project.repositories(cx).values().next().unwrap().clone()
        });
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        let worktree_picker = cx.update(|window, cx| {
            cx.new(|cx| WorktreePicker::new(project, workspace.downgrade(), window, cx))
        });
        cx.run_until_parked();
        (fs, worktree_picker, repository, cx)
    }

    async fn type_query(
        worktree_picker: &Entity<WorktreePicker>,
        query: &str,
        cx: &mut VisualTestContext,
    ) {
        let update_matches = worktree_picker.update_in(cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker
                    .delegate
                    .update_matches(query.to_string(), window, cx)
            })
        });
        update_matches.await;
        cx.run_until_parked();
    }

    fn confirm_entry(
        worktree_picker: &Entity<WorktreePicker>,
        index: usize,
        secondary: bool,
        cx: &mut VisualTestContext,
    ) {
        worktree_picker.update_in(cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.selected_index = index;
                picker.delegate.confirm(secondary, window, cx);
            })
        });
        cx.run_until_parked();
    }

    async fn linked_worktree_commits(
        repository: &Entity<project::git_store::Repository>,
        cx: &mut VisualTestContext,
    ) -> Vec<String> {
        repository
            .update(cx, |repository, _| repository.worktrees())
            .await
            .expect("the job ran")
            .expect("git listed the worktrees")
            .into_iter()
            .filter(|worktree| !worktree.is_main)
            .map(|worktree| worktree.sha.to_string())
            .collect()
    }

    #[gpui::test]
    async fn test_a_name_typed_in_the_picker_starts_from_a_local_only_default_branch(
        cx: &mut TestAppContext,
    ) {
        let (_fs, worktree_picker, repository, mut cx) =
            picker_for_branches(&["topic", "main"], |_| {}, cx).await;
        type_query(&worktree_picker, "spike", &mut cx).await;
        confirm_entry(&worktree_picker, 0, true, &mut cx);
        assert_eq!(
            linked_worktree_commits(&repository, &mut cx).await,
            ["refs/heads/main"]
        );
    }

    #[gpui::test]
    async fn test_the_local_default_entry_does_not_start_behind_its_upstream(
        cx: &mut TestAppContext,
    ) {
        let (_fs, worktree_picker, repository, mut cx) = picker_for_branches(
            &["main", "fork/main"],
            |fs| {
                fs.with_git_state(path!("/root/project/.git").as_ref(), true, |state| {
                    state.upstreams.insert(
                        "main".to_string(),
                        git::repository::Upstream {
                            slashed_remote: None,
                            ref_name: "refs/remotes/fork/main".into(),
                            tracking: git::repository::UpstreamTracking::Tracked(
                                git::repository::UpstreamTrackingStatus {
                                    ahead: 0,
                                    behind: 2,
                                },
                            ),
                        },
                    );
                })
                .expect("the repository exists");
            },
            cx,
        )
        .await;
        confirm_entry(&worktree_picker, 0, true, &mut cx);
        assert_eq!(
            linked_worktree_commits(&repository, &mut cx).await,
            ["refs/remotes/fork/main"]
        );
    }

    #[gpui::test]
    async fn test_the_current_branch_entry_of_a_detached_head_fills_in_head(
        cx: &mut TestAppContext,
    ) {
        let (_fs, worktree_picker, _repository, mut cx) = picker_for_branches(
            &["main", "origin/main"],
            |fs| {
                fs.with_git_state(path!("/root/project/.git").as_ref(), true, |state| {
                    state.current_branch_name = None;
                })
                .expect("the repository exists");
            },
            cx,
        )
        .await;
        let index = worktree_picker.read_with(&cx, |worktree_picker, cx| {
            worktree_picker
                .picker
                .read(cx)
                .delegate
                .matches
                .iter()
                .position(|entry| matches!(entry, WorktreeEntry::CreateFromCurrentBranch))
                .expect("a detached HEAD is offered")
        });
        confirm_entry(&worktree_picker, index, false, &mut cx);
        let form = open_dialog_form(&worktree_picker, &mut cx).expect("the dialog is open");
        form.read_with(&cx, |form, _| {
            assert_eq!(form.chosen().map(|entry| entry.name.as_ref()), Some("HEAD"));
        });
    }

    #[test]
    fn a_default_branch_is_local_or_remote_by_the_branch_list_not_by_its_slash() {
        let branch = |ref_name: &str| git::repository::Branch {
            slashed_remote: None,
            is_head: false,
            ref_name: ref_name.to_string().into(),
            upstream: None,
            most_recent_commit: None,
        };
        let branches = [
            branch("refs/heads/team/main"),
            branch("refs/remotes/origin/main"),
        ];
        assert_eq!(
            DefaultBranch::resolve("team/main", &branches),
            Some(DefaultBranch::Local("team/main".to_string()))
        );
        assert_eq!(
            DefaultBranch::resolve("origin/main", &branches),
            Some(origin("main"))
        );
        assert_eq!(DefaultBranch::resolve("main", &branches), None);

        let mut slashed = branch("refs/remotes/my/fork/main");
        slashed.slashed_remote = Some("my/fork".into());
        assert_eq!(
            DefaultBranch::resolve("my/fork/main", &[slashed])
                .as_ref()
                .map(DefaultBranch::branch_name),
            Some("main")
        );
    }

    #[gpui::test]
    async fn test_a_worktree_open_through_a_symlink_cannot_be_deleted(cx: &mut TestAppContext) {
        let (fs, old_picker, _repository, worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;
        let link = Path::new(path!("/root/linked"));
        fs::Fs::create_symlink(fs.as_ref(), link, worktree_path.clone())
            .await
            .expect("the fake file system makes symlinks");
        let (project, workspace) = old_picker.read_with(&cx, |worktree_picker, cx| {
            let delegate = &worktree_picker.picker.read(cx).delegate;
            (delegate.project.clone(), delegate.workspace.clone())
        });
        project
            .update(&mut cx, |project, cx| {
                project.find_or_create_worktree(link, true, cx)
            })
            .await
            .expect("the linked folder opens");
        cx.run_until_parked();

        let worktree_picker = cx
            .update(|window, cx| cx.new(|cx| WorktreePicker::new(project, workspace, window, cx)));
        cx.run_until_parked();

        worktree_picker.read_with(&cx, |worktree_picker, cx| {
            let delegate = &worktree_picker.picker.read(cx).delegate;
            let worktree = delegate
                .all_worktrees
                .iter()
                .find(|worktree| worktree.path == worktree_path)
                .expect("git lists the worktree by its real path");
            assert!(delegate.active_worktree_paths.contains(&worktree_path));
            assert!(!delegate.can_delete_worktree(worktree));
        });
    }

    #[gpui::test]
    async fn test_delete_worktree_clears_pending_and_removes_row_on_success(
        cx: &mut TestAppContext,
    ) {
        let (_, worktree_picker, repository, worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;

        let index = worktree_index(&worktree_picker, &worktree_path, &mut cx);
        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.delete_worktree(index, false, window, cx);
            })
        });
        assert!(deleting_worktree_paths(&worktree_picker, &mut cx).contains(&worktree_path));

        cx.run_until_parked();

        assert!(deleting_worktree_paths(&worktree_picker, &mut cx).is_empty());
        assert!(!picker_contains_worktree(
            &worktree_picker,
            &worktree_path,
            &mut cx
        ));
        assert!(
            !repo_contains_worktree(&repository, &worktree_path, &mut cx).await,
            "worktree should be removed after successful delete"
        );
    }

    #[gpui::test]
    async fn test_remote_default_branch_is_preferred_create_target(cx: &mut TestAppContext) {
        let (_fs, worktree_picker, _repository, _worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;

        worktree_picker.update(&mut cx, |worktree_picker, cx| {
            worktree_picker.picker.update(cx, |picker, _| {
                assert_eq!(picker.delegate.selected_index, 0);
                match picker.delegate.matches.first() {
                    Some(WorktreeEntry::CreateFromDefaultBranch { default_branch }) => {
                        assert_eq!(default_branch.display_name(), "origin/main");
                    }
                    _ => panic!("remote default branch should be the first create target"),
                }
            })
        });

        let update_matches = worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker
                    .delegate
                    .update_matches("feature".to_string(), window, cx)
            })
        });
        update_matches.await;
        cx.run_until_parked();

        worktree_picker.update(&mut cx, |worktree_picker, cx| {
            worktree_picker
                .picker
                .update(cx, |picker, _| match picker.delegate.matches.first() {
                    Some(WorktreeEntry::CreateNamed {
                        from_branch: Some(default_branch),
                        ..
                    }) => {
                        assert_eq!(default_branch.display_name(), "origin/main");
                    }
                    _ => panic!("named worktree creation should prefer the remote default branch"),
                })
        });
    }

    fn open_dialog_form(
        worktree_picker: &Entity<WorktreePicker>,
        cx: &mut VisualTestContext,
    ) -> Option<Entity<crate::worktree_dialog::NewWorktreeForm>> {
        let workspace = worktree_picker
            .read_with(cx, |worktree_picker, cx| {
                worktree_picker.picker.read(cx).delegate.workspace.upgrade()
            })
            .expect("the workspace is open");
        workspace.read_with(cx, |workspace, cx| {
            workspace
                .active_modal::<crate::worktree_dialog::NewWorktreeModal>(cx)
                .map(|modal| modal.read(cx).form().clone())
        })
    }

    #[gpui::test]
    async fn test_the_default_branch_entry_fills_in_the_new_worktree_dialog(
        cx: &mut TestAppContext,
    ) {
        let (_fs, worktree_picker, _repository, _worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;
        cx.update(|_, cx| cx.set_global(db::AppDatabase::test_new()));

        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.confirm(false, window, cx);
            })
        });
        cx.run_until_parked();
        let form = open_dialog_form(&worktree_picker, &mut cx)
            .expect("Enter on a create entry opens the New Worktree dialog");
        form.read_with(&cx, |form, _| {
            assert_eq!(form.mode(), BranchMode::New);
            assert_eq!(
                form.chosen().map(|entry| entry.name.as_ref()),
                Some("origin/main"),
                "the dialog starts from the entry's branch"
            );
        });
    }

    #[gpui::test]
    async fn test_a_named_create_entry_names_the_branch_in_the_dialog(cx: &mut TestAppContext) {
        let (_fs, worktree_picker, _repository, _worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;
        cx.update(|_, cx| cx.set_global(db::AppDatabase::test_new()));
        let update_matches = worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker
                    .delegate
                    .update_matches("spike".to_string(), window, cx)
            })
        });
        update_matches.await;
        cx.run_until_parked();
        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.selected_index = 0;
                picker.delegate.confirm(false, window, cx);
            })
        });
        cx.run_until_parked();
        let form = open_dialog_form(&worktree_picker, &mut cx).expect("the dialog is open");
        let branch_name =
            form.read_with(&cx, |form, cx| form.branch_name_editor().read(cx).text(cx));
        assert_eq!(
            branch_name, "spike",
            "the typed name becomes the branch name"
        );
    }

    #[gpui::test]
    async fn test_secondary_confirm_creates_the_worktree_right_away(cx: &mut TestAppContext) {
        let (fs, worktree_picker, _repository, _worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;
        cx.update(|_, cx| <dyn fs::Fs>::set_global(fs.clone(), cx));
        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.confirm(true, window, cx);
            })
        });
        assert!(open_dialog_form(&worktree_picker, &mut cx).is_none());
        let workspace = worktree_picker
            .read_with(&cx, |worktree_picker, cx| {
                worktree_picker.picker.read(cx).delegate.workspace.upgrade()
            })
            .expect("the workspace is open");
        workspace.read_with(&cx, |workspace, _| {
            assert!(
                workspace.active_worktree_creation().label.is_some(),
                "the worktree is being created"
            );
        });
    }

    #[gpui::test]
    async fn test_current_branch_create_target_is_shown_without_default_branch(
        cx: &mut TestAppContext,
    ) {
        let (_fs, worktree_picker, _repository, _worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;

        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.default_branch = None;
                picker.refresh(window, cx);
            });
        });
        cx.run_until_parked();

        worktree_picker.update(&mut cx, |worktree_picker, cx| {
            worktree_picker.picker.update(cx, |picker, _| {
                assert!(matches!(
                    picker.delegate.matches.first(),
                    Some(WorktreeEntry::CreateFromCurrentBranch)
                ));
                assert!(
                    !picker.delegate.matches.iter().any(|entry| matches!(
                        entry,
                        WorktreeEntry::CreateFromDefaultBranch { .. }
                    ))
                );
            });
        });
    }

    #[gpui::test]
    async fn test_delete_dirty_worktree_prompts_for_force_delete(cx: &mut TestAppContext) {
        let (fs, worktree_picker, repository, worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;

        fs.with_git_state(path!("/root/project/.git").as_ref(), true, |state| {
            state
                .worktrees_requiring_force_delete
                .insert(worktree_path.clone());
        })
        .expect("failed to mark test worktree as requiring force delete");

        let index = worktree_index(&worktree_picker, &worktree_path, &mut cx);
        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.delete_worktree(index, false, window, cx);
            })
        });
        assert!(deleting_worktree_paths(&worktree_picker, &mut cx).contains(&worktree_path));

        cx.run_until_parked();
        assert!(cx.has_pending_prompt());
        assert!(
            !deleting_worktree_paths(&worktree_picker, &mut cx).contains(&worktree_path),
            "pending delete state should clear while waiting for force-delete confirmation"
        );

        cx.simulate_prompt_answer("Force Delete");
        cx.run_until_parked();

        assert!(!cx.has_pending_prompt());
        assert!(deleting_worktree_paths(&worktree_picker, &mut cx).is_empty());
        assert!(!picker_contains_worktree(
            &worktree_picker,
            &worktree_path,
            &mut cx
        ));
        assert!(
            !repo_contains_worktree(&repository, &worktree_path, &mut cx).await,
            "worktree should be removed after confirming force delete"
        );
    }

    #[gpui::test]
    async fn test_duplicate_delete_worktree_is_ignored_while_pending(cx: &mut TestAppContext) {
        let (fs, worktree_picker, _repository, worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;

        fs.with_git_state(path!("/root/project/.git").as_ref(), true, |state| {
            state
                .worktrees_requiring_force_delete
                .insert(worktree_path.clone());
        })
        .expect("failed to mark test worktree as requiring force delete");

        let index = worktree_index(&worktree_picker, &worktree_path, &mut cx);
        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.delete_worktree(index, false, window, cx);
                picker.delegate.delete_worktree(index, false, window, cx);
            })
        });

        let pending_paths = deleting_worktree_paths(&worktree_picker, &mut cx);
        assert_eq!(pending_paths.len(), 1);
        assert!(pending_paths.contains(&worktree_path));

        cx.run_until_parked();
        assert!(cx.has_pending_prompt());
        assert!(deleting_worktree_paths(&worktree_picker, &mut cx).is_empty());

        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();

        assert!(!cx.has_pending_prompt());
        assert!(picker_contains_worktree(
            &worktree_picker,
            &worktree_path,
            &mut cx
        ));
    }

    #[gpui::test]
    async fn test_selected_deleting_worktree_cannot_be_opened(cx: &mut TestAppContext) {
        let (_, worktree_picker, _repository, worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;

        let subscription = cx.update(|_, cx| {
            cx.subscribe(&worktree_picker, |_, _: &DismissEvent, _| {
                panic!("DismissEvent should not be emitted for a deleting worktree");
            })
        });

        let index = worktree_index(&worktree_picker, &worktree_path, &mut cx);
        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.selected_index = index;
                picker.delegate.delete_worktree(index, false, window, cx);
                picker.delegate.confirm(false, window, cx);
            })
        });

        assert!(deleting_worktree_paths(&worktree_picker, &mut cx).contains(&worktree_path));

        drop(subscription);
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn test_force_delete_worktree_deletes_without_prompt(cx: &mut TestAppContext) {
        let (fs, worktree_picker, repository, worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;

        fs.with_git_state(path!("/root/project/.git").as_ref(), true, |state| {
            state
                .worktrees_requiring_force_delete
                .insert(worktree_path.clone());
        })
        .expect("failed to mark test worktree as requiring force delete");

        let index = worktree_index(&worktree_picker, &worktree_path, &mut cx);
        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.modifiers = Modifiers::alt();
                picker.delegate.delete_worktree(index, true, window, cx);
            })
        });
        assert!(deleting_worktree_paths(&worktree_picker, &mut cx).contains(&worktree_path));

        cx.run_until_parked();

        assert!(!cx.has_pending_prompt());
        assert!(deleting_worktree_paths(&worktree_picker, &mut cx).is_empty());
        assert!(!picker_contains_worktree(
            &worktree_picker,
            &worktree_path,
            &mut cx
        ));
        assert!(
            !repo_contains_worktree(&repository, &worktree_path, &mut cx).await,
            "worktree should be removed by explicit force delete"
        );
    }

    #[gpui::test]
    async fn test_disabled_named_create_entry_keeps_footer_creation_disabled(
        cx: &mut TestAppContext,
    ) {
        let (_fs, worktree_picker, _repository, _worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;
        let update_matches = worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.show_footer = true;
                picker
                    .delegate
                    .update_matches("dirty-wt".to_string(), window, cx)
            })
        });
        update_matches.await;
        cx.run_until_parked();

        let disabled_index = worktree_picker.update(&mut cx, |worktree_picker, cx| {
            worktree_picker.picker.update(cx, |picker, _| {
                picker
                    .delegate
                    .matches
                    .iter()
                    .position(|entry| {
                        matches!(
                            entry,
                            WorktreeEntry::CreateNamed {
                                disabled_reason: Some(_),
                                ..
                            }
                        )
                    })
                    .expect("the existing worktree disables creating a worktree with its name")
            })
        });

        let dismissed = std::rc::Rc::new(std::cell::Cell::new(false));
        let _subscription = cx.update(|_, cx| {
            let dismissed = dismissed.clone();
            cx.subscribe(&worktree_picker, move |_, _: &DismissEvent, _| {
                dismissed.set(true);
            })
        });

        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.selected_index = disabled_index;
                assert!(
                    !picker.delegate.selected_entry_can_create(cx),
                    "the footer create buttons are disabled for a disabled entry"
                );
                assert!(
                    !picker.delegate.can_select(disabled_index, window, cx),
                    "picker navigation skips the disabled create row"
                );
                picker.delegate.confirm(false, window, cx);
                picker.delegate.confirm(true, window, cx);
            });
        });
        cx.run_until_parked();

        assert!(!dismissed.get(), "confirming a disabled entry does nothing");
        assert!(open_dialog_form(&worktree_picker, &mut cx).is_none());
        let workspace = worktree_picker
            .read_with(&cx, |worktree_picker, cx| {
                worktree_picker.picker.read(cx).delegate.workspace.upgrade()
            })
            .expect("the workspace is open");
        workspace.read_with(&cx, |workspace, _| {
            assert!(workspace.active_worktree_creation().label.is_none());
        });
    }

    #[gpui::test]
    async fn test_enabled_named_create_entry_enables_footer_creation(cx: &mut TestAppContext) {
        let (_fs, worktree_picker, _repository, _worktree_path, mut cx) =
            init_worktree_picker_test(cx).await;
        let update_matches = worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker.delegate.show_footer = true;
                picker
                    .delegate
                    .update_matches("spike".to_string(), window, cx)
            })
        });
        update_matches.await;
        cx.run_until_parked();

        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                let enabled_index = picker
                    .delegate
                    .matches
                    .iter()
                    .position(|entry| {
                        matches!(
                            entry,
                            WorktreeEntry::CreateNamed {
                                disabled_reason: None,
                                ..
                            }
                        )
                    })
                    .expect("an unused name can create a worktree");
                picker.delegate.selected_index = enabled_index;
                assert!(
                    picker.delegate.selected_entry_can_create(cx),
                    "the footer create buttons are enabled for an enabled entry"
                );
                assert!(picker.delegate.can_select(enabled_index, window, cx));
            });
        });
    }

    #[gpui::test]
    async fn test_open_worktrees_are_grouped_under_section_header(cx: &mut TestAppContext) {
        init_test(cx);

        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/root"),
            json!({
                "project": {
                    ".git": {},
                    "file.txt": "buffer_text",
                },
                "worktrees": {},
            }),
        )
        .await;
        fs.set_head_for_repo(
            path!("/root/project/.git").as_ref(),
            &[("file.txt", "buffer_text".to_string())],
            "deadbeef",
        );

        let project = Project::test(fs.clone(), [path!("/root/project").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let repository = project.read_with(cx, |project, cx| {
            project.repositories(cx).values().next().unwrap().clone()
        });
        let second_worktree_path = PathBuf::from(path!("/root/worktrees/second-wt"));

        cx.update(|cx| {
            repository.update(cx, |repository, _| {
                repository.create_worktree(
                    git::repository::CreateWorktreeTarget::NewBranch {
                        branch_name: "second-wt".to_string(),
                        base_sha: Some("deadbeef".to_string()),
                    },
                    second_worktree_path.clone(),
                )
            })
        })
        .await
        .unwrap()
        .unwrap();

        // Open the second worktree as a visible worktree of the active project so
        // that two worktrees of the same repo are open in this window.
        project
            .update(cx, |project, cx| {
                project.create_worktree(&second_worktree_path, true, cx)
            })
            .await
            .unwrap();
        cx.executor().run_until_parked();

        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();

        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        let worktree_picker = cx.update(|window, cx| {
            cx.new(|cx| WorktreePicker::new(project, workspace.downgrade(), window, cx))
        });
        cx.run_until_parked();

        let project_path = PathBuf::from(path!("/root/project"));
        worktree_picker.update(&mut cx, |worktree_picker, cx| {
            worktree_picker.picker.update(cx, |picker, _| {
                let matches = &picker.delegate.matches;

                let header_index = matches
                    .iter()
                    .position(|entry| {
                        matches!(entry, WorktreeEntry::SectionHeader(label) if label.as_ref() == "This Window")
                    })
                    .expect("section header should be present when multiple worktrees are open");

                let grouped_paths: Vec<&Path> = matches[header_index + 1..]
                    .iter()
                    .map_while(|entry| match entry {
                        WorktreeEntry::Worktree { worktree, .. } => Some(worktree.path.as_path()),
                        _ => None,
                    })
                    .collect();

                assert!(
                    grouped_paths.contains(&project_path.as_path()),
                    "main worktree should be grouped under the header"
                );
                assert!(
                    grouped_paths.contains(&second_worktree_path.as_path()),
                    "second open worktree should be grouped under the header"
                );
            })
        });
    }

    #[gpui::test]
    async fn test_remove_open_worktree_workspace_from_window(cx: &mut TestAppContext) {
        init_test(cx);

        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/root"),
            json!({
                "project": {
                    ".git": {},
                    "file.txt": "buffer_text",
                },
                "worktrees": {},
            }),
        )
        .await;
        fs.set_head_for_repo(
            path!("/root/project/.git").as_ref(),
            &[("file.txt", "buffer_text".to_string())],
            "deadbeef",
        );

        let project = Project::test(fs.clone(), [path!("/root/project").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let repository = project.read_with(cx, |project, cx| {
            project.repositories(cx).values().next().unwrap().clone()
        });
        let worktree_path = PathBuf::from(path!("/root/worktrees/open-wt"));
        cx.update(|cx| {
            repository.update(cx, |repository, _| {
                repository.create_worktree(
                    git::repository::CreateWorktreeTarget::NewBranch {
                        branch_name: "open-wt".to_string(),
                        base_sha: Some("deadbeef".to_string()),
                    },
                    worktree_path.clone(),
                )
            })
        })
        .await
        .unwrap()
        .unwrap();

        let worktree_project = Project::test(fs.clone(), [worktree_path.as_path()], cx).await;
        cx.executor().run_until_parked();

        let main_group_key = project.read_with(cx, |project, cx| project.project_group_key(cx));
        let worktree_group_key =
            worktree_project.read_with(cx, |project, cx| project.project_group_key(cx));
        assert_eq!(
            main_group_key, worktree_group_key,
            "the worktree workspace should belong to the same project group as the main repo"
        );

        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let worktree_workspace = window_handle
            .update(cx, |multi_workspace, window, cx| {
                let worktree_workspace =
                    cx.new(|cx| Workspace::test_new(worktree_project.clone(), window, cx));
                multi_workspace.add(worktree_workspace.clone(), window, cx);
                worktree_workspace
            })
            .unwrap();

        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        let worktree_picker = cx.update(|window, cx| {
            cx.new(|cx| WorktreePicker::new(project, workspace.downgrade(), window, cx))
        });
        cx.run_until_parked();

        worktree_picker.update(&mut cx, |worktree_picker, cx| {
            worktree_picker.picker.update(cx, |picker, _| {
                assert!(
                    picker
                        .delegate
                        .project_worktree_paths
                        .contains(&worktree_path),
                    "the worktree should be considered open in this window"
                );
            })
        });

        worktree_picker.update_in(&mut cx, |worktree_picker, window, cx| {
            worktree_picker.picker.update(cx, |picker, cx| {
                picker
                    .delegate
                    .remove_worktree_from_window(&worktree_path, window, cx);
            })
        });
        cx.run_until_parked();

        window_handle
            .read_with(&cx, |multi_workspace, _| {
                assert!(
                    multi_workspace
                        .workspaces()
                        .all(|workspace| *workspace != worktree_workspace),
                    "the worktree workspace should be removed from the window"
                );
            })
            .unwrap();

        worktree_picker.update(&mut cx, |worktree_picker, cx| {
            worktree_picker.picker.update(cx, |picker, _| {
                assert!(
                    !picker
                        .delegate
                        .project_worktree_paths
                        .contains(&worktree_path),
                    "the worktree should no longer be considered open in this window"
                );
            })
        });

        assert!(
            repo_contains_worktree(&repository, &worktree_path, &mut cx).await,
            "removing the worktree from the window should not delete the git worktree"
        );
    }

    mod properties {
        use super::*;
        use proptest::prelude::*;
        use util::paths::PathStyle;

        proptest! {
            #![proptest_config(ProptestConfig {
                cases: 512,
                failure_persistence: None,
                ..ProptestConfig::default()
            })]

            #[test]
            fn a_name_the_picker_allows_never_leaves_the_worktree_directory(
                pieces in prop::collection::vec(
                    prop::sample::select(&["a", "b", "ветка", ".", "..", "/", "\\", " ", "-", ".a", "a."][..]),
                    1..8,
                ),
            ) {
                let name = worktree_name_from_query(&pieces.concat());
                let directory = Path::new("/worktrees/project");
                let escapes = PathStyle::Unix
                    .join_path(directory, &name)
                    .is_ok_and(|path| !path.starts_with(directory));
                let reason = create_named_disabled_reason(&name, false, &[], None);
                prop_assert!(
                    !escapes || reason.as_deref() == Some("A worktree name cannot contain . or .. folders"),
                    "{:?} escapes yet the picker allows it: {:?}",
                    name,
                    reason
                );
            }

            #[test]
            fn a_worktree_name_never_holds_a_space(query in "[a-z /.]{0,16}") {
                let name = worktree_name_from_query(&query);
                prop_assert!(!name.contains(' '));
                prop_assert_eq!(name.chars().count(), query.chars().count());
            }
        }
    }
}
