//! Finding an entry whose name differs from the given path only in Unicode
//! normalization. A link or an agent's answer usually writes the composed
//! form (NFC) of a name that is stored decomposed (NFD) on disk; macOS
//! treats both as the same file, other systems compare the bytes. An exact
//! match always wins, so where both spellings exist each keeps opening its
//! own file.

use std::{path::Path, sync::Arc};

use futures::StreamExt as _;
use unicode_normalization::UnicodeNormalization as _;
use util::rel_path::{RelPath, RelPathBuf};

use crate::{Entry, Fs, Snapshot};

/// Whether two names are the same up to Unicode normalization.
fn same_after_normalization(first: &str, second: &str) -> bool {
    first == second || first.chars().nfc().eq(second.chars().nfc())
}

/// Finds the entry for `path` also when a component of the name differs
/// only in Unicode normalization (NFC against NFD). An exact match wins,
/// so where both spellings exist each keeps opening its own entry.
pub trait NormalizedEntryLookup {
    fn entry_for_normalized_path(&self, path: &RelPath) -> Option<&Entry>;
}

impl NormalizedEntryLookup for Snapshot {
    fn entry_for_normalized_path(&self, path: &RelPath) -> Option<&Entry> {
        if let Some(entry) = self.entry_for_path(path) {
            return Some(entry);
        }
        let mut current = self.root_entry()?;
        let mut resolved = RelPathBuf::new();
        for component in path.components() {
            let mut normalized_match = None;
            for child in self.child_entries(resolved.as_rel_path()) {
                let Some(child_name) = child.path.file_name() else {
                    continue;
                };
                if child_name == component {
                    normalized_match = Some(child.path.clone());
                    break;
                }
                if normalized_match.is_none() && same_after_normalization(child_name, component) {
                    normalized_match = Some(child.path.clone());
                }
            }
            let child_path = normalized_match?;
            current = self.entry_for_path(&child_path)?;
            resolved = child_path.to_rel_path_buf();
        }
        Some(current)
    }
}

/// The spelling of `path` as it exists under `root_abs_path`, component by
/// component, when a component differs from the requested name only in
/// Unicode normalization. This reads the directories from the file system,
/// so it also finds names inside folders the snapshot has not loaded. An
/// exact name always wins. Returns the requested path unchanged when some
/// component has no such name (the caller then reports it as before).
pub async fn on_disk_path(
    fs: &dyn Fs,
    root_abs_path: &Path,
    snapshot: &Snapshot,
    path: &RelPath,
) -> Arc<RelPath> {
    if snapshot.entry_for_path(path).is_some() {
        return Arc::from(path);
    }
    let mut resolved = RelPathBuf::new();
    let mut dir_abs_path = root_abs_path.to_path_buf();
    for component in path.components() {
        let Ok(mut names) = fs.read_dir(&dir_abs_path).await else {
            return Arc::from(path);
        };
        let mut exact = false;
        let mut normalized_match: Option<String> = None;
        while let Some(entry) = names.next().await {
            let Ok(entry) = entry else { continue };
            let Some(name) = entry.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name == component {
                exact = true;
                break;
            }
            if normalized_match.is_none() && same_after_normalization(name, component) {
                normalized_match = Some(name.to_string());
            }
        }
        let on_disk_name = if exact {
            component.to_string()
        } else if let Some(normalized) = normalized_match {
            normalized
        } else {
            return Arc::from(path);
        };
        if resolved.push_component(&on_disk_name).is_err() {
            return Arc::from(path);
        }
        dir_abs_path = dir_abs_path.join(&on_disk_name);
    }
    Arc::from(resolved.as_rel_path())
}
