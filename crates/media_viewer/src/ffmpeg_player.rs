//! Plays videos with FFmpeg, for the platforms and formats the system player does not cover.
//!
//! A thread per player demuxes and decodes into the bounded queues of [`State`]. The view takes
//! the frame that is due from there, and the audio device its samples. Both follow [`Clock`].

#![allow(clippy::undocumented_unsafe_blocks)]

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    ptr::{self, NonNull},
    sync::{Arc, Once},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use ffmpeg_next::{
    ChannelLayout, Error as FfmpegError, Packet, Rational,
    codec::{self, threading},
    color, decoder, format, frame, media, rescale,
    software::{resampling, scaling},
};
use gpui::{RenderImage, SharedString};
use image::{Frame, RgbaImage};
use parking_lot::{Condvar, Mutex};
use util::ResultExt as _;

use crate::video_player::{PlaybackStatus, REPLAY_THRESHOLD_SECONDS, VideoBackend, VideoFrame};

const MAX_QUEUED_FRAMES: usize = 4;
const BUFFERED_AUDIO_SECONDS: f64 = 0.5;
/// How far audio may drift from the clock before it is realigned.
const AUDIO_SYNC_TOLERANCE_SECONDS: f64 = 0.06;
/// Frames are uploaded to the GPU uncompressed, so larger videos are scaled down.
const MAX_FRAME_DIMENSION: u32 = 2560;
const FALLBACK_FRAME_SECONDS: f64 = 1.0 / 25.0;
const MAX_CONSECUTIVE_READ_ERRORS: usize = 100;
/// A codec without a software decoder, such as AV1, only shows by never giving a frame. This many
/// packets settle it, so that a long video isn't read to its end first.
const MAX_PACKETS_BEFORE_FIRST_FRAME: usize = 500;
const MAX_CONSECUTIVE_LATE_FRAMES: usize = 8;
const RESIZING_THREADS: i32 = 4;
const OUTPUT_CHANNELS: usize = 2;

/// The first frame of a video, no larger than `width` by `height`. Reads only as far as that
/// frame, takes long, and belongs into the background.
pub fn video_poster(path: &Path, width: u32, height: u32) -> Result<RenderImage> {
    let frame = MediaDecoder::open(path)?
        .next_video(None)?
        .context("the video has no frame")?;
    let size = frame.image.size(0);
    let pixels = frame
        .image
        .as_bytes(0)
        .context("the video frame is empty")?;
    // The channels are in the order the renderer wants, which scaling keeps.
    let pixels = RgbaImage::from_raw(
        size.width.0.unsigned_abs(),
        size.height.0.unsigned_abs(),
        pixels.to_vec(),
    )
    .context("truncated video frame")?;
    let poster = image::DynamicImage::ImageRgba8(pixels)
        .thumbnail(width, height)
        .into_rgba8();
    Ok(RenderImage::new(smallvec::smallvec![Frame::new(poster)]))
}

pub(crate) struct FfmpegVideoBackend {
    shared: Arc<Shared>,
    frame: Option<Arc<RenderImage>>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    status: PlaybackStatus,
    duration: Option<f64>,
    clock: Clock,
    playing: bool,
    /// Set until a frame of the current position is decoded. The clock stands still meanwhile.
    buffering: bool,
    /// Set until the audio device is open. The clock stands still meanwhile.
    awaiting_audio_output: bool,
    /// Set until the view has taken a frame of the current position.
    awaiting_frame: bool,
    requested_seek: Option<f64>,
    frames: VecDeque<TimedFrame>,
    video_finished: bool,
    audio: AudioQueue,
    stopped: bool,
}

struct TimedFrame {
    time: f64,
    image: Arc<RenderImage>,
}

/// The playback position in seconds.
#[derive(Default)]
struct Clock {
    position: f64,
    running_since: Option<Instant>,
}

/// Interleaved stereo samples at the rate of the audio device.
#[derive(Default)]
struct AudioQueue {
    samples: VecDeque<f32>,
    start: f64,
    sample_rate: f64,
    finished: bool,
}

impl Clock {
    fn now(&self) -> f64 {
        self.position
            + self
                .running_since
                .map_or(0.0, |since| since.elapsed().as_secs_f64())
    }

    fn set_position(&mut self, position: f64) {
        self.position = position;
        self.running_since = self.running_since.map(|_| Instant::now());
    }

    fn set_running(&mut self, running: bool) {
        if running != self.running_since.is_some() {
            self.position = self.now();
            self.running_since = running.then(Instant::now);
        }
    }
}

impl AudioQueue {
    fn reset(&mut self) {
        self.samples.clear();
        self.finished = false;
    }

