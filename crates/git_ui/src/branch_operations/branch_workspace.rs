use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use collections::{HashMap, HashSet};
use db::kvp::KeyValueStore;
use gpui::{App, AppContext as _, AsyncWindowContext, Context, Entity, EntityId};
use project::{
    Project,
    git_store::{GitStoreEvent, Repository, RepositoryEvent, RepositoryId},
    project_settings::ProjectSettings,
};
use serde::{Deserialize, Serialize};
use settings::Settings as _;
use util::ResultExt as _;
use workspace::{ItemHandle, Pane, SaveIntent, Workspace, item::ItemBufferKind};

use super::{BranchContext, BranchNotice};

const KEY_PREFIX: &str = "git_branch_workspace";
const ROLLBACK_LABEL: &str = "Rollback";

/// The editors IntelliJ's `BranchContextTracker` saves per branch: the files
/// open in the editor area, in tab order, and the selected one. `pane_group`
/// is the editor area as it was, with its sides, their sizes, the order of
/// the tabs, the pinned and the active ones, in the format a restart
/// restores from; `open_paths` and `active_path` are the same files as one
/// flat list, for sets saved by older versions and for the questions the
/// restore asks about paths.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BranchWorkspace {
    pub open_paths: Vec<PathBuf>,
    pub active_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane_group: Option<workspace::SerializedPaneGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub live_tabs: Vec<LiveTab>,
}

/// A tab that is not a file and so cannot be reopened from a path. Its place
/// in the pane group is held by a placeholder of this kind; on a restore the
/// tab that is open then takes the place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveTab {
    pub kind: String,
    #[serde(default = "max_usize")]
    pub pane_index: usize,
}

fn max_usize() -> usize {
    usize::MAX
}

/// What a checkout remembers between `branch_will_change` and
/// `branch_has_changed`: the files that were open when it started.
pub struct PendingBranchSwitch {
    open_before: Vec<PathBuf>,
}

fn watchers(cx: &App) -> Vec<Entity<BranchWorkspaceWatcher>> {
    cx.try_global::<Watchers>()
        .map(|watchers| watchers.0.values().cloned().collect())
        .unwrap_or_default()
}

/// Tells every window that has this repository open that Flint is switching it, so that none of
/// them saves the change as one from outside. Each window takes its own mark away when it sees the
/// new head.
fn mark_internal_switch(repository_path: &Path, cx: &mut App) {
    for watcher in watchers(cx) {
        watcher.update(cx, |watcher, _| {
            if watcher
                .heads
                .values()
                .any(|(path, _)| path == repository_path)
            {
                watcher.switching.insert(repository_path.to_path_buf());
            }
        });
    }
}

pub fn clear_pending_switch(repository_path: &Path, cx: &mut App) {
    for watcher in watchers(cx) {
        watcher.update(cx, |watcher, _| {
            watcher.switching.remove(repository_path);
        });
    }
}

#[derive(Default)]
struct Watchers(HashMap<EntityId, Entity<BranchWorkspaceWatcher>>);

impl gpui::Global for Watchers {}

/// Watches one workspace's repositories for a branch change made outside
/// Flint and saves the open files under the branch that was left. The tabs
/// themselves are left alone.
pub struct BranchWorkspaceWatcher {
    workspace: gpui::WeakEntity<Workspace>,
    project: Entity<Project>,
    heads: HashMap<RepositoryId, (PathBuf, Option<String>)>,
    switching: HashSet<PathBuf>,
    _subscription: Option<gpui::Subscription>,
}

pub fn init(cx: &mut App) {
    cx.observe_new(|workspace: &mut Workspace, _, cx| {
        BranchWorkspaceWatcher::register(workspace, cx);
    })
    .detach();
}

impl BranchWorkspaceWatcher {
    fn register(workspace: &mut Workspace, cx: &mut Context<Workspace>) {
        let project = workspace.project().clone();
        let workspace_handle = cx.entity().downgrade();
        let workspace_id = cx.entity_id();
        let git_store = project.read(cx).git_store().clone();
        let mut heads = HashMap::default();
        for (id, repository) in project.read(cx).repositories(cx).iter() {
            let (path, name) = {
                let repo_ref = repository.read(cx);
                (
                    repo_ref.work_directory_abs_path.to_path_buf(),
                    head_name_of(&repo_ref),
                )
            };
            heads.insert(*id, (path, name));
        }
        let watcher = cx.new(|_| Self {
            workspace: workspace_handle.clone(),
            project: project.clone(),
            heads,
            switching: HashSet::default(),
            _subscription: None,
        });
        let subscription = watcher.update(cx, |_watcher, cx| {
            cx.subscribe(&git_store, |this, _, event, cx| {
                this.handle_git_store_event(event, cx);
            })
        });
        watcher.update(cx, |watcher, _| {
            watcher._subscription = Some(subscription);
        });
        cx.default_global::<Watchers>()
            .0
            .insert(workspace_id, watcher);
        cx.on_release(move |_, cx| {
            if let Some(watchers) = cx.try_global::<Watchers>() {
                if watchers.0.contains_key(&workspace_id) {
                    cx.default_global::<Watchers>().0.remove(&workspace_id);
                }
            }
        })
        .detach();
    }

