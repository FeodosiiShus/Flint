use super::*;
use crate::sidebar::tests::TestWindow;
use crate::thread_view::ThreadView;
async fn open_diff_with_notes(
    cx: &mut gpui::TestAppContext,
    idle: bool,
    tree: serde_json::Value,
    changes: &[(&str, Option<&str>, &str)],
) -> (
    TestWindow,
    gpui::Entity<Inspector>,
    gpui::Entity<ThreadView>,
    crate::thread_store::ThreadId,
) {
    open_diff_with_notes_in_style(cx, idle, DiffViewStyle::Unified, tree, changes).await
}
async fn open_diff_with_notes_in_style(
    cx: &mut gpui::TestAppContext,
    idle: bool,
    style: DiffViewStyle,
    tree: serde_json::Value,
    changes: &[(&str, Option<&str>, &str)],
) -> (
    TestWindow,
    gpui::Entity<Inspector>,
    gpui::Entity<ThreadView>,
    crate::thread_store::ThreadId,
) {
    let mut window = TestWindow::new(cx);
    window.cx.update(|_, cx| {
        let mut settings = editor::EditorSettings::get_global(cx).clone();
        settings.diff_view_style = style;
        settings.minimum_split_diff_width = 1.;
        editor::EditorSettings::override_global(settings, cx);
    });
    let app_state = window.app_state.clone();
    let fs = app_state.fs.clone();
    window
        .cx
        .update(|_, cx| workspace::AppState::set_global(app_state, cx));
    fs.as_fake().insert_tree(ROOT, tree).await;
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(1900.), gpui::px(900.)));
    let first = window.add(ROOT, "one");
    window
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(400));
    window.draw();
    window.click("browse-session-files");
    window
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(400));
    window.draw();
    let view = window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the session is active")
            .view
            .clone()
    });
    if idle {
        // Ending the turn re-reads the disk, so do it before the diff is set.
        window.finish_turn(0);
        window
            .cx
            .executor()
            .advance_clock(std::time::Duration::from_secs(1));
        window.draw();
    }
    let inspector = view
        .read_with(&window.cx, |view, _| view.review_panel().cloned())
        .expect("the review is open");
    let thread = window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the session is active")
            .thread
            .clone()
    });
    thread.update(&mut window.cx, |thread, cx| {
        thread.set_changed_texts(changes, cx);
    });
    window.cx.run_until_parked();
    draw(&mut window.cx);
    draw(&mut window.cx);
    (window, inspector, view, first)
}
fn two_file_diff() -> (
    serde_json::Value,
    Vec<(&'static str, Option<&'static str>, &'static str)>,
) {
    (
        serde_json::json!({
            "src": {"main.rs": "alpha\nBETA\ngamma\ndelta\n"},
            "znotes.md": "# Notes\nnew\ntail\n",
        }),
        vec![
            (
                "/code/app/src/main.rs",
                Some("alpha\nbeta\ngamma\ndelta\n"),
                "alpha\nBETA\ngamma\ndelta\n",
            ),
            ("/code/app/znotes.md", None, "# Notes\nnew\ntail\n"),
        ],
    )
}
fn diff_message_text(view: &gpui::Entity<ThreadView>, cx: &mut gpui::VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.composer().read(cx).text(cx))
}
fn sent_prompt_texts(window: &TestWindow) -> Vec<String> {
    window
        .launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| {
            message.get("method").and_then(serde_json::Value::as_str) == Some("session/prompt")
        })
        .filter_map(|message| {
            message
                .get("params")?
                .get("prompt")?
                .as_array()?
                .first()?
                .get("text")?
                .as_str()
                .map(str::to_string)
        })
        .collect()
}
fn right_click_line(
    window: &mut TestWindow,
    inspector: &gpui::Entity<Inspector>,
    file: &Path,
    row: u32,
) {
    let position = position_of(inspector, file, row, 1, &mut window.cx);
    draw(&mut window.cx);
    window
        .cx
        .simulate_mouse_down(position, gpui::MouseButton::Right, gpui::Modifiers::none());
    window
        .cx
        .simulate_mouse_up(position, gpui::MouseButton::Right, gpui::Modifiers::none());
    draw(&mut window.cx);
}
fn write_note(
    window: &mut TestWindow,
    inspector: &gpui::Entity<Inspector>,
    file: &Path,
    row: u32,
    note: &str,
) {
    right_click_line(window, inspector, file, row);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add Note");
    click_at(&mut window.cx, "MENU_ITEM-Add Note");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input(note);
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
}
fn drag_to_column(
    window: &mut TestWindow,
    inspector: &gpui::Entity<Inspector>,
    file: &Path,
    from_row: u32,
    to_row: u32,
    column: u32,
) {
    draw(&mut window.cx);
    let start = position_of(inspector, file, from_row, 0, &mut window.cx);
    let end = position_of(inspector, file, to_row, column, &mut window.cx);
    window
        .cx
        .simulate_mouse_down(start, gpui::MouseButton::Left, gpui::Modifiers::none());
    window
        .cx
        .simulate_mouse_move(end, Some(gpui::MouseButton::Left), gpui::Modifiers::none());
    window
        .cx
        .simulate_mouse_up(end, gpui::MouseButton::Left, gpui::Modifiers::none());
    window.cx.run_until_parked();
    draw(&mut window.cx);
}
fn settle(window: &mut TestWindow) {
    window
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(400));
    window.draw();
}
fn diff_editor_is_focused(
    inspector: &gpui::Entity<Inspector>,
    cx: &mut gpui::VisualTestContext,
) -> bool {
    let focus = inspector.read_with(cx, |inspector, cx| {
        inspector
            .changes_view
            .read(cx)
            .editor()
            .read(cx)
            .focus_handle(cx)
    });
    cx.update(|window, _| focus.is_focused(window))
}
fn thread_of(window: &TestWindow) -> gpui::Entity<crate::thread::AgentThread> {
    window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the session is active")
            .thread
            .clone()
    })
}
fn set_changes(window: &mut TestWindow, changes: &[(&str, Option<&str>, &str)]) {
    let thread = thread_of(window);
    thread.update(&mut window.cx, |thread, cx| {
        thread.set_changed_texts(changes, cx);
    });
    window.cx.run_until_parked();
    draw(&mut window.cx);
    draw(&mut window.cx);
}
#[gpui::test]
async fn notes_on_two_files_are_sent_together_in_diff_order(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    click_at(&mut window.cx, "thread-composer");
    window.cx.simulate_input("draft");
    window.cx.run_until_parked();
    let main = path("src/main.rs");
    let notes = path("znotes.md");
    // The second file's note is written first: the message follows the diff, not the writing.
    write_note(&mut window, &inspector, &notes, 1, "исправь это 🛠️");
    assert_bounds(&mut window.cx, "inspector-send-notes");
    assert_bounds(&mut window.cx, "inspector-diff-note");
    write_note(&mut window, &inspector, &main, 1, "why BETA?");
    assert_bounds(&mut window.cx, "inspector-send-notes");
    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the notes were sent as one message");
    let main_place = sent.find("src/main.rs:2").expect("the main place");
    let main_text = sent.find("BETA").expect("the main line");
    let main_note = sent.find("why BETA?").expect("the main note");
    let notes_place = sent.find("znotes.md:2").expect("the notes place");
    let notes_text = sent.find("new").expect("the notes line");
    let notes_note = sent
        .find("исправь это 🛠️")
        .expect("the Cyrillic note with an emoji");
    assert!(
        main_place < main_text
            && main_text < main_note
            && main_note < notes_place
            && notes_place < notes_text
            && notes_text < notes_note,
        "{sent}"
    );
    assert_eq!(prompts.len(), 2, "one message with all notes: {prompts:?}");
    assert!(
        !has_bounds(&mut window.cx, "inspector-send-notes"),
        "sent notes cannot be sent twice"
    );
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "sent notes disappear"
    );
    assert_eq!(
        diff_message_text(&view, &mut window.cx),
        "draft",
        "the text in the message field is untouched"
    );
}
#[gpui::test]
async fn notes_sent_while_the_agent_works_wait_in_the_queue(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, false, tree, &changes).await;
    // The silent agent never answered the opening turn, so it is still working.
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "queue this");
    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, "inspector-send-notes"),
        "handed over, so the notes are gone"
    );
    let queued = window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the session is active")
            .thread
            .read_with(&window.cx, |thread, _| {
                thread
                    .queue()
                    .iter()
                    .map(|queued| queued.message.text.to_string())
                    .collect::<Vec<_>>()
            })
    });
    assert_eq!(queued.len(), 1, "the notes wait in the queue: {queued:?}");
    assert!(
        queued
            .first()
            .is_some_and(|text| text.contains("queue this"))
    );
    assert_bounds(&mut window.cx, "thread-queue-item-0");
    assert_eq!(
        sent_prompt_texts(&window),
        vec!["one".to_string()],
        "the agent has not got the notes yet"
    );
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the queued notes reach the agent");
    assert!(sent.contains("src/main.rs:2"), "{sent}");
    assert!(sent.contains("BETA"), "{sent}");
    assert!(sent.contains("queue this"), "{sent}");
    assert!(
        !has_bounds(&mut window.cx, "thread-queue-item-0"),
        "the queue is empty once the agent has the notes"
    );
}
#[gpui::test]
async fn a_cancelled_note_is_not_kept_and_notes_stay_with_their_session(
    cx: &mut gpui::TestAppContext,
) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, first) =
        open_diff_with_notes(cx, false, tree, &changes).await;
    let main = path("src/main.rs");
    right_click_line(&mut window, &inspector, &main, 1);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add Note");
    click_at(&mut window.cx, "MENU_ITEM-Add Note");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("throw this away");
    window.cx.simulate_keystrokes("escape");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note-input"),
        "escape cancels the note"
    );
    assert!(
        diff_editor_is_focused(&inspector, &mut window.cx),
        "after cancelling, the diff has the keyboard again"
    );
    assert!(
        !has_bounds(&mut window.cx, "inspector-send-notes"),
        "a cancelled note is not kept"
    );
    write_note(&mut window, &inspector, &main, 1, "only this session");
    assert_bounds(&mut window.cx, "inspector-send-notes");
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
        !has_bounds(&mut window.cx, "inspector-send-notes"),
        "another session never shows the note"
    );
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "another session never shows the note"
    );
    window.click(&format!("agent-session-row-{first}"));
    settle(&mut window);
    assert_bounds(&mut window.cx, "inspector-send-notes");
    assert_bounds(&mut window.cx, "inspector-diff-note");
}
#[gpui::test]
async fn the_add_note_action_writes_a_note_at_the_cursor(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    click_line(&inspector, &main, 1, 0, &mut window.cx);
    window.cx.simulate_keystrokes("cmd-alt-n");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("at cursor");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-send-notes");
    assert_bounds(&mut window.cx, "inspector-diff-note");
    assert!(
        diff_editor_is_focused(&inspector, &mut window.cx),
        "after saving, the diff has the keyboard again"
    );
    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    assert!(sent.contains("src/main.rs:2"), "{sent}");
    assert!(sent.contains("BETA"), "{sent}");
    assert!(sent.contains("at cursor"), "{sent}");
}
#[gpui::test]
async fn a_note_saved_with_a_selection_and_empty_note_ignored(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    // An empty note is not saved.
    drag_lines(&inspector, &main, 1, &main, 3, &mut window.cx);
    right_click_line(&mut window, &inspector, &main, 1);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add Note");
    click_at(&mut window.cx, "MENU_ITEM-Add Note");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, "inspector-send-notes"),
        "an empty note is not kept"
    );
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "an empty note is not kept"
    );
    // The selection may be gone after the first menu, so select again.
    drag_lines(&inspector, &main, 1, &main, 3, &mut window.cx);
    right_click_line(&mut window, &inspector, &main, 1);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add Note");
    click_at(&mut window.cx, "MENU_ITEM-Add Note");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("selected");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-send-notes");
    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    let place = sent.find("src/main.rs:2-3").expect("the selected place");
    let beta = sent.find("BETA").expect("the first selected line");
    let gamma = sent.find("gamma").expect("the second selected line");
    let note = sent.find("selected").expect("the note");
    assert!(place < beta && beta < gamma && gamma < note, "{sent}");
}
#[gpui::test]
async fn a_note_stays_under_its_line_when_lines_are_added_above(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 2, "note on gamma");
    let thread = window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the session is active")
            .thread
            .clone()
    });
    thread.update(&mut window.cx, |thread, cx| {
        thread.set_changed_texts(
            &[
                (
                    "/code/app/src/main.rs",
                    Some("alpha\nbeta\ngamma\ndelta\n"),
                    "zero\nalpha\nBETA\ngamma\ndelta\n",
                ),
                ("/code/app/znotes.md", None, "# Notes\nnew\ntail\n"),
            ],
            cx,
        );
    });
    window.cx.run_until_parked();
    draw(&mut window.cx);
    draw(&mut window.cx);
    let note_bounds = assert_bounds(&mut window.cx, "inspector-diff-note");
    let gamma = position_of(&inspector, &main, 3, 0, &mut window.cx);
    assert!(
        note_bounds.top() >= gamma.y,
        "the note is below gamma: {note_bounds:?} vs {gamma:?}"
    );

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    // The place and text are kept from when the note was written.
    let place = sent.find("src/main.rs:3").expect("the place as written");
    let gamma_text = sent.find("gamma").expect("the line as written");
    let note = sent.find("note on gamma").expect("the note");
    assert!(place < gamma_text && gamma_text < note, "{sent}");
}

