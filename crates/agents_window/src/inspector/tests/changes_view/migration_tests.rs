use super::diff_notes::*;
use super::*;

#[gpui::test]
pub(super) async fn a_note_on_a_repeated_old_line_stays_on_its_removed_line_in_unified(
    cx: &mut gpui::TestAppContext,
) {
    // Old text has "}" at row 1 removed; new text still has "}" at row 1
    // (the second function shifted up). The note must anchor to the
    // removed line, not to the new "}" at the same row number.
    let tree = serde_json::json!({
        "src": {"main.rs": "fn a() {\n}\nfn b() {\n}\n"},
        "znotes.md": "# Notes\nnew\ntail\n",
    });
    let changes: Vec<(&str, Option<&str>, &str)> = vec![
        (
            "/code/app/src/main.rs",
            Some("fn a() {\n}\nfn b() {\n}\n"),
            "fn b() {\n}\n",
        ),
        ("/code/app/znotes.md", None, "# Notes\nnew\ntail\n"),
    ];
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes_in_style(cx, true, DiffViewStyle::Split, tree, &changes).await;

    let lhs = inspector.read_with(&mut window.cx, |inspector, cx| {
        inspector
            .folder
            .view
            .read(cx)
            .editor()
            .read(cx)
            .lhs_editor()
            .expect("the split view has a left column")
            .clone()
    });
    lhs.update_in(&mut window.cx, |editor, window, cx| {
        window.focus(&editor.focus_handle(cx), cx);
    });
    // The first "}" of the left column: row 1 of the old text.
    let close = lhs_position_of_line(&inspector, "}", &mut window.cx);
    window
        .cx
        .simulate_mouse_down(close, gpui::MouseButton::Left, gpui::Modifiers::none());
    window
        .cx
        .simulate_mouse_up(close, gpui::MouseButton::Left, gpui::Modifiers::none());
    window.cx.run_until_parked();
    window.cx.simulate_keystrokes("cmd-alt-n");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("close of a");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note");

    let splittable = inspector.read_with(&mut window.cx, |inspector, cx| {
        inspector.folder.view.read(cx).editor().clone()
    });
    splittable.update_in(&mut window.cx, |editor, window, cx| {
        editor.toggle_split(&editor::ToggleSplitDiff, window, cx);
    });
    window.cx.run_until_parked();
    settle(&mut window);
    assert_bounds(&mut window.cx, "inspector-diff-note");
    let note_bounds = assert_bounds(&mut window.cx, "inspector-diff-note");
    // In Unified the removed "}" is the first line after "fn a() {" and
    // before "fn b() {": its note sits above "fn b() {" (row 0 of the new
    // file), while the new "}" is below it. The note must be above the
    // new "}" line, i.e. anchored to the removed line.
    let main = path("src/main.rs");
    let first_new_close = position_of(&inspector, &main, 1, 0, &mut window.cx);
    assert!(
        note_bounds.top() < first_new_close.y,
        "the note is below the removed closing line and above the new one: {note_bounds:?} vs {first_new_close:?}"
    );

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    assert!(sent.contains("(old version)"), "{sent}");
    assert!(sent.contains("close of a"), "{sent}");
}

