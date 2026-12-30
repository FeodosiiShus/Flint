use std::path::Path;
use std::sync::{Arc, Once};

use anyhow::Result;
use futures::FutureExt as _;
use futures::future::BoxFuture;
use parking_lot::Mutex;

pub trait Recognizer: Send + Sync {
    /// Reads the model from disk, which takes a while.
    fn load(&self, model: &Path) -> BoxFuture<'static, Result<Box<dyn LoadedModel>>>;
}

pub trait LoadedModel: Send + Sync {
    /// Recognizes 16 kHz mono samples; the model finds the language itself. The future does the
    /// work when it is polled, so it belongs on a background thread.
    fn transcribe(&self, samples: Vec<f32>) -> BoxFuture<'static, Result<String>>;
}

pub struct TranscribeCpp;

impl Recognizer for TranscribeCpp {
    fn load(&self, model: &Path) -> BoxFuture<'static, Result<Box<dyn LoadedModel>>> {
        static LOGGING: Once = Once::new();
        LOGGING.call_once(transcribe_cpp::init_logging);
        let model = model.to_path_buf();
        async move {
            let session = transcribe_cpp::Model::load(&model)?.session()?;
            Ok(Box::new(Session(Arc::new(Mutex::new(session)))) as Box<dyn LoadedModel>)
        }
        .boxed()
    }
}

struct Session(Arc<Mutex<transcribe_cpp::Session>>);

impl LoadedModel for Session {
    fn transcribe(&self, samples: Vec<f32>) -> BoxFuture<'static, Result<String>> {
        let session = self.0.clone();
        async move {
            let result = session
                .lock()
                .run(&samples, &transcribe_cpp::RunOptions::default())?;
            Ok(result.text.trim().to_string())
        }
        .boxed()
    }
}
