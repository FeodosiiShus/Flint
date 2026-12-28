use std::path::PathBuf;

use gpui::{AppContext as _, Focusable as _, TestAppContext, VisualTestContext};
use serde_json::json;
use terminal_view::terminal_panel::TerminalPanel;
use util::path;
use workspace::{MultiWorkspace, OpenOptions, Panel as _, open_paths};

use super::load_default_keymap;
use super::tests::init_test;

#[gpui::test]
async fn cmd_f_searches_the_terminal_of_the_bottom_dock(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    cx.update(load_default_keymap);
    app_state
        .fs
        .as_fake()
        .insert_tree(path!("/project"), json!({ "a.txt": "" }))
        .await;
    cx.update(|cx| {
        open_paths(
            &[PathBuf::from(path!("/project"))],
            app_state.clone(),
            OpenOptions::default(),
            cx,
        )
    })
    .await
    .expect("the project opens");
    cx.run_until_parked();

    let window = cx.update(|cx| {
        cx.windows()[0]
            .downcast::<MultiWorkspace>()
            .expect("a project window")
    });
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window is alive");
    let cx = &mut VisualTestContext::from_window(window.into(), cx);

    let panel = match workspace.read_with(cx, |workspace, cx| workspace.panel::<TerminalPanel>(cx))
    {
        Some(panel) => panel,
        None => {
            let weak = workspace.downgrade();
            let panel = cx
                .update(|window, cx| {
                    window.spawn(cx, async move |cx| {
                        TerminalPanel::load(weak, cx.clone()).await
                    })
                })
                .await
                .expect("the terminal panel loads");
            workspace.update_in(cx, |workspace, window, cx| {
                workspace.add_panel(panel.clone(), window, cx);
            });
            panel
        }
    };

    let terminal_view = cx.update(|window, cx| {
        let terminal = cx.new(|cx| {
            terminal::TerminalBuilder::new_display_only(
                terminal::terminal_settings::CursorShape::default(),
                terminal::terminal_settings::AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                util::paths::PathStyle::local(),
            )
            .subscribe(cx)
        });
        let project = workspace.read(cx).project().downgrade();
        let view = cx.new(|cx| {
            terminal_view::TerminalView::new(
                terminal,
                workspace.downgrade(),
                None,
                project,
                window,
                cx,
            )
        });
        let pane = panel.read(cx).pane().expect("the panel has a pane");
        pane.update(cx, |pane, cx| {
            pane.add_item(Box::new(view.clone()), true, true, None, window, cx);
        });
        view
    });
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.focus_panel::<TerminalPanel>(window, cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.focus(&terminal_view.focus_handle(cx), cx));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));

    cx.simulate_keystrokes("cmd-f");
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let field = cx
        .debug_bounds("buffer-search-query")
        .expect("cmd-f shows the search field");
    let viewport = cx.update(|window, _| window.viewport_size());
    assert!(
        field.bottom() <= viewport.height && field.right() <= viewport.width,
        "the search field leaves the window: {field:?}"
    );
    cx.update(|window, cx| {
        assert!(
            !terminal_view.focus_handle(cx).is_focused(window),
            "typing goes to the search field"
        );
    });

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert!(
            terminal_view.focus_handle(cx).is_focused(window),
            "escape gives the focus back to the terminal"
        );
    });
}
