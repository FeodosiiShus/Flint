use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, anyhow};
use askpass::AskPassDelegate;
use collections::HashSet;
use fs::Fs;
use gpui::{
    AsyncWindowContext, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, SharedString,
    Task, TaskExt, WeakEntity,
};
use project::Project;
use project::git_store::Repository;
use project::project_settings::ProjectSettings;
use project::trusted_worktrees::{PathTrust, TrustedWorktrees};
use settings::Settings;
use ui::{Balloon, prelude::*};
use workspace::{
    MultiWorkspace, OpenMode, PreviousWorkspaceState, ToastView, Workspace, dock::DockPosition,
};
use zed_actions::NewWorktreeBranchTarget;

use git::repository::{Branch, FetchOptions, Remote, Upstream};

use util::ResultExt as _;

use crate::askpass_modal::AskPassModal;
use crate::notifications::{open_output, show_error_toast};
use crate::worktree_dialog::{NewWorktreeRequest, tracked_remote_upstream, upstream_ahead_of};
use crate::worktree_names;

/// A remote-tracking branch reference parsed into its remote and branch parts,
/// e.g. `origin/main` -> remote `origin`, branch `main`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteBranchName {
    pub remote_name: String,
    pub branch_name: String,
}

impl RemoteBranchName {
    pub fn parse(name: &str) -> Option<Self> {
        let name = if let Some(name) = name.strip_prefix("refs/remotes/") {
            name
        } else if name.starts_with("refs/") {
            return None;
        } else {
            name
        };
        let (remote_name, branch_name) = name.split_once('/')?;
        Self::from_parts(remote_name, branch_name)
    }

    pub fn from_branch(branch: &Branch) -> Option<Self> {
        Self::from_parts(branch.remote_name()?, branch.remote_branch_name()?)
    }

    pub fn from_upstream(upstream: &Upstream) -> Option<Self> {
        Self::from_parts(upstream.remote_name()?, upstream.branch_name()?)
    }

    fn from_parts(remote_name: &str, branch_name: &str) -> Option<Self> {
        (!remote_name.is_empty() && !branch_name.is_empty()).then(|| Self {
            remote_name: remote_name.to_string(),
            branch_name: branch_name.to_string(),
        })
    }

    pub fn display_name(&self) -> String {
        format!("{}/{}", self.remote_name, self.branch_name)
    }

    /// Whether the ref alone does not tell the remote's name from the branch's: both can contain
    /// slashes, as in `team/fork/main` of a remote named `team/fork`.
    pub fn is_ambiguous(&self) -> bool {
        self.branch_name.contains('/')
    }

    pub fn with_configured_remote(self, remotes: &[Remote]) -> Self {
        let name = self.display_name();
        remotes
            .iter()
            .filter_map(|remote| {
                let branch_name = name.strip_prefix(&*remote.name)?.strip_prefix('/')?;
                (!branch_name.is_empty()).then(|| Self {
                    remote_name: remote.name.to_string(),
                    branch_name: branch_name.to_string(),
                })
            })
            .max_by_key(|candidate| candidate.remote_name.len())
            .unwrap_or(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DefaultBranch {
    Local(String),
    Remote(RemoteBranchName),
}

impl DefaultBranch {
    pub fn resolve(name: &str, branches: &[Branch]) -> Option<Self> {
        let listed = |is_remote: bool| {
            branches
                .iter()
                .find(|branch| branch.is_remote() == is_remote && branch.name() == name)
        };
        if let Some(branch) = listed(true) {
            RemoteBranchName::from_branch(branch).map(Self::Remote)
        } else {
            listed(false).map(|_| Self::Local(name.to_string()))
        }
    }

    pub fn branch_name(&self) -> &str {
        match self {
            DefaultBranch::Local(name) => name,
            DefaultBranch::Remote(remote) => &remote.branch_name,
        }
    }

    pub fn display_name(&self) -> String {
        match self {
            DefaultBranch::Local(name) => name.clone(),
            DefaultBranch::Remote(remote) => remote.display_name(),
        }
    }

    pub fn branch_target(&self) -> NewWorktreeBranchTarget {
        match self {
            DefaultBranch::Local(name) => {
                NewWorktreeBranchTarget::ExistingBranch { name: name.clone() }
            }
            DefaultBranch::Remote(remote) => NewWorktreeBranchTarget::RemoteBranch {
                remote_name: remote.remote_name.clone(),
                branch_name: remote.branch_name.clone(),
            },
        }
    }
}

/// A "create new worktree" option offered to the user. The set of targets is
/// derived from repository state by [`worktree_create_targets`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorktreeCreateTarget {
    CurrentBranch,
    DefaultBranch(DefaultBranch),
}

impl WorktreeCreateTarget {
    pub fn branch_target(&self) -> NewWorktreeBranchTarget {
        match self {
            WorktreeCreateTarget::CurrentBranch => NewWorktreeBranchTarget::CurrentBranch,
            WorktreeCreateTarget::DefaultBranch(default_branch) => default_branch.branch_target(),
        }
    }

    pub fn branch_label(
        &self,
        has_multiple_repositories: bool,
        current_branch_name: Option<&str>,
    ) -> String {
        match self {
            WorktreeCreateTarget::DefaultBranch(default_branch) => default_branch.display_name(),
            WorktreeCreateTarget::CurrentBranch => {
                if has_multiple_repositories {
                    "current branches".to_string()
                } else {
                    current_branch_name.unwrap_or("HEAD").to_string()
                }
            }
        }
    }
}

/// Determines which "create new worktree" options to surface for the given
/// repository state: prefer the default branch when it differs from the
/// current branch, and otherwise offer the current branch.
pub fn worktree_create_targets(
    has_multiple_repositories: bool,
    default_branch: Option<DefaultBranch>,
    current_branch_name: Option<&str>,
) -> Vec<WorktreeCreateTarget> {
    if has_multiple_repositories {
        return vec![WorktreeCreateTarget::CurrentBranch];
    }
    let Some(default_branch) = default_branch else {
        return vec![WorktreeCreateTarget::CurrentBranch];
    };
    let is_different =
        current_branch_name.is_none_or(|current| current != default_branch.branch_name());
    let mut targets = vec![WorktreeCreateTarget::DefaultBranch(default_branch)];
    if is_different {
        targets.push(WorktreeCreateTarget::CurrentBranch);
    }
    targets
}

/// Whether a worktree operation is creating a new one or switching to an
/// existing one. Controls whether the source workspace's state (dock layout,
/// open files) is inherited by the destination.
enum WorktreeOperation {
    Create,
    Switch,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RemoteBranchFetchMode {
    Fetch,
    UseLocal,
}

impl RemoteBranchFetchMode {
    fn should_fetch(self) -> bool {
        matches!(self, Self::Fetch)
    }
}

/// What sets IntelliJ's New Worktree from 'X'… apart from the worktree picker's creations.
#[derive(Clone, Default)]
struct WorktreeCreationScope {
    /// Creates the worktree only in this repository instead of in every repository.
    only_repository: Option<Entity<Repository>>,
    /// Checks the branch out in the new worktree (IntelliJ's `WorktreeBranchSpec.CheckoutExisting`)
    /// instead of starting a detached HEAD at its tip.
    check_out_branch: bool,
    /// The New Worktree dialog's choice of branch and path, which replaces the naming and the
    /// layout of `git.worktree_directory`.
    request: Option<NewWorktreeRequest>,
    open_in_new_window: bool,
}

#[derive(Debug)]
struct WorktreeFetchError {
    remote_name: String,
    branch_name: String,
    source: anyhow::Error,
}

impl WorktreeFetchError {
    fn remote_branch_name(&self) -> String {
        format!("{}/{}", self.remote_name, self.branch_name)
    }

    fn output(&self) -> String {
        format!("git fetch {} failed:\n{:#}", self.remote_name, self.source)
    }
}

impl fmt::Display for WorktreeFetchError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "git fetch {} failed while creating worktree from {}: {}",
            self.remote_name,
            self.remote_branch_name(),
            self.source
        )
    }
}

impl Error for WorktreeFetchError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.source.as_ref())
    }
}

struct WorktreeFetchFailedToast {
    workspace: WeakEntity<Workspace>,
    worktree_name: Option<String>,
    branch_target: NewWorktreeBranchTarget,
    scope: WorktreeCreationScope,
    focused_dock: Option<DockPosition>,
    remote_branch_name: String,
    operation: SharedString,
    output: String,
    focus_handle: FocusHandle,
}

