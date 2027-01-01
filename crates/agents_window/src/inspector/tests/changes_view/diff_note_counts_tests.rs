use super::diff_notes::*;
use super::*;
use crate::sidebar::tests::TestWindow;
use std::time::Duration;
use ui::SurfaceKind;

/// The header chip and the tree row chip of a file, by its file name.
fn header_chip(file: &str) -> String {
    format!("inspector-note-count-{file}")
}

fn row_chip(file: &str) -> String {
    format!("inspector-tree-note-count-{file}")
}

/// Opens the changed files tree, then settles. The tree takes the
/// panel's side, so the diff narrows but stays; notes are written with
/// the tree hidden where the setup does not show it, and the row counts
/// are read with it shown. Wide enough for the row's counts.
fn show_tree(window: &mut TestWindow, inspector: &gpui::Entity<Inspector>) {
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(2200.), gpui::px(900.)));
    inspector.update(&mut window.cx, |inspector, cx| {
        inspector.file_tree.display.request(cx)
    });
    window.cx.run_until_parked();
    draw(&mut window.cx);
    settle(window);
}

/// The tooltip text painted over the chip, as the user reads it. Hovering
/// only this chip shows only its tooltip, so the text found is this
/// file's: "1 Note" or "2 Notes".
fn painted_tooltip(window: &mut TestWindow, selector: &str) -> String {
    draw(&mut window.cx);
    let bounds = assert_bounds(&mut window.cx, selector);
    window
        .cx
        .simulate_mouse_move(bounds.center(), None, gpui::Modifiers::none());
    window.cx.executor().advance_clock(Duration::from_secs(2));
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let tooltip_selector = SurfaceKind::Tooltip.debug_selector();
    assert!(
        has_bounds(&mut window.cx, tooltip_selector),
        "the chip's tooltip is painted over {selector}"
    );
    let texts = window.cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .flat_map(|node| {
                [
                    node.label().map(str::to_string),
                    node.value().map(str::to_string),
                ]
            })
            .flatten()
            .collect::<Vec<_>>()
    });
    texts
        .iter()
        .filter(|text| text.contains("Note") && !text.starts_with("Send"))
        .cloned()
        .collect::<Vec<_>>()
        .join(" ")
}

#[gpui::test]
async fn a_file_shows_how_many_notes_it_has_in_its_header_and_row(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    let notes = path("znotes.md");
    assert!(
        !has_bounds(&mut window.cx, &header_chip("main.rs")),
        "without notes the header shows nothing"
    );
    assert!(
        !has_bounds(&mut window.cx, &row_chip("main.rs")),
        "without notes the row shows nothing"
    );

    write_note(&mut window, &inspector, &main, 1, "first");
    write_note(&mut window, &inspector, &main, 2, "second");
    write_note(&mut window, &inspector, &notes, 1, "other file 🛠️");
    // Header counts are readable with the tree hidden; the row counts need
    // the tree shown, which hides the diff, so read the header first.
    assert_bounds(&mut window.cx, &header_chip("main.rs"));
    show_tree(&mut window, &inspector);
    assert_bounds(&mut window.cx, &header_chip("main.rs"));
    assert_bounds(&mut window.cx, &row_chip("znotes.md"));
    assert_bounds(&mut window.cx, &header_chip("znotes.md"));
    let tooltip = painted_tooltip(&mut window, &header_chip("main.rs"));
    assert!(
        tooltip.contains("2 Notes"),
        "the header tooltip reads \"2 Notes\": {tooltip:?}"
    );
    let tooltip = painted_tooltip(&mut window, &row_chip("znotes.md"));
    assert!(
        tooltip.contains("1 Note"),
        "the row tooltip reads \"1 Note\": {tooltip:?}"
    );

    // Deleting a note drops its count at once.
    click_at(&mut window.cx, "inspector-diff-note-delete-0");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let tooltip = painted_tooltip(&mut window, &header_chip("main.rs"));
    assert!(
        tooltip.contains("1 Note"),
        "the tooltip follows at once: {tooltip:?}"
    );

    // Sending clears every count at once, header and row.
    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, &header_chip("main.rs")),
        "sent notes leave no count in the header"
    );
    assert!(
        !has_bounds(&mut window.cx, &row_chip("znotes.md")),
        "sent notes leave no count in the row"
    );
    assert!(
        !has_bounds(&mut window.cx, &header_chip("znotes.md")),
        "sent notes leave no count in the other header"
    );
}

