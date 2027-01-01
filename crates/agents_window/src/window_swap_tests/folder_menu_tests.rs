use chrono::Utc;
use gpui::WindowHandle;

use super::*;
use crate::thread_store::{ThreadId, ThreadMetadata, ThreadStore};

fn remember_earlier_session(folder: &str, session_id: &str, cx: &mut TestAppContext) {
    cx.update(|cx| {
        let store = ThreadStore::global(cx);
        let now = Utc::now();
        store.update(cx, |store, cx| {
            store.save(
                ThreadMetadata {
                    id: ThreadId::new(),
                    session_id: session_id.to_string().into(),
                    harness: Harness::ClaudeCode,
                    title: Some(folder.into()),
                    title_override: None,
                    project: Path::new(folder).into(),
                    directory: PathBuf::from(folder),
                    branch: None,
                    is_linked_worktree: false,
                    created_at: now,
                    interacted_at: now,
                    archived: false,
                    choices: Vec::new(),
                    draft: None,
                    lines_added: 0,
                    lines_removed: 0,
                },
                cx,
            );
        });
    });
    cx.run_until_parked();
}

fn selected_folder(agents: WindowHandle<AgentsWindow>, cx: &mut TestAppContext) -> Option<PathBuf> {
    agents
        .read_with(cx, |this, _| this.selected_folder.clone())
        .expect("the agents window is open")
}

fn draw_folder_start_page(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
async fn the_folder_menu_offers_other_projects_open_in_the_editor(cx: &mut TestAppContext) {
    let Setup { app_state, editor } = setup(cx).await;
    let multi_workspace = editor
        .downcast::<MultiWorkspace>()
        .expect("an editor window");
    let app_workspace = multi_workspace
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the editor is open");
    let lib_project = Project::test(app_state.fs.clone(), [Path::new("/code/lib")], cx).await;
    multi_workspace
        .update(cx, |multi_workspace, window, cx| {
            multi_workspace.test_add_workspace(lib_project, window, cx);
            multi_workspace.activate(app_workspace, None, window, cx);
        })
        .expect("the editor is open");
    cx.run_until_parked();
    remember_earlier_session("/code/app", "app-session", cx);
    remember_earlier_session("/code/elsewhere", "elsewhere-session", cx);

    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    assert_eq!(
        selected_folder(agents, cx),
        Some(PathBuf::from("/code/app")),
        "the active project of the editor is chosen"
    );

    {
        let mut visual = VisualTestContext::from_window(agents.into(), cx);
        draw_folder_start_page(&mut visual);
        let chip = visual
            .debug_bounds("agent-folder")
            .expect("the folder chip is painted");
        visual.simulate_click(chip.center(), gpui::Modifiers::none());
        visual.run_until_parked();
        draw_folder_start_page(&mut visual);
        assert!(
            visual.debug_bounds("MENU_ITEM-app").is_some(),
            "the active project is offered"
        );
        assert!(
            visual.debug_bounds("MENU_ITEM-elsewhere").is_some(),
            "a project of an earlier session is offered"
        );
        let other_project = visual
            .debug_bounds("MENU_ITEM-lib")
            .expect("the other project open in the editor is offered");
        visual.simulate_click(other_project.center(), gpui::Modifiers::none());
        visual.run_until_parked();
    }
    assert_eq!(
        selected_folder(agents, cx),
        Some(PathBuf::from("/code/lib")),
        "choosing the other open project changes the folder"
    );
}
