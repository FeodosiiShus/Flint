//! Files that something else than an edit tool changed while the agent worked: a formatter, a
//! generator, `mv` or `rm`. Agents don't tell about these, so what Git reports at the start of a
//! turn is compared with the disk after a command and at the end of the turn: the files that Git
//! reports then, and those it reported at the start, which a command may have taken back. What
//! the user changes in the meantime can't be told apart, so it counts too. Submodules and
//! repositories inside a checkout are checkouts of their own.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1014 lines")
)]

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use anyhow::Result;
use fs::{Fs, MTime};
use git::repository::RepoPath;
use gpui::Context;
use util::ResultExt as _;

use super::{
    AgentThread, ComputedDiff, DiffState, FileDiff, MAX_DIFF_BYTES, UncommittedFile,
    as_claude_shows, is_claude_plan,
};
use crate::{harness::Harness, worktree};

/// More files than this are not work to look through, but a folder that Git should ignore.
const MAX_FILES: usize = 1000;
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CHECKOUTS: usize = 64;

#[derive(Default)]
pub(super) struct CommandChanges {
    /// How the checkouts were when the turn started, until the turn's last changes are known.
    start: Option<Arc<TurnStart>>,
    /// The folders of subagents that were already asked to be read.
    subagent_folders: HashSet<PathBuf>,
    pub files: Vec<CommandChange>,
    /// The changes that are committed, kept because a commit can be taken back.
    pub(super) committed: Vec<CommandChange>,
    /// The edits of tools whose text a command took back and someone then replaced by the one of
    /// before the turn.
    pub(super) undone: Vec<Arc<FileDiff>>,
}

#[derive(Clone)]
pub(super) struct CommandChange {
    /// Goes from the file's text before the turn to the one after it.
    pub diff: ComputedDiff,
    /// The edits that tools made in the same turn, which the diff contains.
    pub covers: Vec<Arc<FileDiff>>,
    /// The last edit of a tool before the change.
    pub after: Option<Arc<FileDiff>>,
    pub writes: usize,
    pub(super) turn: Instant,
    /// Whether the file is gone.
    pub(super) is_removal: bool,
    /// The file that was removed in the same turn and had this one's text.
    pub(super) renamed_from: Option<PathBuf>,
    /// Set if Git no longer reported the file when the change was found, as after
    /// `git checkout -- .`. It is as in this commit without having been committed.
    clean_at: Option<Option<String>>,
}

/// A file that was left as in the last commit without a commit.
pub(crate) struct TakenBack {
    pub path: PathBuf,
    /// HEAD at that time.
    pub head: Option<String>,
    /// The text before the turn.
    pub before: Option<String>,
}

/// A turn that has just started.
pub(crate) struct NewTurn {
    started: Instant,
    earlier_edits: Vec<Arc<FileDiff>>,
    /// Where subagents that still run work.
    subagent_folders: Vec<PathBuf>,
}

#[derive(Clone)]
pub(crate) struct TurnStart {
    started: Instant,
    earlier_edits: Vec<Arc<FileDiff>>,
    /// The session's, and those in which subagents work, such as a worktree of their own.
    checkouts: Vec<Arc<Checkout>>,
}

pub(crate) struct Checkout {
    folder: PathBuf,
    work_directory: PathBuf,
    head: Option<String>,
    /// The files that were changed already.
    files: HashMap<RepoPath, FileState>,
}

struct FileState {
    /// Differs once the file is written again; `None` if there is no file.
    stamp: Option<(MTime, u64)>,
    text: FileText,
}

enum FileText {
    Missing,
    Text(String),
    /// Not a text, or too much of it.
    Unknown,
}

/// What is needed to find the changes of a turn without the thread.
pub(crate) struct CommandCheck {
    start: Arc<TurnStart>,
    is_last: bool,
    files: Vec<UncommittedFile>,
    known: Vec<CommandChange>,
}

pub(crate) struct FoundChanges {
    start: Arc<TurnStart>,
    is_last: bool,
    files: Vec<CommandChange>,
}

