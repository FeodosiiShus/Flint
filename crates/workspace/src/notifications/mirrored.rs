//! Notes that stand on a workspace, for a window that shows them itself.

use gpui::{AnyView, Entity};

use crate::ToastLayer;
use crate::Workspace;
use crate::notifications::NotificationId;

/// The newest notification still on screen, with its id.
pub fn latest_notification(workspace: &Workspace) -> Option<(NotificationId, AnyView)> {
    workspace
        .notifications
        .shown()
        .next_back()
        .map(|(id, view)| (id.clone(), view.clone()))
}

/// The workspace's toast layer, for a window that shows the workspace's toasts itself.
pub fn toast_layer(workspace: &Workspace) -> &Entity<ToastLayer> {
    &workspace.toast_layer
}