    fn handle_git_store_event(&mut self, event: &GitStoreEvent, cx: &mut Context<Self>) {
        match event {
            GitStoreEvent::RepositoryUpdated(id, RepositoryEvent::HeadChanged, _) => {
                self.on_head_changed(*id, cx);
            }
            GitStoreEvent::RepositoryUpdated(
                _,
                RepositoryEvent::StatusesChanged
                | RepositoryEvent::BranchListChanged
                | RepositoryEvent::StashEntriesChanged
                | RepositoryEvent::GitWorktreeListChanged
                | RepositoryEvent::PendingOpsChanged { .. }
                | RepositoryEvent::GraphEvent(..)
                | RepositoryEvent::ScanCompleted
                | RepositoryEvent::ScanError(_),
                _,
            ) => {}
            GitStoreEvent::RepositoryAdded | GitStoreEvent::ActiveRepositoryChanged(_) => {
                self.sync_heads(cx);
            }
            GitStoreEvent::RepositoryRemoved(id) => {
                self.remove_head(*id);
            }
            GitStoreEvent::IndexWriteError(_)
            | GitStoreEvent::JobsUpdated
            | GitStoreEvent::ConflictsUpdated
            | GitStoreEvent::GlobalConfigurationUpdated
            | GitStoreEvent::DiffBaseChanged(_)
            | GitStoreEvent::ConsoleUpdated => {}
        }
    }

    fn sync_heads(&mut self, cx: &mut Context<Self>) {
        let repositories: Vec<(RepositoryId, Entity<Repository>)> = self
            .project
            .read(cx)
            .repositories(cx)
            .iter()
            .map(|(id, repository)| (*id, repository.clone()))
            .collect();
        for (id, repository) in repositories {
            let (path, name) = {
                let repo_ref = repository.read(cx);
                (
                    repo_ref.work_directory_abs_path.to_path_buf(),
                    head_name_of(&repo_ref),
                )
            };
            self.heads.entry(id).or_insert((path, name));
        }
    }

    fn remove_head(&mut self, id: RepositoryId) {
        if let Some((path, _)) = self.heads.remove(&id) {
            self.switching.remove(&path);
        }
    }

    fn on_head_changed(&mut self, id: RepositoryId, cx: &mut Context<Self>) {
        let Some(repository) = self.project.read(cx).repositories(cx).get(&id).cloned() else {
            self.heads.remove(&id);
            return;
        };
        let (repo_path, new_head) = {
            let repo_ref = repository.read(cx);
            (
                repo_ref.work_directory_abs_path.to_path_buf(),
                head_name_of(&repo_ref),
            )
        };
        let previous = self
            .heads
            .insert(id, (repo_path.clone(), new_head.clone()))
            .and_then(|(_, name)| name);
        let (Some(previous), Some(new_name)) = (previous, new_head) else {
            return;
        };
        // A scan with the same head, such as after a commit, leaves the mark for the one that
        // reports the switch.
        if previous == new_name || self.switching.remove(&repo_path) {
            return;
        }
        if !restore_enabled(cx) {
            return;
        }
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        // This runs from a repository event, without a window, so the sides
        // cannot be spelled out here; the flat list is saved, and the next
        // checkout in Flint saves the sides again.
        let snapshot = capture_flat(workspace.read(cx), cx);
        let context = BranchContext::new(self.workspace.clone(), repository);
        save(&context, &previous, &snapshot, cx);
    }
}

fn head_name_of(repository: &Repository) -> Option<String> {
    match &repository.branch {
        Some(branch) => Some(branch.name().to_string()),
        None => repository
            .head_commit
            .as_ref()
            .map(|commit| commit.sha.to_string()),
    }
}

pub fn restored_message(branch: &str) -> String {
    format!("Workspace associated with branch '{branch}' has been restored")
}

fn storage_key(repository_path: &Path, branch: &str) -> String {
    format!("{KEY_PREFIX}:{}:{branch}", repository_path.display())
}

fn restore_enabled(cx: &App) -> bool {
    ProjectSettings::get_global(cx)
        .git
        .restore_workspace_on_branch_switch
}

fn single_file_path(item: &dyn ItemHandle, project: &Project, cx: &App) -> Option<PathBuf> {
    if item.buffer_kind(cx) != ItemBufferKind::Singleton {
        return None;
    }
    let project_path = item.project_path(cx)?;
    project.absolute_path(&project_path, cx)
}

pub fn capture(workspace: &Workspace, window: &mut gpui::Window, cx: &App) -> BranchWorkspace {
    let mut snapshot = capture_flat(workspace, cx);
    if workspace.database_id().is_some() {
        let (pane_group, live_tabs) = capture_group(workspace, window, cx);
        snapshot.pane_group = pane_group;
        snapshot.live_tabs = live_tabs;
    }
    snapshot
}

/// The files and the selected one, without the sides. Used where there is
/// no window to spell the sides out with.
fn capture_flat(workspace: &Workspace, cx: &App) -> BranchWorkspace {
    let project = workspace.project().read(cx);
    let mut open_paths = Vec::new();
    for pane in workspace.panes() {
        for item in pane.read(cx).items() {
            let Some(path) = single_file_path(item.as_ref(), &project, cx) else {
                continue;
            };
            if !open_paths.contains(&path) {
                open_paths.push(path);
            }
        }
    }
    let active_path = workspace
        .active_item(cx)
        .and_then(|item| single_file_path(item.as_ref(), &project, cx));
    BranchWorkspace {
        open_paths,
        active_path,
        pane_group: None,
        live_tabs: Vec::new(),
    }
}

