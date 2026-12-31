//! The files one turn changed, worked out once when the turn ends.
//!
//! In a Git repository two checkpoints are compared: one taken when the turn
//! starts and one when it ends. A checkpoint is a dangling commit written
//! through a temporary index, so neither the branch nor the index a person
//! sees is touched. A checkpoint cannot tell who changed a file, so edits made
//! by hand or by another session in the same folder during the turn are part
//! of the result. The card therefore only ever says what changed, never by
//! whom. Ignored files and untracked files of 2 MB and over are left out by
//! the checkpoint, as documented.
//!
//! Outside a Git repository, and when a checkpoint fails, the files come from
//! the edits the agent reported. The reported edits are also used to check
//! the checkpoint rows: a report whose old text is not the text a file had at
//! the turn's start means the agent believed in a text that was never on disk,
//! and for that file the reports replace the checkpoint row.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Result;
use fs::Fs;
use git::repository::{GitRepository, GitRepositoryCheckpoint};
use gpui::{AppContext as _, Context, Task};
use project::git_store::decode_git_text;
use util::ResultExt as _;

use super::{AgentThread, ComputedDiff, FileDiff, ThreadEntry, git_diff};
use crate::worktree::repository_for_folder;

/// The opening checkpoint of a turn, and the repository it belongs to.
pub(super) struct TurnStart {
    repository: Arc<dyn GitRepository>,
    checkpoint: GitRepositoryCheckpoint,
    work_directory: PathBuf,
}

impl TurnStart {
    /// Resolves the repository of the folder and takes the opening checkpoint
    /// in the background, so that sending the message is not held up by it.
    fn begin(
        fs: Arc<dyn Fs>,
        folder: PathBuf,
        cx: &mut Context<AgentThread>,
    ) -> Task<Option<Self>> {
        let git_binary = which::which("git").log_err().map(|path| path);
        cx.background_spawn(async move {
            let found =
                match repository_for_folder(fs.as_ref(), &folder, git_binary.as_deref()).await {
                    Ok(Some(found)) => found,
                    Ok(None) => return None,
                    Err(error) => {
                        log::warn!("opening the repository of a turn failed: {error:#}");
                        return None;
                    }
                };
            match found.repository.checkpoint().await {
                Ok(checkpoint) => Some(Self {
                    repository: found.repository,
                    checkpoint,
                    work_directory: found.work_directory,
                }),
                Err(error) => {
                    log::warn!("the opening checkpoint of a turn failed: {error:#}");
                    None
                }
            }
        })
    }

    /// Every file that differs between the opening checkpoint and the working
    /// folder now, as one combined row per file.
    async fn finish(&self) -> Result<Vec<ComputedDiff>> {
        let end = self.repository.checkpoint().await?;
        let patch = self
            .repository
            .diff_checkpoints(self.checkpoint.clone(), end.clone())
            .await?;
        let changes = parse_patch(&patch, &self.work_directory);
        if changes.is_empty() {
            return Ok(Vec::new());
        }
        let mut revisions: Vec<String> = Vec::new();
        for change in &changes {
            revisions.push(format!(
                "{}:{}",
                self.checkpoint.commit_sha,
                repo_path_of(&change.before_path, &self.work_directory)
            ));
            revisions.push(format!(
                "{}:{}",
                end.commit_sha,
                repo_path_of(&change.after_path, &self.work_directory)
            ));
        }
        let texts = self.repository.load_revisions(revisions).await?;
        let mut rows = Vec::new();
        for (change, pair) in changes.iter().zip(texts.chunks_exact(2)) {
            let old_bytes = pair.first().and_then(Option::as_deref);
            let new_bytes = pair.get(1).and_then(Option::as_deref);
            if let Some(row) = change.row(old_bytes, new_bytes) {
                rows.push(row);
            }
        }
        Ok(rows)
    }
}

impl AgentThread {
    /// Starts watching what the turn changes. The opening checkpoint runs in
    /// the background, so the message goes out without waiting for it.
    pub(super) fn begin_turn_files(&mut self, cx: &mut Context<Self>) {
        self.turn_files_start = None;
        // The thread's file system comes from the app state. Where there is
        // none, the global one serves; a fake one cannot see a real
        // repository, so then the real file system is used.
        let fs = self
            .fs
            .clone()
            .or_else(|| workspace::AppState::try_global(cx).map(|state| state.fs.clone()))
            .or_else(|| <dyn fs::Fs>::try_global(cx))
            .filter(|fs| !fs.is_fake())
            .unwrap_or_else(|| fs::RealFs::new(None, cx.background_executor().clone()));
        let folder = self.working_directory().to_path_buf();
        self.turn_files_pending = Some(TurnStart::begin(fs, folder, cx));
    }

