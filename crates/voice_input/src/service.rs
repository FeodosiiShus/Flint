//! The one dictation of the app: who is recording, what is downloading and which model is loaded.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};

use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::Shared;
use gpui::{App, AppContext as _, Context, Entity, EntityId, Global, Task};
use parking_lot::Mutex;

use crate::pieces::{fix_cut, split_at_pauses};
use crate::resample::{MODEL_RATE, to_model_rate};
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
const LIVE_INTERVAL: Duration = Duration::from_millis(500);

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
type Loading = Shared<Task<Result<TrackedModel, String>>>;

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

struct TrackedModel {
    model: Option<Model>,
    hold: ModelHold,
}

impl TrackedModel {
    fn new(model: Model, hold: ModelHold) -> Self {
        Self {
            model: Some(model),
            hold,
        }
    }

    fn model(&self) -> &Model {
        self.model
            .as_ref()
            .expect("a held model is alive until the hold is dropped")
    }
}

impl Clone for TrackedModel {
    fn clone(&self) -> Self {
        Self {
            model: self.model.clone(),
            hold: self.hold.0.hold(),
        }
    }
}

impl Drop for TrackedModel {
    fn drop(&mut self) {
        if let Some(model) = self.model.take() {
            drop(model);
        }
    }
}

struct RecordingSession {
    recording: Box<dyn Recording>,
    started: Instant,
    generation: u64,
    captured: usize,
    sample_rate: u32,
    phrase: Vec<f32>,
    fixed: String,
    provisional: String,
    live: Option<Task<()>>,
    live_running: bool,
    live_failed: bool,
    next_live: Instant,
}

