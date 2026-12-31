//! The commit dialog over the Agents window: the editor's own dialog and Git panel, hosted
//! on layers of this window so committing never switches to the editor.
//!
//! The panel that owns the dialog lives in an editor workspace, so the dialog is built
//! there and shown here. A session's folder is often outside that workspace's project (a
//! linked worktree, say); the panel then works in a repository created for that folder
//! until the dialog closes. The editor's git notes (a rejected push, a failed hook) are
//! notifications and toasts of that workspace; while the dialog is open their newest is
//! mirrored here, so it appears over the Agents window too.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use gpui::{
    AnyElement, App, AppContext as _, AsyncWindowContext, Context, Entity, Subscription, Window,
    div, px,
};
use notifications::status_toast::StatusToast;
use project::git_store::Repository;
use ui::prelude::*;
use workspace::notifications::DetachAndPromptErr as _;
use workspace::{AppState, ModalLayer, ToastLayer, Workspace};

use crate::{AgentsWindow, agents_window_handle, worktree};

/// The layers the dialog and its notes are shown in, made once per Agents window.
pub(crate) struct CommitLayers {
    modal_layer: Entity<ModalLayer>,
    toast_layer: Entity<ToastLayer>,
    mirrored: Option<MirroredWorkspace>,
}

struct MirroredWorkspace {
    workspace: Entity<Workspace>,
    toast_layer: Entity<ToastLayer>,
    /// The toast that stood on the workspace when it was last looked at, so what was
    /// already there is not shown again here.
    seen_toast: Option<Entity<StatusToast>>,
    /// The notification that stood on the workspace when it was last looked at.
    seen_notification: Option<workspace::notifications::NotificationId>,
    /// The newest notification of the workspace, drawn over this window while it stands.
    shown_notification: Option<gpui::AnyView>,
    _subscriptions: Vec<Subscription>,
}

impl CommitLayers {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            modal_layer: cx.new(|_| ModalLayer::new()),
            toast_layer: cx.new(|_| ToastLayer::new()),
            mirrored: None,
        }
    }

    pub(crate) fn modal_layer(&self) -> Entity<ModalLayer> {
        self.modal_layer.clone()
    }

    pub(crate) fn toast_layer(&self) -> Entity<ToastLayer> {
        self.toast_layer.clone()
    }

    /// The modal layer and the toast layer over the whole window, the toast at its corner.
    pub(crate) fn overlay(&self) -> AnyElement {
        let notification = self
            .mirrored
            .as_ref()
            .and_then(|mirrored| mirrored.shown_notification.clone());
        div()
            .debug_selector(|| "commit-layers-overlay".into())
            .id("commit-layers-overlay")
            .absolute()
            .inset_0()
            .size_full()
            .child(self.modal_layer.clone())
            .children(notification.map(|view| {
                div()
                    .absolute()
                    .right(px(8.))
                    .bottom(px(8.))
                    .w(px(360.))
                    .child(view)
                    .into_any_element()
            }))
            .child(
                div()
                    .absolute()
                    .right(px(8.))
                    .bottom(px(8.))
                    .w(px(360.))
                    .child(self.toast_layer.clone()),
            )
            .into_any_element()
    }

    /// Mirrors the notes of `workspace`: whatever it shows next appears here as well,
    /// until [`Self::stop_mirroring`]. The subscriptions live on the Agents window, which
    /// owns these layers.
    pub(crate) fn mirror_workspace(
        &mut self,
        workspace: Entity<Workspace>,
        cx: &mut Context<AgentsWindow>,
    ) {
        self.stop_mirroring();
        let toast_layer = workspace.read(cx).toast_layer().clone();
        let toast_subscription = cx.observe(&toast_layer, |agents, _, cx| {
            agents.mirror_latest_toast(cx);
        });
        let workspace_subscription = cx.observe(&workspace, |agents, _, cx| {
            agents.mirror_latest_notification(cx);
        });
        let (seen_notification, shown_notification) = workspace
            .read(cx)
            .latest_notification()
            .map(|(id, view)| (Some(id), Some(view)))
            .unwrap_or((None, None));
        self.mirrored = Some(MirroredWorkspace {
            seen_toast: workspace.read(cx).toast_layer().read(cx).active_toast(),
            seen_notification,
            shown_notification,
            workspace,
            toast_layer,
            _subscriptions: vec![toast_subscription, workspace_subscription],
        });
    }

    pub(crate) fn stop_mirroring(&mut self) {
        self.mirrored = None;
    }

    fn mirror_toast(&mut self, cx: &mut App) {
        let Some(mirrored) = self.mirrored.as_mut() else {
            return;
        };
        let current = mirrored.toast_layer.read(cx).active_toast::<StatusToast>();
        if current == mirrored.seen_toast {
            return;
        }
        mirrored.seen_toast = current.clone();
        let Some(current) = current else {
            self.toast_layer
                .update(cx, |layer, cx| layer.hide_toast(cx));
            return;
        };
        let toast_layer = self.toast_layer.clone();
        toast_layer.update(cx, |layer, cx| layer.show_toast(current, cx));
    }

    fn mirror_notification(&mut self, cx: &mut App) {
        let Some(mirrored) = self.mirrored.as_mut() else {
            return;
        };
        let latest = mirrored.workspace.read(cx).latest_notification();
        let Some((id, view)) = latest else {
            mirrored.seen_notification = None;
            mirrored.shown_notification = None;
            return;
        };
        if mirrored.seen_notification.as_ref() == Some(&id) {
            return;
        }
        mirrored.seen_notification = Some(id);
        // The view itself stands in the editor too; drawing it here as well is what puts
        // the editor's note over this window.
        mirrored.shown_notification = Some(view);
    }
}

