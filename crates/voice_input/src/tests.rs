use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use gpui::TestAppContext;
use http_client::{FakeHttpClient, Response};
use parking_lot::Mutex;

use crate::fake::{FakeMicrophone, FakeRecognizer, model_file};
use crate::resample::to_model_rate;
use crate::{Backends, ModelFile, Status, VoiceError, VoiceInput};

#[gpui::test]
async fn a_download_continues_where_it_stopped_and_leaves_no_damaged_file(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    // (what the server sends, what is there of an earlier try, the Range asked for, downloaded)
    for (status, body, earlier, range, downloaded) in [
        (200, "model", None, None, true),
        (206, "del", Some("mo"), Some("bytes=2-"), true),
        (200, "model", Some("mo"), Some("bytes=2-"), true),
        (200, "mod", None, None, false),
        (200, "MODEL", None, None, false),
        (404, "model", None, None, false),
    ] {
        let folder = tempfile::tempdir().expect("a folder");
        let model = model_file(folder.path(), b"model");
        if let Some(earlier) = earlier {
            fs::write(folder.path().join("model.part"), earlier).expect("an earlier try");
        }
        let asked = Arc::new(Mutex::new(None));
        let http = FakeHttpClient::create({
            let asked = asked.clone();
            move |request| {
                *asked.lock() = request
                    .headers()
                    .get("Range")
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string);
                async move { Ok(Response::builder().status(status).body(body.into())?) }
            }
        });
        let result = model.download(http, Arc::new(AtomicU64::new(0))).await;
        assert_eq!(result.is_ok(), downloaded, "{status} {body}: {result:?}");
        assert_eq!(asked.lock().as_deref(), range, "{status} {body}");
        assert_eq!(model.is_downloaded(), downloaded, "{status} {body}");
        assert_eq!(model.path.exists(), downloaded, "{status} {body}");
        model.delete().expect("deleted");
        assert_eq!(
            fs::read_dir(folder.path()).expect("the folder").count(),
            0,
            "{status} {body}"
        );
    }
}

#[gpui::test]
async fn the_model_is_loaded_once_and_unloaded_after_a_while(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().expect("a folder");
    let model = model_file(folder.path(), b"model");
    fs::write(&model.path, "model").expect("a model");
    let recognizer = FakeRecognizer::default();
    recognizer.hears("hello");
    let voice = cx.update(|cx| {
        let backends = Backends {
            microphone: Arc::new(FakeMicrophone::default()),
            recognizer: Arc::new(recognizer.clone()),
        };
        VoiceInput::install(backends, model, cx)
    });
    let field = voice.entity_id();
    let dictate = |cx: &mut TestAppContext| {
        voice.update(cx, |voice, cx| voice.start(field, cx));
        cx.run_until_parked();
        let mut text = voice
            .update(cx, |voice, cx| voice.finish(field, cx))
            .expect("it was recording");
        cx.run_until_parked();
        text.try_recv().expect("not cancelled")
    };
    assert_eq!(dictate(cx).as_deref(), Some("hello"));
    assert_eq!(dictate(cx).as_deref(), Some("hello"));
    assert_eq!(recognizer.loads(), 1);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(6 * 60));
    assert_eq!(dictate(cx).as_deref(), Some("hello"));
    assert_eq!(recognizer.loads(), 2);
}

// The model loses words and takes gigabytes when it gets minutes at once.
#[gpui::test]
async fn a_long_recording_is_recognized_in_pieces_cut_at_pauses(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().expect("a folder");
    let model = model_file(folder.path(), b"model");
    fs::write(&model.path, "model").expect("a model");
    let recognizer = FakeRecognizer::default();
    recognizer.hears("word");
    let microphone = FakeMicrophone::default();
    // 70 s of speech with a second of silence before the 24th and the 49th second.
    let mut samples = vec![0.5; 70 * 16_000];
    for pause in [23, 48] {
        samples[pause * 16_000..(pause + 1) * 16_000].fill(0.);
    }
    microphone.records(samples.clone());
    let voice = cx.update(|cx| {
        let backends = Backends {
            microphone: Arc::new(microphone),
            recognizer: Arc::new(recognizer.clone()),
        };
        VoiceInput::install(backends, model, cx)
    });
    let field = voice.entity_id();
    voice.update(cx, |voice, cx| voice.start(field, cx));
    let mut text = voice
        .update(cx, |voice, cx| voice.finish(field, cx))
        .expect("it was recording");
    cx.run_until_parked();

    assert_eq!(
        text.try_recv().expect("not cancelled").as_deref(),
        Some("word word word")
    );
    let pieces = recognizer.heard();
    assert_eq!(pieces.concat(), samples, "nothing is lost or heard twice");
    for piece in &pieces[..pieces.len() - 1] {
        assert!(piece.len() <= 30 * 16_000, "{}", piece.len());
        assert_eq!(piece.last(), Some(&0.), "cut in a pause");
    }
}

