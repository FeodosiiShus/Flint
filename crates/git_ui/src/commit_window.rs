//! A standalone commit window for one folder: a hidden workspace and project
//! for the folder, with the unchanged `CommitModal` over its Git panel.
//!
//! The commit window in an editor goes through the editor workspace's Git
//! panel. A caller that owns no editor (the Agents window, for the folder of
//! a session) cannot use that, so this file builds the smallest workspace
//! that behaves the same: a `Project` rooted at the folder, a hidden
//! `Workspace` over it with a `GitPanel` whose active repository is the
//! folder's, and the ordinary `CommitModal` toggled as a modal of that
//! workspace. The hidden workspace is never added to a dock; holding the
//! panel entity is enough for the modal to work.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use collections::HashSet;
use gpui::{
    App, AppContext, AsyncWindowContext, Context, DismissEvent, Entity, EventEmitter, FocusHandle,
    Focusable, IntoElement, Render, Subscription, Task, TitlebarOptions, WeakEntity, Window,
    WindowBounds, WindowHandle, WindowOptions, point, px, size,
};
use language::LanguageConfig;
use project::trusted_worktrees::{PathTrust, TrustedWorktrees};
use project::{LocalProjectFlags, Project};
use ui::prelude::*;
use util::ResultExt as _;
use workspace::{AppState, MultiWorkspace, Workspace};

use crate::branch_operations::branch_notification::{BranchNotification, NoticeActedEvent};
use crate::commit_modal::{CommitModal, ForceMode};
use crate::git_panel::GitPanel;
use git_ui_core::commit_window::{CommitWindowOutcome, CommitWindowRequest};

/// The smallest window a user can shrink Flint to; the dialog scrolls its
/// body inside it, as it does in the smallest editor window.
const WINDOW_MIN_SIZE: gpui::Size<gpui::Pixels> = size(px(405.), px(277.));
/// Size the window asks for, centered on the display it was opened from.
const WINDOW_SIZE: gpui::Size<gpui::Pixels> = size(px(685.), px(720.));

/// Installs the opener `git_ui_core::commit_window::open_commit_window`
/// calls. Called from `git_ui::init`, beside the file-history opener.
pub(crate) fn register(cx: &mut App) {
    git_ui_core::commit_window::set_commit_window_opener(
        |request: CommitWindowRequest, window: &mut Window, cx: &mut App| {
            let display = window.display(cx).map(|display| display.id());
            open(request, display, cx);
        },
        cx,
    );
}

fn open(
    request: CommitWindowRequest,
    display: Option<gpui::DisplayId>,
    cx: &mut App,
) -> Option<WindowHandle<CommitWindowView>> {
    let folder = request.folder.clone();
    let options = window_options(&folder, display, cx);
    match cx.open_window(options, move |window, cx| {
        cx.new(|cx| CommitWindowView::new(request, window, cx))
    }) {
        Ok(handle) => Some(handle),
        Err(error) => {
            log::error!(
                "failed to open the commit window for {}: {error:#}",
                folder.display()
            );
            None
        }
    }
}

fn window_options(folder: &Path, display: Option<gpui::DisplayId>, cx: &mut App) -> WindowOptions {
    WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(folder_title(folder).into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(9.), px(9.))),
        }),
        window_bounds: Some(WindowBounds::centered(WINDOW_SIZE, cx)),
        display_id: display,
        focus: true,
        show: true,
        is_movable: true,
        app_owns_titlebar_drag: true,
        window_min_size: Some(WINDOW_MIN_SIZE),
        app_id: release_channel::ReleaseChannel::try_global(cx)
            .map(|channel| channel.app_id().to_owned()),
        ..Default::default()
    }
}

/// The folder's own name; the window title gains the branch as soon as the
/// repository reports one (see [`CommitWindowView::refresh_title`]).
fn folder_title(folder: &Path) -> String {
    folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| folder.display().to_string())
}

