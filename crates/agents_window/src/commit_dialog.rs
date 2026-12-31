//! The commit dialog over the Agents window: the editor's own dialog, on a panel of
//! its own, hosted on layers of this window so committing never switches to the editor.
//!
//! The panel is made by the crate that owns the dialog, for the one repository it
//! commits in, and never touches a panel of the editor. A session's folder is often
//! outside an editor's project (a linked worktree, say); the panel still works in that
//! folder's repository. The editor's git notes (a rejected push, a failed hook) are
//! notifications and toasts of the workspace the panel borrowed; while the dialog is
//! open, and while its commit or push still runs after it closed, their newest is
//! mirrored here, so it appears over the Agents window too.
//! Closing the note here closes it there, and a note that stood before the dialog
//! opened is not shown here.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use git_ui_core::notifications::StatusToast;
use gpui::{
    AnyElement, App, AppContext as _, AsyncWindowContext, Context, Entity, Subscription, Window,
    div, px,
};
use project::git_store::Repository;
use ui::prelude::*;
use workspace::notifications::DetachAndPromptErr as _;
use workspace::{ModalLayer, ToastLayer, Workspace};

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
    /// Keeps mirroring while the detached panel's commit or push still runs,
    /// after the dialog itself has closed.
    panel_alive: Option<git_ui_core::DetachedPanelAlive>,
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

    /// Whether to keep mirroring: the dialog is open, or its detached panel's
    /// commit or push still runs.
    pub(crate) fn should_keep_mirroring(&self, cx: &App) -> bool {
        if self.modal_layer.read(cx).has_active_modal() {
            return true;
        }
        self.mirrored
            .as_ref()
            .and_then(|mirrored| mirrored.panel_alive.as_ref())
            .is_some_and(|alive| alive(cx))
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
    /// until [`Self::stop_mirroring`]. What already stood there is not shown here.
    /// The subscriptions live on the Agents window, which owns these layers.
    pub(crate) fn mirror_workspace(
        &mut self,
        workspace: Entity<Workspace>,
        panel_alive: git_ui_core::DetachedPanelAlive,
        cx: &mut Context<AgentsWindow>,
    ) {
        self.stop_mirroring();
        let toast_layer =
            workspace::notifications::mirrored::toast_layer(workspace.read(cx)).clone();
        let toast_subscription = cx.observe(&toast_layer, |agents, _, cx| {
            agents.mirror_latest_toast(cx);
        });
        let workspace_subscription = cx.observe(&workspace, |agents, _, cx| {
            agents.mirror_latest_notification(cx);
            agents.stop_mirroring_when_done(cx);
        });
        let modal_subscription = cx.observe(&self.modal_layer.clone(), |agents, _, cx| {
            agents.stop_mirroring_when_done(cx);
        });
        let seen_notification =
            workspace::notifications::mirrored::latest_notification(workspace.read(cx))
                .map(|(id, _)| id);
        self.mirrored = Some(MirroredWorkspace {
            seen_toast: toast_layer.read(cx).active_toast(),
            seen_notification,
            shown_notification: None,
            panel_alive: Some(panel_alive),
            workspace,
            toast_layer,
            _subscriptions: vec![
                toast_subscription,
                workspace_subscription,
                modal_subscription,
            ],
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
        let latest =
            workspace::notifications::mirrored::latest_notification(mirrored.workspace.read(cx));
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
        // the editor's note over this window. Its own close button emits the same
        // dismiss in either window, so both copies go.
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

    fn stop_mirroring_when_done(&mut self, cx: &mut Context<Self>) {
        let keep = self
            .commit_layers
            .as_ref()
            .is_some_and(|layers| layers.should_keep_mirroring(cx));
        if keep {
            return;
        }
        if let Some(layers) = self.commit_layers.as_mut() {
            if layers.mirrored.is_none() {
                return;
            }
            layers.stop_mirroring();
        }
        cx.notify();
    }
}

/// Opens the commit dialog for `session_folder` over the Agents window. `agent_working`
/// adds the line that the agent may still change files. Returns whether a dialog could be
/// opened: an opener has to be installed by the crate that owns the dialog.
pub(crate) fn open_commit_dialog(
    session_folder: PathBuf,
    agent_working: bool,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if !git_ui_core::has_commit_dialog_opener(cx) {
        prompt_could_not_open(window, cx, "Committing is not available here.");
        return false;
    }
    // The click runs with this window on the stack, so the Agents window itself
    // cannot be read here; defer the read to the next frame.
    let window_handle = window.window_handle();
    window.defer(cx, move |window, cx| {
        let Some(agents_window) = window
            .root::<AgentsWindow>()
            .flatten()
            .or_else(|| agents_window_handle(cx).and_then(|handle| handle.entity(cx).ok()))
        else {
            prompt_could_not_open(window, cx, "The Agents window went away.");
            return;
        };
        let Some(layers) = agents_window.read_with(cx, |agents, _| {
            agents.commit_layers.as_ref().map(|layers| {
                (
                    layers.modal_layer(),
                    layers.toast_layer(),
                    agents.app_state.clone(),
                    agents.services.git_binary.clone(),
                )
            })
        }) else {
            prompt_could_not_open(window, cx, "The commit dialog layers are not ready.");
            return;
        };
        let (modal_layer, _toast_layer, app_state, git_binary) = layers;
        let folder_for_dialog = session_folder.clone();
        let message = format!(
            "Could not open the commit dialog for {}",
            session_folder.display()
        );
        let spawned = window.spawn(cx, async move |cx| -> Result<()> {
            let repository =
                repository_for_folder(app_state.fs.clone(), session_folder, git_binary, cx).await?;
            cx.update(|window, cx| {
                let workspace = git_ui_core::open_commit_dialog_with_panel(
                    folder_for_dialog,
                    agent_working,
                    repository,
                    modal_layer,
                    window,
                    cx,
                );
                if let Some((workspace, panel_alive)) = workspace {
                    agents_window.update(cx, |agents, cx| {
                        if let Some(layers) = agents.commit_layers.as_mut() {
                            layers.mirror_workspace(workspace, panel_alive, cx);
                        }
                    });
                } else {
                    agents_window.update(cx, |agents, _cx| {
                        if let Some(layers) = agents.commit_layers.as_mut() {
                            layers.stop_mirroring();
                        }
                    });
                }
            })?;
            anyhow::Ok(())
        });
        spawned.detach_and_prompt_err(&message, window, cx, |_, _, _| None);
        let _ = window_handle;
    });
    true
}
fn prompt_could_not_open(window: &mut Window, cx: &mut App, detail: &str) {
    let detail = detail.to_owned();
    let answer = window.prompt(
        gpui::PromptLevel::Critical,
        "Could not open the commit dialog",
        Some(&detail),
        &["OK"],
        cx,
    );
    cx.spawn(async move |_| {
        answer.await.ok();
    })
    .detach();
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