enum Activity {
    Recording { session: RecordingSession },
    Transcribing { _task: Task<()> },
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
    models: Arc<ModelTracker>,
    recognitions: Arc<futures::lock::Mutex<()>>,
    generation: u64,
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
            models: ModelTracker::new(),
            recognitions: Arc::new(futures::lock::Mutex::new(())),
            generation: 0,
        });
        cx.observe(&voice, |_, cx| cx.refresh_windows()).detach();
        cx.on_app_quit(|cx| {
            Self::free_model_on_quit(cx);
            futures::future::ready(())
        })
        .detach();
        cx.set_global(GlobalVoiceInput(voice.clone()));
        voice
    }

    fn free_model_on_quit(cx: &mut App) {
        let Some(voice) = Self::try_global(cx) else {
            return;
        };
        let models = voice.read(cx).models.clone();
        voice.update(cx, |voice, cx| voice.begin_quit(cx));
        if !models.is_empty() {
            cx.foreground_executor().block_on(models.wait_empty());
        }
    }

    fn begin_quit(&mut self, cx: &mut Context<Self>) {
        self.models.request_stop();
        self.generation += 1;
        self.active = None;
        self.download = None;
        self.unload = None;
        self.ticking = None;
        self.loading = None;
        cx.notify();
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
            Some((owner, Activity::Recording { session })) if *owner == field => {
                let now = cx.background_executor().now();
                return Status::Recording {
                    live: session.recording.is_live(),
                    level: session.recording.level(),
                    seconds: now.saturating_duration_since(session.started).as_secs(),
                    fixed: session.fixed.clone(),
                    provisional: session.provisional.clone(),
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
        if self.models.stopping() {
            return;
        }
        self.notice = None;
        self.active = None;
        self.unload = None;
        self.generation += 1;
        let recording = self
            .backends
            .microphone
            .check()
            .and_then(|()| self.backends.microphone.start());
        match recording {
            Ok(recording) => {
                let started = cx.background_executor().now();
                let session = RecordingSession {
                    recording,
                    started,
                    generation: self.generation,
                    captured: 0,
                    sample_rate: 0,
                    phrase: Vec::new(),
                    fixed: String::new(),
                    provisional: String::new(),
                    live: None,
                    live_running: false,
                    live_failed: false,
                    next_live: started + LIVE_INTERVAL,
                };
                self.active = Some((field, Activity::Recording { session }));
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
        let Some((_, Activity::Recording { session })) = self.active.take() else {
            return None;
        };
        self.generation += 1;
        cx.notify();
        let RecordingSession {
            recording,
            captured: pulled,
            sample_rate: pulled_rate,
            phrase,
            fixed,
            ..
        } = session;
        let captured_all = match recording.finish() {
            Ok(captured) => captured,
            Err(error) => {
                self.notice = Some((field, Err(error)));
                return None;
            }
        };
        let mut samples = phrase;
        let from = pulled.min(captured_all.samples.len());
        samples.extend_from_slice(&captured_all.samples[from..]);
        let captured = Captured {
            samples,
            sample_rate: if captured_all.sample_rate == 0 {
                pulled_rate
            } else {
                captured_all.sample_rate
            },
        };
        let (sender, receiver) = oneshot::channel();
        let loading = self.load(cx);
        let background = cx.background_spawn(recognize_final(
            loading,
            captured,
            self.recognitions.clone(),
            self.models.clone(),
        ));
        let task = cx.spawn(async move |this, cx| {
            let text = match background.await {
                Ok(text) => Ok(join_words(&fixed, &text)),
                Err(error)
                    if !fixed.is_empty()
                        && matches!(error, VoiceError::Silence | VoiceError::NothingRecognized) =>
                {
                    Ok(fixed.clone())
                }
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| this.finished(field, text, sender, cx))
                .ok();
        });
        self.active = Some((field, Activity::Transcribing { _task: task }));
        Some(receiver)
    }

    fn spawn_live(&mut self, cx: &mut Context<Self>) {
        let (field, generation, phrase, sample_rate) = match &self.active {
            Some((
                field,
                Activity::Recording {
                    session:
                        RecordingSession {
                            generation,
                            phrase,
                            sample_rate,
                            live_running: false,
                            live_failed: false,
                            ..
                        },
                },
            )) => (*field, *generation, phrase.clone(), *sample_rate),
            _ => return,
        };
        if sample_rate == 0 || phrase.len() < (sample_rate / 3).max(1) as usize {
            return;
        }
        let loading = self.load(cx);
        let background = cx.background_spawn(recognize_live(
            loading,
            phrase,
            sample_rate,
            self.recognitions.clone(),
            self.models.clone(),
        ));
        let task = cx.spawn(async move |this, cx| {
            let outcome = background.await;
            this.update(cx, |this, cx| {
                this.live_finished(field, generation, outcome, cx)
            })
            .ok();
        });
        if let Some((
            _,
            Activity::Recording {
                session:
                    RecordingSession {
                        generation: current,
                        live_running,
                        live,
                        ..
                    },
            },
        )) = &mut self.active
            && *current == generation
        {
            *live_running = true;
            *live = Some(task);
        }
    }

    fn live_finished(
        &mut self,
        field: EntityId,
        generation: u64,
        outcome: Result<LiveOutcome, VoiceError>,
        cx: &mut Context<Self>,
    ) {
        let Some((
            owner,
            Activity::Recording {
                session:
                    RecordingSession {
                        generation: current,
                        phrase,
                        fixed,
                        provisional,
                        live,
                        live_running,
                        live_failed,
                        ..
                    },
            },
        )) = &mut self.active
        else {
            return;
        };
        if *owner != field || *current != generation {
            return;
        }
        *live_running = false;
        *live = None;
        match outcome {
            Ok(outcome) => {
                if outcome.cut > 0 {
                    let cut = outcome.cut.min(phrase.len());
                    phrase.drain(..cut);
                    if !outcome.text.is_empty() {
                        push_word(fixed, &outcome.text);
                    }
                    *provisional = outcome.provisional;
                } else {
                    *provisional = outcome.text;
                }
            }
            Err(error) => {
                *live_failed = true;
                log::warn!("live dictation recognition failed: {error}");
                self.notice = Some((field, Err(error)));
            }
        }
        cx.notify();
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
                if self
                    .notice
                    .as_ref()
                    .is_some_and(|(owner, notice)| *owner == field && notice.is_err())
                {
                    self.notice = None;
                }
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
            self.generation += 1;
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
        self.generation += 1;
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
                let hold = self.models.hold();
                cx.background_spawn(async move {
                    let loaded = recognizer
                        .load(&path)
                        .await
                        .map(Arc::from)
                        .map_err(|error| format!("{error:#}"))?;
                    Ok(TrackedModel::new(loaded, hold))
                })
                .shared()
            })
            .clone()
    }

    fn unload_later(&mut self, cx: &mut Context<Self>) {
        if self.models.stopping() {
            return;
        }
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
            Some((
                field,
                Activity::Recording {
                    session: RecordingSession { recording, .. },
                },
            )) => recording.failure().map(|error| (*field, Err(error))),
            _ => None,
        };
        if failure.is_some() {
            self.generation += 1;
            self.active = None;
            self.notice = failure;
            cx.notify();
        }
        let now = cx.background_executor().now();
        let stopping = self.models.stopping();
        let mut live_due = false;
        if let Some((
            _,
            Activity::Recording {
                session:
                    RecordingSession {
                        recording,
                        captured,
                        sample_rate,
                        phrase,
                        live_running,
                        live_failed,
                        next_live,
                        ..
                    },
            },
        )) = &mut self.active
        {
            let pulled = recording.captured_since(*captured);
            if pulled.sample_rate > 0 {
                *captured += pulled.samples.len();
                phrase.extend_from_slice(&pulled.samples);
                *sample_rate = pulled.sample_rate;
            }
            if now >= *next_live {
                *next_live = now + LIVE_INTERVAL;
                live_due = !*live_running && !*live_failed && !stopping;
            }
        }
        if live_due {
            self.spawn_live(cx);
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

fn push_word(into: &mut String, word: &str) {
    if !into.is_empty() {
        into.push(' ');
    }
    into.push_str(word);
}

fn join_words(first: &str, second: &str) -> String {
    let mut joined = first.to_string();
    if !second.is_empty() {
        push_word(&mut joined, second);
    }
    joined
}

struct LiveOutcome {
    text: String,
    cut: usize,
    provisional: String,
}

async fn recognize_final(
    loading: Loading,
    captured: Captured,
    lock: Arc<futures::lock::Mutex<()>>,
    models: Arc<ModelTracker>,
) -> Result<String, VoiceError> {
    let samples = prepare(captured)?;
    recognize_model_rate(loading, samples, lock, models).await
}

async fn recognize_live(
    loading: Loading,
    phrase: Vec<f32>,
    sample_rate: u32,
    lock: Arc<futures::lock::Mutex<()>>,
    models: Arc<ModelTracker>,
) -> Result<LiveOutcome, VoiceError> {
    let nothing = LiveOutcome {
        text: String::new(),
        cut: 0,
        provisional: String::new(),
    };
    if sample_rate == 0
        || phrase.len() < (sample_rate / 3).max(1) as usize
        || phrase.iter().all(|sample| *sample == 0.)
    {
        return Ok(nothing);
    }
    let samples = to_model_rate(phrase, sample_rate);
    let (segment, remainder, cut_model) = match fix_cut(&samples) {
        Some(cut) => (samples[..cut].to_vec(), samples[cut..].to_vec(), cut),
        None => (samples, Vec::new(), 0),
    };
    let _held = lock.lock().await;
    if models.stopping() {
        return Err(VoiceError::NothingRecognized);
    }
    let model = match until_stopping(&models, loading).await {
        StoppedOr::Value(model) => model.map_err(VoiceError::Model)?,
        StoppedOr::Stopped => return Err(VoiceError::NothingRecognized),
    };
    let segment_result = recognize_pieces(&model, segment, &models).await;
    let text = match segment_result {
        Ok(text) => text,
        Err(error) if cut_model > 0 && matches!(error, VoiceError::NothingRecognized) => {
            String::new()
        }
        Err(error) => return Err(error),
    };
    let provisional = if cut_model > 0 && !remainder.is_empty() {
        recognize_pieces(&model, remainder, &models)
            .await
            .unwrap_or_default()
    } else {
        String::new()
    };
    let cut = cut_model * sample_rate as usize / MODEL_RATE as usize;
    Ok(LiveOutcome {
        text,
        cut,
        provisional,
    })
}

async fn recognize_pieces(
    model: &TrackedModel,
    samples: Vec<f32>,
    models: &Arc<ModelTracker>,
) -> Result<String, VoiceError> {
    let mut texts = Vec::new();
    for piece in split_at_pauses(samples) {
        if models.stopping() {
            return Err(VoiceError::NothingRecognized);
        }
        let transcribed = model.model().transcribe(piece);
        let text = match until_stopping(models, transcribed).await {
            StoppedOr::Value(text) => {
                text.map_err(|error| VoiceError::Model(format!("{error:#}")))?
            }
            StoppedOr::Stopped => return Err(VoiceError::NothingRecognized),
        };
        texts.push(text);
    }
    texts.retain(|text| !text.is_empty());
    let text = texts.join(" ");
    if text.is_empty() {
        return Err(VoiceError::NothingRecognized);
    }
    Ok(text)
}

enum StoppedOr<T> {
    Value(T),
    Stopped,
}

async fn until_stopping<T>(
    models: &Arc<ModelTracker>,
    future: impl Future<Output = T> + Send,
) -> StoppedOr<T> {
    use futures::future::Either;

    match futures::future::select(future.boxed(), models.wait_stop().boxed()).await {
        Either::Left((value, _)) => StoppedOr::Value(value),
        Either::Right(((), pending)) => {
            drop(pending);
            StoppedOr::Stopped
        }
    }
}

async fn recognize_model_rate(
    loading: Loading,
    samples: Vec<f32>,
    lock: Arc<futures::lock::Mutex<()>>,
    models: Arc<ModelTracker>,
) -> Result<String, VoiceError> {
    let _held = lock.lock().await;
    if models.stopping() {
        return Err(VoiceError::NothingRecognized);
    }
    let model = match until_stopping(&models, loading).await {
        StoppedOr::Value(model) => model.map_err(VoiceError::Model)?,
        StoppedOr::Stopped => return Err(VoiceError::NothingRecognized),
    };
    recognize_pieces(&model, samples, &models).await
}
