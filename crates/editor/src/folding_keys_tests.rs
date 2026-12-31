use super::*;
use crate::{editor_tests::init_test, test::editor_test_context::EditorTestContext};
use gpui::TestAppContext;
use indoc::indoc;
use languages::rust_lang;

#[gpui::test]
async fn test_jetbrains_folding_keys_press_what_the_menu_shows(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    cx.update(|cx| {
        for asset_path in [
            "keymaps/default-macos.json",
            "keymaps/macos/jetbrains.json",
            "keymaps/specific-overrides-macos.json",
        ] {
            let key_bindings =
                settings::KeymapFile::load_asset_allow_partial_failure(asset_path, cx).unwrap();
            cx.bind_keys(key_bindings);
        }
    });

    let mut cx = EditorTestContext::new(cx).await;
    cx.update_buffer(|buffer, cx| buffer.set_language(Some(rust_lang()), cx));

    // Collapse All
    cx.set_state(indoc! {"
        fn outer() {
            if true {
                let x = 1;
            }
        }
        fn other() {
            let y = 2;
        }ˇ
    "});
    cx.simulate_keystroke("cmd-_");
    cx.run_until_parked();
    assert_eq!(
        cx.editor(|editor, _, cx| editor.display_text(cx)),
        "fn outer() {⋯}\nfn other() {⋯}\n"
    );

    // Collapse Recursively, with the cursor inside the outer block
    cx.set_state(indoc! {"
        fn outer() {
            if true {
                let x = 1;
            }ˇ
        }
    "});
    cx.simulate_keystroke("alt-cmd--");
    cx.run_until_parked();
    assert_eq!(
        cx.editor(|editor, _, cx| editor.display_text(cx)),
        "fn outer() {⋯}\n"
    );

    // Expand Recursively unfolds the folded block at the cursor
    cx.set_state(indoc! {"
        fn outer() {
            if true {
                let x = 1;
            }
        }ˇ
    "});
    cx.update_editor(|editor, window, cx| editor.fold_all(&FoldAll, window, cx));
    assert_eq!(
        cx.editor(|editor, _, cx| editor.display_text(cx)),
        "fn outer() {⋯}\n"
    );
    cx.simulate_keystroke("alt-cmd-=");
    cx.run_until_parked();
    assert_eq!(
        cx.editor(|editor, _, cx| editor.display_text(cx)),
        "fn outer() {\n    if true {\n        let x = 1;\n    }\n}\n"
    );
}