#[gpui::test]
async fn a_still_open_field_does_not_count_until_it_is_saved(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");

    right_click_line(&mut window, &inspector, &main, 1);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add Note");
    click_at(&mut window.cx, "MENU_ITEM-Add Note");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("not saved yet");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, &header_chip("main.rs")),
        "an open field is not counted in the header"
    );

    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, &header_chip("main.rs"));
}

#[gpui::test]
async fn the_count_stays_on_a_folded_file_and_its_click_shows_the_first_note(
    cx: &mut gpui::TestAppContext,
) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 2, "on gamma");
    assert_bounds(&mut window.cx, &header_chip("main.rs"));

    // Fold the file: the count stays in its header, the note is hidden.
    let notes_id = buffer_id_for_file(&inspector, &main, &mut window.cx);
    let rhs = rhs_editor(&inspector, &mut window.cx);
    rhs.update(&mut window.cx, |rhs, cx| rhs.fold_buffer(notes_id, cx));
    draw(&mut window.cx);
    assert!(
        rhs.read_with(&window.cx, |rhs, cx| rhs.is_buffer_folded(notes_id, cx)),
        "the file is folded"
    );
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "the folded file hides its note"
    );
    assert_bounds(&mut window.cx, &header_chip("main.rs"));

    // A click on the count unfolds the file and goes to the note.
    click_at(&mut window.cx, &header_chip("main.rs"));
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert!(
        !rhs.read_with(&window.cx, |rhs, cx| rhs.is_buffer_folded(notes_id, cx)),
        "the click unfolds the file"
    );
    assert_bounds(&mut window.cx, "inspector-diff-note");
}

#[gpui::test]
async fn a_click_on_the_count_scrolls_to_the_first_note(cx: &mut gpui::TestAppContext) {
    let mut old_main = String::new();
    let mut new_main = String::new();
    for row in 0..80 {
        old_main.push_str(&format!("alpha {row}\nbeta {row}\ngamma {row}\n"));
        new_main.push_str(&format!("alpha {row}\nBETA {row}\ngamma {row}\n"));
    }
    let tree = serde_json::json!({
        "src": {"main.rs": new_main},
        "znotes.md": "# Notes\nnew\ntail\n",
    });
    let old_main_ref: &str = &old_main;
    let new_main_ref: &str = &new_main;
    let changes = vec![
        ("/code/app/src/main.rs", Some(old_main_ref), new_main_ref),
        ("/code/app/znotes.md", None, "# Notes\nnew\ntail\n"),
    ];
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;

    let main = path("src/main.rs");
    // Two notes on visible lines: the first note in the diff is the one
    // on the earlier line. Scrolling the diff itself is done below
    // through the editor, so the notes only need to be writable here.
    write_note(&mut window, &inspector, &main, 1, "first note");
    write_note(&mut window, &inspector, &main, 3, "later note");
    assert_bounds(&mut window.cx, &header_chip("main.rs"));

    // Scroll away from the first note, to the bottom of the file.
    let rhs = rhs_editor(&inspector, &mut window.cx);
    rhs.update_in(&mut window.cx, |rhs, window, cx| {
        rhs.set_scroll_position(gpui::point(0., 70.), window, cx);
    });
    window.cx.run_until_parked();
    draw(&mut window.cx);

    click_at(&mut window.cx, &header_chip("main.rs"));
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let editor = inspector.read_with(&window.cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().clone()
    });
    let scroll_top = scroll_y(&editor, &mut window.cx);
    let header_row =
        header_row_for_file(&inspector, &main, &mut window.cx).expect("the file has a header");
    assert!(
        (scroll_top - f64::from(header_row + 4)).abs() <= 1.0,
        "the first note's line (row {}) is at the top, scroll is {scroll_top}",
        header_row + 4
    );
    assert_bounds(&mut window.cx, "inspector-diff-note");

    // The row chip goes there too. The tree is shown beside the diff, so
    // scroll away with the tree still up, then click the row chip itself.
    show_tree(&mut window, &inspector);
    // The tree folds single-folder chains: src is folded into one row, so
    // unfold it to reach main.rs's row.
    click_at(&mut window.cx, "inspector-tree-src");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, &row_chip("main.rs"));
    let center = assert_bounds(&mut window.cx, "inspector-changes").center();
    scroll_wheel(&mut window.cx, center, 0., -500.);
    draw(&mut window.cx);
    click_at(&mut window.cx, &row_chip_for(&main));
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let scroll_top = scroll_y(&editor, &mut window.cx);
    assert!(
        (scroll_top - f64::from(header_row + 4)).abs() <= 1.0,
        "the row chip also goes to the first note, scroll is {scroll_top}"
    );
}

