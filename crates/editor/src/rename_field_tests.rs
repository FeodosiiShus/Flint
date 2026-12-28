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
