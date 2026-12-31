use pretty_assertions::assert_eq;

use super::*;

#[gpui::test]
async fn test_autoscroll_horizontally_enter_returns_to_column_zero(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    cx.update(|cx| {
        let default_key_bindings = settings::KeymapFile::load_asset_allow_partial_failure(
            "keymaps/default-macos.json",
            cx,
        )
        .unwrap();
        cx.bind_keys(default_key_bindings);
    });

    let language = Arc::new(Language::new(
        LanguageConfig {
            line_comments: vec!["// ".into()],
            ..LanguageConfig::default()
        },
        None,
    ));
    let mut cx = EditorTestContext::new(cx).await;
    cx.update_buffer(|buffer, cx| buffer.set_language(Some(language), cx));

    let window = cx.window;
    // Narrow viewport so the comment being typed scrolls sideways.
    cx.simulate_window_resize(window, size(px(200.), px(300.)));

    cx.set_state("ˇ");
    let comment = format!("// {}", "x".repeat(120));
    cx.simulate_input(&comment);
    cx.run_until_parked();

    let scrolled_x = cx.update_editor(|editor, window, cx| {
        let scroll_x = editor.snapshot(window, cx).scroll_position().x;
        assert!(
            scroll_x > 50.,
            "typing the long comment must scroll sideways, scroll_x = {scroll_x}"
        );
        scroll_x
    });

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.assert_editor_state(&format!("{comment}\n// ˇ"));

    cx.update_editor(|editor, window, cx| {
        assert_eq!(
            editor.snapshot(window, cx).scroll_position().x,
            0.,
            "after Enter the new comment line fits from column 0, so the view must \
             return to column 0 instead of staying scrolled to the caret \
             (was {scrolled_x} before Enter)"
        );
    });
}

#[gpui::test]
async fn test_autoscroll_horizontally_enter_indented_returns_to_column_zero(
    cx: &mut TestAppContext,
) {
    init_test(cx, |settings| {
        settings.defaults.auto_indent = Some(settings::AutoIndentMode::PreserveIndent)
    });
    cx.update(|cx| {
        let default_key_bindings = settings::KeymapFile::load_asset_allow_partial_failure(
            "keymaps/default-macos.json",
            cx,
        )
        .unwrap();
        cx.bind_keys(default_key_bindings);
    });

    let mut cx = EditorTestContext::new(cx).await;

    let window = cx.window;
    // Narrow viewport so the long line being typed scrolls sideways. Eight
    // spaces of indentation keep the caret comfortably visible from column 0
    // after Enter, while still failing without the fix (scroll would stop at
    // the caret column instead of column 0).
    cx.simulate_window_resize(window, size(px(200.), px(300.)));

    let indent = " ".repeat(8);
    let line = format!("{indent}{}", "x".repeat(120));
    cx.set_state("ˇ");
    cx.simulate_input(&line);
    cx.run_until_parked();

    let scrolled_x = cx.update_editor(|editor, window, cx| {
        let scroll_x = editor.snapshot(window, cx).scroll_position().x;
        assert!(
            scroll_x > 50.,
            "typing the long indented line must scroll sideways, scroll_x = {scroll_x}"
        );
        scroll_x
    });

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.assert_editor_state(&format!("{line}\n{indent}ˇ"));

    cx.update_editor(|editor, window, cx| {
        assert_eq!(
            editor.snapshot(window, cx).scroll_position().x,
            0.,
            "after Enter the new indented line fits from column 0, so the view must \
             return to column 0 instead of staying scrolled to the caret behind \
             the indentation (was {scrolled_x} before Enter)"
        );
    });
}

// Regression guard, not proof of the fix: a caret that is not visible from
// column 0 must keep the minimal scroll that shows it, instead of snapping
// to column 0. This passes with and without the fix; the Enter tests above
// are the ones that prove returning to column 0.
#[gpui::test]
async fn test_autoscroll_horizontally_caret_not_visible_from_column_zero(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;

    let window = cx.window;
    cx.simulate_window_resize(window, size(px(200.), px(300.)));

    let long_line = "x".repeat(250);
    cx.set_state(&format!("ˇ{long_line}"));
    cx.run_until_parked();

    // Scroll far right first, so that moving the caret is a leftward scroll.
    cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            selections.select_ranges([Point::new(0, 250)..Point::new(0, 250)]);
        });
    });
    cx.run_until_parked();

    let scrolled_right_x = cx.update_editor(|editor, window, cx| {
        let scroll_x = editor.snapshot(window, cx).scroll_position().x;
        assert!(
            scroll_x > 200.,
            "caret at the end of the line must scroll far right, scroll_x = {scroll_x}"
        );
        scroll_x
    });

    // Caret at column 100 cannot be seen from column 0 in this viewport, so
    // the view must move only as far as needed to show it, not to column 0.
    cx.update_editor(|editor, window, cx| {
        editor.change_selections(Default::default(), window, cx, |selections| {
            selections.select_ranges([Point::new(0, 100)..Point::new(0, 100)]);
        });
    });
    cx.run_until_parked();

    cx.update_editor(|editor, window, cx| {
        let scroll_x = editor.snapshot(window, cx).scroll_position().x;
        assert!(
            scroll_x < scrolled_right_x,
            "must scroll left towards the caret, scroll_x = {scroll_x}"
        );
        assert!(
            scroll_x > 90.,
            "caret is not visible from column 0, so the view must not return \
             to column 0, scroll_x = {scroll_x}"
        );
        assert!(
            scroll_x <= 100.5,
            "caret column 100 must be visible at the left edge, scroll_x = {scroll_x}"
        );
    });
}
