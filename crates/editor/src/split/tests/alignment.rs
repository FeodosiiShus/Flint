//! Whether both sides of a split diff stay aligned.

use super::*;

#[gpui::test]
async fn test_refreshing_keeps_changes_at_the_end_aligned(cx: &mut gpui::TestAppContext) {
    use rope::Point;
    use unindent::Unindent as _;

    let (editor, cx) = init_test(cx, SoftWrap::EditorWidth, DiffViewStyle::Split).await;

    // Both sides end with changed lines and without a line break.
    let base_text = "same\nold 1\nold 2\nold 3\nold 4\nold 5";
    let current_text = "same\nnew 1\nnew 2\nnew 3";
    let (buffer, diff) = buffer_with_diff(base_text, current_text, cx);

    for _ in 0..2 {
        editor.update(cx, |editor, cx| {
            editor.update_excerpts_for_path(
                PathKey::sorted(0),
                buffer.clone(),
                vec![Point::new(0, 0)..buffer.read(cx).max_point()],
                0,
                diff.clone(),
                cx,
            );
        });
        cx.run_until_parked();

        assert_split_content(
            &editor,
            "
            § <no file>
            § -----
            same
            new 1
            new 2
            new 3
            § spacer
            § spacer"
                .unindent(),
            "
            § <no file>
            § -----
            same
            old 1
            old 2
            old 3
            old 4
            old 5"
                .unindent(),
            cx,
        );
    }
}

#[gpui::test]
async fn test_basic_alignment(cx: &mut gpui::TestAppContext) {
    use rope::Point;
    use unindent::Unindent as _;

    let (editor, mut cx) = init_test(cx, SoftWrap::EditorWidth, DiffViewStyle::Split).await;

    let base_text = "
        aaa
        bbb
        ccc
        ddd
        eee
        fff
    "
    .unindent();
    let current_text = "
        aaa
        ddd
        eee
        fff
    "
    .unindent();

    let (buffer, diff) = buffer_with_diff(&base_text, &current_text, &mut cx);

    editor.update(cx, |editor, cx| {
        let path = PathKey::sorted(0);
        editor.update_excerpts_for_path(
            path,
            buffer.clone(),
            vec![Point::new(0, 0)..buffer.read(cx).max_point()],
            0,
            diff.clone(),
            cx,
        );
    });

    cx.run_until_parked();

    assert_split_content(
        &editor,
        "
        § <no file>
        § -----
        aaa
        § spacer
        § spacer
        ddd
        eee
        fff"
        .unindent(),
        "
        § <no file>
        § -----
        aaa
        bbb
        ccc
        ddd
        eee
        fff"
        .unindent(),
        &mut cx,
    );

    buffer.update(cx, |buffer, cx| {
        buffer.edit([(Point::new(3, 0)..Point::new(3, 3), "FFF")], None, cx);
    });

    cx.run_until_parked();

    assert_split_content(
        &editor,
        "
        § <no file>
        § -----
        aaa
        § spacer
        § spacer
        ddd
        eee
        FFF"
        .unindent(),
        "
        § <no file>
        § -----
        aaa
        bbb
        ccc
        ddd
        eee
        fff"
        .unindent(),
        &mut cx,
    );

    let buffer_snapshot = buffer.read_with(cx, |buffer, _| buffer.text_snapshot());
    diff.update(cx, |diff, cx| {
        diff.recalculate_diff_sync(&buffer_snapshot, cx);
    });

    cx.run_until_parked();

    assert_split_content(
        &editor,
        "
        § <no file>
        § -----
        aaa
        § spacer
        § spacer
        ddd
        eee
        FFF"
        .unindent(),
        "
        § <no file>
        § -----
        aaa
        bbb
        ccc
        ddd
        eee
        fff"
        .unindent(),
        &mut cx,
    );
}
