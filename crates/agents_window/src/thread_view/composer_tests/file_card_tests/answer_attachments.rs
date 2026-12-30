//! Files and pictures in the answer to a question card, attached as in the message field.

use super::*;
use crate::tests::window::{self, add_session, click_painted, draw as draw_window};

/// An agent that answers every message with the question of `properties`.
fn asking_agent(properties: Value) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.ask(
                "ask-1",
                "elicitation/create",
                json!({"mode": "form", "sessionId": "session-1", "message": "Tell me",
                    "requestedSchema": {"type": "object", "properties": properties.clone()}}),
            ),
            _ => {}
        }
    }))
}

fn asked<'a>(
    properties: Value,
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> (Arc<FakeLauncher>, &'a mut VisualTestContext) {
    let launcher = asking_agent(properties);
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    (launcher, cx)
}

fn answers(launcher: &FakeLauncher) -> Vec<Value> {
    launcher
        .agent()
        .received
        .lock()
        .iter()
        .filter(|message| message["id"] == "ask-1")
        .map(|message| message["result"]["content"].clone())
        .collect()
}

fn text_and_choice() -> Value {
    json!({
        "note": {"type": "string", "title": "Note"},
        "db": {"type": "string", "title": "Database", "enum": ["pg", "sqlite"]},
        "db__other": {"type": "string", "title": "Database (Other)"},
    })
}

fn copied(paths: &[&str]) -> gpui::ClipboardItem {
    gpui::ClipboardItem {
        entries: vec![gpui::ClipboardEntry::ExternalPaths(gpui::ExternalPaths(
            paths.iter().map(PathBuf::from).collect(),
        ))],
    }
}

fn drop_on(selector: &str, path: &str, cx: &mut VisualTestContext) {
    draw(cx);
    let position = assert_bounds(cx, selector).origin + gpui::point(px(20.), px(10.));
    cx.simulate_event(gpui::FileDropEvent::Entered {
        position,
        paths: gpui::ExternalPaths(vec![PathBuf::from(path)].into()),
    });
    draw(cx);
    cx.simulate_event(gpui::FileDropEvent::Submit { position });
    cx.run_until_parked();
}

async fn outside(app_state: &Arc<AppState>) {
    for name in ["notes.txt", "log.zip"] {
        write(app_state, &Path::new("/outside").join(name), b"PK").await;
    }
}

#[gpui::test]
async fn the_attach_button_and_the_clipboard_add_files_to_their_own_answer(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    outside(&app_state).await;
    let (launcher, cx) = asked(text_and_choice(), &app_state, cx);

    click_at(cx, "elicitation-attach-0");
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && options.multiple);
        Some(vec!["/outside/notes.txt".into()])
    });
    cx.run_until_parked();
    click_at(cx, "elicitation-other-1");
    cx.write_to_clipboard(copied(&["/outside/log.zip"]));
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    click_at(cx, "elicitation-submit");

    assert_eq!(
        answers(&launcher),
        [json!({"note": "/outside/notes.txt", "db__other": "/outside/log.zip"})]
    );
}

#[gpui::test]
async fn files_dropped_on_the_card_or_on_a_field_join_the_answer(cx: &mut TestAppContext) {
    let app_state = init(cx);
    outside(&app_state).await;
    let (launcher, cx) = asked(text_and_choice(), &app_state, cx);

    drop_on("elicitation-other-1", "/outside/log.zip", cx);
    drop_on("elicitation-card", "/outside/notes.txt", cx);
    click_at(cx, "elicitation-submit");

    let answers = answers(&launcher);
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert_eq!(answers[0]["db__other"], "/outside/log.zip");
    // The card gives the file to the field that is being answered.
    assert!(answers[0]["note"] == "/outside/notes.txt", "{answers:?}");
}

fn saved_path(answer: &str) -> PathBuf {
    PathBuf::from(answer)
}

#[gpui::test]
async fn a_pasted_picture_is_shown_and_reaches_the_agent_as_a_file(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (launcher, cx) = asked(text_and_choice(), &app_state, cx);
    click_at(cx, "elicitation-text-0");
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        png(),
    )));
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "attached-image-1");
    click_at(cx, "elicitation-option-1-0");
    click_at(cx, "elicitation-submit");

    let answers = answers(&launcher);
    assert_eq!(answers.len(), 1, "{answers:?}");
    let note = answers[0]["note"].as_str().expect("a text answer");
    assert!(Path::new(note).is_absolute(), "{note}");
    let saved = app_state.fs.load_bytes(&saved_path(note)).await;
    assert_eq!(saved.expect("the picture was written"), png());
}