    fn seconds(&self) -> f64 {
        self.seconds_for(self.samples.len() / OUTPUT_CHANNELS)
    }

    fn seconds_for(&self, frame_count: usize) -> f64 {
        if self.sample_rate > 0.0 {
            frame_count as f64 / self.sample_rate
        } else {
            0.0
        }
    }

    fn frames_for(&self, seconds: f64) -> usize {
        (seconds.max(0.0) * self.sample_rate).round() as usize
    }

    fn push(&mut self, time: f64, samples: impl IntoIterator<Item = f32>) {
        if self.samples.is_empty() {
            self.start = time;
        } else {
            let gap = time - (self.start + self.seconds());
            if gap > AUDIO_SYNC_TOLERANCE_SECONDS {
                let silence = self.frames_for(gap) * OUTPUT_CHANNELS;
                self.samples.extend(std::iter::repeat_n(0.0, silence));
            }
        }
        self.samples.extend(samples);
    }

    fn skip_frames(&mut self, frame_count: usize) {
        let frame_count = frame_count.min(self.samples.len() / OUTPUT_CHANNELS);
        self.samples.drain(..frame_count * OUTPUT_CHANNELS);
        self.start += self.seconds_for(frame_count);
    }

    /// Fills `output` with the audio that belongs to `time`, and with silence where there is none.
    fn take(&mut self, time: f64, output: &mut [[f32; OUTPUT_CHANNELS]]) {
        output.fill([0.0; OUTPUT_CHANNELS]);
        let offset = self.start - time;
        if offset < -AUDIO_SYNC_TOLERANCE_SECONDS {
            self.skip_frames(self.frames_for(-offset));
        }
        let silent_frames = if offset > AUDIO_SYNC_TOLERANCE_SECONDS {
            self.frames_for(offset).min(output.len())
        } else {
            0
        };
        let available = self.samples.len() / OUTPUT_CHANNELS;
        let mut taken = 0;
        for target in output.iter_mut().skip(silent_frames).take(available) {
            for sample in target {
                *sample = self.samples.pop_front().unwrap_or_default();
            }
            taken += 1;
        }
        self.start += self.seconds_for(taken);
    }
}

impl State {
    fn new() -> Self {
        Self {
            status: PlaybackStatus::Loading,
            duration: None,
            clock: Clock::default(),
            playing: false,
            buffering: true,
            awaiting_audio_output: false,
            awaiting_frame: true,
            requested_seek: None,
            frames: VecDeque::new(),
            video_finished: false,
            audio: AudioQueue::default(),
            stopped: false,
        }
    }

    fn update_clock(&mut self) {
        self.clock
            .set_running(self.playing && !self.buffering && !self.awaiting_audio_output);
    }

    fn seek(&mut self, seconds: f64) {
        self.requested_seek = Some(seconds);
        self.buffering = true;
        self.awaiting_frame = true;
        self.video_finished = false;
        self.frames.clear();
        self.audio.reset();
        self.update_clock();
        self.clock.set_position(seconds);
    }

    /// Returns the frame that is due, dropping the ones before it.
    fn take_due_frame(&mut self) -> Option<Arc<RenderImage>> {
        let now = self.clock.now();
        let mut due = None;
        while self
            .frames
            .front()
            .is_some_and(|frame| self.awaiting_frame || frame.time <= now)
        {
            self.awaiting_frame = false;
            due = self.frames.pop_front();
        }
        due.map(|frame| frame.image)
    }

    fn stop_at_end(&mut self) {
        if !self.playing || !self.video_finished || !self.frames.is_empty() {
            return;
        }
        let end = self.duration.unwrap_or(0.0);
        if self.clock.now() >= end {
            self.playing = false;
            self.update_clock();
            self.clock.set_position(end);
        }
    }
}

impl FfmpegVideoBackend {
    pub(crate) fn new(path: PathBuf) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::new()),
            changed: Condvar::new(),
        });
        let spawned = thread::Builder::new().name("video-decoder".into()).spawn({
            let shared = shared.clone();
            move || {
                if let Err(error) = decode(&path, &shared) {
                    log::error!("failed to play {}: {error:#}", path.display());
                    shared.fail();
                }
            }
        });
        if spawned.log_err().is_none() {
            shared.fail();
        }
        Self {
            shared,
            frame: None,
        }
    }
}

impl Shared {
    fn fail(&self) {
        let mut state = self.state.lock();
        state.status =
            PlaybackStatus::Failed(SharedString::new_static("Could not play this video."));
        state.playing = false;
        state.update_clock();
    }
}

impl VideoBackend for FfmpegVideoBackend {
    fn status(&self) -> PlaybackStatus {
        self.shared.state.lock().status.clone()
    }

