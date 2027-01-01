use super::diff_notes::*;
use super::*;

#[gpui::test]

pub(super) async fn a_saved_note_is_edited_and_the_new_text_is_sent(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "old text");

    hover_note(&mut window);
    assert_bounds(&mut window.cx, "inspector-diff-note-edit-0");
    click_at(&mut window.cx, "inspector-diff-note-edit-0");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "the saved note turns back into the field"
    );
    window.cx.simulate_input(" revised");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note");

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the edited note was sent");
    assert!(sent.contains("old text revised"), "{sent}");
    assert_eq!(
        sent.matches("old text").count(),
        1,
        "the new text is sent once: {sent}"
    );
}

#[gpui::test]

pub(super) async fn cancelling_an_edit_gives_back_the_text_from_before(
    cx: &mut gpui::TestAppContext,
) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "keep this text");

    hover_note(&mut window);
    click_at(&mut window.cx, "inspector-diff-note-edit-0");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input(" changed");
    window.cx.simulate_keystrokes("escape");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note-input"),
        "escape closes the field"
    );
    assert_bounds(&mut window.cx, "inspector-diff-note");

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    assert!(sent.contains("keep this text"), "{sent}");
    assert!(!sent.contains("changed"), "{sent}");
}

#[gpui::test]

pub(super) async fn saving_an_edit_empty_deletes_the_note(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "delete me by emptying");

    hover_note(&mut window);
    click_at(&mut window.cx, "inspector-diff-note-edit-0");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_keystrokes("cmd-a");
    window.cx.simulate_keystrokes("backspace");
    window.cx.run_until_parked();
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);

    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "an emptied note is deleted"
    );
    assert!(
        !has_bounds(&mut window.cx, "inspector-send-notes"),
        "the last note gone takes Send away"
    );
}

#[gpui::test]

pub(super) async fn a_saved_note_is_deleted_at_once(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "delete me");

    hover_note(&mut window);
    click_at(&mut window.cx, "inspector-diff-note-delete-0");
    window.cx.run_until_parked();
    draw(&mut window.cx);

    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "delete removes the note at once"
    );
    assert!(
        !has_bounds(&mut window.cx, "inspector-send-notes"),
        "the last note gone takes Send away"
    );
    assert!(
        diff_editor_is_focused(&inspector, &mut window.cx),
        "after deleting, the diff has the keyboard"
    );
}

#[gpui::test]

pub(super) async fn a_double_click_on_a_note_edits_it(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "double clicked");

    double_click_selector(&mut window, "inspector-diff-note");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input(" twice");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note");

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    assert!(sent.contains("double clicked twice"), "{sent}");
}

#[gpui::test]

pub(super) async fn add_note_at_a_noted_line_opens_that_note(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "already here");

    click_line(&inspector, &main, 1, 0, &mut window.cx);
    window.cx.simulate_keystrokes("cmd-alt-n");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input(" more");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    assert!(sent.contains("already here more"), "{sent}");
    assert_eq!(
        sent.matches("src/main.rs:2").count(),
        1,
        "one note, not a second one: {sent}"
    );
}

#[gpui::test]

pub(super) async fn editing_and_deleting_work_with_the_keyboard_only(
    cx: &mut gpui::TestAppContext,
) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, false, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "keyboard note");
    hover_note(&mut window);
    click_line(&inspector, &main, 1, 0, &mut window.cx);
    let mut opened = false;
    for _ in 0..40 {
        window.cx.simulate_keystrokes("tab");
        window.cx.run_until_parked();
        draw(&mut window.cx);
        let edit_handle = note_handles(&inspector, &mut window.cx).0;
        if window.cx.update(|w, _| edit_handle.is_focused(w)) {
            press_enter_key(&mut window);
        }
        if has_bounds(&mut window.cx, "inspector-diff-note-input") {
            opened = true;
            break;
        }
    }
    assert!(opened, "Edit reached by keyboard and opened with Enter");
    window.cx.simulate_input(" via keyboard");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note");
    assert!(
        diff_editor_is_focused(&inspector, &mut window.cx),
        "saving returns the keyboard to the diff"
    );
    hover_note(&mut window);
    let mut deleted = false;
    for _ in 0..40 {
        window.cx.simulate_keystrokes("tab");
        window.cx.run_until_parked();
        draw(&mut window.cx);
        let delete_handle = note_handles(&inspector, &mut window.cx).1;
        if window.cx.update(|w, _| delete_handle.is_focused(w)) {
            press_enter_key(&mut window);
        }
        if !has_bounds(&mut window.cx, "inspector-diff-note") {
            deleted = true;
            break;
        }
        if has_bounds(&mut window.cx, "inspector-diff-note-input") {
            window.cx.simulate_keystrokes("escape");
            window.cx.run_until_parked();
            draw(&mut window.cx);
        }
    }
    assert!(deleted, "Delete reached by keyboard and pressed with Enter");
    assert!(
        !has_bounds(&mut window.cx, "inspector-send-notes"),
        "the deleted note is not sent"
    );
    assert!(diff_editor_is_focused(&inspector, &mut window.cx));
}

