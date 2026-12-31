use super::*;
use crate::{editor_tests::init_test, test::editor_test_context::EditorTestContext};
use gpui::{KeybindingKeystroke, TestAppContext};
use indoc::indoc;
use languages::rust_lang;

fn shown_keystrokes(bindings: &[gpui::KeyBinding]) -> Vec<Vec<(gpui::Modifiers, String)>> {
    bindings
        .iter()
        .map(|binding| {
            binding
                .keystrokes()
                .iter()
                .map(|keystroke: &KeybindingKeystroke| {
                    (*keystroke.modifiers(), keystroke.key().to_string())
                })
                .collect()
        })
        .collect()
}

fn parsed(source: &str) -> Vec<(gpui::Modifiers, String)> {
    source
        .split_whitespace()
        .map(|keystroke| {
            let parsed = gpui::Keystroke::parse(keystroke).unwrap();
            (parsed.modifiers, parsed.key)
        })
        .collect()
}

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

    // `cmd-+` is still Expand (one level), not Expand All.
    cx.set_state(indoc! {"
        fn outer() {
            if true {
                let x = 1;
            }ˇ
        }
    "});
    cx.update_editor(|editor, window, cx| editor.fold_all(&FoldAll, window, cx));
    cx.simulate_keystroke("cmd-+");
    cx.run_until_parked();
    assert_eq!(
        cx.editor(|editor, _, cx| editor.display_text(cx)),
        "fn outer() {\n    if true {\n        let x = 1;\n    }\n}\n"
    );

    // What the Folding menu shows in a Workspace, with the JetBrains keymap:
    // the three keys pressed above, and no shortcut for Expand All, whose only
    // keymap binding starts with the taken `cmd-k`.
    let context = gpui::KeyContext::parse("Workspace Editor mode=full").unwrap();
    let (fold_all, fold_recursive, unfold_recursive, unfold_all, unfold_lines) =
        cx.update_editor(|_, window, _| {
            (
                window.bindings_for_action_in_context(&FoldAll, context.clone()),
                window.bindings_for_action_in_context(&FoldRecursive, context.clone()),
                window.bindings_for_action_in_context(&UnfoldRecursive, context.clone()),
                window.bindings_for_action_in_context(&UnfoldAll, context.clone()),
                window.bindings_for_action_in_context(&UnfoldLines, context),
            )
        });
    assert_eq!(shown_keystrokes(&fold_all), vec![parsed("cmd-_")]);
    assert_eq!(shown_keystrokes(&fold_recursive), vec![parsed("alt-cmd--")]);
    assert_eq!(
        shown_keystrokes(&unfold_recursive),
        vec![parsed("alt-cmd-=")]
    );
    assert!(unfold_all.is_empty(), "Expand All must show no shortcut");
    assert_eq!(
        shown_keystrokes(&unfold_lines)
            .last()
            .cloned()
            .unwrap_or_default(),
        parsed("cmd-+")
    );
}