impl NewTurn {
    pub(crate) async fn read_checkouts(
        self,
        fs: &dyn Fs,
        folder: &Path,
        git_binary: Option<&Path>,
    ) -> Result<TurnStart> {
        let mut start = TurnStart {
            started: self.started,
            earlier_edits: self.earlier_edits,
            checkouts: Vec::new(),
        };
        for checkout in Checkout::read_all(fs, folder, git_binary).await? {
            start.add(Arc::new(checkout));
        }
        for folder in &self.subagent_folders {
            let checkouts = Checkout::read_all(fs, folder, git_binary)
                .await
                .log_err()
                .unwrap_or_default();
            for checkout in checkouts {
                start.add(Arc::new(checkout));
            }
        }
        // Kept even without a checkout: a subagent may work in one below the session's folder.
        Ok(start)
    }
}

impl TurnStart {
    /// Keeps the first reading of a checkout, which is the older one.
    fn add(&mut self, checkout: Arc<Checkout>) {
        let is_known = self
            .checkouts
            .iter()
            .any(|known| known.work_directory == checkout.work_directory);
        if !is_known {
            self.checkouts.push(checkout);
        }
    }
}

impl Checkout {
    /// The folder's checkout and, after it, those of the repositories inside it.
    pub(crate) async fn read_all(
        fs: &dyn Fs,
        folder: &Path,
        git_binary: Option<&Path>,
    ) -> Result<Vec<Self>> {
        let Some((checkout, nested)) = Self::read(fs, folder, git_binary).await? else {
            return Ok(Vec::new());
        };
        let mut checkouts = vec![checkout];
        let mut folders = VecDeque::from(nested);
        while checkouts.len() < MAX_CHECKOUTS
            && let Some(folder) = folders.pop_front()
        {
            // A broken repository inside must not keep the changes of the others.
            if let Some((checkout, nested)) = Self::read(fs, &folder, git_binary)
                .await
                .log_err()
                .flatten()
            {
                checkouts.push(checkout);
                folders.extend(nested);
            }
        }
        Ok(checkouts)
    }

    /// The checkout and the folders of the repositories directly inside it.
    async fn read(
        fs: &dyn Fs,
        folder: &Path,
        git_binary: Option<&Path>,
    ) -> Result<Option<(Self, Vec<PathBuf>)>> {
        let Some(found) = worktree::repository_for_folder(fs, folder, git_binary).await? else {
            return Ok(None);
        };
        let head = found.repository.head_sha().await;
        let mut bytes_left = MAX_BYTES;
        let mut files = HashMap::new();
        let changed = worktree::changed_paths(fs, &found).await?;
        for path in changed.files {
            let state = if files.len() < MAX_FILES {
                let path = found.work_directory.join(path.as_std_path());
                FileState::read(fs, &path, &mut bytes_left).await
            } else {
                FileState {
                    stamp: None,
                    text: FileText::Unknown,
                }
            };
            files.insert(path, state);
        }
        // A folder reached through a link is the same checkout.
        let work_directory = fs.canonicalize(&found.work_directory).await?;
        let checkout = Self {
            folder: folder.to_path_buf(),
            work_directory,
            head,
            files,
        };
        Ok(Some((checkout, changed.repositories)))
    }

    /// A repository that was not read when the turn started, such as a submodule that had no
    /// changes then: it is compared with its commit.
    async fn unread(fs: &dyn Fs, folder: &Path, git_binary: Option<&Path>) -> Result<Option<Self>> {
        let Some(found) = worktree::repository_for_folder(fs, folder, git_binary).await? else {
            return Ok(None);
        };
        Ok(Some(Self {
            folder: folder.to_path_buf(),
            work_directory: fs.canonicalize(&found.work_directory).await?,
            head: found.repository.head_sha().await,
            files: HashMap::new(),
        }))
    }
}

