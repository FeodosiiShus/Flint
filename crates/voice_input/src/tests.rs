use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use gpui::TestAppContext;
use http_client::{FakeHttpClient, Response};
use parking_lot::Mutex;

use crate::fake::{FakeMicrophone, FakeRecognizer, model_file};
use crate::resample::to_model_rate;
use crate::{Backends, VoiceInput};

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
    cx.run_until_parked();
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

#[test]
#[ignore = "temporary probe on a Mac runner"]
fn temporary_probe() {
    use crate::{Microphone as _, Recognizer as _};
    let model = std::path::PathBuf::from(std::env::var("PROBE_MODEL").expect("a model"));
    let audio = fs::read(std::env::var("PROBE_AUDIO").expect("audio")).expect("readable");
    let data = audio
        .windows(4)
        .position(|window| window == b"data")
        .expect("a data chunk");
    let samples: Vec<f32> = audio[data + 8..]
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes(bytes.try_into().expect("four bytes")))
        .collect();
    println!("check: {:?}", crate::SystemMicrophone.check());
    transcribe_cpp::init_logging();
    let options = transcribe_cpp::ModelOptions {
        backend: transcribe_cpp::Backend::Metal,
        ..Default::default()
    };
    let started = std::time::Instant::now();
    let raw = transcribe_cpp::Model::load_with(&model, &options).expect("loads on Metal");
    println!("Metal load: {:?}", started.elapsed());
    println!("backend: {}", raw.backend());
    let mut session = raw.session().expect("a session");
    for _ in 0..2 {
        let started = std::time::Instant::now();
        let text = session
            .run(&samples, &transcribe_cpp::RunOptions::default())
            .expect("text")
            .text;
        println!("Metal: {:?}: {text}", started.elapsed());
        assert!(text.to_lowercase().contains("quick brown fox"), "{text}");
    }
    drop((session, raw));
    let started = std::time::Instant::now();
    let loaded = crate::TranscribeCpp.load(&model).expect("loads");
    println!("load: {:?}", started.elapsed());
    for _ in 0..2 {
        let started = std::time::Instant::now();
        let text = futures::executor::block_on(loaded.transcribe(samples.clone())).expect("text");
        let seconds = samples.len() as f32 / 16_000.;
        println!("{seconds:.1} s of audio in {:?}: {text}", started.elapsed());
        assert!(text.to_lowercase().contains("quick brown fox"), "{text}");
    }
}
