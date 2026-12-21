#![allow(clippy::undocumented_unsafe_blocks)]

use std::path::PathBuf;

use gpui::SharedString;

#[derive(Clone, Debug, PartialEq)]
pub enum PlaybackStatus {
    Loading,
    Ready,
    Failed(SharedString),
}

#[cfg(target_os = "macos")]
pub type VideoFrame = core_video::pixel_buffer::CVPixelBuffer;
#[cfg(not(target_os = "macos"))]
pub type VideoFrame = ();

pub trait VideoBackend {
    fn status(&self) -> PlaybackStatus;
    fn duration(&self) -> Option<f64>;
    fn current_time(&self) -> f64;
    fn is_playing(&self) -> bool;
    fn frame(&self) -> Option<VideoFrame>;
    fn play(&mut self);
    fn pause(&mut self);
    fn seek(&mut self, seconds: f64);
    fn poll(&mut self);
    fn needs_animation_frame(&self) -> bool;
}

#[cfg(target_os = "macos")]
use std::path::Path;
#[cfg(target_os = "macos")]
use std::ptr;

#[cfg(target_os = "macos")]
use core_foundation::base::TCFType;
#[cfg(target_os = "macos")]
use core_video::pixel_buffer::{
    CVPixelBuffer, CVPixelBufferRef, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
};
#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2::runtime::AnyObject;
#[cfg(target_os = "macos")]
use objc2::{AnyThread, MainThreadMarker};
#[cfg(target_os = "macos")]
use objc2_av_foundation::{
    AVPlayer, AVPlayerItem, AVPlayerItemStatus, AVPlayerItemVideoOutput, AVPlayerTimeControlStatus,
};
#[cfg(target_os = "macos")]
use objc2_core_media::CMTime;
#[cfg(target_os = "macos")]
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL, ns_string};

#[cfg(target_os = "macos")]
const TIME_SCALE: i32 = 600;
#[cfg(target_os = "macos")]
const REPLAY_THRESHOLD_SECONDS: f64 = 0.05;
#[cfg(target_os = "macos")]
const SETTLE_FRAMES: u32 = 60;

#[cfg(target_os = "macos")]
fn cm_time(seconds: f64) -> CMTime {
    unsafe { CMTime::with_seconds(seconds, TIME_SCALE) }
}

#[cfg(target_os = "macos")]
struct FailedVideoBackend {
    status: PlaybackStatus,
}

#[cfg(target_os = "macos")]
impl VideoBackend for FailedVideoBackend {
    fn status(&self) -> PlaybackStatus {
        self.status.clone()
    }

    fn duration(&self) -> Option<f64> {
        None
    }

    fn current_time(&self) -> f64 {
        0.0
    }

    fn is_playing(&self) -> bool {
        false
    }

    fn frame(&self) -> Option<VideoFrame> {
        None
    }

    fn play(&mut self) {}

    fn pause(&mut self) {}

    fn seek(&mut self, _seconds: f64) {}

    fn poll(&mut self) {}

    fn needs_animation_frame(&self) -> bool {
        false
    }
}

#[cfg(target_os = "macos")]
fn failed_backend(message: &'static str) -> Box<dyn VideoBackend> {
    Box::new(FailedVideoBackend {
        status: PlaybackStatus::Failed(SharedString::new_static(message)),
    })
}

#[cfg(target_os = "macos")]
struct AvFoundationVideoBackend {
    player: Retained<AVPlayer>,
    item: Retained<AVPlayerItem>,
    output: Retained<AVPlayerItemVideoOutput>,
    status: PlaybackStatus,
    duration: Option<f64>,
    current_time: f64,
    playing: bool,
    frame: Option<VideoFrame>,
    pending_frames: u32,
}

#[cfg(target_os = "macos")]
impl AvFoundationVideoBackend {
    fn new(path: &Path, mtm: MainThreadMarker) -> Option<Self> {
        let path_text = path.to_string_lossy();
        let path_string = NSString::from_str(&path_text);
        let url = NSURL::fileURLWithPath(&path_string);
        let item = unsafe { AVPlayerItem::playerItemWithURL(&url, mtm) };

        let pixel_format =
            NSNumber::numberWithUnsignedInt(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
        let metal_compatibility = NSNumber::numberWithBool(true);
        let values: [Retained<AnyObject>; 2] = [pixel_format.into(), metal_compatibility.into()];
        let attributes = NSDictionary::<NSString, AnyObject>::from_retained_objects(
            &[
                ns_string!("PixelFormatType"),
                ns_string!("MetalCompatibility"),
            ],
            &values,
        );
        let output = unsafe {
            AVPlayerItemVideoOutput::initWithPixelBufferAttributes(
                AVPlayerItemVideoOutput::alloc(),
                Some(&*attributes),
            )
        };
        unsafe { item.addOutput(&output) };
        let player = unsafe { AVPlayer::playerWithPlayerItem(Some(&*item), mtm) };
        if unsafe { item.status() } == AVPlayerItemStatus::Failed {
            return None;
        }

        Some(Self {
            player,
            item,
            output,
            status: PlaybackStatus::Loading,
            duration: None,
            current_time: 0.0,
            playing: false,
            frame: None,
            pending_frames: 0,
        })
    }

    fn capture_frame(&mut self) {
        let item_time = unsafe { self.player.currentTime() };
        if !unsafe { self.output.hasNewPixelBufferForItemTime(item_time) } {
            return;
        }
        let Some(buffer) = (unsafe {
            self.output
                .copyPixelBufferForItemTime_itemTimeForDisplay(item_time, ptr::null_mut())
        }) else {
            return;
        };
        let raw_pointer = Retained::into_raw(buffer);
        let reference: CVPixelBufferRef = raw_pointer.cast();
        let pixel_buffer = unsafe { CVPixelBuffer::wrap_under_create_rule(reference) };
        self.frame = Some(pixel_buffer);
        if !self.playing {
            self.pending_frames = 0;
        }
    }

    fn update_playing(&mut self) {
        if self.playing
            && self
                .duration
                .is_some_and(|duration| self.current_time >= duration - REPLAY_THRESHOLD_SECONDS)
            && unsafe { self.player.timeControlStatus() } == AVPlayerTimeControlStatus::Paused
        {
            self.playing = false;
        }
    }
}

#[cfg(target_os = "macos")]
impl VideoBackend for AvFoundationVideoBackend {
    fn status(&self) -> PlaybackStatus {
        self.status.clone()
    }

