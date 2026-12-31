use gpui::TestAppContext;

use crate::sidebar::tests::TestWindow;

#[gpui::test]
async fn jetbrains_line_break_keys_leave_the_session_search_alone(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    window.add("/code/app", "ab cd");
    window.press("cmd-alt-;");
    window.type_text("ab");
    assert!(window.filter_is_focused(), "the search field is focused");

    for (key, what) in [("shift-enter", "⇧Enter"), ("cmd-alt-enter", "⌥⌘Enter")] {
        window.press(key);
        assert_eq!(
            window.filter_text(),
            "ab",
            "{what} puts no line break in the search sessions field"
        );
    }
    // ⌘D is voice input in the Agents window, so it is covered by the editor test instead.

    window.type_text(" cd");
    assert_eq!(window.filter_text(), "ab cd");
    assert_eq!(
        window.rows(),
        ["app", "  ab cd"],
        "the search still matches after the line-break keys"
    );
}
