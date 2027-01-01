use super::diff_notes::*;
use super::*;

#[gpui::test]
async fn a_note_whose_line_is_gone_is_listed_as_outdated_and_sent(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "remember me");
    assert_bounds(&mut window.cx, "inspector-diff-note");

    // The noted line changes while the file is gone.
    set_changes(
        &mut window,
        &[("/code/app/znotes.md", None, "# Notes\nnew\ntail\n")],
    );
    assert_bounds(&mut window.cx, "inspector-outdated-note-0");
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

    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "the note is not below a different line"
    );
    assert_bounds(&mut window.cx, "inspector-outdated-note-0");
    assert_bounds(&mut window.cx, "inspector-outdated-notes");
    assert_bounds(&mut window.cx, "inspector-send-notes");

    // It is sent with the text it was written for.
    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    assert!(sent.contains("remember me"), "{sent}");
    assert!(sent.contains("src/main.rs:2"), "{sent}");
    assert!(sent.contains("BETA"), "{sent}");
}

#[gpui::test]
async fn an_outdated_note_can_be_deleted_from_the_list(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "remember me");

    set_changes(
        &mut window,
        &[("/code/app/znotes.md", None, "# Notes\nnew\ntail\n")],
    );
    assert_bounds(&mut window.cx, "inspector-outdated-note-0");

    click_at(&mut window.cx, "inspector-outdated-note-delete-0");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, "inspector-outdated-note-0"),
        "deleted from the list"
    );
    assert!(
        !has_bounds(&mut window.cx, "inspector-send-notes"),
        "with the last note gone, Send goes away"
    );
}

#[gpui::test]
async fn a_note_comes_back_when_its_line_comes_back(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "remember me");

    set_changes(
        &mut window,
        &[("/code/app/znotes.md", None, "# Notes\nnew\ntail\n")],
    );
    assert_bounds(&mut window.cx, "inspector-outdated-note-0");

    // The file comes back with its line: the note leaves the list and is
    // below its line again.
    set_changes(&mut window, &changes);
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, "inspector-outdated-note-0"),
        "the note leaves the outdated list when its line comes back"
    );
    assert_bounds(&mut window.cx, "inspector-diff-note");
    let note_bounds = assert_bounds(&mut window.cx, "inspector-diff-note");
    let line = position_of(&inspector, &main, 1, 0, &mut window.cx);
    assert!(
        note_bounds.top() >= line.y,
        "the note is below its line again: {note_bounds:?} vs {line:?}"
    );
}

#[gpui::test]
async fn many_outdated_notes_stay_in_a_bounded_scrollable_list(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    for row in 0..4 {
        write_note(
            &mut window,
            &inspector,
            &main,
            row,
            &format!("note on row {row}"),
        );
    }
    set_changes(
        &mut window,
        &[("/code/app/znotes.md", None, "# Notes\nnew\ntail\n")],
    );
    draw(&mut window.cx);
    let list = assert_bounds(&mut window.cx, "inspector-outdated-notes-list");
    assert!(
        list.size.height <= gpui::px(160.),
        "the outdated list is bounded: {list:?}"
    );
    let diff = assert_bounds(&mut window.cx, "inspector-changes");
    assert!(
        diff.size.height > gpui::px(0.),
        "the diff still has height: {diff:?}"
    );
    assert_bounds(&mut window.cx, "inspector-outdated-note-0");
}