#[gpui::test]
async fn clearing_the_other_answer_of_a_choice_does_not_bring_its_picture_back(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let (launcher, cx) = asked(text_and_choice(), &app_state, cx);
    click_at(cx, "elicitation-other-1");
    cx.simulate_input("custom");
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        png(),
    )));
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    click_at(cx, "elicitation-option-1-0");
    click_at(cx, "elicitation-other-1");
    cx.simulate_input("x");
    click_at(cx, "elicitation-submit");

    let answers = answers(&launcher);
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert_eq!(answers[0]["db__other"], "x");
}

#[gpui::test]
async fn questions_without_a_typed_answer_take_no_files(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, cx) = asked(
        json!({
            "count": {"type": "integer", "title": "Count"},
            "sure": {"type": "boolean", "title": "Sure?"},
            "db": {"type": "string", "title": "Database", "enum": ["pg", "sqlite"]},
        }),
        &app_state,
        cx,
    );
    assert_bounds(cx, "elicitation-card");
    for index in 0..3 {
        assert!(!has_bounds(cx, &format!("elicitation-attach-{index}")));
    }
}

#[gpui::test]
async fn a_deleted_session_takes_the_pictures_of_its_answers_along(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let launcher = asking_agent(text_and_choice());
    let (view, mut cx) = window::open(app_state.clone(), Vec::new(), launcher.clone(), cx);
    let cx = &mut cx;
    let session = add_session(&view, Harness::ClaudeCode, "first", cx);
    view.update_in(cx, |this, window, cx| {
        this.activate_session(Some(session), window, cx)
    });
    draw_window(cx);
    click_painted("elicitation-text-0", cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        png(),
    )));
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    click_painted("elicitation-option-1-0", cx);
    click_painted("elicitation-submit", cx);
    let answers = answers(&launcher);
    let path = saved_path(answers[0]["note"].as_str().expect("a text answer"));
    assert!(app_state.fs.is_file(&path).await);

    cx.simulate_keystrokes("cmd-shift-h");
    cx.run_until_parked();
    draw_window(cx);
    // A row shows its buttons under the pointer only.
    let row = assert_bounds(cx, &format!("agents-history-row-{session}")).center();
    cx.simulate_mouse_move(row, None::<MouseButton>, Modifiers::none());
    cx.run_until_parked();
    draw_window(cx);
    let selector = format!("agents-history-delete-{session}");
    let delete = assert_bounds(cx, &selector).center();
    cx.simulate_click(delete, gpui::Modifiers::none());
    cx.run_until_parked();
    cx.simulate_prompt_answer("Delete");
    cx.run_until_parked();
    assert!(!app_state.fs.is_file(&path).await);
}

#[gpui::test]
async fn a_picture_pasted_into_the_message_field_answers_the_question_as_a_file(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let (launcher, cx) = asked(json!({"note": {"type": "string"}}), &app_state, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        png(),
    )));
    cx.simulate_keystrokes("cmd-v");
    cx.simulate_input("see");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let answers = answers(&launcher);
    assert_eq!(answers.len(), 1, "{answers:?}");
    let note = answers[0]["note"].as_str().expect("a text answer");
    let path = note
        .strip_prefix("see\n")
        .unwrap_or_else(|| panic!("the path stands below the text: {note}"));
    let saved = app_state.fs.load_bytes(&saved_path(path)).await;
    assert_eq!(saved.expect("the picture was written"), png());
}

#[gpui::test]
async fn an_answer_stays_in_the_message_field_when_its_picture_cannot_be_saved(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    // A file in the place of the folder, so that nothing can be written into it.
    write(
        &app_state,
        &paths::data_dir().join("agent-answer-pictures"),
        b"",
    )
    .await;
    let (launcher, cx) = asked(json!({"note": {"type": "string"}}), &app_state, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        png(),
    )));
    cx.simulate_keystrokes("cmd-v");
    cx.simulate_input("see");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);

    assert!(answers(&launcher).is_empty());
    assert_bounds(cx, "elicitation-error");
    assert_bounds(cx, "attached-image-1");
    // The same Enter sends it again, so nothing was lost.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "attached-image-1");
}

