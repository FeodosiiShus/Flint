use crate::{
    actions::{MoveDownByLines, MovePageDown, MovePageUp, OpenUrl},
    editor_tests::init_test,
    test::{editor_lsp_test_context::EditorLspTestContext, editor_test_context::EditorTestContext},
};
use gpui::{Modifiers, TestAppContext, px, size};

#[gpui::test]
async fn move_down_by_lines_collapses_from_selection_end(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;

    cx.set_state("«line0\nline1\nˇ»line2\nline3\nline4\nline5");
    cx.update_editor(|editor, window, cx| {
        editor.move_down_by_lines(&MoveDownByLines { lines: 2 }, window, cx);
    });

    cx.assert_editor_state("line0\nline1\nline2\nline3\nˇline4\nline5");
}

#[gpui::test]
async fn move_page_up_collapses_from_selection_start(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;

    let line_height = cx.update_editor(|editor, window, cx| {
        editor
            .style(cx)
            .text
            .line_height_in_pixels(window.rem_size())
    });
    let window = cx.window;
    cx.simulate_window_resize(window, size(px(100.), 4. * line_height));

    cx.set_state("one\ntwo\nthree\nfour\n«five\nsix\nˇ»seven\neight\nnine\nten");
    cx.update_editor(|editor, window, cx| {
        editor.move_page_up(&MovePageUp::default(), window, cx);
    });

    cx.assert_editor_state("one\nˇtwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten");
}

#[gpui::test]
async fn move_page_down_collapses_from_selection_end(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;

    let line_height = cx.update_editor(|editor, window, cx| {
        editor
            .style(cx)
            .text
            .line_height_in_pixels(window.rem_size())
    });
    let window = cx.window;
    cx.simulate_window_resize(window, size(px(100.), 4. * line_height));

    cx.set_state("one\ntwo\nthree\n«four\nfive\nsix\nˇ»seven\neight\nnine\nten");
    cx.update_editor(|editor, window, cx| {
        editor.move_page_down(&MovePageDown::default(), window, cx);
    });

    cx.assert_editor_state("one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nˇten");
}

/// A link that someone else's file could hold, to something the system would run.
const PROGRAM_LINK: &str = "file:///tmp/flint-links/x.command";

#[gpui::test]
async fn opening_the_url_under_the_cursor_does_not_run_a_file(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;
    cx.set_state("file:///tmp/flint-links/x.commˇand");

    cx.update_editor(|editor, window, cx| editor.open_url(&OpenUrl, window, cx));
    cx.run_until_parked();

    assert_eq!(cx.opened_url(), None);
}

#[gpui::test]
async fn a_secondary_click_on_a_file_url_does_not_run_it(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(lsp::ServerCapabilities::default(), cx).await;
    cx.set_state(&format!("{PROGRAM_LINK} is a cool ˇthing."));
    let link = cx.pixel_position("file:///tmp/flint-links/x.commˇand is a cool thing.");

    cx.simulate_mouse_move(link, None, Modifiers::secondary_key());
    cx.simulate_click(link, Modifiers::secondary_key());
    cx.run_until_parked();

    assert_eq!(cx.opened_url(), None);
}

#[gpui::test]
async fn a_language_server_cannot_have_a_file_run(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let cx = EditorLspTestContext::new_rust(lsp::ServerCapabilities::default(), cx).await;

    cx.lsp
        .server
        .request::<lsp::request::ShowDocument>(
            lsp::ShowDocumentParams {
                uri: PROGRAM_LINK.parse().expect("the address parses"),
                external: Some(true),
                take_focus: None,
                selection: None,
            },
            lsp::DEFAULT_LSP_REQUEST_TIMEOUT,
        )
        .await
        .into_response()
        .expect("the request is answered");
    cx.cx.cx.run_until_parked();

    assert_eq!(cx.cx.cx.opened_url(), None);
}
