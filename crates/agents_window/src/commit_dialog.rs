//! The commit dialog over the Agents window: the editor's own dialog, on a panel of
//! its own, hosted on layers of this window so committing never switches to the editor.
//!
//! The click itself opens the dialog: the session already has its repository scanned,
//! so the panel is made and the modal shown at once, without waiting for anything.
//! The panel's commit buffer may still be loading; the dialog shows that stand-in
//! until the real buffer arrives, and its buttons stay disabled until then.
//!
//! The panel works in the one repository it was made with and never touches a panel
//! of the editor. Its git notes (a rejected push, a failed hook) are notifications and
//! toasts of the workspace it borrowed; while the dialog is open, and while its commit
//! or push still runs after it closed, their newest is mirrored here, until the note
//! itself is closed here or in the editor. Closing the note here closes it there, and
//! a note that stood before the dialog opened is never shown here.

use std::collections::HashSet;
use std::path::PathBuf;

use git_ui_core::notifications::StatusToast;
use gpui::{AnyElement, App, Context, Entity, Subscription, Window, div, px};
use ui::prelude::*;
use workspace::{ModalLayer, ToastLayer, Workspace};

use crate::AgentsWindow;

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
    /// Every notification that stood on the workspace when mirroring started or while
    /// it ran and was already passed over, so none of them is shown here, also not
    /// after a newer one was closed.
    hidden_notifications: HashSet<workspace::notifications::NotificationId>,
    /// The newest notification of the workspace produced while mirroring, drawn over
    /// this window while it stands, with its id.
    shown_notification: Option<(workspace::notifications::NotificationId, gpui::AnyView)>,
    /// Keeps mirroring while the detached panel's commit or push still runs,
    /// after the dialog itself has closed.
    panel_alive: git_ui_core::DetachedPanelBusy,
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

    /// Whether to keep mirroring: the dialog is open, its panel's commit or push
    /// still runs, or a note produced for this window still stands.
    pub(crate) fn should_keep_mirroring(&self, cx: &App) -> bool {
        if self.modal_layer.read(cx).has_active_modal() {
            return true;
        }
        let Some(mirrored) = self.mirrored.as_ref() else {
            return false;
        };
        if (mirrored.panel_alive)(cx) {
            return true;
        }
        if mirrored.shown_notification.is_some() {
            return true;
        }
        if self.toast_layer.read(cx).has_active_toast() {
            return true;
        }
        // The editor's newest note may not have been picked up yet while the panel
        // was busy; once the followed folder reports it, the workspace observer
        // mirrors it and the check above keeps mirroring then.
        false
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
        panel_state: git_ui_core::DetachedPanelState,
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
        let hidden_notifications =
            workspace::notifications::mirrored::shown_notifications(workspace.read(cx))
                .into_iter()
                .map(|(id, _)| id)
                .collect();
        self.mirrored = Some(MirroredWorkspace {
            seen_toast: toast_layer.read(cx).active_toast(),
            hidden_notifications,
            shown_notification: None,
            panel_alive: panel_state.busy,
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
        self.mirrored.take();
    }

    fn mirror_toast(&mut self, cx: &mut App) -> bool {
        let Some(mirrored) = self.mirrored.as_mut() else {
            return false;
        };
        let current = mirrored.toast_layer.read(cx).active_toast::<StatusToast>();
        if current == mirrored.seen_toast {
            return false;
        }
        mirrored.seen_toast = current.clone();
        let Some(current) = current else {
            self.toast_layer
                .update(cx, |layer, cx| layer.hide_toast(cx));
            return true;
        };
        let toast_layer = self.toast_layer.clone();
        toast_layer.update(cx, |layer, cx| layer.show_toast(current, cx));
        true
    }

    fn mirror_notification(&mut self, cx: &mut App) -> bool {
        let Some(mirrored) = self.mirrored.as_mut() else {
            return false;
        };
        let shown =
            workspace::notifications::mirrored::shown_notifications(mirrored.workspace.read(cx));
        // Forget a shown note the editor no longer shows (closed there, or here).
        if let Some((shown_id, _)) = &mirrored.shown_notification
            && !shown.iter().any(|(id, _)| id == shown_id)
        {
            mirrored.shown_notification = None;
            return true;
        }
        if mirrored.shown_notification.is_some() {
            return false;
        }
        // Every fresh note except the newest was already standing when mirroring
        // reached it: hide all of them by id, so none reappears after the shown
        // note is closed. Only the newest fresh note is drawn here.
        let fresh_ids: Vec<workspace::notifications::NotificationId> = shown
            .iter()
            .filter(|(id, _)| !mirrored.hidden_notifications.contains(id))
            .map(|(id, _)| id.clone())
            .collect();
        let Some((id, view)) = fresh_ids.iter().rev().next().and_then(|newest| {
            shown
                .iter()
                .find(|(nid, _)| nid == newest)
                .map(|(nid, view)| (nid.clone(), view.clone()))
        }) else {
            return false;
        };
        for fresh_id in fresh_ids {
            mirrored.hidden_notifications.insert(fresh_id);
        }
        // The view itself stands in the editor too; drawing it here as well is what puts
        // the editor's note over this window. Its own close button emits the same
        // dismiss in either window, so both copies go.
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
        cx.notify();
    }

    /// The repository and folder of the session `thread` belongs to, for the commit
    /// dialog: the folder the session works in now, whose changes are shown.
    pub(crate) fn commit_target(
        &self,
        thread: &Entity<crate::thread::AgentThread>,
        cx: &App,
    ) -> Option<(Entity<project::git_store::Repository>, PathBuf)> {
        let session = self.sessions.iter().find(|s| &s.thread == thread)?;
        let folder = thread.read(cx).working_directory().to_path_buf();
        // Only the folder the session works in now counts: never fall back to the
        // session folder's repository under this folder's name.
        let changes = session.followed.repository_of(&folder)?;
        let repository = changes.read(cx).repository().clone();
        Some((repository, folder))
    }

    /// The reading state and uncommitted count of the folder `thread` works in
    /// now, for the inspector's commit button. `None` when no session of
    /// `thread` is open here.
    pub(crate) fn commit_state_of(
        &self,
        thread: &Entity<crate::thread::AgentThread>,
        cx: &App,
    ) -> Option<(crate::thread::ChangesState, usize)> {
        let session = self.sessions.iter().find(|s| &s.thread == thread)?;
        let folder = thread.read(cx).working_directory();
        Some(session.followed.commit_state_of(folder, cx))
    }
}

/// Opens the commit dialog for the session's folder over the Agents window, in the
/// click itself: the panel is made from the session's already scanned repository
/// and the modal shown at once. `agent_working` adds the line that the agent may
/// still change files. A dialog already open in this layer is shown, not toggled.
pub(crate) fn open_commit_dialog(
    agents_window: Entity<AgentsWindow>,
    thread: Entity<crate::thread::AgentThread>,
    folder: PathBuf,
    agent_working: bool,
    window: &mut Window,
    cx: &mut App,
) {
    if !git_ui_core::has_commit_dialog_opener(cx) {
        git_ui_core::prompt_could_not_open_commit_dialog(
            window,
            cx,
            "Committing is not available here.",
        );
        return;
    }
    // Already open: show it, don't toggle it closed.
    let modal_layer = agents_window.read_with(cx, |agents, _| agents.commit_layers.modal_layer());
    if modal_layer.read(cx).has_active_modal() {
        return;
    }
    let Some((repository, _)) =
        agents_window.read_with(cx, |agents, cx| agents.commit_target(&thread, cx))
    else {
        git_ui_core::prompt_could_not_open_commit_dialog(
            window,
            cx,
            &format!("{} is not in a Git repository", folder.display()),
        );
        return;
    };
    let opened = git_ui_core::open_commit_dialog_with_panel(
        folder,
        agent_working,
        repository,
        modal_layer,
        window,
        cx,
    );
    let Some((workspace, panel_state)) = opened else {
        return;
    };
    agents_window.update(cx, |agents, cx| {
        agents
            .commit_layers
            .mirror_workspace(workspace, panel_state, cx);
    });
}
