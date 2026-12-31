//! The commit dialog over the Agents window: the editor's own dialog, on a panel of
//! its own, hosted on layers of this window so committing never switches to the editor.
//!
//! The panel is made by the crate that owns the dialog, for the one repository it
//! commits in, and never touches a panel of the editor. A session's folder is often
//! outside an editor's project (a linked worktree, say); the panel still works in that
//! folder's repository. The editor's git notes (a rejected push, a failed hook) are
//! notifications and toasts of the workspace the panel borrowed; while the dialog is
//! open, and while its commit or push still runs after it closed, their newest is
//! mirrored here, so it appears over the Agents window too. Mirroring keeps running
//! while a mirrored note still stands, and only stops once it is dismissed, so a
//! failure that lands after the dialog closed is never lost. Closing the note here
//! closes it there, and a note that stood before the dialog opened is not shown here.

use std::collections::HashSet;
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
use util::ResultExt as _;
use workspace::notifications::DetachAndPromptErr as _;
use workspace::{ModalLayer, ToastLayer, Workspace};

use crate::{AgentsWindow, agents_window_handle, worktree};

/// The layers the dialog and its notes are shown in, made once per Agents window.
pub(crate) struct CommitLayers {
    modal_layer: Entity<ModalLayer>,
    toast_layer: Entity<ToastLayer>,
    /// Whether an open is still running: a second click while opening or open does
    /// nothing, instead of toggling the dialog shut or orphaning a second panel.
    opening: bool,
    mirrored: Option<MirroredWorkspace>,
}

struct MirroredWorkspace {
    workspace: Entity<Workspace>,
    toast_layer: Entity<ToastLayer>,
    /// The toast that stood on the workspace when it was last looked at, so what was
    /// already there is not shown again here.
    seen_toast: Option<Entity<StatusToast>>,
    /// Every notification id that already stood when mirroring started, plus every
    /// id replaced by a newer one. None of these is ever mirrored.
    preexisting_notifications: HashSet<workspace::notifications::NotificationId>,
    /// The notification drawn over this window, with the id backing it.
    shown_notification: Option<(workspace::notifications::NotificationId, gpui::AnyView)>,
    /// The toast drawn over this window, if any.
    shown_toast: Option<Entity<StatusToast>>,
    /// Keeps mirroring while the detached panel's commit or push still runs,
    /// after the dialog itself has closed.
    panel_alive: git_ui_core::DetachedPanelAlive,
    _subscriptions: Vec<Subscription>,
}

/// Ends an opening claim when dropped while still armed. The claim lives inside
/// the opening spawn, so an error, an abort or a dropped task all release it;
/// a successful open releases it by hand at the same place it always did.
pub(crate) struct OpeningClaim {
    agents_window: gpui::WeakEntity<AgentsWindow>,
    async_cx: gpui::AsyncApp,
    armed: bool,
}

impl OpeningClaim {
    /// Releases the claim without ending the opening: the caller ends it where
    /// it did before, and this guard then does nothing when dropped.
    pub(crate) fn release(&mut self) {
        self.armed = false;
    }
}

impl Drop for OpeningClaim {
    fn drop(&mut self) {
        if self.armed {
            let agents_window = self.agents_window.clone();
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.async_cx.update(|cx| {
                    agents_window
                        .update(cx, |agents, _cx| {
                            agents.commit_layers.end_opening();
                        })
                        .log_err();
                })
            })) {
                Ok(()) => {}
                Err(error) => {
                    log::error!("could not end a commit opening when it was dropped: {error:?}");
                }
            }
        }
    }
}

