use super::*;
use crate::{editor_tests::init_test, test::editor_lsp_test_context::EditorLspTestContext};
use gpui::TestAppContext;

#[gpui::test]
async fn rename_field_is_as_wide_as_the_name(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(
        lsp::ServerCapabilities {
            rename_provider: Some(lsp::OneOf::Left(true)),
            ..Default::default()
        },
        cx,
    )
    .await;
    cx.set_state("fn maˇin() {}");
    cx.update_editor(|editor, window, cx| editor.rename(&Rename, window, cx))
        .expect("the name can be renamed")
        .await
        .expect("the rename field opens");
    let field_width = |cx: &mut EditorLspTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.debug_bounds("rename-field")
            .expect("the rename field is painted")
            .size
            .width
    };

    let short = field_width(&mut cx);
    assert!(short < px(100.), "the field fills the line: {short}");

    cx.simulate_input("a_much_longer_name");
    let long = field_width(&mut cx);
    assert!(long > short * 2., "the field does not grow: {short} {long}");
}

#[gpui::test]
async fn rename_field_ends_inside_the_editor(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(
        lsp::ServerCapabilities {
            rename_provider: Some(lsp::OneOf::Left(true)),
            ..Default::default()
        },
        cx,
    )
    .await;
    cx.simulate_resize(gpui::size(px(400.), px(300.)));
    cx.set_state("fn a_function_with_a_long_name() { maˇin }");
    cx.update_editor(|editor, window, cx| editor.rename(&Rename, window, cx))
        .expect("the name can be renamed")
        .await
        .expect("the rename field opens");
    cx.simulate_input("a_name_that_is_much_longer_than_the_room_that_is_left_on_this_line");
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let field = cx
        .debug_bounds("rename-field")
        .expect("the rename field is painted");
    let window_width = cx.update(|window, _| window.viewport_size().width);
    assert!(
        field.right() <= window_width,
        "the field leaves the window: {field:?} in {window_width}"
    );
}
