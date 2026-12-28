use pretty_assertions::assert_eq;

use super::*;

#[gpui::test]
async fn test_bookmark_toggling_with_label_with_multiple_selections(cx: &mut TestAppContext) {
    let mut ctx =
        BookmarkTestContext::new("First line\nSecond line\nThird line\nFourth line", cx).await;

    ctx.select_rows(&[0, 1, 2]);
    ctx.toggle_bookmark_with_label();

    ctx.assert_prompt_block_count(3);
    ctx.assert_bookmarked_file_count(0);

    ctx.confirm_bookmark_prompt_at_block_index(0, "first label");
    ctx.assert_prompt_block_count(2);
    ctx.confirm_bookmark_prompt_at_block_index(0, "second label");
    ctx.assert_prompt_block_count(1);
    ctx.confirm_bookmark_prompt_at_block_index(0, "third label");
    ctx.assert_prompt_block_count(0);

    ctx.assert_bookmarked_file_count(1);
    ctx.assert_bookmark_labels(vec![
        (0, "first label"),
        (1, "second label"),
        (2, "third label"),
    ]);

    ctx.select_rows(&[0, 1, 2, 3]);
    ctx.toggle_bookmark_with_label();

    ctx.assert_prompt_block_count(1);
    ctx.assert_bookmark_labels(vec![
        (0, "first label"),
        (1, "second label"),
        (2, "third label"),
    ]);

    ctx.confirm_bookmark_prompt_at_block_index(0, "fourth label");

    ctx.assert_prompt_block_count(0);
    ctx.assert_bookmark_labels(vec![
        (0, "first label"),
        (1, "second label"),
        (2, "third label"),
        (3, "fourth label"),
    ]);

    ctx.select_rows(&[0, 1, 2, 3]);
    ctx.toggle_bookmark_with_label();

    ctx.assert_prompt_block_count(0);
    ctx.assert_bookmarked_file_count(0);
    ctx.assert_bookmark_rows(vec![]);
}

#[gpui::test]
async fn test_long_prompt_field_grows_and_shrinks_its_block(cx: &mut TestAppContext) {
    let mut ctx =
        BookmarkTestContext::new("First line\nSecond line\nThird line\nFourth line", cx).await;
    ctx.cx.update(|_, cx| {
        let bindings = settings::KeymapFile::load_asset_allow_partial_failure(
            "keymaps/default-macos.json",
            cx,
        )
        .expect("the default keymap loads");
        cx.bind_keys(bindings);
    });
    let long_question = "Should this commit also update the documentation, the changelog, and every example that mentions the old behaviour of the inline prompt field?";
    ctx.cx
        .simulate_resize(gpui::size(gpui::px(500.), gpui::px(800.)));
    ctx.toggle_bookmark_with_label();
    ctx.draw_window();
    let initial_height = ctx.prompt_blocks()[0].1;

    ctx.cx.simulate_input(long_question);
    ctx.draw_window();
    let grown_height = ctx.prompt_blocks()[0].1;
    assert!(
        grown_height > initial_height,
        "a long question wraps and grows the block: {initial_height} -> {grown_height}"
    );

    for _ in 0..long_question.chars().count() {
        ctx.cx.simulate_keystrokes("backspace");
    }
    ctx.draw_window();
    assert_eq!(
        ctx.prompt_blocks()[0].1,
        initial_height,
        "clearing the field shrinks the block back"
    );

    ctx.cx.simulate_input(long_question);
    ctx.draw_window();
    assert_eq!(ctx.prompt_blocks()[0].1, grown_height);
    ctx.cx.dispatch_action(menu::Confirm);
    ctx.cx.run_until_parked();
    ctx.assert_bookmark_labels(vec![(0, long_question)]);
    ctx.assert_prompt_block_count(0);
}