impl FileState {
    async fn read(fs: &dyn Fs, path: &Path, bytes_left: &mut u64) -> Self {
        let metadata = match fs.metadata(path).await {
            Ok(metadata) => metadata,
            Err(error) => {
                log::debug!("reading {}: {error:#}", path.display());
                return Self {
                    stamp: None,
                    text: FileText::Unknown,
                };
            }
        };
        let Some(metadata) = metadata else {
            return Self {
                stamp: None,
                text: FileText::Missing,
            };
        };
        let is_readable = !metadata.is_dir
            && !metadata.is_symlink
            && !metadata.is_fifo
            && metadata.len <= (MAX_DIFF_BYTES as u64).min(*bytes_left);
        let text = if is_readable {
            *bytes_left -= metadata.len;
            fs.load_bytes(path).await.ok().and_then(text_of)
        } else {
            None
        };
        Self {
            stamp: Some((metadata.mtime, metadata.len)),
            text: text.map_or(FileText::Unknown, FileText::Text),
        }
    }
}

fn text_of(bytes: Vec<u8>) -> Option<String> {
    let is_text = bytes.len() <= MAX_DIFF_BYTES && !bytes.contains(&0);
    is_text.then(|| String::from_utf8(bytes).ok()).flatten()
}

impl CommandCheck {
    pub(crate) async fn run(
        self,
        fs: &dyn Fs,
        folder: &Path,
        git_binary: Option<&Path>,
    ) -> Result<FoundChanges> {
        let mut changes = FoundChanges {
            start: self.start.clone(),
            is_last: self.is_last,
            files: Vec::new(),
        };
        let mut checkouts = VecDeque::from(self.start.checkouts.clone());
        let mut compared = self
            .start
            .checkouts
            .iter()
            .map(|checkout| checkout.work_directory.clone())
            .collect::<HashSet<_>>();
        while let Some(checkout) = checkouts.pop_front() {
            let found = self.run_in(&checkout, fs, git_binary).await;
            let (files, nested) = if checkout.folder == folder {
                found?
            } else {
                // A broken or removed worktree must not keep the changes of the session's folder.
                found.log_err().unwrap_or_default()
            };
            changes.files.extend(files);
            for folder in nested {
                if compared.len() >= MAX_CHECKOUTS {
                    break;
                }
                // Opening a repository that was read already would cost a Git process each time.
                if fs
                    .canonicalize(&folder)
                    .await
                    .is_ok_and(|folder| compared.contains(&folder))
                {
                    continue;
                }
                if let Some(checkout) = Checkout::unread(fs, &folder, git_binary)
                    .await
                    .log_err()
                    .flatten()
                    && compared.insert(checkout.work_directory.clone())
                {
                    checkouts.push_back(Arc::new(checkout));
                }
            }
        }
        pair_renames(&mut changes.files);
        Ok(changes)
    }