impl CommitLayers {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            modal_layer: cx.new(|_| ModalLayer::new()),
            toast_layer: cx.new(|_| ToastLayer::new()),
            opening: false,
            mirrored: None,
        }
    }

    pub(crate) fn modal_layer(&self) -> Entity<ModalLayer> {
        self.modal_layer.clone()
    }

    /// Whether an open is in flight or a dialog is already shown in this layer.
    pub(crate) fn is_opening(&self, cx: &App) -> bool {
        self.opening || self.modal_layer.read(cx).has_active_modal()
    }

    /// Marks an open as started. Returns `false` when one is already running.
    pub(crate) fn begin_opening(&mut self, cx: &App) -> bool {
        if self.is_opening(cx) {
            return false;
        }
        self.opening = true;
        true
    }

    /// Marks the open as finished, whether the dialog opened or not.
    pub(crate) fn end_opening(&mut self) {
        self.opening = false;
    }

    /// A claim on an open that ends the opening when dropped, unless it was
    /// released first, so no exit from the opening spawn can leave the claim held.
    pub(crate) fn claim_opening(
        &mut self,
        agents_window: &Entity<AgentsWindow>,
        cx: &mut App,
    ) -> Option<OpeningClaim> {
        if !self.begin_opening(cx) {
            return None;
        }
        Some(OpeningClaim {
            agents_window: agents_window.downgrade(),
            async_cx: cx.to_async(),
            armed: true,
        })
    }

    /// Whether the shown note or toast still stands on the borrowed workspace.
    fn shown_note_still_stands(&self, cx: &App) -> bool {
        let Some(mirrored) = self.mirrored.as_ref() else {
            return false;
        };
        if let Some((id, _view)) = &mirrored.shown_notification
            && workspace::notifications::mirrored::is_shown(mirrored.workspace.read(cx), id)
        {
            return true;
        }
        if let Some(toast) = &mirrored.shown_toast
            && mirrored
                .toast_layer
                .read(cx)
                .active_toast::<StatusToast>()
                .as_ref()
                == Some(toast)
        {
            return true;
        }
        false
    }

    /// Whether to keep mirroring: the dialog is open, its commit or push still runs,
    /// or a mirrored note or toast still stands. A finished panel alone never stops
    /// mirroring while the note it produced is still showing here.
    pub(crate) fn should_keep_mirroring(&self, cx: &App) -> bool {
        if self.modal_layer.read(cx).has_active_modal() {
            return true;
        }
        if self.shown_note_still_stands(cx) {
            return true;
        }
        self.mirrored
            .as_ref()
            .is_some_and(|mirrored| (mirrored.panel_alive)(cx))
    }

    /// The modal layer and the toast layer over the whole window, the toast at its corner.
    pub(crate) fn overlay(&self) -> AnyElement {
        let notification = self.mirrored.as_ref().and_then(|mirrored| {
            mirrored
                .shown_notification
                .as_ref()
                .map(|(_, view)| view.clone())
        });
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
            agents.stop_mirroring_when_done(cx);
        });
        let workspace_subscription = cx.observe(&workspace, |agents, _, cx| {
            agents.mirror_latest_notification(cx);
            agents.stop_mirroring_when_done(cx);
        });
        let modal_subscription = cx.observe(&self.modal_layer.clone(), |agents, _, cx| {
            agents.stop_mirroring_when_done(cx);
        });
        let preexisting_notifications =
            workspace::notifications::mirrored::shown_notification_ids(workspace.read(cx));
        self.mirrored = Some(MirroredWorkspace {
            seen_toast: toast_layer.read(cx).active_toast(),
            preexisting_notifications,
            shown_notification: None,
            shown_toast: None,
            panel_alive,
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

    /// Whether a workspace is currently mirrored, for tests staging an opening.
    #[cfg(test)]
    pub(crate) fn is_mirroring(&self) -> bool {
        self.mirrored.is_some()
    }

    /// Mirrors the workspace's newest toast when it changed. Returns whether the
    /// shown toast changed, so the caller notifies only then.
    fn mirror_toast(&mut self, cx: &mut App) -> bool {
        let Some(mirrored) = self.mirrored.as_mut() else {
            return false;
        };
        let current = mirrored.toast_layer.read(cx).active_toast::<StatusToast>();
        if current == mirrored.seen_toast {
            return false;
        }
        mirrored.seen_toast = current.clone();
        mirrored.shown_toast = current.clone();
        let toast_layer = self.toast_layer.clone();
        toast_layer.update(cx, |layer, cx| match &current {
            Some(current) => layer.show_toast(current.clone(), cx),
            None => layer.hide_toast(cx),
        });
        true
    }

    /// Mirrors the workspace's newest notification that was not already standing.
    /// Returns whether the shown notification changed, so the caller notifies only then.
    fn mirror_notification(&mut self, cx: &mut App) -> bool {
        let Some(mirrored) = self.mirrored.as_mut() else {
            return false;
        };
        let shown =
            workspace::notifications::mirrored::shown_notifications(mirrored.workspace.read(cx));
        let Some((id, view)) = shown
            .into_iter()
            .rev()
            .find(|(id, _)| !mirrored.preexisting_notifications.contains(id))
        else {
            if mirrored.shown_notification.is_some() {
                mirrored.shown_notification = None;
                return true;
            }
            return false;
        };
        let changed = mirrored
            .shown_notification
            .as_ref()
            .is_none_or(|(shown_id, shown_view)| {
                shown_id != &id || shown_view.entity_id() != view.entity_id()
            });
        if !changed {
            return false;
        }
        mirrored.shown_notification = Some((id, view));
        true
    }
}

impl AgentsWindow {
    fn mirror_latest_toast(&mut self, cx: &mut Context<Self>) {
        if self.commit_layers.mirror_toast(cx) {
            cx.notify();
        }
        self.stop_mirroring_when_done(cx);
    }

    fn mirror_latest_notification(&mut self, cx: &mut Context<Self>) {
        if self.commit_layers.mirror_notification(cx) {
            cx.notify();
        }
    }

    fn stop_mirroring_when_done(&mut self, cx: &mut Context<Self>) {
        if self.commit_layers.mirrored.is_none() {
            return;
        }
        if self.commit_layers.should_keep_mirroring(cx) {
            return;
        }
        self.commit_layers.stop_mirroring();
        // The dialog and anything it started are done: the Changes list should
        // now name what is still uncommitted, not what the commit emptied.
        if let Some(id) = self.active_session().map(|session| session.id) {
            self.read_checkout(id, std::time::Duration::ZERO, cx);
        }
        cx.notify();
    }
}

/// Opens the commit dialog for `session_folder` over the Agents window. `agent_working`
/// adds the line that the agent may still change files. A second call while a dialog is
/// opening or open does nothing. The active session is captured at click time; if the
/// user switched sessions meanwhile, the opening is aborted instead of stealing the
/// keyboard over the other session.
pub(crate) fn open_commit_dialog(
    session_folder: PathBuf,
    agent_working: bool,
    window: &mut Window,
    cx: &mut App,
) {
    if !git_ui_core::has_commit_dialog_opener(cx) {
        prompt_could_not_open(window, cx, "Committing is not available here.");
        return;
    }
    // The click runs with this window on the stack, so the Agents window itself
    // cannot be read here; defer the read to the next frame.
    window.defer(cx, move |window, cx| {
        let Some(agents_window) = window
            .root::<AgentsWindow>()
            .flatten()
            .or_else(|| agents_window_handle(cx).and_then(|handle| handle.entity(cx).ok()))
        else {
            prompt_could_not_open(window, cx, "The Agents window went away.");
            return;
        };
        let Some(session_at_click) = agents_window.update(cx, |agents, _cx| {
            agents.active_session().map(|session| session.id)
        }) else {
            prompt_could_not_open(window, cx, "The Agents window went away.");
            return;
        };
        let claimed = agents_window.update(cx, |agents, cx| {
            agents.commit_layers.claim_opening(&agents_window, cx)
        });
        let opening_claim = match claimed {
            Some(claim) => claim,
            None => {
                return;
            }
        };
        let (modal_layer, app_state, git_binary) = agents_window.read_with(cx, |agents, _| {
            (
                agents.commit_layers.modal_layer(),
                agents.app_state.clone(),
                agents.services.git_binary.clone(),
            )
        });
        let folder_for_dialog = session_folder.clone();
        let message = format!(
            "Could not open the commit dialog for {}",
            session_folder.display()
        );
        let agents_for_opening = agents_window.clone();
        let spawned = window.spawn(cx, async move |cx| -> Result<()> {
            let mut opening_claim = opening_claim;
            let repository =
                repository_for_folder(app_state.fs.clone(), session_folder, git_binary, cx).await?;
            // Aborted when the user switched sessions while the repository scanned:
            // the modal must not take the keyboard over the session now in front.
            // The opener asks again immediately before showing the modal, after
            // its own waits; this first check only saves making a panel at all.
            let still_active = agents_for_opening.update(cx, |agents, _cx| {
                agents.active_session().map(|session| session.id) == Some(session_at_click)
            });
            if !still_active {
                agents_for_opening.update(cx, |agents, _cx| agents.commit_layers.end_opening());
                opening_claim.release();
                return anyhow::Ok(());
            }
            let still_valid_agents = agents_for_opening.clone();
            let still_valid: git_ui_core::CommitDialogStillValid = Arc::new(move |cx: &App| {
                still_valid_agents.read_with(cx, |agents, _| {
                    agents.active_session().map(|session| session.id) == Some(session_at_click)
                })
            });
            // A second click may have claimed the layer's modal meanwhile; the
            // opener's show-not-toggle keeps the first dialog and drops this panel.
            cx.update(|window, cx| {
                let opened = git_ui_core::open_commit_dialog_with_panel(
                    folder_for_dialog,
                    agent_working,
                    repository,
                    modal_layer,
                    still_valid,
                    window,
                    cx,
                );
                agents_for_opening.update(cx, |agents, cx| {
                    agents.commit_layers.end_opening();
                    match opened {
                        Some((workspace, panel_alive)) => {
                            agents
                                .commit_layers
                                .mirror_workspace(workspace, panel_alive, cx);
                        }
                        None => agents.commit_layers.stop_mirroring(),
                    }
                });
            })?;
            opening_claim.release();
            anyhow::Ok(())
        });
        spawned.detach_and_prompt_err(&message, window, cx, |_, _, _| None);
    });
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