/// The caller waiting to hear that the window closed, and whether anything
/// in the folder may have changed while it was open.
struct OutcomeSink {
    changed: bool,
    folder: PathBuf,
    answered: bool,
}

impl OutcomeSink {
    fn answer(&mut self, cx: &mut App) {
        if self.answered {
            return;
        }
        self.answered = true;
        git_ui_core::commit_window::close_commit_window(
            &self.folder,
            CommitWindowOutcome {
                closed: true,
                may_have_changed: self.changed,
            },
            cx,
        );
    }
}

/// The built workspace and everything the window drives through it.
struct BuiltWorkspace {
    multi_workspace: Entity<MultiWorkspace>,
    workspace: WeakEntity<Workspace>,
    panel: Entity<GitPanel>,
    modal: Option<Entity<CommitModal>>,
    branch: Option<String>,
    expect_modal: bool,
    /// A dismiss is waiting for the panel's work to settle (commit and push)
    /// before the window closes; the promise is the caller's answer.
    dismiss_pending: bool,
    /// The notices the dismissed dialog's work may report: only ones shown
    /// after the dismiss hold the window open.
    notices: NoticeWatch,
}

/// Which notices hold the window open after the dialog was dismissed:
/// only branch notices shown after the dismiss, and only until the user
/// closes them or uses an action that keeps them open.
#[derive(Default)]
struct NoticeWatch {
    /// Shown already when the dialog was dismissed; unrelated to its work.
    at_dismiss: Vec<workspace::notifications::NotificationId>,
    /// Shown after the dismiss and already followed for an acted action.
    followed: Vec<workspace::notifications::NotificationId>,
    /// Shown after the dismiss whose kept-open action was used: the user's
    /// answer to the notice, so it no longer holds the window.
    acted: Vec<workspace::notifications::NotificationId>,
    _subscriptions: Vec<Subscription>,
}

/// The window's life: still building its hidden workspace, or built and
/// showing the commit modal over it. The caller is answered from either
/// state, so closing the window early never leaves it waiting.
enum CommitWindowState {
    Building(OutcomeSink),
    Ready {
        built: BuiltWorkspace,
        sink: OutcomeSink,
    },
}

impl CommitWindowState {
    fn sink(&mut self) -> &mut OutcomeSink {
        match self {
            CommitWindowState::Building(sink) => sink,
            CommitWindowState::Ready { sink, .. } => sink,
        }
    }

    fn built(&self) -> Option<&BuiltWorkspace> {
        match self {
            CommitWindowState::Building(_) => None,
            CommitWindowState::Ready { built, .. } => Some(built),
        }
    }

    fn built_mut(&mut self) -> Option<&mut BuiltWorkspace> {
        match self {
            CommitWindowState::Building(_) => None,
            CommitWindowState::Ready { built, .. } => Some(built),
        }
    }
}

struct CommitWindowView {
    folder: PathBuf,
    state: CommitWindowState,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
    _load_task: Task<()>,
}

impl CommitWindowView {
    fn new(request: CommitWindowRequest, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let CommitWindowRequest { folder, closed } = request;
        let focus_handle = cx.focus_handle();
        let folder_for_load = folder.clone();

        let load_task = cx.spawn_in(window, async move |this, mut cx| {
            match build_workspace(folder_for_load.clone(), &mut cx).await {
                Ok((multi_workspace, panel)) => {
                    this.update_in(cx, |view, window, cx| {
                        view.on_workspace_built(multi_workspace, panel, window, cx);
                    })
                    .log_err();
                }
                Err(error) => {
                    log::error!(
                        "failed to build the commit window for {}: {error:#}",
                        folder_for_load.display()
                    );
                    this.update_in(cx, |view, window, cx| {
                        view.on_build_failed(window, cx);
                    })
                    .log_err();
                }
            }
        });

        git_ui_core::commit_window::register_open_commit_window(
            &folder,
            window.window_handle(),
            closed,
            cx,
        );

        let mut view = Self {
            folder: folder.clone(),
            state: CommitWindowState::Building(OutcomeSink {
                changed: false,
                folder,
                answered: false,
            }),
            focus_handle,
            _subscriptions: Vec::new(),
            _load_task: load_task,
        };
        view._subscriptions.push(cx.on_release(|view, cx| {
            view.state.sink().answer(cx);
        }));
        view
    }

