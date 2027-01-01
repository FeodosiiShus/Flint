//! Notes that stand on a workspace, for a window that shows them itself.

use gpui::{AnyView, Entity};

use crate::ToastLayer;
use crate::Workspace;
use crate::notifications::NotificationId;

/// All notifications still on screen, newest last.
pub fn shown_notifications(workspace: &Workspace) -> Vec<(NotificationId, AnyView)> {
    workspace
        .notifications
        .shown()
        .map(|(id, view)| (id.clone(), view.clone()))
        .collect()
}

/// The workspace's toast layer, for a window that shows the workspace's toasts itself.
pub fn toast_layer(workspace: &Workspace) -> &Entity<ToastLayer> {
    &workspace.toast_layer
}