/// The center group with placeholders where the tabs that are not files are,
/// so their place survives. A placeholder carries the kind of the tab that
/// belongs there; the tab itself stays open as it is and is moved into the
/// restored side, see `restore_pane_group`.
fn capture_group(
    workspace: &Workspace,
    window: &mut gpui::Window,
    cx: &App,
) -> (Option<workspace::SerializedPaneGroup>, Vec<LiveTab>) {
    let mut live_tabs = Vec::new();
    let group = workspace.capture_center_group(window, cx);
    let filtered = filter_group(group, cx, &mut live_tabs, &mut 0);
    (Some(filtered), live_tabs)
}

/// Ways a tab that is not a file is held back from the saved group, so the
/// tab itself stays open where it is instead of being spelled out again on
/// the other branch. File tabs keep their place; the others are noted in
/// `live_tabs` with the side they were in, and a side that held only such
/// tabs keeps a placeholder of the first one, so its size survives.
fn filter_group(
    group: workspace::SerializedPaneGroup,
    cx: &App,
    live_tabs: &mut Vec<LiveTab>,
    pane_index: &mut usize,
) -> workspace::SerializedPaneGroup {
    match group {
        workspace::SerializedPaneGroup::Group {
            axis,
            flexes,
            children,
        } => workspace::SerializedPaneGroup::Group {
            axis,
            flexes,
            children: children
                .into_iter()
                .map(|child| filter_group(child, cx, live_tabs, pane_index))
                .collect(),
        },
        workspace::SerializedPaneGroup::Pane(pane) => {
            let this_index = *pane_index;
            *pane_index += 1;
            let original_pinned = pane.pinned_count;
            let mut pinned_count = pane.pinned_count;
            let mut seen_pinned = 0usize;
            let mut children = Vec::new();
            let mut placeholder: Option<workspace::SerializedItem> = None;
            for item in pane.children {
                let was_pinned = seen_pinned < original_pinned;
                if was_pinned {
                    seen_pinned += 1;
                }
                if item.kind.as_ref() == "Editor" {
                    children.push(item);
                } else {
                    live_tabs.push(LiveTab {
                        kind: item.kind.to_string(),
                        pane_index: this_index,
                    });
                    if was_pinned {
                        pinned_count = pinned_count.saturating_sub(1);
                    }
                    if placeholder.is_none() {
                        placeholder = Some(workspace::SerializedItem {
                            kind: item.kind.clone(),
                            item_id: item.item_id,
                            active: false,
                            preview: false,
                        });
                    }
                }
            }
            if children.is_empty()
                && let Some(placeholder) = placeholder
            {
                children.push(placeholder);
                pinned_count = pinned_count.min(children.len());
            }
            let pinned_count = pinned_count.min(children.len());
            workspace::SerializedPaneGroup::Pane(workspace::SerializedPane {
                active: pane.active,
                children,
                pinned_count,
            })
        }
    }
}

/// The files with no file left, in the order they were saved.
async fn missing_files(
    workspace: &Entity<Workspace>,
    open_paths: &[PathBuf],
    cx: &mut AsyncWindowContext,
) -> Vec<PathBuf> {
    let mut missing = Vec::new();
    for path in open_paths {
        if is_removed(workspace, path, cx).await {
            missing.push(path.clone());
        }
    }
    missing
}

/// Leaves `path` out of the saved sides, the flat list and the active file,
/// so the rest restores without it. `ids` are the item ids saved for `path`:
/// the group names editors only by that id.
fn prune_missing(saved: &mut BranchWorkspace, path: &Path, ids: &HashSet<u64>) {
    if let Some(group) = saved.pane_group.take() {
        saved.pane_group = Some(prune_group(group, path, ids));
    }
    saved.open_paths.retain(|candidate| candidate != path);
    if saved.active_path.as_deref() == Some(path) {
        saved.active_path = None;
    }
}

/// The item ids saved for each file, so a group can be pruned by path: the
/// group names editors only by the id they had when saved.
fn item_paths_by_path(workspace: &Workspace, cx: &App) -> HashMap<PathBuf, HashSet<u64>> {
    let paths = item_paths(workspace, cx);
    let mut by_path: HashMap<PathBuf, HashSet<u64>> = HashMap::default();
    for (id, path) in paths {
        by_path.entry(path).or_default().insert(id);
    }
    by_path
}

/// The saved editors `ids` by item id, so a group can be pruned by path:
/// the group names editors only by the id they had when saved.
fn item_paths(workspace: &Workspace, cx: &App) -> HashMap<u64, PathBuf> {
    let project = workspace.project().read(cx);
    let mut paths = HashMap::default();
    for pane in workspace.panes() {
        for item in pane.read(cx).items() {
            if let Some(path) = single_file_path(item.as_ref(), &project, cx) {
                paths.insert(item.item_id().as_u64(), path);
            }
        }
    }
    paths
}