#[gpui::test]
async fn add_note_at_the_second_noted_line_opens_that_note(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 0, "first line note");
    write_note(&mut window, &inspector, &main, 2, "third line note");

    click_line(&inspector, &main, 2, 0, &mut window.cx);
    window.cx.simulate_keystrokes("cmd-alt-n");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input(" more");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the notes were sent");
    assert!(sent.contains("third line note more"), "{sent}");
    assert_eq!(
        sent.matches("src/main.rs:3").count(),
        1,
        "one note on the third line, not a second one: {sent}"
    );
    assert_eq!(
        sent.matches("src/main.rs:1").count(),
        1,
        "the first line's note is still sent once: {sent}"
    );
}

#[gpui::test]
async fn add_note_at_a_line_after_lines_are_added_above_opens_that_note(
    cx: &mut gpui::TestAppContext,
) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "note on BETA");

    // The agent inserts a line above BETA: BETA is now row 2.
    set_changes(
        &mut window,
        &[
            (
                "/code/app/src/main.rs",
                Some("alpha\nbeta\ngamma\ndelta\n"),
                "zero\nalpha\nBETA\ngamma\ndelta\n",
            ),
            ("/code/app/znotes.md", None, "# Notes\nnew\ntail\n"),
        ],
    );
    draw(&mut window.cx);

    click_line(&inspector, &main, 2, 0, &mut window.cx);
    window.cx.simulate_keystrokes("cmd-alt-n");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input(" more");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    assert!(sent.contains("note on BETA more"), "{sent}");
    assert_eq!(
        sent.matches("src/main.rs:2").count(),
        1,
        "one note on BETA, not a second one: {sent}"
    );
}

#[gpui::test]
async fn a_draft_typed_before_its_file_leaves_is_parked_as_outdated(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");

    right_click_line(&mut window, &inspector, &main, 1);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add Note");
    click_at(&mut window.cx, "MENU_ITEM-Add Note");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("typed before it left");

    // The file leaves the diff while the field is open.
    set_changes(
        &mut window,
        &[("/code/app/znotes.md", None, "# Notes\nnew\ntail\n")],
    );
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note-input"),
        "the field is gone with its file"
    );
    assert_bounds(&mut window.cx, "inspector-outdated-note-0");
    assert_bounds(&mut window.cx, "inspector-send-notes");

    // The typed text is kept on the note and still sent.
    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the parked draft was sent");
    assert!(sent.contains("typed before it left"), "{sent}");
    assert!(sent.contains("src/main.rs:2"), "{sent}");
    assert!(sent.contains("BETA"), "{sent}");
}

#[gpui::test]
async fn deleting_an_outdated_note_without_a_diff_editor_keeps_the_keyboard(
    cx: &mut gpui::TestAppContext,
) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "first outdated");
    write_note(&mut window, &inspector, &main, 2, "second outdated");

    // Both files leave the diff: no diff editor is rendered any more.
    set_changes(&mut window, &[]);
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-outdated-note-0");
    assert_bounds(&mut window.cx, "inspector-outdated-note-1");

    click_at(&mut window.cx, "inspector-outdated-note-delete-0");
    window.cx.run_until_parked();
    draw(&mut window.cx);

    let remaining = inspector.read_with(&mut window.cx, |inspector, cx| {
        inspector
            .folder
            .view
            .read(cx)
            .diff_notes
            .notes
            .iter()
            .find(|note| note.text.contains("second"))
            .and_then(|note| note.outdated_delete_handle.clone())
            .expect("the remaining note keeps its Delete handle")
    });
    assert!(
        window.cx.update(|w, _| remaining.is_focused(w)),
        "the keyboard moved to the next remaining Delete button"
    );
}

#[gpui::test]
async fn an_empty_draft_whose_file_leaves_is_dropped_not_sent(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    let notes_file = path("znotes.md");
    write_note(
        &mut window,
        &inspector,
        &notes_file,
        1,
        "saved on the other file",
    );

    right_click_line(&mut window, &inspector, &main, 1);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add Note");
    click_at(&mut window.cx, "MENU_ITEM-Add Note");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");

    // Nothing typed, and both files leave the diff while the field is open.
    set_changes(&mut window, &[]);
    draw(&mut window.cx);
    window.cx.run_until_parked();
    draw(&mut window.cx);

    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note-input"),
        "the field is gone with its file"
    );
    assert_bounds(&mut window.cx, "inspector-outdated-note-0");
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "the saved note is not drawn while its file is gone"
    );
    assert_bounds(&mut window.cx, "inspector-send-notes");
    let count = inspector.read_with(&mut window.cx, |inspector, cx| {
        inspector.folder.view.read(cx).diff_notes.notes.len()
    });
    assert_eq!(
        count, 1,
        "the empty draft is dropped, the saved note on the other file stays"
    );

    // The other file comes back with its line: its note is below its line
    // again, and no longer outdated.
    set_changes(&mut window, &changes);
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, "inspector-outdated-note-0"),
        "the saved note leaves the outdated list when its file returns"
    );
    let note_bounds = assert_bounds(&mut window.cx, "inspector-diff-note");
    let line = position_of(&inspector, &notes_file, 1, 0, &mut window.cx);
    assert!(
        note_bounds.top() >= line.y,
        "the saved note is below its line again: {note_bounds:?} vs {line:?}"
    );
    let count = inspector.read_with(&mut window.cx, |inspector, cx| {
        inspector.folder.view.read(cx).diff_notes.notes.len()
    });
    assert_eq!(count, 1, "only the saved note is kept");
}
