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
    let mut window = TestWindow::new(cx);
    window.cx.update(|_, cx| {
        let mut settings = editor::EditorSettings::get_global(cx).clone();
        settings.diff_view_style = DiffViewStyle::Unified;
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

fn settle(window: &mut TestWindow) {
    window
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(400));
    window.draw();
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

    assert!(
        !has_bounds(&mut window.cx, "inspector-send-notes"),
        "handed over, so the notes are gone"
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