fn prune_group(
    group: workspace::SerializedPaneGroup,
    path: &Path,
    ids: &HashSet<u64>,
) -> workspace::SerializedPaneGroup {
    match group {
        workspace::SerializedPaneGroup::Group {
            axis,
            flexes,
            children,
        } => {
            let child_count = children.len();
            let kept: Vec<_> = children
                .into_iter()
                .map(|child| prune_group(child, path, ids))
                .filter(|child| group_has_tabs(child))
                .collect();
            let flexes = if kept.len() == child_count {
                flexes
            } else {
                None
            };
            if kept.len() == 1 {
                match kept.into_iter().next() {
                    Some(only) => only,
                    None => {
                        workspace::SerializedPaneGroup::Pane(workspace::SerializedPane::default())
                    }
                }
            } else {
                workspace::SerializedPaneGroup::Group {
                    axis,
                    flexes,
                    children: kept,
                }
            }
        }
        workspace::SerializedPaneGroup::Pane(mut pane) => {
            let original_pinned = pane.pinned_count;
            let mut pinned_count = pane.pinned_count;
            let mut seen_pinned = 0usize;
            pane.children.retain(|item| {
                let drop = item.kind.as_ref() == "Editor" && ids.contains(&item.item_id);
                if drop {
                    let was_pinned = seen_pinned < original_pinned;
                    if was_pinned {
                        pinned_count = pinned_count.saturating_sub(1);
                    }
                }
                if seen_pinned < original_pinned {
                    seen_pinned += 1;
                }
                !drop
            });
            pane.pinned_count = pinned_count.min(pane.children.len());
            if pane
                .children
                .iter()
                .all(|item| item.kind.as_ref() != "Editor")
                && pane.children.iter().all(|item| !item.active)
            {
                if let Some(first) = pane.children.first_mut() {
                    first.active = true;
                }
            }
            workspace::SerializedPaneGroup::Pane(pane)
        }
    }
}

fn group_has_tabs(group: &workspace::SerializedPaneGroup) -> bool {
    match group {
        workspace::SerializedPaneGroup::Group { children, .. } => {
            children.iter().any(group_has_tabs)
        }
        workspace::SerializedPaneGroup::Pane(pane) => !pane.children.is_empty(),
    }
}

/// The files opened while the checkout ran: they belong to no saved workspace,
/// so a restore keeps them open like IntelliJ does.
pub fn opened_during_checkout(open_before: &[PathBuf], open_now: &[PathBuf]) -> Vec<PathBuf> {
    open_now
        .iter()
        .filter(|path| !open_before.contains(path))
        .cloned()
        .collect()
}

/// The tabs that were open before the restore and were closed by it because
/// the saved workspace restored to does not have them either.
fn closed_tabs_not_in_saved(
    open_before_restore: &[PathBuf],
    saved: &BranchWorkspace,
    opened_during: &[PathBuf],
) -> Vec<PathBuf> {
    open_before_restore
        .iter()
        .filter(|path| !saved.open_paths.contains(path) && !opened_during.contains(path))
        .cloned()
        .collect()
}

fn head_name(context: &BranchContext, cx: &App) -> Option<String> {
    let repository = context.repository.read(cx);
    match &repository.branch {
        Some(branch) => Some(branch.name().to_string()),
        None => repository
            .head_commit
            .as_ref()
            .map(|commit| commit.sha.to_string()),
    }
}

/// Saves the open editors under the branch being left, before the checkout,
/// marking it internal so the watcher leaves it alone while it runs.
pub fn branch_will_change(
    context: &BranchContext,
    window: &mut gpui::Window,
    cx: &mut App,
) -> Option<PendingBranchSwitch> {
    let workspace = context.workspace.upgrade()?;
    let snapshot = capture(workspace.read(cx), window, cx);
    let open_before = snapshot.open_paths.clone();
    if let Some(branch) = head_name(context, cx) {
        save(context, &branch, &snapshot, cx);
    }
    let repository_path = context
        .repository
        .read(cx)
        .work_directory_abs_path
        .to_path_buf();
    mark_internal_switch(&repository_path, cx);
    Some(PendingBranchSwitch { open_before })
}

fn save(context: &BranchContext, branch: &str, snapshot: &BranchWorkspace, cx: &mut App) {
    let repository_path = context.repository_path(cx);
    let key = storage_key(&repository_path, branch);
    let failure = format!(
        "could not save the open files of branch {branch} in {}",
        repository_path.display()
    );
    let Some(value) = serde_json::to_string(snapshot)
        .context(failure.clone())
        .log_err()
    else {
        return;
    };
    let store = KeyValueStore::global(cx);
    db::write_and_log(cx, move || async move {
        store.write_kvp(key, value).await.context(failure)
    });
}

fn load(context: &BranchContext, branch: &str, cx: &App) -> Option<BranchWorkspace> {
    let key = storage_key(&context.repository.read(cx).work_directory_abs_path, branch);
    let stored = KeyValueStore::global(cx)
        .read_kvp(&key)
        .log_err()
        .flatten()?;
    serde_json::from_str(&stored).log_err()
}

/// Replaces the open editors with the ones saved for `branch` after a checkout
/// and offers to roll the replacement back.
pub async fn branch_has_changed(
    context: &BranchContext,
    pending: Option<PendingBranchSwitch>,
    branch: &str,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let Some(pending) = pending else {
        return Ok(());
    };
    // The mark stays until the watcher takes it when the scan reports the new head.
    restore_branch_workspace(context, &pending, branch, cx).await
}

