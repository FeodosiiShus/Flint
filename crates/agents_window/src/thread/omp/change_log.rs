use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context as _, Result};
use async_compression::futures::bufread::GzipDecoder;
use futures::AsyncReadExt as _;
use gpui::{AppContext as _, Context, Task};
use serde::{Deserialize, Deserializer};
use util::ResultExt as _;

use super::session_file::SessionFile;
use crate::thread::{AgentThread, FileDiff, hash_of};

const CHANGE_LOG: &str = "changes.jsonl";
const TEXTS_DIRECTORY: &str = "blobs";
const CHANGE: &str = "change";
const FILE_TOOLS: [&str; 3] = ["edit", "write", "ast_edit"];
const READ_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(in crate::thread) struct FollowedChanges {
    log: Option<ChangeLog>,
    is_behind: bool,
    is_reading: bool,
    _reader: Option<Task<()>>,
}

impl FollowedChanges {
    pub(in crate::thread) fn fall_behind(&mut self) {
        self.is_behind = true;
    }
}

#[derive(Default)]
pub(in crate::thread) struct RecordedChanges {
    pub(in crate::thread) files: Vec<RecordedFile>,
    known_paths: HashSet<PathBuf>,
}

impl RecordedChanges {
    pub(in crate::thread) fn knows(&self, path: &Path) -> bool {
        self.known_paths.contains(path)
    }
}

pub(in crate::thread) struct RecordedFile {
    pub(in crate::thread) diff: Arc<FileDiff>,
    pub(in crate::thread) writes: usize,
    /// The hashes of all the texts it was given, the last one included.
    pub(in crate::thread) written: Vec<u64>,
}

struct ChangeLog {
    source: SessionFile,
    folder: PathBuf,
    files: Vec<LoggedFile>,
    places: HashMap<PathBuf, usize>,
}

struct LoggedFile {
    diff: Arc<FileDiff>,
    exists: bool,
    writes: usize,
    written: Vec<u64>,
    is_listed: bool,
    is_readable: bool,
}

#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type")]
    kind: String,
    tool: Option<String>,
    path: Option<PathBuf>,
    #[serde(default, deserialize_with = "present")]
    base: Option<Option<String>>,
    gap: Option<Edit>,
    #[serde(default, deserialize_with = "present")]
    edit: Option<Option<Edit>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Edit {
    Blob(String),
    Hunks(Vec<(usize, usize, Vec<String>)>),
}

fn present<'de, Value, Source>(source: Source) -> Result<Option<Value>, Source::Error>
where
    Value: Deserialize<'de>,
    Source: Deserializer<'de>,
{
    Value::deserialize(source).map(Some)
}

struct ChangedText {
    before: Option<String>,
    after: Option<String>,
}

impl LoggedFile {
    fn text(&self) -> Option<&str> {
        self.exists.then_some(self.diff.new_text.as_str())
    }

    fn write(&mut self, after: Option<String>) {
        self.exists = after.is_some();
        let new_text = after.unwrap_or_default();
        self.written.push(hash_of(&new_text));
        match Arc::get_mut(&mut self.diff) {
            Some(diff) => diff.new_text = new_text,
            None => {
                self.diff = Arc::new(FileDiff {
                    path: self.diff.path.clone(),
                    old_text: self.diff.old_text.clone(),
                    new_text,
                });
            }
        }
    }
}

impl ChangeLog {
    fn new(source: SessionFile, folder: PathBuf) -> Self {
        Self {
            source,
            folder,
            files: Vec::new(),
            places: HashMap::new(),
        }
    }

    async fn read_appended(&mut self) -> Result<Option<RecordedChanges>> {
        let Some(appended) = self.source.read_appended().await? else {
            return Ok(None);
        };
        if appended.restarted {
            self.files.clear();
            self.places.clear();
        }
        for record in appended.parsed::<Record>() {
            if record.kind == CHANGE {
                self.note(record).await;
            }
        }
        Ok(Some(self.recorded()))
    }

    async fn note(&mut self, record: Record) {
        let Some(path) = &record.path else {
            return;
        };
        let place = self.places.get(path).copied();
        let known = place
            .and_then(|place| self.files.get(place))
            .filter(|file| file.is_readable);
        let is_known = known.is_some();
        let text = self
            .changed_text(known, &record)
            .await
            .with_context(|| format!("reading what omp changed in {}", path.display()))
            .log_err();
        let is_listed = path.starts_with(&self.folder)
            || record
                .tool
                .as_deref()
                .is_some_and(|tool| FILE_TOOLS.contains(&tool));
        let is_readable = text.is_some();
        let (before, after) = text.map_or((None, None), |text| (text.before, text.after));
        if is_known && let Some(file) = place.and_then(|place| self.files.get_mut(place)) {
            file.write(after);
            file.writes += 1;
            file.is_listed |= is_listed;
            file.is_readable = is_readable;
            return;
        }
        let file = LoggedFile {
            exists: after.is_some(),
            written: vec![hash_of(after.as_deref().unwrap_or_default())],
            diff: Arc::new(FileDiff {
                path: path.clone(),
                old_text: before,
                new_text: after.unwrap_or_default(),
            }),
            writes: 1,
            is_listed,
            is_readable,
        };
        match place.and_then(|place| self.files.get_mut(place)) {
            Some(unreadable) => *unreadable = file,
            None => {
                self.places.insert(path.clone(), self.files.len());
                self.files.push(file);
            }
        }
    }