fn row_chip_for(file: &Path) -> String {
    row_chip(file.file_name().unwrap().to_str().unwrap())
}

#[gpui::test]
async fn an_outdated_note_still_counts_for_its_file(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "remember me");
    assert_bounds(&mut window.cx, &header_chip("main.rs"));

    // The noted line changes while the file is gone: the note is outdated
    // and listed above the diff, but its file still shows the count.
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
    assert_bounds(&mut window.cx, &header_chip("main.rs"));
    let tooltip = painted_tooltip(&mut window, &header_chip("main.rs"));
    assert!(
        tooltip.contains("1 Note"),
        "the outdated tooltip reads \"1 Note\": {tooltip:?}"
    );
}

#[gpui::test]
async fn a_renamed_file_keeps_its_notes_under_its_new_name(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "before the rename");
    assert_bounds(&mut window.cx, &header_chip("main.rs"));

    // The file is renamed: its note now belongs to the new name.
    let renamed = changed_file(
        "src/app.rs",
        Some("alpha\nbeta\ngamma\ndelta\n"),
        "alpha\nBETA\ngamma\ndelta\n",
    );
    let mut renamed = renamed;
    renamed.renamed_from = Some(main.clone());
    let notes = changed_file("znotes.md", None, "# Notes\nnew\ntail\n");
    set_inspector_changes(&inspector, vec![renamed, notes], &mut window.cx);
    draw(&mut window.cx);

    assert_bounds(&mut window.cx, &header_chip("app.rs"));
    let tooltip = painted_tooltip(&mut window, &header_chip("app.rs"));
    assert!(
        tooltip.contains("1 Note"),
        "the renamed tooltip reads \"1 Note\": {tooltip:?}"
    );
}

#[gpui::test]
async fn notes_of_another_session_do_not_count(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, false, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "only this session");
    assert_bounds(&mut window.cx, &header_chip("main.rs"));

    let _second = window.add(ROOT, "two");
    settle(&mut window);
    window.click("browse-session-files");
    settle(&mut window);
    let second_view = window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the second session is active")
            .view
            .clone()
    });
    let second_thread = window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the second session is active")
            .thread
            .clone()
    });
    second_thread.update(&mut window.cx, |thread, cx| {
        thread.set_changed_texts(&changes, cx);
    });
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let second_review_open =
        second_view.read_with(&window.cx, |view, _| view.review_panel().is_some());
    assert!(second_review_open, "the second session shows its changes");
    assert!(
        !has_bounds(&mut window.cx, &header_chip("main.rs")),
        "another session's header has no count for this file"
    );
    assert!(
        !has_bounds(&mut window.cx, &row_chip("main.rs")),
        "another session's row has no count for this file"
    );
}