    async fn run_in(
        &self,
        start: &Checkout,
        fs: &dyn Fs,
        git_binary: Option<&Path>,
    ) -> Result<(Vec<CommandChange>, Vec<PathBuf>)> {
        let mut changes = Vec::new();
        let Some(found) = worktree::repository_for_folder(fs, &start.folder, git_binary).await?
        else {
            return Ok((changes, Vec::new()));
        };
        // A repository that is gone leaves the one around it in its place.
        if fs.canonicalize(&found.work_directory).await? != start.work_directory {
            return Ok((changes, Vec::new()));
        }
        let mut bytes_left = MAX_BYTES;
        let mut written = Vec::new();
        let changed = worktree::changed_paths(fs, &found).await?;
        let nested = changed.repositories;
        let reported = changed.files.into_iter().collect::<HashSet<_>>();
        let mut paths = reported.iter().cloned().collect::<Vec<_>>();
        paths.extend(
            start
                .files
                .keys()
                .filter(|path| !reported.contains(*path))
                .cloned(),
        );
        paths.sort();
        for path in paths {
            if written.len() == MAX_FILES {
                break;
            }
            let absolute = found.work_directory.join(path.as_std_path());
            let state = FileState::read(fs, &absolute, &mut bytes_left).await;
            if start
                .files
                .get(&path)
                .is_some_and(|before| before.stamp == state.stamp)
            {
                continue;
            }
            let text = match state.text {
                FileText::Text(text) => Some(text),
                FileText::Missing => None,
                FileText::Unknown => continue,
            };
            written.push((path, absolute, text));
        }
        if written.is_empty() {
            return Ok((changes, nested));
        }
        let revisions = |revision: &str| {
            written
                .iter()
                .map(|(path, ..)| format!("{revision}:{}", path.as_unix_str()))
                .collect::<Vec<_>>()
        };
        // Compared as they are stored: filtering an older commit fails for a file it lacks.
        let committed = found.repository.load_revisions(revisions("HEAD")).await?;
        let had_changes = written
            .iter()
            .any(|(path, ..)| start.files.contains_key(path));
        let head = if had_changes {
            found.repository.head_sha().await
        } else {
            start.head.clone()
        };
        let committed_before = match &start.head {
            Some(before) if head.as_ref() != Some(before) => {
                found.repository.load_revisions(revisions(before)).await?
            }
            Some(_) => committed.clone(),
            None => vec![None; committed.len()],
        };

        let checked_out =
            worktree::load_as_checked_out(found.repository.as_ref(), revisions("HEAD")).await?;

        let edited = self
            .files
            .iter()
            .map(|file| &file.path)
            .chain(self.known.iter().map(|change| &change.diff.file.path))
            .cloned()
            .collect::<Vec<_>>();
        // The agent may write the path to the same file in another way than Git.
        let edited = worktree::repo_paths(fs, &found, &edited)
            .await?
            .into_iter()
            .map(|(path, repo_path)| (repo_path, path.clone()))
            .collect::<HashMap<_, _>>();
        for ((((path, absolute, now), committed), committed_before), checked_out) in written
            .into_iter()
            .zip(committed)
            .zip(committed_before)
            .zip(checked_out)
        {
            let is_committed_since = committed != committed_before;
            // Its line endings need not be the ones a checkout would write.
            if is_committed_since && !reported.contains(&path) {
                continue;
            }
            let before = match start.files.get(&path).map(|before| &before.text) {
                Some(FileText::Text(text)) if !is_committed_since => Some(text.clone()),
                Some(FileText::Missing) if !is_committed_since => None,
                Some(FileText::Unknown) => continue,
                Some(FileText::Text(_) | FileText::Missing) | None => {
                    match checked_out.map(text_of) {
                        Some(Some(text)) => Some(text),
                        Some(None) => continue,
                        None => None,
                    }
                }
            };
            let clean_at = (!reported.contains(&path)).then(|| head.clone());
            let path = edited.get(&path).cloned().unwrap_or(absolute);
            if !is_claude_plan(&path) {
                changes.extend(
                    self.change_of(path, before, now)
                        .map(|change| CommandChange { clean_at, ..change }),
                );
            }
        }
        Ok((changes, nested))
    }

