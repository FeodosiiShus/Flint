use std::fs;
use std::sync::Arc;
use std::time::Duration;

use gpui::{KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext};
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
    let answer = Arc::new(std::sync::Mutex::new("broken"));
    let client = FakeHttpClient::create({
        let answer = answer.clone();
        move |_| {
            let body = *answer.lock().expect("the answer");
            async move { Ok(Response::builder().status(200).body(body.into())?) }
        }
    });
    cx.update(|_, cx| cx.set_http_client(client));
    cx.simulate_input("draft");

    click("voice-input", &mut cx);
    let (message, detail) = cx.cx.pending_prompt().expect("it asks first");
    assert!(message.contains("speech model"), "{message}");
    assert!(detail.contains("MB"), "{detail}");
    cx.cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(!model.exists());

    click("voice-input", &mut cx);
    cx.cx.simulate_prompt_answer("Download");
    cx.run_until_parked();
    assert!(painted(&mut cx, "voice-status-failed"));
    assert!(!model.exists());
    assert_eq!(text(&dictation, &mut cx), "draft");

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

    dictation.microphone.refuse(VoiceError::PermissionDenied);
    click("voice-input", &mut cx);
    assert!(painted(&mut cx, "voice-status-failed"));
    assert!(!dictation.microphone.is_recording());
    assert_eq!(text(&dictation, &mut cx), "draft");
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
