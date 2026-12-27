//! The side panel shows a file as it is in the editor, also before it is saved.

use std::time::Duration;

use super::*;

const FILE: &str = "/code/app/a.rs";

/// The editor with `FILE` open, and the agents window with the same file in its side panel.
async fn file_in_both_windows(cx: &mut TestAppContext) -> (Setup, WindowHandle<AgentsWindow>) {
    let setup = setup(cx).await;
    press(setup.editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "hello", cx);
    inspect_file(agents, FILE, cx);
    press(agents.into(), "cmd-i", cx);
    let open = setup
        .editor
        .downcast::<MultiWorkspace>()
        .expect("an editor window")
        .update(cx, |multi_workspace, window, cx| {
            multi_workspace.workspace().update(cx, |workspace, cx| {
                workspace.open_abs_path(
                    PathBuf::from(FILE),
                    workspace::OpenOptions::default(),
                    window,
                    cx,
                )
            })
        })
        .expect("the editor is open");
    cx.run_until_parked();
    open.await.expect("the file opens");
    cx.run_until_parked();
    (setup, agents)
}

fn text_in_panel(agents: WindowHandle<AgentsWindow>, cx: &mut TestAppContext) -> Option<String> {
    agents
        .read_with(cx, |this, cx| {
            let view = this.active_session()?.view.read(cx);
            view.review_panel()?.read(cx).active_file_text(cx)
        })
        .expect("the agents window is open")
}

fn wait(cx: &mut TestAppContext) {
    for _ in 0..4 {
        cx.executor().advance_clock(Duration::from_millis(250));
        cx.run_until_parked();
    }
}

fn type_in_editor(editor: AnyWindowHandle, text: &str, cx: &mut TestAppContext) {
    VisualTestContext::from_window(editor, cx).simulate_input(text);
}

#[gpui::test]
async fn unsaved_text_of_the_editor_is_in_the_panel(cx: &mut TestAppContext) {
    let (setup, agents) = file_in_both_windows(cx).await;
    type_in_editor(setup.editor, "typed ", cx);
    press(setup.editor, "cmd-i", cx);
    assert_eq!(text_in_panel(agents, cx).as_deref(), Some("typed a\n"));

    // The windows can also stand side by side.
    type_in_editor(setup.editor, "more ", cx);
    wait(cx);
    assert_eq!(text_in_panel(agents, cx).as_deref(), Some("typed more a\n"));
}

#[gpui::test]
async fn an_agents_write_does_not_hide_the_unsaved_text(cx: &mut TestAppContext) {
    let (setup, agents) = file_in_both_windows(cx).await;
    type_in_editor(setup.editor, "typed ", cx);
    press(setup.editor, "cmd-i", cx);
    setup
        .app_state
        .fs
        .as_fake()
        .insert_file(FILE, b"written\n".to_vec())
        .await;
    wait(cx);
    assert_eq!(text_in_panel(agents, cx).as_deref(), Some("typed a\n"));
}