    fn on_workspace_built(
        &mut self,
        multi_workspace: Entity<MultiWorkspace>,
        panel: Entity<GitPanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = multi_workspace.read(cx).workspace().downgrade();
        let sink = match std::mem::replace(
            &mut self.state,
            CommitWindowState::Ready {
                built: BuiltWorkspace {
                    multi_workspace,
                    workspace,
                    panel: panel.clone(),
                    modal: None,
                    branch: None,
                    expect_modal: true,
                    dismiss_pending: false,
                    notices: NoticeWatch::default(),
                },
                sink: OutcomeSink {
                    changed: false,
                    folder: PathBuf::new(),
                    answered: false,
                },
            },
        ) {
            CommitWindowState::Building(sink) => sink,
            CommitWindowState::Ready { sink, .. } => sink,
        };
        if let CommitWindowState::Ready {
            sink: ready_sink, ..
        } = &mut self.state
        {
            *ready_sink = sink;
        }
        self._subscriptions
            .push(cx.observe_in(&panel, window, |this, _panel, window, cx| {
                this.refresh_title(window, cx);
                if this.state.built().is_some_and(|built| built.expect_modal) {
                    this.open_when_ready(window, cx);
                } else if this
                    .state
                    .built()
                    .is_some_and(|built| built.dismiss_pending)
                {
                    this.close_if_settled(window, cx);
                }
                cx.notify();
            }));
        self.refresh_title(window, cx);
        self.open_when_ready(window, cx);
        cx.notify();
    }

    fn refresh_title(&mut self, window: &mut Window, cx: &mut App) {
        let Some(built) = self.state.built() else {
            return;
        };
        let branch = built
            .panel
            .read(cx)
            .active_repository
            .as_ref()
            .and_then(|repo| repo.read(cx).branch.as_ref())
            .map(|branch| branch.name().to_owned());
        if branch == built.branch {
            return;
        }
        if let Some(built) = self.state.built_mut() {
            built.branch = branch;
        }
        let branch = self.state.built().and_then(|built| built.branch.as_deref());
        let title = match branch {
            Some(branch) => format!("{} — {}", folder_title(&self.folder), branch),
            None => folder_title(&self.folder),
        };
        window.set_window_title(&title);
    }