#[gpui::test]
async fn the_left_column_in_split_offers_no_note(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes_in_style(cx, true, DiffViewStyle::Split, tree, &changes).await;

    // The old version's cursor offers no note either: ⌘⌥N opens nothing there.
    let lhs = inspector.read_with(&mut window.cx, |inspector, cx| {
        inspector
            .changes_view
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
    window.cx.simulate_keystrokes("cmd-alt-n");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note-input"),
        "⌘⌥N opens no note field in the left column"
    );

    let position = lhs_position_of_line(&inspector, "beta", &mut window.cx);
    draw(&mut window.cx);
    window
        .cx
        .simulate_mouse_down(position, gpui::MouseButton::Right, gpui::Modifiers::none());
    window
        .cx
        .simulate_mouse_up(position, gpui::MouseButton::Right, gpui::Modifiers::none());
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add to Message");
    assert!(
        !has_bounds(&mut window.cx, "MENU_ITEM-Add Note"),
        "the left column has no Add Note"
    );
}

#[gpui::test]
async fn a_note_survives_switching_between_split_and_unified(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes_in_style(cx, true, DiffViewStyle::Split, tree, &changes).await;
    let rhs = inspector.read_with(&mut window.cx, |inspector, cx| {
        inspector
            .changes_view
            .read(cx)
            .editor()
            .read(cx)
            .rhs_editor()
            .clone()
    });
    rhs.update_in(&mut window.cx, |editor, window, cx| {
        window.focus(&editor.focus_handle(cx), cx);
    });
    window.cx.simulate_keystrokes("down");
    window.cx.run_until_parked();
    window.cx.simulate_keystrokes("cmd-alt-n");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("split note");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-send-notes");
    assert_bounds(&mut window.cx, "inspector-diff-note");

    let splittable = inspector.read_with(&mut window.cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().clone()
    });
    splittable.update_in(&mut window.cx, |editor, window, cx| {
        editor.toggle_split(&editor::ToggleSplitDiff, window, cx);
    });
    window.cx.run_until_parked();
    settle(&mut window);
    assert_bounds(&mut window.cx, "inspector-send-notes");
    assert_bounds(&mut window.cx, "inspector-diff-note");

    splittable.update_in(&mut window.cx, |editor, window, cx| {
        editor.toggle_split(&editor::ToggleSplitDiff, window, cx);
    });
    window.cx.run_until_parked();
    settle(&mut window);
    assert_bounds(&mut window.cx, "inspector-send-notes");
    assert_bounds(&mut window.cx, "inspector-diff-note");

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the note was sent");
    assert!(sent.contains("src/main.rs:2"), "{sent}");
    assert!(sent.contains("BETA"), "{sent}");
    assert!(sent.contains("split note"), "{sent}");
    assert!(
        !sent.contains("(old version)"),
        "a note on the new line is not marked old: {sent}"
    );
}