    /// The files the turn changed, combined from what the agent reported.
    /// Used when there is no repository or a checkpoint failed.
    fn reported_files(&self, prompt: usize) -> Vec<ComputedDiff> {
        let mut reported: Vec<ComputedDiff> = Vec::new();
        for entry in &self.entries[prompt..] {
            let ThreadEntry::Tool(tool) = entry else {
                continue;
            };
            reported.extend(tool.diffs.iter().cloned());
        }
        combine(reported)
    }

    /// Works out the files of the turn that just ended, once, and stores them
    /// under its end entry. Runs in the background; the card appears when it
    /// is done. `prompt` is the entry the turn began at, for the reports.
    pub(super) fn finish_turn_files(&mut self, prompt: Option<usize>, cx: &mut Context<Self>) {
        let Some(prompt) = prompt else {
            return;
        };
        let Some(end) = self
            .entries
            .iter()
            .rposition(|entry| matches!(entry, ThreadEntry::TurnEnd(_)))
        else {
            return;
        };
        let reported = self.reported_files(prompt);
        let start = self.turn_files_start.take();
        let pending = self.turn_files_pending.take();
        self._turn_files = cx.spawn(async move |this, cx| {
            let rows = compute_files(start, pending, reported).await;
            if rows.is_empty() {
                return;
            }
            this.update(cx, |this, cx| {
                this.entries.set_turn_files(end, rows);
                cx.notify();
            })
            .log_err();
        });
    }
}

/// The rows of a finished turn: the checkpoint comparison in a Git
/// repository, reconciled with the reported edits; the reported edits alone
/// everywhere else. A failed checkpoint is logged and falls back.
async fn compute_files(
    start: Option<TurnStart>,
    pending: Option<Task<Option<TurnStart>>>,
    reported: Vec<ComputedDiff>,
) -> Vec<ComputedDiff> {
    let start = match start {
        Some(start) => Some(start),
        None => match pending {
            Some(task) => task.await,
            None => None,
        },
    };
    let Some(start) = start else {
        return reported;
    };
    match start.finish().await {
        Ok(rows) => reconcile(rows, &reported),
        Err(error) => {
            log::warn!("the closing checkpoint of a turn failed: {error:#}");
            reported
        }
    }
}

/// The path of a file relative to the repository root, for a revision spec.
fn repo_path_of(path: &Path, work_directory: &Path) -> String {
    path.strip_prefix(work_directory)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// One file of the patch between two checkpoints.
struct CheckpointChange {
    before_path: PathBuf,
    after_path: PathBuf,
    renamed_from: Option<PathBuf>,
    binary: bool,
}

impl CheckpointChange {
    fn row(&self, old_bytes: Option<&[u8]>, new_bytes: Option<&[u8]>) -> Option<ComputedDiff> {
        if self.binary {
            return Some(ComputedDiff::with_note(
                self.after_path.clone(),
                old_bytes.is_none(),
                Default::default(),
                "Not a text file".to_string(),
            ));
        }
        let old_text = old_bytes
            .map(|bytes| decode_git_text(bytes.to_vec()))
            .transpose()
            .ok()?;
        let new_text = match new_bytes {
            Some(bytes) => decode_git_text(bytes.to_vec()).ok()?,
            None => String::new(),
        };
        if self.renamed_from.is_none()
            && self.before_path == self.after_path
            && old_text.as_deref() == Some(new_text.as_str())
        {
            return None;
        }
        let mut row = ComputedDiff::with_texts(
            FileDiff {
                path: self.after_path.clone(),
                old_text,
                new_text,
            },
            None,
        );
        row.renamed_from = self.renamed_from.clone();
        Some(row)
    }
}

/// Splits the patch of two checkpoints into one change per file. Paths in a
/// patch are quoted when they are not plain ASCII, so they are unquoted here.
fn parse_patch(patch: &str, work_directory: &Path) -> Vec<CheckpointChange> {
    let mut changes = Vec::new();
    let mut current: Option<CheckpointChange> = None;
    for line in patch.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if let Some(change) = current.take() {
                changes.push(change);
            }
            let paths = diff_git_paths(rest);
            let before = paths
                .first()
                .map(|path| work_directory.join(path))
                .unwrap_or_else(|| work_directory.to_path_buf());
            let after = paths
                .get(1)
                .map(|path| work_directory.join(path))
                .unwrap_or_else(|| before.clone());
            current = Some(CheckpointChange {
                before_path: before,
                after_path: after,
                renamed_from: None,
                binary: false,
            });
            continue;
        }
        let Some(change) = current.as_mut() else {
            continue;
        };
        if let Some(path) = line.strip_prefix("rename from ") {
            let path = work_directory.join(Path::new(&unquote_path(path.trim())));
            change.before_path = path.clone();
            change.renamed_from = Some(path);
        } else if let Some(path) = line.strip_prefix("rename to ") {
            change.after_path = work_directory.join(Path::new(&unquote_path(path.trim())));
        } else if line.starts_with("Binary files ") {
            change.binary = true;
        } else if let Some(path) = line.strip_prefix("--- ") {
            if let Some(path) = patch_path(path) {
                change.before_path = work_directory.join(path);
            }
        } else if let Some(path) = line.strip_prefix("+++ ") {
            if let Some(path) = patch_path(path) {
                change.after_path = work_directory.join(path);
            }
        }
    }
    if let Some(change) = current.take() {
        changes.push(change);
    }
    changes
}

