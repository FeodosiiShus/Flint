//! A microphone, a speech model and its download for tests.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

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
        self.0.lock().open += 1;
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

    fn finish(self: Box<Self>) -> Result<Captured, VoiceError> {
        Ok(Captured {
            samples: self
                .0
                .lock()
                .samples
                .take()
                .unwrap_or_else(|| vec![0.1; 16_000]),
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
    gate: Arc<Mutex<Option<oneshot::Receiver<()>>>>,
    loads: Arc<AtomicUsize>,
    releases: Arc<AtomicUsize>,
    heard: Arc<Mutex<Vec<Vec<f32>>>>,
}

impl FakeRecognizer {
    pub fn hears(&self, text: &str) {
        *self.text.lock() = text.to_string();
    }

    /// Keeps the next recognition running until the sender is used or dropped.
    pub fn hold(&self) -> oneshot::Sender<()> {
        let (sender, receiver) = oneshot::channel();
        *self.gate.lock() = Some(receiver);
        sender
    }

    /// The audio of each recognition so far.
    pub fn heard(&self) -> Vec<Vec<f32>> {
        self.heard.lock().clone()
    }

    pub fn releases(&self) -> usize {
        self.releases.load(Ordering::SeqCst)
    }

    pub fn loads(&self) -> usize {
        self.loads.load(Ordering::SeqCst)
    }
}

impl Recognizer for FakeRecognizer {
    fn load(&self, model: &Path) -> Result<Box<dyn LoadedModel>> {
        if !model.exists() {
            return Err(anyhow!("there is no model at {}", model.display()));
        }
        self.loads.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(self.clone()))
    }
}

impl LoadedModel for FakeRecognizer {
    fn transcribe(&self, samples: Vec<f32>) -> BoxFuture<'static, Result<String>> {
        self.heard.lock().push(samples);
        let gate = self.gate.lock().take();
        let text = self.text.lock().clone();
        async move {
            if let Some(gate) = gate {
                gate.await.ok();
            }
            Ok(text)
        }
        .boxed()
    }

    fn release(&self) {
        self.releases.fetch_add(1, Ordering::SeqCst);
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