    /// What became of a file in this turn, unless it is what the tools say.
    fn change_of(
        &self,
        path: PathBuf,
        before: Option<String>,
        now: Option<String>,
    ) -> Option<CommandChange> {
        let now_text = now.as_deref().unwrap_or_default();
        let edits = self
            .files
            .iter()
            .find(|file| file.path == path)
            .map_or(&[][..], |file| file.edits.as_slice());
        let known = self
            .known
            .iter()
            .find(|change| change.turn == self.start.started && change.diff.path() == path);
        let change_with = |edit: &Arc<FileDiff>| {
            self.known
                .iter()
                .find(|change| Arc::ptr_eq(&change.diff.file, edit))
        };
        let earlier_edits = self
            .start
            .earlier_edits
            .iter()
            .map(Arc::as_ptr)
            .collect::<HashSet<_>>();
        let mut covers = known.map_or(Vec::new(), |known| known.covers.clone());
        covers.extend(
            edits
                .iter()
                .filter(|edit| {
                    !earlier_edits.contains(&Arc::as_ptr(edit)) && change_with(edit).is_none()
                })
                .cloned(),
        );
        let is_known_to_tools = if covers.is_empty() {
            before.as_deref() == now.as_deref()
        } else {
            let before_text = before.as_deref().unwrap_or_default();
            let raw_matches = text_after(before_text, &covers).as_deref() == Some(now_text);
            raw_matches || {
                let shown_covers = covers
                    .iter()
                    .map(|edit| {
                        edit.as_claude_shows()
                            .map(Arc::new)
                            .unwrap_or_else(|| edit.clone())
                    })
                    .collect::<Vec<_>>();
                text_after(&as_claude_shows(before_text), &shown_covers).as_deref()
                    == Some(as_claude_shows(now_text).as_ref())
            }
        };
        if is_known_to_tools {
            return None;
        }
        let after = match edits.last() {
            Some(last) => match change_with(last) {
                Some(change) => change.after.clone(),
                None => Some(last.clone()),
            },
            None => known.and_then(|known| known.after.clone()),
        };
        let is_removal = now.is_none();
        let file = FileDiff {
            path,
            old_text: before,
            new_text: now.unwrap_or_default(),
        };
        let (diff, writes) = match known {
            Some(known) if *known.diff.file == file => (known.diff.clone(), known.writes),
            Some(_) | None => {
                let mut diff = ComputedDiff::deferred(file);
                if diff.state == DiffState::Pending {
                    diff = ComputedDiff::computed(diff.file);
                }
                (diff, known.map_or(0, |known| known.writes) + 1)
            }
        };
        Some(CommandChange {
            diff,
            covers,
            after,
            writes,
            turn: self.start.started,
            is_removal,
            renamed_from: None,
            clean_at: None,
        })
    }
}

/// Finds the files that are new with the whole text of a removed one. Empty files say nothing
/// about where they came from.
fn pair_renames(changes: &mut [CommandChange]) {
    let mut removed = HashMap::<&str, Vec<&Path>>::new();
    for change in changes.iter().filter(|change| change.is_removal) {
        if let Some(text) = change.diff.file.old_text.as_deref()
            && !text.is_empty()
        {
            removed.entry(text).or_default().push(change.diff.path());
        }
    }
    let mut renames = HashMap::new();
    // Of several files with one text, the one of the same name has moved here, so those are
    // paired before any other takes it.
    for needs_same_name in [true, false] {
        for (index, change) in changes.iter().enumerate() {
            if change.is_removal
                || change.diff.file.old_text.is_some()
                || renames.contains_key(&index)
            {
                continue;
            }
            let Some(paths) = removed.get_mut(change.diff.file.new_text.as_str()) else {
                continue;
            };
            let position = if needs_same_name {
                paths
                    .iter()
                    .position(|path| path.file_name() == change.diff.path().file_name())
            } else {
                (!paths.is_empty()).then_some(0)
            };
            if let Some(position) = position {
                renames.insert(index, paths.remove(position).to_path_buf());
            }
        }
    }
    for (index, old_path) in renames {
        if let Some(change) = changes.get_mut(index) {
            change.renamed_from = Some(old_path);
        }
    }
}

/// The text that `edits` make of `text`, if each of them has its place there.
fn text_after(text: &str, edits: &[Arc<FileDiff>]) -> Option<String> {
    let mut text = text.to_string();
    for edit in edits {
        match edit.old_text.as_deref() {
            Some(old_text) => {
                let start = text.find(old_text)?;
                text.replace_range(start..start + old_text.len(), &edit.new_text);
            }
            None => text.clone_from(&edit.new_text),
        }
    }
    Some(text)
}

impl AgentThread {
    pub(crate) fn turn_started(&self) -> Option<Instant> {
        self.turn.as_ref().map(|turn| turn.started)
    }

