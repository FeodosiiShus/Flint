//! Dictation without any UI: recording, the speech model's file and recognition.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]

#[cfg(any(test, feature = "test-support"))]
pub mod fake;
mod microphone;
mod model;
mod pieces;
mod recognizer;
mod resample;
mod service;
mod system;
#[cfg(test)]
mod tests;

pub use microphone::{Captured, Microphone, Recording, SystemMicrophone};
pub use model::{ModelFile, parakeet};
pub use recognizer::{LoadedModel, Recognizer, TranscribeCpp};
pub use service::{Status, VoiceInput};

use std::fmt;
use std::sync::Arc;

/// What records and what recognises; tests put fakes here.
#[derive(Clone)]
pub struct Backends {
    pub microphone: Arc<dyn Microphone>,
    pub recognizer: Arc<dyn Recognizer>,
}

/// Why dictation could not do what was asked. The text is what the user reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceError {
    UnsupportedSystem,
    PermissionDenied,
    NoMicrophone,
    Microphone(String),
    Silence,
    NothingRecognized,
    Download(String),
    Model(String),
}

impl fmt::Display for VoiceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSystem => {
                formatter.write_str("Voice input needs macOS 13.3 or newer.")
            }
            Self::PermissionDenied => formatter.write_str(
                "Flint may not use the microphone. Allow it in System Settings › Privacy & Security › Microphone.",
            ),
            Self::NoMicrophone => {
                formatter.write_str("No microphone found. Connect one and try again.")
            }
            Self::Microphone(reason) => write!(formatter, "The microphone stopped: {reason}"),
            Self::Silence => formatter.write_str(
                "Only silence was recorded. Check the microphone, and that Flint may use it in System Settings › Privacy & Security › Microphone.",
            ),
            Self::NothingRecognized => formatter.write_str("No speech was recognized."),
            Self::Download(reason) => {
                write!(formatter, "The speech model was not downloaded: {reason}")
            }
            Self::Model(reason) => write!(
                formatter,
                "The speech model did not work: {reason}. You can delete it with a right click on the microphone and download it again."
            ),
        }
    }
}

impl std::error::Error for VoiceError {}
