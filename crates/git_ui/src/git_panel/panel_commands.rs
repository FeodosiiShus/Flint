use super::*;

/// Panel commands that are not another topic's work: showing the console,
/// rebuilding the changes list, reporting an error, and the conflict context
/// a pull leaves behind.
pub(crate) struct PanelCommands;

pub(crate) fn show_error_toast(
    panel: &GitPanel,
    action: impl Into<SharedString>,
    e: anyhow::Error,
    cx: &mut App,
) {
    let Some(workspace) = panel.workspace.upgrade() else {
        return;
    };
    git_ui_core::notifications::show_error_toast(workspace, action, e, cx)
}

impl PanelCommands {
    pub(crate) fn show_console(
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(panel) = workspace.focus_panel::<GitPanel>(window, cx) else {
            return;
        };
        let tool_window = panel.read(cx).tool_window_handle();
        tool_window.update(cx, |tool_window, cx| {
            tool_window.show_console_tab(window, cx)
        });
    }

    pub(crate) fn update_status_entries(panel: &mut GitPanel, cx: &mut Context<GitPanel>) {
        panel.active_repository = panel.project.read(cx).active_repository(cx);
        AmendAndToggles::abandon_stale_amend(panel, cx);
        panel.changes.clear();
        if let Some(repo) = panel.active_repository.clone() {
            panel.changes.rebuild(repo.read(cx));
        }
        cx.notify();
    }

    pub(crate) fn conflict_context(
        panel: &GitPanel,
        repository: Entity<Repository>,
        window: &Window,
    ) -> ConflictContext {
        ConflictContext {
            workspace: panel.workspace.clone(),
            window: window.window_handle(),
            repository,
        }
    }
}
