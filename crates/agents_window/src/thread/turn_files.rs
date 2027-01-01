//! The files one turn changed, worked out once when the turn ends.
//!
//! In a Git repository two checkpoints are compared: one taken when the turn
//! starts and one when it ends. A checkpoint is a dangling commit written
//! through a temporary index, so neither the branch nor the index a person
//! sees is touched. A checkpoint cannot tell who changed a file, so edits made
//! by hand or by another session in the same folder during the turn are part
//! of the result: the result only ever says what changed, never by whom.
//! Ignored files and untracked files of 2 MB and over are left out by the
//! checkpoint, as documented there.
//!
//! Outside a Git repository, and when a checkpoint fails, the files come from
//! the edits the agent reported. A failed checkpoint is logged.

use std::{
    collections::{HashMap, hash_map::Entry},
    path::{Path, PathBuf},
    sync::Arc,
};

use agent_client_protocol_schema::v1::ToolKind;
use fs::Fs;
use git::repository::{CheckpointFile, GitRepository, GitRepositoryCheckpoint};
use gpui::{AppContext as _, Context, Task};
use project::git_store::decode_git_text;
use util::ResultExt as _;

use super::{AgentThread, ComputedDiff, DiffLine, DiffState, FileDiff, ThreadEntry, git_diff};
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
        let git_binary = which::which("git").log_err();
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

    /// Takes the closing checkpoint, before anything else can edit a file.
    async fn snapshot(&self) -> anyhow::Result<GitRepositoryCheckpoint> {
        self.repository.checkpoint().await
    }

    /// Every file that differs between the opening checkpoint and `end`, as
    /// one combined row per file. In a Git repository only the two
    /// checkpoints decide: a file edited by a shell command after an edit
    /// tool is part of it, and a file back to its old text is not.
    async fn diff(&self, end: GitRepositoryCheckpoint) -> anyhow::Result<Vec<ComputedDiff>> {
        let files = self
            .repository
            .checkpoint_diff(self.checkpoint.clone(), end)
            .await?;
        let mut rows = Vec::new();
        for file in &files {
            if let Some(row) = checkpoint_row(file, &self.work_directory) {
                rows.push(row);
            }
        }
        Ok(rows)
    }
}

