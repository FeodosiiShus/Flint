//! A microphone, a speech model and its download for tests.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use anyhow::{Result, anyhow};
use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::BoxFuture;
use parking_lot::Mutex;
use sha2::{Digest as _, Sha256};

use crate::{Captured, LoadedModel, Microphone, ModelFile, Recognizer, Recording, VoiceError};

#[derive(Default)]
struct MicrophoneState {
    refusal: Option<VoiceError>,
    failure: Option<VoiceError>,
    open: usize,
    opening: bool,
    /// What the next recording holds; a second of sound if nothing was given.
    samples: Option<Vec<f32>>,
    recorded: Vec<f32>,
}

#[derive(Clone, Default)]
pub struct FakeMicrophone(Arc<Mutex<MicrophoneState>>);

impl FakeMicrophone {
    /// Refuses to record from now on.
    pub fn refuse(&self, error: VoiceError) {
        self.0.lock().refusal = Some(error);
    }

    /// Makes the running recording fail, as when the microphone is unplugged.
    pub fn fail(&self, error: VoiceError) {
        self.0.lock().failure = Some(error);
    }

    /// Makes the next recording hold `samples`, at the rate of the model.
    pub fn records(&self, samples: Vec<f32>) {
        self.0.lock().samples = Some(samples);
    }

    pub fn append(&self, samples: &[f32]) {
        let mut state = self.0.lock();
        if state.open > 0 {
            state.recorded.extend_from_slice(samples);
        } else if let Some(preset) = &mut state.samples {
            preset.extend_from_slice(samples);
        } else {
            state.samples = Some(samples.to_vec());
        }
    }

    /// Keeps the next recordings without audio until [`Self::deliver`], as a slow device does.
    pub fn delay(&self) {
        self.0.lock().opening = true;
    }

    pub fn deliver(&self) {
        self.0.lock().opening = false;
    }

    pub fn is_recording(&self) -> bool {
        self.0.lock().open > 0
    }
}

impl Microphone for FakeMicrophone {
    fn check(&self) -> Result<(), VoiceError> {
        self.0.lock().refusal.clone().map_or(Ok(()), Err)
    }

    fn start(&self) -> Result<Box<dyn Recording>, VoiceError> {
        let mut state = self.0.lock();
        state.open += 1;
        state.recorded = state.samples.take().unwrap_or_else(|| vec![0.1; 16_000]);
        Ok(Box::new(FakeRecording(self.0.clone())))
    }
}

struct FakeRecording(Arc<Mutex<MicrophoneState>>);

impl Recording for FakeRecording {
    fn level(&self) -> f32 {
        0.2
    }

    fn is_live(&self) -> bool {
        !self.0.lock().opening
    }

    fn failure(&self) -> Option<VoiceError> {
        self.0.lock().failure.clone()
    }

    fn captured_since(&self, offset: usize) -> Captured {
        let state = self.0.lock();
        let from = offset.min(state.recorded.len());
        Captured {
            samples: state.recorded[from..].to_vec(),
            sample_rate: 16_000,
        }
    }

    fn finish(self: Box<Self>) -> Result<Captured, VoiceError> {
        let samples = std::mem::take(&mut self.0.lock().recorded);
        Ok(Captured {
            samples: if samples.is_empty() {
                vec![0.1; 16_000]
            } else {
                samples
            },
            sample_rate: 16_000,
        })
    }
}

impl Drop for FakeRecording {
    fn drop(&mut self) {
        self.0.lock().open -= 1;
    }
}

#[derive(Clone, Default)]
pub struct FakeRecognizer {
    text: Arc<Mutex<String>>,
    length_texts: Arc<Mutex<Vec<(usize, String)>>>,
    gate: Arc<Mutex<Option<oneshot::Receiver<()>>>>,
    load_gate: Arc<Mutex<Option<oneshot::Receiver<()>>>>,
    loads: Arc<AtomicUsize>,
    attempts: Arc<AtomicUsize>,
    alive: Arc<AtomicUsize>,
    dropped: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
    most_active: Arc<AtomicUsize>,
    broken: Arc<AtomicBool>,
    heard: Arc<Mutex<Vec<Vec<f32>>>>,
}

impl FakeRecognizer {
    pub fn hears(&self, text: &str) {
        *self.text.lock() = text.to_string();
    }