    fn duration(&self) -> Option<f64> {
        self.shared.state.lock().duration
    }

    fn current_time(&self) -> f64 {
        let state = self.shared.state.lock();
        let now = state.clock.now();
        state.duration.map_or(now, |duration| now.min(duration))
    }

    fn is_playing(&self) -> bool {
        self.shared.state.lock().playing
    }

    fn frame(&self) -> Option<VideoFrame> {
        self.frame.clone().map(VideoFrame::Image)
    }

    fn play(&mut self) {
        let mut state = self.shared.state.lock();
        if matches!(state.status, PlaybackStatus::Failed(_)) {
            return;
        }
        let now = state.clock.now();
        if state
            .duration
            .is_some_and(|duration| now >= duration - REPLAY_THRESHOLD_SECONDS)
        {
            state.seek(0.0);
        }
        state.playing = true;
        state.update_clock();
        self.shared.changed.notify_all();
    }

    fn pause(&mut self) {
        let mut state = self.shared.state.lock();
        state.playing = false;
        state.update_clock();
        self.shared.changed.notify_all();
    }

    fn seek(&mut self, seconds: f64) {
        let mut state = self.shared.state.lock();
        if matches!(state.status, PlaybackStatus::Failed(_)) || seconds.is_nan() {
            return;
        }
        let end = state.duration.unwrap_or(f64::MAX);
        state.seek(seconds.clamp(0.0, end));
        self.shared.changed.notify_all();
    }

    fn poll(&mut self) {
        let mut state = self.shared.state.lock();
        if let Some(frame) = state.take_due_frame() {
            self.frame = Some(frame);
            self.shared.changed.notify_all();
        }
        state.stop_at_end();
    }

    fn needs_animation_frame(&self) -> bool {
        let state = self.shared.state.lock();
        match state.status {
            PlaybackStatus::Loading => true,
            PlaybackStatus::Ready => {
                state.playing || (state.awaiting_frame && !state.video_finished)
            }
            PlaybackStatus::Failed(_) => false,
        }
    }
}

impl Drop for FfmpegVideoBackend {
    fn drop(&mut self) {
        self.shared.state.lock().stopped = true;
        self.shared.changed.notify_all();
    }
}

enum Work {
    Seek(f64),
    OpenAudio,
    SetAudioRunning(bool),
    DecodeAudio,
    DecodeVideo,
    Stop,
}

fn decode(path: &Path, shared: &Arc<Shared>) -> Result<()> {
    let mut decoder = MediaDecoder::open(path)?;
    {
        let mut state = shared.state.lock();
        state.status = PlaybackStatus::Ready;
        state.duration = decoder.duration;
        state.awaiting_audio_output = decoder.audio.is_some();
    }

    let mut audio_output: Option<AudioOutput> = None;
    loop {
        match next_work(shared, &decoder, audio_output.as_ref()) {
            Work::Stop => return Ok(()),
            Work::Seek(seconds) => decoder.seek(seconds)?,
            // Opened by the first playback, as it wakes up the audio device.
            Work::OpenAudio => {
                match AudioOutput::open(shared) {
                    Ok(output) => audio_output = Some(output),
                    Err(error) => {
                        log::warn!("playing video without sound: {error:#}");
                        decoder.audio = None;
                    }
                }
                let mut state = shared.state.lock();
                state.awaiting_audio_output = false;
                state.update_clock();
            }
            Work::SetAudioRunning(running) => {
                if let Some(output) = &mut audio_output {
                    output.set_running(running);
                }
            }
            Work::DecodeAudio => {
                let sample_rate = audio_output.as_ref().map_or(0, |output| output.sample_rate);
                let decoded = decoder.next_audio(sample_rate).log_err().flatten();
                let mut state = shared.state.lock();
                if state.requested_seek.is_some() {
                    continue;
                }
                match decoded {
                    Some((time, samples)) => state.audio.push(time, samples),
                    None => state.audio.finished = true,
                }
            }
            Work::DecodeVideo => {
                let playing_position = {
                    let state = shared.state.lock();
                    state.clock.running_since.map(|_| state.clock.now())
                };
                let decoded = decoder.next_video(playing_position)?;
                let mut state = shared.state.lock();
                if state.requested_seek.is_some() {
                    continue;
                }
                match decoded {
                    Some(frame) => state.frames.push_back(frame),
                    None => {
                        state.video_finished = true;
                        // Recordings of browsers don't store their duration.
                        if state.duration.is_none() {
                            state.duration = Some(decoder.video_end);
                        }
                    }
                }
                state.buffering = false;
                state.update_clock();
            }
        }
    }
}

