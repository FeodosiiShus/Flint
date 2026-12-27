//! What the user saved, kept on disk so that it can be given back after another program wrote
//! over it, also when the tab is closed or Flint was restarted.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]

use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// As the Local History of IntelliJ keeps it by default.
pub const RETENTION: Duration = Duration::from_secs(5 * 24 * 60 * 60);
pub const SIZE_LIMIT: u64 = 200 * 1024 * 1024;
/// Saves that follow each other sooner than this are one version.
const ONE_VERSION: Duration = Duration::from_secs(10);
/// Marks a version that another program wrote over and the user has not dealt with.
const OVERWRITTEN: &str = "overwritten";
const KEPT: &str = "version";
const PATH_FILE: &str = "path";

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Texts {
    /// The file before the user's edits.
    pub before: String,
    /// The file as the user saved it.
    pub saved: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    location: PathBuf,
    pub saved_at: SystemTime,
    pub is_overwritten: bool,
    size: u64,
}

impl Version {
    pub fn texts(&self) -> Result<Texts> {
        let bytes = fs::read(&self.location)
            .with_context(|| format!("reading the version {:?}", self.location))?;
        Ok(serde_json::from_slice(&zstd::decode_all(
            bytes.as_slice(),
        )?)?)
    }

    /// Keeps the version until the user has dealt with it.
    pub fn mark_overwritten(&mut self) -> Result<()> {
        let marked = self.location.with_extension(OVERWRITTEN);
        fs::rename(&self.location, &marked)?;
        self.location = marked;
        self.is_overwritten = true;
        Ok(())
    }

    pub fn remove(self) -> Result<()> {
        fs::remove_file(&self.location)
            .with_context(|| format!("removing the version {:?}", self.location))
    }
}

/// Everything here blocks, so call it from the background.
pub struct History {
    directory: PathBuf,
    size_limit: u64,
    /// Pruning goes through the folders of all files, so one thread at a time.
    changing: Mutex<()>,
    is_kept: AtomicBool,
}

impl History {
    pub fn new(directory: PathBuf, size_limit: u64) -> Self {
        Self {
            directory,
            size_limit,
            changing: Mutex::new(()),
            is_kept: AtomicBool::new(true),
        }
    }

    /// Records a save of the file at `path`. The newest save is always there afterwards.
    pub fn record(&self, path: &Path, texts: &Texts, now: SystemTime) -> Result<()> {
        let _changing = self.lock();
        if !self.is_kept.load(Ordering::SeqCst) {
            return Ok(());
        }
        let directory = self.directory_of(path);
        create_private_directory(&directory)?;
        // The directory is named by a digest, so the path is kept inside.
        write_private_file(
            &directory.join(PATH_FILE),
            path.as_os_str().as_encoded_bytes(),
        )?;
        // Within `ONE_VERSION` of the first of them, saves of the same edit replace each other.
        let replaced = self.versions(path)?.pop().filter(|newest| {
            !newest.is_overwritten
                && now
                    .duration_since(newest.saved_at)
                    .is_ok_and(|age| age < ONE_VERSION)
                && newest.texts().is_ok_and(|kept| kept.before == texts.before)
        });
        let saved_at = replaced.as_ref().map_or(now, |newest| newest.saved_at);
        let millis = saved_at.duration_since(UNIX_EPOCH)?.as_millis();
        let location = match &replaced {
            Some(newest) => newest.location.clone(),
            None => unused_location(&directory, millis),
        };
        let bytes = zstd::encode_all(serde_json::to_vec(texts)?.as_slice(), 0)?;
        write_private_file(&location, &bytes)?;
        self.prune_locked(now)
    }

    /// The files that have versions.
    pub fn paths(&self) -> Result<Vec<PathBuf>> {
        let mut paths = Vec::new();
        let entries = read_directory(&self.directory)?;
        for directory in entries.into_iter().filter(|entry| entry.is_dir()) {
            if !versions_in(&directory)?.is_empty() {
                let file = directory.join(PATH_FILE);
                // One broken entry must not hide the others.
                if let Ok(path) = fs::read_to_string(&file) {
                    paths.push(PathBuf::from(path));
                }
            }
        }
        paths.sort();
        Ok(paths)
    }

    /// The versions of the file at `path`, oldest first.
    pub fn versions(&self, path: &Path) -> Result<Vec<Version>> {
        versions_in(&self.directory_of(path))
    }

