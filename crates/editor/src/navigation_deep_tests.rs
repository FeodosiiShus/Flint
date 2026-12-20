use crate::{
    actions::{MoveDownByLines, MovePageDown, MovePageUp},
    editor_tests::init_test,
    test::editor_test_context::EditorTestContext,
};
use gpui::{TestAppContext, px, size};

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
