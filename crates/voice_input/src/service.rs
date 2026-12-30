//! The one dictation of the app: who is recording, what is downloading and which model is loaded.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};

use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::Shared;
use gpui::{App, AppContext as _, AsyncApp, Context, Entity, EntityId, Global, Task};
use parking_lot::Mutex;

use crate::pieces::split_at_pauses;
use crate::resample::to_model_rate;
use crate::{
    Backends, Captured, LoadedModel, ModelFile, Recording, SystemMicrophone, TranscribeCpp,
    VoiceError, parakeet,
};

/// How often the level and the download progress are drawn again.
const TICK: Duration = Duration::from_millis(100);
/// A download takes minutes and its percentage changes slowly.
const DOWNLOAD_TICK: Duration = Duration::from_millis(500);
/// The model takes most of a gigabyte, so it does not stay loaded unused.
const UNLOAD_AFTER: Duration = Duration::from_secs(5 * 60);

/// What one prompt field shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Downloading {
        received: u64,
        total: u64,
    },
    Downloaded,
    /// `live` is false while the device still opens.
    Recording {
        live: bool,
        level: f32,
        seconds: u64,
        fixed: String,
        provisional: String,
    },
    Transcribing,
    Failed(VoiceError),
}

type Model = Arc<dyn LoadedModel>;
type Loading = Shared<Task<Result<Model, String>>>;

pub(crate) struct ModelTracker {
    held: Mutex<usize>,
    empty_waiters: Mutex<Vec<Waker>>,
    stop_waker: Mutex<Option<Waker>>,
    stopping: AtomicBool,
}

