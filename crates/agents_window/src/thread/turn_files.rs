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
//! the edits the agent reported. A failed checkpoint is logged.

use std::{
    collections::{HashMap, hash_map::Entry},
    path::{Path, PathBuf},
    sync::Arc,
};

use agent_client_protocol_schema::v1 as schema;
use anyhow::Result;
use fs::Fs;
use git::repository::{CheckpointFile, GitRepository, GitRepositoryCheckpoint};
use gpui::{AppContext as _, Context, Task};
use project::git_store::decode_git_text;
use util::ResultExt as _;

use super::transcript::EndIdentity;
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

    /// Every file that differs between the opening checkpoint and the working
    /// folder now, as one combined row per file. In a Git repository only the
    /// two checkpoints decide: a file edited by a shell command after an edit
    /// tool is part of it, and a file back to its old text is not.
    async fn finish(&self) -> Result<Vec<ComputedDiff>> {
        let end = self.repository.checkpoint().await?;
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
    /// checkpoint's task, taken in the background. The caller waits only
    /// briefly for it before the prompt goes out (see `run_turn`), so a slow
    /// checkpoint never holds up sending the message, and the card falls
    /// back to the reported edits when it is not ready in time. The
    /// generation is this turn's, so the work of this turn reaches its own
    /// entry even if another session or the next turn ends before it is done.
    pub(super) fn begin_turn_files(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<Task<Option<TurnStart>>> {
        self.turn_files_pending += 1;
        // The thread's file system comes from the app state. Where there is
        // none, there is no folder to look at either.
        self.turn_files_pending_task = None;
        let fs = self.fs.clone()?;
        let folder = self.working_directory().to_path_buf();
        let task = TurnStart::begin(fs, folder, cx);
        Some(task)
    }

    /// The files the turn changed, combined from what the agent reported.
    /// Used when there is no repository or a checkpoint failed.
    fn captured_reported(&self, prompt: usize) -> Vec<ComputedDiff> {
        let mut reported: Vec<ComputedDiff> = Vec::new();
        for entry in self.entries.iter().skip(prompt) {
            let ThreadEntry::Tool(tool) = entry else {
                continue;
            };
            reported.extend(tool.diffs.iter().cloned());
        }
        reported
    }

    /// Works out the files of the turn that just ended, once, and stores them
    /// under the turn's last entry. Each turn keeps its own task until it
    /// reaches its entry: a later turn, or another session opened meanwhile,
    /// neither takes it away nor receives it. `generation` is the finished
    /// turn's, and `end` the last entry of the turn, taken when the turn
    /// ends. `prompt` is the entry the turn began at, for the reports.
    pub(super) fn finish_turn_files(&mut self, prompt: Option<usize>, cx: &mut Context<Self>) {
        let Some(prompt) = prompt else {
            log::warn!("dropping the card of a turn: it has no prompt entry");
            return;
        };
        let Some((end, (generation, pending))) = self.turn_files_end() else {
            log::warn!(
                "dropping the card of a turn (prompt {prompt}): no checkpoint was started for it"
            );
            return;
        };
        // A turn that is asked for again from its own last entry must not
        // lose that card: delivering below replaces it.
        self.entries.remove_turn_files(end);
        let reported = self.captured_reported(prompt);
        let session = self.session_id.clone();
        let identity = self
            .entries
            .get(end)
            .map(EndIdentity::of)
            .unwrap_or_else(|| EndIdentity::TurnEnd(Default::default()));
        self.entries
            .note_turn_files_end(generation, end, prompt, identity);
        let task = cx.spawn(async move |this, cx| {
            let rows = cx
                .background_spawn(async move { compute_files(pending, combine(reported)).await })
                .await;
            this.update(cx, |this, cx| {
                this.deliver_turn_files(generation, session.clone(), rows);
                cx.notify();
            })
            .log_err();
        });
        self.turn_files_tasks.push(task);
    }

    /// Puts the files of a finished turn under the turn's last entry, still
    /// there. A card whose session is no longer shown waits with its session,
    /// tagged by the session it belongs to, so that restoring another session
    /// neither claims it nor loses it.
    pub(super) fn deliver_turn_files(
        &mut self,
        generation: u64,
        session: Option<schema::SessionId>,
        rows: Vec<ComputedDiff>,
    ) {
        if let Some(session_id) = &session {
            if self.session_id.as_ref() != Some(session_id)
                && self.turn_files_discarded.contains(session_id)
            {
                // The switch already discarded this session: drop the card
                // instead of waiting for a restore that never comes.
                self.entries.forget_turn_files_end(generation);
                return;
            }
        }
        if self.session_id == session {
            self.store_turn_files(generation, rows);
        } else {
            self.turn_files_waiting.insert(generation, (session, rows));
        }
    }

    /// The cards waiting for the session shown now.
    pub(super) fn take_waiting_turn_files(&mut self) {
        let session = self.session_id.clone();
        let waiting = std::mem::take(&mut self.turn_files_waiting);
        for (generation, (of_session, rows)) in waiting {
            if of_session == session {
                self.store_turn_files(generation, rows);
            } else {
                self.turn_files_waiting
                    .insert(generation, (of_session, rows));
            }
        }
    }

    /// Stores `rows` under the turn's last entry, still there: the lookup,
    /// the check that the end is still that entry, and the warning when it
    /// is not, once for a card arriving now and for one waited for.
    fn store_turn_files(&mut self, generation: u64, rows: Vec<ComputedDiff>) {
        let Some((end, prompt, identity)) = self.entries.take_turn_files_end(generation) else {
            log::warn!(
                "dropping the card of turn {generation}: no pending end is recorded ({} entries)",
                self.entries.len()
            );
            return;
        };
        if is_turn_files_end(&self.entries, end, prompt)
            && self
                .entries
                .get(end)
                .is_some_and(|entry| identity.matches(entry))
        {
            self.entries.set_turn_files(end, rows);
        } else {
            log::warn!(
                "dropping the card of turn {generation}: end {end} is no longer the last entry of its turn (prompt {prompt}, {} entries)",
                self.entries.len()
            );
        }
    }

    /// The last entry of the turn that just finished, with the checkpoint
    /// work of that turn. Taken out of the running turn, so nothing of it is
    /// left for the next one.
    fn turn_files_end(&mut self) -> Option<(usize, (u64, Option<Task<Option<TurnStart>>>))> {
        let generation = self.turn_files_pending;
        if generation == 0 {
            return None;
        }
        let end = self.entries.len().checked_sub(1)?;
        let pending = self.turn_files_pending_task.take();
        Some((end, (generation, pending)))
    }
}

/// Whether `end` is still an entry of the turn that began at `prompt`:
/// the prompt is still the user entry that began it and `end` is not
/// before it. Entries after `end` do not refuse it: unprompted work can
/// append answers while the closing checkpoint still runs, and the card
/// still hangs on the prompted turn's own last entry, whose identity
/// `store_turn_files` checks separately.
fn is_turn_files_end(entries: &[ThreadEntry], end: usize, prompt: usize) -> bool {
    entries.get(end).is_some()
        && end >= prompt
        && matches!(entries.get(prompt), Some(ThreadEntry::User { .. }))
}

/// The rows of a finished turn: the checkpoint comparison in a Git
/// repository; the reported edits alone outside one, and when a checkpoint
/// fails. A failed checkpoint is logged.
async fn compute_files(
    pending: Option<Task<Option<TurnStart>>>,
    reported: Vec<ComputedDiff>,
) -> Vec<ComputedDiff> {
    let opening = match pending {
        Some(task) => task.await,
        None => None,
    };
    let Some(start) = opening else {
        return reported;
    };
    match start.finish().await {
        Ok(rows) => rows,
        Err(error) => {
            log::warn!("the closing checkpoint of a turn failed: {error:#}");
            reported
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
            git_diff::too_large_note(size),
        ));
    }
    if file.is_binary {
        return Some(with_note(
            path,
            renamed_from,
            is_new,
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
                "Not a text file".to_string(),
            ));
        }
        let mut diff_lines: Vec<super::DiffLine> =
            vec![super::DiffLine::Hunk("Not a text file".to_string())];
        let (added, removed, file_old, file_new) = if old_bad {
            let text = good_new.unwrap_or_default();
            let added = text.lines().count();
            diff_lines.extend(
                text.lines()
                    .map(|line| super::DiffLine::Added(line.to_string())),
            );
            let file_old = if is_new { None } else { Some(String::new()) };
            (added, 0, file_old, text)
        } else {
            let text = good_old.unwrap_or_default();
            let removed = text.lines().count();
            diff_lines.extend(
                text.lines()
                    .map(|line| super::DiffLine::Removed(line.to_string())),
            );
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
            state: super::DiffState::Ready,
            place: None,
            line: None,
            renamed_from,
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
        return Some(ComputedDiff::with_note(
            path,
            old_text.is_none(),
            Default::default(),
            git_diff::too_large_note(size),
        ));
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
    Some(row)
}

fn with_note(
    path: PathBuf,
    renamed_from: Option<PathBuf>,
    is_new: bool,
    note: String,
) -> ComputedDiff {
    let mut row = ComputedDiff::with_note(path, is_new, Default::default(), note);
    row.renamed_from = renamed_from;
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