impl AgentsWindow {
    fn mirror_latest_toast(&mut self, cx: &mut Context<Self>) {
        if let Some(layers) = self.commit_layers.as_mut() {
            layers.mirror_toast(cx);
        }
        cx.notify();
    }

    fn mirror_latest_notification(&mut self, cx: &mut Context<Self>) {
        if let Some(layers) = self.commit_layers.as_mut() {
            layers.mirror_notification(cx);
        }
        cx.notify();
    }
}

/// Opens the commit dialog for `session_folder` over the Agents window. `agent_working`
/// adds the line that the agent may still change files. Returns whether a dialog could be
/// opened: an opener has to be installed by `git_ui`, and an editor workspace with a Git
/// panel has to exist for it to work in.
pub(crate) fn open_commit_dialog(
    session_folder: PathBuf,
    agent_working: bool,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if !git_ui_core::has_commit_dialog_opener(cx) {
        log::warn!("commit dialog: no opener installed");
        return false;
    }
    let Some(agents_window) = agents_window_handle(cx) else {
        log::warn!("commit dialog: no agents window global");
        return false;
    };
    let Ok(Some(layers)) = agents_window.read_with(cx, |agents, _| {
        agents.commit_layers.as_ref().map(|layers| {
            (
                layers.modal_layer(),
                layers.toast_layer(),
                agents.app_state.clone(),
                agents.services.git_binary.clone(),
            )
        })
    }) else {
        log::warn!("commit dialog: no commit layers");
        return false;
    };
    let Some(workspace) = git_panel_workspace(cx) else {
        log::warn!("commit dialog: no editor workspace with a Git panel");
        return false;
    };
    let (modal_layer, _toast_layer, app_state, git_binary) = layers;
    let folder_for_dialog = session_folder.clone();
    let message = format!(
        "Could not open the commit dialog for {}",
        session_folder.display()
    );
    window
        .spawn(cx, async move |cx| -> Result<()> {
            let repository =
                repository_for_folder(app_state.fs.clone(), session_folder, git_binary, cx).await?;
            log::warn!("commit dialog: repository opened");
            cx.update(|window, cx| {
                agents_window.update(cx, |agents, _, cx| {
                    if let Some(layers) = agents.commit_layers.as_mut() {
                        layers.mirror_workspace(workspace.clone(), cx);
                    }
                });
                git_ui_core::open_commit_dialog_with_panel(
                    folder_for_dialog,
                    agent_working,
                    repository,
                    modal_layer,
                    window,
                    cx,
                );
            });
            anyhow::Ok(())
        })
        .detach_and_prompt_err(&message, window, cx, |_, _, _| None);
    true
}

fn git_panel_workspace(cx: &App) -> Option<Entity<Workspace>> {
    let app_state = AppState::try_global(cx)?;
    let from_store = app_state
        .workspace_store
        .read(cx)
        .workspaces_with_windows()
        .filter_map(|(_, workspace)| workspace.upgrade())
        .find(|workspace| {
            workspace
                .read(cx)
                .panel::<git_ui::git_panel::GitPanel>(cx)
                .is_some()
        });
    if from_store.is_some() {
        return from_store;
    }
    // A workspace made outside the global store (a test's editor window) is still an
    // editor window: find it among the windows on screen.
    cx.windows()
        .into_iter()
        .filter_map(|handle| handle.downcast::<workspace::MultiWorkspace>())
        .find_map(|handle| {
            handle
                .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
                .ok()
        })
        .filter(|workspace| {
            workspace
                .read(cx)
                .panel::<git_ui::git_panel::GitPanel>(cx)
                .is_some()
        })
}

async fn repository_for_folder(
    fs: Arc<dyn fs::Fs>,
    folder: PathBuf,
    git_binary: Option<PathBuf>,
    cx: &mut AsyncWindowContext,
) -> Result<Entity<Repository>> {
    let found = worktree::repository_for_folder(&*fs, &folder, git_binary.as_deref())
        .await?
        .with_context(|| format!("{} is not in a Git repository", folder.display()))?;
    // The user asked to commit here, in their session's folder: the repository runs
    // trusted, so its hooks run and no command is held back.
    found.repository.set_trusted(true);
    let work_directory: Arc<std::path::Path> = found.work_directory.clone().into();
    let fs = fs.clone();
    cx.update(|_window, cx| {
        let repository = cx.new(|cx| {
            Repository::for_folder(found.repository.clone(), work_directory, fs.clone(), cx)
        });
        // A repository made for a folder is not scanned until it is asked to; without
        // this the dialog would name no branch and list no files.
        repository.update(cx, |repository, cx| repository.refresh_everything(cx));
        repository
    })
    .context("the Agents window went away while its repository was opened")
}
