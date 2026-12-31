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
    collections::HashMap,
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
    /// checkpoint's task. The caller awaits it before the prompt goes out,
    /// so no write of the turn can land in the opening snapshot; taking it
    /// runs in the background, so the message itself is not held up beyond
    /// that wait. `generation` is the running turn's, so that the work of
    /// this turn reaches its own entry even if the thread opens another
    /// session or the next turn ends before it is done.
    pub(super) fn begin_turn_files(
        &mut self,
        generation: u64,
        cx: &mut Context<Self>,
    ) -> Option<Task<Option<TurnStart>>> {
        // The thread's file system comes from the app state. Where there is
        // none, there is no folder to look at either.
        self.turn_files_pending = generation;
        self.turn_files_pending_task = None;
        let fs = self.fs.clone()?;
        let folder = self.working_directory().to_path_buf();
        let task = TurnStart::begin(fs, folder, cx);
        Some(task)
    }

    /// The files the turn changed, combined from what the agent reported.
    /// Used when there is no repository or a checkpoint failed.
    fn reported_files(&self, prompt: usize) -> Vec<ComputedDiff> {
        let mut reported: Vec<ComputedDiff> = Vec::new();
        for entry in self.entries.iter().skip(prompt) {
            let ThreadEntry::Tool(tool) = entry else {
                continue;
            };
            reported.extend(tool.diffs.iter().cloned());
        }
        combine(reported)
    }

    /// Works out the files of the turn that just ended, once, and stores them
    /// under the turn's last entry. Each turn keeps its own task until it
    /// reaches its entry: a later turn, or another session opened meanwhile,
    /// neither takes it away nor receives it. `generation` is the finished
    /// turn's, and `end` the last entry of the turn, taken when the turn
    /// ends. `prompt` is the entry the turn began at, for the reports.
    pub(super) fn finish_turn_files(&mut self, prompt: Option<usize>, cx: &mut Context<Self>) {
        let Some(prompt) = prompt else {
            return;
        };
        let Some((end, (generation, pending))) = self.turn_files_end() else {
            return;
        };
        // A turn that is asked for again from its own last entry must not
        // lose that card: delivering below replaces it.
        self.entries.remove_turn_files(end);
        let reported = self.reported_files(prompt);
        let turn = FinishedTurnFiles { pending };
        let session = self.session_id.clone();
        self.turn_files_ends.insert(generation, (end, prompt));
        let task = cx.spawn(async move |this, cx| {
            let rows = compute_files(turn, reported).await;
            if rows.is_empty() {
                this.update(cx, |this, _| {
                    this.turn_files_ends.remove(&generation);
                })
                .log_err();
                return;
            }
            this.update(cx, |this, cx| {
                this.deliver_turn_files(generation, session.clone(), end, rows);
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
        end: usize,
        rows: Vec<ComputedDiff>,
    ) {
        if self.session_id == session {
            let prompt = self
                .turn_files_ends
                .get(&generation)
                .map(|(_, prompt)| *prompt);
            if self.turn_files_end_is(end, prompt) {
                self.entries.set_turn_files(end, rows);
            }
            self.turn_files_ends.remove(&generation);
        } else {
            self.turn_files_waiting
                .insert(generation, (session, end, rows));
        }
    }

    /// Whether `end` is still the last entry of the turn that began at
    /// `prompt`: entries were inserted, removed or moved since, so the index
    /// alone no longer proves it.
    fn turn_files_end_is(&self, end: usize, prompt: Option<usize>) -> bool {
        let Some(prompt) = prompt else {
            return false;
        };
        if self.entries.get(end).is_none() || self.entries.get(prompt).is_none() {
            return false;
        }
        // The prompt is still the user entry that began this turn, and no
        // later user entry sits between it and `end`: the card still belongs
        // to this turn, wherever insertions or removals moved it to. The
        // index in `turn_files_ends` was remapped on every such move, so
        // `end` is that turn's last entry, not a later turn's.
        end >= prompt
            && matches!(self.entries.get(prompt), Some(ThreadEntry::User { .. }))
            && end > prompt
            && !self
                .entries
                .iter()
                .skip(prompt + 1)
                .take(end - prompt - 1)
                .any(|entry| matches!(entry, ThreadEntry::User { .. }))
            && !matches!(self.entries.get(end), Some(ThreadEntry::User { .. }))
    }

    /// The cards waiting for the session shown now.
    pub(super) fn take_waiting_turn_files(&mut self) {
        let session = self.session_id.clone();
        let waiting = std::mem::take(&mut self.turn_files_waiting);
        for (generation, (of_session, end, rows)) in waiting {
            if of_session == session {
                let prompt = self
                    .turn_files_ends
                    .get(&generation)
                    .map(|(_, prompt)| *prompt);
                if self.turn_files_end_is(end, prompt) {
                    self.entries.set_turn_files(end, rows);
                }
                self.turn_files_ends.remove(&generation);
            } else {
                self.turn_files_waiting
                    .insert(generation, (of_session, end, rows));
            }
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

/// What a finished turn still owes its card: its opening checkpoint, still
/// being taken.
pub(super) struct FinishedTurnFiles {
    pending: Option<Task<Option<TurnStart>>>,
}

impl FinishedTurnFiles {
    /// The opening checkpoint, waiting for the one still being taken if need be.
    async fn opened(self) -> Option<TurnStart> {
        match self.pending {
            Some(task) => task.await,
            None => None,
        }
    }
}

/// The rows of a finished turn: the checkpoint comparison in a Git
/// repository; the reported edits alone outside one, and when a checkpoint
/// fails. A failed checkpoint is logged.
async fn compute_files(turn: FinishedTurnFiles, reported: Vec<ComputedDiff>) -> Vec<ComputedDiff> {
    let Some(start) = turn.opened().await else {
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

/// One row for a file that differs between the checkpoints. A file whose text
/// cannot be decoded is shown with a note, as the other diffs in the
/// conversation show one, instead of being dropped silently.
fn checkpoint_row(file: &CheckpointFile, work_directory: &Path) -> Option<ComputedDiff> {
    let path = work_directory.join(file.path.as_std_path());
    let renamed_from = file
        .renamed_from
        .as_ref()
        .map(|old| work_directory.join(old.as_std_path()));
    if file.is_binary {
        return Some(with_note(
            path,
            renamed_from,
            file.old_content.is_none(),
            "Not a text file".to_string(),
        ));
    }
    let old_text = match file.old_content.as_deref() {
        Some(bytes) => match decode_git_text(bytes.to_vec()) {
            Ok(text) => Some(text),
            Err(_) => {
                return Some(with_note(
                    path,
                    renamed_from,
                    false,
                    "Not a text file".to_string(),
                ));
            }
        },
        None => None,
    };
    let new_text = match file.new_content.as_deref() {
        Some(bytes) => match decode_git_text(bytes.to_vec()) {
            Ok(text) => text,
            Err(_) => {
                return Some(with_note(
                    path,
                    renamed_from,
                    false,
                    "Not a text file".to_string(),
                ));
            }
        },
        None => String::new(),
    };
    if renamed_from.is_none() && old_text.as_deref() == Some(new_text.as_str()) {
        return None;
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
    use git::repository::{CheckpointFile, RepoPath};

    use super::super::DiffLine;
    use super::*;

    fn reported(path: &str, old_text: Option<&str>, new_text: &str) -> ComputedDiff {
        ComputedDiff::new(FileDiff {
            path: PathBuf::from(path),
            old_text: old_text.map(ToOwned::to_owned),
            new_text: new_text.to_string(),
        })
    }

    fn checkpoint_file(
        path: &str,
        renamed_from: Option<&str>,
        old: Option<&[u8]>,
        new: Option<&[u8]>,
        is_binary: bool,
    ) -> CheckpointFile {
        CheckpointFile {
            path: RepoPath::new(path).expect("a repo path"),
            renamed_from: renamed_from.map(|old| RepoPath::new(old).expect("a repo path")),
            old_content: old.map(<[u8]>::to_vec),
            new_content: new.map(<[u8]>::to_vec),
            is_binary,
        }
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
        // And in a repository: the checkpoints of such a turn are equal, so
        // the file is not in the listing at all.
        let file = checkpoint_file("a.txt", None, Some(b"same\n"), Some(b"same\n"), false);
        assert!(checkpoint_row(&file, Path::new("/repo")).is_none());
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
    fn checkpoint_rows_name_added_deleted_renamed_and_space_paths() {
        let work = Path::new("/repo");
        let added = checkpoint_file(
            "a file with a space.txt",
            None,
            None,
            Some("-- x\n++ y\nдобавлено 🎉\n".as_bytes()),
            false,
        );
        let row = checkpoint_row(&added, work).expect("an added file is a row");
        assert_eq!(
            row.file.path,
            PathBuf::from("/repo/a file with a space.txt")
        );
        assert_eq!(
            row.lines
                .iter()
                .filter(|line| matches!(line, DiffLine::Added(_)))
                .count(),
            3,
            "lines that look like patch headers stay file text: {:?}",
            row.lines
        );

        let deleted = checkpoint_file(
            "deleted.txt",
            None,
            Some("удалить\n".as_bytes()),
            None,
            false,
        );
        let row = checkpoint_row(&deleted, work).expect("a deleted file is a row");
        assert_eq!(row.file.new_text, "");
        assert_eq!(row.file.old_text.as_deref(), Some("удалить\n"));

        let renamed = checkpoint_file(
            "new name.txt",
            Some("старое.txt"),
            Some("переименовать\n".as_bytes()),
            Some("переименовать\n".as_bytes()),
            false,
        );
        let row = checkpoint_row(&renamed, work).expect("a pure rename is a row");
        assert_eq!((row.added, row.removed), (0, 0));
        assert_eq!(row.renamed_from, Some(PathBuf::from("/repo/старое.txt")));
    }

    #[test]
    fn a_file_that_cannot_be_decoded_is_shown_with_a_note() {
        let file = checkpoint_file(
            "бинарный.bin",
            None,
            Some(b"\x89PNG\r\n\x1a\n\0\0"),
            Some(b"\x89PNG\r\n\x1a\n\0\x01"),
            false,
        );
        let row = checkpoint_row(&file, Path::new("/repo")).expect("the file is shown");
        assert!(
            row.lines
                .iter()
                .any(|line| matches!(line, DiffLine::Hunk(note) if note == "Not a text file")),
            "shown as the other diffs show it: {:?}",
            row.lines
        );
    }
}