    pub fn hears_by_length(&self, entries: &[(usize, &str)]) {
        *self.length_texts.lock() = entries
            .iter()
            .map(|(from, text)| (*from, (*text).to_string()))
            .collect();
    }

    /// Keeps the next recognition running until the sender is used or dropped.
    pub fn hold(&self) -> oneshot::Sender<()> {
        let (sender, receiver) = oneshot::channel();
        *self.gate.lock() = Some(receiver);
        sender
    }

    pub fn hold_load(&self) -> oneshot::Sender<()> {
        let (sender, receiver) = oneshot::channel();
        *self.load_gate.lock() = Some(receiver);
        sender
    }

    pub fn fail_transcriptions(&self) {
        self.broken.store(true, Ordering::SeqCst);
    }

    /// The audio of each recognition so far.
    pub fn heard(&self) -> Vec<Vec<f32>> {
        self.heard.lock().clone()
    }

    pub fn loads(&self) -> usize {
        self.loads.load(Ordering::SeqCst)
    }

    pub fn load_attempts(&self) -> usize {
        self.attempts.load(Ordering::SeqCst)
    }

    pub fn alive(&self) -> usize {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn dropped(&self) -> usize {
        self.dropped.load(Ordering::SeqCst)
    }

    pub fn most_concurrent(&self) -> usize {
        self.most_active.load(Ordering::SeqCst)
    }

    fn text_for(&self, length: usize) -> String {
        let entries = self.length_texts.lock();
        entries
            .iter()
            .rev()
            .find(|(from, _)| length >= *from)
            .map(|(_, text)| text.clone())
            .unwrap_or_else(|| self.text.lock().clone())
    }
}

struct Entered(Arc<AtomicUsize>);

impl Entered {
    fn new(active: &Arc<AtomicUsize>, most_active: &Arc<AtomicUsize>) -> Self {
        let now_active = active.fetch_add(1, Ordering::SeqCst) + 1;
        let previous_most = most_active.load(Ordering::SeqCst);
        if now_active > previous_most {
            most_active.store(now_active, Ordering::SeqCst);
        }
        Self(active.clone())
    }
}

impl Drop for Entered {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct FakeLoadedModel {
    recognizer: FakeRecognizer,
}

impl Drop for FakeLoadedModel {
    fn drop(&mut self) {
        self.recognizer.alive.fetch_sub(1, Ordering::SeqCst);
        self.recognizer.dropped.fetch_add(1, Ordering::SeqCst);
    }
}

impl Recognizer for FakeRecognizer {
    fn load(&self, model: &Path) -> BoxFuture<'static, Result<Box<dyn LoadedModel>>> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        let gate = self.load_gate.lock().take();
        let exists = model.exists();
        let path = model.to_path_buf();
        let recognizer = self.clone();
        async move {
            if let Some(gate) = gate {
                gate.await.ok();
            }
            if !exists {
                return Err(anyhow!("there is no model at {}", path.display()));
            }
            recognizer.loads.fetch_add(1, Ordering::SeqCst);
            recognizer.alive.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(FakeLoadedModel { recognizer }) as Box<dyn LoadedModel>)
        }
        .boxed()
    }
}

impl LoadedModel for FakeLoadedModel {
    fn transcribe(&self, samples: Vec<f32>) -> BoxFuture<'static, Result<String>> {
        let mean_square =
            samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len().max(1) as f32;
        let text = if mean_square < 0.0001 {
            String::new()
        } else {
            self.recognizer.text_for(samples.len())
        };
        self.recognizer.heard.lock().push(samples);
        let gate = self.recognizer.gate.lock().take();
        let active = self.recognizer.active.clone();
        let most_active = self.recognizer.most_active.clone();
        let broken = self.recognizer.broken.clone();
        async move {
            let _entered = Entered::new(&active, &most_active);
            if let Some(gate) = gate {
                gate.await.ok();
            }
            if broken.load(Ordering::SeqCst) {
                return Err(anyhow!("model broke"));
            }
            Ok(text)
        }
        .boxed()
    }
}

/// A model file in `folder` whose download has to deliver `contents`.
pub fn model_file(folder: &Path, contents: &[u8]) -> ModelFile {
    ModelFile {
        url: "https://models.test/model.gguf".into(),
        sha256: crate::model::hex(&Sha256::digest(contents)),
        size: contents.len() as u64,
        path: folder.join("model.gguf"),
    }
}