impl WorktreeFetchFailedToast {
    fn new(
        workspace: WeakEntity<Workspace>,
        worktree_name: Option<String>,
        branch_target: NewWorktreeBranchTarget,
        scope: WorktreeCreationScope,
        focused_dock: Option<DockPosition>,
        fetch_error: &WorktreeFetchError,
        cx: &mut gpui::Context<Self>,
    ) -> Self {
        Self {
            workspace,
            worktree_name,
            branch_target,
            scope,
            focused_dock,
            remote_branch_name: fetch_error.remote_branch_name(),
            operation: format!("fetch {}", fetch_error.remote_name).into(),
            output: fetch_error.output(),
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Focusable for WorktreeFetchFailedToast {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<DismissEvent> for WorktreeFetchFailedToast {}

impl ToastView for WorktreeFetchFailedToast {
    fn action(&self) -> Option<workspace::ToastAction> {
        None
    }

    fn auto_dismiss(&self) -> bool {
        false
    }
}

impl Render for WorktreeFetchFailedToast {
    fn render(&mut self, _window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let workspace_for_retry = self.workspace.clone();
        let worktree_name = self.worktree_name.clone();
        let branch_target = self.branch_target.clone();
        let scope = self.scope.clone();
        let focused_dock = self.focused_dock;

        let workspace_for_log = self.workspace.clone();
        let operation = self.operation.clone();
        let output = self.output.clone();

        Balloon::new("worktree-fetch-failed-toast", Severity::Error)
            .title(format!("git fetch failed for {}", self.remote_branch_name))
            .action(
                format!("Use local {}", self.remote_branch_name),
                cx.listener(move |_, _event, window, cx| {
                    cx.emit(DismissEvent);
                    if let Some(workspace) = workspace_for_retry.upgrade() {
                        workspace.update(cx, |workspace, cx| {
                            let task = create_worktree_workspace_inner(
                                workspace,
                                &zed_actions::CreateWorktree {
                                    worktree_name: worktree_name.clone(),
                                    branch_target: branch_target.clone(),
                                },
                                window,
                                focused_dock,
                                RemoteBranchFetchMode::UseLocal,
                                scope.clone(),
                                cx,
                            );
                            task.detach_and_log_err(cx);
                        });
                    }
                }),
            )
            .action(
                "Show Error Logs",
                cx.listener(move |_, _event, window, cx| {
                    cx.emit(DismissEvent);
                    let output = output.clone();
                    let operation = operation.clone();
                    workspace_for_log
                        .update(cx, move |workspace, cx| {
                            open_output(operation, workspace, &output, window, cx)
                        })
                        .ok();
                }),
            )
            .on_close(cx.listener(|_, _event, _window, cx| {
                cx.emit(DismissEvent);
            }))
    }
}

/// Classifies the project's visible worktrees into git-managed repositories
/// and non-git paths. Each unique repository is returned only once.
pub fn classify_worktrees(
    project: &Project,
    cx: &gpui::App,
) -> (Vec<Entity<Repository>>, Vec<PathBuf>) {
    let repositories = project.repositories(cx).clone();
    let mut git_repos: Vec<Entity<Repository>> = Vec::new();
    let mut non_git_paths: Vec<PathBuf> = Vec::new();
    let mut seen_repo_ids = HashSet::default();

    for worktree in project.visible_worktrees(cx) {
        let wt_path = worktree.read(cx).abs_path();

        let matching_repo = repositories
            .iter()
            .filter_map(|(id, repo)| {
                let work_dir = repo.read(cx).work_directory_abs_path.clone();
                if wt_path.starts_with(work_dir.as_ref()) {
                    Some((*id, repo.clone(), work_dir.as_ref().components().count()))
                } else {
                    None
                }
            })
            .max_by(
                |(left_id, _left_repo, left_depth), (right_id, _right_repo, right_depth)| {
                    left_depth
                        .cmp(right_depth)
                        .then_with(|| left_id.cmp(right_id))
                },
            );

        if let Some((id, repo, _)) = matching_repo {
            if seen_repo_ids.insert(id) {
                git_repos.push(repo);
            }
        } else {
            non_git_paths.push(wt_path.to_path_buf());
        }
    }

    (git_repos, non_git_paths)
}

/// Resolves a branch target into the ref the new worktree should be based on.
/// Returns `None` for `CurrentBranch`, meaning "use the current HEAD".
pub fn resolve_worktree_branch_target(branch_target: &NewWorktreeBranchTarget) -> Option<String> {
    match branch_target {
        NewWorktreeBranchTarget::CurrentBranch => None,
        NewWorktreeBranchTarget::ExistingBranch { name } => Some(name.clone()),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name,
            branch_name,
        } => Some(format!("refs/remotes/{remote_name}/{branch_name}")),
    }
}

/// Like IntelliJ's `WorktreeBranchSpec.CheckoutExisting` when `check_out_branch` is set: a local
/// branch is checked out, a remote branch gets a local branch of the same name that tracks it,
/// and anything else (the worktree picker's creations, tags) starts a detached HEAD.
fn worktree_creation_target(
    branch_target: &NewWorktreeBranchTarget,
    check_out_branch: bool,
) -> git::repository::CreateWorktreeTarget {
    match branch_target {
        NewWorktreeBranchTarget::ExistingBranch { name }
            if check_out_branch && !name.starts_with("refs/") =>
        {
            git::repository::CreateWorktreeTarget::ExistingBranch {
                branch_name: name.clone(),
            }
        }
        NewWorktreeBranchTarget::RemoteBranch { branch_name, .. } if check_out_branch => {
            git::repository::CreateWorktreeTarget::NewBranch {
                branch_name: branch_name.clone(),
                base_sha: resolve_worktree_branch_target(branch_target),
            }
        }
        _ => git::repository::CreateWorktreeTarget::Detached {
            base_sha: resolve_worktree_branch_target(branch_target),
        },
    }
}

fn remote_branch_to_fetch(branch_target: &NewWorktreeBranchTarget) -> Option<(&str, &str)> {
    match branch_target {
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name,
            branch_name,
        } => Some((remote_name, branch_name)),
        NewWorktreeBranchTarget::CurrentBranch | NewWorktreeBranchTarget::ExistingBranch { .. } => {
            None
        }
    }
}

fn create_worktree_askpass_delegate(
    workspace: WeakEntity<Workspace>,
    operation: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> AskPassDelegate {
    let operation = operation.into();
    let window = window.window_handle();
    AskPassDelegate::new_with_cancellation(
        &mut cx.to_async(),
        move |prompt, tx, cancellation, cx| {
            window
                .update(cx, |_, window, cx| {
                    workspace.update(cx, |workspace, cx| {
                        workspace.toggle_modal(window, cx, |window, cx| {
                            AskPassModal::new(
                                operation.clone(),
                                prompt.into(),
                                tx,
                                cancellation,
                                window,
                                cx,
                            )
                        });
                    })
                })
                .ok();
        },
    )
}

async fn fetch_remote_for_worktree_base(
    git_repos: &[Entity<Repository>],
    remote: &RemoteBranchName,
    askpass_delegates: Vec<AskPassDelegate>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    if askpass_delegates.len() != git_repos.len() {
        return Err(anyhow!(
            "Unable to fetch {}: missing credential prompt delegate",
            remote.remote_name
        ));
    }

    let mut remotes = Vec::with_capacity(git_repos.len());
    for repository in git_repos {
        let remote = remote.clone();
        remotes.push(if remote.is_ambiguous() {
            let configured_remotes = cx
                .update(|_, cx| {
                    repository.update(cx, |repository, _| repository.get_remotes(None, false))
                })?
                .await
                .context("reading the remotes was canceled")??;
            remote.with_configured_remote(&configured_remotes)
        } else {
            remote
        });
    }

    let fetches = cx.update(|_, cx| {
        git_repos
            .iter()
            .cloned()
            .zip(remotes)
            .zip(askpass_delegates)
            .map(|((repo, remote), askpass)| {
                repo.update(cx, |repo, cx| {
                    repo.fetch(
                        FetchOptions::RemoteBranch {
                            remote: Remote {
                                name: remote.remote_name.into(),
                            },
                            branch: remote.branch_name.into(),
                        },
                        askpass,
                        cx,
                    )
                })
            })
            .collect::<Vec<_>>()
    })?;

    for fetch in futures::future::join_all(fetches).await {
        fetch??;
    }

    Ok(())
}

async fn fetch_worktree_base(
    git_repos: &[Entity<Repository>],
    remote: &RemoteBranchName,
    askpass_delegates: Vec<AskPassDelegate>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    fetch_remote_for_worktree_base(git_repos, remote, askpass_delegates, cx)
        .await
        .map_err(|source| {
            WorktreeFetchError {
                remote_name: remote.remote_name.clone(),
                branch_name: remote.branch_name.clone(),
                source,
            }
            .into()
        })
}

async fn read_branches_for_base(
    repository: &Entity<Repository>,
    local_ref: &str,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<Vec<Branch>> {
    let scan = cx
        .update(|_, cx| repository.update(cx, |repository, _| repository.branches()))?
        .await
        .context("reading the branches was canceled")??;
    if let Some(error) = scan.error
        && !scan
            .branches
            .iter()
            .any(|branch| branch.ref_name.as_ref() == local_ref)
    {
        anyhow::bail!("Cannot read the branches: {error}");
    }
    Ok(scan.branches)
}

async fn fresh_local_base(
    repository: &Entity<Repository>,
    branch_name: &str,
    remote_branch_fetch_mode: RemoteBranchFetchMode,
    workspace: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<Option<String>> {
    let local_ref = format!("refs/heads/{branch_name}");
    let mut branches = read_branches_for_base(repository, &local_ref, cx).await?;
    let remote = branches
        .iter()
        .find(|branch| branch.ref_name.as_ref() == local_ref)
        .and_then(tracked_remote_upstream);
    if remote_branch_fetch_mode.should_fetch()
        && let Some(remote) = remote
    {
        let askpass = workspace.update_in(cx, |_, window, cx| {
            create_worktree_askpass_delegate(
                cx.weak_entity(),
                format!("git fetch {}", remote.remote_name),
                window,
                cx,
            )
        })?;
        fetch_worktree_base(std::slice::from_ref(repository), &remote, vec![askpass], cx).await?;
        branches = read_branches_for_base(repository, &local_ref, cx).await?;
    }
    if let Some(upstream) = upstream_ahead_of(&branches, &local_ref) {
        return Ok(Some(upstream));
    }
    // A tag of the same name wins over the branch when git resolves the short name.
    let is_local_branch = branches
        .iter()
        .any(|branch| branch.ref_name.as_ref() == local_ref);
    Ok(is_local_branch.then_some(local_ref))
}

async fn local_branch_exists(
    repository: &Entity<Repository>,
    branch_name: &str,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<bool> {
    let local_ref = format!("refs/heads/{branch_name}");
    let branches = read_branches_for_base(repository, &local_ref, cx).await?;
    Ok(branches
        .iter()
        .any(|branch| branch.ref_name.as_ref() == local_ref))
}

async fn branch_about_to_be_created(
    repository: &Entity<Repository>,
    target: &git::repository::CreateWorktreeTarget,
    cx: &mut AsyncWindowContext,
) -> Option<String> {
    match target {
        git::repository::CreateWorktreeTarget::NewBranch { branch_name, .. } => {
            let exists = local_branch_exists(repository, branch_name, cx)
                .await
                .log_err()?;
            (!exists).then(|| branch_name.clone())
        }
        git::repository::CreateWorktreeTarget::ExistingBranch { .. }
        | git::repository::CreateWorktreeTarget::Detached { .. } => None,
    }
}

async fn delete_branch_left_behind(
    repository: &Entity<Repository>,
    branch_name: String,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    if local_branch_exists(repository, &branch_name, cx).await? {
        cx.update(|_, cx| {
            repository.update(cx, |repository, _| {
                repository.delete_branch(false, branch_name, true)
            })
        })?
        .await
        .context("deleting the branch was canceled")??;
    }
    Ok(())
}

async fn set_new_branch_upstream(
    repository: &Entity<Repository>,
    branch: String,
    upstream: String,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    let receiver = cx.update(|_, cx| {
        repository.update(cx, |repository, _| {
            repository.set_upstream(branch, Some(upstream))
        })
    })?;
    // The worktree exists either way; without an upstream it only lacks the tracking.
    match receiver.await {
        Ok(result) => {
            result.log_err();
        }
        Err(error) => log::error!("setting the new worktree's upstream was canceled: {error}"),
    }
    Ok(())
}

async fn resolve_symlinks(fs: &dyn Fs, path: &Path) -> PathBuf {
    for ancestor in path.ancestors() {
        if let Ok(resolved) = fs.canonicalize(ancestor).await
            && let Ok(rest) = path.strip_prefix(ancestor)
        {
            return if rest.as_os_str().is_empty() {
                resolved
            } else {
                resolved.join(rest)
            };
        }
    }
    path.to_path_buf()
}

/// Kicks off an async git-worktree creation for each repository. Returns:
///
/// - `creation_infos`: a vec of `(repo, new_path, receiver)` tuples.
/// - `path_remapping`: `(old_work_dir, new_worktree_path)` pairs for remapping editor tabs.
///
/// Multiple entries in `git_repos` can be linked worktrees of the *same*
/// underlying repository (e.g. a project that has both the main checkout and
/// one of its linked worktrees open as separate Zed worktrees). Those entries
/// resolve to the same target path via [`Repository::path_for_new_linked_worktree`],
/// so we create the new worktree only once and remap every contributing
/// work directory onto it. Without this dedup, the second `git worktree add`
/// fails with "already exists".
fn start_worktree_creations(
    git_repos: &[Entity<Repository>],
    worktree_name: Option<String>,
    existing_worktree_names: &[String],
    existing_worktree_paths: &HashSet<PathBuf>,
    target: git::repository::CreateWorktreeTarget,
    worktree_directory_setting: &str,
    rng: &mut impl rand::Rng,
    cx: &mut gpui::App,
) -> anyhow::Result<(
    Vec<(
        Entity<Repository>,
        PathBuf,
        futures::channel::oneshot::Receiver<anyhow::Result<()>>,
    )>,
    Vec<(PathBuf, PathBuf)>,
)> {
    let mut creation_infos = Vec::new();
    let mut path_remapping = Vec::new();
    let mut scheduled_paths: HashSet<PathBuf> = HashSet::default();

    let worktree_name = worktree_name.unwrap_or_else(|| {
        let existing_refs: Vec<&str> = existing_worktree_names.iter().map(|s| s.as_str()).collect();
        worktree_names::generate_worktree_name(&existing_refs, rng)
            .unwrap_or_else(|| "worktree".to_string())
    });

    for repo in git_repos {
        let (work_dir, new_path, receiver) = repo.update(cx, |repo, _cx| {
            let new_path =
                repo.path_for_new_linked_worktree(&worktree_name, worktree_directory_setting)?;
            if existing_worktree_paths.contains(&new_path) {
                anyhow::bail!("A worktree already exists at {}", new_path.display());
            }
            let work_dir = repo.work_directory_abs_path.clone();
            // Only the first repo that resolves to a given target path
            // actually creates the worktree; subsequent linked worktrees of
            // the same repository just contribute a path remapping.
            let receiver = if scheduled_paths.contains(&new_path) {
                None
            } else {
                Some(repo.create_worktree(target.clone(), new_path.clone()))
            };
            anyhow::Ok((work_dir, new_path, receiver))
        })?;
        path_remapping.push((work_dir.to_path_buf(), new_path.clone()));
        if let Some(receiver) = receiver {
            scheduled_paths.insert(new_path.clone());
            creation_infos.push((repo.clone(), new_path, receiver));
        }
    }

    Ok((creation_infos, path_remapping))
}

/// Waits for every in-flight worktree creation to complete. If any
/// creation fails, all successfully-created worktrees are rolled back
/// (removed) so the project isn't left in a half-migrated state.
pub async fn await_and_rollback_on_failure(
    creation_infos: Vec<(
        Entity<Repository>,
        PathBuf,
        futures::channel::oneshot::Receiver<anyhow::Result<()>>,
    )>,
    fs: Arc<dyn Fs>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<Vec<PathBuf>> {
    let mut created_paths: Vec<PathBuf> = Vec::new();
    let mut repos_and_paths: Vec<(Entity<Repository>, PathBuf)> = Vec::new();
    let mut first_error: Option<anyhow::Error> = None;

    for (repo, new_path, receiver) in creation_infos {
        repos_and_paths.push((repo.clone(), new_path.clone()));
        match receiver.await {
            Ok(Ok(())) => {
                created_paths.push(new_path);
            }
            Ok(Err(err)) => {
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
            Err(_canceled) => {
                if first_error.is_none() {
                    first_error = Some(anyhow!("Worktree creation was canceled"));
                }
            }
        }
    }

    let Some(err) = first_error else {
        return Ok(created_paths);
    };

    // Rollback all attempted worktrees. A forced removal deletes the folder before git runs, so
    // a failed `git worktree add` is undone only when git registered the worktree anyway (as when
    // a hook fails after the checkout): a folder git refused, for already having files, belongs
    // to the user.
    let mut rollback_futures = Vec::new();
    for (rollback_repo, rollback_path) in &repos_and_paths {
        if !created_paths.contains(rollback_path) {
            let worktrees = cx
                .update(|_, cx| rollback_repo.update(cx, |repo, _| repo.worktrees()))
                .ok();
            let registered = match worktrees {
                Some(worktrees) => {
                    worktrees
                        .await
                        .ok()
                        .and_then(Result::ok)
                        .is_some_and(|worktrees| {
                            worktrees
                                .iter()
                                .any(|worktree| worktree.path == *rollback_path)
                        })
                }
                None => false,
            };
            if !registered {
                continue;
            }
        }
        let receiver = cx
            .update(|_, cx| {
                rollback_repo.update(cx, |repo, _cx| {
                    repo.remove_worktree(rollback_path.clone(), true)
                })
            })
            .ok();

        rollback_futures.push((rollback_path.clone(), receiver));
    }

    let mut rollback_failures: Vec<String> = Vec::new();
    for (path, receiver_opt) in rollback_futures {
        let mut git_remove_failed = false;

        if let Some(receiver) = receiver_opt {
            match receiver.await {
                Ok(Ok(())) => {}
                Ok(Err(rollback_err)) => {
                    log::error!(
                        "git worktree remove failed for {}: {rollback_err}",
                        path.display()
                    );
                    git_remove_failed = true;
                }
                Err(canceled) => {
                    log::error!(
                        "git worktree remove failed for {}: {canceled}",
                        path.display()
                    );
                    git_remove_failed = true;
                }
            }
        } else {
            log::error!(
                "failed to dispatch git worktree remove for {}",
                path.display()
            );
            git_remove_failed = true;
        }

        if git_remove_failed {
            if let Err(fs_err) = fs
                .remove_dir(
                    &path,
                    fs::RemoveOptions {
                        recursive: true,
                        ignore_if_not_exists: true,
                    },
                )
                .await
            {
                let msg = format!("{}: failed to remove directory: {fs_err}", path.display());
                log::error!("{}", msg);
                rollback_failures.push(msg);
            }
        }
    }
    let mut error_message = format!("Failed to create worktree: {err}");
    if !rollback_failures.is_empty() {
        error_message.push_str("\n\nFailed to clean up: ");
        error_message.push_str(&rollback_failures.join(", "));
    }
    Err(anyhow!(error_message))
}

/// Propagates worktree trust from the source workspace to the new workspace.
/// If the source project's worktrees are all trusted, the new worktree paths
/// will also be trusted automatically.
fn maybe_propagate_worktree_trust(
    source_workspace: &WeakEntity<Workspace>,
    new_workspace: &Entity<Workspace>,
    paths: &[PathBuf],
    cx: &mut AsyncWindowContext,
) {
    cx.update(|_, cx| {
        if ProjectSettings::get_global(cx).session.trust_all_worktrees {
            return;
        }
        let source_is_trusted = source_workspace
            .upgrade()
            .map(|workspace| {
                let source_worktree_store = workspace.read(cx).project().read(cx).worktree_store();
                !TrustedWorktrees::has_restricted_worktrees(&source_worktree_store, cx)
            })
            .unwrap_or(false);

        if !source_is_trusted {
            return;
        }

        let worktree_store = new_workspace.read(cx).project().read(cx).worktree_store();
        let paths_to_trust: HashSet<_> = paths
            .iter()
            .filter_map(|path| {
                let (worktree, _) = worktree_store.read(cx).find_worktree(path, cx)?;
                Some(PathTrust::Worktree(worktree.read(cx).id()))
            })
            .collect();

        if !paths_to_trust.is_empty() {
            if let Some(trusted_store) = TrustedWorktrees::try_get_global(cx) {
                trusted_store.update(cx, |store, cx| {
                    store.trust(&worktree_store, paths_to_trust, cx);
                });
            }
        }
    })
    .ok();

    // After trust propagation, refresh the security modal on the new workspace
    // so it dismisses itself if there are no more restricted worktrees.
    cx.update(|window, cx| {
        new_workspace.update(cx, |workspace, cx| {
            workspace.show_worktree_trust_security_modal(false, window, cx);
        });
    })
    .ok();
}

/// Handles the `CreateWorktree` action.
/// Creates a new git worktree, opens the workspace, restores layout and files.
/// Errors are surfaced to the user via toasts; the new workspace handle is
/// discarded.
pub fn handle_create_worktree(
    workspace: &mut Workspace,
    action: &zed_actions::CreateWorktree,
    window: &mut gpui::Window,
    fallback_focused_dock: Option<DockPosition>,
    cx: &mut gpui::Context<Workspace>,
) {
    let task = create_worktree_workspace_inner(
        workspace,
        action,
        window,
        fallback_focused_dock,
        RemoteBranchFetchMode::Fetch,
        WorktreeCreationScope::default(),
        cx,
    );
    task.detach_and_log_err(cx);
}

/// IntelliJ's New Worktree from 'X'…: creates the worktree only in `repository`, which the ref
/// belongs to, and checks a branch out in it (a tag or a commit gets a detached HEAD).
pub fn handle_create_worktree_in_repository(
    workspace: &mut Workspace,
    repository: Entity<Repository>,
    action: &zed_actions::CreateWorktree,
    window: &mut gpui::Window,
    fallback_focused_dock: Option<DockPosition>,
    cx: &mut gpui::Context<Workspace>,
) {
    let task = create_worktree_workspace_inner(
        workspace,
        action,
        window,
        fallback_focused_dock,
        RemoteBranchFetchMode::Fetch,
        WorktreeCreationScope {
            only_repository: Some(repository),
            check_out_branch: true,
            request: None,
            open_in_new_window: false,
        },
        cx,
    );
    task.detach_and_log_err(cx);
}

/// Creates the worktree the New Worktree dialog describes in `repository`, then opens it in this
/// window, or in a new one.
pub fn create_worktree_from_request(
    workspace: &mut Workspace,
    repository: Entity<Repository>,
    request: NewWorktreeRequest,
    open_in_new_window: bool,
    window: &mut gpui::Window,
    fallback_focused_dock: Option<DockPosition>,
    cx: &mut gpui::Context<Workspace>,
) -> Task<anyhow::Result<Entity<Workspace>>> {
    let action = zed_actions::CreateWorktree {
        worktree_name: Some(request.folder_name()),
        branch_target: request.branch_target(),
    };
    create_worktree_workspace_inner(
        workspace,
        &action,
        window,
        fallback_focused_dock,
        RemoteBranchFetchMode::Fetch,
        WorktreeCreationScope {
            only_repository: Some(repository),
            check_out_branch: true,
            request: Some(request),
            open_in_new_window,
        },
        cx,
    )
}

fn create_worktree_workspace_inner(
    workspace: &mut Workspace,
    action: &zed_actions::CreateWorktree,
    window: &mut gpui::Window,
    fallback_focused_dock: Option<DockPosition>,
    remote_branch_fetch_mode: RemoteBranchFetchMode,
    scope: WorktreeCreationScope,
    cx: &mut gpui::Context<Workspace>,
) -> Task<anyhow::Result<Entity<Workspace>>> {
    let project = workspace.project().clone();

    if project.read(cx).repositories(cx).is_empty() {
        return Task::ready(Err(anyhow!(
            "create_worktree: no git repository in the project"
        )));
    }
    if project.read(cx).is_via_collab() {
        return Task::ready(Err(anyhow!(
            "create_worktree: not supported in collab projects"
        )));
    }

    if workspace.active_worktree_creation().label.is_some() {
        let message = anyhow!("A worktree creation is already in progress");
        show_error_toast(cx.entity(), "worktree create", anyhow!("{message:#}"), cx);
        return Task::ready(Err(message));
    }

    let previous_state =
        workspace.capture_state_for_worktree_switch(window, fallback_focused_dock, cx);
    let workspace_handle = workspace.weak_handle();
    let window_handle = window.window_handle().downcast::<MultiWorkspace>();

    let (all_git_repos, non_git_paths) = classify_worktrees(project.read(cx), cx);
    let git_repos = match &scope.only_repository {
        Some(only_repository) => vec![only_repository.clone()],
        None => all_git_repos.clone(),
    };
    let preserved_git_paths: Vec<PathBuf> = all_git_repos
        .iter()
        .filter(|repo| !git_repos.iter().any(|selected| selected == *repo))
        .map(|repo| repo.read(cx).work_directory_abs_path.to_path_buf())
        .collect();

    if git_repos.is_empty() {
        let toast_workspace = cx.entity();
        show_error_toast(
            toast_workspace,
            "worktree create",
            anyhow!("No git repositories found in the project"),
            cx,
        );
        return Task::ready(Err(anyhow!("No git repositories found in the project")));
    }

    let worktree_name = action.worktree_name.clone();
    let branch_target = action.branch_target.clone();
    let fetch_askpass_delegates = if remote_branch_fetch_mode.should_fetch() {
        remote_branch_to_fetch(&branch_target)
            .map(|(remote_name, _branch_name)| {
                git_repos
                    .iter()
                    .map(|_| {
                        create_worktree_askpass_delegate(
                            workspace_handle.clone(),
                            format!("git fetch {remote_name}"),
                            window,
                            cx,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let display_name: SharedString = worktree_name
        .as_deref()
        .unwrap_or("worktree")
        .to_string()
        .into();

    workspace.set_active_worktree_creation(Some(display_name), false, cx);

    cx.spawn_in(window, async move |_workspace_entity, mut cx| {
        let result = match scope.request.clone() {
            Some(request) => {
                do_create_requested_worktree(
                    git_repos,
                    non_git_paths,
                    preserved_git_paths,
                    request,
                    scope.open_in_new_window,
                    fetch_askpass_delegates,
                    remote_branch_fetch_mode,
                    previous_state,
                    workspace_handle.clone(),
                    window_handle,
                    &mut cx,
                )
                .await
            }
            None => {
                do_create_worktree(
                    git_repos,
                    non_git_paths,
                    preserved_git_paths,
                    worktree_name.clone(),
                    branch_target.clone(),
                    scope.check_out_branch,
                    fetch_askpass_delegates,
                    remote_branch_fetch_mode,
                    previous_state,
                    workspace_handle.clone(),
                    window_handle,
                    &mut cx,
                )
                .await
            }
        };

        if let Err(err) = &result {
            log::error!("Failed to create worktree: {err}");
            workspace_handle
                .update(cx, |workspace, cx| {
                    workspace.set_active_worktree_creation(None, false, cx);
                    if let Some(fetch_error) = err.downcast_ref::<WorktreeFetchError>() {
                        let toast = cx.new(|cx| {
                            WorktreeFetchFailedToast::new(
                                workspace.weak_handle(),
                                worktree_name,
                                branch_target,
                                scope,
                                fallback_focused_dock,
                                fetch_error,
                                cx,
                            )
                        });
                        workspace.toggle_status_toast(toast, cx);
                    } else {
                        show_error_toast(cx.entity(), "worktree create", anyhow!("{err:#}"), cx);
                    }
                })
                .ok();
        }

        result
    })
}

pub fn handle_switch_worktree(
    workspace: &mut Workspace,
    action: &zed_actions::SwitchWorktree,
    window: &mut gpui::Window,
    fallback_focused_dock: Option<DockPosition>,
    cx: &mut gpui::Context<Workspace>,
) {
    let project = workspace.project().clone();

    if project.read(cx).repositories(cx).is_empty() {
        log::error!("switch_to_worktree: no git repository in the project");
        return;
    }
    if project.read(cx).is_via_collab() {
        log::error!("switch_to_worktree: not supported in collab projects");
        return;
    }

    if workspace.active_worktree_creation().label.is_some() {
        return;
    }

    let previous_state =
        workspace.capture_state_for_worktree_switch(window, fallback_focused_dock, cx);
    let workspace_handle = workspace.weak_handle();
    let window_handle = window.window_handle().downcast::<MultiWorkspace>();

    let (git_repos, non_git_paths) = classify_worktrees(project.read(cx), cx);
    if git_repos.is_empty() {
        show_error_toast(
            cx.entity(),
            "worktree switch",
            anyhow!("No git repositories found in the project"),
            cx,
        );
        return;
    }

    let display_name: SharedString = action.display_name.clone().into();

    workspace.set_active_worktree_creation(Some(display_name), true, cx);

    let worktree_path = action.path.clone();

    cx.spawn_in(window, async move |_workspace_entity, mut cx| {
        let result = do_switch_worktree(
            worktree_path,
            git_repos,
            non_git_paths,
            previous_state,
            workspace_handle.clone(),
            window_handle,
            &mut cx,
        )
        .await;

        if let Err(err) = &result {
            log::error!("Failed to switch worktree: {err}");
            workspace_handle
                .update(cx, |workspace, cx| {
                    workspace.set_active_worktree_creation(None, false, cx);
                    show_error_toast(cx.entity(), "worktree switch", anyhow!("{err:#}"), cx);
                })
                .ok();
        }

        result
    })
    .detach_and_log_err(cx);
}

async fn do_create_worktree(
    git_repos: Vec<Entity<Repository>>,
    non_git_paths: Vec<PathBuf>,
    preserved_git_paths: Vec<PathBuf>,
    worktree_name: Option<String>,
    branch_target: NewWorktreeBranchTarget,
    check_out_branch: bool,
    fetch_askpass_delegates: Vec<AskPassDelegate>,
    remote_branch_fetch_mode: RemoteBranchFetchMode,
    previous_state: PreviousWorkspaceState,
    workspace: WeakEntity<Workspace>,
    window_handle: Option<gpui::WindowHandle<MultiWorkspace>>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<Entity<Workspace>> {
    // List existing worktrees from all repos to detect name collisions
    let worktree_receivers: Vec<_> = cx.update(|_, cx| {
        git_repos
            .iter()
            .map(|repo| repo.update(cx, |repo, _cx| repo.worktrees()))
            .collect()
    })?;
    let worktree_directory_setting = cx.update(|_, cx| {
        ProjectSettings::get_global(cx)
            .git
            .worktree_directory
            .clone()
    })?;

    let mut existing_worktree_names = Vec::new();
    let mut existing_worktree_paths = HashSet::default();
    for result in futures::future::join_all(worktree_receivers).await {
        match result {
            Ok(Ok(worktrees)) => {
                for worktree in worktrees {
                    if let Some(name) = worktree
                        .path
                        .parent()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                    {
                        existing_worktree_names.push(name.to_string());
                    }
                    existing_worktree_paths.insert(worktree.path.clone());
                }
            }
            Ok(Err(err)) => {
                Err::<(), _>(err).log_err();
            }
            Err(_) => {}
        }
    }

    if remote_branch_fetch_mode.should_fetch()
        && let Some((remote_name, branch_name)) = remote_branch_to_fetch(&branch_target)
    {
        let remote = RemoteBranchName {
            remote_name: remote_name.to_string(),
            branch_name: branch_name.to_string(),
        };
        fetch_worktree_base(&git_repos, &remote, fetch_askpass_delegates, cx).await?;
    }

    let mut target = worktree_creation_target(&branch_target, check_out_branch);
    if !check_out_branch
        && let NewWorktreeBranchTarget::ExistingBranch { name } = &branch_target
        && let [repository] = git_repos.as_slice()
        && let Some(base_ref) =
            fresh_local_base(repository, name, remote_branch_fetch_mode, &workspace, cx).await?
    {
        target = git::repository::CreateWorktreeTarget::Detached {
            base_sha: Some(base_ref),
        };
    }

    let tracked_branch = match &branch_target {
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name,
            branch_name,
        } if check_out_branch => {
            Some((branch_name.clone(), format!("{remote_name}/{branch_name}")))
        }
        NewWorktreeBranchTarget::CurrentBranch
        | NewWorktreeBranchTarget::ExistingBranch { .. }
        | NewWorktreeBranchTarget::RemoteBranch { .. } => None,
    };

    let mut rng = rand::rng();

    let mut new_branches = Vec::new();
    for repository in &git_repos {
        if let Some(branch) = branch_about_to_be_created(repository, &target, cx).await {
            new_branches.push((repository.clone(), branch));
        }
    }

    let (creation_infos, path_remapping) = cx.update(|_, cx| {
        start_worktree_creations(
            &git_repos,
            worktree_name,
            &existing_worktree_names,
            &existing_worktree_paths,
            target,
            &worktree_directory_setting,
            &mut rng,
            cx,
        )
    })??;

    let fs = cx.update(|_, cx| <dyn Fs>::global(cx))?;

    let created_paths = match await_and_rollback_on_failure(creation_infos, fs, cx).await {
        Ok(created_paths) => created_paths,
        Err(error) => {
            for (repository, branch) in new_branches {
                delete_branch_left_behind(&repository, branch, cx)
                    .await
                    .log_err();
            }
            return Err(error);
        }
    };

    if let Some((branch, upstream)) = tracked_branch {
        for repository in &git_repos {
            set_new_branch_upstream(repository, branch.clone(), upstream.clone(), cx).await?;
        }
    }

    let has_non_git = !non_git_paths.is_empty();
    let mut unchanged_paths = non_git_paths;
    unchanged_paths.extend(preserved_git_paths);
    let mut all_paths = created_paths;
    all_paths.extend(unchanged_paths.iter().cloned());

    open_worktree_workspace(
        all_paths,
        path_remapping,
        unchanged_paths,
        has_non_git,
        previous_state,
        workspace,
        window_handle,
        WorktreeOperation::Create,
        cx,
    )
    .await
}

async fn do_create_requested_worktree(
    git_repos: Vec<Entity<Repository>>,
    non_git_paths: Vec<PathBuf>,
    preserved_git_paths: Vec<PathBuf>,
    request: NewWorktreeRequest,
    open_in_new_window: bool,
    fetch_askpass_delegates: Vec<AskPassDelegate>,
    remote_branch_fetch_mode: RemoteBranchFetchMode,
    previous_state: PreviousWorkspaceState,
    workspace: WeakEntity<Workspace>,
    window_handle: Option<gpui::WindowHandle<MultiWorkspace>>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<Entity<Workspace>> {
    let repository = git_repos
        .first()
        .cloned()
        .ok_or_else(|| anyhow!("{} is not open", request.repository.display()))?;

    if remote_branch_fetch_mode.should_fetch()
        && let Some(remote) = request.remote_to_fetch()
    {
        fetch_worktree_base(
            std::slice::from_ref(&repository),
            remote,
            fetch_askpass_delegates,
            cx,
        )
        .await?;
    }
    let request = if let Some(local_ref) = request.local_base_ref().map(str::to_string) {
        let branches = read_branches_for_base(&repository, &local_ref, cx).await?;
        request.with_fresh_base(&branches)
    } else {
        request
    };

    let fs = cx.update(|_, cx| <dyn Fs>::global(cx))?;
    let is_local_project =
        workspace.read_with(cx, |workspace, cx| workspace.project().read(cx).is_local())?;
    let path = if is_local_project {
        resolve_symlinks(fs.as_ref(), &request.path).await
    } else {
        request.path.clone()
    };
    // The dialog checked the folder when it was edited, which can be long ago. A failed `git
    // worktree add` is rolled back by deleting the folder, so a folder that has files by now
    // must never reach git.
    match crate::worktree_dialog::check_worktree_path(fs.as_ref(), &path).await {
        crate::worktree_dialog::PathStatus::Available => {}
        crate::worktree_dialog::PathStatus::Checking
        | crate::worktree_dialog::PathStatus::NotEmpty => {
            anyhow::bail!("{} already exists and is not empty", path.display())
        }
        crate::worktree_dialog::PathStatus::NotADirectory => {
            anyhow::bail!("{} is a file", path.display())
        }
        crate::worktree_dialog::PathStatus::UnderAFile(file) => {
            anyhow::bail!("{} is a file", file.display())
        }
        crate::worktree_dialog::PathStatus::Unreadable(error) => {
            anyhow::bail!("Cannot read {}: {error}", path.display())
        }
    }
    let target = request.target();
    let new_branch = branch_about_to_be_created(&repository, &target, cx).await;
    let (work_directory, receiver) = cx.update(|_, cx| {
        repository.update(cx, |repository, _| {
            (
                repository.work_directory_abs_path.to_path_buf(),
                repository.create_worktree(target, path.clone()),
            )
        })
    })?;
    let creation =
        await_and_rollback_on_failure(vec![(repository.clone(), path.clone(), receiver)], fs, cx)
            .await;
    let created_paths = match creation {
        Ok(created_paths) => created_paths,
        Err(error) => {
            if let Some(branch) = new_branch {
                delete_branch_left_behind(&repository, branch, cx)
                    .await
                    .log_err();
            }
            return Err(error);
        }
    };

    if let Some((branch, upstream)) = request.upstream() {
        set_new_branch_upstream(&repository, branch, upstream, cx).await?;
    }

    let has_non_git = !non_git_paths.is_empty();
    let mut unchanged_paths = non_git_paths;
    unchanged_paths.extend(preserved_git_paths);
    let mut all_paths = created_paths;
    all_paths.extend(unchanged_paths.iter().cloned());

    if open_in_new_window {
        workspace
            .update(cx, |workspace, cx| {
                workspace.set_active_worktree_creation(None, false, cx);
            })
            .log_err();
        let open = workspace.update_in(cx, |workspace, window, cx| {
            workspace.open_workspace_for_paths(OpenMode::NewWindow, all_paths, window, cx)
        })?;
        return open.await;
    }

    open_worktree_workspace(
        all_paths,
        vec![(work_directory, path)],
        unchanged_paths,
        has_non_git,
        previous_state,
        workspace,
        window_handle,
        WorktreeOperation::Create,
        cx,
    )
    .await
}

pub fn resolve_worktree_switch_remapping(
    selected_worktree_path: &std::path::Path,
    repo_work_dirs_and_worktrees: &[(PathBuf, Vec<git::repository::Worktree>)],
) -> anyhow::Result<Vec<(PathBuf, PathBuf)>> {
    if repo_work_dirs_and_worktrees.len() <= 1 {
        return Ok(repo_work_dirs_and_worktrees
            .iter()
            .map(|(work_dir, _)| (work_dir.clone(), selected_worktree_path.to_path_buf()))
            .collect());
    }

    let selected_basename = selected_worktree_path.file_name();
    let selected_ref_name = repo_work_dirs_and_worktrees
        .iter()
        .flat_map(|(_, worktrees)| worktrees.iter())
        .find(|worktree| worktree.path == selected_worktree_path)
        .and_then(|worktree| worktree.ref_name.clone());

    let mut remapping = Vec::with_capacity(repo_work_dirs_and_worktrees.len());
    for (work_dir, worktrees) in repo_work_dirs_and_worktrees {
        let basename_matches: Vec<&git::repository::Worktree> = worktrees
            .iter()
            .filter(|worktree| {
                selected_basename.is_some() && worktree.path.file_name() == selected_basename
            })
            .collect();

        let resolved_path = if worktrees
            .iter()
            .any(|worktree| worktree.path == selected_worktree_path)
        {
            Some(selected_worktree_path.to_path_buf())
        } else if basename_matches.len() == 1 {
            Some(basename_matches[0].path.clone())
        } else if basename_matches.is_empty() {
            match selected_ref_name.as_ref() {
                Some(selected_ref_name) => {
                    let branch_matches: Vec<&git::repository::Worktree> = worktrees
                        .iter()
                        .filter(|worktree| worktree.ref_name.as_ref() == Some(selected_ref_name))
                        .collect();
                    (branch_matches.len() == 1).then(|| branch_matches[0].path.clone())
                }
                None => None,
            }
        } else {
            None
        };

        let target_path = resolved_path.unwrap_or_else(|| work_dir.clone());
        remapping.push((work_dir.clone(), target_path));
    }

    Ok(remapping)
}

pub async fn resolve_worktree_switch_targets(
    selected_worktree_path: &std::path::Path,
    git_repos: &[Entity<Repository>],
    non_git_paths: &[PathBuf],
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<(Vec<PathBuf>, Vec<(PathBuf, PathBuf)>)> {
    if git_repos.len() <= 1 {
        let path_remapping = git_repos
            .iter()
            .map(|repo| {
                let work_dir =
                    cx.update(|_, cx| repo.read(cx).work_directory_abs_path.to_path_buf())?;
                anyhow::Ok((work_dir, selected_worktree_path.to_path_buf()))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        let mut all_paths = vec![selected_worktree_path.to_path_buf()];
        all_paths.extend(non_git_paths.iter().cloned());
        return Ok((all_paths, path_remapping));
    }

    let mut repo_work_dirs_and_worktrees = Vec::with_capacity(git_repos.len());
    for repo in git_repos {
        let work_dir = cx.update(|_, cx| repo.read(cx).work_directory_abs_path.to_path_buf())?;
        let worktrees_request = cx.update(|_, cx| repo.update(cx, |repo, _| repo.worktrees()))?;
        let worktrees = match worktrees_request.await {
            Ok(Ok(worktrees)) => worktrees,
            Ok(Err(err)) => return Err(err),
            Err(_) => return Err(anyhow!("Worktree listing was cancelled")),
        };
        repo_work_dirs_and_worktrees.push((work_dir, worktrees));
    }

    let path_remapping =
        resolve_worktree_switch_remapping(selected_worktree_path, &repo_work_dirs_and_worktrees)?;

    let mut all_paths = Vec::new();
    for (_, target_path) in &path_remapping {
        if !all_paths.iter().any(|path| path == target_path) {
            all_paths.push(target_path.clone());
        }
    }
    all_paths.extend(non_git_paths.iter().cloned());
    Ok((all_paths, path_remapping))
}

pub fn handle_open_worktree_in_new_window(
    workspace: &mut Workspace,
    action: &zed_actions::OpenWorktreeInNewWindow,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<Workspace>,
) {
    let project = workspace.project().clone();
    let (git_repos, non_git_paths) = classify_worktrees(project.read(cx), cx);
    let selected_path = action.path.clone();
    let weak_workspace = workspace.weak_handle();

    cx.spawn_in(window, async move |_workspace, mut cx| {
        let resolved =
            resolve_worktree_switch_targets(&selected_path, &git_repos, &non_git_paths, &mut cx)
                .await;
        match resolved {
            Ok((all_paths, _)) => {
                weak_workspace.update_in(cx, |workspace, window, cx| {
                    workspace
                        .open_workspace_for_paths(OpenMode::NewWindow, all_paths, window, cx)
                        .detach_and_log_err(cx);
                })?;
            }
            Err(err) => {
                weak_workspace
                    .update(cx, |_workspace, cx| {
                        show_error_toast(cx.entity(), "worktree open", anyhow!("{err:#}"), cx);
                    })
                    .ok();
            }
        }
        anyhow::Ok(())
    })
    .detach_and_log_err(cx);
}

async fn do_switch_worktree(
    worktree_path: PathBuf,
    git_repos: Vec<Entity<Repository>>,
    non_git_paths: Vec<PathBuf>,
    previous_state: PreviousWorkspaceState,
    workspace: WeakEntity<Workspace>,
    window_handle: Option<gpui::WindowHandle<MultiWorkspace>>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<Entity<Workspace>> {
    let (all_paths, path_remapping) =
        resolve_worktree_switch_targets(&worktree_path, &git_repos, &non_git_paths, cx).await?;
    let has_non_git = !non_git_paths.is_empty();

    open_worktree_workspace(
        all_paths,
        path_remapping,
        non_git_paths,
        has_non_git,
        previous_state,
        workspace,
        window_handle,
        WorktreeOperation::Switch,
        cx,
    )
    .await
}

/// Core workspace opening logic shared by both create and switch flows.
/// Returns the newly opened workspace entity.
async fn open_worktree_workspace(
    all_paths: Vec<PathBuf>,
    path_remapping: Vec<(PathBuf, PathBuf)>,
    unchanged_paths: Vec<PathBuf>,
    has_non_git: bool,
    previous_state: PreviousWorkspaceState,
    workspace: WeakEntity<Workspace>,
    window_handle: Option<gpui::WindowHandle<MultiWorkspace>>,
    operation: WorktreeOperation,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<Entity<Workspace>> {
    let window_handle = window_handle
        .ok_or_else(|| anyhow!("No window handle available for workspace creation"))?;

    let path_list = util::path_list::PathList::new(&all_paths);
    let open_in_another_window = cx.update(|_, cx| {
        MultiWorkspace::workspace_in_other_window(&path_list, window_handle.window_id(), cx)
    })?;
    if let Some((other_window, open_workspace)) = open_in_another_window {
        workspace
            .update(cx, |workspace, cx| {
                workspace.set_active_worktree_creation(None, false, cx);
            })
            .log_err();
        other_window.update(cx, |multi_workspace, window, cx| {
            window.activate_window();
            multi_workspace.activate(open_workspace.clone(), None, window, cx);
        })?;
        return Ok(open_workspace);
    }

    let focused_dock = previous_state.focused_dock;

    let is_creating_new_worktree = matches!(operation, WorktreeOperation::Create);

    let transfer_state = is_creating_new_worktree;

    let source_for_transfer = if transfer_state {
        Some(workspace.clone())
    } else {
        None
    };

    let workspace_task = window_handle.update(cx, |multi_workspace, window, cx| {
        let init: Option<
            Box<
                dyn FnOnce(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>) + Send,
            >,
        > = if transfer_state {
            let dock_structure = previous_state.dock_structure;
            Some(Box::new(
                move |workspace: &mut Workspace,
                      window: &mut gpui::Window,
                      cx: &mut gpui::Context<Workspace>| {
                    workspace.set_dock_structure(dock_structure, window, cx);
                },
            ))
        } else {
            None
        };

        multi_workspace.find_or_create_workspace(
            path_list,
            None,
            init,
            OpenMode::Add,
            source_for_transfer.clone(),
            window,
            cx,
        )
    })?;

    let new_workspace = workspace_task.await?;

    let panels_task = new_workspace.update(cx, |workspace, _cx| workspace.take_panels_task());

    if let Some(task) = panels_task {
        task.await.log_err();
    }

    new_workspace
        .update(cx, |workspace, cx| {
            workspace.project().read(cx).wait_for_initial_scan(cx)
        })
        .await;

    new_workspace
        .update(cx, |workspace, cx| {
            let repos = workspace
                .project()
                .read(cx)
                .repositories(cx)
                .values()
                .cloned()
                .collect::<Vec<_>>();

            let tasks = repos
                .into_iter()
                .map(|repo| repo.update(cx, |repo, _| repo.barrier()));
            futures::future::join_all(tasks)
        })
        .await;

    maybe_propagate_worktree_trust(&workspace, &new_workspace, &all_paths, cx);

    if transfer_state {
        window_handle.update(cx, |_multi_workspace, window, cx| {
            new_workspace.update(cx, |workspace, cx| {
                if has_non_git {
                    struct WorktreeCreationToast;
                    let toast_id =
                        workspace::notifications::NotificationId::unique::<WorktreeCreationToast>();
                    workspace.show_toast(
                        workspace::Toast::new(
                            toast_id,
                            "Some project folders are not git repositories. \
                             They were included as-is without creating a worktree.",
                        ),
                        cx,
                    );
                }

                // Remap every previously-open file path into the new worktree.
                let remap_path = |original_path: PathBuf| -> Option<PathBuf> {
                    let best_match = path_remapping
                        .iter()
                        .filter_map(|(old_root, new_root)| {
                            original_path.strip_prefix(old_root).ok().map(|relative| {
                                (old_root.components().count(), new_root.join(relative))
                            })
                        })
                        .max_by_key(|(depth, _)| *depth);

                    if let Some((_, remapped_path)) = best_match {
                        return Some(remapped_path);
                    }

                    for unchanged_path in &unchanged_paths {
                        if original_path.starts_with(unchanged_path) {
                            return Some(original_path);
                        }
                    }
                    None
                };

                let remapped_active_path =
                    previous_state.active_file_path.and_then(|p| remap_path(p));

                let mut paths_to_open: Vec<PathBuf> = Vec::new();
                let mut seen = HashSet::default();
                for path in previous_state.open_file_paths {
                    if let Some(remapped) = remap_path(path) {
                        if remapped_active_path.as_ref() != Some(&remapped)
                            && seen.insert(remapped.clone())
                        {
                            paths_to_open.push(remapped);
                        }
                    }
                }

                if let Some(active) = &remapped_active_path {
                    if seen.insert(active.clone()) {
                        paths_to_open.push(active.clone());
                    }
                }

                if !paths_to_open.is_empty() {
                    let should_focus_center = focused_dock.is_none();
                    let open_task = workspace.open_paths(
                        paths_to_open,
                        workspace::OpenOptions {
                            focus: Some(false),
                            ..Default::default()
                        },
                        None,
                        window,
                        cx,
                    );
                    cx.spawn_in(window, async move |workspace, cx| {
                        for item in open_task.await.into_iter().flatten() {
                            item.log_err();
                        }
                        if should_focus_center {
                            workspace.update_in(cx, |workspace, window, cx| {
                                workspace.focus_center_pane(window, cx);
                            })?;
                        }
                        anyhow::Ok(())
                    })
                    .detach_and_log_err(cx);
                }
            });
        })?;
    }

    // Clear the creation status on the SOURCE workspace so its title bar
    // stops showing the loading indicator immediately.
    workspace
        .update(cx, |ws, cx| {
            ws.set_active_worktree_creation(None, false, cx);
        })
        .ok();

    window_handle.update(cx, |multi_workspace, window, cx| {
        multi_workspace.activate(new_workspace.clone(), source_for_transfer, window, cx);

        if is_creating_new_worktree {
            new_workspace.update(cx, |workspace, cx| {
                if let Some(dock_position) = focused_dock {
                    let dock = workspace.dock_at_position(dock_position);
                    if let Some(panel) = dock.read(cx).active_panel() {
                        panel.activation_focus_handle(cx).focus(window, cx);
                    }
                }
            });
        }
    })?;

    Ok(new_workspace)
}

#[cfg(test)]
#[path = "worktree_service_tests.rs"]
mod worktree_service_tests;

#[cfg(test)]
#[path = "worktree_dialog_target_tests.rs"]
mod worktree_target_mass_tests;

#[cfg(test)]
#[path = "worktree_remap_mass_tests.rs"]
mod worktree_remap_mass_tests;

#[cfg(test)]
#[path = "worktree_remap_mass_tests_2.rs"]
mod worktree_remap_mass_tests_2;

#[cfg(test)]
#[path = "worktree_remap_mass_tests_3.rs"]
mod worktree_remap_mass_tests_3;

#[cfg(test)]
#[path = "worktree_remap_mass_tests_4.rs"]
mod worktree_remap_mass_tests_4;

#[cfg(test)]
mod tests {
    use super::*;
    use fs::Fs;
    use gpui::TestAppContext;
    use language::language_settings::AllLanguageSettings;
    use project::project_settings::ProjectSettings;
    use project::{FakeFs, WorktreeSettings};
    use serde_json::json;
    use settings::SettingsStore;
    use std::path::{Path, PathBuf};
    use theme::LoadThemes;
    use util::path;
    use workspace::WorkspaceSettings;

    fn init_test(cx: &mut TestAppContext) {
        zlog::init_test();
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(LoadThemes::JustBase, cx);
            AllLanguageSettings::register(cx);
            editor::init(cx);
            ProjectSettings::register(cx);
            WorktreeSettings::register(cx);
            WorkspaceSettings::register(cx);
        });
    }

    #[gpui::test]
    async fn test_linked_worktree_inherits_trust_from_main_worktree(cx: &mut TestAppContext) {
        init_test(cx);
        cx.update(|cx| {
            project::trusted_worktrees::init(collections::HashMap::default(), cx);
        });

        let fs = FakeFs::new(cx.background_executor.clone());
        cx.update(|cx| <dyn Fs>::set_global(fs.clone(), cx));
        fs.insert_tree(
            "/root",
            json!({
                "project": {
                    ".git": {},
                    "src": {
                        "main.rs": "fn main() {}",
                    },
                },
            }),
        )
        .await;

        let main_project_root = PathBuf::from(path!("/root/project"));
        let project =
            Project::test_with_worktree_trust(fs.clone(), [main_project_root.as_path()], cx).await;
        project
            .update(cx, |project, cx| project.git_scans_complete(cx))
            .await;

        // The main worktree starts restricted; trust it explicitly
        let worktree_store = project.read_with(cx, |project, _| project.worktree_store());
        let main_worktree_id = worktree_store.read_with(cx, |store, cx| {
            store
                .worktrees()
                .next()
                .map(|wt| wt.read(cx).id())
                .expect("should have a worktree")
        });
        let trusted_store = cx
            .read(|cx| project::trusted_worktrees::TrustedWorktrees::try_get_global(cx))
            .expect("trust store should exist");
        trusted_store.update(cx, |store, cx| {
            store.trust(
                &worktree_store,
                collections::HashSet::from_iter([project::trusted_worktrees::PathTrust::Worktree(
                    main_worktree_id,
                )]),
                cx,
            );
        });

        // Verify main worktree is now trusted
        let has_restricted = cx.read(|cx| {
            project::trusted_worktrees::TrustedWorktrees::has_restricted_worktrees(
                &worktree_store,
                cx,
            )
        });
        assert!(
            !has_restricted,
            "main worktree should be trusted after explicit trust"
        );

        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        multi_workspace.update(cx, |multi_workspace, cx| {
            multi_workspace.retain_active_workspace(cx);
        });

        // Create a linked worktree from the trusted main worktree
        let main_workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        main_workspace.update_in(cx, |workspace, window, cx| {
            handle_create_worktree(
                workspace,
                &zed_actions::CreateWorktree {
                    worktree_name: Some("feature".to_string()),
                    branch_target: NewWorktreeBranchTarget::CurrentBranch,
                },
                window,
                None,
                cx,
            );
        });
        cx.run_until_parked();

        // The new workspace (linked worktree) should inherit trust
        let new_workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let new_worktree_store =
            new_workspace.read_with(cx, |ws, cx| ws.project().read(cx).worktree_store());
        let new_has_restricted = cx.read(|cx| {
            project::trusted_worktrees::TrustedWorktrees::has_restricted_worktrees(
                &new_worktree_store,
                cx,
            )
        });
        assert!(
            !new_has_restricted,
            "linked worktree should inherit trust from the main worktree"
        );

        // The security modal should not be showing
        let has_modal = new_workspace.read_with(cx, |ws, cx| {
            ws.active_modal::<workspace::security_modal::SecurityModal>(cx)
                .is_some()
        });
        assert!(
            !has_modal,
            "security modal should not show for a linked worktree created from a trusted main worktree"
        );
    }

    async fn git_project_with_a_worktree_folder(
        cx: &mut TestAppContext,
    ) -> (Arc<FakeFs>, Entity<Project>) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        cx.update(|cx| <dyn Fs>::set_global(fs.clone(), cx));
        fs.insert_tree(
            path!("/root"),
            json!({
                "project": {
                    ".git": {},
                    "src": { "main.rs": "fn main() {}" },
                },
                "feature": {
                    "src": { "main.rs": "fn main() {}" },
                },
            }),
        )
        .await;
        let project = Project::test(fs.clone(), [path!("/root/project").as_ref()], cx).await;
        project
            .update(cx, |project, cx| project.git_scans_complete(cx))
            .await;
        (fs, project)
    }

    fn switch_to_feature_worktree() -> zed_actions::SwitchWorktree {
        zed_actions::SwitchWorktree {
            path: PathBuf::from(path!("/root/feature")),
            display_name: "feature".to_string(),
        }
    }

    #[gpui::test]
    async fn test_switching_worktree_keeps_the_source_project_in_the_window(
        cx: &mut TestAppContext,
    ) {
        let (_fs, project) = git_project_with_a_worktree_folder(cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let main_workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());

        main_workspace.update_in(cx, |workspace, window, cx| {
            handle_switch_worktree(workspace, &switch_to_feature_worktree(), window, None, cx);
        });
        cx.run_until_parked();

        multi_workspace.read_with(cx, |multi_workspace, cx| {
            assert_eq!(
                multi_workspace.workspaces().count(),
                2,
                "the worktree opens next to the source project in the same window"
            );
            assert_ne!(multi_workspace.workspace(), &main_workspace);
            assert!(
                multi_workspace
                    .workspaces()
                    .any(|workspace| workspace == &main_workspace),
                "the source project stays in the window"
            );
            assert_eq!(
                multi_workspace.workspace().read(cx).root_paths(cx),
                vec![Arc::from(Path::new(path!("/root/feature")))]
            );
        });
        assert!(
            main_workspace.read_with(cx, |workspace, _| workspace.session_id().is_some()),
            "the source project is not detached from the session"
        );
        assert_eq!(cx.update(|_, cx| cx.windows().len()), 1);
    }

    #[gpui::test]
    async fn test_several_worktrees_of_one_repository_stay_open_together(cx: &mut TestAppContext) {
        let (fs, project) = git_project_with_a_worktree_folder(cx).await;
        fs.insert_tree(
            path!("/root/hotfix"),
            json!({ "src": { "main.rs": "fn main() {}" } }),
        )
        .await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let main_workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());

        // The worktree folders of the fake file system are not repositories of their own, so
        // every switch starts from the main checkout, as the branches popup there would.
        let switch_from_main_checkout =
            |action: zed_actions::SwitchWorktree, cx: &mut gpui::VisualTestContext| {
                main_workspace.update_in(cx, |workspace, window, cx| {
                    handle_switch_worktree(workspace, &action, window, None, cx);
                });
                cx.run_until_parked();
            };

        switch_from_main_checkout(switch_to_feature_worktree(), cx);
        let feature_workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        switch_from_main_checkout(
            zed_actions::SwitchWorktree {
                path: PathBuf::from(path!("/root/hotfix")),
                display_name: "hotfix".to_string(),
            },
            cx,
        );

        multi_workspace.read_with(cx, |multi_workspace, cx| {
            let mut root_paths = multi_workspace
                .workspaces()
                .map(|workspace| workspace.read(cx).root_paths(cx))
                .collect::<Vec<_>>();
            root_paths.sort();
            assert_eq!(
                root_paths,
                vec![
                    vec![Arc::from(Path::new(path!("/root/feature")))],
                    vec![Arc::from(Path::new(path!("/root/hotfix")))],
                    vec![Arc::from(Path::new(path!("/root/project")))],
                ],
                "the main checkout and both worktrees are open in the one window"
            );
            assert_eq!(
                multi_workspace.workspace().read(cx).root_paths(cx),
                vec![Arc::from(Path::new(path!("/root/hotfix")))]
            );
        });

        switch_from_main_checkout(switch_to_feature_worktree(), cx);
        multi_workspace.read_with(cx, |multi_workspace, _| {
            assert_eq!(
                multi_workspace.workspaces().count(),
                3,
                "switching back to an open worktree does not open it a second time"
            );
            assert_eq!(multi_workspace.workspace(), &feature_workspace);
        });
        assert!(
            main_workspace.read_with(cx, |workspace, _| workspace.session_id().is_some()),
            "the main checkout stays part of the session"
        );
        assert_eq!(cx.update(|_, cx| cx.windows().len()), 1);
    }

    #[gpui::test]
    async fn test_switching_to_a_worktree_open_in_another_window_focuses_it(
        cx: &mut TestAppContext,
    ) {
        let (fs, project) = git_project_with_a_worktree_folder(cx).await;
        let feature_project = Project::test(fs, [path!("/root/feature").as_ref()], cx).await;
        let main_window = cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let feature_window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(feature_project, window, cx));
        cx.run_until_parked();
        let feature_workspace = feature_window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();

        main_window
            .update(cx, |multi_workspace, window, cx| {
                multi_workspace
                    .workspace()
                    .clone()
                    .update(cx, |workspace, cx| {
                        handle_switch_worktree(
                            workspace,
                            &switch_to_feature_worktree(),
                            window,
                            None,
                            cx,
                        );
                    });
            })
            .unwrap();
        cx.run_until_parked();

        main_window
            .read_with(cx, |multi_workspace, cx| {
                assert_eq!(
                    multi_workspace.workspaces().count(),
                    1,
                    "a worktree open in another window is not opened a second time"
                );
                assert!(
                    multi_workspace
                        .workspace()
                        .read(cx)
                        .active_worktree_creation()
                        .label
                        .is_none(),
                    "the source title bar stops showing the loading state"
                );
            })
            .unwrap();
        feature_window
            .read_with(cx, |multi_workspace, _| {
                assert_eq!(multi_workspace.workspace(), &feature_workspace);
            })
            .unwrap();
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    }

    #[gpui::test]
    async fn test_creating_a_worktree_in_one_repository_preserves_other_repositories(
        cx: &mut TestAppContext,
    ) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        cx.update(|cx| <dyn Fs>::set_global(fs.clone(), cx));
        fs.insert_tree(
            path!("/root"),
            json!({
                "frontend": { ".git": {}, "main.rs": "" },
                "backend": { ".git": {}, "main.rs": "" },
            }),
        )
        .await;
        fs.insert_branches(
            Path::new(path!("/root/frontend/.git")),
            &["main", "feature"],
        );
        fs.insert_branches(Path::new(path!("/root/backend/.git")), &["main"]);
        let project = Project::test(
            fs.clone(),
            [
                path!("/root/frontend").as_ref(),
                path!("/root/backend").as_ref(),
            ],
            cx,
        )
        .await;
        project
            .update(cx, |project, cx| project.git_scans_complete(cx))
            .await;
        let frontend = project.read_with(cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .find(|repository| {
                    repository.read(cx).work_directory_abs_path.as_ref()
                        == Path::new(path!("/root/frontend"))
                })
                .cloned()
                .expect("the frontend repository is found")
        });
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let main_workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());

        main_workspace.update_in(cx, |workspace, window, cx| {
            handle_create_worktree_in_repository(
                workspace,
                frontend.clone(),
                &zed_actions::CreateWorktree {
                    worktree_name: Some("feature-tree".to_string()),
                    branch_target: NewWorktreeBranchTarget::ExistingBranch {
                        name: "feature".to_string(),
                    },
                },
                window,
                None,
                cx,
            );
        });
        cx.run_until_parked();

        let roots = multi_workspace.read_with(cx, |multi_workspace, cx| {
            assert_ne!(multi_workspace.workspace(), &main_workspace);
            multi_workspace.workspace().read(cx).root_paths(cx)
        });
        assert_eq!(
            roots.len(),
            2,
            "the selected repository gets the new worktree and other repositories are preserved: {roots:?}"
        );
        assert!(
            roots.iter().any(|root| {
                root.ends_with("feature-tree/frontend") || root.ends_with("feature-tree")
            }),
            "{roots:?}"
        );
        assert!(
            roots
                .iter()
                .any(|root| root.as_ref() == Path::new(path!("/root/backend"))),
            "{roots:?}"
        );
        let worktrees = frontend
            .update(cx, |repository, _| repository.worktrees())
            .await
            .unwrap()
            .unwrap();
        let created = worktrees
            .iter()
            .find(|worktree| {
                worktree.path.ends_with("feature-tree")
                    || worktree.path.ends_with("feature-tree/frontend")
            })
            .unwrap_or_else(|| panic!("the worktree was created: {worktrees:?}"));
        assert_eq!(
            created.ref_name.as_deref(),
            Some("refs/heads/feature"),
            "like IntelliJ's New Worktree from 'feature'…, the branch is checked out instead of a detached HEAD"
        );
    }

    #[gpui::test]
    async fn test_a_remote_branch_checked_out_in_a_new_worktree_tracks_it_and_keeps_tabs(
        cx: &mut TestAppContext,
    ) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        cx.update(|cx| <dyn Fs>::set_global(fs.clone(), cx));
        fs.insert_tree(
            path!("/root"),
            json!({
                "frontend": { ".git": {}, "main.rs": "" },
                "backend": { ".git": {}, "lib.rs": "" },
            }),
        )
        .await;
        let frontend_dot_git = Path::new(path!("/root/frontend/.git"));
        fs.insert_branches(frontend_dot_git, &["main", "origin/review"]);
        let project = Project::test(
            fs.clone(),
            [
                path!("/root/frontend").as_ref(),
                path!("/root/backend").as_ref(),
            ],
            cx,
        )
        .await;
        project
            .update(cx, |project, cx| project.git_scans_complete(cx))
            .await;
        let frontend = project.read_with(cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .find(|repository| {
                    repository.read(cx).work_directory_abs_path.as_ref()
                        == Path::new(path!("/root/frontend"))
                })
                .cloned()
                .expect("the frontend repository is found")
        });
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let main_workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let open_file = PathBuf::from(path!("/root/backend/lib.rs"));
        main_workspace
            .update_in(cx, |workspace, window, cx| {
                workspace.open_abs_path(open_file.clone(), Default::default(), window, cx)
            })
            .await
            .expect("the file opens");

        main_workspace.update_in(cx, |workspace, window, cx| {
            handle_create_worktree_in_repository(
                workspace,
                frontend,
                &zed_actions::CreateWorktree {
                    worktree_name: Some("review-tree".to_string()),
                    branch_target: NewWorktreeBranchTarget::RemoteBranch {
                        remote_name: "origin".to_string(),
                        branch_name: "review".to_string(),
                    },
                },
                window,
                None,
                cx,
            );
        });
        cx.run_until_parked();

        let upstream = fs
            .with_git_state(frontend_dot_git, false, |state| {
                state
                    .upstreams
                    .get("review")
                    .map(|upstream| upstream.ref_name.to_string())
            })
            .expect("the repository exists");
        assert_eq!(upstream.as_deref(), Some("refs/remotes/origin/review"));
        let open_files = multi_workspace.read_with(cx, |multi_workspace, cx| {
            let workspace = multi_workspace.workspace();
            assert_ne!(workspace, &main_workspace);
            let workspace = workspace.read(cx);
            workspace
                .items(cx)
                .filter_map(|item| item.project_path(cx))
                .filter_map(|path| workspace.project().read(cx).absolute_path(&path, cx))
                .collect::<Vec<_>>()
        });
        assert_eq!(open_files, [open_file]);
    }

    #[test]
    fn test_switching_reaches_a_worktree_folder_named_like_the_project() {
        let worktree = |path: &str, is_main: bool| git::repository::Worktree {
            path: PathBuf::from(path),
            ref_name: None,
            sha: "abc".into(),
            is_main,
            is_bare: false,
        };
        let selected = PathBuf::from("/worktrees/calm-river/frontend");
        let repositories = vec![
            (
                PathBuf::from("/code/frontend"),
                vec![
                    worktree("/code/frontend", true),
                    worktree("/worktrees/calm-river/frontend", false),
                ],
            ),
            (
                PathBuf::from("/code/backend"),
                vec![worktree("/code/backend", true)],
            ),
        ];
        assert_eq!(
            resolve_worktree_switch_remapping(&selected, &repositories).unwrap(),
            vec![
                (PathBuf::from("/code/frontend"), selected.clone()),
                (
                    PathBuf::from("/code/backend"),
                    PathBuf::from("/code/backend")
                ),
            ]
        );
    }

    #[test]
    fn test_new_worktree_from_a_ref_checks_out_branches_like_intellij() {
        use git::repository::CreateWorktreeTarget;

        let local_branch = NewWorktreeBranchTarget::ExistingBranch {
            name: "feature".to_string(),
        };
        let remote_branch = NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "origin".to_string(),
            branch_name: "feature/login".to_string(),
        };
        let tag = NewWorktreeBranchTarget::ExistingBranch {
            name: "refs/tags/v1".to_string(),
        };
        assert_eq!(
            worktree_creation_target(&local_branch, true),
            CreateWorktreeTarget::ExistingBranch {
                branch_name: "feature".to_string()
            }
        );
        assert_eq!(
            worktree_creation_target(&remote_branch, true),
            CreateWorktreeTarget::NewBranch {
                branch_name: "feature/login".to_string(),
                base_sha: Some("refs/remotes/origin/feature/login".to_string()),
            },
            "a remote branch gets a local branch of the same name that tracks it"
        );
        assert_eq!(
            worktree_creation_target(&tag, true),
            CreateWorktreeTarget::Detached {
                base_sha: Some("refs/tags/v1".to_string())
            }
        );
        assert_eq!(
            worktree_creation_target(&local_branch, false),
            CreateWorktreeTarget::Detached {
                base_sha: Some("feature".to_string())
            },
            "the worktree picker keeps starting detached worktrees"
        );
    }

    #[test]
    fn test_remote_branch_name_parse() {
        assert_eq!(
            RemoteBranchName::parse("refs/remotes/origin/main"),
            Some(RemoteBranchName {
                remote_name: "origin".to_string(),
                branch_name: "main".to_string(),
            })
        );
        assert_eq!(
            RemoteBranchName::parse("upstream/feature/foo"),
            Some(RemoteBranchName {
                remote_name: "upstream".to_string(),
                branch_name: "feature/foo".to_string(),
            })
        );
        assert_eq!(RemoteBranchName::parse("main"), None);
        assert_eq!(RemoteBranchName::parse("origin/"), None);
        assert_eq!(RemoteBranchName::parse("/main"), None);
        assert_eq!(RemoteBranchName::parse("refs/remotes/origin/"), None);
        assert_eq!(RemoteBranchName::parse(""), None);
        assert_eq!(
            RemoteBranchName::parse("origin/ünï/fix").map(|remote| remote.display_name()),
            Some("origin/ünï/fix".to_string())
        );
    }

    #[test]
    fn test_worktree_create_targets() {
        let origin_main = default_remote("origin", "main");

        // Multiple repositories: only the current branch, regardless of default.
        assert_eq!(
            worktree_create_targets(true, Some(origin_main.clone()), Some("feature")),
            vec![WorktreeCreateTarget::CurrentBranch]
        );

        // Default branch differs from current: offer both, default first.
        assert_eq!(
            worktree_create_targets(false, Some(origin_main.clone()), Some("feature")),
            vec![
                WorktreeCreateTarget::DefaultBranch(origin_main.clone()),
                WorktreeCreateTarget::CurrentBranch,
            ]
        );

        // Current branch matches the default: only the default branch entry.
        assert_eq!(
            worktree_create_targets(false, Some(origin_main.clone()), Some("main")),
            vec![WorktreeCreateTarget::DefaultBranch(origin_main)]
        );

        // No default branch resolved: fall back to the current branch.
        assert_eq!(
            worktree_create_targets(false, None, Some("feature")),
            vec![WorktreeCreateTarget::CurrentBranch]
        );
    }

    #[test]
    fn test_worktree_create_target_branch_label() {
        let origin_main = default_remote("origin", "main");
        assert_eq!(
            WorktreeCreateTarget::DefaultBranch(origin_main).branch_label(false, Some("feature")),
            "origin/main"
        );
        assert_eq!(
            WorktreeCreateTarget::CurrentBranch.branch_label(false, Some("feature")),
            "feature"
        );
        // Detached HEAD falls back to "HEAD".
        assert_eq!(
            WorktreeCreateTarget::CurrentBranch.branch_label(false, None),
            "HEAD"
        );
        // Multiple repositories pluralize the current branch.
        assert_eq!(
            WorktreeCreateTarget::CurrentBranch.branch_label(true, Some("feature")),
            "current branches"
        );
    }

    fn remote(remote_name: &str, branch_name: &str) -> RemoteBranchName {
        RemoteBranchName {
            remote_name: remote_name.to_string(),
            branch_name: branch_name.to_string(),
        }
    }

    fn default_remote(remote_name: &str, branch_name: &str) -> DefaultBranch {
        DefaultBranch::Remote(remote(remote_name, branch_name))
    }

    #[test]
    fn remote_branch_names_split_at_the_first_slash() {
        for (name, parsed) in [
            ("a/b", Some(remote("a", "b"))),
            ("origin/feature/x/y", Some(remote("origin", "feature/x/y"))),
            ("refs/remotes/a/b", Some(remote("a", "b"))),
            (
                "refs/remotes/refs/remotes/x",
                Some(remote("refs", "remotes/x")),
            ),
            ("оригин/ветка", Some(remote("оригин", "ветка"))),
            ("origin/HEAD", Some(remote("origin", "HEAD"))),
            ("origin/🚀", Some(remote("origin", "🚀"))),
            ("refs/remotes/", None),
            ("refs/remotes/origin", None),
            ("/", None),
            ("//", None),
            ("origin", None),
            ("ветка", None),
        ] {
            assert_eq!(RemoteBranchName::parse(name), parsed, "{name:?}");
        }
    }

    #[test]
    fn remote_branch_names_read_back_from_their_display_name() {
        for name in ["origin/main", "upstream/feature/x", "fork/ветка/🚀"] {
            let parsed = RemoteBranchName::parse(name).expect("a remote branch name");
            assert_eq!(parsed.display_name(), name);
            assert_eq!(
                RemoteBranchName::parse(&parsed.display_name()),
                Some(parsed)
            );
        }
        let long_branch = "x".repeat(500);
        let parsed = RemoteBranchName::parse(&format!("origin/{long_branch}"));
        assert_eq!(parsed.map(|remote| remote.branch_name), Some(long_branch));
    }

    #[test]
    fn create_targets_become_branch_targets() {
        assert_eq!(
            WorktreeCreateTarget::CurrentBranch.branch_target(),
            NewWorktreeBranchTarget::CurrentBranch
        );
        assert_eq!(
            WorktreeCreateTarget::DefaultBranch(default_remote("upstream", "release/2024"))
                .branch_target(),
            NewWorktreeBranchTarget::RemoteBranch {
                remote_name: "upstream".to_string(),
                branch_name: "release/2024".to_string(),
            }
        );
    }

    #[test]
    fn a_detached_head_is_offered_beside_the_default_branch() {
        assert_eq!(
            worktree_create_targets(false, Some(default_remote("origin", "main")), None),
            vec![
                WorktreeCreateTarget::DefaultBranch(default_remote("origin", "main")),
                WorktreeCreateTarget::CurrentBranch,
            ]
        );
        assert_eq!(
            worktree_create_targets(false, None, None),
            vec![WorktreeCreateTarget::CurrentBranch]
        );
        assert_eq!(
            worktree_create_targets(true, None, None),
            vec![WorktreeCreateTarget::CurrentBranch]
        );
    }

    #[test]
    fn the_current_branch_matches_the_default_by_branch_name_only() {
        assert_eq!(
            worktree_create_targets(
                false,
                Some(default_remote("upstream", "main")),
                Some("main")
            ),
            vec![WorktreeCreateTarget::DefaultBranch(default_remote(
                "upstream", "main"
            ))],
            "a current main is the default branch whatever the remote is called"
        );
        assert_eq!(
            worktree_create_targets(
                false,
                Some(default_remote("origin", "feature/x")),
                Some("feature/x")
            ),
            vec![WorktreeCreateTarget::DefaultBranch(default_remote(
                "origin",
                "feature/x"
            ))]
        );
        assert_eq!(
            worktree_create_targets(false, Some(default_remote("origin", "main")), Some("Main"))
                .len(),
            2,
            "names compare exactly"
        );
    }

    #[test]
    fn branch_labels_name_the_default_branch_whatever_the_repositories() {
        let default = WorktreeCreateTarget::DefaultBranch(default_remote("origin", "ветка/🚀"));
        assert_eq!(default.branch_label(true, None), "origin/ветка/🚀");
        assert_eq!(default.branch_label(false, Some("x")), "origin/ветка/🚀");
        assert_eq!(
            WorktreeCreateTarget::CurrentBranch.branch_label(false, Some("ветка")),
            "ветка"
        );
        assert_eq!(
            WorktreeCreateTarget::CurrentBranch.branch_label(true, None),
            "current branches"
        );
        assert_eq!(
            WorktreeCreateTarget::CurrentBranch.branch_label(false, Some("")),
            ""
        );
    }

    #[test]
    fn branch_targets_resolve_to_the_ref_the_worktree_starts_from() {
        assert_eq!(
            resolve_worktree_branch_target(&NewWorktreeBranchTarget::CurrentBranch),
            None
        );
        for (name, resolved) in [
            ("feature", "feature"),
            ("refs/tags/v1", "refs/tags/v1"),
            ("ветка/фикс", "ветка/фикс"),
        ] {
            assert_eq!(
                resolve_worktree_branch_target(&NewWorktreeBranchTarget::ExistingBranch {
                    name: name.to_string()
                })
                .as_deref(),
                Some(resolved)
            );
        }
        assert_eq!(
            resolve_worktree_branch_target(&NewWorktreeBranchTarget::RemoteBranch {
                remote_name: "upstream".to_string(),
                branch_name: "feature/x".to_string(),
            })
            .as_deref(),
            Some("refs/remotes/upstream/feature/x")
        );
    }

    #[test]
    fn the_current_branch_always_starts_a_detached_worktree_at_head() {
        use git::repository::CreateWorktreeTarget;
        for check_out_branch in [false, true] {
            assert_eq!(
                worktree_creation_target(&NewWorktreeBranchTarget::CurrentBranch, check_out_branch),
                CreateWorktreeTarget::Detached { base_sha: None }
            );
        }
    }

    #[test]
    fn full_refs_and_remote_branches_start_detached_unless_the_branch_is_checked_out() {
        use git::repository::CreateWorktreeTarget;
        let full_ref = NewWorktreeBranchTarget::ExistingBranch {
            name: "refs/heads/feature".to_string(),
        };
        assert_eq!(
            worktree_creation_target(&full_ref, true),
            CreateWorktreeTarget::Detached {
                base_sha: Some("refs/heads/feature".to_string())
            },
            "only a short branch name is checked out"
        );
        let remote_branch = NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "origin".to_string(),
            branch_name: "ветка".to_string(),
        };
        assert_eq!(
            worktree_creation_target(&remote_branch, false),
            CreateWorktreeTarget::Detached {
                base_sha: Some("refs/remotes/origin/ветка".to_string())
            }
        );
        assert_eq!(
            worktree_creation_target(&remote_branch, true),
            CreateWorktreeTarget::NewBranch {
                branch_name: "ветка".to_string(),
                base_sha: Some("refs/remotes/origin/ветка".to_string()),
            }
        );
    }

    #[test]
    fn only_remote_branches_are_fetched_first() {
        assert_eq!(
            remote_branch_to_fetch(&NewWorktreeBranchTarget::CurrentBranch),
            None
        );
        assert_eq!(
            remote_branch_to_fetch(&NewWorktreeBranchTarget::ExistingBranch {
                name: "origin/main".to_string()
            }),
            None,
            "a local branch named like a remote one is not fetched"
        );
        assert_eq!(
            remote_branch_to_fetch(&NewWorktreeBranchTarget::RemoteBranch {
                remote_name: "upstream".to_string(),
                branch_name: "feature/x".to_string(),
            }),
            Some(("upstream", "feature/x"))
        );
        assert!(RemoteBranchFetchMode::Fetch.should_fetch());
        assert!(!RemoteBranchFetchMode::UseLocal.should_fetch());
    }

    #[test]
    fn fetch_errors_name_the_remote_branch_and_keep_gits_message() {
        let error = WorktreeFetchError {
            remote_name: "origin".to_string(),
            branch_name: "feature/x".to_string(),
            source: anyhow::anyhow!("fatal: unable to access 'https://example.com/'")
                .context("fetching origin"),
        };
        assert_eq!(error.remote_branch_name(), "origin/feature/x");
        assert_eq!(
            error.to_string(),
            "git fetch origin failed while creating worktree from origin/feature/x: fetching origin"
        );
        assert_eq!(
            error.output(),
            "git fetch origin failed:\nfetching origin: fatal: unable to access 'https://example.com/'"
        );
        assert_eq!(
            error.source().map(|source| source.to_string()).as_deref(),
            Some("fetching origin")
        );
        let wrapped = anyhow::Error::new(error).context("creating worktree");
        assert!(
            wrapped
                .chain()
                .any(|cause| cause.downcast_ref::<WorktreeFetchError>().is_some())
        );
    }
}