/// The two paths of a `diff --git` line, each without its `a/` or `b/`
/// prefix. Git quotes a path that holds a space or a non-ASCII byte, so an
/// unquoted path holds neither; a quoted one is read to its closing quote.
fn diff_git_paths(rest: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut remaining = rest;
    for _ in 0..2 {
        let trimmed = remaining.trim_start();
        if trimmed.is_empty() {
            break;
        }
        if trimmed.starts_with('"') {
            match trimmed[1..].find('"') {
                Some(end) => {
                    let quoted = &trimmed[..end + 2];
                    paths.push(strip_patch_prefix(Path::new(&unquote_path(quoted))));
                    remaining = trimmed.get(end + 2..).unwrap_or("");
                }
                None => {
                    paths.push(strip_patch_prefix(Path::new(&unquote_path(trimmed))));
                    break;
                }
            }
        } else {
            match trimmed.split_once(' ') {
                Some((first, rest)) if paths.is_empty() => {
                    paths.push(strip_patch_prefix(Path::new(first)));
                    remaining = rest;
                }
                _ => {
                    paths.push(strip_patch_prefix(Path::new(trimmed)));
                    break;
                }
            }
        }
    }
    paths
}

fn patch_path(text: &str) -> Option<PathBuf> {
    let path = unquote_path(text.trim());
    if path == "/dev/null" {
        return None;
    }
    Some(strip_patch_prefix(Path::new(&path)))
}

fn strip_patch_prefix(path: &Path) -> PathBuf {
    if let Ok(stripped) = path.strip_prefix("a") {
        return stripped.to_path_buf();
    }
    if let Ok(stripped) = path.strip_prefix("b") {
        return stripped.to_path_buf();
    }
    path.to_path_buf()
}