impl AgentThread {
    /// Starts watching what the turn changes and returns the opening
    /// checkpoint's task, taken in the background. The caller keeps it in
    /// [`Self::turn_files_pending_task`], so a checkpoint that lands only once
    /// the turn is over still serves that turn, and the next turn starts its
    /// own.
    pub(super) fn begin_turn_files(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<Task<Option<TurnStart>>> {
        self.turn_files_pending_task = None;
        self.turn_files_start = self.entries.len();
        let fs = self.fs.clone()?;
        let folder = self.working_directory().to_path_buf();
        Some(TurnStart::begin(fs, folder, cx))
    }

    /// Whether the closing checkpoint of the last turn is still pending.
    #[cfg(test)]
    pub(crate) fn turn_files_snapshot_pending_for_test(&self) -> bool {
        self.turn_files_snapshot_pending
    }

    /// How many closing checkpoints have finished being taken (stored or
    /// dropped), for tests that must tell delivery before one from after.
    #[cfg(test)]
    pub(crate) fn turn_files_snapshots_finished_for_test(&self) -> u64 {
        self.turn_files_snapshots_finished
    }

    /// Whether the opening checkpoint of the current turn has been taken.
    #[cfg(test)]
    pub(crate) fn turn_files_opening_ready_for_test(&self) -> bool {
        self.turn_files_pending_task
            .as_ref()
            .is_some_and(|task| task.is_ready())
    }

    /// The stamp of the entry at `end` on screen, for naming the card that
    /// hangs on it without trusting its index.
    pub(crate) fn shown_turn_stamp(&self, end: usize) -> Option<u64> {
        if self.stored_tail.is_some() {
            return None;
        }
        self.entries.turn_stamp(end)
    }

    /// The files the turn that ended at `end` changed, once worked out,
    /// and the folder they were worked out in.
    pub(crate) fn turn_files(&self, end: usize) -> (Option<PathBuf>, &[ComputedDiff]) {
        if self.stored_tail.is_some() {
            return (None, &[]);
        }
        self.entries.turn_files(end)
    }

    /// The files the turn changed, combined from what the agent reported.
    /// Used when there is no repository or a checkpoint failed.
    fn captured_reported(&self, prompt: usize) -> Vec<ComputedDiff> {
        let mut reported: Vec<ComputedDiff> = Vec::new();
        for entry in self.entries.iter().skip(prompt) {
            let ThreadEntry::Tool(tool) = entry else {
                continue;
            };
            let deleting = tool.kind == ToolKind::Delete;
            reported.extend(tool.diffs.iter().cloned().map(|mut diff| {
                if deleting {
                    diff.deleted = true;
                }
                diff
            }));
        }
        reported
    }

    /// Works out the files of the turn that just ended, once, and stores them
    /// under the turn's last entry. The closing checkpoint is taken by a
    /// snapshot task spawned here, on the foreground, before `finish_turn`
    /// goes on to start any waiting work: while it is pending
    /// [`Self::can_start_turn`] refuses, so the next turn's edits cannot
    /// enter this turn's snapshot (nor be missing from its own, whose opening
    /// checkpoint is taken only afterwards). A session switch does not
    /// wait for it. The diff itself runs in the
    /// background and may land whenever it lands; it is stored only if the
    /// transcript it belongs to is still the one shown, under the very entry
    /// it was worked out for, identified by that entry's own stamp.
    pub(super) fn finish_turn_files(&mut self, prompt: Option<usize>, cx: &mut Context<Self>) {
        let Some(prompt) = prompt else {
            log::warn!("dropping the files of a turn: it has no prompt entry");
            self.turn_files_snapshot_pending = false;
            return;
        };
        let Some(end) = self.entries.len().checked_sub(1) else {
            log::warn!("dropping the files of a turn (prompt {prompt}): it has no entries");
            self.turn_files_snapshot_pending = false;
            return;
        };
        // The files of one turn are worked out once: a second finish for the
        // same turn (the agent-gone failure, then the closing of the thread
        // over the same turn, which still finds the turn there) would only
        // recompute them from the bare reported edits and race the first,
        // checkpoint-based result. The entry's stamp is the test, not its
        // index: indices restart when the transcript is emptied for another
        // session, while a stamp is never reused, so a later turn of the
        // next session can never look like this one.
        let stamp = self.entries.turn_stamp(end);
        if stamp.is_some() && stamp == self.turn_files_finished_for {
            return;
        }
        self.turn_files_finished_for = stamp;
        let generation = self.turn_files_generation;
        let reported_folder = self.working_directory().to_path_buf();
        let reported = self.captured_reported(prompt);
        let pending = self.turn_files_pending_task.take();
        // Without a repository there is nothing to snapshot and nothing to
        // hold up: the reported edits are combined straight away.
        if self.fs.is_none() {
            self.turn_files_snapshot_pending = false;
            let task = cx.spawn(async move |this, cx| {
                let rows = combine(reported);
                this.update(cx, |this, cx| {
                    this.store_turn_files(
                        generation,
                        end,
                        stamp,
                        prompt,
                        reported_folder,
                        rows,
                        cx,
                    );
                })
                .log_err();
            });
            self.turn_files_tasks.push(task);
            return;
        }
        self.turn_files_snapshot_pending = true;
        let task = cx.spawn(async move |this, cx| {
            let opening = match pending {
                Some(task) => task.await,
                None => None,
            };
            let (folder, rows) = match opening {
                Some(start) => match start.snapshot().await {
                    Ok(end_checkpoint) => match start.diff(end_checkpoint).await {
                        Ok(rows) => (start.work_directory.clone(), rows),
                        Err(error) => {
                            log::warn!("the closing checkpoint of a turn failed: {error:#}");
                            (reported_folder, combine(reported))
                        }
                    },
                    Err(error) => {
                        log::warn!("the closing checkpoint of a turn failed: {error:#}");
                        (reported_folder, combine(reported))
                    }
                },
                None => (reported_folder.clone(), combine(reported)),
            };
            this.update(cx, |this, cx| {
                #[cfg(test)]
                {
                    this.turn_files_snapshots_finished += 1;
                }
                this.store_turn_files(generation, end, stamp, prompt, folder, rows, cx);
                // Only now, with the rows stored, may the next turn
                // start: starting it earlier would let its edits enter
                // this turn's diff. A session switch does not wait: it
                // empties the transcript (bumping the generation), so
                // these rows are dropped with it.
                this.turn_files_snapshot_pending = false;
                this.run_waiting_work(cx);
                cx.notify();
            })
            .log_err();
        });
        self.turn_files_tasks.push(task);
    }

    /// Stores `rows` under `end`, still the entry of the same turn in the
    /// transcript still shown.
    fn store_turn_files(
        &mut self,
        generation: u64,
        end: usize,
        stamp: Option<u64>,
        prompt: usize,
        folder: PathBuf,
        rows: Vec<ComputedDiff>,
        cx: &mut Context<Self>,
    ) {
        if self.turn_files_generation == generation
            && self.entries.turn_stamp(end) == stamp
            && end >= prompt
        {
            self.entries.set_turn_files(end, folder, rows);
            cx.notify();
        } else {
            log::warn!(
                "dropping the files of a turn: end {end} is no longer the entry it was (prompt {prompt})"
            );
        }
    }
}

/// One row for a file that differs between the checkpoints. A side whose
/// text cannot be decoded is shown with a note; the other side still shows
/// its lines and counts, built from that side against an empty other side.
fn checkpoint_row(file: &CheckpointFile, work_directory: &Path) -> Option<ComputedDiff> {
    let path = work_directory.join(file.path.as_std_path());
    let renamed_from = file
        .renamed_from
        .as_ref()
        .map(|old| work_directory.join(old.as_std_path()));
    let is_new = file.old_content.is_none();
    if file.is_truncated {
        let size = file.old_content.as_ref().map_or(0, Vec::len)
            + file.new_content.as_ref().map_or(0, Vec::len);
        return Some(with_note(
            path,
            renamed_from,
            is_new,
            file.new_content.is_none(),
            git_diff::too_large_note(size),
        ));
    }
    if file.is_binary {
        return Some(with_note(
            path,
            renamed_from,
            is_new,
            file.new_content.is_none(),
            "Not a text file".to_string(),
        ));
    }
    let old_text = file
        .old_content
        .as_deref()
        .map(|bytes| decode_git_text(bytes.to_vec()));
    let new_text = file
        .new_content
        .as_deref()
        .map(|bytes| decode_git_text(bytes.to_vec()));
    let old_bad = matches!(old_text, Some(Err(_)));
    let new_bad = matches!(new_text, Some(Err(_)));
    if old_bad || new_bad {
        // Counts are known only from a side that decoded, against the bad
        // side shown empty for that side (`with_note`'s convention,
        // preserving added-ness: an absent old side stays `None`). When
        // the side that would supply the count is itself bad — both sides
        // bad, or an added file's bad new side — the counts are unknown,
        // not (0,0): a bare note row, exactly as `with_note` builds one,
        // so it is never read as a rename with known zero counts.
        let good_old = old_text.and_then(Result::ok);
        let good_new = new_text.and_then(Result::ok);
        let known = if old_bad && !new_bad {
            good_new.as_ref()
        } else if new_bad && !old_bad && !is_new {
            good_old.as_ref()
        } else {
            None
        };
        if known.is_none() {
            return Some(with_note(
                path,
                renamed_from,
                is_new,
                file.new_content.is_none(),
                "Not a text file".to_string(),
            ));
        }
        let mut diff_lines: Vec<DiffLine> = vec![DiffLine::Hunk("Not a text file".to_string())];
        let (added, removed, file_old, file_new) = if old_bad {
            let text = good_new.unwrap_or_default();
            let added = text.lines().count();
            diff_lines.extend(text.lines().map(|line| DiffLine::Added(line.to_string())));
            let file_old = if is_new { None } else { Some(String::new()) };
            (added, 0, file_old, text)
        } else {
            let text = good_old.unwrap_or_default();
            let removed = text.lines().count();
            diff_lines.extend(text.lines().map(|line| DiffLine::Removed(line.to_string())));
            (0, removed, Some(text), String::new())
        };
        return Some(ComputedDiff {
            file: Arc::new(FileDiff {
                path,
                old_text: file_old,
                new_text: file_new,
            }),
            lines: diff_lines.into(),
            added,
            removed,
            state: DiffState::Ready,
            place: None,
            line: None,
            renamed_from,
            deleted: file.new_content.is_none(),
        });
    }
    let old_text = old_text.and_then(Result::ok);
    let new_text = new_text.and_then(Result::ok).unwrap_or_default();
    if renamed_from.is_none()
        && !file.mode_changed
        && file.old_content.is_some()
        && file.new_content.is_some()
        && old_text.as_deref() == Some(new_text.as_str())
    {
        return None;
    }
    let size = old_text.as_ref().map_or(0, String::len) + new_text.len();
    if size > super::MAX_DIFF_BYTES {
        let mut row = ComputedDiff::with_note(
            path,
            old_text.is_none(),
            Default::default(),
            git_diff::too_large_note(size),
        );
        row.renamed_from = renamed_from;
        row.deleted = file.new_content.is_none();
        return Some(row);
    }
    let mut row = ComputedDiff::with_texts(
        FileDiff {
            path,
            old_text,
            new_text,
        },
        None,
    );
    row.renamed_from = renamed_from;
    row.deleted = file.new_content.is_none();
    Some(row)
}

fn with_note(
    path: PathBuf,
    renamed_from: Option<PathBuf>,
    is_new: bool,
    deleted: bool,
    note: String,
) -> ComputedDiff {
    let mut row = ComputedDiff::with_note(path, is_new, Default::default(), note);
    row.renamed_from = renamed_from;
    row.deleted = deleted;
    row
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
    if old_text.is_some() && old_text.as_deref() == Some(new_text.as_str()) {
        return None;
    }
    let size = old_text.as_ref().map_or(0, String::len) + new_text.len();
    if size > super::MAX_DIFF_BYTES {
        let mut row = ComputedDiff::with_note(
            path.to_path_buf(),
            old_text.is_none(),
            Default::default(),
            git_diff::too_large_note(size),
        );
        row.deleted = reported
            .iter()
            .rev()
            .find(|diff| diff.file.path == path)
            .is_some_and(|diff| diff.deleted);
        return Some(row);
    }
    let mut row = ComputedDiff::new(FileDiff {
        path: path.to_path_buf(),
        old_text,
        new_text,
    });
    row.deleted = reported
        .iter()
        .rev()
        .find(|diff| diff.file.path == path)
        .is_some_and(|diff| diff.deleted);
    row.line = reported
        .iter()
        .rev()
        .find(|diff| diff.file.path == path)
        .and_then(|diff| diff.line);
    Some(row)
}

/// Several reported edits of one file, one row, in the order the files were
/// first reported.
fn combine(reported: Vec<ComputedDiff>) -> Vec<ComputedDiff> {
    let mut order: Vec<PathBuf> = Vec::new();
    let mut by_path: HashMap<PathBuf, Vec<ComputedDiff>> = HashMap::new();
    for diff in reported {
        let path = diff.file.path.clone();
        match by_path.entry(path.clone()) {
            Entry::Vacant(slot) => {
                order.push(path);
                slot.insert(vec![diff]);
            }
            Entry::Occupied(mut slot) => {
                slot.get_mut().push(diff);
            }
        }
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
mod tests;