    /// Marks the newest version of `path` if `is_lost` says so of its texts.
    pub fn mark_newest_overwritten(
        &self,
        path: &Path,
        is_lost: impl FnOnce(&Texts) -> bool,
    ) -> Result<()> {
        let _changing = self.lock();
        let Some(mut newest) = self.versions(path)?.pop() else {
            return Ok(());
        };
        if newest.is_overwritten || !is_lost(&newest.texts()?) {
            return Ok(());
        }
        newest.mark_overwritten()
    }

    /// Without `is_kept` nothing more is recorded. `remove_unless_kept` removes what there is.
    pub fn keep(&self, is_kept: bool) {
        self.is_kept.store(is_kept, Ordering::SeqCst);
    }

    pub fn remove_unless_kept(&self) -> Result<()> {
        let _changing = self.lock();
        if self.is_kept.load(Ordering::SeqCst) {
            return Ok(());
        }
        match fs::remove_dir_all(&self.directory) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(error).context(format!("removing {:?}", self.directory))
            }
            _ => Ok(()),
        }
    }

    /// Removes what is too old, then what does not fit: the oldest first, and what another
    /// program wrote over after the rest. The newest version of a file always stays.
    pub fn prune(&self, now: SystemTime) -> Result<()> {
        let _changing = self.lock();
        self.prune_locked(now)
    }

    fn prune_locked(&self, now: SystemTime) -> Result<()> {
        let mut total = 0;
        let mut older = Vec::new();
        for directory in read_directory(&self.directory)? {
            if !directory.is_dir() {
                continue;
            }
            let mut versions = versions_in(&directory)?;
            total += versions.iter().map(|version| version.size).sum::<u64>();
            versions.pop();
            older.append(&mut versions);
        }
        older.sort_by_key(|version| (version.is_overwritten, version.saved_at));
        for version in older {
            let is_expired = now
                .duration_since(version.saved_at)
                .is_ok_and(|age| age > RETENTION);
            if is_expired || total > self.size_limit {
                total = total.saturating_sub(version.size);
                version.remove()?;
            }
        }
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn directory_of(&self, path: &Path) -> PathBuf {
        let digest = Sha256::digest(path.as_os_str().as_encoded_bytes());
        self.directory.join(format!("{digest:x}"))
    }
}

fn unused_location(directory: &Path, millis: u128) -> PathBuf {
    let mut number = 0;
    loop {
        // Fixed widths, so that the names sort as the times do.
        let name = directory.join(format!("{millis:020}-{number:04}"));
        if !name.with_extension(KEPT).exists() && !name.with_extension(OVERWRITTEN).exists() {
            return name.with_extension(KEPT);
        }
        number += 1;
    }
}

fn read_directory(directory: &Path) -> Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error).context(format!("reading {directory:?}")),
    };
    entries.map(|entry| Ok(entry?.path())).collect()
}

fn versions_in(directory: &Path) -> Result<Vec<Version>> {
    let mut versions = Vec::new();
    for location in read_directory(directory)? {
        let is_overwritten = location.extension().is_some_and(|kind| kind == OVERWRITTEN);
        if !is_overwritten && location.extension().is_none_or(|kind| kind != KEPT) {
            continue;
        }
        // Such as what a file manager leaves behind.
        let Some(millis) = location
            .file_stem()
            .and_then(|name| name.to_str())
            .and_then(|name| name.split('-').next())
            .and_then(|millis| millis.parse().ok())
        else {
            continue;
        };
        versions.push(Version {
            saved_at: UNIX_EPOCH + Duration::from_millis(millis),
            is_overwritten,
            size: fs::metadata(&location)?.len(),
            location,
        });
    }
    versions.sort_by(|first, second| first.location.cmp(&second.location));
    Ok(versions)
}

/// Only the user may read what is kept here.
fn create_private_directory(directory: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(directory)
        .with_context(|| format!("creating {directory:?}"))
}

/// Writes beside the file first, so that a crash leaves the old or the new one.
fn write_private_file(location: &Path, bytes: &[u8]) -> Result<()> {
    let partial = location.with_extension("partial");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(&partial)
        .and_then(|mut file| file.write_all(bytes))
        .with_context(|| format!("writing {partial:?}"))?;
    fs::rename(&partial, location).with_context(|| format!("writing {location:?}"))
}

#[cfg(test)]
#[path = "edit_history_tests.rs"]
mod tests;