async fn restore_branch_workspace(
    context: &BranchContext,
    pending: &PendingBranchSwitch,
    branch: &str,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let Some(mut saved) = cx.update(|_, app| {
        if restore_enabled(app) {
            load(context, branch, app)
        } else {
            None
        }
    })?
    else {
        return Ok(());
    };
    let Some(workspace) = context.workspace.upgrade() else {
        return Ok(());
    };
    let before_restore = cx.update(|window, app| capture(workspace.read(app), window, app))?;
    let opened_during = opened_during_checkout(&pending.open_before, &before_restore.open_paths);
    // Like IntelliJ's `BranchContextTracker.switchContext`, a file opened during the checkout
    // keeps the selection when it was the selected one.
    let active_path = before_restore
        .active_path
        .clone()
        .filter(|path| opened_during.contains(path))
        .or_else(|| saved.active_path.clone());

    let missing = if saved.pane_group.is_some() {
        let missing = missing_files(&workspace, &saved.open_paths, cx).await;
        let ids = cx.update(|_, app| item_paths_by_path(workspace.read(app), app))?;
        for path in &missing {
            let path_ids = ids.get(path).cloned().unwrap_or_default();
            prune_missing(&mut saved, path, &path_ids);
        }
        restore_pane_group(&workspace, &saved, &opened_during, cx).await
    } else {
        apply(
            &workspace,
            &saved,
            &opened_during,
            active_path.as_deref(),
            cx,
        )
        .await?
    };

    let rollback_workspace = workspace.downgrade();
    let mut message = restored_message(branch);
    if !missing.is_empty() {
        let names = missing
            .iter()
            .filter_map(|path| path.file_name())
            .map(|name| name.to_string_lossy())
            .collect::<Vec<_>>();
        message = format!(
            "{message}\nNot reopened, no longer on disk: {}",
            names.join(", ")
        );
    }
    let closed_unrestored =
        closed_tabs_not_in_saved(&before_restore.open_paths, &saved, &opened_during);
    // The notice stays until closed only when the restore closed a tab that
    // no saved set has: closing one can only be undone from it.
    let mut notice = BranchNotice::info(message);
    notice.stays_until_closed = !closed_unrestored.is_empty();
    let notice = notice.action(ROLLBACK_LABEL, move |window, cx| {
        let Some(workspace) = rollback_workspace.upgrade() else {
            return;
        };
        let before_restore = before_restore.clone();
        window
            .spawn(cx, async move |cx| {
                rollback(&workspace, &before_restore, cx).await;
            })
            .detach();
    });
    cx.update(|_, app| context.notify(notice, app))?;
    Ok(())
}

async fn rollback(
    workspace: &Entity<Workspace>,
    before_restore: &BranchWorkspace,
    cx: &mut AsyncWindowContext,
) {
    if before_restore.pane_group.is_some() {
        let mut target = before_restore.clone();
        let missing = missing_files(workspace, &target.open_paths, cx).await;
        let ids = cx
            .update(|_, app| item_paths_by_path(workspace.read(app), app))
            .unwrap_or_default();
        for path in &missing {
            let path_ids = ids.get(path).cloned().unwrap_or_default();
            prune_missing(&mut target, path, &path_ids);
        }
        restore_pane_group(workspace, &target, &[], cx).await;
    } else {
        let active_path = before_restore.active_path.clone();
        apply(workspace, before_restore, &[], active_path.as_deref(), cx)
            .await
            .log_err();
    }
}

fn items_to_close(
    workspace: &Workspace,
    keep: &HashSet<PathBuf>,
    cx: &App,
) -> Vec<(Entity<Pane>, EntityId)> {
    let project = workspace.project().read(cx);
    let mut items = Vec::new();
    for pane in workspace.panes() {
        for item in pane.read(cx).items() {
            let Some(path) = single_file_path(item.as_ref(), &project, cx) else {
                continue;
            };
            if !keep.contains(&path) {
                items.push((pane.clone(), item.item_id()));
            }
        }
    }
    items
}

async fn apply(
    workspace: &Entity<Workspace>,
    target: &BranchWorkspace,
    also_open: &[PathBuf],
    active_path: Option<&Path>,
    cx: &mut AsyncWindowContext,
) -> Result<Vec<PathBuf>> {
    let keep: HashSet<PathBuf> = target.open_paths.iter().chain(also_open).cloned().collect();
    let closing = workspace.update_in(cx, |workspace, window, cx| {
        items_to_close(workspace, &keep, cx)
            .into_iter()
            .map(|(pane, item_id)| {
                pane.update(cx, |pane, cx| {
                    pane.close_item_by_id(item_id, SaveIntent::Close, window, cx)
                })
            })
            .collect::<Vec<_>>()
    })?;
    for close in closing {
        close.await.log_err();
    }

    let to_open = target
        .open_paths
        .iter()
        .chain(also_open)
        .cloned()
        .collect::<Vec<_>>();
    let mut missing = Vec::new();
    for path in to_open {
        if is_removed(workspace, &path, cx).await {
            missing.push(path);
            continue;
        }
        let focus = active_path == Some(path.as_path());
        open(workspace, &path, focus, cx).await;
    }
    if let Some(active) = active_path.filter(|active| !missing.iter().any(|path| path == active)) {
        open(workspace, active, true, cx).await;
    }
    Ok(missing)
}

/// Whether `path` has no file left. Opening it would make an empty new buffer, which Save would
/// write there, or bring back a deleted one that something still holds. A tab that is still open
/// stays as it is. The file system is asked directly: a buffer loaded for a
/// file that a checkout has just brought back can still report the state it
/// had while the file was gone.
async fn is_removed(
    workspace: &Entity<Workspace>,
    path: &Path,
    cx: &mut AsyncWindowContext,
) -> bool {
    let Some((is_open, fs)) = workspace
        .update_in(cx, |workspace, _, cx| {
            let project = workspace.project().read(cx);
            let is_open = workspace
                .items(cx)
                .any(|item| single_file_path(item.as_ref(), &project, cx).as_deref() == Some(path));
            (is_open, workspace.app_state().fs.clone())
        })
        .log_err()
    else {
        return false;
    };
    if is_open {
        return false;
    }
    // A path that can't be read is left to `open`, which reports why.
    fs.metadata(path)
        .await
        .with_context(|| format!("could not look for {}", path.display()))
        .log_err()
        .is_some_and(|metadata| metadata.is_none())
}