fn next_work(shared: &Shared, decoder: &MediaDecoder, audio_output: Option<&AudioOutput>) -> Work {
    let mut state = shared.state.lock();
    loop {
        if state.stopped {
            return Work::Stop;
        }
        if let Some(seconds) = state.requested_seek.take() {
            return Work::Seek(seconds);
        }
        match audio_output {
            Some(output) if output.running != state.playing => {
                return Work::SetAudioRunning(state.playing);
            }
            Some(_) if !state.audio.finished && state.audio.seconds() < BUFFERED_AUDIO_SECONDS => {
                return Work::DecodeAudio;
            }
            None if state.playing && decoder.audio.is_some() => return Work::OpenAudio,
            Some(_) | None => {}
        }
        if !state.video_finished && state.frames.len() < MAX_QUEUED_FRAMES {
            return Work::DecodeVideo;
        }
        if state.playing {
            // The audio device takes samples without notifying, to not hold up its thread.
            shared
                .changed
                .wait_for(&mut state, Duration::from_millis(20));
        } else {
            shared.changed.wait(&mut state);
        }
    }
}

struct MediaDecoder {
    input: format::context::Input,
    input_finished: bool,
    start: f64,
    duration: Option<f64>,
    video: StreamDecoder<decoder::Video>,
    video_frame_seconds: f64,
    /// Where the last decoded video frame ends.
    video_end: f64,
    scaler: Option<Scaler>,
    audio: Option<StreamDecoder<decoder::Audio>>,
    resampler: Option<Resampler>,
    /// Decoding resumes at a key frame before the position of a seek; everything up to that
    /// position is skipped.
    seek_target: f64,
}

struct StreamDecoder<D> {
    decoder: D,
    stream_index: usize,
    time_base: f64,
    packets: VecDeque<Packet>,
    end_sent: bool,
}

impl<D> StreamDecoder<D> {
    fn new(decoder: D, stream: &format::stream::Stream) -> Self {
        Self {
            decoder,
            stream_index: stream.index(),
            time_base: f64::from(stream.time_base()),
            packets: VecDeque::new(),
            end_sent: false,
        }
    }
}

fn stream_start(stream: &format::stream::Stream) -> Option<f64> {
    let start = stream.start_time();
    (start != ffmpeg_sys_next::AV_NOPTS_VALUE).then(|| start as f64 * f64::from(stream.time_base()))
}

fn codec_context(stream: &format::stream::Stream) -> Result<codec::Context> {
    let mut context = codec::Context::from_parameters(stream.parameters())?;
    context.set_threading(threading::Config::kind(threading::Type::Frame));
    Ok(context)
}