    fn duration(&self) -> Option<f64> {
        self.duration
    }

    fn current_time(&self) -> f64 {
        self.current_time
    }

    fn is_playing(&self) -> bool {
        self.playing
    }

    fn frame(&self) -> Option<VideoFrame> {
        self.frame.clone()
    }

    fn play(&mut self) {
        if matches!(&self.status, PlaybackStatus::Failed(_)) {
            return;
        }
        if let Some(duration) = self.duration {
            if self.current_time >= duration - REPLAY_THRESHOLD_SECONDS {
                self.seek(0.0);
            }
        }
        unsafe { self.player.play() };
        self.playing = true;
    }

    fn pause(&mut self) {
        unsafe { self.player.pause() };
        self.playing = false;
    }

    fn seek(&mut self, seconds: f64) {
        if matches!(&self.status, PlaybackStatus::Failed(_)) {
            return;
        }
        let requested = if seconds.is_finite() {
            seconds.max(0.0)
        } else if seconds > 0.0 {
            self.duration.unwrap_or(0.0)
        } else {
            0.0
        };
        let clamped = match self.duration {
            Some(duration) => requested.min(duration),
            None => requested,
        };
        let time = cm_time(clamped);
        let zero = unsafe { objc2_core_media::kCMTimeZero };
        unsafe {
            self.player
                .seekToTime_toleranceBefore_toleranceAfter(time, zero, zero);
            self.output
                .requestNotificationOfMediaDataChangeWithAdvanceInterval(0.0);
        }
        self.current_time = clamped;
        self.pending_frames = self.pending_frames.max(SETTLE_FRAMES);
    }

    fn poll(&mut self) {
        let item_status = unsafe { self.item.status() };
        if item_status == AVPlayerItemStatus::Failed {
            self.status =
                PlaybackStatus::Failed(SharedString::new_static("Could not play this video."));
            self.playing = false;
            self.pending_frames = 0;
            return;
        }
        if item_status != AVPlayerItemStatus::ReadyToPlay {
            self.status = PlaybackStatus::Loading;
            return;
        }
        if self.status != PlaybackStatus::Ready {
            self.status = PlaybackStatus::Ready;
            self.pending_frames = self.pending_frames.max(SETTLE_FRAMES);
        }
        let duration_seconds = unsafe { self.item.duration().seconds() };
        if duration_seconds.is_finite() && duration_seconds > 0.0 {
            self.duration = Some(duration_seconds);
        }
        let current_seconds = unsafe { self.player.currentTime().seconds() };
        if current_seconds.is_finite() {
            self.current_time = current_seconds.max(0.0);
        }
        self.update_playing();
        self.capture_frame();
        self.pending_frames = self.pending_frames.saturating_sub(1);
    }

    fn needs_animation_frame(&self) -> bool {
        self.status == PlaybackStatus::Loading || self.playing || self.pending_frames > 0
    }
}

#[cfg(target_os = "macos")]
impl Drop for AvFoundationVideoBackend {
    fn drop(&mut self) {
        unsafe { self.player.pause() };
    }
}

#[cfg(not(target_os = "macos"))]
struct UnsupportedVideoBackend;

#[cfg(not(target_os = "macos"))]
impl VideoBackend for UnsupportedVideoBackend {
    fn status(&self) -> PlaybackStatus {
        PlaybackStatus::Failed(SharedString::new_static(
            "Video playback is only supported on macOS.",
        ))
    }

    fn duration(&self) -> Option<f64> {
        None
    }

    fn current_time(&self) -> f64 {
        0.0
    }

    fn is_playing(&self) -> bool {
        false
    }

    fn frame(&self) -> Option<VideoFrame> {
        None
    }

    fn play(&mut self) {}

    fn pause(&mut self) {}

    fn seek(&mut self, _seconds: f64) {}

    fn poll(&mut self) {}

    fn needs_animation_frame(&self) -> bool {
        false
    }
}

#[cfg(target_os = "macos")]
pub fn create_video_backend(path: Option<PathBuf>) -> Box<dyn VideoBackend> {
    let Some(path) = path else {
        return failed_backend("Video playback is only available for local files.");
    };
    if !path.is_file() {
        return failed_backend("Video file not found.");
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return failed_backend("Video playback must start on the main thread.");
    };
    match AvFoundationVideoBackend::new(&path, mtm) {
        Some(backend) => Box::new(backend),
        None => failed_backend("Could not play this video."),
    }
}

#[cfg(not(target_os = "macos"))]
pub fn create_video_backend(_path: Option<PathBuf>) -> Box<dyn VideoBackend> {
    Box::new(UnsupportedVideoBackend)
}