#[test]
fn a_tone_keeps_its_pitch_and_loudness_at_the_rate_of_the_model() {
    for sample_rate in [16_000_u32, 44_100, 48_000] {
        let tone =
            |rate: f32, index: usize| (index as f32 * 440. * std::f32::consts::TAU / rate).sin();
        let recorded = (0..sample_rate as usize)
            .map(|index| tone(sample_rate as f32, index))
            .collect();
        let resampled = to_model_rate(recorded, sample_rate);
        assert_eq!(resampled.len(), 16_000, "{sample_rate}");
        for index in 1_000..15_000 {
            let difference = (resampled[index] - tone(16_000., index)).abs();
            assert!(difference < 0.02, "{sample_rate} at {index}: {difference}");
        }
    }
}

fn ready_model() -> (tempfile::TempDir, ModelFile) {
    let folder = tempfile::tempdir().expect("a folder");
    let model = model_file(folder.path(), b"model");
    fs::write(&model.path, "model").expect("a model");
    (folder, model)
}

fn install(
    recognizer: &FakeRecognizer,
    microphone: &FakeMicrophone,
    model: ModelFile,
    cx: &mut TestAppContext,
) -> gpui::Entity<VoiceInput> {
    let recognizer = recognizer.clone();
    let microphone = microphone.clone();
    cx.update(|cx| {
        let backends = Backends {
            microphone: Arc::new(microphone),
            recognizer: Arc::new(recognizer),
        };
        VoiceInput::install(backends, model, cx)
    })
}

fn advance(cx: &mut TestAppContext, duration: Duration) {
    cx.executor().advance_clock(duration);
    cx.run_until_parked();
}

fn live_words(
    voice: &gpui::Entity<VoiceInput>,
    field: gpui::EntityId,
    cx: &mut TestAppContext,
) -> (String, String) {
    voice.read_with(cx, |voice, cx| match voice.status(field, cx) {
        Status::Recording {
            fixed, provisional, ..
        } => (fixed, provisional),
        other => panic!("recording, not {other:?}"),
    })
}

fn finish_text(
    voice: &gpui::Entity<VoiceInput>,
    field: gpui::EntityId,
    cx: &mut TestAppContext,
) -> Option<String> {
    let mut text = voice
        .update(cx, |voice, cx| voice.finish(field, cx))
        .expect("it was recording");
    cx.run_until_parked();
    text.try_recv().expect("not cancelled")
}

#[gpui::test]
async fn words_appear_while_recording_and_the_whole_phrase_is_replaced(cx: &mut TestAppContext) {
    let (_folder, model) = ready_model();
    let microphone = FakeMicrophone::default();
    microphone.records(vec![0.5; 16_000]);
    let recognizer = FakeRecognizer::default();
    recognizer.hears_by_length(&[
        (0, "to the card."),
        (16_001, "to the cart, then run the test."),
    ]);
    let voice = install(&recognizer, &microphone, model, cx);
    let field = voice.entity_id();
    voice.update(cx, |voice, cx| voice.start(field, cx));
    advance(cx, Duration::from_millis(700));
    assert_eq!(live_words(&voice, field, cx).1, "to the card.");
    microphone.append(&[0.5; 16_000]);
    advance(cx, Duration::from_millis(1_200));
    assert_eq!(
        live_words(&voice, field, cx).1,
        "to the cart, then run the test."
    );
    assert_eq!(
        finish_text(&voice, field, cx).as_deref(),
        Some("to the cart, then run the test.")
    );
}

#[gpui::test]
async fn a_recognition_still_running_skips_the_next_live_turns(cx: &mut TestAppContext) {
    let (_folder, model) = ready_model();
    let microphone = FakeMicrophone::default();
    microphone.records(vec![0.5; 32_000]);
    let recognizer = FakeRecognizer::default();
    recognizer.hears("word");
    let gate = recognizer.hold();
    let voice = install(&recognizer, &microphone, model, cx);
    let field = voice.entity_id();
    voice.update(cx, |voice, cx| voice.start(field, cx));
    advance(cx, Duration::from_millis(700));
    assert_eq!(recognizer.heard().len(), 1);
    advance(cx, Duration::from_secs(2));
    assert_eq!(recognizer.heard().len(), 1, "no second recognition starts");
    assert_eq!(recognizer.most_concurrent(), 1);
    gate.send(()).expect("still recognizing");
    advance(cx, Duration::from_millis(1_200));
    assert!(recognizer.heard().len() >= 2, "the next turn runs again");
    assert_eq!(finish_text(&voice, field, cx).as_deref(), Some("word"));
}