#[gpui::test]
async fn a_restarted_session_does_not_keep_a_refused_picture_in_a_waiting_message(
    cx: &mut TestAppContext,
) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    // Its turns never end, so a second message waits.
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/load") => agent.respond(id, json!({})),
            _ => {}
        }
    }));
    let (view, mut cx) = window::open(app_state, Vec::new(), launcher.clone(), cx);
    let cx = &mut cx;
    let session = add_session(&view, Harness::ClaudeCode, "first", cx);
    view.update_in(cx, |this, window, cx| {
        this.activate_session(Some(session), window, cx)
    });
    draw_window(cx);
    cx.simulate_input("second");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    click_painted("thread-queue-change-0", cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        png(),
    )));
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();

    launcher.agent().exit();
    cx.run_until_parked();
    click_painted("retry-session", cx);
    assert!(cx.has_pending_prompt(), "the user is told");
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();

    click_painted("thread-queue-change-0", cx);
    assert!(!window::painted(cx, "attached-image-1"));
}

/// Attaches `paths` with the button of the field `index`.
fn pick(index: usize, paths: &[&str], cx: &mut VisualTestContext) {
    click_at(cx, &format!("elicitation-attach-{index}"));
    let paths = paths.iter().map(PathBuf::from).collect();
    cx.simulate_path_prompt_response(|_| Some(paths));
    cx.run_until_parked();
    draw(cx);
}

#[gpui::test]
async fn an_attached_file_is_a_chip_and_its_absolute_path_goes_below_the_text(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/inside.txt"), b"x").await;
    outside(&app_state).await;
    let (launcher, cx) = asked(text_and_choice(), &app_state, cx);

    pick(0, &["/code/app/inside.txt", "/outside/log.zip"], cx);
    assert_bounds(cx, "attached-file-0-0");
    assert_bounds(cx, "attached-file-0-1");
    click_at(cx, "elicitation-text-0");
    cx.simulate_input("see");

    // Each field keeps its own files while the user moves between them.
    pick(1, &["/outside/notes.txt"], cx);
    assert_bounds(cx, "attached-file-1-0");
    click_at(cx, "elicitation-text-0");
    draw(cx);
    assert_bounds(cx, "attached-file-0-1");
    assert_bounds(cx, "attached-file-1-0");
    click_at(cx, "elicitation-submit");

    assert_eq!(
        answers(&launcher),
        [json!({
            "note": "see\n/code/app/inside.txt\n/outside/log.zip",
            "db__other": "/outside/notes.txt",
        })]
    );
}

#[gpui::test]
async fn a_removed_chip_is_not_sent(cx: &mut TestAppContext) {
    let app_state = init(cx);
    outside(&app_state).await;
    let (launcher, cx) = asked(text_and_choice(), &app_state, cx);
    pick(0, &["/outside/log.zip", "/outside/notes.txt"], cx);
    click_at(cx, "remove-attached-file-0-0");
    draw(cx);
    assert!(!has_bounds(cx, "attached-file-0-1"));
    click_at(cx, "elicitation-option-1-0");
    click_at(cx, "elicitation-submit");

    assert_eq!(
        answers(&launcher),
        [json!({"note": "/outside/notes.txt", "db": "pg"})]
    );
}

#[gpui::test]
async fn the_keys_of_the_card_work_with_attached_files(cx: &mut TestAppContext) {
    let app_state = init(cx);
    outside(&app_state).await;
    let (launcher, cx) = asked(text_and_choice(), &app_state, cx);
    pick(0, &["/outside/notes.txt"], cx);
    // Enter goes on to the open question, and the second option is picked there.
    cx.simulate_keystrokes("enter");
    cx.simulate_keystrokes("alt-2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(
        answers(&launcher),
        [json!({"note": "/outside/notes.txt", "db": "sqlite"})]
    );
}

