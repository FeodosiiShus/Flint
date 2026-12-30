use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use editor::MultiBufferOffset;
use futures::channel::oneshot;
use gpui::{KeyUpEvent, Keystroke, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use http_client::{FakeHttpClient, Response};
use voice_input::fake::{FakeMicrophone, FakeRecognizer, model_file};
use voice_input::{Backends, VoiceError, VoiceInput};

use crate::tests::window::{add_session, draw, echo_agent, init, open, painted, sent_prompts};
use crate::{AgentsWindow, Harness};

use super::super::*;

const MODEL: &[u8] = b"model";

struct Dictation {
    view: Entity<AgentsWindow>,
    launcher: Arc<crate::acp::tests::FakeLauncher>,
    microphone: FakeMicrophone,
    recognizer: FakeRecognizer,
    folder: tempfile::TempDir,
}

/// The agents window at its start page, with a microphone and a model that are made up.
fn start(downloaded: bool, cx: &mut TestAppContext) -> (Dictation, VisualTestContext) {
    let app_state = init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let folder = tempfile::tempdir().expect("a folder");
    let model = model_file(folder.path(), MODEL);
    if downloaded {
        fs::write(&model.path, MODEL).expect("a model");
    }
    let microphone = FakeMicrophone::default();
    let recognizer = FakeRecognizer::default();
    recognizer.hears("hello world");
    cx.update(|cx| {
        let backends = Backends {
            microphone: Arc::new(microphone.clone()),
            recognizer: Arc::new(recognizer.clone()),
        };
        VoiceInput::install(backends, model, cx);
    });
    let launcher = echo_agent();
    let (view, mut cx) = open(app_state, Vec::new(), launcher.clone(), cx);
    view.update_in(&mut cx, |this, window, cx| {
        window.focus(&this.prompt_editor.focus_handle(cx), cx)
    });
    cx.update(|window, _| window.activate_window());
    draw(&mut cx);
    let dictation = Dictation {
        view,
        launcher,
        microphone,
        recognizer,
        folder,
    };
    (dictation, cx)
}

/// Opens a conversation and puts the cursor into its message field.
fn open_conversation(dictation: &Dictation, cx: &mut VisualTestContext) {
    add_session(&dictation.view, Harness::Omp, "hi", cx);
    cx.run_until_parked();
    let composer = dictation.view.read_with(cx, |this, cx| {
        let session = this.active_session().expect("a session is active");
        session.view.read(cx).composer().clone()
    });
    cx.update(|window, cx| window.focus(&composer.focus_handle(cx), cx));
    draw(cx);
}

fn text(dictation: &Dictation, cx: &mut VisualTestContext) -> String {
    dictation
        .view
        .read_with(cx, |this, cx| match this.active_session() {
            Some(session) => session.view.read(cx).composer().read(cx).text(cx),
            None => this.prompt_editor.read(cx).text(cx),
        })
}

/// How many messages reached an agent; none exists while the start page shows.
fn sent(dictation: &Dictation, cx: &mut VisualTestContext) -> usize {
    let started = dictation
        .view
        .read_with(cx, |this, _| this.active_session().is_some());
    if started {
        sent_prompts(&dictation.launcher).len()
    } else {
        0
    }
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is painted"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
    draw(cx);
}

fn press(keys: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
    draw(cx);
}

fn advance(cx: &mut VisualTestContext, duration: Duration) {
    cx.executor().advance_clock(duration);
    cx.run_until_parked();
    draw(cx);
}

fn active_editor(dictation: &Dictation, cx: &mut VisualTestContext) -> Entity<Editor> {
    dictation
        .view
        .read_with(cx, |this, cx| match this.active_session() {
            Some(session) => session.view.read(cx).composer().clone(),
            None => this.prompt_editor.clone(),
        })
}

fn live_text(dictation: &Dictation, cx: &mut VisualTestContext) -> String {
    let editor = active_editor(dictation, cx);
    editor.read_with(cx, |editor, cx| {
        editor
            .all_inlays(cx)
            .iter()
            .map(|inlay| inlay.text().chunks().collect::<String>())
            .collect()
    })
}

fn drawn_lines(dictation: &Dictation, cx: &mut VisualTestContext) -> Vec<String> {
    let editor = active_editor(dictation, cx);
    cx.update(|_, cx| {
        let snapshot = editor.update(cx, |editor, cx| editor.display_snapshot(cx));
        let last_row = snapshot.max_point().row().0;
        (0..=last_row)
            .map(|row| snapshot.line(editor::display_map::DisplayRow(row)))
            .collect()
    })
}

fn cursor_offset(dictation: &Dictation, cx: &mut VisualTestContext) -> usize {
    let editor = active_editor(dictation, cx);
    cx.update(|_, cx| {
        editor.update(cx, |editor, cx| {
            let display = editor.display_snapshot(cx);
            editor
                .selections
                .newest::<MultiBufferOffset>(&display)
                .head()
                .0
        })
    })
}

#[gpui::test]
async fn the_microphone_types_at_the_cursor_of_both_fields_and_sends_nothing(
    cx: &mut TestAppContext,
) {
    let (dictation, mut cx) = start(true, cx);
    for conversation in [false, true] {
        if conversation {
            open_conversation(&dictation, &mut cx);
        }
        let before = sent(&dictation, &mut cx);
        cx.simulate_input("please ok");
        press("left left", &mut cx);
        click("voice-input", &mut cx);
        assert!(painted(&mut cx, "voice-status-recording"));
        assert!(painted(&mut cx, "voice-level"));
        assert!(dictation.microphone.is_recording());
        click("voice-input", &mut cx);
        assert_eq!(
            text(&dictation, &mut cx),
            "please hello world ok",
            "{conversation}"
        );
        assert!(!dictation.microphone.is_recording());
        assert!(!painted(&mut cx, "voice-status-recording"));
        assert_eq!(sent(&dictation, &mut cx), before, "{conversation}");
    }
}

#[gpui::test]
async fn the_shortcut_starts_and_stops_or_records_while_it_is_held(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    let held = Modifiers {
        platform: true,
        shift: true,
        ..Modifiers::none()
    };

    // A short press starts, the next one stops.
    for _ in 0..2 {
        cx.simulate_modifiers_change(held);
        press("cmd-shift-d", &mut cx);
        cx.simulate_modifiers_change(Modifiers::none());
        cx.run_until_parked();
    }
    assert_eq!(text(&dictation, &mut cx), "hello world");

    // Held, it records until a key of the shortcut goes up.
    for release_the_key in [false, true] {
        cx.simulate_modifiers_change(held);
        press("cmd-shift-d", &mut cx);
        cx.executor().advance_clock(Duration::from_secs(2));
        assert!(dictation.microphone.is_recording());
        if release_the_key {
            cx.simulate_event(KeyUpEvent {
                keystroke: Keystroke::parse("cmd-shift-d").expect("a keystroke"),
            });
        } else {
            cx.simulate_modifiers_change(Modifiers::none());
        }
        cx.run_until_parked();
        assert!(!dictation.microphone.is_recording(), "{release_the_key}");
        cx.simulate_modifiers_change(Modifiers::none());
    }
    assert_eq!(
        text(&dictation, &mut cx),
        "hello world hello world hello world"
    );
}

#[gpui::test]
async fn escape_drops_the_recording_and_enter_only_ends_it(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    for conversation in [false, true] {
        if conversation {
            open_conversation(&dictation, &mut cx);
        }
        let before = sent(&dictation, &mut cx);
        cx.simulate_input("draft");
        click("voice-input", &mut cx);
        press("escape", &mut cx);
        assert!(!dictation.microphone.is_recording(), "{conversation}");
        assert!(!painted(&mut cx, "voice-status-recording"));
        assert_eq!(text(&dictation, &mut cx), "draft", "{conversation}");

        click("voice-input", &mut cx);
        press("enter", &mut cx);
        assert_eq!(
            text(&dictation, &mut cx),
            "draft hello world",
            "{conversation}"
        );
        assert_eq!(sent(&dictation, &mut cx), before, "{conversation}");
    }
}

#[gpui::test]
async fn the_field_stays_usable_while_the_speech_is_recognized(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    let gate = dictation.recognizer.hold();
    click("voice-input", &mut cx);
    click("voice-input", &mut cx);
    assert!(painted(&mut cx, "voice-status-transcribing"));
    cx.simulate_input("typed ");
    assert_eq!(text(&dictation, &mut cx), "typed ");
    gate.send(()).expect("still recognizing");
    cx.run_until_parked();
    assert_eq!(text(&dictation, &mut cx), "typed hello world");
    assert!(!painted(&mut cx, "voice-status-transcribing"));
}

#[gpui::test]
async fn the_model_is_downloaded_only_after_the_user_agreed(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(false, cx);
    let model = dictation.folder.path().join("model.gguf");
    // What the server sends, once the test lets it answer.
    let answer = Arc::new(std::sync::Mutex::new("broken"));
    let gate = Arc::new(std::sync::Mutex::new(None));
    let requests = Arc::new(AtomicUsize::new(0));
    let client = FakeHttpClient::create({
        let (answer, gate, requests) = (answer.clone(), gate.clone(), requests.clone());
        move |_| {
            requests.fetch_add(1, Ordering::SeqCst);
            let body = *answer.lock().expect("the answer");
            let held: Option<oneshot::Receiver<()>> = gate.lock().expect("the gate").take();
            async move {
                if let Some(held) = held {
                    held.await.ok();
                }
                Ok(Response::builder().status(200).body(body.into())?)
            }
        }
    });
    cx.update(|_, cx| cx.set_http_client(client));
    cx.simulate_input("draft");

    click("voice-input", &mut cx);
    let (message, detail) = cx.cx.pending_prompt().expect("it asks first");
    assert!(message.contains("speech model"), "{message}");
    assert!(detail.contains("MB"), "{detail}");
    assert_eq!(requests.load(Ordering::SeqCst), 0);
    cx.cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(requests.load(Ordering::SeqCst), 0);
    assert!(!model.exists());

    click("voice-input", &mut cx);
    cx.cx.simulate_prompt_answer("Download");
    cx.run_until_parked();
    assert!(
        painted(
            &mut cx,
            "voice-message: The speech model was not downloaded: the file is damaged"
        ) || painted(
            &mut cx,
            "voice-message: The speech model was not downloaded: the connection ended early; the next try continues it"
        )
    );
    assert!(!model.exists());
    assert_eq!(text(&dictation, &mut cx), "draft");

    let (release, held) = oneshot::channel();
    *gate.lock().expect("the gate") = Some(held);
    click("voice-input", &mut cx);
    cx.cx.simulate_prompt_answer("Download");
    cx.run_until_parked();
    assert!(painted(&mut cx, "voice-status-downloading"));
    click("voice-cancel-download", &mut cx);
    assert!(!painted(&mut cx, "voice-status-downloading"));
    assert!(!model.exists());
    release.send(()).ok();

    *answer.lock().expect("the answer") = "model";
    click("voice-input", &mut cx);
    cx.cx.simulate_prompt_answer("Download");
    cx.run_until_parked();
    assert!(painted(&mut cx, "voice-status-downloaded"));
    assert!(model.exists());
    assert!(!dictation.microphone.is_recording(), "it waits to be asked");

    click("voice-input", &mut cx);
    assert!(!cx.cx.has_pending_prompt());
    assert!(dictation.microphone.is_recording());
}

#[gpui::test]
async fn a_missing_or_forbidden_microphone_is_told_and_keeps_the_draft(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    cx.simulate_input("draft");
    click("voice-input", &mut cx);
    dictation.microphone.fail(VoiceError::NoMicrophone);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(painted(&mut cx, "voice-status-failed"));
    assert!(!dictation.microphone.is_recording());
    click("voice-dismiss", &mut cx);
    assert!(!painted(&mut cx, "voice-status-failed"));

    for (refusal, message) in [
        (
            VoiceError::NoMicrophone,
            "voice-message: No microphone found. Connect one and try again.",
        ),
        (
            VoiceError::PermissionDenied,
            "voice-message: Flint may not use the microphone. Allow it in System Settings › Privacy & Security › Microphone.",
        ),
    ] {
        dictation.microphone.refuse(refusal);
        click("voice-input", &mut cx);
        assert!(painted(&mut cx, message), "{message}");
        assert!(!dictation.microphone.is_recording());
        assert_eq!(text(&dictation, &mut cx), "draft");
    }
}

#[gpui::test]
async fn leaving_the_field_stops_the_microphone(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    click("voice-input", &mut cx);
    assert!(dictation.microphone.is_recording());
    open_conversation(&dictation, &mut cx);
    for _ in 0..10 {
        cx.executor().advance_clock(Duration::from_millis(200));
        draw(&mut cx);
    }
    assert!(!dictation.microphone.is_recording());
}

#[gpui::test]
async fn listening_is_said_only_once_the_microphone_delivers(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    dictation.microphone.delay();
    click("voice-input", &mut cx);
    assert!(painted(&mut cx, "voice-status-starting"));
    assert!(!painted(&mut cx, "voice-status-recording"));
    dictation.microphone.deliver();
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert!(painted(&mut cx, "voice-status-recording"));
}

/// Right after a start of Flint nothing has recorded yet.
#[gpui::test]
async fn the_microphone_has_its_menu_before_it_was_used(cx: &mut TestAppContext) {
    let app_state = init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let (_view, mut cx) = open(app_state, Vec::new(), echo_agent(), cx);
    right_click("voice-input", &mut cx);
    // Whether this computer has the model decides which of the two it is.
    assert!(
        painted(&mut cx, "MENU_ITEM-Speech Model Not Downloaded")
            || painted(&mut cx, "MENU_ITEM-Delete Speech Model (740 MB)")
    );
}

#[gpui::test]
async fn the_model_is_deleted_from_the_menu_of_the_microphone(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    let model = dictation.folder.path().join("model.gguf");
    right_click("voice-input", &mut cx);
    click("MENU_ITEM-Delete Speech Model (0 MB)", &mut cx);
    assert!(!model.exists());
    click("voice-input", &mut cx);
    assert!(cx.cx.has_pending_prompt(), "it asks again");
}

fn right_click(selector: &'static str, cx: &mut VisualTestContext) {
    draw(cx);
    let position = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is painted"))
        .center();
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
}

/// Predictive typing takes `Esc` to hide its offer, which must not come before the microphone.
#[gpui::test]
async fn escape_drops_the_recording_at_once_while_words_are_offered(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    cx.update(|_, cx| {
        crate::typing::learn("deploy to zorblax", cx);
        crate::typing::learn("deploy to zorblax", cx);
    });
    cx.run_until_parked();
    cx.simulate_input("zorb");
    cx.run_until_parked();
    draw(&mut cx);
    let offer = dictation.view.read_with(&cx, |this, cx| {
        crate::typing::painted(&this.prompt_editor, cx)
    });
    assert_eq!(offer.as_deref(), Some("lax"));
    click("voice-input", &mut cx);
    assert!(dictation.microphone.is_recording());
    press("escape", &mut cx);
    assert!(!dictation.microphone.is_recording());
    assert_eq!(text(&dictation, &mut cx), "zorb");
}

#[gpui::test]
async fn words_appear_while_speaking_in_both_fields_and_the_whole_phrase_is_replaced(
    cx: &mut TestAppContext,
) {
    let (dictation, mut cx) = start(true, cx);
    dictation.recognizer.hears_by_length(&[
        (0, "to the card."),
        (16_001, "to the cart, then run the test."),
    ]);
    for conversation in [false, true] {
        if conversation {
            open_conversation(&dictation, &mut cx);
        }
        let before = sent(&dictation, &mut cx);
        cx.simulate_input("please ok");
        press("left left", &mut cx);
        dictation.microphone.records(vec![0.5; 16_000]);
        click("voice-input", &mut cx);
        advance(&mut cx, Duration::from_millis(900));
        assert_eq!(
            live_text(&dictation, &mut cx).trim(),
            "to the card.",
            "{conversation}"
        );
        assert_eq!(
            text(&dictation, &mut cx),
            "please ok",
            "the shown words are not in the text yet"
        );
        dictation.microphone.append(&[0.5; 16_000]);
        advance(&mut cx, Duration::from_millis(1_200));
        assert_eq!(
            live_text(&dictation, &mut cx).trim(),
            "to the cart, then run the test.",
            "every word of the running phrase may still change"
        );
        click("voice-input", &mut cx);
        assert_eq!(
            text(&dictation, &mut cx),
            "please to the cart, then run the test. ok",
            "{conversation}"
        );
        assert_eq!(live_text(&dictation, &mut cx), "");
        assert_eq!(sent(&dictation, &mut cx), before, "{conversation}");
    }
}

#[gpui::test]
async fn escape_removes_the_live_words_and_keeps_the_draft(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    cx.simulate_input("draft");
    dictation.microphone.records(vec![0.5; 16_000]);
    click("voice-input", &mut cx);
    advance(&mut cx, Duration::from_millis(900));
    assert_eq!(live_text(&dictation, &mut cx).trim(), "hello world");
    press("escape", &mut cx);
    assert!(!dictation.microphone.is_recording());
    assert_eq!(live_text(&dictation, &mut cx), "");
    assert_eq!(text(&dictation, &mut cx), "draft");
    for _ in 0..10 {
        if text(&dictation, &mut cx).is_empty() {
            break;
        }
        press("cmd-z", &mut cx);
        assert!(
            !text(&dictation, &mut cx).contains("hello"),
            "Esc left no undo step behind"
        );
    }
    assert_eq!(text(&dictation, &mut cx), "");
}

#[gpui::test]
async fn one_undo_removes_the_whole_dictation(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    cx.simulate_input("draft ");
    dictation.microphone.records(vec![0.5; 16_000]);
    click("voice-input", &mut cx);
    advance(&mut cx, Duration::from_millis(900));
    assert_eq!(live_text(&dictation, &mut cx).trim(), "hello world");
    click("voice-input", &mut cx);
    assert_eq!(text(&dictation, &mut cx), "draft hello world");
    press("cmd-z", &mut cx);
    assert_eq!(text(&dictation, &mut cx), "draft ");
}

#[gpui::test]
async fn enter_keeps_the_final_text_without_sending_while_words_are_live(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    cx.simulate_input("draft");
    dictation.microphone.records(vec![0.5; 16_000]);
    click("voice-input", &mut cx);
    advance(&mut cx, Duration::from_millis(900));
    assert_eq!(live_text(&dictation, &mut cx).trim(), "hello world");
    press("enter", &mut cx);
    assert_eq!(sent(&dictation, &mut cx), 0);
    assert_eq!(text(&dictation, &mut cx), "draft hello world");
    assert_eq!(live_text(&dictation, &mut cx), "");
}

#[gpui::test]
async fn the_shown_words_are_never_sent(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    cx.simulate_input("draft");
    dictation.microphone.records(vec![0.5; 16_000]);
    click("voice-input", &mut cx);
    advance(&mut cx, Duration::from_millis(900));
    assert_eq!(live_text(&dictation, &mut cx).trim(), "hello world");
    press("cmd-enter", &mut cx);
    assert_eq!(
        sent(&dictation, &mut cx),
        0,
        "sending ends the dictation instead"
    );
    assert_eq!(text(&dictation, &mut cx), "draft hello world");
    assert_eq!(live_text(&dictation, &mut cx), "");
}

#[gpui::test]
async fn typing_and_moving_the_cursor_elsewhere_keeps_the_place_of_the_dictation(
    cx: &mut TestAppContext,
) {
    let (dictation, mut cx) = start(true, cx);
    cx.simulate_input("please ok");
    press("left left", &mut cx);
    dictation.microphone.records(vec![0.5; 16_000]);
    click("voice-input", &mut cx);
    advance(&mut cx, Duration::from_millis(900));
    assert_eq!(live_text(&dictation, &mut cx).trim(), "hello world");
    cx.simulate_input("X ");
    press("cmd-right", &mut cx);
    advance(&mut cx, Duration::from_millis(600));
    assert_eq!(live_text(&dictation, &mut cx).trim(), "hello world");
    click("voice-input", &mut cx);
    assert_eq!(text(&dictation, &mut cx), "please X hello world ok");
}

#[gpui::test]
async fn predictive_typing_offers_nothing_while_speaking(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    cx.update(|_, cx| {
        crate::typing::learn("deploy to zorblax", cx);
        crate::typing::learn("deploy to zorblax", cx);
    });
    cx.run_until_parked();
    cx.simulate_input("zorb");
    cx.run_until_parked();
    draw(&mut cx);
    let offer = dictation.view.read_with(&cx, |this, cx| {
        crate::typing::painted(&this.prompt_editor, cx)
    });
    assert_eq!(offer.as_deref(), Some("lax"));
    dictation.microphone.records(vec![0.5; 16_000]);
    click("voice-input", &mut cx);
    advance(&mut cx, Duration::from_millis(900));
    let offer = dictation.view.read_with(&cx, |this, cx| {
        crate::typing::painted(&this.prompt_editor, cx)
    });
    assert_eq!(offer, None);
    cx.simulate_input("llo");
    cx.run_until_parked();
    draw(&mut cx);
    let offer = dictation.view.read_with(&cx, |this, cx| {
        crate::typing::painted(&this.prompt_editor, cx)
    });
    assert_eq!(offer, None);
    assert_eq!(text(&dictation, &mut cx), "zorbllo");
}

#[gpui::test]
async fn cmd_d_starts_stops_and_holds_in_the_prompt_fields(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    let said = Modifiers {
        platform: true,
        ..Modifiers::none()
    };
    let held = Modifiers {
        platform: true,
        shift: true,
        ..Modifiers::none()
    };
    for conversation in [false, true] {
        if conversation {
            open_conversation(&dictation, &mut cx);
        }
        for _ in 0..2 {
            cx.simulate_modifiers_change(said);
            press("cmd-d", &mut cx);
            cx.simulate_modifiers_change(Modifiers::none());
            cx.run_until_parked();
        }
        assert!(!dictation.microphone.is_recording(), "{conversation}");
        cx.simulate_modifiers_change(said);
        press("cmd-d", &mut cx);
        cx.executor().advance_clock(Duration::from_secs(2));
        assert!(dictation.microphone.is_recording(), "{conversation}");
        cx.simulate_modifiers_change(Modifiers::none());
        cx.run_until_parked();
        draw(&mut cx);
        assert!(!dictation.microphone.is_recording(), "{conversation}");
        for _ in 0..2 {
            cx.simulate_modifiers_change(held);
            press("cmd-shift-d", &mut cx);
            cx.simulate_modifiers_change(Modifiers::none());
            cx.run_until_parked();
        }
        assert_eq!(
            text(&dictation, &mut cx),
            "hello world hello world hello world",
            "{conversation}"
        );
    }
}

#[gpui::test]
async fn cmd_d_keeps_its_other_jobs(cx: &mut TestAppContext) {
    let (_dictation, mut cx) = start(true, cx);
    let keymap = cx.update(|_, cx| {
        let mut keymap = gpui::Keymap::default();
        for asset in [
            "keymaps/default-macos.json",
            "keymaps/macos/jetbrains.json",
            "keymaps/specific-overrides-macos.json",
        ] {
            let bindings =
                settings::KeymapFile::load_asset_allow_partial_failure(asset, cx).unwrap();
            keymap.add_bindings(bindings);
        }
        keymap
    });
    let cmd_d = Keystroke::parse("cmd-d").expect("a keystroke");
    let resolved = |stack: &[&str]| {
        let contexts: Vec<gpui::KeyContext> = stack
            .iter()
            .map(|name| gpui::KeyContext::parse(name).expect("a context"))
            .collect();
        keymap
            .bindings_for_input(std::slice::from_ref(&cmd_d), &contexts)
            .0
            .first()
            .map(|binding| binding.action().name().to_string())
    };
    assert_eq!(
        resolved(&["AgentsWindow", "Editor"]).as_deref(),
        Some("agents_window::ToggleDictation")
    );
    assert_eq!(
        resolved(&["Editor"]).as_deref(),
        Some("editor::DuplicateSelection")
    );
    assert_eq!(
        resolved(&["InspectorTree"]).as_deref(),
        Some("agents_window::DuplicateTreeEntries")
    );
}

#[gpui::test]
async fn words_show_in_an_empty_field_in_both_fields(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    for conversation in [false, true] {
        if conversation {
            open_conversation(&dictation, &mut cx);
        }
        dictation.microphone.records(vec![0.5; 16_000]);
        click("voice-input", &mut cx);
        advance(&mut cx, Duration::from_millis(900));
        let lines = drawn_lines(&dictation, &mut cx);
        assert!(
            lines.iter().any(|line| line.contains("hello world")),
            "the drawn words show in an empty field: {lines:?}"
        );
        assert_eq!(text(&dictation, &mut cx), "", "{conversation}");
        click("voice-input", &mut cx);
        assert_eq!(text(&dictation, &mut cx), "hello world", "{conversation}");
    }
}

#[gpui::test]
async fn long_words_wrap_over_more_than_one_row(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    let long = "one two three four five six seven eight nine ten eleven twelve \
                thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty \
                twenty-one twenty-two twenty-three twenty-four twenty-five";
    dictation.recognizer.hears(long);
    dictation.microphone.records(vec![0.5; 16_000]);
    click("voice-input", &mut cx);
    advance(&mut cx, Duration::from_millis(900));
    cx.run_until_parked();
    draw(&mut cx);
    cx.run_until_parked();
    let lines = drawn_lines(&dictation, &mut cx);
    assert!(lines.len() > 1, "the words wrap: {lines:?}");
    assert!(
        lines.iter().any(|line| line.contains("twenty-five")),
        "the newest words are drawn, not cut off: {lines:?}"
    );
    assert_eq!(text(&dictation, &mut cx), "");
    click("voice-input", &mut cx);
    assert_eq!(text(&dictation, &mut cx), long);
}

#[gpui::test]
async fn the_send_button_ends_the_dictation_instead_of_sending(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    open_conversation(&dictation, &mut cx);
    cx.simulate_input("draft");
    dictation.microphone.records(vec![0.5; 16_000]);
    click("voice-input", &mut cx);
    advance(&mut cx, Duration::from_millis(900));
    assert_eq!(live_text(&dictation, &mut cx).trim(), "hello world");
    let before = sent(&dictation, &mut cx);
    click("ICON-ArrowUp", &mut cx);
    assert_eq!(sent(&dictation, &mut cx), before, "nothing was sent");
    assert_eq!(text(&dictation, &mut cx), "draft hello world");
    assert_eq!(live_text(&dictation, &mut cx), "");
}

#[gpui::test]
async fn the_start_button_ends_the_dictation_instead_of_starting(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    cx.simulate_input("draft");
    dictation.microphone.records(vec![0.5; 16_000]);
    click("voice-input", &mut cx);
    advance(&mut cx, Duration::from_millis(900));
    assert_eq!(live_text(&dictation, &mut cx).trim(), "hello world");
    click("start-agent-session", &mut cx);
    assert_eq!(sent(&dictation, &mut cx), 0, "no session started");
    assert_eq!(text(&dictation, &mut cx), "draft hello world");
    assert_eq!(live_text(&dictation, &mut cx), "");
}

#[gpui::test]
async fn typing_after_stop_stays_put_when_the_final_text_arrives(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    cx.simulate_input("draft ");
    dictation.microphone.records(vec![0.5; 16_000]);
    click("voice-input", &mut cx);
    advance(&mut cx, Duration::from_millis(900));
    assert_eq!(live_text(&dictation, &mut cx).trim(), "hello world");
    let gate = dictation.recognizer.hold();
    click("voice-input", &mut cx);
    assert!(painted(&mut cx, "voice-status-transcribing"));
    press("cmd-left", &mut cx);
    cx.simulate_input("X");
    assert_eq!(cursor_offset(&dictation, &mut cx), 1);
    gate.send(()).expect("still recognizing");
    cx.run_until_parked();
    draw(&mut cx);
    assert_eq!(text(&dictation, &mut cx), "Xdraft hello world");
    assert_eq!(
        cursor_offset(&dictation, &mut cx),
        1,
        "the cursor was not pulled away"
    );
}

fn marked_rows(
    dictation: &Dictation,
    cx: &mut VisualTestContext,
    marker: &str,
) -> (f64, f64, Option<u32>) {
    let editor = active_editor(dictation, cx);
    cx.update(|_, cx| {
        editor.update(cx, |editor, cx| {
            let snapshot = editor.display_snapshot(cx);
            let last = (0..=snapshot.max_point().row().0)
                .filter(|row| {
                    snapshot
                        .line(editor::display_map::DisplayRow(*row))
                        .contains(marker)
                })
                .next_back();
            (
                editor.scroll_position(cx).y,
                editor.visible_line_count().unwrap_or_default(),
                last,
            )
        })
    })
}

#[gpui::test]
async fn the_newest_words_scroll_into_view_in_both_fields(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    let long = format!("{} finish", "word ".repeat(240).trim());
    dictation
        .recognizer
        .hears_by_length(&[(0, "hello world"), (16_001, long.as_str())]);
    for conversation in [false, true] {
        let draft = if conversation {
            open_conversation(&dictation, &mut cx);
            let draft = format!("{}\ndraft", "draft\n".repeat(9));
            cx.simulate_input(&draft);
            draw(&mut cx);
            draft
        } else {
            String::new()
        };
        let (top_before, visible, _) = marked_rows(&dictation, &mut cx, "hello world");
        dictation.microphone.records(vec![0.5; 16_000]);
        click("voice-input", &mut cx);
        advance(&mut cx, Duration::from_millis(900));
        let (top, visible_now, _) = marked_rows(&dictation, &mut cx, "hello world");
        assert_eq!(
            top, top_before,
            "short words do not scroll yet, conversation={conversation}"
        );
        assert_eq!(visible_now, visible, "conversation={conversation}");
        dictation.microphone.append(&[0.5; 16_000]);
        advance(&mut cx, Duration::from_millis(1_200));
        cx.run_until_parked();
        draw(&mut cx);
        cx.run_until_parked();
        let (top, visible_grown, last) = marked_rows(&dictation, &mut cx, "finish");
        let last =
            last.unwrap_or_else(|| panic!("newest words drawn, conversation={conversation}"));
        assert!(
            last as f64 >= top_before + visible,
            "growth passed the old bottom: last {last}, top before {top_before}, visible {visible}, conversation={conversation}"
        );
        assert!(
            top > top_before,
            "the field scrolled: top {top} was {top_before}, conversation={conversation}"
        );
        assert!(
            last as f64 >= top && (last as f64) < top + visible_grown,
            "the last row {last} is visible between {top} and {}, conversation={conversation}",
            top + visible_grown
        );
        click("voice-input", &mut cx);
        let expected = if conversation {
            format!("{draft} {long}")
        } else {
            long.clone()
        };
        assert_eq!(
            text(&dictation, &mut cx),
            expected,
            "conversation={conversation}"
        );
        let (top, visible_after, last) = marked_rows(&dictation, &mut cx, "finish");
        let last =
            last.unwrap_or_else(|| panic!("inserted words drawn, conversation={conversation}"));
        assert!(
            last as f64 >= top && (last as f64) < top + visible_after,
            "inserted last row {last} is in view between {top} and {}, conversation={conversation}",
            top + visible_after
        );
    }
}

#[gpui::test]
async fn dictating_over_a_selection_replaces_it(cx: &mut TestAppContext) {
    let (dictation, mut cx) = start(true, cx);
    cx.simulate_input("please ok");
    press("left left", &mut cx);
    press("alt-shift-right", &mut cx);
    dictation.microphone.records(vec![0.5; 16_000]);
    click("voice-input", &mut cx);
    advance(&mut cx, Duration::from_millis(900));
    assert_eq!(live_text(&dictation, &mut cx).trim(), "hello world");
    click("voice-input", &mut cx);
    assert_eq!(text(&dictation, &mut cx), "please hello world");
}