impl ModelTracker {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            held: Mutex::new(0),
            empty_waiters: Mutex::new(Vec::new()),
            stop_waker: Mutex::new(None),
            stopping: AtomicBool::new(false),
        })
    }

    pub(crate) fn hold(self: &Arc<Self>) -> ModelHold {
        *self.held.lock() += 1;
        ModelHold(self.clone())
    }

    pub(crate) fn is_empty(&self) -> bool {
        *self.held.lock() == 0
    }

    pub(crate) fn request_stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        if let Some(waker) = self.stop_waker.lock().take() {
            waker.wake();
        }
    }

    pub(crate) async fn wait_stop(self: &Arc<Self>) {
        let tracker = self.clone();
        futures::future::poll_fn(move |cx| {
            if tracker.stopping() {
                return Poll::Ready(());
            }
            *tracker.stop_waker.lock() = Some(cx.waker().clone());
            if tracker.stopping() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
    }

    pub(crate) fn stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    fn released(&self) {
        let emptied = {
            let mut held = self.held.lock();
            *held = held.saturating_sub(1);
            *held == 0
        };
        if emptied {
            for waker in self.empty_waiters.lock().drain(..) {
                waker.wake();
            }
        }
    }

    pub(crate) async fn wait_empty(self: &Arc<Self>) {
        let tracker = self.clone();
        futures::future::poll_fn(move |cx| {
            if tracker.is_empty() {
                return Poll::Ready(());
            }
            tracker.empty_waiters.lock().push(cx.waker().clone());
            if tracker.is_empty() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
    }
}

pub(crate) struct ModelHold(Arc<ModelTracker>);

impl Drop for ModelHold {
    fn drop(&mut self) {
        self.0.released();
    }
}

enum Activity {
    Recording {
        recording: Box<dyn Recording>,
        started: Instant,
    },
    Transcribing {
        _task: Task<()>,
    },
}

struct Download {
    received: Arc<AtomicU64>,
    _task: Task<()>,
}

pub struct VoiceInput {
    backends: Backends,
    model: ModelFile,
    /// Kept here so that drawing never asks the file system.
    downloaded: bool,
    /// The field that dictates, and what it is doing.
    active: Option<(EntityId, Activity)>,
    /// What the field that asked last is told: a failure, or that the model arrived.
    notice: Option<(EntityId, Result<(), VoiceError>)>,
    download: Option<Download>,
    loading: Option<Loading>,
    unload: Option<Task<()>>,
    ticking: Option<Task<()>>,
}

struct GlobalVoiceInput(Entity<VoiceInput>);

impl Global for GlobalVoiceInput {}

impl VoiceInput {
    pub fn try_global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalVoiceInput>()
            .map(|global| global.0.clone())
    }

    pub fn global(cx: &mut App) -> Entity<Self> {
        if let Some(voice) = Self::try_global(cx) {
            return voice;
        }
        let backends = Backends {
            microphone: Arc::new(SystemMicrophone),
            recognizer: Arc::new(TranscribeCpp),
        };
        Self::install(backends, parakeet(), cx)
    }

    /// Replaces the app's dictation, so that tests can put their own microphone and model in.
    pub fn install(backends: Backends, model: ModelFile, cx: &mut App) -> Entity<Self> {
        let voice = cx.new(|_| Self {
            downloaded: model.is_downloaded(),
            backends,
            model,
            active: None,
            notice: None,
            download: None,
            loading: None,
            unload: None,
            ticking: None,
        });
        cx.observe(&voice, |_, cx| cx.refresh_windows()).detach();
        cx.set_global(GlobalVoiceInput(voice.clone()));
        voice
    }

    pub fn model(&self) -> &ModelFile {
        &self.model
    }

    pub fn is_downloaded(&self) -> bool {
        self.downloaded
    }

    /// Whether this computer can record now.
    pub fn check(&self) -> Result<(), VoiceError> {
        self.backends.microphone.check()
    }

    pub fn status(&self, field: EntityId, cx: &App) -> Status {
        if let Some(download) = &self.download {
            return Status::Downloading {
                received: download.received.load(Ordering::Relaxed),
                total: self.model.size,
            };
        }
        match &self.active {
            Some((owner, Activity::Recording { recording, started })) if *owner == field => {
                let now = cx.background_executor().now();
                return Status::Recording {
                    live: recording.is_live(),
                    level: recording.level(),
                    seconds: now.saturating_duration_since(*started).as_secs(),
                    fixed: String::new(),
                    provisional: String::new(),
                };
            }
            Some((owner, Activity::Transcribing { .. })) if *owner == field => {
                return Status::Transcribing;
            }
            _ => {}
        }
        match &self.notice {
            Some((owner, Ok(()))) if *owner == field => Status::Downloaded,
            Some((owner, Err(error))) if *owner == field => Status::Failed(error.clone()),
            _ => Status::Idle,
        }
    }

    /// Records for `field`, which ends the dictation of any other field.
    pub fn start(&mut self, field: EntityId, cx: &mut Context<Self>) {
        self.notice = None;
        self.active = None;
        self.unload = None;
        let recording = self
            .backends
            .microphone
            .check()
            .and_then(|()| self.backends.microphone.start());
        match recording {
            Ok(recording) => {
                let started = cx.background_executor().now();
                self.active = Some((field, Activity::Recording { recording, started }));
                // Loads while the user speaks; a failure is told when the text is due.
                drop(self.load(cx));
                self.tick_while_busy(cx);
            }
            Err(error) => {
                self.notice = Some((field, Err(error)));
                self.unload_later(cx);
            }
        }
        cx.notify();
    }

    /// Ends the recording of `field`. The text arrives unless the dictation is cancelled or fails.
    pub fn finish(
        &mut self,
        field: EntityId,
        cx: &mut Context<Self>,
    ) -> Option<oneshot::Receiver<String>> {
        let records_here = matches!(
            &self.active,
            Some((owner, Activity::Recording { .. })) if *owner == field
        );
        if !records_here {
            return None;
        }
        let Some((_, Activity::Recording { recording, .. })) = self.active.take() else {
            return None;
        };
        cx.notify();
        let captured = match recording.finish() {
            Ok(captured) => captured,
            Err(error) => {
                self.notice = Some((field, Err(error)));
                return None;
            }
        };
        let (sender, receiver) = oneshot::channel();
        let loading = self.load(cx);
        let task = cx.spawn(async move |this, cx| {
            let text = recognize(loading, captured, cx).await;
            this.update(cx, |this, cx| this.finished(field, text, sender, cx))
                .ok();
        });
        self.active = Some((field, Activity::Transcribing { _task: task }));
        Some(receiver)
    }

    fn finished(
        &mut self,
        field: EntityId,
        text: Result<String, VoiceError>,
        sender: oneshot::Sender<String>,
        cx: &mut Context<Self>,
    ) {
        self.active = None;
        match text {
            Ok(text) => {
                sender.send(text).ok();
            }
            Err(error) => {
                if matches!(error, VoiceError::Model(_)) {
                    self.loading = None;
                    // Someone else may have removed the file.
                    self.downloaded = self.model.is_downloaded();
                }
                self.notice = Some((field, Err(error)));
            }
        }
        self.unload_later(cx);
        cx.notify();
    }

    /// Stops what `field` records or recognizes, and takes back its message.
    pub fn cancel(&mut self, field: EntityId, cx: &mut Context<Self>) {
        if self
            .active
            .as_ref()
            .is_some_and(|(owner, _)| *owner == field)
        {
            self.active = None;
            self.unload_later(cx);
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|(owner, _)| *owner == field)
        {
            self.notice = None;
        }
        cx.notify();
    }

    pub fn download(&mut self, field: EntityId, cx: &mut Context<Self>) {
        if self.download.is_some() {
            return;
        }
        self.notice = None;
        let received = Arc::new(AtomicU64::new(0));
        let http = cx.http_client();
        let model = self.model.clone();
        let task = cx.spawn({
            let received = received.clone();
            async move |this, cx| {
                let result = cx
                    .background_spawn(async move { model.download(http, received).await })
                    .await;
                this.update(cx, |this, cx| {
                    this.download = None;
                    this.downloaded = this.model.is_downloaded();
                    let result = result.map_err(|error| {
                        // The chain names the whole address; the log keeps it.
                        log::warn!("downloading the speech model: {error:#}");
                        VoiceError::Download(error.root_cause().to_string())
                    });
                    this.notice = Some((field, result));
                    cx.notify();
                })
                .ok();
            }
        });
        self.download = Some(Download {
            received,
            _task: task,
        });
        self.tick_while_busy(cx);
        cx.notify();
    }

    /// Stops the download and removes what arrived of it.
    pub fn cancel_download(&mut self, cx: &mut Context<Self>) {
        if self.download.take().is_some() {
            if let Err(error) = self.model.delete() {
                log::error!("{error:#}");
            }
            cx.notify();
        }
    }

    pub fn delete_model(&mut self, field: EntityId, cx: &mut Context<Self>) {
        self.active = None;
        self.loading = None;
        self.unload = None;
        self.notice = self
            .model
            .delete()
            .err()
            .map(|error| (field, Err(VoiceError::Model(format!("{error:#}")))));
        self.downloaded = self.model.is_downloaded();
        cx.notify();
    }

    fn load(&mut self, cx: &mut Context<Self>) -> Loading {
        self.loading
            .get_or_insert_with(|| {
                let recognizer = self.backends.recognizer.clone();
                let path = self.model.path.clone();
                cx.background_spawn(async move {
                    recognizer
                        .load(&path)
                        .await
                        .map(Arc::from)
                        .map_err(|error| format!("{error:#}"))
                })
                .shared()
            })
            .clone()
    }

    fn unload_later(&mut self, cx: &mut Context<Self>) {
        self.unload = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNLOAD_AFTER).await;
            this.update(cx, |this, _| this.loading = None).ok();
        }));
    }

    fn tick_while_busy(&mut self, cx: &mut Context<Self>) {
        self.ticking = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(downloading) = this.read_with(cx, |this, _| this.download.is_some()) else {
                    break;
                };
                let tick = if downloading { DOWNLOAD_TICK } else { TICK };
                cx.background_executor().timer(tick).await;
                if !this.update(cx, Self::tick).unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    /// Draws the progress and ends a recording whose microphone failed.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let failure = match &self.active {
            Some((field, Activity::Recording { recording, .. })) => {
                recording.failure().map(|error| (*field, Err(error)))
            }
            _ => None,
        };
        if failure.is_some() {
            self.active = None;
            self.notice = failure;
            cx.notify();
        }
        let busy = self.download.is_some()
            || matches!(&self.active, Some((_, Activity::Recording { .. })));
        if busy {
            cx.notify();
        }
        busy
    }
}