#[gpui::test]
async fn sending_notes_keeps_the_draft_picture_with_the_draft(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(
        &mut window,
        &inspector,
        &main,
        1,
        "notes with a draft picture",
    );

    let thread = window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the session is active")
            .thread
            .clone()
    });
    thread.update(&mut window.cx, |thread, _cx| {
        thread.accepts_images = true;
        thread.attach_images(vec![std::sync::Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            b"draft pixels".to_vec(),
        ))]);
    });

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);

    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the notes were sent");
    assert!(sent.contains("notes with a draft picture"), "{sent}");

    // The image is still the draft's: sending it next carries it along.
    click_at(&mut window.cx, "thread-composer");
    window.cx.simulate_input("with picture");
    press_enter_key(&mut window);
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let with_picture = prompts.last().expect("the draft was sent");
    assert!(with_picture.contains("with picture"), "{with_picture}");
    let image_blocks = window
        .launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| {
            message.get("method").and_then(serde_json::Value::as_str) == Some("session/prompt")
        })
        .filter_map(|message| message.get("params").and_then(|p| p.get("prompt")))
        .filter_map(|prompt| prompt.as_array())
        .map(|blocks| blocks.len())
        .collect::<Vec<_>>();
    assert_eq!(
        image_blocks,
        vec![1, 1, 2],
        "opening prompt, notes without the picture, then the draft with it: {image_blocks:?}"
    );
}