#[gpui::test]
async fn the_answer_waits_until_the_files_are_read(cx: &mut TestAppContext) {
    let app_state = init(cx);
    outside(&app_state).await;
    let (launcher, cx) = asked(json!({"note": {"type": "string"}}), &app_state, cx);
    click_at(cx, "elicitation-text-0");
    cx.write_to_clipboard(copied(&["/outside/notes.txt"]));
    // Both before the file is looked at.
    cx.update(|window, cx| {
        window.dispatch_action(Box::new(editor::actions::Paste), cx);
        window.dispatch_action(Box::new(menu::Confirm), cx);
    });
    cx.run_until_parked();
    draw(cx);
    // Sent at once, the answer would have left without the file.
    assert!(answers(&launcher).is_empty());
    assert_bounds(cx, "attached-file-0-0");

    click_at(cx, "elicitation-submit");
    assert_eq!(answers(&launcher), [json!({"note": "/outside/notes.txt"})]);
}

#[gpui::test]
async fn a_dismissed_question_writes_nothing(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let folder = paths::data_dir().join("agent-answer-pictures");
    for dismiss in [true, false] {
        let (launcher, cx) = asked(text_and_choice(), &app_state, cx);
        click_at(cx, "elicitation-text-0");
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            png(),
        )));
        cx.simulate_keystrokes("cmd-v");
        cx.run_until_parked();
        if dismiss {
            click_at(cx, "elicitation-decline");
        } else {
            cx.dispatch_action(crate::StopTurn);
            cx.run_until_parked();
        }
        let responses = launcher.agent().received.lock().clone();
        let action = if dismiss { "decline" } else { "cancel" };
        assert!(
            responses
                .iter()
                .any(|message| message["result"]["action"] == action),
            "{action}: {responses:?}"
        );
        assert!(!app_state.fs.is_dir(&folder).await);
    }
}

/// Pastes a picture and attaches a file to the only field of the card, then answers the
/// question from the message field.
async fn answer_from_the_message_field(
    note: Value,
    app_state: &Arc<AppState>,
    cx: &mut TestAppContext,
) -> (Vec<Value>, bool, String) {
    outside(app_state).await;
    let launcher = asking_agent(json!({ "note": note }));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    click_at(cx, "elicitation-text-0");
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        png(),
    )));
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    pick(0, &["/outside/notes.txt"], cx);
    click_at(cx, "thread-composer");
    cx.simulate_input("see");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    let kept = has_bounds(cx, "attached-image-1") && has_bounds(cx, "attached-file-0-0");
    (answers(&launcher), kept, composer_text(&view, cx))
}

#[gpui::test]
async fn what_waits_in_the_card_goes_with_an_answer_from_the_message_field(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let (answers, _, _) =
        answer_from_the_message_field(json!({"type": "string"}), &app_state, cx).await;
    assert_eq!(answers.len(), 1, "{answers:?}");
    let note = answers[0]["note"].as_str().expect("a text answer");
    let lines = note.lines().collect::<Vec<_>>();
    assert_eq!(&lines[..2], ["see", "/outside/notes.txt"], "{note}");
    let saved = app_state.fs.load_bytes(&saved_path(lines[2])).await;
    assert_eq!(saved.expect("the picture was written"), png());
}

#[gpui::test]
async fn what_waits_in_the_card_stays_when_the_answer_cannot_take_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let note = json!({"type": "string", "maxLength": 5});
    let (answers, kept, typed) = answer_from_the_message_field(note, &app_state, cx).await;
    assert!(answers.is_empty(), "{answers:?}");
    assert!(kept, "the picture and the file are still in the card");
    assert_eq!(typed, "see");
}

#[gpui::test]
async fn a_file_with_a_long_name_stays_on_a_narrow_question(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let name = format!("/outside/{}.txt", "a_report_about_every_day_".repeat(6));
    write(&app_state, Path::new(&name), b"PK").await;
    let (_launcher, cx) = asked(json!({"note": {"type": "string"}}), &app_state, cx);
    pick(0, &[&name], cx);
    for width in [560., 720., 1512.] {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        cx.run_until_parked();
        draw(cx);
        let card = assert_bounds(cx, "elicitation-card");
        let chip = assert_bounds(cx, "attached-file-0-0");
        assert!(
            chip.left() >= card.left() && chip.right() <= card.right(),
            "cut off at {width}: {chip:?} in {card:?}"
        );
    }
}