#[gpui::test]
async fn a_pause_fixes_the_phrase_and_the_rest_is_recognized_after_it(cx: &mut TestAppContext) {
    let (_folder, model) = ready_model();
    let microphone = FakeMicrophone::default();
    let mut samples = vec![0.5; 29 * 16_000];
    samples[20 * 16_000..23 * 16_000].fill(0.);
    microphone.records(samples);
    let recognizer = FakeRecognizer::default();
    recognizer.hears("word");
    let voice = install(&recognizer, &microphone, model, cx);
    let field = voice.entity_id();
    voice.update(cx, |voice, cx| voice.start(field, cx));
    advance(cx, Duration::from_millis(700));
    let (fixed, provisional) = live_words(&voice, field, cx);
    assert_eq!(fixed, "word");
    assert_eq!(
        provisional, "word",
        "the rest is recognized in the same turn"
    );
    assert_eq!(finish_text(&voice, field, cx).as_deref(), Some("word word"));
    assert_eq!(
        recognizer.heard()[0].len(),
        23 * 16_000,
        "the fixed phrase ends after the pause, so long recordings stay bounded"
    );
}

#[gpui::test]
async fn silence_before_speech_still_shows_the_words(cx: &mut TestAppContext) {
    let (_folder, model) = ready_model();
    let microphone = FakeMicrophone::default();
    let mut samples = vec![0.5; 5 * 16_000];
    samples[..2 * 16_000].fill(0.);
    microphone.records(samples);
    let recognizer = FakeRecognizer::default();
    recognizer.hears("word");
    let voice = install(&recognizer, &microphone, model, cx);
    let field = voice.entity_id();
    voice.update(cx, |voice, cx| voice.start(field, cx));
    advance(cx, Duration::from_millis(1_200));
    assert_eq!(
        live_words(&voice, field, cx),
        (String::new(), "word".to_string())
    );
    assert_eq!(finish_text(&voice, field, cx).as_deref(), Some("word"));
}

#[gpui::test]
async fn a_long_silent_start_is_dropped_once_speech_begins(cx: &mut TestAppContext) {
    let (_folder, model) = ready_model();
    let microphone = FakeMicrophone::default();
    let mut samples = vec![0.5; 20 * 16_000];
    samples[..16 * 16_000].fill(0.);
    microphone.records(samples);
    let recognizer = FakeRecognizer::default();
    recognizer.hears("word");
    let voice = install(&recognizer, &microphone, model, cx);
    let field = voice.entity_id();
    voice.update(cx, |voice, cx| voice.start(field, cx));
    advance(cx, Duration::from_millis(2_500));
    assert_eq!(
        live_words(&voice, field, cx),
        (String::new(), "word".to_string())
    );
    assert_eq!(finish_text(&voice, field, cx).as_deref(), Some("word"));
}

#[gpui::test]
async fn quiet_room_noise_before_speech_does_not_stop_live_words(cx: &mut TestAppContext) {
    let (_folder, model) = ready_model();
    let microphone = FakeMicrophone::default();
    microphone.records(vec![0.001; 16_000]);
    let recognizer = FakeRecognizer::default();
    recognizer.hears("word");
    let voice = install(&recognizer, &microphone, model, cx);
    let field = voice.entity_id();
    voice.update(cx, |voice, cx| voice.start(field, cx));
    advance(cx, Duration::from_millis(700));
    assert_eq!(live_words(&voice, field, cx).1, "", "only noise so far");
    microphone.append(&[0.5; 16_000]);
    advance(cx, Duration::from_millis(1_200));
    assert_eq!(
        live_words(&voice, field, cx).1,
        "word",
        "live turns continued after the quiet turn recognized nothing"
    );
    assert!(recognizer.heard().len() >= 2);
    assert_eq!(finish_text(&voice, field, cx).as_deref(), Some("word"));
}