    async fn changed_text(
        &self,
        known: Option<&LoggedFile>,
        record: &Record,
    ) -> Result<ChangedText> {
        let mut before = match &record.base {
            Some(Some(text)) => Some(Cow::Owned(self.whole_text(text).await?)),
            Some(None) => None,
            None => known
                .context("its text before the change is not known")?
                .text()
                .map(Cow::Borrowed),
        };
        if let Some(gap) = &record.gap {
            before = self.edited(before.as_deref(), gap).await?.map(Cow::Owned);
        }
        let after = match record.edit.as_ref().context("the change has no edit")? {
            Some(edit) => self.edited(before.as_deref(), edit).await?,
            None => None,
        };
        Ok(ChangedText {
            before: before.filter(|_| known.is_none()).map(Cow::into_owned),
            after,
        })
    }

    async fn edited(&self, text: Option<&str>, edit: &Edit) -> Result<Option<String>> {
        match edit {
            Edit::Blob(name) => {
                let json = self.whole_text(name).await?;
                let hunks: Vec<(usize, usize, Vec<String>)> =
                    serde_json::from_str(&json).context("the change blob is not line hunks")?;
                with_hunks(text, &hunks).context("the edit does not fit the text before it")
            }
            Edit::Hunks(hunks) => {
                with_hunks(text, hunks).context("the edit does not fit the text before it")
            }
        }
    }

    async fn whole_text(&self, name: &str) -> Result<String> {
        let path = self
            .source
            .beside(TEXTS_DIRECTORY)
            .context("the session has no folder")?
            .join(name);
        let compressed = self.source.fs.load_bytes(&path).await?;
        let mut text = String::new();
        GzipDecoder::new(compressed.as_slice())
            .read_to_string(&mut text)
            .await?;
        Ok(text)
    }

    fn recorded(&self) -> RecordedChanges {
        let readable = || self.files.iter().filter(|file| file.is_readable);
        RecordedChanges {
            files: readable()
                .filter(|file| file.is_listed && file.diff.old_text.as_deref() != file.text())
                .map(|file| RecordedFile {
                    diff: file.diff.clone(),
                    writes: file.writes,
                    written: file.written.clone(),
                })
                .collect(),
            known_paths: readable().map(|file| file.diff.path.clone()).collect(),
        }
    }
}

fn with_hunks(text: Option<&str>, hunks: &[(usize, usize, Vec<String>)]) -> Option<Option<String>> {
    let lines = match text {
        None => Vec::new(),
        Some(text) => text.split('\n').collect::<Vec<_>>(),
    };
    let mut edited = Vec::with_capacity(lines.len());
    let mut position = 0;
    for (start, removed, added) in hunks {
        edited.extend(lines.get(position..*start)?);
        edited.extend(added.iter().map(String::as_str));
        position = start.checked_add(*removed)?;
    }
    edited.extend(lines.get(position..)?);
    Some(if edited.is_empty() {
        None
    } else {
        Some(edited.join("\n"))
    })
}

impl AgentThread {
    pub(in crate::thread) fn follow_change_log(&mut self, cx: &mut Context<Self>) {
        if !self.followed_changes.is_behind || self.followed_changes.is_reading {
            return;
        }
        let log = self.followed_changes.log.take().or_else(|| {
            let source = self.omp_session_file(CHANGE_LOG.to_string())?;
            Some(ChangeLog::new(source, self.directory.clone()))
        });
        let Some(mut log) = log else {
            return;
        };
        self.followed_changes.is_behind = false;
        self.followed_changes.is_reading = true;
        self.followed_changes._reader = Some(cx.spawn(async move |this, cx| {
            let mut was_working = false;
            loop {
                let (read_log, changes) = cx
                    .background_spawn(async move {
                        let changes = log.read_appended().await.log_err().flatten();
                        (log, changes)
                    })
                    .await;
                log = read_log;
                let is_followed = this.update(cx, |this, cx| {
                    if let Some(changes) = changes {
                        this.recorded_changes = changes;
                        this.refresh_changed_files(cx);
                    }
                });
                if is_followed.is_err() {
                    return;
                }
                cx.background_executor().timer(READ_INTERVAL).await;
                let Ok((is_behind, is_working)) = this.update(cx, |this, _| {
                    (
                        std::mem::take(&mut this.followed_changes.is_behind),
                        this.has_unfinished_subagents(),
                    )
                }) else {
                    break;
                };
                // Nothing tells of what a subagent in the background writes, so the log is read
                // as long as one works, and once after the last has finished.
                if !(is_behind || is_working || was_working) {
                    break;
                }
                was_working = is_working;
            }
            this.update(cx, |this, _| {
                this.followed_changes.log = Some(log);
                this.followed_changes.is_reading = false;
            })
            .ok();
        }));
    }
}

#[cfg(test)]
mod tests;