async fn open(
    workspace: &Entity<Workspace>,
    path: &Path,
    focus: bool,
    cx: &mut AsyncWindowContext,
) {
    let opening = workspace.update_in(cx, |workspace, window, cx| {
        let project_path = workspace.project().read(cx).find_project_path(path, cx)?;
        Some(workspace.open_path(project_path, None, focus, window, cx))
    });
    match opening {
        Ok(Some(task)) => {
            task.await.log_err();
        }
        Ok(None) => {}
        Err(error) => log::error!("could not restore {}: {error:#}", path.display()),
    }
}

/// Restores the saved sides: the files come back through the restart format,
/// the tabs that stayed open are moved into the sides of the other branch,
/// and the files opened during the checkout stay open after them.
async fn restore_pane_group(
    workspace: &Entity<Workspace>,
    saved: &BranchWorkspace,
    opened_during: &[PathBuf],
    cx: &mut AsyncWindowContext,
) -> Vec<PathBuf> {
    let Some(group) = saved.pane_group.clone() else {
        return Vec::new();
    };
    let flushed = workspace
        .update_in(cx, |workspace, window, cx| {
            workspace.flush_serialization(window, cx)
        })
        .log_err();
    if let Some(task) = flushed {
        task.await;
    }
    let keep = take_live_tabs(workspace, saved, cx);
    let replaced =
        workspace::Workspace::replace_center_group(group, keep, workspace.downgrade(), cx)
            .await
            .log_err()
            .unwrap_or(false);
    if !replaced {
        return Vec::new();
    }
    for path in opened_during {
        open(workspace, path, false, cx).await;
    }
    Vec::new()
}