impl MediaDecoder {
    fn open(path: &Path) -> Result<Self> {
        static INITIALIZE: Once = Once::new();
        INITIALIZE.call_once(|| {
            ffmpeg_next::init().log_err();
            ffmpeg_next::log::set_level(ffmpeg_next::log::Level::Fatal);
        });

        let input = format::input(path).context("opening the file")?;
        let video_stream = input
            .streams()
            .best(media::Type::Video)
            .context("no video stream")?;
        let video_decoder = codec_context(&video_stream)?
            .decoder()
            .video()
            .with_context(|| format!("no decoder for {:?}", video_stream.parameters().id()))?;
        let video = StreamDecoder::new(video_decoder, &video_stream);
        let frame_rate = f64::from(video_stream.avg_frame_rate());

        let audio_stream = input.streams().best(media::Type::Audio);
        let audio = audio_stream.as_ref().and_then(|stream| {
            let decoder = codec_context(stream)
                .log_err()?
                .decoder()
                .audio()
                .log_err()?;
            Some(StreamDecoder::new(decoder, stream))
        });

        let start = [Some(&video_stream), audio_stream.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(stream_start)
            .reduce(f64::min)
            .unwrap_or(0.0);
        let duration = input.duration() as f64 * f64::from(rescale::TIME_BASE);

        Ok(Self {
            input_finished: false,
            start,
            duration: (duration > 0.0).then_some(duration),
            video,
            video_frame_seconds: if frame_rate.is_finite() && frame_rate > 0.0 {
                1.0 / frame_rate
            } else {
                FALLBACK_FRAME_SECONDS
            },
            video_end: 0.0,
            scaler: None,
            audio,
            resampler: None,
            seek_target: 0.0,
            input,
        })
    }

    fn seek(&mut self, seconds: f64) -> Result<()> {
        let timestamp = ((self.start + seconds) / f64::from(rescale::TIME_BASE)) as i64;
        if self.input.seek(timestamp, ..timestamp).is_err() {
            // Without an index there may be no key frame known before the position.
            self.input
                .seek(timestamp, ..)
                .or_else(|_| self.input.seek(0, ..))
                .context("seeking")?;
        }
        self.input_finished = false;
        self.video.packets.clear();
        self.video.end_sent = false;
        self.video.decoder.flush();
        self.video_end = seconds;
        if let Some(audio) = &mut self.audio {
            audio.packets.clear();
            audio.end_sent = false;
            audio.decoder.flush();
        }
        self.resampler = None;
        self.seek_target = seconds;
        Ok(())
    }

    /// Queues the next packet of the played streams. Returns false at the end of the file.
    fn read_packet(&mut self) -> bool {
        let mut errors = 0;
        while !self.input_finished {
            let mut packet = Packet::empty();
            match packet.read(&mut self.input) {
                Ok(()) => {
                    if packet.stream() == self.video.stream_index {
                        self.video.packets.push_back(packet);
                        return true;
                    }
                    if let Some(audio) = &mut self.audio
                        && packet.stream() == audio.stream_index
                    {
                        audio.packets.push_back(packet);
                        return true;
                    }
                }
                Err(FfmpegError::Eof) => self.input_finished = true,
                Err(error) => {
                    errors += 1;
                    if errors > MAX_CONSECUTIVE_READ_ERRORS {
                        log::warn!("stopped reading a damaged video: {error}");
                        self.input_finished = true;
                    }
                }
            }
        }
        false
    }

    fn next_video(&mut self, playing_position: Option<f64>) -> Result<Option<TimedFrame>> {
        let mut decoded = frame::Video::empty();
        let mut skipped = None;
        let mut late_frames = 0;
        let mut sent_packets = 0;
        loop {
            match self.video.decoder.receive_frame(&mut decoded) {
                Ok(()) => {
                    let time = decoded.timestamp().map_or(self.video_end, |timestamp| {
                        timestamp as f64 * self.video.time_base - self.start
                    });
                    self.video_end = time + self.video_frame_seconds;
                    let is_late = late_frames < MAX_CONSECUTIVE_LATE_FRAMES
                        && playing_position.is_some_and(|position| self.video_end <= position);
                    if is_late {
                        late_frames += 1;
                    }
                    if is_late || self.video_end <= self.seek_target {
                        skipped =
                            Some((time, std::mem::replace(&mut decoded, frame::Video::empty())));
                        continue;
                    }
                    return self.scale(time, &decoded).map(Some);
                }
                Err(FfmpegError::Eof) => {
                    anyhow::ensure!(
                        self.scaler.is_some() || skipped.is_some(),
                        "no frame could be decoded"
                    );
                    // A seek to the very end still shows the last frame.
                    return skipped
                        .map(|(time, frame)| self.scale(time, &frame))
                        .transpose();
                }
                Err(_) => {
                    if let Some(packet) = self.video.packets.pop_front() {
                        sent_packets += 1;
                        anyhow::ensure!(
                            self.scaler.is_some()
                                || skipped.is_some()
                                || sent_packets < MAX_PACKETS_BEFORE_FIRST_FRAME,
                            "no frame could be decoded from {sent_packets} packets"
                        );
                        // A damaged packet only costs the frames that depend on it.
                        if let Err(error) = self.video.decoder.send_packet(&packet) {
                            log::debug!("skipped a damaged video packet: {error}");
                        }
                    } else if !self.read_packet() {
                        if self.video.end_sent {
                            anyhow::ensure!(self.scaler.is_some(), "no frame could be decoded");
                            return Ok(None);
                        }
                        self.video.end_sent = true;
                        self.video.decoder.send_eof()?;
                    }
                }
            }
        }
    }

    fn scale(&mut self, time: f64, frame: &frame::Video) -> Result<TimedFrame> {
        let key = ScalerKey::new(frame);
        let mut scaler = self
            .scaler
            .take()
            .filter(|scaler| scaler.key == key)
            .map_or_else(|| Scaler::new(key), Ok)?;
        let image = scaler.convert(frame)?;
        self.scaler = Some(scaler);
        Ok(TimedFrame {
            time,
            image: Arc::new(image),
        })
    }

    fn next_audio(&mut self, sample_rate: u32) -> Result<Option<(f64, Vec<f32>)>> {
        let mut decoded = frame::Audio::empty();
        loop {
            let Some(audio) = &mut self.audio else {
                return Ok(None);
            };
            match audio.decoder.receive_frame(&mut decoded) {
                Ok(()) => {
                    let time = decoded.timestamp().map_or(0.0, |timestamp| {
                        timestamp as f64 * audio.time_base - self.start
                    });
                    let end = time + decoded.samples() as f64 / f64::from(decoded.rate().max(1));
                    if end <= self.seek_target {
                        continue;
                    }
                    if decoded.channel_layout().is_empty() {
                        decoded
                            .set_channel_layout(ChannelLayout::default(decoded.channels().into()));
                    }
                    let input = resampling::context::Definition {
                        format: decoded.format(),
                        channel_layout: decoded.channel_layout(),
                        rate: decoded.rate(),
                    };
                    let mut resampler = self
                        .resampler
                        .take()
                        .filter(|resampler| *resampler.0.input() == input)
                        .map_or_else(|| Resampler::new(input, sample_rate), Ok)?;
                    let samples = resampler.convert(&decoded)?;
                    self.resampler = Some(resampler);
                    return Ok(Some((time, samples)));
                }
                Err(FfmpegError::Eof) => return Ok(None),
                Err(_) => {
                    if let Some(packet) = audio.packets.pop_front() {
                        if let Err(error) = audio.decoder.send_packet(&packet) {
                            log::debug!("skipped a damaged audio packet: {error}");
                        }
                    } else if audio.end_sent {
                        return Ok(None);
                    } else if self.input_finished {
                        audio.end_sent = true;
                        audio.decoder.send_eof()?;
                    } else {
                        self.read_packet();
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct ScalerKey {
    format: format::Pixel,
    width: u32,
    height: u32,
    aspect_ratio: Rational,
    color_space: color::Space,
    color_range: color::Range,
}

struct Scaler {
    key: ScalerKey,
    context: ScalingContext,
    output: frame::Video,
}

struct ScalingContext(NonNull<ffmpeg_sys_next::SwsContext>);

impl ScalerKey {
    fn new(frame: &frame::Video) -> Self {
        Self {
            format: frame.format(),
            width: frame.width(),
            height: frame.height(),
            aspect_ratio: frame.aspect_ratio(),
            color_space: frame.color_space(),
            color_range: frame.color_range(),
        }
    }

    /// The displayed size: with square pixels, and no larger than [`MAX_FRAME_DIMENSION`].
    fn output_size(&self) -> (u32, u32) {
        let pixel_ratio = f64::from(self.aspect_ratio);
        let pixel_ratio = if pixel_ratio.is_finite() && pixel_ratio > 0.0 {
            pixel_ratio
        } else {
            1.0
        };
        let width = f64::from(self.width) * pixel_ratio;
        let height = f64::from(self.height);
        let scale = (f64::from(MAX_FRAME_DIMENSION) / width.max(height)).min(1.0);
        let scaled = |length: f64| ((length * scale).round() as u32).max(1);
        (scaled(width), scaled(height))
    }

    fn conversion_coefficients(&self) -> i32 {
        let color_space = match self.color_space {
            // Unlabeled videos follow the standard of their resolution.
            color::Space::Unspecified if self.height >= 720 => color::Space::BT709,
            color_space => color_space,
        };
        ffmpeg_sys_next::AVColorSpace::from(color_space) as i32
    }
}

impl ScalingContext {
    fn new(key: &ScalerKey) -> Result<Self> {
        let (width, height) = key.output_size();
        let is_resized = (width, height) != (key.width, key.height);
        let full_range = i32::from(key.color_range == color::Range::JPEG);
        unsafe {
            let context = Self(
                NonNull::new(ffmpeg_sys_next::sws_alloc_context())
                    .context("allocating a video scaler")?,
            );
            let options = &mut *context.0.as_ptr();
            options.flags = scaling::Flags::BILINEAR.bits() as _;
            options.threads = if is_resized { RESIZING_THREADS } else { 1 };
            options.src_format = ffmpeg_sys_next::AVPixelFormat::from(key.format) as i32;
            options.src_w = i32::try_from(key.width)?;
            options.src_h = i32::try_from(key.height)?;
            options.dst_format = ffmpeg_sys_next::AVPixelFormat::from(format::Pixel::BGRA) as i32;
            options.dst_w = i32::try_from(width)?;
            options.dst_h = i32::try_from(height)?;
            let status = ffmpeg_sys_next::sws_init_context(
                context.0.as_ptr(),
                ptr::null_mut(),
                ptr::null_mut(),
            );
            if status < 0 {
                return Err(FfmpegError::from(status)).context("preparing a video scaler");
            }
            let coefficients = ffmpeg_sys_next::sws_getCoefficients(key.conversion_coefficients());
            // Fails for formats that need no color conversion, which is fine to ignore.
            ffmpeg_sys_next::sws_setColorspaceDetails(
                context.0.as_ptr(),
                coefficients,
                full_range,
                coefficients,
                1,
                0,
                1 << 16,
                1 << 16,
            );
            Ok(context)
        }
    }

    fn run(&mut self, input: &frame::Video, output: &mut frame::Video) -> Result<()> {
        let status = unsafe {
            ffmpeg_sys_next::sws_scale_frame(self.0.as_ptr(), output.as_mut_ptr(), input.as_ptr())
        };
        if status < 0 {
            return Err(FfmpegError::from(status)).context("scaling a video frame");
        }
        Ok(())
    }
}

impl Drop for ScalingContext {
    fn drop(&mut self) {
        unsafe { ffmpeg_sys_next::sws_freeContext(self.0.as_ptr()) };
    }
}

impl Scaler {
    fn new(key: ScalerKey) -> Result<Self> {
        Ok(Self {
            context: ScalingContext::new(&key)?,
            key,
            output: frame::Video::empty(),
        })
    }

    fn convert(&mut self, frame: &frame::Video) -> Result<RenderImage> {
        self.context.run(frame, &mut self.output)?;
        let (width, height) = (self.output.width(), self.output.height());
        let row_length = width as usize * 4;
        let mut pixels = Vec::with_capacity(row_length * height as usize);
        for row in self
            .output
            .data(0)
            .chunks(self.output.stride(0))
            .take(height as usize)
        {
            pixels.extend_from_slice(row.get(..row_length).context("truncated video frame")?);
        }
        let buffer = RgbaImage::from_raw(width, height, pixels).context("truncated video frame")?;
        Ok(RenderImage::new(smallvec::smallvec![Frame::new(buffer)]))
    }
}

struct Resampler(resampling::Context);

impl Resampler {
    fn new(input: resampling::context::Definition, sample_rate: u32) -> Result<Self> {
        Ok(Self(resampling::Context::get(
            input.format,
            input.channel_layout,
            input.rate,
            format::Sample::F32(format::sample::Type::Packed),
            ChannelLayout::STEREO,
            sample_rate,
        )?))
    }

    fn convert(&mut self, frame: &frame::Audio) -> Result<Vec<f32>> {
        let mut output = frame::Audio::empty();
        self.0.run(frame, &mut output)?;
        if output.samples() == 0 {
            return Ok(Vec::new());
        }
        Ok(output
            .plane::<(f32, f32)>(0)
            .iter()
            .flat_map(|(left, right)| [*left, *right])
            .collect())
    }
}

struct AudioOutput {
    stream: cpal::Stream,
    sample_rate: u32,
    running: bool,
}

impl AudioOutput {
    fn open(shared: &Arc<Shared>) -> Result<Self> {
        let device = cpal::default_host()
            .default_output_device()
            .context("no audio output device")?;
        let config = device.default_output_config()?;
        let sample_rate = config.sample_rate().0;
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => Self::build_stream::<f32>(&device, &config.into(), shared),
            cpal::SampleFormat::I16 => Self::build_stream::<i16>(&device, &config.into(), shared),
            cpal::SampleFormat::I32 => Self::build_stream::<i32>(&device, &config.into(), shared),
            cpal::SampleFormat::U16 => Self::build_stream::<u16>(&device, &config.into(), shared),
            cpal::SampleFormat::U8 => Self::build_stream::<u8>(&device, &config.into(), shared),
            sample_format => anyhow::bail!("unsupported audio format {sample_format}"),
        }?;
        shared.state.lock().audio.sample_rate = f64::from(sample_rate);
        Ok(Self {
            stream,
            sample_rate,
            running: false,
        })
    }

    fn build_stream<T: cpal::SizedSample + cpal::FromSample<f32>>(
        device: &cpal::Device,
        config: &cpal::StreamConfig,
        shared: &Arc<Shared>,
    ) -> Result<cpal::Stream> {
        let channels = usize::from(config.channels).max(1);
        let mut frames = Vec::new();
        let stream = device.build_output_stream(
            config,
            {
                let shared = shared.clone();
                move |output: &mut [T], info: &cpal::OutputCallbackInfo| {
                    let timestamp = info.timestamp();
                    let latency = timestamp
                        .playback
                        .duration_since(&timestamp.callback)
                        .unwrap_or_default();
                    frames.resize(output.len() / channels, [0.0; OUTPUT_CHANNELS]);
                    let mut state = shared.state.lock();
                    if state.clock.running_since.is_some() {
                        let time = state.clock.now() + latency.as_secs_f64();
                        state.audio.take(time, &mut frames);
                    } else {
                        frames.fill([0.0; OUTPUT_CHANNELS]);
                    }
                    drop(state);
                    for (output, [left, right]) in output.chunks_mut(channels).zip(&frames) {
                        output.fill(T::from_sample(0.0));
                        match output {
                            [mono] => *mono = T::from_sample((left + right) / 2.0),
                            [output_left, output_right, ..] => {
                                *output_left = T::from_sample(*left);
                                *output_right = T::from_sample(*right);
                            }
                            [] => {}
                        }
                    }
                }
            },
            |error| log::warn!("audio output failed: {error}"),
            None,
        )?;
        Ok(stream)
    }

    fn set_running(&mut self, running: bool) {
        self.running = running;
        if running {
            self.stream.play().log_err();
        } else {
            self.stream.pause().log_err();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio_queue() -> AudioQueue {
        AudioQueue {
            sample_rate: 100.0,
            ..AudioQueue::default()
        }
    }

    fn take_left(audio: &mut AudioQueue, time: f64, count: usize) -> Vec<f32> {
        let mut frames = vec![[f32::NAN; OUTPUT_CHANNELS]; count];
        audio.take(time, &mut frames);
        frames.iter().map(|[left, _]| *left).collect()
    }

    #[test]
    fn audio_follows_the_clock() {
        let mut audio = audio_queue();
        audio.push(1.0, std::iter::repeat_n(0.5, 40));
        assert_eq!(
            take_left(&mut audio, 0.9, 20),
            [vec![0.0; 10], vec![0.5; 10]].concat(),
            "audio that is early waits"
        );
        assert_eq!(take_left(&mut audio, 1.12, 5), vec![0.5; 5]);

        let mut audio = audio_queue();
        audio.push(0.0, std::iter::repeat_n(0.25, 200));
        audio.push(1.0, std::iter::repeat_n(0.75, 200));
        assert_eq!(
            take_left(&mut audio, 1.0, 5),
            vec![0.75; 5],
            "audio that is late is skipped"
        );
        assert_eq!(
            take_left(&mut audio, 1.05, 100),
            [vec![0.75; 95], vec![0.0; 5]].concat(),
            "silence follows the end"
        );
    }

    #[test]
    fn audio_keeps_gaps_between_packets() {
        let mut audio = audio_queue();
        audio.push(0.0, std::iter::repeat_n(0.5, 40));
        audio.push(0.2, std::iter::repeat_n(0.5, 40));
        assert_eq!(audio.seconds(), 0.4);
        audio.push(0.5, std::iter::repeat_n(0.5, 40));
        assert_eq!(audio.seconds(), 0.7);
    }

    #[test]
    fn late_frames_are_skipped_without_freezing_the_picture() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("test_data/red_then_blue.webm");
        let mut decoder = MediaDecoder::open(&path)?;
        let frame_seconds = decoder.video_frame_seconds;
        let mut next_time = |playing_position| {
            anyhow::Ok(
                decoder
                    .next_video(playing_position)?
                    .context("no frame")?
                    .time,
            )
        };

        let first = next_time(None)?;
        let position = first + frame_seconds * 3.5;
        let due = next_time(Some(position))?;
        assert!(
            due <= position && position < due + frame_seconds,
            "the frame of {position} is shown instead of {due}"
        );

        let overloaded = next_time(Some(f64::MAX))?;
        let skipped_seconds = MAX_CONSECUTIVE_LATE_FRAMES as f64 * frame_seconds;
        assert!(
            (overloaded - due - skipped_seconds - frame_seconds).abs() < frame_seconds / 2.0,
            "a frame is still shown when decoding can't keep up: {overloaded} after {due}"
        );
        Ok(())
    }

    #[test]
    fn large_frames_are_scaled_down_completely() -> Result<()> {
        let mut frame = frame::Video::new(format::Pixel::YUV420P, 3840, 2160);
        for (plane, value) in [(0, 235), (1, 128), (2, 128)] {
            frame.data_mut(plane).fill(value);
        }
        let image = Scaler::new(ScalerKey::new(&frame))?.convert(&frame)?;
        let size = image.size(0);
        assert_eq!((size.width.0, size.height.0), (2560, 1440));
        let pixels = image.as_bytes(0).context("no pixels")?;
        assert!(
            pixels.iter().all(|channel| *channel >= 250),
            "every row is converted to white"
        );
        Ok(())
    }

    #[test]
    fn decodes_audio_from_the_seek_position() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("test_data/red_then_blue.webm");
        let mut decoder = MediaDecoder::open(&path)?;
        decoder.seek(1.0)?;
        let (start, mut samples) = decoder.next_audio(44_100)?.context("no audio")?;
        assert!((0.9..=1.05).contains(&start), "{start}");
        while let Some((_, more)) = decoder.next_audio(44_100)? {
            samples.extend(more);
        }
        let seconds = samples.len() as f64 / OUTPUT_CHANNELS as f64 / 44_100.0;
        assert!((seconds - (2.0 - start)).abs() < 0.05, "{seconds}");
        assert!(samples.iter().any(|sample| sample.abs() > 0.001));
        Ok(())
    }
}