#[gpui::test]
async fn sending_notes_with_a_field_open_sends_its_text_too(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "first note");

    right_click_line(&mut window, &inspector, &main, 2);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add Note");
    click_at(&mut window.cx, "MENU_ITEM-Add Note");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("unsaved second note");

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note-input"),
        "the open field is gone after sending"
    );
    assert!(
        !has_bounds(&mut window.cx, "inspector-send-notes"),
        "both notes were handed over"
    );

    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("the notes were sent");
    assert!(sent.contains("first note"), "{sent}");
    assert!(
        sent.contains("unsaved second note"),
        "Send while a field with text is open sends that text as a note too: {sent}"
    );
    assert!(sent.contains("src/main.rs:3"), "{sent}");
    assert!(sent.contains("gamma"), "{sent}");
}

#[gpui::test]
async fn add_note_at_another_line_saves_the_open_field_first(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");

    right_click_line(&mut window, &inspector, &main, 1);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add Note");
    click_at(&mut window.cx, "MENU_ITEM-Add Note");
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    window.cx.simulate_input("keep me");

    // Add Note at another line while the field has text: the text is saved
    // as a note of its line first, and a new field opens at the clicked line.
    right_click_line(&mut window, &inspector, &main, 2);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add Note");
    click_at(&mut window.cx, "MENU_ITEM-Add Note");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note-input");
    assert_bounds(&mut window.cx, "inspector-diff-note");
    assert_bounds(&mut window.cx, "inspector-send-notes");

    window.cx.simulate_input("second note");
    window.cx.simulate_keystrokes("cmd-enter");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-diff-note");

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    window.finish_turn(0);
    let prompts = sent_prompt_texts(&window);
    let sent = prompts.last().expect("both notes were sent");
    assert!(sent.contains("keep me"), "{sent}");
    assert!(sent.contains("src/main.rs:2"), "{sent}");
    assert!(sent.contains("BETA"), "{sent}");
    assert!(sent.contains("second note"), "{sent}");
    assert!(sent.contains("src/main.rs:3"), "{sent}");
    assert!(sent.contains("gamma"), "{sent}");
}

