use super::diff_notes::*;
use super::*;
use crate::sidebar::tests::TestWindow;

#[gpui::test]

pub(super) async fn a_selected_note_stays_hidden_when_its_end_line_changes(
    cx: &mut gpui::TestAppContext,
) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");

    // Select rows 1-2 (BETA, gamma): the anchor is the end line, gamma.
    drag_to_column(&mut window, &inspector, &main, 1, 2, 2);
    window.cx.simulate_keystrokes("cmd-alt-n");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("selected note");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note");

    // File leaves the diff, then returns with the end line changed (gamma
    // became DELTA) but the start line BETA unchanged at row 1.
    set_changes(
        &mut window,
        &[("/code/app/znotes.md", None, "# Notes\nnew\ntail\n")],
    );
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "a note whose file is gone is not shown"
    );
    set_changes(
        &mut window,
        &[
            (
                "/code/app/src/main.rs",
                Some("alpha\nbeta\ngamma\ndelta\n"),
                "alpha\nBETA\nDELTA\ndelta\n",
            ),
            ("/code/app/znotes.md", None, "# Notes\nnew\ntail\n"),
        ],
    );
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "a selected note whose end line changed is not shown below another line"
    );
    assert_bounds(&mut window.cx, "inspector-send-notes");

    // It still counts and is sent with the text it was written for.
    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    assert!(sent.contains("selected note"), "{sent}");
    assert!(sent.contains("src/main.rs:2-3"), "{sent}");
    assert!(sent.contains("BETA"), "{sent}");
}

#[gpui::test]

pub(super) async fn a_selected_note_from_the_menu_stays_hidden_when_its_end_line_changes(
    cx: &mut gpui::TestAppContext,
) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");

    // Same selection through the context menu: rows 1-2, anchor at gamma.
    drag_to_column(&mut window, &inspector, &main, 1, 2, 2);
    right_click_line(&mut window, &inspector, &main, 1);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add Note");
    click_at(&mut window.cx, "MENU_ITEM-Add Note");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("menu selected note");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note");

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
                "alpha\nBETA\nDELTA\ndelta\n",
            ),
            ("/code/app/znotes.md", None, "# Notes\nnew\ntail\n"),
        ],
    );
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "a selected note whose end line changed is not shown below another line"
    );
    assert_bounds(&mut window.cx, "inspector-send-notes");

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    assert!(sent.contains("menu selected note"), "{sent}");
    assert!(sent.contains("src/main.rs:2-3"), "{sent}");
    assert!(sent.contains("BETA"), "{sent}");
}

#[gpui::test]

pub(super) async fn a_note_comes_back_after_the_working_folder_switches_away_and_back(
    cx: &mut gpui::TestAppContext,
) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "remember me");
    assert_bounds(&mut window.cx, "inspector-diff-note");

    let changes_view = inspector.read_with(&mut window.cx, |inspector, _| {
        inspector.changes_view.clone()
    });
    let switch = |window: &mut TestWindow, directory: PathBuf| {
        let changes = inspector.update(&mut window.cx, |inspector, cx| inspector.read_changes(cx));
        let deleted = inspector.read_with(&window.cx, |inspector, _| {
            inspector.file_tree.deleted_files.clone()
        });
        changes_view.update_in(&mut window.cx, |view, win, cx| {
            view.set_directory(directory, &changes, &deleted, win, cx);
        });
        window.cx.run_until_parked();
        draw(&mut window.cx);
        draw(&mut window.cx);
    };

    // The same files are shown in the new folder: the note must come back
    // below its line instead of keeping its old, gone block id.
    switch(&mut window, PathBuf::from("/code/other"));
    settle(&mut window);
    assert_bounds(&mut window.cx, "inspector-diff-note");
    assert_bounds(&mut window.cx, "inspector-send-notes");

    switch(&mut window, path(""));
    settle(&mut window);
    assert_bounds(&mut window.cx, "inspector-diff-note");
    let note_bounds = assert_bounds(&mut window.cx, "inspector-diff-note");
    let line = position_of(&inspector, &main, 1, 0, &mut window.cx);
    assert!(
        note_bounds.top() >= line.y,
        "the note is below its line again: {note_bounds:?} vs {line:?}"
    );

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    assert!(sent.contains("remember me"), "{sent}");
    assert!(sent.contains("BETA"), "{sent}");
}
