//! Notes that stand on a workspace, for a window that shows them itself.

use gpui::{AnyView, Entity};

use crate::ToastLayer;
use crate::Workspace;
use crate::notifications::NotificationId;
use std::collections::HashSet;

/// The newest notification still on screen, with its id.
pub fn latest_notification(workspace: &Workspace) -> Option<(NotificationId, AnyView)> {
    workspace
        .notifications
        .shown()
        .next_back()
        .map(|(id, view)| (id.clone(), view.clone()))
}

/// Every notification still on screen, newest last, with its id.
pub fn shown_notifications(workspace: &Workspace) -> Vec<(NotificationId, AnyView)> {
    workspace
        .notifications
        .shown()
        .map(|(id, view)| (id.clone(), view.clone()))
        .collect()
}

/// Whether `id` is still shown on `workspace`.
pub fn is_shown(workspace: &Workspace, id: &NotificationId) -> bool {
    workspace
        .notifications
        .shown()
        .any(|(shown, _)| shown == id)
}

/// All notification ids shown on `workspace`, for a window that mirrors only what
/// arrives after it starts watching.
pub fn shown_notification_ids(workspace: &Workspace) -> HashSet<NotificationId> {
    workspace
        .notifications
        .shown()
        .map(|(id, _)| id.clone())
        .collect()
}

/// The workspace's toast layer, for a window that shows the workspace's toasts itself.
pub fn toast_layer(workspace: &Workspace) -> &Entity<ToastLayer> {
    &workspace.toast_layer
}