#[gpui::test]
async fn notes_stay_when_the_session_cannot_take_a_message(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "keep this note");
    let prompts_before = sent_prompt_texts(&window).len();

    let thread = thread_of(&window);
    thread.update(&mut window.cx, |thread, _cx| {
        thread.status = crate::thread::ThreadStatus::Failed("stopped".into());
    });
    window.cx.run_until_parked();
    draw(&mut window.cx);

    click_at(&mut window.cx, "inspector-send-notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);

    assert_bounds(&mut window.cx, "inspector-send-notes");
    assert_bounds(&mut window.cx, "inspector-diff-note");
    let notice = thread.read_with(&window.cx, |thread, _| {
        thread.shown_entries().iter().any(|entry| {
            matches!(entry, crate::thread::ThreadEntry::Notice { text, .. }
                    if text.contains("were not sent"))
        })
    });
    assert!(notice, "the user sees why the notes were not sent");
    assert_eq!(
        sent_prompt_texts(&window).len(),
        prompts_before,
        "nothing was sent"
    );
}

#[gpui::test]
async fn a_note_stays_hidden_when_its_line_changes_while_the_file_is_gone(
    cx: &mut gpui::TestAppContext,
) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "remember me");
    assert_bounds(&mut window.cx, "inspector-diff-note");

    set_changes(
        &mut window,
        &[("/code/app/znotes.md", None, "# Notes\nnew\ntail\n")],
    );
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "a note whose file is gone is not shown"
    );

    // The file comes back, but the noted line changed while it was gone:
    // the note must not appear below a different line.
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
        "the note is not shown below another line"
    );
    assert_bounds(&mut window.cx, "inspector-send-notes");

    // It still counts and is sent with the text it was written for.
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
async fn a_note_is_shown_again_when_its_file_comes_back(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, true, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "remember me");
    assert_bounds(&mut window.cx, "inspector-diff-note");

    // The file leaves the diff: the note is not shown below another line,
    // but it still counts.
    set_changes(
        &mut window,
        &[("/code/app/znotes.md", None, "# Notes\nnew\ntail\n")],
    );
    assert!(
        !has_bounds(&mut window.cx, "inspector-diff-note"),
        "a note whose file is gone is not shown"
    );
    assert_bounds(&mut window.cx, "inspector-send-notes");

    // The file comes back with its line: the note is shown under its line again.
    set_changes(&mut window, &changes);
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
    assert!(sent.contains("src/main.rs:2"), "{sent}");
    assert!(sent.contains("BETA"), "{sent}");
}

