use super::*;
use crate::editor_tests::init_test;
use crate::test::editor_test_context::EditorTestContext;
use gpui::TestAppContext;

#[gpui::test]
async fn newline_actions_do_nothing_in_a_single_line_editor(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;

    cx.set_state("abˇ");
    cx.update_editor(|e, window, cx| {
        e.set_mode(EditorMode::SingleLine);
        e.newline(&Newline, window, cx);
        assert_eq!(e.text(cx), "ab", "newline breaks no single line");
        e.newline_below(&NewlineBelow, window, cx);
        assert_eq!(e.text(cx), "ab", "newline_below breaks no single line");
        e.newline_above(&NewlineAbove, window, cx);
        assert_eq!(e.text(cx), "ab", "newline_above breaks no single line");
        e.duplicate_line_down(&DuplicateLineDown, window, cx);
        assert_eq!(
            e.text(cx),
            "ab",
            "duplicate_line_down breaks no single line"
        );
        e.duplicate_line_up(&DuplicateLineUp, window, cx);
        assert_eq!(e.text(cx), "ab", "duplicate_line_up breaks no single line");
        e.duplicate_selection(&DuplicateSelection, window, cx);
        assert_eq!(
            e.text(cx),
            "ab",
            "duplicate_selection with no selection breaks no single line"
        );
        e.handle_input("\n", window, cx);
        assert_eq!(e.text(cx), "ab", "typed line break breaks no single line");
    });
}

/// The JetBrains keys go through the real keymap here, so this also proves the
/// bindings reach a full-mode editor: ⇧Enter, ⌥⌘Enter and ⌘D keep working in a file.
#[gpui::test]
async fn jetbrains_line_break_keys_still_work_in_a_full_editor(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;
    cx.update(|_, cx| {
        for asset_path in ["keymaps/default-macos.json", "keymaps/macos/jetbrains.json"] {
            cx.bind_keys(
                settings::KeymapFile::load_asset_allow_partial_failure(asset_path, cx)
                    .expect("shipped keymap"),
            );
        }
    });

    cx.set_state("abˇ");
    cx.simulate_keystroke("shift-enter");
    cx.run_until_parked();
    cx.update_editor(|e, _, cx| {
        assert_eq!(e.text(cx), "ab\n", "⇧Enter breaks the line in a file");
    });

    cx.set_state("abˇ");
    cx.simulate_keystroke("cmd-alt-enter");
    cx.run_until_parked();
    cx.update_editor(|e, _, cx| {
        assert_eq!(
            e.text(cx),
            "\nab",
            "⌥⌘Enter breaks the line above in a file"
        );
    });

    cx.set_state("abˇ");
    cx.simulate_keystroke("cmd-d");
    cx.run_until_parked();
    cx.update_editor(|e, _, cx| {
        assert_eq!(e.text(cx), "ab\nab", "⌘D duplicates the line in a file");
    });
}