/// Reads a path as git writes it in a patch: quoted with C escapes when it
/// holds a byte outside plain ASCII.
fn unquote_path(text: &str) -> String {
    let Some(quoted) = text
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return text.to_string();
    };
    let bytes = quoted.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(byte) = bytes.get(index) {
        if *byte != b'\\' {
            out.push(*byte);
            index += 1;
            continue;
        }
        match bytes.get(index + 1) {
            Some(b'n') => {
                out.push(b'\n');
                index += 2;
            }
            Some(b't') => {
                out.push(b'\t');
                index += 2;
            }
            Some(b'"') => {
                out.push(b'"');
                index += 2;
            }
            Some(b'\\') => {
                out.push(b'\\');
                index += 2;
            }
            Some(_) => {
                let digits = bytes.get(index + 1..index + 4);
                let value = digits
                    .filter(|digits| {
                        digits.len() == 3 && digits.iter().all(|digit| matches!(digit, b'0'..=b'7'))
                    })
                    .map(|digits| {
                        digits
                            .iter()
                            .fold(0u32, |value, digit| value * 8 + u32::from(digit - b'0'))
                    });
                match value {
                    Some(value) => {
                        out.push(value as u8);
                        index += 4;
                    }
                    None => {
                        out.push(b'\\');
                        index += 1;
                    }
                }
            }
            None => {
                out.push(b'\\');
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Checks the checkpoint rows against the edits the agent reported. A row
/// whose file the agent reported from a different old text is rebuilt from
/// the reports; a reported file the checkpoints did not find is added.
fn reconcile(rows: Vec<ComputedDiff>, reported: &[ComputedDiff]) -> Vec<ComputedDiff> {
    let mut combined = rows;
    for report in reported {
        let path = &report.file.path;
        let index = combined.iter().position(|row| &row.file.path == path);
        match index {
            Some(index) => {
                let agrees = combined.get(index).is_some_and(|row| {
                    report.file.old_text.is_none()
                        || row.file.old_text.as_deref() == report.file.old_text.as_deref()
                });
                if !agrees
                    && let Some(slot) = combined.get_mut(index)
                    && let Some(rebuilt) = combined_row(path, reported)
                {
                    *slot = rebuilt;
                }
            }
            None => {
                if let Some(row) = combined_row(path, reported) {
                    combined.push(row);
                }
            }
        }
    }
    combined
}

/// One row for a file, from the edits the agent reported for it: from the
/// first edit's old text to the last edit's new text. A file edited back to
/// the first old text has no row.
fn combined_row(path: &Path, reported: &[ComputedDiff]) -> Option<ComputedDiff> {
    let mut first_old: Option<Option<String>> = None;
    let mut last_new: Option<String> = None;
    for diff in reported {
        if diff.file.path != path {
            continue;
        }
        if first_old.is_none() {
            first_old = Some(diff.file.old_text.clone());
        }
        last_new = Some(diff.file.new_text.clone());
    }
    let old_text = first_old?;
    let new_text = last_new?;
    if old_text.as_deref() == Some(new_text.as_str()) {
        return None;
    }
    let size = old_text.as_ref().map_or(0, String::len) + new_text.len();
    if size > super::MAX_DIFF_BYTES {
        return Some(ComputedDiff::with_note(
            path.to_path_buf(),
            old_text.is_none(),
            Default::default(),
            git_diff::too_large_note(size),
        ));
    }
    Some(ComputedDiff::new(FileDiff {
        path: path.to_path_buf(),
        old_text,
        new_text,
    }))
}

/// Several reported edits of one file, one row, in the order the files were
/// first reported.
fn combine(reported: Vec<ComputedDiff>) -> Vec<ComputedDiff> {
    let mut order: Vec<PathBuf> = Vec::new();
    let mut by_path: HashMap<PathBuf, Vec<ComputedDiff>> = HashMap::new();
    for diff in reported {
        let path = diff.file.path.clone();
        if !by_path.contains_key(&path) {
            order.push(path.clone());
        }
        by_path.entry(path).or_default().push(diff);
    }
    let mut rows = Vec::new();
    for path in &order {
        if let Some(edits) = by_path.get(path)
            && let Some(row) = combined_row(path, edits)
        {
            rows.push(row);
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reported(path: &str, old_text: Option<&str>, new_text: &str) -> ComputedDiff {
        ComputedDiff::new(FileDiff {
            path: PathBuf::from(path),
            old_text: old_text.map(ToOwned::to_owned),
            new_text: new_text.to_string(),
        })
    }

    #[test]
    fn several_edits_of_one_file_are_one_row_from_first_to_last() {
        let rows = combine(vec![
            reported("/repo/файл 🎉.txt", Some("старая\n"), "промежуточная\n"),
            reported(
                "/repo/файл 🎉.txt",
                Some("промежуточная\n"),
                "старая\nновая 🎉\n",
            ),
        ]);
        assert_eq!(rows.len(), 1);
        let Some(row) = rows.first() else {
            panic!("a row");
        };
        assert_eq!(row.file.old_text.as_deref(), Some("старая\n"));
        assert_eq!(row.file.new_text, "старая\nновая 🎉\n");
        assert_eq!((row.added, row.removed), (1, 0));
    }

    #[test]
    fn a_file_back_to_its_old_text_is_not_listed() {
        let rows = combine(vec![
            reported("/repo/a.txt", Some("old\n"), "new\n"),
            reported("/repo/a.txt", Some("new\n"), "old\n"),
        ]);
        assert!(rows.is_empty());
    }

    #[test]
    fn added_deleted_and_other_files_kept_in_report_order() {
        let rows = combine(vec![
            reported("/repo/b.txt", Some("было\n"), "стало\n"),
            reported("/repo/added.txt", None, "добавлено\n"),
            reported("/repo/a.txt", Some("было\n"), "стало\n"),
        ]);
        let paths: Vec<PathBuf> = rows.iter().map(|row| row.file.path.clone()).collect();
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/repo/b.txt"),
                PathBuf::from("/repo/added.txt"),
                PathBuf::from("/repo/a.txt"),
            ]
        );
        let added = rows.get(1).expect("the added file");
        assert_eq!(added.file.old_text, None);
    }

    #[test]
    fn reconcile_keeps_the_checkpoint_row_when_the_report_agrees() {
        let checkpoint = vec![reported("/repo/a.txt", Some("было до хода\n"), "стало\n")];
        let reports = vec![reported("/repo/a.txt", Some("было до хода\n"), "стало\n")];
        let rows = reconcile(checkpoint, &reports);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows.first().map(|row| row.added), Some(1));
    }

    #[test]
    fn reconcile_rebuilds_a_row_whose_report_disagrees_with_the_checkpoint() {
        let checkpoint = vec![reported("/repo/a.txt", Some("на диске\n"), "другое\n")];
        let reports = vec![reported(
            "/repo/a.txt",
            Some("в которую верил агент\n"),
            "стало\n",
        )];
        let rows = reconcile(checkpoint, &reports);
        assert_eq!(rows.len(), 1);
        let Some(row) = rows.first() else {
            panic!("a row");
        };
        assert_eq!(
            row.file.old_text.as_deref(),
            Some("в которую верил агент\n")
        );
        assert_eq!(row.file.new_text, "стало\n");
    }

    #[test]
    fn parsed_patch_names_added_deleted_and_renamed_files() {
        let patch = "diff --git a/added.txt b/added.txt\nnew file mode 100644\nindex 0000000..1111111\n--- /dev/null\n+++ b/added.txt\n@@ -0,0 +1 @@\n+добавлено\n\
diff --git a/deleted.txt b/deleted.txt\ndeleted file mode 100644\nindex 1111111..0000000\n--- a/deleted.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-удалить\n\
diff --git a/old.txt b/new-name.txt\nsimilarity index 100%\nrename from old.txt\nrename to new-name.txt\n";
        let changes = parse_patch(patch, Path::new("/repo"));
        let names: Vec<String> = changes
            .iter()
            .map(|change| {
                format!(
                    "{} -> {}",
                    change.before_path.display(),
                    change.after_path.display()
                )
            })
            .collect();
        assert_eq!(
            names,
            vec![
                "/repo/added.txt -> /repo/added.txt".to_string(),
                "/repo/deleted.txt -> /repo/deleted.txt".to_string(),
                "/repo/old.txt -> /repo/new-name.txt".to_string(),
            ]
        );
        assert_eq!(
            changes
                .get(2)
                .and_then(|change| change.renamed_from.as_ref())
                .map(|path| path.display().to_string()),
            Some("/repo/old.txt".to_string())
        );
    }

    #[test]
    fn a_pure_rename_is_a_row_and_a_reverted_file_is_none() {
        let change = CheckpointChange {
            before_path: PathBuf::from("/repo/старое.txt"),
            after_path: PathBuf::from("/repo/new-name.txt"),
            renamed_from: Some(PathBuf::from("/repo/старое.txt")),
            binary: false,
        };
        let row = change
            .row(
                Some("переименовать\n".as_bytes()),
                Some("переименовать\n".as_bytes()),
            )
            .expect("a pure rename is a row");
        assert_eq!((row.added, row.removed), (0, 0));

        let same = CheckpointChange {
            before_path: PathBuf::from("/repo/a.txt"),
            after_path: PathBuf::from("/repo/a.txt"),
            renamed_from: None,
            binary: false,
        };
        assert!(same.row(Some(b"same\n"), Some(b"same\n")).is_none());
    }

    #[test]
    fn quoted_patch_paths_are_read_back() {
        assert_eq!(
            unquote_path("\"\\321\\204\\320\\260\\320\\271\\320\\273.txt\""),
            "файл.txt"
        );
        assert_eq!(unquote_path("plain.txt"), "plain.txt");
        let paths = diff_git_paths("\"a/\\321\\204.txt\" \"b/new.txt\"");
        assert_eq!(
            paths,
            vec![PathBuf::from("ф.txt"), PathBuf::from("new.txt")]
        );
    }
}