/// The tabs that are not files, held out of the sides so the restore can put
/// them back where the save held them. The tab itself stays as it is. A tab
/// whose kind the save does not hold is left where it is.
fn take_live_tabs(
    workspace: &Entity<Workspace>,
    saved: &BranchWorkspace,
    cx: &mut AsyncWindowContext,
) -> Vec<(Box<dyn ItemHandle>, usize)> {
    workspace
        .update_in(cx, |workspace, window, cx| {
            let mut taken = Vec::new();
            let mut used = vec![false; saved.live_tabs.len()];
            for pane in workspace.panes().to_vec() {
                let live: Vec<_> = pane
                    .read(cx)
                    .items()
                    .filter(|item| item.buffer_kind(cx) != ItemBufferKind::Singleton)
                    .map(|item| item.boxed_clone())
                    .collect();
                for item in live {
                    let kind = item
                        .to_serializable_item_handle(cx)
                        .map(|handle| handle.serialized_item_kind().to_string());
                    let Some(kind) = kind else { continue };
                    let position = saved
                        .live_tabs
                        .iter()
                        .enumerate()
                        .find(|(index, tab)| !used[*index] && tab.kind == kind)
                        .map(|(index, _)| index);
                    let pane_index = match position {
                        Some(position) => {
                            used[position] = true;
                            saved.live_tabs[position].pane_index
                        }
                        None => usize::MAX,
                    };
                    pane.update(cx, |pane, cx| {
                        pane.remove_item(item.item_id(), false, false, window, cx)
                    });
                    taken.push((item, pane_index));
                }
            }
            taken
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::{checkout, operation_tests::Fixture};
    use super::*;
    use crate::branch_refs::RefTarget;
    use crate::project_diff::ProjectDiff;
    use git::status::StatusCode;
    use gpui::{TestAppContext, VisualContext as _};
    use std::time::Duration;
    use workspace::Item as _;
    use zed_actions::git::ViewUncommittedChanges;

    fn tab_titles(fixture: &Fixture) -> Vec<String> {
        fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
            workspace
                .items(cx)
                .map(|item| item.tab_content_text(0, cx).to_string())
                .collect()
        })
    }

    fn current_branch(fixture: &Fixture) -> Option<String> {
        fixture
            .context
            .repository
            .read_with(&fixture.cx, |repository, _| {
                repository
                    .branch
                    .as_ref()
                    .map(|branch| branch.name().to_string())
            })
    }

    #[gpui::test]
    async fn switching_branches_restores_uncommitted_changes_as_a_diff_tab(
        cx: &mut TestAppContext,
    ) {
        let mut fixture = Fixture::open(cx, |_, _| {}).await;
        assert_eq!(current_branch(&fixture).as_deref(), Some("main"));
        fixture.run(|context, window, cx| {
            checkout::checkout(context, RefTarget::local("topic"), window, cx)
        });
        assert_eq!(current_branch(&fixture).as_deref(), Some("topic"));
        fixture.run(|context, window, cx| {
            checkout::checkout(context, RefTarget::local("main"), window, cx)
        });
        assert_eq!(current_branch(&fixture).as_deref(), Some("main"));
        assert!(
            fixture
                .notice_texts()
                .contains(&(None, restored_message("main"))),
            "{:?}",
            fixture.notice_texts()
        );

        fixture
            .fs
            .insert_file(Path::new("/project/draft.txt"), b"draft changed\n".to_vec())
            .await;
        fixture.cx.run_until_parked();
        fixture.fs.set_status_for_repo(
            Path::new("/project/.git"),
            &[("draft.txt", StatusCode::Modified.worktree())],
        );
        fixture.cx.run_until_parked();

        fixture.open_file("a.txt");
        fixture.workspace.update(&mut fixture.cx, |workspace, cx| {
            ProjectDiff::register(workspace, cx);
        });
        fixture.cx.focus(&fixture.workspace);
        fixture.cx.dispatch_action(ViewUncommittedChanges);

        let project_diff = fixture
            .workspace
            .read_with(&fixture.cx, |workspace, cx| {
                workspace.items_of_type::<ProjectDiff>(cx).next()
            })
            .expect("Uncommitted Changes is open");
        let excerpts = project_diff.read_with(&fixture.cx, |diff, cx| diff.excerpt_file_paths(cx));
        assert!(
            excerpts.iter().any(|path| path.ends_with("draft.txt")),
            "{excerpts:?}"
        );
        fixture.cx.focus(&project_diff);
        let draft_path = fixture
            .workspace
            .read_with(&fixture.cx, |workspace, cx| {
                workspace
                    .project()
                    .read(cx)
                    .find_project_path(Path::new("/project/draft.txt"), cx)
            })
            .expect("draft.txt belongs to the project");
        project_diff.update_in(&mut fixture.cx, |diff, window, cx| {
            diff.move_to_project_path(&draft_path, window, cx);
        });
        fixture.cx.run_until_parked();
        let cursor_path =
            project_diff.read_with(&fixture.cx, |diff, cx| diff.active_project_path(cx));
        assert_eq!(cursor_path, Some(draft_path.clone()));

        let before = tab_titles(&fixture);
        assert!(before.contains(&"a.txt".to_string()), "{before:?}");
        assert!(
            before.contains(&"Uncommitted Changes".to_string()),
            "{before:?}"
        );
        assert!(!before.contains(&"draft.txt".to_string()), "{before:?}");

        fixture.run(|context, window, cx| {
            checkout::checkout(context, RefTarget::local("topic"), window, cx)
        });
        assert_eq!(current_branch(&fixture).as_deref(), Some("topic"));
        let away = tab_titles(&fixture);
        assert!(!away.contains(&"a.txt".to_string()), "{away:?}");
        fixture.run(|context, window, cx| {
            checkout::checkout(context, RefTarget::local("main"), window, cx)
        });
        assert_eq!(current_branch(&fixture).as_deref(), Some("main"));

        let after = tab_titles(&fixture);
        let diff_tabs = fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
            workspace.items_of_type::<ProjectDiff>(cx).count()
        });
        assert_eq!(diff_tabs, 1, "{after:?}");
        assert!(
            after.contains(&"Uncommitted Changes".to_string()),
            "{after:?}"
        );
        assert!(after.contains(&"a.txt".to_string()), "{after:?}");
        assert!(!after.contains(&"draft.txt".to_string()), "{after:?}");
    }

    #[test]
    fn the_restored_notice_quotes_the_branch_like_intellij() {
        assert_eq!(
            restored_message("feature"),
            "Workspace associated with branch 'feature' has been restored"
        );
    }

    #[test]
    fn files_opened_during_the_checkout_are_the_ones_not_open_before() {
        let before = vec![PathBuf::from("/a.rs"), PathBuf::from("/b.rs")];
        let now = vec![
            PathBuf::from("/b.rs"),
            PathBuf::from("/c.rs"),
            PathBuf::from("/a.rs"),
        ];
        assert_eq!(
            opened_during_checkout(&before, &now),
            vec![PathBuf::from("/c.rs")]
        );
        assert!(opened_during_checkout(&now, &before).is_empty());
    }

    #[test]
    fn workspaces_are_stored_per_repository_and_branch() {
        assert_ne!(
            storage_key(Path::new("/one"), "main"),
            storage_key(Path::new("/two"), "main")
        );
        assert_ne!(
            storage_key(Path::new("/one"), "main"),
            storage_key(Path::new("/one"), "feature")
        );
    }

    #[gpui::test]
    async fn the_rollback_notice_stays_until_closed_when_the_restore_closes_a_tab(
        cx: &mut TestAppContext,
    ) {
        let mut fixture = Fixture::open(cx, |_, _| {}).await;
        fixture.open_file("a.txt");

        fixture.run(|context, window, cx| {
            checkout::checkout(context, RefTarget::local("topic"), window, cx)
        });
        fixture.close_file("a.txt");
        fixture.open_file("b.txt");

        fixture.run(|context, window, cx| {
            checkout::checkout(context, RefTarget::local("main"), window, cx)
        });
        assert_eq!(fixture.open_file_names(), vec!["a.txt".to_string()]);
        let restored = "Workspace associated with branch 'main' has been restored";
        assert!(
            fixture
                .notice_texts()
                .contains(&(None, restored.to_string())),
            "{:?}",
            fixture.notice_texts()
        );

        // The restore closed `b.txt`, which the saved workspace for `main` does
        // not have, so the notice outlives the usual dismiss delay.
        fixture.cx.executor().advance_clock(Duration::from_secs(30));
        fixture.cx.run_until_parked();
        assert!(
            fixture
                .notice_texts()
                .contains(&(None, restored.to_string())),
            "{:?}",
            fixture.notice_texts()
        );
        fixture.click_action(restored, "Rollback");
        assert_eq!(fixture.open_file_names(), vec!["b.txt".to_string()]);
    }

    #[gpui::test]
    async fn the_restored_notice_dismisses_when_the_restore_closes_nothing(
        cx: &mut TestAppContext,
    ) {
        let mut fixture = Fixture::open(cx, |_, _| {}).await;
        fixture.open_file("a.txt");
        fixture.open_file("b.txt");

        fixture.run(|context, window, cx| {
            checkout::checkout(context, RefTarget::local("topic"), window, cx)
        });
        fixture.close_file("a.txt");
        assert_eq!(fixture.open_file_names(), vec!["b.txt".to_string()]);

        fixture.run(|context, window, cx| {
            checkout::checkout(context, RefTarget::local("main"), window, cx)
        });
        assert_eq!(
            fixture.open_file_names(),
            vec!["b.txt".to_string(), "a.txt".to_string()]
        );
        let restored = "Workspace associated with branch 'main' has been restored";
        assert!(
            fixture
                .notice_texts()
                .contains(&(None, restored.to_string())),
            "{:?}",
            fixture.notice_texts()
        );

        fixture.cx.executor().advance_clock(Duration::from_secs(30));
        fixture.cx.run_until_parked();
        assert!(
            !fixture
                .notice_texts()
                .contains(&(None, restored.to_string())),
            "{:?}",
            fixture.notice_texts()
        );
    }

    fn watched(fixture: &mut Fixture) {
        fixture.workspace.update(&mut fixture.cx, |workspace, cx| {
            BranchWorkspaceWatcher::register(workspace, cx)
        });
    }

    fn switch_outside(fixture: &mut Fixture, branch: &str) {
        fixture
            .fs
            .set_branch_name(Path::new("/project/.git"), Some(branch));
        fixture.cx.run_until_parked();
    }

    fn saved(fixture: &mut Fixture, branch: &str) -> Option<Vec<PathBuf>> {
        let context = fixture.context.clone();
        fixture
            .cx
            .update(|_, cx| load(&context, branch, cx))
            .map(|saved| saved.open_paths)
    }

    fn project_files(names: &[&str]) -> Vec<PathBuf> {
        names
            .iter()
            .map(|name| Path::new("/project").join(name))
            .collect()
    }

    #[gpui::test]
    async fn a_scan_with_an_unchanged_head_does_not_end_the_checkout_of_flint(
        cx: &mut TestAppContext,
    ) {
        let mut fixture = Fixture::open(cx, |_, _| {}).await;
        watched(&mut fixture);
        fixture.open_file("a.txt");
        let context = fixture.context.clone();
        fixture
            .cx
            .update(|window, cx| branch_will_change(&context, window, cx))
            .expect("the workspace is open");
        fixture.fs.set_head_for_repo(
            Path::new("/project/.git"),
            &[("a.txt", "a".to_string())],
            "another-commit",
        );
        fixture.cx.run_until_parked();
        fixture.open_file("b.txt");

        switch_outside(&mut fixture, "topic");

        assert_eq!(saved(&mut fixture, "main"), Some(project_files(&["a.txt"])));
    }

    #[gpui::test]
    async fn a_checkout_in_one_window_is_not_saved_again_by_another(cx: &mut TestAppContext) {
        let mut fixture = Fixture::open(cx, |_, _| {}).await;
        watched(&mut fixture);
        let project =
            Project::test(fixture.fs.clone(), [Path::new("/project")], &mut fixture.cx).await;
        let second = fixture.cx.add_window(|window, cx| {
            workspace::MultiWorkspace::test_new(project.clone(), window, cx)
        });
        let second = second
            .read_with(&fixture.cx, |windows, _| windows.workspace().clone())
            .expect("the second window is open");
        second.update(&mut fixture.cx, |workspace, cx| {
            BranchWorkspaceWatcher::register(workspace, cx)
        });
        fixture.cx.run_until_parked();
        fixture.open_file("a.txt");

        fixture.run(|context, window, cx| {
            checkout::checkout(context, RefTarget::local("topic"), window, cx)
        });

        assert_eq!(saved(&mut fixture, "main"), Some(project_files(&["a.txt"])));
    }

    #[gpui::test]
    async fn an_outside_checkout_saves_nothing_when_restoring_is_off(cx: &mut TestAppContext) {
        let mut fixture = Fixture::open(cx, |_, _| {}).await;
        fixture.update_settings(|settings| {
            settings
                .git
                .get_or_insert_default()
                .restore_workspace_on_branch_switch = Some(false);
        });
        watched(&mut fixture);
        fixture.open_file("a.txt");

        switch_outside(&mut fixture, "topic");

        assert_eq!(saved(&mut fixture, "main"), None);
        assert_eq!(fixture.open_file_names(), vec!["a.txt".to_string()]);
    }

    #[gpui::test]
    async fn a_checkout_that_keeps_the_branch_shows_no_restored_notice(cx: &mut TestAppContext) {
        let mut fixture = Fixture::open(cx, |_, _| {}).await;
        fixture.open_file("a.txt");

        fixture.run(|context, window, cx| {
            let request = checkout::CreateBranchRequest {
                name: "main".to_string(),
                start: "main".to_string(),
                checkout: true,
                overwrite: true,
                peel_start: false,
            };
            checkout::create_branch_from(context, request, window, cx, None);
        });

        let texts = fixture.notice_texts();
        assert!(
            texts
                .iter()
                .any(|(_, text)| text == "Checked out new branch main from main"),
            "{texts:?}"
        );
        assert!(
            !texts.contains(&(None, restored_message("main"))),
            "{texts:?}"
        );
    }
}