#[gpui::test]
pub(super) async fn an_old_note_absent_in_unified_comes_back_when_its_line_becomes_removed(
    cx: &mut gpui::TestAppContext,
) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes_in_style(cx, true, DiffViewStyle::Split, tree, &changes).await;
    let lhs = inspector.read_with(&mut window.cx, |inspector, cx| {
        inspector
            .folder
            .view
            .read(cx)
            .editor()
            .read(cx)
            .lhs_editor()
            .expect("the split view has a left column")
            .clone()
    });
    lhs.update_in(&mut window.cx, |editor, window, cx| {
        window.focus(&editor.focus_handle(cx), cx);
    });
    let beta = lhs_position_of_line(&inspector, "beta", &mut window.cx);
    window
        .cx
        .simulate_mouse_down(beta, gpui::MouseButton::Left, gpui::Modifiers::none());
    window
        .cx
        .simulate_mouse_up(beta, gpui::MouseButton::Left, gpui::Modifiers::none());
    window.cx.run_until_parked();
    window.cx.simulate_keystrokes("cmd-alt-n");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("beta note");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note");

    let splittable = inspector.read_with(&mut window.cx, |inspector, cx| {
        inspector.folder.view.read(cx).editor().clone()
    });
    splittable.update_in(&mut window.cx, |editor, window, cx| {
        editor.toggle_split(&editor::ToggleSplitDiff, window, cx);
    });
    window.cx.run_until_parked();
    settle(&mut window);
    assert_bounds(&mut window.cx, "inspector-diff-note");

    // The file leaves the diff, then returns with beta unchanged: the
    // note is hidden but still counts, and comes back when beta is a
    // removed line again.
    set_changes(
        &mut window,
        &[("/code/app/znotes.md", None, "# Notes\nnew\ntail\n")],
    );
    set_changes(
        &mut window,
        &[
            (
                "/code/app/src/main.rs",
                Some("alpha\nbeta\ngamma\ndelta\n"),
                "alpha\nbeta\ngamma\ndelta\n",
            ),
            ("/code/app/znotes.md", None, "# Notes\nnew\ntail\n"),
        ],
    );
    draw(&mut window.cx);
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "the note is hidden while its line is unchanged"
    );
    assert_bounds(&mut window.cx, "inspector-send-notes");

    set_changes(
        &mut window,
        &[
            (
                "/code/app/src/main.rs",
                Some("alpha\nbeta\ngamma\ndelta\n"),
                "alpha\nBETA\ngamma\ndelta\n",
            ),
            ("/code/app/znotes.md", None, "# Notes\nnew\ntail\n"),
        ],
    );
    draw(&mut window.cx);
    draw(&mut window.cx);
    assert!(
        has_bounds(&mut window.cx, "inspector-diff-note"),
        "the note is shown again once its line is removed"
    );
}

#[gpui::test]
pub(super) async fn a_field_open_in_the_left_column_survives_a_switch_to_unified(
    cx: &mut gpui::TestAppContext,
) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes_in_style(cx, true, DiffViewStyle::Split, tree, &changes).await;
    let lhs = inspector.read_with(&mut window.cx, |inspector, cx| {
        inspector
            .folder
            .view
            .read(cx)
            .editor()
            .read(cx)
            .lhs_editor()
            .expect("the split view has a left column")
            .clone()
    });
    lhs.update_in(&mut window.cx, |editor, window, cx| {
        window.focus(&editor.focus_handle(cx), cx);
    });
    let beta = lhs_position_of_line(&inspector, "gamma", &mut window.cx);
    window
        .cx
        .simulate_mouse_down(beta, gpui::MouseButton::Left, gpui::Modifiers::none());
    window
        .cx
        .simulate_mouse_up(beta, gpui::MouseButton::Left, gpui::Modifiers::none());
    window.cx.run_until_parked();
    window.cx.simulate_keystrokes("cmd-alt-n");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("draft in split");

    let splittable = inspector.read_with(&mut window.cx, |inspector, cx| {
        inspector.folder.view.read(cx).editor().clone()
    });
    splittable.update_in(&mut window.cx, |editor, window, cx| {
        editor.toggle_split(&editor::ToggleSplitDiff, window, cx);
    });
    window.cx.run_until_parked();
    settle(&mut window);
    // The field is back in Unified with its text, still being typed in,
    // below the gamma line it was written for (row 2 of main.rs).
    let field_bounds = assert_bounds(&mut window.cx, "inspector-diff-note-input");
    let gamma = position_of(&inspector, &path("src/main.rs"), 2, 0, &mut window.cx);
    assert!(
        field_bounds.top() >= gamma.y,
        "the reopened field is below gamma: {field_bounds:?} vs {gamma:?}"
    );
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let saved_bounds = assert_bounds(&mut window.cx, "inspector-diff-note");
    assert!(
        saved_bounds.top() >= gamma.y,
        "the saved note stays below gamma: {saved_bounds:?} vs {gamma:?}"
    );
    assert!(
        !has_bounds(&mut window.cx, "inspector-outdated-note-0"),
        "the note is not outdated after saving in Unified"
    );

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    assert!(sent.contains("draft in split"), "{sent}");
    assert!(sent.contains("gamma"), "{sent}");
}

#[gpui::test]
pub(super) async fn the_gutter_plus_outside_a_selection_notes_that_line(
    cx: &mut gpui::TestAppContext,
) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    // Select rows 1-2, then click the + on row 3 ("delta"), outside it.
    drag_to_column(&mut window, &inspector, &main, 1, 2, 2);
    let position = gutter_position_of(&inspector, &main, 3, &mut window.cx);
    hover_gutter_and_click_plus(&mut window, position);
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("delta note");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    assert!(sent.contains("src/main.rs:4"), "{sent}");
    assert!(sent.contains("delta"), "{sent}");
    assert!(sent.contains("delta note"), "{sent}");
    assert!(!sent.contains("2-3"), "{sent}");
}
