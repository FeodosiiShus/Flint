//! The speech model's file: where it is kept, its download and its removal.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context as _, Result, bail};
use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient, HttpRequestExt as _, RedirectPolicy, Request, StatusCode};
use sha2::{Digest as _, Sha256};

const CHUNK: usize = 256 * 1024;

#[derive(Clone, Debug)]
pub struct ModelFile {
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub path: PathBuf,
}

/// Parakeet TDT 0.6B v3 by NVIDIA under CC-BY-4.0, in the 8-bit form that the authors of
/// transcribe.cpp publish, pinned to one revision.
pub fn parakeet() -> ModelFile {
    const REVISION: &str = "d8d8c32cb2017c57e5307767343e97870f8a7f53";
    const NAME: &str = "parakeet-tdt-0.6b-v3-Q8_0.gguf";
    ModelFile {
        url: format!(
            "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf/resolve/{REVISION}/{NAME}"
        ),
        sha256: "5859f77944efcd8eafa23a6350731960b2b55b2203df51f319665c807d802cc7".into(),
        size: 739_508_576,
        path: paths::data_dir().join("voice_models").join(NAME),
    }
}

impl ModelFile {
    /// The file only gets its name once its checksum matched, so its size is enough here.
    pub fn is_downloaded(&self) -> bool {
        fs::metadata(&self.path).is_ok_and(|metadata| metadata.len() == self.size)
    }

    fn partial_path(&self) -> PathBuf {
        self.path.with_extension("part")
    }

    pub fn delete(&self) -> Result<()> {
        for path in [&self.path, &self.partial_path()] {
            match fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("deleting {}", path.display()));
                }
            }
        }
        Ok(())
    }

    /// Continues an interrupted download where it stopped.
    pub(crate) async fn download(
        &self,
        http: Arc<dyn HttpClient>,
        received: Arc<AtomicU64>,
    ) -> Result<()> {
        let partial = self.partial_path();
        let folder = self.path.parent().context("the model has no folder")?;
        fs::create_dir_all(folder)?;
        let mut hash = Sha256::new();
        let mut length = hash_file(&partial, &mut hash)?;
        if length >= self.size {
            length = 0;
        }
        let mut request = Request::get(&self.url).follow_redirects(RedirectPolicy::FollowAll);
        if length > 0 {
            request = request.header("Range", format!("bytes={length}-"));
        }
        let mut response = http.send(request.body(AsyncBody::empty())?).await?;
        let resumes = length > 0 && response.status() == StatusCode::PARTIAL_CONTENT;
        if !resumes {
            if !response.status().is_success() {
                bail!("the server answered {}", response.status());
            }
            hash = Sha256::new();
            length = 0;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumes)
            .truncate(!resumes)
            .open(&partial)?;
        let mut chunk = vec![0; CHUNK];
        loop {
            received.store(length, Ordering::Relaxed);
            let count = response.body_mut().read(&mut chunk).await?;
            if count == 0 {
                break;
            }
            let bytes = &chunk[..count];
            file.write_all(bytes)?;
            hash.update(bytes);
            length += count as u64;
            if length > self.size {
                break;
            }
        }
        file.sync_all()?;
        drop(file);
        if length < self.size {
            bail!("the connection ended early; the next try continues it");
        }
        if length > self.size || hex(&hash.finalize()) != self.sha256 {
            fs::remove_file(&partial)?;
            bail!("the file is damaged");
        }
        fs::rename(&partial, &self.path)?;
        Ok(())
    }
}

fn hash_file(path: &PathBuf, hash: &mut Sha256) -> Result<u64> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error.into()),
    };
    let mut chunk = vec![0; CHUNK];
    let mut length = 0;
    loop {
        let count = file.read(&mut chunk)?;
        if count == 0 {
            return Ok(length);
        }
        hash.update(&chunk[..count]);
        length += count as u64;
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
