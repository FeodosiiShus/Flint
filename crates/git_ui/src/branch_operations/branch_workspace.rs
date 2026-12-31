use std::path::{Path, PathBuf};

use anyhow::Result;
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
/// open in the editor area, in tab order, and the selected one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchWorkspace {
    pub open_paths: Vec<PathBuf>,
    pub active_path: Option<PathBuf>,
}

/// What a checkout remembers between `branch_will_change` and
/// `branch_has_changed`: the files that were open when it started.
pub struct PendingBranchSwitch {
    open_before: Vec<PathBuf>,
}

#[derive(Default)]
struct PendingSwitches(HashMap<PathBuf, u32>);

impl gpui::Global for PendingSwitches {}

fn mark_internal_switch(repository_path: &Path, cx: &mut App) {
    *cx.default_global::<PendingSwitches>()
        .0
        .entry(repository_path.to_path_buf())
        .or_default() += 1;
}

fn clear_internal_switch(repository_path: &Path, cx: &mut App) {
    let Some(pending) = cx.try_global::<PendingSwitches>() else {
        return;
    };
    let Some(count) = pending.0.get(repository_path).copied() else {
        return;
    };
    let switches = cx.default_global::<PendingSwitches>();
    if count <= 1 {
        switches.0.remove(repository_path);
    } else if let Some(value) = switches.0.get_mut(repository_path) {
        *value -= 1;
    }
}

fn has_pending_switch(repository_path: &Path, cx: &App) -> bool {
    cx.try_global::<PendingSwitches>()
        .and_then(|pending| pending.0.get(repository_path))
        .is_some_and(|count| *count > 0)
}

/// Whether Flint itself is switching this repository, taking the mark away.
/// The scan that reports the new head runs after the checkout, so the mark
/// has to stay until that scan is seen, not until the restore has run.
fn take_pending_switch(repository_path: &Path, cx: &mut App) -> bool {
    if !has_pending_switch(repository_path, cx) {
        return false;
    }
    clear_internal_switch(repository_path, cx);
    true
}

pub fn clear_pending_switch(repository_path: &Path, cx: &mut App) {
    clear_internal_switch(repository_path, cx);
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
                self.remove_head(*id, cx);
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
            self.heads.insert(id, (path, name));
        }
    }

    fn remove_head(&mut self, id: RepositoryId, cx: &mut Context<Self>) {
        if let Some((path, _)) = self.heads.remove(&id) {
            clear_pending_switch(&path, cx);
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
        // Every scan takes the mark away, even one that reports the head the
        // watcher already knew: a later outside scan must not be read as the
        // internal switch it is not.
        let internal = take_pending_switch(&repo_path, cx);
        let Some(previous) = previous else {
            return;
        };
        let Some(new_name) = &new_head else {
            return;
        };
        if previous == *new_name {
            return;
        }
        if internal {
            return;
        }
        if !restore_enabled(cx) {
            return;
        }
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let snapshot = capture(workspace.read(cx), cx);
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

pub fn capture(workspace: &Workspace, cx: &App) -> BranchWorkspace {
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
pub fn branch_will_change(context: &BranchContext, cx: &mut App) -> Option<PendingBranchSwitch> {
    let workspace = context.workspace.upgrade()?;
    let snapshot = capture(workspace.read(cx), cx);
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
    let key = storage_key(&context.repository.read(cx).work_directory_abs_path, branch);
    let Some(value) = serde_json::to_string(snapshot).log_err() else {
        return;
    };
    let store = KeyValueStore::global(cx);
    db::write_and_log(cx, move || async move { store.write_kvp(key, value).await });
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
    // The mark stays until the watcher takes it when the scan reports the
    // new head, which is after this restore; a checkout that did not move
    // HEAD takes it in `run_step_async` instead.
    restore_branch_workspace(context, &pending, branch, cx).await
}

async fn restore_branch_workspace(
    context: &BranchContext,
    pending: &PendingBranchSwitch,
    branch: &str,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let Some(saved) = cx.update(|_, app| {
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
    let before_restore = cx.update(|_, app| capture(workspace.read(app), app))?;
    let opened_during = opened_during_checkout(&pending.open_before, &before_restore.open_paths);
    // Like IntelliJ's `BranchContextTracker.switchContext`, a file opened during the checkout
    // keeps the selection when it was the selected one.
    let active_path = before_restore
        .active_path
        .clone()
        .filter(|path| opened_during.contains(path))
        .or_else(|| saved.active_path.clone());
    let missing = apply(
        &workspace,
        &saved,
        &opened_during,
        active_path.as_deref(),
        cx,
    )
    .await?;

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
                let active_path = before_restore.active_path.clone();
                apply(&workspace, &before_restore, &[], active_path.as_deref(), cx)
                    .await
                    .log_err();
            })
            .detach();
    });
    cx.update(|_, app| context.notify(notice, app))?;
    Ok(())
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
    let Ok((is_open, fs)) = workspace.update_in(cx, |workspace, _, cx| {
        let project = workspace.project().read(cx);
        let is_open = workspace
            .items(cx)
            .any(|item| single_file_path(item.as_ref(), &project, cx).as_deref() == Some(path));
        (is_open, workspace.app_state().fs.clone())
    }) else {
        return false;
    };
    if is_open {
        return false;
    }
    !fs.path_exists(path)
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
            .update(|_, cx| branch_will_change(&context, cx))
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
        let project = Project::test(
            fixture.fs.clone(),
            [Path::new("/project")],
            &mut fixture.cx,
        )
        .await;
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