    /// The running turn, for an agent that doesn't tell what its commands change.
    pub(crate) fn turn_to_compare(&self) -> Option<NewTurn> {
        match self.harness {
            // Its own log has these files.
            Harness::Omp => None,
            Harness::ClaudeCode | Harness::Codex | Harness::KiroCli => Some(NewTurn {
                started: self.turn_started()?,
                subagent_folders: self
                    .children
                    .iter()
                    .filter(|child| child.is_running())
                    .filter_map(|child| child.cwd.clone())
                    .chain(self.reported_folder().cloned())
                    .collect(),
                earlier_edits: self
                    .uncommitted_files()
                    .into_iter()
                    .flat_map(|file| file.edits)
                    .collect(),
            }),
        }
    }

    pub(crate) fn remember_turn_start(&mut self, start: TurnStart) {
        self.command_changes.subagent_folders.clear();
        self.command_changes.start = Some(Arc::new(start));
    }

    /// Whether changes may still be looked for, as after a turn that left subagents running.
    pub(crate) fn keeps_turn_start(&self) -> bool {
        self.command_changes.start.is_some()
    }

    /// The folders of running subagents that have not been read yet, each told once.
    pub(crate) fn take_subagent_folders(&mut self) -> Vec<PathBuf> {
        if self.command_changes.start.is_none() {
            return Vec::new();
        }
        let reported = self.reported_folder().cloned();
        let asked = &mut self.command_changes.subagent_folders;
        self.children
            .iter()
            .filter(|child| child.is_running())
            .filter_map(|child| child.cwd.as_ref())
            .chain(reported.as_ref())
            .filter(|folder| **folder != self.directory && asked.insert((*folder).clone()))
            .cloned()
            .collect()
    }

    pub(crate) fn remember_subagent_checkouts(&mut self, checkouts: Vec<Checkout>) {
        // Reading and comparing take turns, so no comparison of the old start is under way.
        if let Some(start) = &mut self.command_changes.start {
            let start = Arc::make_mut(start);
            for checkout in checkouts {
                start.add(Arc::new(checkout));
            }
        }
    }

    pub(crate) fn taken_back(&self) -> Vec<TakenBack> {
        self.command_changes
            .files
            .iter()
            .filter_map(|change| {
                Some(TakenBack {
                    path: change.diff.path().to_path_buf(),
                    head: change.clean_at.clone()?,
                    before: change.diff.file.old_text.clone(),
                })
            })
            .collect()
    }

    /// Drops the changes of the files whose text of before the turn is back.
    pub(crate) fn note_put_back(&mut self, paths: &HashSet<PathBuf>, cx: &mut Context<Self>) {
        let changes = &mut self.command_changes;
        changes.files.retain(|change| {
            let keep = change.clean_at.is_none() || !paths.contains(change.diff.path());
            if !keep {
                changes.undone.extend(change.covers.iter().cloned());
            }
            keep
        });
        self.refresh_changed_files(cx);
    }

    pub(crate) fn command_check(&self) -> Option<CommandCheck> {
        let start = self.command_changes.start.clone()?;
        let committed = self.committed_edit_pointers();
        Some(CommandCheck {
            // Commands and subagents in the background go on changing files without the turn.
            is_last: self.turn_started() != Some(start.started) && !self.has_background_work(),
            start,
            files: self.uncommitted_files(),
            known: self
                .command_changes
                .files
                .iter()
                .filter(|change| !committed.contains(&Arc::as_ptr(&change.diff.file)))
                .cloned()
                .collect(),
        })
    }

    /// Puts back the retired changes that are no longer committed, before the newer ones.
    pub(super) fn restore_command_changes(&mut self) {
        let committed = self.committed_edit_pointers();
        let changes = &mut self.command_changes;
        let (still_committed, mut restored): (Vec<_>, Vec<_>) =
            std::mem::take(&mut changes.committed)
                .into_iter()
                .partition(|change| committed.contains(&Arc::as_ptr(&change.diff.file)));
        changes.committed = still_committed;
        restored.append(&mut changes.files);
        changes.files = restored;
    }

