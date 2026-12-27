//! The side panel shows a file as it is in the editor, also before it is saved.

use std::time::Duration;

use super::*;

const FILE: &str = "/code/app/a.rs";

struct BothWindows {
    app_state: Arc<AppState>,
    editor: AnyWindowHandle,
    agents: WindowHandle<AgentsWindow>,
}

/// The editor with `FILE` open, and the agents window with the same file in its side panel.
async fn file_in_both_windows(cx: &mut TestAppContext) -> BothWindows {
    let Setup { app_state, editor } = setup(cx).await;
    editor
        .update(cx, |_, window, _| window.remove_window())
        .expect("the editor is open");
    cx.run_until_parked();
    // The app opens files like this, so that its other windows know of them.
    let editor: AnyWindowHandle = cx
        .update(|cx| {
            workspace::open_paths(
                &[PathBuf::from("/code/app"), PathBuf::from(FILE)],
                app_state.clone(),
                OpenOptions::default(),
                cx,
            )
        })
        .await
        .expect("the file opens")
        .window
        .into();
    cx.run_until_parked();
    assert_eq!(open_file(editor, cx), Some(PathBuf::from(FILE)));
    press(editor, "cmd-i", cx);
    let agents = agents_window(cx);
    start_session(agents, "/code/app", "hello", cx);
    inspect_file(agents, FILE, cx);
    press(agents.into(), "cmd-i", cx);
    BothWindows {
        app_state,
        editor,
        agents,
    }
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
    let BothWindows {
        app_state: _,
        editor,
        agents,
    } = file_in_both_windows(cx).await;
    type_in_editor(editor, "typed ", cx);
    press(editor, "cmd-i", cx);
    assert_eq!(text_in_panel(agents, cx).as_deref(), Some("typed a\n"));

    // The windows can also stand side by side.
    type_in_editor(editor, "more ", cx);
    wait(cx);
    assert_eq!(text_in_panel(agents, cx).as_deref(), Some("typed more a\n"));
}

#[gpui::test]
async fn an_agents_write_does_not_hide_the_unsaved_text(cx: &mut TestAppContext) {
    let BothWindows {
        app_state,
        editor,
        agents,
    } = file_in_both_windows(cx).await;
    type_in_editor(editor, "typed ", cx);
    press(editor, "cmd-i", cx);
    app_state
        .fs
        .as_fake()
        .insert_file(FILE, b"written\n".to_vec())
        .await;
    wait(cx);
    assert_eq!(text_in_panel(agents, cx).as_deref(), Some("typed a\n"));
}
