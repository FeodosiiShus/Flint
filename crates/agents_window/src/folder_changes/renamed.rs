use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use fs::Fs;
use git::repository::GitRepository;
use parking_lot::Mutex;
use project::git_store::decode_git_text;
use sha2::{Digest as _, Sha256};

use super::{FileSource, ScannedFile};

const MAX_RENAME_CANDIDATES: usize = 100;
const MAX_RENAME_COMPARISONS: usize = 256;
const MAX_RENAME_FILE_BYTES: usize = crate::thread::MAX_DIFF_BYTES;
const MAX_RENAME_CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_RENAME_CACHE_ENTRIES: usize = 512;
const RENAME_SIMILARITY_PERCENT: usize = 50;

#[derive(Default)]
pub(super) struct RenameCache {
    entries: HashMap<ContentKey, Arc<CachedContent>>,
    bytes: usize,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct ContentKey {
    path: PathBuf,
    source: FileSource,
    from_disk: bool,
}

struct CachedContent {
    bytes: Arc<Vec<u8>>,
    hash: [u8; 32],
    text: OnceLock<Option<Arc<str>>>,
}

impl CachedContent {
    fn text(&self) -> Option<&str> {
        self.text
            .get_or_init(|| {
                decode_git_text(self.bytes.as_ref().clone())
                    .ok()
                    .map(Arc::<str>::from)
            })
            .as_deref()
    }
}

impl RenameCache {
    fn get(&self, key: &ContentKey) -> Option<Arc<CachedContent>> {
        self.entries.get(key).cloned()
    }