    pub(crate) fn note_command_changes(&mut self, found: FoundChanges, cx: &mut Context<Self>) {
        let is_current = self
            .command_changes
            .start
            .as_ref()
            .is_some_and(|start| Arc::ptr_eq(start, &found.start));
        // Another conversation may have taken the place of this one.
        if !is_current {
            return;
        }
        if found.is_last {
            self.command_changes.start = None;
        }
        let committed = self.committed_edit_pointers();
        let known = self.command_changes.files.len();
        let mut retired = Vec::new();
        self.command_changes.files.retain(|change| {
            let is_committed = committed.contains(&Arc::as_ptr(&change.diff.file));
            let keep = change.turn != found.start.started && !is_committed;
            if !keep && is_committed {
                retired.push(change.clone());
            }
            keep
        });
        self.command_changes.committed.extend(retired);
        let is_as_before = self.command_changes.files.len() == known && found.files.is_empty();
        self.command_changes.files.extend(found.files);
        if !is_as_before {
            self.refresh_changed_files(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    #[allow(clippy::disallowed_methods)]
    fn git(directory: &Path, arguments: &[&str]) {
        let output = std::process::Command::new("git")
            .args(arguments)
            .current_dir(directory)
            .env("GIT_CONFIG_GLOBAL", "")
            .env("GIT_CONFIG_SYSTEM", "")
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@zed.dev")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@zed.dev")
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {arguments:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// A real repository with these files committed, whose text files are checked out with CRLF.
    fn repository(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let folder = directory
            .path()
            .canonicalize()
            .expect("the directory exists");
        write(&folder, ".gitattributes", "*.txt text eol=crlf\n");
        for (path, text) in files {
            write(&folder, path, text);
        }
        git(&folder, &["init", "-b", "main"]);
        git(&folder, &["add", "-A"]);
        git(&folder, &["commit", "-m", "first"]);
        (directory, folder)
    }

    fn write(folder: &Path, path: &str, text: &str) {
        std::fs::write(folder.join(path), text).expect("the file is written");
    }

    /// The changes of a turn in which `command` runs.
    async fn changes_of(
        folder: &Path,
        command: impl FnOnce(),
        cx: &mut TestAppContext,
    ) -> Vec<(Option<String>, usize, usize)> {
        let fs = fs::RealFs::new(None, cx.executor());
        let git_binary = which::which("git").expect("git is installed");
        let start = NewTurn {
            started: Instant::now(),
            earlier_edits: Vec::new(),
            subagent_folders: Vec::new(),
        }
        .read_checkouts(fs.as_ref(), folder, Some(&git_binary))
        .await
        .expect("the repository is read");
        command();
        let found = CommandCheck {
            start: Arc::new(start),
            is_last: true,
            files: Vec::new(),
            known: Vec::new(),
        }
        .run(fs.as_ref(), folder, Some(&git_binary))
        .await
        .expect("the changes are found");
        found
            .files
            .iter()
            .map(|change| {
                (
                    change.diff.file.old_text.clone(),
                    change.diff.added,
                    change.diff.removed,
                )
            })
            .collect()
    }

    #[gpui::test]
    async fn committed_texts_have_the_line_endings_of_the_checkout(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (_directory, folder) = repository(&[("a.txt", "one\r\ntwo\r\n")]);

        let changes = changes_of(&folder, || write(&folder, "a.txt", "one\r\nTWO\r\n"), cx).await;

        assert_eq!(changes, [(Some("one\r\ntwo\r\n".to_string()), 1, 1)]);
    }

    #[gpui::test]
    async fn a_new_file_removed_along_with_a_commit_is_a_change(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (_directory, folder) = repository(&[("a.txt", "one\r\n")]);
        write(&folder, "notes.txt", "note\n");

        let command = || {
            std::fs::remove_file(folder.join("notes.txt")).expect("the file is there");
            write(&folder, "a.txt", "two\r\n");
            git(&folder, &["commit", "-am", "second"]);
        };
        let changes = changes_of(&folder, command, cx).await;

        assert_eq!(changes, [(Some("note\n".to_string()), 0, 1)]);
    }

    #[gpui::test]
    async fn a_commit_of_other_line_endings_is_not_a_change(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (_directory, folder) = repository(&[("a.txt", "one\r\n")]);
        write(&folder, "new.txt", "new\n");

        let command = || {
            git(&folder, &["add", "-A"]);
            git(&folder, &["commit", "-m", "second"]);
        };
        let changes = changes_of(&folder, command, cx).await;

        assert_eq!(changes, []);
    }

    #[gpui::test]
    async fn a_linked_worktree_inside_the_repository_is_not_part_of_it(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (_directory, folder) = repository(&[("a.txt", "one\r\n")]);
        git(&folder, &["worktree", "add", "trees/other", "-b", "other"]);

        let command = || write(&folder, "trees/other/a.txt", "two\r\n");
        let changes = changes_of(&folder, command, cx).await;

        assert_eq!(changes, []);
    }

    /// A repository with a submodule in `libs/s` and a repository of its own in `nested`.
    fn repository_of_repositories() -> (tempfile::TempDir, tempfile::TempDir, PathBuf) {
        let (library, library_folder) = repository(&[("f", "one\n")]);
        let (directory, folder) = repository(&[("a.txt", "one\r\n")]);
        let source = library_folder.to_str().expect("the path is text");
        git(
            &folder,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                source,
                "libs/s",
            ],
        );
        git(&folder, &["commit", "-m", "submodule"]);
        let nested = folder.join("nested");
        std::fs::create_dir(&nested).expect("the folder is made");
        write(&nested, "g", "one\n");
        git(&nested, &["init", "-b", "main"]);
        git(&nested, &["add", "-A"]);
        git(&nested, &["commit", "-m", "first"]);
        (library, directory, folder)
    }

    #[gpui::test]
    async fn files_in_a_submodule_of_a_linked_worktree_are_changes(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (_library, _directory, folder) = repository_of_repositories();
        let worktrees = tempfile::tempdir().expect("a temporary directory");
        let worktree = worktrees
            .path()
            .canonicalize()
            .expect("the directory exists")
            .join("other");
        let path = worktree.to_str().expect("the path is text");
        git(&folder, &["worktree", "add", path, "-b", "other"]);
        git(
            &worktree,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "update",
                "--init",
            ],
        );

        let command = || write(&worktree, "libs/s/f", "one\ntwo\n");
        let changes = changes_of(&worktree, command, cx).await;

        assert_eq!(changes, [(Some("one\n".to_string()), 1, 0)]);
    }

    #[gpui::test]
    async fn files_in_submodules_and_nested_repositories_are_changes(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (_library, _directory, folder) = repository_of_repositories();

        let command = || {
            write(&folder, "libs/s/f", "one\ntwo\n");
            write(&folder, "nested/g", "one\ntwo\nthree\n");
        };
        let mut changes = changes_of(&folder, command, cx).await;
        // A submodule that was clean at the start is compared after the other checkouts.
        changes.sort_by_key(|(_, added, _)| *added);

        let before = Some("one\n".to_string());
        assert_eq!(changes, [(before.clone(), 1, 0), (before, 2, 0)]);
    }

    #[gpui::test]
    async fn work_taken_back_in_a_submodule_and_a_nested_repository_is_a_change(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let (_library, _directory, folder) = repository_of_repositories();
        write(&folder, "libs/s/f", "mine\n");
        write(&folder, "nested/notes", "note\n");

        let command = || {
            git(&folder.join("libs/s"), &["checkout", "--", "."]);
            std::fs::remove_file(folder.join("nested/notes")).expect("the file is there");
        };
        let changes = changes_of(&folder, command, cx).await;

        assert_eq!(
            changes,
            [
                (Some("mine\n".to_string()), 1, 1),
                (Some("note\n".to_string()), 0, 1)
            ]
        );
    }
}