#[gpui::test]
async fn a_selected_note_stays_hidden_when_its_end_line_changes(cx: &mut gpui::TestAppContext) {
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
async fn a_selected_note_from_the_menu_stays_hidden_when_its_end_line_changes(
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
async fn a_note_comes_back_after_the_working_folder_switches_away_and_back(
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

fn double_click_selector(window: &mut TestWindow, selector: &str) {
    draw(&mut window.cx);
    let position = assert_bounds(&mut window.cx, selector).center();
    for click_count in [1, 2] {
        window.cx.simulate_event(gpui::MouseDownEvent {
            position,
            button: gpui::MouseButton::Left,
            modifiers: gpui::Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        window.cx.simulate_event(gpui::MouseUpEvent {
            position,
            button: gpui::MouseButton::Left,
            modifiers: gpui::Modifiers::none(),
            click_count,
        });
        draw(&mut window.cx);
    }
    window.cx.run_until_parked();
    draw(&mut window.cx);
}
fn press_enter_key(window: &mut TestWindow) {
    window.cx.simulate_keystrokes("enter");
    window.cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").expect("enter"),
    });
    window.cx.run_until_parked();
    draw(&mut window.cx);
}

fn hover_note(window: &mut TestWindow) {
    draw(&mut window.cx);
    let note = assert_bounds(&mut window.cx, "inspector-diff-note");
    window
        .cx
        .simulate_mouse_move(note.center(), None, gpui::Modifiers::none());
    window.cx.run_until_parked();
    draw(&mut window.cx);
}

#[gpui::test]
async fn a_saved_note_is_edited_and_the_new_text_is_sent(cx: &mut gpui::TestAppContext) {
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
async fn cancelling_an_edit_gives_back_the_text_from_before(cx: &mut gpui::TestAppContext) {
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
async fn saving_an_edit_empty_deletes_the_note(cx: &mut gpui::TestAppContext) {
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
async fn a_saved_note_is_deleted_at_once(cx: &mut gpui::TestAppContext) {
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
async fn a_double_click_on_a_note_edits_it(cx: &mut gpui::TestAppContext) {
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
async fn add_note_at_a_noted_line_opens_that_note(cx: &mut gpui::TestAppContext) {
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
async fn editing_and_deleting_work_with_the_keyboard_only(cx: &mut gpui::TestAppContext) {
    let (tree, changes) = two_file_diff();
    let (mut window, inspector, _view, _first) =
        open_diff_with_notes(cx, false, tree, &changes).await;
    let main = path("src/main.rs");
    write_note(&mut window, &inspector, &main, 1, "keyboard note");
    let (edit_handle, delete_handle) = inspector.read_with(&mut window.cx, |i, cx| {
        let n = i
            .changes_view
            .read(cx)
            .diff_notes
            .notes
            .first()
            .expect("a note");
        (
            n.edit_handle.clone().expect("Edit"),
            n.delete_handle.clone().expect("Delete"),
        )
    });
    hover_note(&mut window);
    click_line(&inspector, &main, 1, 0, &mut window.cx);
    let mut opened = false;
    for _ in 0..40 {
        window.cx.simulate_keystrokes("tab");
        window.cx.run_until_parked();
        draw(&mut window.cx);
        eprintln!(
            "KB11 focused={:?} edit={:?} del={:?}",
            window.cx.update(|w, cx| w.focused(cx)),
            edit_handle,
            delete_handle
        );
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
