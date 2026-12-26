//! The shortcut pressed while the windows of the last session are still coming back.

use super::*;
use project::ProjectGroupKey;
use workspace::{
    MultiWorkspaceState, PathList, SerializedMultiWorkspace, SerializedProjectGroup,
    SerializedWorkspaceLocation, SessionWorkspace, WorkspaceId,
};

fn saved_project(workspace_id: i64, folder: &str) -> SessionWorkspace {
    SessionWorkspace {
        workspace_id: WorkspaceId::from_i64(workspace_id),
        location: SerializedWorkspaceLocation::Local,
        paths: PathList::new(&[folder]),
        window_id: None,
    }
}

/// Restores a window with the projects `other_folders` next to `/code/app` and presses the
/// shortcut as soon as that window is on screen.
async fn press_while_restoring(other_folders: &[&str], cx: &mut TestAppContext) {
    let Setup { app_state, editor } = setup(cx).await;
    editor
        .update(cx, |_, window, _| window.remove_window())
        .expect("the editor is open");
    cx.run_until_parked();
    let saved_window = SerializedMultiWorkspace {
        active_workspace: saved_project(1, "/code/app"),
        other_workspaces: other_folders
            .iter()
            .zip(2..)
            .map(|(folder, workspace_id)| saved_project(workspace_id, folder))
            .collect(),
        state: MultiWorkspaceState {
            project_groups: std::iter::once(&"/code/app")
                .chain(other_folders)
                .map(|folder| {
                    let key = ProjectGroupKey::new(PathList::new(&[folder]));
                    SerializedProjectGroup::from_group(&key, true)
                })
                .collect(),
            ..MultiWorkspaceState::default()
        },
    };

    let restore = cx.spawn(async move |mut cx| {
        workspace::restore_multiworkspace(saved_window, app_state, &mut cx).await
    });
    let shown = |cx: &mut TestAppContext| {
        cx.windows()
            .into_iter()
            .find(|window| cx.is_window_on_screen(*window))
    };
    let restored = loop {
        if let Some(window) = shown(cx) {
            break window;
        }
        assert!(cx.executor().tick(), "the restored window should be shown");
    };

    press_and_stop(restored, cx);
    restore.await.expect("the window is restored");
    cx.run_until_parked();

    let agents: AnyWindowHandle = agents_window(cx).into();
    assert!(cx.is_window_on_screen(agents), "the agents are still shown");
    assert!(!cx.is_window_on_screen(restored), "in place of the project");
    assert_eq!(active_window(cx), Some(agents));
}

// Little is left to do once the window appears, so only some orders of the tasks leave time for
// the shortcut.
#[gpui::test(iterations = 20)]
async fn cmd_i_as_the_project_appears_keeps_the_agents(cx: &mut TestAppContext) {
    press_while_restoring(&[], cx).await;
}

#[gpui::test]
async fn cmd_i_while_the_other_projects_load_keeps_the_agents(cx: &mut TestAppContext) {
    press_while_restoring(&["/code/lib"], cx).await;
}
