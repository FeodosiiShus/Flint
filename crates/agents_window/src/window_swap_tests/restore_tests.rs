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

/// The app restores the windows of the last session one after the other.
#[gpui::test]
async fn cmd_i_keeps_the_agents_while_the_next_window_is_restored(cx: &mut TestAppContext) {
    let Setup { app_state, editor } = setup(cx).await;
    editor
        .update(cx, |_, window, _| window.remove_window())
        .expect("the editor is open");
    cx.run_until_parked();
    let saved_windows = [(1, "/code/app"), (2, "/code/lib")].map(|(workspace_id, folder)| {
        SerializedMultiWorkspace {
            active_workspace: saved_project(workspace_id, folder),
            other_workspaces: Vec::new(),
            state: MultiWorkspaceState::default(),
        }
    });

    let restore = cx.spawn(async move |mut cx| {
        let mut windows = Vec::new();
        for saved_window in saved_windows {
            let window =
                workspace::restore_multiworkspace(saved_window, app_state.clone(), &mut cx).await?;
            windows.push(AnyWindowHandle::from(window));
        }
        anyhow::Ok(windows)
    });
    let first = loop {
        let shown = cx
            .windows()
            .into_iter()
            .find(|window| cx.is_window_on_screen(*window));
        if let Some(window) = shown {
            break window;
        }
        assert!(cx.executor().tick(), "the first window should be shown");
    };

    press_and_stop(first, cx);
    let windows = restore.await.expect("the windows are restored");
    cx.run_until_parked();

    let agents: AnyWindowHandle = agents_window(cx).into();
    let second = windows[1];
    assert_eq!(active_window(cx), Some(agents));
    assert_eq!(
        cx.window_stack().first(),
        Some(&agents),
        "nothing covers it"
    );
    assert!(!cx.is_window_on_screen(second), "the next project waits");

    press(agents, "cmd-i", cx);
    assert_eq!(active_window(cx), Some(first), "back where the user was");
    assert!(
        cx.is_window_on_screen(second),
        "and the other project is there as well"
    );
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