    fn on_build_failed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.sink().answer(cx);
        window.remove_window();
        cx.notify();
    }

    /// Whether everything the dismissed dialog launched has finished. The
    /// commit-and-push marker is part of this: between the commit finishing
    /// and its push starting, neither the commit task nor a remote operation
    /// describes the pending push, so that gap must not read as settled.
    /// A remote operation that predates the commit is not part of it: a
    /// fetch already running when the dialog was dismissed must not hold
    /// the window open, and it blocks the push that follows the commit.
    ///
    /// A notice the launched work reported (a push that failed without a
    /// prompt, or one with no branch to push) is part of it too while it
    /// stays until closed: closing the window would take the notice — and
    /// its "Show details in console" action — with it. Only notices shown
    /// after the dialog was dismissed count, and only until the user closes
    /// them or uses an action that keeps them open. Notices that dismiss
    /// themselves after a delay never hold the window open.
    fn panel_settled(&self, cx: &App) -> bool {
        let Some(built) = self.state.built() else {
            return true;
        };
        let panel = built.panel.read(cx);
        !panel.pending.commit_running()
            && panel.pending.remote_operation().is_none()
            && !panel.pending.commit_and_push_running()
            && !self.has_staying_notice(built, cx)
    }

    fn has_staying_notice(&self, built: &BuiltWorkspace, cx: &App) -> bool {
        let Some(workspace) = built.workspace.upgrade() else {
            return false;
        };
        workspace::notifications::shown_notifications(workspace.read(cx))
            .into_iter()
            .any(|(id, view)| {
                !built.notices.at_dismiss.contains(&id)
                    && !built.notices.acted.contains(&id)
                    && view
                        .downcast::<BranchNotification>()
                        .is_ok_and(|notice| !notice.read(cx).auto_dismisses())
            })
    }

    /// Records a use of an action that kept its notice open, so the notice
    /// stops holding the window: the user has seen it and acted on it.
    fn on_notice_acted(
        &mut self,
        id: workspace::notifications::NotificationId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(built) = self.state.built_mut()
            && !built.notices.acted.contains(&id)
        {
            built.notices.acted.push(id);
        }
        if self
            .state
            .built()
            .is_some_and(|built| built.dismiss_pending)
        {
            self.close_if_settled(window, cx);
        }
    }

    /// Starts watching the workspace for notices shown by the dismissed
    /// dialog's work: while one that stays until closed is shown the
    /// window stays open, and its dismissal re-checks settledness. Notices
    /// shown after the dismiss are also followed for an action used on
    /// them that keeps them open.
    fn watch_notices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self
            .state
            .built()
            .and_then(|built| built.workspace.upgrade())
        else {
            return;
        };
        let subscription = cx.observe_in(&workspace, window, |this, workspace, window, cx| {
            this.follow_new_notices(&workspace, window, cx);
            if this
                .state
                .built()
                .is_some_and(|built| built.dismiss_pending)
            {
                this.close_if_settled(window, cx);
            }
        });
        self._subscriptions.push(subscription);
        self.follow_new_notices(&workspace, window, cx);
    }

    /// Subscribes to notices shown after the dismiss that this window does
    /// not follow yet, so using a kept-open action on one releases it.
    fn follow_new_notices(
        &mut self,
        workspace: &Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fresh = {
            let Some(built) = self.state.built() else {
                return;
            };
            workspace::notifications::shown_notifications(workspace.read(cx))
                .into_iter()
                .filter(|(id, _)| {
                    !built.notices.at_dismiss.contains(id) && !built.notices.followed.contains(id)
                })
                .collect::<Vec<_>>()
        };
        for (id, view) in fresh {
            let Ok(notice) = view.downcast::<BranchNotification>() else {
                continue;
            };
            let acted_id = id.clone();
            let subscription = cx.subscribe_in(
                &notice,
                window,
                move |this, _, _: &NoticeActedEvent, window, cx| {
                    this.on_notice_acted(acted_id.clone(), window, cx);
                },
            );
            if let Some(built) = self.state.built_mut() {
                built.notices.followed.push(id);
                built.notices._subscriptions.push(subscription);
            }
        }
    }

    fn close_if_settled(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel_settled(cx) {
            window.remove_window();
        }
    }

    fn open_when_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(built) = self.state.built() else {
            return;
        };
        if built.modal.is_some() {
            return;
        }
        let ready = {
            let panel = built.panel.read(cx);
            panel.active_repository.is_some()
                && !panel
                    .commit_message
                    .is_loading(panel.active_repository.is_some())
        };
        if !ready {
            return;
        }
        if let Some(built) = self.state.built_mut() {
            built.expect_modal = false;
        }
        self.open_modal(window, cx);
    }

    fn open_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .state
            .built()
            .is_some_and(|built| built.modal.is_some())
        {
            return;
        }
        let Some(workspace) = self
            .state
            .built()
            .and_then(|built| built.workspace.upgrade())
        else {
            window.remove_window();
            return;
        };
        workspace.update(cx, |workspace, cx| {
            CommitModal::toggle(workspace, Some(ForceMode::Commit), window, cx);
        });
        let modal = workspace.read(cx).active_modal::<CommitModal>(cx);
        if let Some(built) = self.state.built_mut() {
            built.modal = modal.clone();
        }
        if let Some(modal) = modal {
            let subscription =
                cx.subscribe_in(&modal, window, |this, _, _: &DismissEvent, window, cx| {
                    this.on_modal_dismissed(window, cx);
                });
            self._subscriptions.push(subscription);
        }
    }

    fn on_modal_dismissed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.sink().changed = true;
        let at_dismiss = self
            .state
            .built()
            .and_then(|built| built.workspace.upgrade())
            .map(|workspace| {
                workspace::notifications::shown_notifications(workspace.read(cx))
                    .into_iter()
                    .map(|(id, _)| id)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if let Some(built) = self.state.built_mut() {
            built.modal = None;
            built.dismiss_pending = true;
            built.notices.at_dismiss = at_dismiss;
        }
        self.watch_notices(window, cx);
        // The window stays until the panel reports the launched work done:
        // for commit-and-push that is the sequence marker in `PendingWork`,
        // cleared (with a notify) only when the push task has finished, and
        // the panel observer above re-checks on every change.
        self.close_if_settled(window, cx);
        cx.notify();
    }
}

