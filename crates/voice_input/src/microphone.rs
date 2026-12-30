use std::sync::Arc;
use std::sync::mpsc;

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use parking_lot::Mutex;

use crate::VoiceError;
use crate::system;

/// Longer recordings are cut here, which bounds the memory they take.
const MAX_SECONDS: usize = 10 * 60;

/// What was recorded: mono samples between -1 and 1.
pub struct Captured {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

pub trait Microphone: Send + Sync {
    /// Whether recording can work at all on this computer, and is allowed.
    fn check(&self) -> Result<(), VoiceError>;
    /// Starts recording without blocking; later failures come from [`Recording::failure`].
    fn start(&self) -> Result<Box<dyn Recording>, VoiceError>;
}

/// A running recording; dropping it stops it and forgets the audio.
pub trait Recording {
    /// The loudness of the last moment, between 0 and 1.
    fn level(&self) -> f32;
    /// Whether audio arrives; a device takes a moment to open, and what is said before is lost.
    fn is_live(&self) -> bool;
    fn failure(&self) -> Option<VoiceError>;
    fn captured_since(&self, offset: usize) -> Captured;
    fn finish(self: Box<Self>) -> Result<Captured, VoiceError>;
}

pub struct SystemMicrophone;

#[derive(Default)]
struct Buffer {
    samples: Vec<f32>,
    sample_rate: u32,
    level: f32,
    failure: Option<VoiceError>,
}

impl Microphone for SystemMicrophone {
    fn check(&self) -> Result<(), VoiceError> {
        system::check()
    }

    fn start(&self) -> Result<Box<dyn Recording>, VoiceError> {
        let buffer = Arc::new(Mutex::new(Buffer::default()));
        let (stop, stopped) = mpsc::channel::<()>();
        // The stream is bound to its thread, and opening a device can take a while.
        std::thread::Builder::new()
            .name("voice-input".into())
            .spawn({
                let buffer = buffer.clone();
                move || match open_stream(&buffer) {
                    Ok(stream) => {
                        // Returns once the recording, and with it the sender, is dropped.
                        stopped.recv().ok();
                        drop(stream);
                    }
                    Err(error) => buffer.lock().failure = Some(error),
                }
            })
            .map_err(|error| VoiceError::Microphone(error.to_string()))?;
        Ok(Box::new(SystemRecording {
            buffer,
            _stop: stop,
        }))
    }
}

struct SystemRecording {
    buffer: Arc<Mutex<Buffer>>,
    _stop: mpsc::Sender<()>,
}

impl Recording for SystemRecording {
    fn level(&self) -> f32 {
        self.buffer.lock().level
    }

    fn is_live(&self) -> bool {
        !self.buffer.lock().samples.is_empty()
    }

    fn failure(&self) -> Option<VoiceError> {
        self.buffer.lock().failure.clone()
    }

    fn captured_since(&self, offset: usize) -> Captured {
        let buffer = self.buffer.lock();
        let from = offset.min(buffer.samples.len());
        Captured {
            samples: buffer.samples[from..].to_vec(),
            sample_rate: buffer.sample_rate,
        }
    }

    fn finish(self: Box<Self>) -> Result<Captured, VoiceError> {
        let mut buffer = self.buffer.lock();
        if let Some(failure) = buffer.failure.clone() {
            return Err(failure);
        }
        Ok(Captured {
            samples: std::mem::take(&mut buffer.samples),
            sample_rate: buffer.sample_rate,
        })
    }
}

fn open_stream(buffer: &Arc<Mutex<Buffer>>) -> Result<cpal::Stream, VoiceError> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or(VoiceError::NoMicrophone)?;
    let supported = device.default_input_config().map_err(|error| {
        log::warn!("the microphone has no usable configuration: {error}");
        VoiceError::NoMicrophone
    })?;
    buffer.lock().sample_rate = supported.sample_rate().0;
    let format = supported.sample_format();
    let config = supported.into();
    let stream = match format {
        cpal::SampleFormat::F32 => input_stream::<f32>(&device, &config, buffer),
        cpal::SampleFormat::I16 => input_stream::<i16>(&device, &config, buffer),
        cpal::SampleFormat::I32 => input_stream::<i32>(&device, &config, buffer),
        cpal::SampleFormat::U16 => input_stream::<u16>(&device, &config, buffer),
        cpal::SampleFormat::U8 => input_stream::<u8>(&device, &config, buffer),
        other => Err(VoiceError::Microphone(format!(
            "unsupported audio format {other}"
        ))),
    }?;
    stream
        .play()
        .map_err(|error| VoiceError::Microphone(error.to_string()))?;
    Ok(stream)
}

fn input_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    buffer: &Arc<Mutex<Buffer>>,
) -> Result<cpal::Stream, VoiceError>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    let captured = buffer.clone();
    let failed = buffer.clone();
    device
        .build_input_stream(
            config,
            move |input: &[T], _: &cpal::InputCallbackInfo| {
                append(&mut captured.lock(), input, channels)
            },
            move |error| {
                failed.lock().failure = Some(VoiceError::Microphone(error.to_string()));
            },
            None,
        )
        .map_err(|error| VoiceError::Microphone(error.to_string()))
}

fn append<T>(buffer: &mut Buffer, input: &[T], channels: usize)
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let limit = buffer.sample_rate as usize * MAX_SECONDS;
    let mut energy = 0.;
    let mut frames = 0;
    for frame in input.chunks_exact(channels) {
        let sum: f32 = frame
            .iter()
            .map(|sample| <f32 as cpal::FromSample<T>>::from_sample_(*sample))
            .sum();
        let sample = sum / channels as f32;
        energy += sample * sample;
        frames += 1;
        if buffer.samples.len() < limit {
            buffer.samples.push(sample);
        }
    }
    if frames > 0 {
        buffer.level = (energy / frames as f32).sqrt().min(1.);
    }
}
