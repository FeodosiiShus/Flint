use std::path::Path;
use std::sync::{Arc, Once};

use anyhow::{Context as _, Result};
use futures::FutureExt as _;
use futures::future::BoxFuture;
use parking_lot::Mutex;

pub trait Recognizer: Send + Sync {
    /// Reads the model from disk, which takes a while.
    fn load(&self, model: &Path) -> Result<Box<dyn LoadedModel>>;
}

pub trait LoadedModel: Send + Sync {
    /// Recognizes 16 kHz mono samples; the model finds the language itself. The future does the
    /// work when it is polled, so it belongs on a background thread.
    fn transcribe(&self, samples: Vec<f32>) -> BoxFuture<'static, Result<String>>;
    /// Frees the model now, after a recognition that still runs.
    fn release(&self);
}

pub struct TranscribeCpp;

impl Recognizer for TranscribeCpp {
    fn load(&self, model: &Path) -> Result<Box<dyn LoadedModel>> {
        static LOGGING: Once = Once::new();
        LOGGING.call_once(transcribe_cpp::init_logging);
        let session = transcribe_cpp::Model::load(model)?.session()?;
        Ok(Box::new(Session(Arc::new(Mutex::new(Some(session))))))
    }
}

struct Session(Arc<Mutex<Option<transcribe_cpp::Session>>>);

impl LoadedModel for Session {
    fn transcribe(&self, samples: Vec<f32>) -> BoxFuture<'static, Result<String>> {
        let session = self.0.clone();
        async move {
            let result = session
                .lock()
                .as_mut()
                .context("the speech model was released")?
                .run(&samples, &transcribe_cpp::RunOptions::default())?;
            Ok(result.text.trim().to_string())
        }
        .boxed()
    }

    fn release(&self) {
        drop(self.0.lock().take());
    }
}