impl Focusable for CommitWindowView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<DismissEvent> for CommitWindowView {}

impl Render for CommitWindowView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        match self.state.built() {
            Some(built) => built.multi_workspace.clone().into_any_element(),
            None => div().size_full().into_any_element(),
        }
    }
}

/// Builds the hidden workspace for `folder`: a project rooted at the
/// folder, the folder's repository made active, and the Git panel added
/// to the workspace.
async fn build_workspace(
    folder: PathBuf,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<(Entity<MultiWorkspace>, Entity<GitPanel>)> {
    let app_state = cx
        .update(|_, cx| AppState::try_global(cx))
        .context("reading the app state")?
        .context("the app state exists before a commit window opens")?;
    let project = cx
        .update(|_, cx| {
            Project::local(
                app_state.client.clone(),
                app_state.node_runtime.clone(),
                app_state.user_store.clone(),
                app_state.languages.clone(),
                app_state.fs.clone(),
                None,
                LocalProjectFlags::default(),
                cx,
            )
        })
        .context("building the commit window's project")?;
    open_folder(&project, &folder, cx).await?;
    cx.update(|_, cx| prepare_folder(&project, &folder, cx))
        .log_err();
    let multi_workspace = build_multi_workspace(&project, &app_state, cx)?;
    let panel = load_panel(&multi_workspace, cx).await?;
    Ok((multi_workspace, panel))
}

fn build_multi_workspace(
    project: &Entity<Project>,
    app_state: &Arc<AppState>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<Entity<MultiWorkspace>> {
    cx.update(|window, cx| {
        let workspace =
            cx.new(|cx| Workspace::new(None, project.clone(), app_state.clone(), window, cx));
        cx.new(|cx| MultiWorkspace::new(workspace, window, cx))
    })
    .context("building the commit window's workspace")
}

fn prepare_folder(project: &Entity<Project>, folder: &Path, cx: &mut App) {
    ensure_git_commit_languages(project, cx);
    trust_folder(project, folder, cx);
    activate_folder_repository(project, folder, cx);
}

async fn open_folder(
    project: &Entity<Project>,
    folder: &Path,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    let (worktree, _) = project
        .update(cx, |project, cx| {
            project.find_or_create_worktree(folder, true, cx)
        })
        .await?;
    let scan = worktree.read_with(cx, |tree, _| {
        tree.as_local().map(|tree| tree.scan_complete())
    });
    if let Some(scan) = scan {
        scan.await;
    }
    await_git_scans(project, cx).await;
    Ok(())
}

/// Waits until every repository of `project` has finished the work queued
/// when its folder was opened, so the panel built afterwards sees the
/// folder's repository and its status. The same waiting the test-only
/// `Project::git_scans_complete` does, spelled with the production parts:
/// each repository's `barrier` answers once the jobs ahead of it are done.
async fn await_git_scans(project: &Entity<Project>, cx: &mut AsyncWindowContext) {
    let repositories = project.read_with(cx, |project, cx| {
        project
            .repositories(cx)
            .values()
            .cloned()
            .collect::<Vec<_>>()
    });
    let barriers = repositories
        .into_iter()
        .map(|repository| repository.update(cx, |repository, _| repository.barrier()))
        .collect::<Vec<_>>();
    for barrier in barriers {
        barrier.await.log_err();
    }
}

async fn load_panel(
    multi_workspace: &Entity<MultiWorkspace>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<Entity<GitPanel>> {
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let panel = GitPanel::load(workspace.downgrade(), cx.clone()).await?;
    multi_workspace
        .update_in(cx, |multi_workspace, window, cx| {
            multi_workspace.workspace().update(cx, |workspace, cx| {
                workspace.add_panel(panel.clone(), window, cx);
            });
        })
        .context("adding the Git panel to the commit window")?;
    Ok(panel)
}

/// Registers the Git Commit languages the commit buffer needs when the app
/// has not registered them for this project. The production language
/// registry knows them by name (`Git Commit` in `crates/languages`); a
/// project built from a bare registry does not, and `open_commit_buffer`
/// then fails with "language not found", which used to leave the message
/// field unusable. Registering plain languages under both names makes the
/// field work without the error; a registered name is left alone.
fn ensure_git_commit_languages(project: &Entity<Project>, cx: &mut App) {
    let languages = project.read(cx).languages().clone();
    let available = languages.language_names();
    for name in ["Git Commit", "Git Commit Message"] {
        if available.iter().any(|available| available.as_ref() == name) {
            continue;
        }
        languages.add(Arc::new(language::Language::new(
            LanguageConfig {
                name: name.into(),
                ..Default::default()
            },
            None,
        )));
    }
}

fn trust_folder(project: &Entity<Project>, folder: &Path, cx: &mut App) {
    let Some(trusted) = TrustedWorktrees::try_get_global(cx) else {
        return;
    };
    let worktree_store = project.read(cx).worktree_store();
    let trusted_paths: HashSet<PathTrust> = [PathTrust::AbsPath(folder.to_path_buf())]
        .into_iter()
        .collect();
    trusted.update(cx, |trusted, cx| {
        trusted.trust(&worktree_store, trusted_paths, cx)
    });
}

fn activate_folder_repository(project: &Entity<Project>, folder: &Path, cx: &mut App) {
    let git_store = project.read(cx).git_store().clone();
    let worktree_id = project.read(cx).worktrees(cx).find_map(|worktree| {
        let worktree = worktree.read(cx);
        let root = worktree.snapshot();
        let root_path = root.abs_path();
        (folder.starts_with(root_path.as_ref()) || root_path.as_ref().starts_with(folder))
            .then(|| root.id())
    });
    if let Some(worktree_id) = worktree_id {
        git_store.update(cx, |git_store, cx| {
            git_store.set_active_repo_for_worktree(worktree_id, cx);
        });
        return;
    }
    // No worktree contains the folder (or the folder contains the worktree):
    // fall back to the innermost repository whose work directory contains it.
    let repository = project
        .read(cx)
        .repositories(cx)
        .values()
        .filter(|repo| folder.starts_with(repo.read(cx).work_directory_abs_path.as_ref()))
        .max_by_key(|repo| repo.read(cx).work_directory_abs_path.as_os_str().len())
        .cloned();
    if let Some(repository) = repository {
        repository.update(cx, |repository, cx| repository.set_as_active_repository(cx));
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod title_tests {
    #[test]
    fn folder_title_is_the_folders_name() {
        assert_eq!(
            super::folder_title(std::path::Path::new("/tmp/my-project")),
            "my-project"
        );
        assert_eq!(super::folder_title(std::path::Path::new("/")), "/");
    }
}
