use std::{
    io::{Read as _, Seek as _, SeekFrom},
    path::PathBuf,
    sync::Arc,
};

use anyhow::Result;
use fs::Fs;
use futures::StreamExt as _;
use serde::de::DeserializeOwned;

use crate::{harness::Harness, thread::AgentThread};

const SESSIONS_DIRECTORY: &str = ".omp/agent/sessions";
const SESSION_EXTENSION: &str = ".jsonl";

pub(crate) struct SessionFile {
    pub(super) fs: Arc<dyn Fs>,
    sessions_directory: PathBuf,
    session_suffix: String,
    session_directory: Option<PathBuf>,
    name: String,
    offset: u64,
}

pub(crate) struct AppendedLines {
    pub(crate) restarted: bool,
    text: Vec<u8>,
}

impl AppendedLines {
    pub(crate) fn parsed<Line: DeserializeOwned>(&self) -> impl Iterator<Item = Line> {
        self.text
            .split(|byte| *byte == b'\n')
            .filter_map(|line| serde_json::from_slice(line).ok())
    }
}

impl AgentThread {
    pub(crate) fn omp_session_file(&self, name: String) -> Option<SessionFile> {
        if self.harness != Harness::Omp {
            return None;
        }
        Some(SessionFile {
            fs: self.fs.clone()?,
            sessions_directory: self.launcher.home_directory().join(SESSIONS_DIRECTORY),
            session_suffix: format!("_{}", self.session_id.as_ref()?.0),
            session_directory: None,
            name,
            offset: 0,
        })
    }
}

impl SessionFile {
    pub(super) fn beside(&self, name: &str) -> Option<PathBuf> {
        Some(self.session_directory.as_ref()?.join(name))
    }

    pub(crate) async fn read_appended(&mut self) -> Result<Option<AppendedLines>> {
        if self.session_directory.is_none() {
            self.session_directory = self.find_session_directory().await;
        }
        let Some(path) = self.beside(&self.name) else {
            return Ok(None);
        };
        let Some(metadata) = self.fs.metadata(&path).await? else {
            return Ok(None);
        };
        let restarted = metadata.len < self.offset;
        if restarted {
            self.offset = 0;
        } else if metadata.len == self.offset {
            return Ok(None);
        }
        let mut file = self.fs.open_sync(&path).await?;
        file.seek(SeekFrom::Start(self.offset))?;
        let mut text = Vec::new();
        file.read_to_end(&mut text)?;
        let complete = text
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |newline| newline + 1);
        text.truncate(complete);
        self.offset += complete as u64;
        Ok(Some(AppendedLines { restarted, text }))
    }

    async fn find_session_directory(&self) -> Option<PathBuf> {
        let mut folders = self.fs.read_dir(&self.sessions_directory).await.ok()?;
        while let Some(folder) = folders.next().await {
            let Ok(folder) = folder else {
                continue;
            };
            let Ok(mut sessions) = self.fs.read_dir(&folder).await else {
                continue;
            };
            while let Some(session) = sessions.next().await {
                let Ok(session) = session else {
                    continue;
                };
                let directory_name = session
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(|name| name.strip_suffix(SESSION_EXTENSION).unwrap_or(name))
                    .filter(|name| name.ends_with(&self.session_suffix));
                if let Some(directory_name) = directory_name {
                    return Some(folder.join(directory_name));
                }
            }
        }
        None
    }
}
