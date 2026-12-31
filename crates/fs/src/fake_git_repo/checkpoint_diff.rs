//! The files that differ between two checkpoints of a fake repository.

use anyhow::{Context as _, Result};
use git::repository::{CheckpointFile, GitRepositoryCheckpoint, RepoPath};

use super::FakeFsEntry;

/// Every file of a checkpoint snapshot, by its path in the folder, with
/// whether it is executable.
pub(super) fn collect_checkpoint_files(
    entry: &FakeFsEntry,
    prefix: String,
    out: &mut std::collections::BTreeMap<String, (Vec<u8>, bool)>,
) {
    match entry {
        FakeFsEntry::File {
            content,
            is_executable,
            ..
        } => {
            out.insert(prefix, (content.clone(), *is_executable));
        }
        FakeFsEntry::Dir { entries, .. } => {
            for (name, child) in entries {
                let path = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{prefix}/{name}")
                };
                collect_checkpoint_files(child, path, out);
            }
        }
        FakeFsEntry::Symlink { .. } => {}
    }
}

/// The files that differ between two checkpoint snapshots.
pub(super) fn checkpoint_files(
    base: &FakeFsEntry,
    target: &FakeFsEntry,
) -> Result<Vec<CheckpointFile>> {
    let mut base_files = std::collections::BTreeMap::new();
    let mut target_files = std::collections::BTreeMap::new();
    collect_checkpoint_files(base, String::new(), &mut base_files);
    collect_checkpoint_files(target, String::new(), &mut target_files);
    let all_paths: std::collections::BTreeSet<&String> =
        base_files.keys().chain(target_files.keys()).collect();
    let mut files = Vec::new();
    for path in all_paths {
        // The snapshot holds the folder as it is, `.git` included; a real
        // repository never lists its own internals as files.
        if path == ".git" || path.starts_with(".git/") {
            continue;
        }
        let (old_content, old_executable) = match base_files.get(path) {
            Some((content, executable)) => (Some(content.clone()), Some(*executable)),
            None => (None, None),
        };
        let (new_content, new_executable) = match target_files.get(path) {
            Some((content, executable)) => (Some(content.clone()), Some(*executable)),
            None => (None, None),
        };
        let mode_changed = match (old_executable, new_executable) {
            (Some(old), Some(new)) => old != new,
            _ => false,
        };
        if old_content == new_content && !mode_changed {
            continue;
        }
        let binary = old_content
            .as_deref()
            .is_some_and(git::repository::is_binary_content)
            || new_content
                .as_deref()
                .is_some_and(git::repository::is_binary_content);
        files.push(CheckpointFile {
            renamed_from: None,
            path: RepoPath::new(path.as_str())?,
            old_content,
            new_content,
            is_binary: binary,
            is_truncated: false,
            mode_changed,
        });
    }
    Ok(files)
}

/// The snapshot of a checkpoint, or why it is not one.
pub(super) fn checkpoint_snapshot<'a>(
    checkpoints: &'a collections::HashMap<git::Oid, FakeFsEntry>,
    sha: &git::Oid,
    what: &str,
) -> Result<&'a FakeFsEntry> {
    checkpoints
        .get(sha)
        .with_context(|| format!("invalid {what} checkpoint: {sha}"))
}

/// Both snapshots of a checkpoint diff.
pub(super) fn checkpoint_pair<'a>(
    checkpoints: &'a collections::HashMap<git::Oid, FakeFsEntry>,
    base: &GitRepositoryCheckpoint,
    target: &GitRepositoryCheckpoint,
) -> Result<(&'a FakeFsEntry, &'a FakeFsEntry)> {
    Ok((
        checkpoint_snapshot(checkpoints, &base.commit_sha, "base")?,
        checkpoint_snapshot(checkpoints, &target.commit_sha, "target")?,
    ))
}

#[cfg(test)]
mod tests {
    use super::super::FakeFsEntry;
    use std::collections::BTreeMap;

    fn file(content: &[u8], is_executable: bool) -> FakeFsEntry {
        FakeFsEntry::File {
            inode: 1,
            mtime: crate::MTime(std::time::SystemTime::UNIX_EPOCH),
            len: content.len() as u64,
            content: content.to_vec(),
            is_executable,
            git_dir_path: None,
        }
    }

    fn dir(entries: BTreeMap<String, FakeFsEntry>) -> FakeFsEntry {
        FakeFsEntry::Dir {
            inode: 0,
            mtime: crate::MTime(std::time::SystemTime::UNIX_EPOCH),
            len: 0,
            entries,
            git_repo_state: None,
        }
    }

    #[test]
    fn a_chmod_only_change_is_listed_by_the_fake_repository() {
        let base = dir(BTreeMap::from([(
            "run.sh".to_string(),
            file(b"echo hi\n", false),
        )]));
        let target = dir(BTreeMap::from([(
            "run.sh".to_string(),
            file(b"echo hi\n", true),
        )]));
        let files = super::checkpoint_files(&base, &target).expect("checkpoint files");
        assert_eq!(files.len(), 1, "same content, new mode is still a change");
        assert!(files[0].mode_changed);
        let same = super::checkpoint_files(&base, &base).expect("checkpoint files");
        assert!(same.is_empty(), "unchanged mode and content list nothing");
    }
}
