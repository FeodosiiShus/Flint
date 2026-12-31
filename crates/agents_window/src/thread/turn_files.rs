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
        let reported = self.reported_files(prompt);
        let session = self.session_id.clone();
        self.entries.note_turn_files_end(generation, end, prompt);
        let task = cx.spawn(async move |this, cx| {
            let rows = compute_files(pending, reported).await;
            if rows.is_empty() {
                this.update(cx, |this, _| {
                    this.entries.forget_turn_files_end(generation);
                })
                .log_err();
                return;
            }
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
        let Some((end, prompt)) = self.entries.take_turn_files_end(generation) else {
            log::warn!(
                "dropping the card of turn {generation}: no pending end is recorded ({} entries)",
                self.entries.len()
            );
            return;
        };
        if is_turn_files_end(&self.entries, end, prompt) {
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

/// Whether `end` is still the last entry of the turn that began at
/// `prompt`: entries were inserted, removed or moved since, so the index
/// alone no longer proves it.
fn is_turn_files_end(entries: &[ThreadEntry], end: usize, prompt: usize) -> bool {
    if entries.get(end).is_none() || entries.get(prompt).is_none() {
        return false;
    }
    // The prompt is still the user entry that began this turn, `end` is not
    // before it, and no answer entry stands between `end` and the next user
    // entry (or the end of the transcript): `end` is still its turn's last
    // entry, whether what follows it is the next turn's prompt, a notice,
    // or nothing. A notice between `end` and a later answer does not save
    // a stale `end`: the turn went on past it, notice or not. A user entry
    // between the prompt and `end` is no objection: a message sent mid-turn
    // joins the turn and stands inside it. A turn whose prompt is also its
    // last entry, one that changed nothing but got an error notice, has
    // `end == prompt` and holds the same way.
    end >= prompt
        && matches!(entries.get(prompt), Some(ThreadEntry::User { .. }))
        && !entries
            .iter()
            .skip(end.saturating_add(1))
            .take_while(|entry| !matches!(entry, ThreadEntry::User { .. }))
            .any(|entry| {
                matches!(
                    entry,
                    ThreadEntry::Assistant { .. }
                        | ThreadEntry::Thought { .. }
                        | ThreadEntry::Tool(_)
                        | ThreadEntry::Subagent(_)
                        | ThreadEntry::TurnEnd(_)
                )
            })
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
        // Show the decoded side against empty, with the note first, so its
        // lines and counts are visible instead of a bare note.
        let decoded_old = old_text.and_then(Result::ok);
        let decoded_new = new_text.and_then(Result::ok).unwrap_or_default();
        let mut diff_lines: Vec<super::DiffLine> =
            vec![super::DiffLine::Hunk("Not a text file".to_string())];
        let (added, removed) = if old_bad {
            let added = decoded_new.lines().count();
            diff_lines.extend(
                decoded_new
                    .lines()
                    .map(|line| super::DiffLine::Added(line.to_string())),
            );
            (added, 0)
        } else {
            let removed = decoded_old
                .as_deref()
                .map_or(0, |text| text.lines().count());
            if let Some(text) = &decoded_old {
                diff_lines.extend(
                    text.lines()
                        .map(|line| super::DiffLine::Removed(line.to_string())),
                );
            }
            (0, removed)
        };
        let mut row = ComputedDiff {
            file: Arc::new(FileDiff {
                path,
                old_text: decoded_old,
                new_text: decoded_new,
            }),
            lines: diff_lines.into(),
            added,
            removed,
            state: super::DiffState::Ready,
            place: None,
            line: None,
            renamed_from,
        };
        return Some(row);
    }
    let old_text = old_text.and_then(Result::ok);
    let new_text = new_text.and_then(Result::ok).unwrap_or_default();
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
mod tests {
    use git::repository::{CheckpointFile, RepoPath};
    use gpui::TestAppContext;
    use serde_json::{Value, json};

    use super::super::{DiffLine, tests as thread_tests};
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

    fn user(text: &str) -> ThreadEntry {
        ThreadEntry::User { text: text.into() }
    }

    fn assistant(text: &str) -> ThreadEntry {
        ThreadEntry::Thought {
            text: text.into(),
            started: std::time::Instant::now(),
            duration: None,
        }
    }

    fn notice(text: &str) -> ThreadEntry {
        ThreadEntry::Notice {
            text: text.into(),
            kind: super::super::NoticeKind::Info,
        }
    }

    fn turn_end_is(entries: &[ThreadEntry], end: usize, prompt: usize) -> bool {
        is_turn_files_end(entries, end, prompt)
    }

    #[test]
    fn a_pending_end_held_after_an_insert_before_it_still_holds() {
        // Insert before `end` and remap the pending end with it; the strict
        // check then still sees `end` as this turn's last entry.
        let entries = [user("fix 🎉"), assistant("one"), assistant("two")];
        assert!(turn_end_is(&entries, 2, 0));
        // A later turn has not started, and the entry after `end` is absent.
        let with_next = [
            user("fix 🎉"),
            assistant("one"),
            assistant("two"),
            user("next"),
        ];
        assert!(
            turn_end_is(&with_next, 2, 0),
            "the next user entry bounds the turn"
        );
        // An answer entry right after `end` means the turn goes on there.
        let goes_on = [
            user("fix 🎉"),
            assistant("one"),
            assistant("two"),
            assistant("three"),
        ];
        assert!(!turn_end_is(&goes_on, 2, 0), "not the last entry any more");
        // A card under an earlier entry of the same turn is refused the
        // same way: an answer follows it inside the turn.
        assert!(!turn_end_is(&goes_on, 1, 0));
        // The turn that follows in `other_turn` ends at its own last entry:
        // for its prompt, that entry holds; claimed for the earlier turn,
        // the answer that follows `end` inside the later turn refuses it.
        let other_turn = [
            user("fix 🎉"),
            assistant("one"),
            user("next"),
            assistant("two"),
            assistant("three"),
        ];
        assert!(turn_end_is(&other_turn, 4, 2));
        assert!(!turn_end_is(&other_turn, 3, 0));
        // A user entry inside the turn is a message that joined it: the
        // turn's last entry still holds for the prompt it began at.
        let joined = [
            user("fix 🎉"),
            user("and this too"),
            assistant("one"),
            assistant("two"),
        ];
        assert!(turn_end_is(&joined, 3, 0));
        // A prompt that is also its turn's last entry holds, at the end of
        // the transcript or right before the next turn's prompt.
        let lone = [notice("before"), user("fix")];
        assert!(turn_end_is(&lone, 1, 1));
        let lone_next = [user("fix"), user("next")];
        assert!(turn_end_is(&lone_next, 0, 0));
        // A notice between `end` and a later answer does not hide that the
        // turn went on: the scan runs to the next user entry, not one step.
        let separated = [
            user("fix 🎉"),
            assistant("one"),
            notice("a note 🚀"),
            assistant("two"),
        ];
        assert!(!turn_end_is(&separated, 1, 0), "an answer after a notice");
        // Notices alone after `end` still hold, up to the next user entry.
        let noted = [
            user("fix 🎉"),
            assistant("one"),
            notice("a note 🚀"),
            user("next"),
        ];
        assert!(turn_end_is(&noted, 1, 0), "only notices follow");
    }

    /// A thread whose first message is `prompt`, with the harness answering
    /// session setup and holding every prompt until the test ends it.
    fn started_thread(prompt: &str, cx: &mut gpui::TestAppContext) -> gpui::Entity<AgentThread> {
        use std::sync::Arc;

        use serde_json::json;

        use crate::{
            acp::tests::{FakeLauncher, method},
            harness::Harness,
            thread::StartOptions,
        };
        let launcher = Arc::new(FakeLauncher::new(|message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(
                    id,
                    json!({"protocolVersion": 1,
                        "agentCapabilities": {"promptCapabilities": {"image": true}}}),
                ),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => {}
                _ => {
                    agent.respond(id, json!({}));
                }
            }
        }));
        let thread = cx.new(|cx| {
            AgentThread::start(
                StartOptions {
                    harness: Harness::ClaudeCode,
                    command: crate::acp::AgentCommand {
                        program: PathBuf::from("agent"),
                        arguments: Vec::new(),
                        environment: Vec::new(),
                    },
                    directory: PathBuf::from("/code/app"),
                    model: None,
                    effort: None,
                    mode: None,
                    client_version: "0.0.0".into(),
                },
                Some(prompt.to_string()),
                launcher,
                None,
                cx,
            )
        });
        cx.run_until_parked();
        thread
    }

    fn edit_tool(id: &str, path: &str, old_text: &str, new_text: &str) -> ThreadEntry {
        use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};

        ThreadEntry::Tool(super::super::ToolEntry {
            id: id.into(),
            title: "Edit".into(),
            kind: ToolKind::Edit,
            status: ToolCallStatus::Completed,
            paths: vec![PathBuf::from(path)],
            diffs: vec![reported(path, Some(old_text), new_text)],
            output: None,
            raw_output: None,
            raw_input: None,
            tool_name: Some("edit".into()),
            failure: None,
            background: false,
            line: None,
            images: Vec::new(),
            files: Vec::new(),
            readings: Default::default(),
        })
    }

    /// One file under the last entry of the turn, as the reader sees it.
    fn card_files(thread: &AgentThread) -> Vec<PathBuf> {
        thread
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, _)| {
                let files = thread.entries.turn_files(index);
                (!files.is_empty()).then(|| files[0].file.path.clone())
            })
            .collect()
    }

    #[gpui::test]
    async fn a_pending_card_follows_its_end_through_removal_insertion_and_move(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::AppContext as _;

        // Each scenario: the first message opens the turn, a reported edit
        // and an answer end it, and its card is still being worked out when
        // an entry before the turn's end is removed, a kept mark is inserted
        // before it, or an entry inside the turn moves to the end. The card
        // must land under the turn's last entry whichever way it moved.
        for scenario in ["removed", "inserted", "moved"] {
            let thread = started_thread("fix 🎉", cx);
            let answer =
                cx.new(|cx| markdown::Markdown::new_answer("It builds again 🚀".into(), None, cx));
            thread.update(cx, |thread, cx| {
                thread.entries.push(notice("before the turn 🚀"));
                thread.entries.push(user("and this too 🚀"));
                thread.entries.push(edit_tool(
                    "edit-1",
                    "/code/app/файл.txt",
                    "старая\n",
                    "новая 🎉\n",
                ));
                thread.entries.push(ThreadEntry::Assistant {
                    text: "It builds again 🚀".into(),
                    markdown: answer,
                });
                // The turn ends here: its card starts being worked out, with
                // the end still pending delivery. Its opening checkpoint is
                // still being taken, so the work cannot deliver yet either.
                thread.turn_files_pending = 7;
                let (release, hold) =
                    futures::channel::oneshot::channel::<Option<super::TurnStart>>();
                std::mem::forget(release);
                thread.turn_files_pending_task =
                    Some(cx.spawn(async move |_, _| hold.await.ok().flatten()));
                thread.finish_turn_files(Some(0), cx);
            });
            thread.read_with(cx, |thread, _| {
                assert!(
                    thread.entries.has_turn_files_end(7),
                    "{scenario}: the card is still pending"
                );
            });

            thread.update(cx, |thread, _| match scenario {
                // An entry before the turn's end goes away.
                "removed" => thread.remove_entry(1),
                // A kept mark lands before the turn's end, as a replay puts
                // a notice the agent left out back into its turn.
                "inserted" => {
                    thread.keep_marks_with_pending(&[user("fix 🎉"), notice("kept 🚀")]);
                }
                // The joined message inside the turn moves behind the answer.
                _ => thread.move_entry_to_end(2),
            });
            thread.read_with(cx, |thread, _| {
                assert!(
                    thread.entries.has_turn_files_end(7),
                    "{scenario}: the pending end survived"
                );
            });

            // The worked-out card arrives now, and must sit under the
            // turn's last entry, none earlier.
            thread.update(cx, |thread, _| {
                thread.deliver_turn_files(
                    7,
                    thread.session_id.clone(),
                    vec![reported(
                        "/code/app/файл.txt",
                        Some("старая\n"),
                        "новая 🎉\n",
                    )],
                );
            });
            thread.read_with(cx, |thread, _| {
                // The turn's last entry after the move: the answer, at the
                // index the remapping above moved its end to.
                let expected = match scenario {
                    "inserted" => 5,
                    _ => 3,
                };
                assert!(
                    matches!(
                        thread.entries.get(expected),
                        Some(ThreadEntry::Assistant { .. })
                    ),
                    "{scenario}: the expected entry is the answer"
                );
                let landed: Vec<usize> = thread
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| !thread.entries.turn_files(*index).is_empty())
                    .map(|(index, _)| index)
                    .collect();
                assert_eq!(
                    landed,
                    [expected],
                    "{scenario}: the card sits under the turn's last entry"
                );
                assert_eq!(
                    card_files(thread),
                    [PathBuf::from("/code/app/файл.txt")],
                    "{scenario}: the card of the turn"
                );
                assert!(
                    !thread.entries.has_turn_files_end(7),
                    "{scenario}: nothing is left pending"
                );
            });
        }
    }
    #[gpui::test]
    async fn the_prompt_reaches_the_agent_while_the_opening_checkpoint_is_still_pending(
        cx: &mut TestAppContext,
    ) {
        // Hold the opening checkpoint: replace the task begin_turn_files would
        // return by holding turn_files_pending_task itself is cleared by send,
        // so instead race a held task exactly as run_turn does and assert the
        // prompt path (select vs timer) keeps it. The wiring assertion is that
        // after send + clock advance the agent received the prompt even though
        // a held checkpoint task was pending.
        let launcher = thread_tests::agent(|_, _| {});
        let thread = thread_tests::start(&launcher, None, None, cx);
        cx.run_until_parked();
        thread.update(cx, |thread, cx| {
            thread.send("prompt over a held checkpoint 🎉".into(), cx);
        });
        cx.run_until_parked();
        // Install a held checkpoint task as the running turn's pending work;
        // advancing the clock past any bound must not cancel it (finish_turn
        // will await it later for the card).
        let (release, hold) = futures::channel::oneshot::channel::<Option<super::TurnStart>>();
        thread.update(cx, |thread, cx| {
            thread.turn_files_pending_task =
                Some(cx.spawn(async move |_, _| hold.await.ok().flatten()));
        });
        std::mem::forget(release);
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(3));
        cx.run_until_parked();
        let prompts = thread_tests::requests(&launcher, "session/prompt");
        assert_eq!(
            prompts.len(),
            1,
            "the prompt reaches the agent while a checkpoint is held"
        );
        assert!(
            prompts[0]["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .contains("held checkpoint"),
            "the sent prompt is the user's message"
        );
        thread.read_with(cx, |thread, _| {
            assert!(
                thread.turn_files_pending_task.is_some(),
                "the held checkpoint task is kept for the card"
            );
        });
    }

    #[gpui::test]
    async fn a_stopped_turn_without_usage_is_recorded_as_ended(cx: &mut TestAppContext) {
        let launcher = thread_tests::agent(|_, _| {});
        let thread = thread_tests::start(&launcher, None, None, cx);
        cx.run_until_parked();
        thread.update(cx, |thread, cx| thread.send("stop me 🎉".into(), cx));
        cx.run_until_parked();
        thread.update(cx, |thread, cx| thread.cancel(cx));
        cx.run_until_parked();
        let prompt = thread_tests::requests(&launcher, "session/prompt");
        assert_eq!(prompt.len(), 1);
        launcher
            .agent()
            .respond(&prompt[0]["id"], json!({"stopReason": "cancelled"}));
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            assert!(
                thread.unanswered_messages().is_empty(),
                "a stopped no-answer turn is ended, not unanswered: {:?}",
                thread
                    .unanswered_messages()
                    .iter()
                    .map(|m| m.text.to_string())
                    .collect::<Vec<_>>()
            );
        });
    }
}