/// The samples as the model takes them, if there is anything in them to recognize.
fn prepare(captured: Captured) -> Result<Vec<f32>, VoiceError> {
    let Captured {
        samples,
        sample_rate,
    } = captured;
    // A third of a second holds no word.
    if samples.len() < sample_rate as usize / 3 {
        return Err(VoiceError::NothingRecognized);
    }
    // macOS gives silence, not an error, to an app that may not record.
    if samples.iter().all(|sample| *sample == 0.) {
        return Err(VoiceError::Silence);
    }
    Ok(to_model_rate(samples, sample_rate))
}

async fn recognize(
    loading: Loading,
    captured: Captured,
    cx: &mut AsyncApp,
) -> Result<String, VoiceError> {
    let samples = cx
        .background_spawn(async move { prepare(captured) })
        .await?;
    let model = loading.await.map_err(VoiceError::Model)?;
    let pieces = cx
        .background_spawn(async move { split_at_pauses(samples) })
        .await;
    let mut texts = Vec::new();
    // One after the other, so that a cancelled dictation stops between two of them.
    for piece in pieces {
        let text = cx
            .background_spawn(model.transcribe(piece))
            .await
            .map_err(|error| VoiceError::Model(format!("{error:#}")))?;
        texts.push(text);
    }
    texts.retain(|text| !text.is_empty());
    let text = texts.join(" ");
    if text.is_empty() {
        return Err(VoiceError::NothingRecognized);
    }
    Ok(text)
}
