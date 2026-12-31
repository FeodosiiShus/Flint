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