    fn store(&mut self, key: ContentKey, bytes: Vec<u8>) -> Arc<CachedContent> {
        let hash = hash_bytes(&bytes);
        let content = Arc::new(CachedContent {
            bytes: Arc::new(bytes),
            hash,
            text: OnceLock::new(),
        });
        let len = content.bytes.len();
        if len > MAX_RENAME_FILE_BYTES {
            return content;
        }
        if self.bytes + len > MAX_RENAME_CACHE_BYTES
            || self.entries.len() >= MAX_RENAME_CACHE_ENTRIES
        {
            self.entries.clear();
            self.bytes = 0;
        }
        self.bytes += len;
        self.entries.insert(key, content.clone());
        content
    }
}

pub(super) async fn pair_renamed_files(
    files: &mut Vec<ScannedFile>,
    revision: &str,
    backend: &dyn GitRepository,
    fs: &dyn Fs,
    cache: &Mutex<RenameCache>,
) {
    let deleted = deleted_candidates(files);
    let added = added_candidates(files);
    if deleted.is_empty() || added.is_empty() {
        return;
    }
    let old_keys = deleted
        .iter()
        .map(|&index| content_key(&files[index], false))
        .collect::<Vec<_>>();
    let new_keys = added
        .iter()
        .map(|&index| content_key(&files[index], true))
        .collect::<Vec<_>>();
    let old_contents =
        load_old_contents(files, &deleted, &old_keys, revision, backend, cache).await;
    let new_contents = load_new_contents(files, &added, &new_keys, fs, cache).await;
    let old_entries = deleted
        .iter()
        .copied()
        .zip(old_contents)
        .filter_map(|(index, content)| content.map(|content| (index, content)))
        .collect::<Vec<_>>();
    let new_entries = added
        .iter()
        .copied()
        .zip(new_contents)
        .filter_map(|(index, content)| content.map(|content| (index, content)))
        .collect::<Vec<_>>();
    let pairs = match_entries(&old_entries, &new_entries);
    let mut paired_deleted = vec![false; files.len()];
    for (old_slot, new_slot) in pairs {
        let old_index = old_entries[old_slot].0;
        let new_index = new_entries[new_slot].0;
        let old_path = files[old_index].path.clone();
        let old_repo_path = files[old_index].repo_path.clone();
        let added_file = &mut files[new_index];
        added_file.source.renamed_from = Some(old_path);
        added_file.source.stat = None;
        added_file.old_repo_path = Some(old_repo_path);
        paired_deleted[old_index] = true;
    }
    let mut index = 0;
    files.retain(|_| {
        let keep = !paired_deleted[index];
        index += 1;
        keep
    });
}

fn content_key(file: &ScannedFile, from_disk: bool) -> ContentKey {
    ContentKey {
        path: file.path.clone(),
        source: file.source.clone(),
        from_disk,
    }
}

async fn load_old_contents(
    files: &[ScannedFile],
    deleted: &[usize],
    keys: &[ContentKey],
    revision: &str,
    backend: &dyn GitRepository,
    cache: &Mutex<RenameCache>,
) -> Vec<Option<Arc<CachedContent>>> {
    let mut contents = vec![None; deleted.len()];
    let mut missing = Vec::new();
    {
        let cache = cache.lock();
        for (slot, key) in keys.iter().enumerate() {
            match cache.get(key) {
                Some(content) => contents[slot] = Some(content),
                None => missing.push(slot),
            }
        }
    }
    if missing.is_empty() {
        return contents;
    }
    let revisions = missing
        .iter()
        .map(|&slot| {
            format!(
                "{revision}:{}",
                files[deleted[slot]].repo_path.as_unix_str()
            )
        })
        .collect::<Vec<_>>();
    let loaded = match backend.load_revisions_filtered(revisions).await {
        Ok(loaded) if loaded.len() == missing.len() => loaded,
        Ok(loaded) => {
            log::warn!(
                "reading renamed files returned {} of {} revisions",
                loaded.len(),
                missing.len()
            );
            loaded
        }
        Err(error) => {
            log::warn!("reading renamed files: {error:#}");
            Vec::new()
        }
    };
    let mut insertions = Vec::new();
    for (slot, content) in missing.into_iter().zip(loaded) {
        match content {
            Some(bytes) if bytes.len() <= MAX_RENAME_FILE_BYTES => {
                insertions.push((slot, keys[slot].clone(), bytes));
            }
            Some(_) => log::debug!(
                "the renamed file {} is too large to pair",
                files[deleted[slot]].path.display()
            ),
            None => log::debug!(
                "the old text of {} is not available",
                files[deleted[slot]].path.display()
            ),
        }
    }
    if !insertions.is_empty() {
        let mut cache = cache.lock();
        for (slot, key, bytes) in insertions {
            let content = cache.store(key, bytes);
            contents[slot] = Some(content);
        }
    }
    contents
}

async fn load_new_contents(
    files: &[ScannedFile],
    added: &[usize],
    keys: &[ContentKey],
    fs: &dyn Fs,
    cache: &Mutex<RenameCache>,
) -> Vec<Option<Arc<CachedContent>>> {
    let mut contents = vec![None; added.len()];
    let mut missing = Vec::new();
    {
        let cache = cache.lock();
        for (slot, key) in keys.iter().enumerate() {
            match cache.get(key) {
                Some(content) => contents[slot] = Some(content),
                None => missing.push(slot),
            }
        }
    }
    for slot in missing {
        let file = &files[added[slot]];
        match fs.load_bytes(&file.path).await {
            Ok(bytes) if bytes.len() <= MAX_RENAME_FILE_BYTES => {
                let content = cache.lock().store(keys[slot].clone(), bytes);
                contents[slot] = Some(content);
            }
            Ok(_) => log::debug!(
                "the renamed file {} is too large to pair",
                file.path.display()
            ),
            Err(error) => log::debug!(
                "reading {} to pair a rename: {error:#}",
                file.path.display()
            ),
        }
    }
    contents
}

fn match_entries(
    old_entries: &[(usize, Arc<CachedContent>)],
    new_entries: &[(usize, Arc<CachedContent>)],
) -> Vec<(usize, usize)> {
    let mut old_used = vec![false; old_entries.len()];
    let mut new_used = vec![false; new_entries.len()];
    let mut pairs = Vec::new();
    let mut by_hash: HashMap<[u8; 32], Vec<usize>> = HashMap::default();
    for (slot, (_, content)) in old_entries.iter().enumerate() {
        by_hash.entry(content.hash).or_default().push(slot);
    }
    for (new_slot, (_, new_content)) in new_entries.iter().enumerate() {
        let Some(old_slots) = by_hash.get(&new_content.hash) else {
            continue;
        };
        let Some(old_slot) = old_slots.iter().copied().find(|&old_slot| {
            !old_used[old_slot]
                && old_entries[old_slot].1.bytes.as_slice() == new_content.bytes.as_slice()
        }) else {
            continue;
        };
        old_used[old_slot] = true;
        new_used[new_slot] = true;
        pairs.push((old_slot, new_slot));
    }
    if new_used.iter().all(|&used| used) || old_used.iter().all(|&used| used) {
        return pairs;
    }
    let mut comparisons = 0;
    for new_slot in 0..new_entries.len() {
        if new_used[new_slot] || comparisons >= MAX_RENAME_COMPARISONS {
            continue;
        }
        let Some(new_text) = new_entries[new_slot].1.text() else {
            continue;
        };
        let mut best: Option<(usize, usize)> = None;
        for old_slot in 0..old_entries.len() {
            if old_used[old_slot] || comparisons >= MAX_RENAME_COMPARISONS {
                continue;
            }
            let Some(old_text) = old_entries[old_slot].1.text() else {
                continue;
            };
            comparisons += 1;
            let Some(score) = similarity(old_text, new_text) else {
                continue;
            };
            if best.is_none_or(|(_, best_score)| score > best_score) {
                best = Some((old_slot, score));
            }
        }
        if let Some((old_slot, _)) = best {
            old_used[old_slot] = true;
            new_used[new_slot] = true;
            pairs.push((old_slot, new_slot));
        }
    }
    pairs
}

fn deleted_candidates(files: &[ScannedFile]) -> Vec<usize> {
    files
        .iter()
        .enumerate()
        .filter(|(_, file)| {
            file.source.status.is_deleted()
                && file.source.on_disk.is_none()
                && !file.is_folder
                && !file.is_symlink
        })
        .map(|(index, _)| index)
        .take(MAX_RENAME_CANDIDATES)
        .collect()
}

fn added_candidates(files: &[ScannedFile]) -> Vec<usize> {
    files
        .iter()
        .enumerate()
        .filter(|(_, file)| {
            file.source.status.is_created()
                && file
                    .source
                    .on_disk
                    .is_some_and(|(_, size)| size <= MAX_RENAME_FILE_BYTES as u64)
                && !file.is_folder
                && !file.is_symlink
        })
        .map(|(index, _)| index)
        .take(MAX_RENAME_CANDIDATES)
        .collect()
}

fn similarity(old: &str, new: &str) -> Option<usize> {
    if old == new {
        return Some(100);
    }
    let old_lines = old.lines().count();
    let new_lines = new.lines().count();
    let total = old_lines + new_lines;
    if total == 0 {
        return None;
    }
    let changes = language::line_diff(old, new);
    let removed: usize = changes
        .iter()
        .map(|(old, _)| (old.end - old.start) as usize)
        .sum();
    let added: usize = changes
        .iter()
        .map(|(_, new)| (new.end - new.start) as usize)
        .sum();
    let unchanged = old_lines
        .saturating_sub(removed)
        .min(new_lines.saturating_sub(added));
    let score = (unchanged * 200) / total;
    (score >= RENAME_SIMILARITY_PERCENT).then_some(score)
}

fn hash_bytes(bytes: &[u8]) -> [u8; 32] {
    let digest = Sha256::digest(bytes);
    let mut hash = [0u8; 32];
    hash.copy_from_slice(&digest);
    hash
}
