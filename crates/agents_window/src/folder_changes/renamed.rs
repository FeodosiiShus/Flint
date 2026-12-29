use fs::Fs;
use git::{
    repository::GitRepository,
    status::{FileStatus, StatusCode},
};
use project::git_store::decode_git_text;

use super::{MAX_COMPARED_FILES, ScannedFile};

const RENAME_SIMILARITY_PERCENT: usize = 50;

pub(super) async fn pair_renamed_files(
    files: &mut Vec<ScannedFile>,
    backend: &dyn GitRepository,
    fs: &dyn Fs,
) {
    let deleted = deleted_candidates(files);
    let added = added_candidates(files);
    if deleted.is_empty() || added.is_empty() {
        return;
    }
    let revisions = deleted
        .iter()
        .map(|&index| format!("HEAD:{}", files[index].repo_path.as_unix_str()))
        .collect::<Vec<_>>();
    let old_contents = match backend.load_revisions_filtered(revisions).await {
        Ok(contents) if contents.len() == deleted.len() => contents,
        _ => return,
    };
    let mut new_contents = Vec::with_capacity(added.len());
    for &index in &added {
        let bytes = fs.load_bytes(&files[index].path).await.ok();
        new_contents.push(bytes);
    }
    let mut paired_deleted = vec![false; files.len()];
    for (added_slot, &added_index) in added.iter().enumerate() {
        let Some(new_bytes) = new_contents[added_slot].as_deref() else {
            continue;
        };
        let mut best = None;
        for (slot, &deleted_index) in deleted.iter().enumerate() {
            if paired_deleted[deleted_index] {
                continue;
            }
            let Some(old_bytes) = old_contents.get(slot).and_then(|bytes| bytes.as_deref()) else {
                continue;
            };
            let Some(score) = similarity(old_bytes, new_bytes) else {
                continue;
            };
            if best.is_none_or(|(_, best_score)| score > best_score) {
                best = Some((deleted_index, score));
            }
        }
        let Some((deleted_index, _)) = best else {
            continue;
        };
        paired_deleted[deleted_index] = true;
        let old_path = files[deleted_index].path.clone();
        let old_repo_path = files[deleted_index].repo_path.clone();
        let added_file = &mut files[added_index];
        added_file.source.renamed_from = Some(old_path);
        added_file.source.stat = None;
        added_file.old_repo_path = Some(old_repo_path);
    }
    let mut index = 0;
    files.retain(|_| {
        let kept = !paired_deleted[index];
        index += 1;
        kept
    });
}

fn deleted_candidates(files: &[ScannedFile]) -> Vec<usize> {
    files
        .iter()
        .enumerate()
        .filter(|(_, file)| {
            matches!(
                file.source.status,
                FileStatus::Tracked(tracked) if tracked.index_status == StatusCode::Deleted
            ) && file.source.on_disk.is_none()
                && !file.is_folder
                && !file.is_symlink
        })
        .map(|(index, _)| index)
        .take(MAX_COMPARED_FILES)
        .collect()
}

fn added_candidates(files: &[ScannedFile]) -> Vec<usize> {
    files
        .iter()
        .enumerate()
        .filter(|(_, file)| {
            matches!(
                file.source.status,
                FileStatus::Tracked(tracked) if tracked.index_status == StatusCode::Added
            ) && file
                .source
                .on_disk
                .is_some_and(|(_, size)| size <= crate::thread::MAX_DIFF_BYTES as u64)
                && !file.is_folder
                && !file.is_symlink
        })
        .map(|(index, _)| index)
        .take(MAX_COMPARED_FILES)
        .collect()
}

fn similarity(old: &[u8], new: &[u8]) -> Option<usize> {
    if old == new {
        return Some(100);
    }
    let old_text = decode_git_text(old.to_vec()).ok()?;
    let new_text = decode_git_text(new.to_vec()).ok()?;
    let old_lines = old_text.lines().count();
    let new_lines = new_text.lines().count();
    let total = old_lines + new_lines;
    if total == 0 {
        return None;
    }
    let changes = language::line_diff(&old_text, &new_text);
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