#[gpui::test]
async fn a_failed_live_recognition_is_shown_and_stops_live_turns(cx: &mut TestAppContext) {
    let (_folder, model) = ready_model();
    let recognizer = FakeRecognizer::default();
    recognizer.fail_transcriptions();
    let voice = install(&recognizer, &FakeMicrophone::default(), model, cx);
    let field = voice.entity_id();
    voice.update(cx, |voice, cx| voice.start(field, cx));
    advance(cx, Duration::from_millis(700));
    assert_eq!(recognizer.heard().len(), 1);
    advance(cx, Duration::from_secs(2));
    assert_eq!(recognizer.heard().len(), 1, "no further live turns run");
    let mut text = voice
        .update(cx, |voice, cx| voice.finish(field, cx))
        .expect("it was recording");
    cx.run_until_parked();
    assert!(
        text.try_recv().is_err(),
        "the failure arrives instead of text"
    );
    assert_eq!(
        voice.read_with(cx, |voice, cx| voice.status(field, cx)),
        Status::Failed(VoiceError::Model("model broke".to_string()))
    );
}

#[test]
fn waiting_for_the_model_ends_only_when_the_hold_is_released() {
    let tracker = crate::service::ModelTracker::new();
    let hold = tracker.hold();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let releaser = std::thread::spawn(move || {
        released.recv().ok();
        drop(hold);
    });
    futures::executor::block_on(async {
        assert!(!tracker.is_empty());
        tracker.request_stop();
        tracker.wait_stop().await;
        assert!(tracker.stopping());
        release.send(()).ok();
        tracker.wait_empty().await;
    });
    releaser.join().expect("the releaser thread");
    assert!(tracker.is_empty());
}

#[gpui::test]
async fn quitting_after_a_dictation_frees_the_loaded_model(cx: &mut TestAppContext) {
    let (_folder, model) = ready_model();
    let recognizer = FakeRecognizer::default();
    recognizer.hears("hello");
    let voice = install(&recognizer, &FakeMicrophone::default(), model, cx);
    let field = voice.entity_id();
    voice.update(cx, |voice, cx| voice.start(field, cx));
    cx.run_until_parked();
    assert_eq!(finish_text(&voice, field, cx).as_deref(), Some("hello"));
    assert_eq!(recognizer.alive(), 1);
    cx.quit();
    assert_eq!(recognizer.alive(), 0);
    assert_eq!(recognizer.dropped(), 1);
}

#[gpui::test]
async fn quitting_while_recording_frees_the_loaded_model(cx: &mut TestAppContext) {
    let (_folder, model) = ready_model();
    let microphone = FakeMicrophone::default();
    let recognizer = FakeRecognizer::default();
    let voice = install(&recognizer, &microphone, model, cx);
    let field = voice.entity_id();
    voice.update(cx, |voice, cx| voice.start(field, cx));
    cx.run_until_parked();
    assert_eq!(recognizer.alive(), 1);
    assert!(microphone.is_recording());
    cx.quit();
    assert_eq!(recognizer.alive(), 0);
    assert_eq!(recognizer.dropped(), 1);
    assert!(!microphone.is_recording());
}

#[gpui::test]
async fn quitting_while_the_model_loads_cancels_the_load(cx: &mut TestAppContext) {
    let (_folder, model) = ready_model();
    let recognizer = FakeRecognizer::default();
    let release = recognizer.hold_load();
    let voice = install(&recognizer, &FakeMicrophone::default(), model, cx);
    let field = voice.entity_id();
    voice.update(cx, |voice, cx| voice.start(field, cx));
    cx.run_until_parked();
    assert_eq!(recognizer.load_attempts(), 1);
    assert_eq!(recognizer.loads(), 0);
    cx.quit();
    release.send(()).ok();
    cx.run_until_parked();
    assert_eq!(
        recognizer.loads(),
        0,
        "the load was cancelled, not completed"
    );
    assert_eq!(recognizer.alive(), 0);
}

#[gpui::test]
async fn quitting_while_recognizing_frees_the_loaded_model(cx: &mut TestAppContext) {
    let (_folder, model) = ready_model();
    let recognizer = FakeRecognizer::default();
    recognizer.hears("hello");
    let voice = install(&recognizer, &FakeMicrophone::default(), model, cx);
    let field = voice.entity_id();
    voice.update(cx, |voice, cx| voice.start(field, cx));
    cx.run_until_parked();
    assert_eq!(recognizer.alive(), 1);
    let gate = recognizer.hold();
    let _text = voice
        .update(cx, |voice, cx| voice.finish(field, cx))
        .expect("it was recording");
    cx.run_until_parked();
    cx.quit();
    assert_eq!(recognizer.alive(), 0);
    assert_eq!(recognizer.dropped(), 1);
    gate.send(()).ok();
}
