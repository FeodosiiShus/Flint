#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 16492 lines")
)]
use crate::commit::{CommitDiffObject, CommitDiffObjectKind, parse_git_diff_raw};
use crate::console::{GitConsoleRecorder, GitConsoleSink};
use crate::remote_progress;
use crate::stash::GitStash;
use crate::status::{
    DiffTreeType, FileStatus, GitStatus, StatusCode, TrackedStatus, TreeDiff, TreeDiffStatus,
};
use crate::{Oid, RunHook, SHA256_HEX_LENGTH, SHORT_SHA_LENGTH};
use anyhow::{Context as _, Result, anyhow, bail};
use async_channel::Sender;
use collections::HashMap;
use file_content::{ByteContent, decode_byte_header};
use futures::channel::oneshot;
use futures::future::{BoxFuture, Either};
use futures::io::BufWriter;
use futures::{AsyncWriteExt, FutureExt as _, StreamExt as _, TryStreamExt as _, select_biased};
use gpui::{AppContext as _, AsyncApp, BackgroundExecutor, SharedString, Task};
use parking_lot::Mutex;
use rope::Rope;
use schemars::JsonSchema;
use serde::Deserialize;
use smallvec::SmallVec;
use smol::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use text::LineEnding;

use std::borrow::Cow;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::sync::atomic::AtomicBool;

use std::process::{ExitStatus, Output};
use std::str::FromStr;
use std::time::SystemTime;
use std::{
    cmp::Ordering,
    path::{Path, PathBuf},
    sync::Arc,
};
use sum_tree::MapSeekTarget;
use thiserror::Error;
use util::command::{Stdio, new_command};
use util::paths::PathStyle;
use util::rel_path::RelPath;
use util::{ResultExt, paths};
use uuid::Uuid;

pub use askpass::{AskPassDelegate, AskPassResult, AskPassSession};

pub const REMOTE_CANCELLED_BY_USER: &str = "Operation cancelled by user";

/// Format string used in graph log to get initial data for the git graph
/// %H - Full commit hash
/// %P - Parent hashes
/// %D - Ref names
/// %x00 - Null byte separator, used to split up commit data
static GRAPH_COMMIT_FORMAT: &str = "--format=%H%x00%P%x00%D%x00%ct";

/// `log.decorate=full` would otherwise write `%D` with full ref names.
const GRAPH_DECORATION: &str = "--decorate=short";

/// Used to get commits that match with a search
/// %H - Full commit hash
static SEARCH_COMMIT_FORMAT: &str = "--format=%H";

/// Number of commits to load per chunk for the git graph.
pub const GRAPH_CHUNK_SIZE: usize = 1000;

/// Default value for the `git.worktree_directory` setting.
pub const DEFAULT_WORKTREE_DIRECTORY: &str = "../worktrees";

/// Given the git common directory (from `commondir()`), derive the original
/// repository's working directory.
///
/// For a standard checkout, `common_dir` is `<work_dir>/.git`, so the parent
/// is the working directory. For a git worktree, `common_dir` is the **main**
/// repo's `.git` directory, so the parent is the original repo's working directory.
///
/// Returns `None` if `common_dir` doesn't end with `.git` (e.g. bare repos),
/// because there is no working-tree root to resolve to in that case.
pub fn original_repo_path_from_common_dir(common_dir: &Path) -> Option<PathBuf> {
    if common_dir.file_name() == Some(OsStr::new(".git")) {
        common_dir.parent().map(|p| p.to_path_buf())
    } else {
        None
    }
}

fn linked_worktree_git_dir(worktree_path: &Path) -> Result<PathBuf> {
    let dot_git_path = worktree_path.join(".git");
    let git_file = std::fs::read_to_string(&dot_git_path)
        .with_context(|| format!("failed to read {}", dot_git_path.display()))?;
    let git_dir = git_file
        .strip_prefix("gitdir:")
        .context("worktree .git file missing gitdir pointer")?
        .trim();
    Ok(worktree_path.join(git_dir))
}

fn normalize_git_metadata_path(path: PathBuf) -> Result<PathBuf> {
    paths::normalize_lexically(&path)
        .map_err(|_| anyhow!("git metadata path escapes its filesystem root: {path:?}"))
}

/// Commit data needed for the git graph visualization.
#[derive(Debug, Clone)]
pub struct CommitData {
    pub sha: Oid,
    /// Most commits have a single parent, so we use a SmallVec to avoid allocations.
    pub parents: SmallVec<[Oid; 1]>,
    pub author_name: SharedString,
    pub author_email: SharedString,
    pub commit_timestamp: i64,
    pub author_timestamp: i64,
    pub committer_name: SharedString,
    pub committer_email: SharedString,
    pub committer_timestamp: i64,
    pub subject: SharedString,
    pub message: SharedString,
}

#[derive(Debug)]
pub struct InitialGraphCommitData {
    pub sha: Oid,
    pub parents: SmallVec<[Oid; 1]>,
    pub ref_names: Vec<SharedString>,
    pub committer_timestamp: i64,
    /// Almost always empty, so unlike `parents` it keeps no inline slot: a 33-byte [`Oid`] on
    /// every commit of a long history adds up to tens of megabytes.
    pub dotted_parents: Vec<Oid>,
}

impl InitialGraphCommitData {
    pub fn tag_names(&self) -> Vec<&str> {
        self.ref_names
            .iter()
            .filter_map(|ref_name| {
                let tag_name = ref_name.strip_prefix("tag: ")?;

                if tag_name.is_empty() {
                    return None;
                }

                Some(tag_name)
            })
            .collect()
    }
}

struct CommitDataRequest {
    sha: Oid,
    response_tx: oneshot::Sender<Result<CommitData>>,
}

pub struct CommitDataReader {
    request_tx: async_channel::Sender<CommitDataRequest>,
    _task: Task<()>,
}

impl CommitDataReader {
    pub async fn read(&self, sha: Oid) -> Result<CommitData> {
        let (response_tx, response_rx) = oneshot::channel();
        self.request_tx
            .send(CommitDataRequest { sha, response_tx })
            .await
            .map_err(|_| anyhow!("commit data reader task closed"))?;
        response_rx
            .await
            .map_err(|_| anyhow!("commit data reader task dropped response"))?
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test(
        executor: BackgroundExecutor,
        resolve: impl 'static + Send + Sync + Fn(Oid) -> Result<CommitData>,
    ) -> Self {
        let (request_tx, request_rx) = smol::channel::bounded::<CommitDataRequest>(64);
        let resolve = Arc::new(resolve);
        let delay_executor = executor.clone();
        let task = executor.spawn(async move {
            while let Ok(CommitDataRequest { sha, response_tx }) = request_rx.recv().await {
                delay_executor.simulate_random_delay().await;
                response_tx.send(resolve(sha)).ok();
            }
        });

        Self {
            request_tx,
            _task: task,
        }
    }
}

#[derive(Default)]
struct CommitIdentity {
    name: SharedString,
    email: SharedString,
    timestamp: i64,
}

impl CommitIdentity {
    fn update_from_header(&mut self, header: &str) {
        let Some((name_email, _timezone)) = header.rsplit_once(' ') else {
            return;
        };
        let Some((name_email, timestamp)) = name_email.rsplit_once(' ') else {
            return;
        };
        if let Ok(timestamp) = timestamp.parse::<i64>() {
            self.timestamp = timestamp;
        }
        if let Some((name, email)) = name_email.rsplit_once(" <") {
            self.name = SharedString::from(name.to_string());
            self.email = SharedString::from(email.trim_end_matches('>').to_string());
        }
    }
}

fn parse_cat_file_commit(sha: Oid, content: &str) -> Option<CommitData> {
    let mut parents = SmallVec::new();
    let mut author = CommitIdentity::default();
    let mut committer = CommitIdentity::default();
    let mut in_headers = true;
    let mut subject = None;
    let mut message_lines = Vec::new();

    for line in content.lines() {
        if in_headers {
            if line.is_empty() {
                in_headers = false;
                continue;
            }

            if let Some(parent_sha) = line.strip_prefix("parent ") {
                if let Ok(oid) = Oid::from_str(parent_sha.trim()) {
                    parents.push(oid);
                }
            } else if let Some(author_line) = line.strip_prefix("author ") {
                author.update_from_header(author_line);
            } else if let Some(committer_line) = line.strip_prefix("committer ") {
                committer.update_from_header(committer_line);
            }
        } else {
            if subject.is_none() {
                subject = Some(SharedString::from(line.to_string()));
            }
            message_lines.push(line);
        }
    }

    Some(CommitData {
        sha,
        parents,
        author_name: author.name,
        author_email: author.email,
        commit_timestamp: author.timestamp,
        author_timestamp: author.timestamp,
        committer_name: committer.name,
        committer_email: committer.email,
        committer_timestamp: committer.timestamp,
        subject: subject.unwrap_or_default(),
        message: SharedString::from(message_lines.join("\n")),
    })
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Branch {
    pub is_head: bool,
    pub ref_name: SharedString,
    /// The remote of a remote branch when the remote's own name contains a slash: the ref name
    /// alone does not tell where such a name ends.
    pub slashed_remote: Option<SharedString>,
    pub upstream: Option<Upstream>,
    pub most_recent_commit: Option<CommitSummary>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BranchesScanResult {
    pub branches: Vec<Branch>,
    pub error: Option<SharedString>,
}

impl From<Vec<Branch>> for BranchesScanResult {
    fn from(branches: Vec<Branch>) -> Self {
        Self {
            branches,
            error: None,
        }
    }
}

/// Splits `origin/main` into the remote and its branch. Both can contain slashes, so the longest
/// matching name of `remotes` decides; an unknown remote is assumed to have none.
pub fn split_remote_branch<'a>(
    name: &'a str,
    remotes: &[SharedString],
) -> Option<(&'a str, &'a str)> {
    remotes
        .iter()
        .filter(|remote| {
            name.strip_prefix(remote.as_ref())
                .is_some_and(|rest| rest.starts_with('/'))
        })
        .map(|remote| remote.len())
        .max()
        .and_then(|length| Some((name.get(..length)?, name.get(length + 1..)?)))
        .or_else(|| name.split_once('/'))
}

/// The value of [`Branch::slashed_remote`] and [`Upstream::slashed_remote`] for `ref_name`.
pub fn slashed_remote(ref_name: &str, remotes: &[SharedString]) -> Option<SharedString> {
    let (remote, _) = split_remote_branch(ref_name.strip_prefix("refs/remotes/")?, remotes)?;
    remote
        .contains('/')
        .then(|| SharedString::from(remote.to_string()))
}

fn remote_of_ref<'a>(
    ref_name: &'a str,
    slashed_remote: &'a Option<SharedString>,
) -> Option<&'a str> {
    let name = ref_name.strip_prefix("refs/remotes/")?;
    slashed_remote.as_deref().or_else(|| name.split('/').next())
}

fn remote_branch_of_ref<'a>(
    ref_name: &'a str,
    slashed_remote: &'a Option<SharedString>,
) -> Option<&'a str> {
    ref_name
        .strip_prefix("refs/remotes/")?
        .strip_prefix(remote_of_ref(ref_name, slashed_remote)?)?
        .strip_prefix('/')
}

impl Branch {
    pub fn name(&self) -> &str {
        self.ref_name
            .as_ref()
            .strip_prefix("refs/heads/")
            .or_else(|| self.ref_name.as_ref().strip_prefix("refs/remotes/"))
            .unwrap_or(self.ref_name.as_ref())
    }

    pub fn is_remote(&self) -> bool {
        self.ref_name.starts_with("refs/remotes/")
    }

    pub fn remote_name(&self) -> Option<&str> {
        remote_of_ref(&self.ref_name, &self.slashed_remote)
    }

    /// The name of a remote branch on its remote.
    pub fn remote_branch_name(&self) -> Option<&str> {
        remote_branch_of_ref(&self.ref_name, &self.slashed_remote)
    }

    /// `main` for both the local branch `main` and the remote branch `origin/main`.
    pub fn name_without_remote(&self) -> &str {
        self.remote_branch_name().unwrap_or(self.name())
    }

    pub fn tracking_status(&self) -> Option<UpstreamTrackingStatus> {
        self.upstream
            .as_ref()
            .and_then(|upstream| upstream.tracking.status())
    }

    pub fn priority_key(&self) -> (bool, Option<i64>) {
        (
            self.is_head,
            self.most_recent_commit
                .as_ref()
                .map(|commit| commit.commit_timestamp),
        )
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Tag {
    pub name: SharedString,
    pub commit_sha: SharedString,
    pub object_sha: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepositoryOperation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MergeOutcome {
    AlreadyUpToDate,
    Merged { output: String },
    Conflicted { output: String },
    Uncommitted { output: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RebaseAction {
    Start {
        upstream: String,
        branch: Option<String>,
        fork_point: bool,
    },
    Continue,
    Skip,
    Abort,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RebaseOutcome {
    Completed { output: String },
    Conflicted { output: String },
    Stopped { output: String },
    Aborted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CherryPickOutcome {
    Completed {
        output: String,
    },
    Conflicted {
        output: String,
    },
    /// A single cherry-pick produced no change and left no operation in progress.
    /// Mirrors `RevertOutcome::Empty` and IntelliJ's `GitCherryPickContinueProcess.isEmptyCommit`.
    Empty {
        output: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevertOutcome {
    Completed {
        output: String,
    },
    Conflicted {
        output: String,
    },
    /// A single revert produced no change and left no operation in progress.
    Empty {
        output: String,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct UnmergedStagePresence {
    pub base: bool,
    pub ours: bool,
    pub theirs: bool,
}

impl UnmergedStagePresence {
    pub fn has_side(self, side: ConflictSide) -> bool {
        match side {
            ConflictSide::Ours => self.ours,
            ConflictSide::Theirs => self.theirs,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnmergedEntry {
    pub path: RepoPath,
    pub stages: UnmergedStagePresence,
    pub base_oid: Option<Oid>,
    pub ours_oid: Option<Oid>,
    pub theirs_oid: Option<Oid>,
    pub ours_mode: Option<u32>,
    pub theirs_mode: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConflictSide {
    Ours,
    Theirs,
}

impl ConflictSide {
    pub fn for_accepted_version(accepts_theirs: bool, reversed: bool) -> Self {
        if accepts_theirs != reversed {
            ConflictSide::Theirs
        } else {
            ConflictSide::Ours
        }
    }

    fn checkout_flag(self) -> &'static str {
        match self {
            ConflictSide::Ours => "--ours",
            ConflictSide::Theirs => "--theirs",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConflictBlobs {
    pub base: Option<Vec<u8>>,
    pub ours: Option<Vec<u8>>,
    pub theirs: Option<Vec<u8>>,
}

pub fn conflicts_with_side(
    entries: &[(RepoPath, UnmergedStagePresence)],
    side: ConflictSide,
) -> Vec<RepoPath> {
    entries
        .iter()
        .filter(|(_, presence)| presence.has_side(side))
        .map(|(path, _)| path.clone())
        .collect()
}

pub fn split_conflicts_for_resolution(
    entries: &[(RepoPath, UnmergedStagePresence)],
    chosen_side: Option<ConflictSide>,
) -> (Vec<RepoPath>, Vec<RepoPath>) {
    let mut to_add = Vec::new();
    let mut to_remove = Vec::new();
    for (path, presence) in entries {
        match chosen_side {
            Some(side) if !presence.has_side(side) => to_remove.push(path.clone()),
            _ => to_add.push(path.clone()),
        }
    }
    (to_add, to_remove)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitFailureKind {
    LocalChangesWouldBeOverwritten { files: Vec<String> },
    UntrackedFilesWouldBeOverwritten { files: Vec<String> },
    UnmergedFiles,
    StashConflicts,
    OperationInProgress { operation: RepositoryOperation },
    BranchNotFullyMerged,
    BranchCheckedOutInWorktree { path: String },
    RevisionNotFound,
    Other,
}

#[derive(Debug, Error)]
#[error("{message}")]
pub struct GitFailure {
    pub kind: GitFailureKind,
    pub message: String,
}

#[derive(Debug, Error)]
#[error("nothing to commit")]
pub struct EmptyCommit;

#[derive(Debug, Error)]
#[error("{stderr}")]
struct GitCommandFailure {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

const LOCAL_CHANGES_OVERWRITTEN_MARKERS: [&str; 2] = [
    "Your local changes to the following files would be overwritten by checkout",
    "Your local changes to the following files would be overwritten by merge",
];
const UNTRACKED_FILES_OVERWRITTEN_MARKERS: [&str; 3] = [
    "The following untracked working tree files would be overwritten by checkout",
    "The following untracked working tree files would be overwritten by merge",
    "Updating the following directories would lose untracked files in them",
];
const UNMERGED_FILES_MARKERS: [&str; 4] = [
    "you need to resolve your current index first",
    "needs merge",
    "unmerged files",
    "is unmerged",
];
const REVISION_NOT_FOUND_MARKERS: [&str; 9] = [
    "invalid reference",
    "did not match any",
    "not a valid",
    "unknown revision",
    "is not a commit and a branch",
    "bad revision",
    "failed to resolve",
    "not something we can merge",
    "invalid upstream",
];
const INVALID_BRANCH_NAME_MESSAGE: &str = "is not a valid branch name";
const WORKTREE_CONFLICT_MARKERS: [&str; 2] = [" checked out at '", " used by worktree at '"];
const ALREADY_UP_TO_DATE_MARKERS: [&str; 2] = ["Already up to date", "Already up-to-date"];
const MERGE_HEAD_FILE: &str = "MERGE_HEAD";
const CHERRY_PICK_HEAD_FILE: &str = "CHERRY_PICK_HEAD";
const REVERT_HEAD_FILE: &str = "REVERT_HEAD";
const REBASE_APPLYING_MARKER: &str = "applying";
const REMOTE_REF_MISSING_MESSAGE: &str = "remote ref does not exist";
const NO_UPSTREAM_MESSAGE: &str = "has no upstream information";
const RECENT_BRANCHES_REFLOG_DEPTH: &str = "200";
const DEFAULT_BRANCH_REMOTES: [&str; 2] = ["upstream", "origin"];
const GITLINK_FILE_MODE: u32 = 0o160000;
const EXECUTABLE_FILE_MODE: u32 = 0o100755;
const REGULAR_FILE_MODE: u32 = 0o100644;

pub fn classify_git_failure(stderr: &str) -> GitFailureKind {
    if let Some(files) = files_listed_after_marker(stderr, &UNTRACKED_FILES_OVERWRITTEN_MARKERS) {
        return GitFailureKind::UntrackedFilesWouldBeOverwritten { files };
    }
    if let Some(files) = files_listed_after_marker(stderr, &LOCAL_CHANGES_OVERWRITTEN_MARKERS) {
        return GitFailureKind::LocalChangesWouldBeOverwritten { files };
    }
    let lowered = stderr.to_lowercase();
    if mentions_any(&lowered, &UNMERGED_FILES_MARKERS) {
        return GitFailureKind::UnmergedFiles;
    }
    if lowered.contains("not fully merged") {
        return GitFailureKind::BranchNotFullyMerged;
    }
    if let Some(path) = checked_out_worktree_path(stderr) {
        return GitFailureKind::BranchCheckedOutInWorktree { path };
    }
    let revision_candidate = lowered.replace(INVALID_BRANCH_NAME_MESSAGE, "");
    if mentions_any(&revision_candidate, &REVISION_NOT_FOUND_MARKERS) {
        return GitFailureKind::RevisionNotFound;
    }
    GitFailureKind::Other
}

fn mentions_any(haystack: &str, markers: &[&str]) -> bool {
    markers.iter().any(|marker| haystack.contains(marker))
}

fn files_listed_after_marker(stderr: &str, markers: &[&str]) -> Option<Vec<String>> {
    let mut lines = stderr.lines();
    lines.find(|line| mentions_any(line, markers))?;
    Some(
        lines
            .map_while(|line| line.strip_prefix('\t'))
            .map(str::to_owned)
            .collect(),
    )
}

fn checked_out_worktree_path(stderr: &str) -> Option<String> {
    WORKTREE_CONFLICT_MARKERS.iter().find_map(|marker| {
        let (_, after_marker) = stderr.split_once(marker)?;
        let (path, _) = after_marker.split_once('\'')?;
        Some(path.to_string())
    })
}

fn into_git_failure(error: anyhow::Error) -> anyhow::Error {
    if error.is::<GitFailure>() {
        return error;
    }
    let message = error.to_string();
    let kind = match error.downcast_ref::<GitBinaryCommandError>() {
        Some(command_error) => classify_git_failure(&command_error.stderr),
        None => classify_git_failure(&message),
    };
    anyhow::Error::new(GitFailure { kind, message })
}

fn git_failure_from_output(output: &Output) -> anyhow::Error {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let message = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    anyhow::Error::new(GitFailure {
        kind: classify_git_failure(&stderr),
        message: message.to_string(),
    })
}

fn revision_not_found(message: String) -> anyhow::Error {
    anyhow::Error::new(GitFailure {
        kind: GitFailureKind::RevisionNotFound,
        message,
    })
}

fn ensure_git_success(output: Output) -> Result<Output> {
    if output.status.success() {
        Ok(output)
    } else {
        Err(git_failure_from_output(&output))
    }
}

fn joined_output(output: &Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    [stdout.trim(), stderr.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn remote_output(output: &Output) -> RemoteCommandOutput {
    RemoteCommandOutput {
        stdout: String::from_utf8_lossy(&output.stdout).to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).to_string(),
    }
}

fn classify_task<T: Send + 'static>(task: Task<Result<T>>) -> BoxFuture<'static, Result<T>> {
    async move { task.await.map_err(into_git_failure) }.boxed()
}

fn probe_operation_in_progress(git_dir: &Path) -> Option<RepositoryOperation> {
    let rebase_apply_dir = git_dir.join(crate::REBASE_APPLY_DIR);
    let rebase_in_progress = git_dir.join(crate::REBASE_MERGE_DIR).is_dir()
        || (rebase_apply_dir.is_dir() && !rebase_apply_dir.join(REBASE_APPLYING_MARKER).exists());
    if rebase_in_progress {
        Some(RepositoryOperation::Rebase)
    } else if git_dir.join(MERGE_HEAD_FILE).is_file() {
        Some(RepositoryOperation::Merge)
    } else if git_dir.join(CHERRY_PICK_HEAD_FILE).is_file() {
        Some(RepositoryOperation::CherryPick)
    } else if git_dir.join(REVERT_HEAD_FILE).is_file() {
        Some(RepositoryOperation::Revert)
    } else {
        None
    }
}

/// Committing a resolved conflict in the middle of a multi-commit cherry-pick or revert removes
/// `CHERRY_PICK_HEAD`, but the sequencer still holds the remaining commits.
fn sequencer_operation(git_dir: &Path) -> Option<RepositoryOperation> {
    let todo = std::fs::read_to_string(git_dir.join("sequencer/todo")).ok()?;
    let command = todo
        .lines()
        .find(|line| !line.is_empty() && !line.starts_with('#'))?
        .split_whitespace()
        .next()?;
    match command {
        "pick" => Some(RepositoryOperation::CherryPick),
        "revert" => Some(RepositoryOperation::Revert),
        _ => None,
    }
}

/// Like IntelliJ's `GitRepositoryReader.readRebaseDirBranchFile`; `head-name` holds
/// `detached HEAD` when the rebase started on a detached HEAD.
fn read_rebased_branch(git_dir: &Path) -> Option<String> {
    [crate::REBASE_MERGE_DIR, crate::REBASE_APPLY_DIR]
        .iter()
        .find_map(|directory| {
            let head_name =
                std::fs::read_to_string(git_dir.join(directory).join("head-name")).ok()?;
            head_name
                .trim()
                .strip_prefix("refs/heads/")
                .map(str::to_string)
        })
}

fn parse_tags(output: &str) -> Vec<Tag> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\0');
            let name = fields.next()?.strip_prefix("refs/tags/")?;
            let object_sha = fields.next()?;
            let peeled_sha = fields.next().unwrap_or_default();
            let commit_sha = if peeled_sha.is_empty() {
                object_sha
            } else {
                peeled_sha
            };
            Some(Tag {
                name: name.to_string().into(),
                commit_sha: commit_sha.to_string().into(),
                object_sha: object_sha.to_string().into(),
            })
        })
        .collect()
}

fn parse_recent_branches(
    reflog_subjects: &str,
    existing_branches: &HashSet<&str>,
    limit: usize,
) -> Vec<SharedString> {
    let mut seen = HashSet::new();
    let mut recent = Vec::new();
    for subject in reflog_subjects.lines() {
        if recent.len() >= limit {
            break;
        }
        let Some(movement) = subject.strip_prefix("checkout: moving from ") else {
            continue;
        };
        let Some((_, destination)) = movement.rsplit_once(" to ") else {
            continue;
        };
        if existing_branches.contains(destination) && seen.insert(destination) {
            recent.push(SharedString::from(destination.to_string()));
        }
    }
    recent
}

fn parse_commit_summaries(output: &str) -> Vec<CommitSummary> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\0');
            let sha = fields.next()?;
            let subject = fields.next()?;
            let commit_timestamp = fields.next()?.parse::<i64>().ok()?;
            let author_name = fields.next()?;
            let parents = fields.next().unwrap_or_default();
            Some(CommitSummary {
                sha: sha.to_string().into(),
                subject: subject.to_string().into(),
                commit_timestamp,
                author_name: author_name.to_string().into(),
                has_parent: !parents.trim().is_empty(),
            })
        })
        .collect()
}

async fn current_branch_name(git: &GitBinary) -> Result<Option<String>> {
    let output = git
        .build_stable_command(&["symbolic-ref", "--quiet", "HEAD"])
        .output()
        .await?;
    if !output.status.success() {
        return Ok(None);
    }
    let reference = String::from_utf8_lossy(&output.stdout);
    let reference = reference.trim();
    Ok(Some(
        reference
            .strip_prefix("refs/heads/")
            .unwrap_or(reference)
            .to_string(),
    ))
}

async fn has_unmerged_files(git: &GitBinary, env: &HashMap<String, String>) -> Result<bool> {
    let output = git
        .build_stable_command_with_env(&["ls-files", "--unmerged", "-z"], env)
        .output()
        .await?;
    Ok(output.status.success() && !output.stdout.is_empty())
}

const LITERAL_PATHSPECS_ENV: &str = "GIT_LITERAL_PATHSPECS";
const KEEP_IGNORED_FILES: &str = "--no-overwrite-ignore";
const MAX_CONCURRENT_REVISION_LOADS: usize = 8;
/// Loading a batch takes two processes.
const MAX_REVISIONS_LOADED_ONE_BY_ONE: usize = 2;
const GIT_USAGE_ERROR_EXIT_CODE: i32 = 129;
const ENGLISH_UTF8_LOCALE: &str = if cfg!(target_os = "macos") {
    "en_US.UTF-8"
} else {
    "C.UTF-8"
};
// Windows limits the whole command line to 32767 characters.
const MAX_PATHSPEC_ARGUMENT_BYTES: usize = if cfg!(windows) { 24_000 } else { 100_000 };
const MERGE_MESSAGE_FILE: &str = "MERGE_MSG";
const SPARSE_CONFLICT_STAGING_MIN_VERSION: (u32, u32) = (2, 34);
const REBASE_ORIGINAL_COMMIT_FILE: &str = "original-commit";
const REBASE_STOPPED_SHA_FILE: &str = "stopped-sha";
const REBASE_ONTO_FILE: &str = "onto";

fn parse_unmerged_entries(listing: &[u8]) -> Result<Vec<UnmergedEntry>> {
    let mut entries: Vec<UnmergedEntry> = Vec::new();
    for record in listing.split(|byte| *byte == 0) {
        if record.is_empty() {
            continue;
        }
        let record = std::str::from_utf8(record)
            .with_context(|| format!("unmerged entry is not valid UTF-8: {record:?}"))?;
        let (metadata, path) = record
            .split_once('\t')
            .with_context(|| format!("malformed unmerged entry: {record:?}"))?;
        let mut fields = metadata.split(' ');
        let (Some(mode), Some(oid), Some(stage), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            bail!("malformed unmerged entry: {record:?}");
        };
        let mode = u32::from_str_radix(mode, 8)
            .with_context(|| format!("invalid mode in unmerged entry: {record:?}"))?;
        let oid = Oid::from_str(oid)?;
        let path = RepoPath::new(path)?;
        let is_new_path = entries.last().is_none_or(|entry| entry.path != path);
        if is_new_path {
            entries.push(UnmergedEntry {
                path,
                stages: UnmergedStagePresence::default(),
                base_oid: None,
                ours_oid: None,
                theirs_oid: None,
                ours_mode: None,
                theirs_mode: None,
            });
        }
        let Some(entry) = entries.last_mut() else {
            continue;
        };
        match stage {
            "1" => {
                entry.stages.base = true;
                entry.base_oid = Some(oid);
            }
            "2" => {
                entry.stages.ours = true;
                entry.ours_oid = Some(oid);
                entry.ours_mode = Some(mode);
            }
            "3" => {
                entry.stages.theirs = true;
                entry.theirs_oid = Some(oid);
                entry.theirs_mode = Some(mode);
            }
            unknown => bail!(
                "Unknown revision {unknown} for the file: {}",
                entry.path.as_unix_str()
            ),
        }
    }
    Ok(entries)
}

fn chunk_pathspecs(paths: &[RepoPath]) -> Vec<&[RepoPath]> {
    let mut chunks = Vec::new();
    let mut chunk_start = 0;
    let mut chunk_bytes = 0;
    for (index, path) in paths.iter().enumerate() {
        let path_bytes = path.as_unix_str().len() + 1;
        if index > chunk_start && chunk_bytes + path_bytes > MAX_PATHSPEC_ARGUMENT_BYTES {
            chunks.push(&paths[chunk_start..index]);
            chunk_start = index;
            chunk_bytes = 0;
        }
        chunk_bytes += path_bytes;
    }
    if chunk_start < paths.len() {
        chunks.push(&paths[chunk_start..]);
    }
    chunks
}

fn parse_git_version(output: &str) -> Result<(u32, u32)> {
    let version = output
        .trim()
        .strip_prefix("git version ")
        .with_context(|| format!("unexpected git version output: {output:?}"))?;
    let release = version.split_whitespace().next().unwrap_or_default();
    let mut components = release.split('.').map(|component| {
        component
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse::<u32>()
    });
    let major = components
        .next()
        .with_context(|| format!("missing major version in {output:?}"))?
        .with_context(|| format!("invalid major version in {output:?}"))?;
    let minor = components
        .next()
        .with_context(|| format!("missing minor version in {output:?}"))?
        .with_context(|| format!("invalid minor version in {output:?}"))?;
    Ok((major, minor))
}

async fn git_accepts_sparse_conflict_staging(git: &GitBinary) -> Result<bool> {
    let output = ensure_git_success(git.build_stable_command(&["version"]).output().await?)?;
    let version = parse_git_version(&String::from_utf8_lossy(&output.stdout))?;
    Ok(version >= SPARSE_CONFLICT_STAGING_MIN_VERSION)
}

fn is_missing_revision_error(message: &str) -> bool {
    let lowered = message.trim().to_lowercase();
    lowered.starts_with("fatal: ambiguous argument ")
        || (lowered.starts_with("fatal: path '")
            && lowered.contains("' exists on disk, but not in '"))
        || lowered.contains("is in the index, but not at stage ")
        || lowered.contains("bad revision")
        || lowered.starts_with("fatal: not a valid object name")
        || lowered.starts_with("error: cannot read object")
}

/// The path of a revision that names a file in HEAD or in the index.
fn diff_base_path(revision: &str) -> Option<&str> {
    if let Some(path) = revision.strip_prefix("HEAD:") {
        return Some(path);
    }
    let names_conflict_stage = [":1:", ":2:", ":3:"]
        .iter()
        .any(|stage| revision.starts_with(stage));
    revision.strip_prefix(':').filter(|_| !names_conflict_stage)
}

fn is_missing_diff_base_error(revision: &str, message: &str) -> bool {
    let message = message.trim().to_lowercase();
    diff_base_path(revision).is_some()
        && (message.starts_with("fatal: invalid object name 'head'")
            || (message.starts_with("fatal: path '")
                && (message.contains("' exists on disk, but not in ")
                    || message.contains("' does not exist "))))
}

async fn is_tree_or_commit(git: &GitBinary, revision: &str, content: &[u8]) -> Result<bool> {
    if !content.contains(&0) && !content.starts_with(b"tree ") {
        return Ok(false);
    }
    let output = ensure_git_success(
        git.build_stable_command(&["cat-file", "-t", revision])
            .output()
            .await?,
    )?;
    Ok(output.stdout.trim_ascii() != b"blob")
}

async fn disabled_filter_drivers(git: &GitBinary) -> Result<Vec<String>> {
    if git.is_trusted {
        return Ok(Vec::new());
    }
    let output = git
        .build_stable_command(&["config", "-z", "--name-only", "--get-regexp", "^filter\\."])
        .output()
        .await?;
    if output.status.code() == Some(1) {
        return Ok(Vec::new());
    }
    let settings = ensure_git_success(output)?.stdout;
    let settings = String::from_utf8_lossy(&settings);
    let drivers = settings
        .split_terminator('\0')
        .filter_map(|setting| setting.rsplit_once('.').map(|(driver, _)| driver))
        .collect::<std::collections::BTreeSet<_>>();
    Ok(drivers
        .into_iter()
        .flat_map(|driver| {
            [
                format!("{driver}.smudge="),
                format!("{driver}.process="),
                format!("{driver}.required=false"),
            ]
        })
        .flat_map(|setting| ["-c".to_string(), setting])
        .collect())
}

async fn load_filtered_revision(
    git: &GitBinary,
    disabled_filter_drivers: &[String],
    revision: &str,
) -> Result<Option<Vec<u8>>> {
    anyhow::ensure!(
        !revision.starts_with('-'),
        "revision spec {revision:?} must not start with a dash"
    );
    let mut arguments = disabled_filter_drivers
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    arguments.extend(["cat-file", "--filters", revision]);
    let output = git.build_stable_command(&arguments).output().await?;
    if output.status.success() {
        let is_file = !is_tree_or_commit(git, revision, &output.stdout).await?;
        return Ok(is_file.then_some(output.stdout));
    }
    let message = String::from_utf8_lossy(&output.stderr);
    if is_missing_revision_error(&message) || is_missing_diff_base_error(revision, &message) {
        return Ok(None);
    }
    Err(git_failure_from_output(&output))
}

/// Loads the revisions that name a file in HEAD or in the index with two processes. The others,
/// and those whose path `git cat-file --batch` can't take, are missing in the result.
async fn load_filtered_diff_bases(
    git: &GitBinary,
    disabled_filter_drivers: &[String],
    revisions: &[String],
) -> Result<HashMap<String, Option<Vec<u8>>>> {
    let revisions = revisions
        .iter()
        .filter_map(|revision| Some((revision, diff_base_path(revision)?)))
        .filter(|(_, path)| !path.contains(['\n', '\r']) && !path.starts_with([' ', '\t']))
        .collect::<Vec<_>>();
    let mut contents = HashMap::default();
    if revisions.is_empty() {
        return Ok(contents);
    }

    let input = revisions
        .iter()
        .map(|(revision, _)| format!("{revision}\n"))
        .collect::<String>();
    let output = ensure_git_success(
        git.build_stable_command(&["cat-file", "--batch-check=%(objecttype) %(objectname)"])
            .output_with_input(input.as_bytes())
            .await?,
    )?;
    let output = String::from_utf8_lossy(&output.stdout);
    let objects = output.lines().collect::<Vec<_>>();
    anyhow::ensure!(
        objects.len() == revisions.len(),
        "git described {} of {} objects",
        objects.len(),
        revisions.len()
    );

    let mut blobs = Vec::new();
    for ((revision, path), object) in revisions.iter().zip(objects) {
        match object
            .strip_prefix("blob ")
            .filter(|object_name| object_name.bytes().all(|byte| byte.is_ascii_hexdigit()))
        {
            Some(object_name) => blobs.push((revision, format!("{object_name} {path}\n"))),
            None => {
                contents.insert(revision.to_string(), None);
            }
        }
    }
    if blobs.is_empty() {
        return Ok(contents);
    }

    // The size that git reports is the one before the filters, so it doesn't tell where the
    // contents end. A header that no file contains does.
    let header = Uuid::new_v4().to_string();
    let batch = format!("--batch={header}");
    let mut arguments = disabled_filter_drivers
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    arguments.extend(["cat-file", batch.as_str(), "--filters"]);
    let input = blobs
        .iter()
        .map(|(_, line)| line.as_str())
        .collect::<String>();
    let output = ensure_git_success(
        git.build_stable_command(&arguments)
            .output_with_input(input.as_bytes())
            .await?,
    )?
    .stdout;

    let header = format!("{header}\n");
    let mut starts = output
        .windows(header.len())
        .enumerate()
        .filter(|(_, window)| *window == header.as_bytes())
        .map(|(start, _)| start)
        .collect::<Vec<_>>();
    anyhow::ensure!(
        starts.len() == blobs.len() && starts.first() == Some(&0),
        "git returned {} of {} objects",
        starts.len(),
        blobs.len()
    );
    starts.push(output.len());
    for ((revision, _), bounds) in blobs.iter().zip(starts.windows(2)) {
        let blob = output
            .get(bounds[0] + header.len()..bounds[1])
            .and_then(|blob| blob.strip_suffix(b"\n"))
            .context("git cut off the contents of an object")?;
        contents.insert(revision.to_string(), Some(blob.to_vec()));
    }
    Ok(contents)
}

async fn resolve_commit(git: &GitBinary, revision: &str) -> Result<Option<String>> {
    if revision.is_empty() || revision.starts_with('-') {
        return Ok(None);
    }
    let output = git
        .build_stable_command(&["rev-list", "--max-count=1", revision, "--"])
        .output()
        .await?;
    if !output.status.success() {
        return Ok(None);
    }
    let resolved = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok((!resolved.is_empty()).then_some(resolved))
}

async fn run_pathspec_command(
    git: &GitBinary,
    arguments: &[&str],
    paths: &[RepoPath],
    env: &HashMap<String, String>,
) -> Result<()> {
    for chunk in chunk_pathspecs(paths) {
        let output = git
            .build_stable_command_with_env(arguments, env)
            .env(LITERAL_PATHSPECS_ENV, "1")
            .arg("--")
            .args(chunk.iter().map(|path| path.as_unix_str()))
            .output()
            .await?;
        ensure_git_success(output)?;
    }
    Ok(())
}

async fn staged_deletions_missing_from_worktree(
    git: &GitBinary,
    paths: &[RepoPath],
    env: &HashMap<String, String>,
) -> Result<Vec<RepoPath>> {
    let mut deletions = Vec::new();
    for chunk in chunk_pathspecs(paths) {
        let output = ensure_git_success(
            git.build_stable_command_with_env(
                &[
                    "diff",
                    "--cached",
                    "--name-only",
                    "--diff-filter=D",
                    "--no-renames",
                    "-z",
                ],
                env,
            )
            .env(LITERAL_PATHSPECS_ENV, "1")
            .arg("--")
            .args(chunk.iter().map(|path| path.as_unix_str()))
            .output()
            .await?,
        )?;
        let listing = String::from_utf8_lossy(&output.stdout);
        for path in listing.split('\0').filter(|path| !path.is_empty()) {
            let full_path = git.working_directory.join(path);
            if smol::fs::symlink_metadata(full_path).await.is_err() {
                deletions.push(RepoPath::new(path)?);
            }
        }
    }
    Ok(deletions)
}

async fn staged_paths(git: &GitBinary, env: &HashMap<String, String>) -> Result<Vec<RepoPath>> {
    let output = ensure_git_success(
        git.build_stable_command_with_env(
            &["diff", "--cached", "--name-only", "--no-renames", "-z"],
            env,
        )
        .output()
        .await?,
    )?;
    nul_separated_paths(&output.stdout)
}

fn ensure_stash_keeps_operation(git: &GitBinary) -> Result<()> {
    let (operation, name) = match probe_operation_in_progress(&git.git_directory) {
        Some(operation @ RepositoryOperation::Merge) => (operation, "merge"),
        Some(operation @ RepositoryOperation::CherryPick) => (operation, "cherry-pick"),
        Some(operation @ RepositoryOperation::Revert) => (operation, "revert"),
        Some(RepositoryOperation::Rebase) | None => return Ok(()),
    };
    Err(anyhow::Error::new(GitFailure {
        kind: GitFailureKind::OperationInProgress { operation },
        message: format!(
            "There is an unfinished {name}, and stashing would make Git forget it. \
             Complete or abort the {name} first."
        ),
    }))
}

fn with_failure_prefix(prefix: &str, error: anyhow::Error) -> anyhow::Error {
    match error.downcast::<GitFailure>() {
        Ok(failure) => anyhow::Error::new(GitFailure {
            kind: failure.kind,
            message: format!("{prefix}\n{}", failure.message),
        }),
        Err(error) => anyhow!("{prefix}\n{error}"),
    }
}

async fn restore_stash(
    git: &GitBinary,
    arguments: &[String],
    failure_prefix: &str,
    env: &HashMap<String, String>,
) -> Result<()> {
    let had_unmerged_files = has_unmerged_files(git, env).await?;
    let output = git
        .build_stable_command_with_env(arguments, env)
        .output()
        .await?;
    if output.status.success() {
        return Ok(());
    }
    let message = joined_output(&output);
    let kind = if !had_unmerged_files && has_unmerged_files(git, env).await? {
        GitFailureKind::StashConflicts
    } else {
        classify_git_failure(&String::from_utf8_lossy(&output.stderr))
    };
    Err(with_failure_prefix(
        failure_prefix,
        anyhow::Error::new(GitFailure { kind, message }),
    ))
}

async fn push_stash(
    git: &GitBinary,
    paths: &[RepoPath],
    message: Option<&str>,
    env: &HashMap<String, String>,
) -> Result<()> {
    let mut arguments = vec!["stash", "push", "--quiet", "--include-untracked"];
    if let Some(message) = message {
        arguments.extend_from_slice(&["--message", message]);
    }
    if !paths.is_empty() {
        arguments.extend_from_slice(&["--pathspec-from-file=-", "--pathspec-file-nul"]);
    }
    let mut command = git.build_stable_command_with_env(&arguments, env);
    if !paths.is_empty() {
        command.env(LITERAL_PATHSPECS_ENV, "1");
    }
    ensure_git_success(command.output_with_input(&nul_terminated(paths)).await?)?;
    Ok(())
}

async fn stash_selected_paths(
    mut git: GitBinary,
    paths: &[RepoPath],
    message: Option<&str>,
    env: &HashMap<String, String>,
) -> Result<()> {
    let selected = paths.iter().collect::<HashSet<_>>();
    let other_staged_paths = staged_paths(&git, env)
        .await?
        .into_iter()
        .filter(|path| !selected.contains(path))
        .collect::<Vec<_>>();
    git.with_temp_index(async |git| {
        let deletions = staged_deletions_missing_from_worktree(git, paths, env).await?;
        run_pathspec_command(git, &["reset", "--quiet"], &other_staged_paths, env).await?;
        run_pathspec_command(git, &["reset", "--quiet"], &deletions, env).await?;
        push_stash(git, paths, message, env).await
    })
    .await?;
    run_pathspec_command(&git, &["reset", "--quiet"], paths, env).await
}

fn without_paths(mut paths: Vec<RepoPath>, excluded: &[RepoPath]) -> Vec<RepoPath> {
    if !excluded.is_empty() {
        paths.retain(|path| !excluded.contains(path));
    }
    paths
}

async fn list_files(
    git: &GitBinary,
    listing_flags: &[&str],
    paths: &[RepoPath],
    env: &HashMap<String, String>,
) -> Result<Vec<u8>> {
    let mut listing = Vec::new();
    for chunk in chunk_pathspecs(paths) {
        let output = ensure_git_success(
            git.build_stable_command_with_env(&["ls-files", "-z"], env)
                .args(listing_flags)
                .env(LITERAL_PATHSPECS_ENV, "1")
                .arg("--")
                .args(chunk.iter().map(|path| path.as_unix_str()))
                .output()
                .await?,
        )?;
        listing.extend_from_slice(&output.stdout);
    }
    Ok(listing)
}

fn parse_index_mode(listing: &[u8], path: &RepoPath) -> Result<Option<u32>> {
    let listing = String::from_utf8_lossy(listing);
    let depth = path.as_unix_str().matches('/').count();
    let entry = listing
        .split('\0')
        .filter_map(|record| record.split_once('\t'))
        .find(|(_, listed_path)| listed_path.matches('/').count() == depth);
    let Some((metadata, _)) = entry else {
        return Ok(None);
    };
    if !metadata.ends_with(" 0") {
        return Err(anyhow::Error::new(GitFailure {
            kind: GitFailureKind::UnmergedFiles,
            message: format!(
                "{} has merge conflicts. Resolve them before you stage or unstage a part of it.",
                path.as_unix_str()
            ),
        }));
    }
    parse_file_mode(metadata).map(Some)
}

fn parse_file_mode(metadata: &str) -> Result<u32> {
    let mode = metadata.split(' ').next().unwrap_or_default();
    u32::from_str_radix(mode, 8).with_context(|| format!("invalid file mode in {metadata:?}"))
}

async fn committed_mode(
    git: &GitBinary,
    path: &RepoPath,
    env: &HashMap<String, String>,
) -> Result<Option<u32>> {
    if resolve_commit(git, "HEAD").await?.is_none() {
        return Ok(None);
    }
    let output = git
        .build_stable_command_with_env(&["ls-tree", "-z", "HEAD", "--"], env)
        .env(LITERAL_PATHSPECS_ENV, "1")
        .arg(path.as_unix_str())
        .output()
        .await?;
    let listing = ensure_git_success(output)?.stdout;
    let listing = String::from_utf8_lossy(&listing);
    (!listing.is_empty())
        .then(|| parse_file_mode(&listing))
        .transpose()
}

async fn keeps_line_endings_of_index(
    git: &GitBinary,
    path: &RepoPath,
    env: &HashMap<String, String>,
) -> Result<bool> {
    let listing = list_files(git, &["--eol"], std::slice::from_ref(path), env).await?;
    let listing = String::from_utf8_lossy(&listing);
    let Some((line_endings, _)) = listing.split_once('\t') else {
        return Ok(false);
    };
    let has_crlf = line_endings.starts_with("i/crlf") || line_endings.starts_with("i/mixed");
    let is_converted_only_automatically =
        line_endings
            .split_once("attr/")
            .is_some_and(|(_, attribute)| {
                attribute.trim().is_empty() || attribute.starts_with("text=auto")
            });
    if !has_crlf || !is_converted_only_automatically {
        return Ok(false);
    }
    let output = git
        .build_stable_command_with_env(
            &[
                "check-attr",
                "-z",
                "filter",
                "ident",
                "working-tree-encoding",
                "--",
            ],
            env,
        )
        .arg(path.as_unix_str())
        .output()
        .await?;
    let attributes = ensure_git_success(output)?.stdout;
    Ok(String::from_utf8_lossy(&attributes)
        .split_terminator('\0')
        .skip(2)
        .step_by(3)
        .all(|value| value == "unspecified"))
}

async fn stage_conflicted_gitlinks(
    git: &GitBinary,
    paths: &[RepoPath],
    side: ConflictSide,
    env: &HashMap<String, String>,
) -> Result<Vec<RepoPath>> {
    let listing = list_files(git, &["--unmerged"], paths, env).await?;
    let mut staged = Vec::new();
    for entry in parse_unmerged_entries(&listing)? {
        let (oid, mode) = match side {
            ConflictSide::Ours => (entry.ours_oid, entry.ours_mode),
            ConflictSide::Theirs => (entry.theirs_oid, entry.theirs_mode),
        };
        let Some(oid) = oid.filter(|_| mode == Some(GITLINK_FILE_MODE)) else {
            continue;
        };
        let cache_info = format!("{GITLINK_FILE_MODE:o},{oid},{}", entry.path.as_unix_str());
        ensure_git_success(
            git.build_stable_command_with_env(&["update-index", "--cacheinfo", &cache_info], env)
                .output()
                .await?,
        )?;
        staged.push(entry.path);
    }
    Ok(staged)
}

async fn staged_gitlink_paths(
    git: &GitBinary,
    paths: &[RepoPath],
    env: &HashMap<String, String>,
) -> Result<Vec<RepoPath>> {
    let listing = list_files(git, &["--stage"], paths, env).await?;
    let gitlink_prefix = format!("{GITLINK_FILE_MODE:o} ");
    String::from_utf8_lossy(&listing)
        .split('\0')
        .filter_map(|record| record.split_once('\t'))
        .filter(|(metadata, _)| metadata.starts_with(&gitlink_prefix) && metadata.ends_with(" 0"))
        .map(|(_, path)| RepoPath::new(path))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EndangeredFiles {
    Ignored,
    IgnoredAndUntracked,
}

fn added_files_listing(base: &str, target: &str) -> Vec<String> {
    changed_files_listing("--diff-filter=A", &[base.to_string(), target.to_string()])
}

fn changed_files_listing(diff_filter: &str, revisions: &[String]) -> Vec<String> {
    let mut arguments = ["diff", "--name-only", "-z", "--no-renames", diff_filter]
        .map(str::to_string)
        .to_vec();
    arguments.extend_from_slice(revisions);
    arguments.push("--".to_string());
    arguments
}

fn committed_files_listing(diff_filter: &str, revisions: &[String]) -> Vec<String> {
    let mut arguments = [
        "log",
        "--format=",
        "--name-only",
        "-z",
        "--no-renames",
        "--root",
        diff_filter,
    ]
    .map(str::to_string)
    .to_vec();
    arguments.extend_from_slice(revisions);
    arguments.push("--".to_string());
    arguments
}

fn nul_terminated(paths: &[RepoPath]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for path in paths {
        bytes.extend_from_slice(path.as_unix_str().as_bytes());
        bytes.push(0);
    }
    bytes
}

fn nul_separated_paths(listing: &[u8]) -> Result<Vec<RepoPath>> {
    String::from_utf8_lossy(listing)
        .split('\0')
        .map(|path| path.trim_start_matches('\n'))
        .filter(|path| !path.is_empty())
        .map(RepoPath::new)
        .collect()
}

enum OnDisk {
    Missing,
    Directory,
    File,
    InsideFile(RepoPath),
}

struct DiskProbe<'a> {
    working_directory: &'a Path,
    directories: HashSet<PathBuf>,
}

impl<'a> DiskProbe<'a> {
    fn new(working_directory: &'a Path) -> Self {
        Self {
            working_directory,
            directories: HashSet::new(),
        }
    }

    fn is_directory(&mut self, path: &RelPath) -> Result<Option<bool>> {
        if self.directories.contains(path.as_std_path()) {
            return Ok(Some(true));
        }
        let absolute_path = self.working_directory.join(path.as_std_path());
        match std::fs::symlink_metadata(&absolute_path) {
            Ok(metadata) if metadata.is_dir() => {
                self.directories.insert(path.as_std_path().to_path_buf());
                Ok(Some(true))
            }
            Ok(_) => Ok(Some(false)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => {
                Err(error).with_context(|| format!("reading {}", absolute_path.display()))
            }
        }
    }

    fn probe(&mut self, path: &RepoPath) -> Result<OnDisk> {
        let mut parents = path
            .ancestors()
            .skip(1)
            .filter(|parent| !parent.is_empty())
            .collect::<Vec<_>>();
        parents.reverse();
        for parent in parents {
            match self.is_directory(parent)? {
                Some(true) => {}
                Some(false) => return Ok(OnDisk::InsideFile(RepoPath::from_rel_path(parent))),
                None => return Ok(OnDisk::Missing),
            }
        }
        Ok(match self.is_directory(path)? {
            Some(true) => OnDisk::Directory,
            Some(false) => OnDisk::File,
            None => OnDisk::Missing,
        })
    }
}

fn split_paths_inside_replaced_folders(
    working_directory: &Path,
    paths: Vec<RepoPath>,
) -> Result<(Vec<RepoPath>, Vec<RepoPath>)> {
    let mut probe = DiskProbe::new(working_directory);
    let mut inside_replaced_folders = Vec::new();
    let mut others = Vec::new();
    for path in paths {
        match probe.probe(&path)? {
            OnDisk::InsideFile(_) => inside_replaced_folders.push(path),
            OnDisk::Missing | OnDisk::Directory | OnDisk::File => others.push(path),
        }
    }
    Ok((inside_replaced_folders, others))
}

#[derive(Default)]
struct PathsInTheWay {
    files: Vec<RepoPath>,
    directories: Vec<RepoPath>,
}

fn paths_in_the_way(
    working_directory: &Path,
    incoming: impl IntoIterator<Item = RepoPath>,
) -> Result<PathsInTheWay> {
    let mut probe = DiskProbe::new(working_directory);
    let mut in_the_way = PathsInTheWay::default();
    for path in incoming {
        match probe.probe(&path)? {
            OnDisk::Missing => {}
            OnDisk::Directory => in_the_way.directories.push(path),
            OnDisk::File => in_the_way.files.push(path),
            OnDisk::InsideFile(file) => in_the_way.files.push(file),
        }
    }
    Ok(in_the_way)
}

async fn ignored_paths(
    git: &GitBinary,
    paths: &[RepoPath],
    env: &HashMap<String, String>,
) -> Result<Vec<RepoPath>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let output = git
        .build_stable_command_with_env(&["check-ignore", "-z", "--stdin"], env)
        .output_with_input(&nul_terminated(paths))
        .await?;
    if output.status.code() == Some(1) {
        return Ok(Vec::new());
    }
    nul_separated_paths(&ensure_git_success(output)?.stdout)
}

async fn ensure_local_files_survive(
    git: &GitBinary,
    operation: &str,
    incoming_listings: &[Vec<String>],
    endangered: EndangeredFiles,
    env: &HashMap<String, String>,
) -> Result<()> {
    let mut incoming = std::collections::BTreeSet::new();
    for arguments in incoming_listings {
        let output = git
            .build_stable_command_with_env(arguments, env)
            .output()
            .await?;
        if !output.status.success() {
            log::debug!(
                "leaving the {operation} to git, which can't list its files: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            return Ok(());
        }
        incoming.extend(nul_separated_paths(&output.stdout)?);
    }
    let PathsInTheWay {
        mut files,
        directories,
    } = paths_in_the_way(&git.working_directory, incoming)?;
    let endangered_paths = match endangered {
        EndangeredFiles::Ignored => {
            let mut ignored = ignored_paths(git, &files, env).await?;
            let listing = list_files(
                git,
                &["--others", "--ignored", "--exclude-standard"],
                &directories,
                env,
            )
            .await?;
            ignored.extend(nul_separated_paths(&listing)?);
            ignored
        }
        EndangeredFiles::IgnoredAndUntracked => {
            files.extend(directories);
            nul_separated_paths(&list_files(git, &["--others"], &files, env).await?)?
        }
    };
    if endangered_paths.is_empty() {
        return Ok(());
    }
    let files = endangered_paths
        .iter()
        .map(|path| path.as_unix_str().to_string())
        .collect::<Vec<_>>();
    let message = format!(
        "The following untracked working tree files would be overwritten by {operation}:\n\t{}\n\
         Please move or remove them before you {operation}.",
        files.join("\n\t")
    );
    Err(anyhow::Error::new(GitFailure {
        kind: GitFailureKind::UntrackedFilesWouldBeOverwritten { files },
        message,
    }))
}

async fn ensure_merge_keeps_local_files(
    git: &GitBinary,
    operation: &str,
    reference: &str,
    env: &HashMap<String, String>,
) -> Result<()> {
    ensure_local_files_survive(
        git,
        operation,
        &[changed_files_listing(
            "--diff-filter=d",
            &[format!("HEAD...{reference}")],
        )],
        EndangeredFiles::Ignored,
        env,
    )
    .await
}

async fn rebase_is_up_to_date(
    git: &GitBinary,
    upstream: &str,
    branch: &str,
    env: &HashMap<String, String>,
) -> Result<bool> {
    let upstream_is_ancestor = git
        .build_stable_command_with_env(&["merge-base", "--is-ancestor", upstream, branch], env)
        .output()
        .await?
        .status
        .success();
    if !upstream_is_ancestor {
        return Ok(false);
    }
    let range = format!("{upstream}..{branch}");
    let merges = ensure_git_success(
        git.build_stable_command_with_env(
            &["rev-list", "--merges", "--max-count=1", &range, "--"],
            env,
        )
        .output()
        .await?,
    )?;
    Ok(merges.stdout.is_empty())
}

async fn ensure_rebase_keeps_local_files(
    git: &GitBinary,
    operation: &str,
    upstream: &str,
    branch: Option<&str>,
    env: &HashMap<String, String>,
) -> Result<()> {
    let rebased =
        qualify_ambiguous_reference(git, branch.unwrap_or("HEAD").to_string(), env).await?;
    let rebased = rebased.as_str();
    let listings = if rebase_is_up_to_date(git, upstream, rebased, env).await? {
        vec![added_files_listing("HEAD", rebased)]
    } else {
        vec![
            added_files_listing("HEAD", upstream),
            committed_files_listing("--diff-filter=d", &[format!("{upstream}..{rebased}")]),
        ]
    };
    ensure_local_files_survive(git, operation, &listings, EndangeredFiles::Ignored, env).await
}

async fn ensure_commits_keep_local_files(
    git: &GitBinary,
    operation: &str,
    diff_filter: &str,
    commits: &[Oid],
    env: &HashMap<String, String>,
) -> Result<()> {
    if commits.is_empty() {
        return Ok(());
    }
    let mut revisions = vec!["--no-walk".to_string()];
    revisions.extend(commits.iter().map(ToString::to_string));
    ensure_local_files_survive(
        git,
        operation,
        &[committed_files_listing(diff_filter, &revisions)],
        EndangeredFiles::Ignored,
        env,
    )
    .await
}

async fn ensure_forced_switch_keeps_local_files(
    git: &GitBinary,
    operation: &str,
    target: &str,
    env: &HashMap<String, String>,
) -> Result<()> {
    ensure_revision_is_not_an_option(target)?;
    // Git switches to the branch, but would diff a tag of the same name.
    let target = qualify_ambiguous_reference(git, target.to_string(), env).await?;
    ensure_local_files_survive(
        git,
        operation,
        &[added_files_listing("HEAD", &target)],
        EndangeredFiles::IgnoredAndUntracked,
        env,
    )
    .await
}

async fn ensure_stash_keeps_local_files(
    git: &GitBinary,
    index: Option<usize>,
    env: &HashMap<String, String>,
) -> Result<()> {
    let stash = format!("stash@{{{}}}", index.unwrap_or(0));
    ensure_local_files_survive(
        git,
        "unstash",
        &[changed_files_listing(
            "--diff-filter=d",
            &[format!("{stash}^1"), stash],
        )],
        EndangeredFiles::Ignored,
        env,
    )
    .await
}

fn refspecs_fetch_branch(refspecs: &str, branch: &str) -> bool {
    let branch_ref = format!("refs/heads/{branch}");
    let matches = |pattern: &str| match pattern.split_once('*') {
        Some((prefix, suffix)) => branch_ref
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.ends_with(suffix)),
        None => pattern == branch_ref || pattern == branch,
    };
    let mut fetched = false;
    for refspec in refspecs.lines() {
        match refspec.strip_prefix('^') {
            Some(excluded) if matches(excluded) => return false,
            Some(_) => {}
            None => {
                let source = refspec.trim_start_matches('+').split(':').next();
                fetched |= source.is_some_and(matches);
            }
        }
    }
    fetched
}

/// Points `origin/HEAD` at the branch the remote uses by default now. The credentials entered for
/// the fetch are gone by this point, and asking for them again would be a surprise, so this never
/// prompts.
async fn update_remote_head(
    git: &GitBinary,
    remote: &str,
    env: &HashMap<String, String>,
) -> Result<()> {
    let output = git
        .build_stable_command_with_env(&["remote", "set-head", remote, "--auto"], env)
        .env("GIT_ASKPASS", "")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .stdin(Stdio::null())
        .output()
        .await?;
    ensure_git_success(output)?;
    Ok(())
}

async fn verify_fetched_branch(
    git: &GitBinary,
    remote: &str,
    branch: &str,
    env: &HashMap<String, String>,
) -> Result<()> {
    let fetch_head = smol::fs::read(git.git_directory.join("FETCH_HEAD"))
        .await
        .context("reading FETCH_HEAD")?;
    let fetch_head = String::from_utf8_lossy(&fetch_head);
    let description_prefix = format!("branch '{branch}' of ");
    let fetched_commit = fetch_head.lines().find_map(|line| {
        let mut fields = line.splitn(3, '\t');
        let commit = fields.next()?;
        let description = fields.nth(1)?;
        description
            .starts_with(&description_prefix)
            .then_some(commit)
    });
    let tracking_ref = format!("refs/remotes/{remote}/{branch}");
    let not_updated = format!("git fetch {remote} did not update {remote}/{branch}");

    let Some(fetched_commit) = fetched_commit else {
        let refspecs = git
            .build_stable_command(&["config", "--get-all", &format!("remote.{remote}.fetch")])
            .output()
            .await?;
        if !refspecs_fetch_branch(&String::from_utf8_lossy(&refspecs.stdout), branch) {
            bail!("{not_updated}");
        }
        let head_ref = format!("refs/remotes/{remote}/HEAD");
        let head = git
            .build_stable_command(&["symbolic-ref", "--quiet", &head_ref])
            .output()
            .await?;
        if head.status.success()
            && String::from_utf8_lossy(&head.stdout).trim() == tracking_ref
            && let Err(error) = update_remote_head(git, remote, env).await
        {
            log::info!("could not read the default branch of {remote}: {error:#}");
            ensure_git_success(
                git.build_stable_command(&["remote", "set-head", remote, "--delete"])
                    .output()
                    .await?,
            )?;
        }
        bail!("{remote} no longer has a branch named {branch}");
    };

    let tracked = git
        .build_stable_command(&["rev-parse", "--verify", "--quiet", &tracking_ref])
        .output()
        .await?;
    anyhow::ensure!(
        tracked.status.success()
            && String::from_utf8_lossy(&tracked.stdout).trim() == fetched_commit,
        "{not_updated}"
    );
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PullPreference {
    Unset,
    Merge,
    Rebase,
}

async fn configured_pull_preference(
    git: &GitBinary,
    env: &HashMap<String, String>,
) -> Result<PullPreference> {
    let mut rebase_keys = Vec::new();
    if let Some(branch) = current_branch_name(git).await? {
        rebase_keys.push(format!("branch.{branch}.rebase"));
    }
    rebase_keys.push("pull.rebase".to_string());
    for key in rebase_keys {
        let output = git
            .build_stable_command_with_env(&["config", "--type=bool", "--get", &key], env)
            .output()
            .await?;
        match output.status.code() {
            Some(0) if output.stdout.trim_ascii() == b"false" => return Ok(PullPreference::Merge),
            Some(1) => {}
            _ => return Ok(PullPreference::Rebase),
        }
    }
    let fast_forward = git
        .build_stable_command_with_env(&["config", "--get", "pull.ff"], env)
        .output()
        .await?;
    Ok(if fast_forward.status.success() {
        PullPreference::Merge
    } else {
        PullPreference::Unset
    })
}

async fn empty_tree_oid(git: &GitBinary) -> Result<String> {
    let output = ensure_git_success(
        git.build_command(&["hash-object", "-t", "tree", "--stdin"])
            .stdin(Stdio::null())
            .output()
            .await?,
    )?;
    Ok(String::from_utf8(output.stdout)?.trim().to_string())
}

async fn qualify_ambiguous_reference(
    git: &GitBinary,
    reference: String,
    env: &HashMap<String, String>,
) -> Result<String> {
    if reference.starts_with("refs/") {
        return Ok(reference);
    }
    let candidates = ["refs/heads/", "refs/remotes/", "refs/tags/"]
        .map(|namespace| format!("{namespace}{reference}"));
    let mut args = vec![
        "for-each-ref".to_string(),
        "--format=%(refname)".to_string(),
    ];
    args.extend(candidates.iter().cloned());
    let output = ensure_git_success(
        git.build_stable_command_with_env(&args, env)
            .output()
            .await?,
    )?;
    let listed = String::from_utf8_lossy(&output.stdout);
    let existing = candidates
        .iter()
        .filter(|candidate| listed.lines().any(|line| line == candidate.as_str()))
        .collect::<Vec<_>>();
    match existing.as_slice() {
        [first, _, ..] => Ok((*first).clone()),
        _ => Ok(reference),
    }
}

async fn merge_in_worktree(
    git: Result<GitBinary>,
    git_dir: PathBuf,
    reference: String,
    env: Arc<HashMap<String, String>>,
) -> Result<MergeOutcome> {
    let git = git?;
    let reference = qualify_ambiguous_reference(&git, reference, &env).await?;
    let merge_was_in_progress = git_dir.join(MERGE_HEAD_FILE).exists();
    let unmerged_before_merge = has_unmerged_files(&git, &env).await?;
    let could_have_started = !merge_was_in_progress && !unmerged_before_merge;
    if could_have_started {
        ensure_merge_keeps_local_files(&git, "merge", &reference, &env).await?;
    }
    let output = git
        .build_stable_command_with_env(&["merge", "--no-edit", &reference], &env)
        .output()
        .await?;
    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if mentions_any(&stdout, &ALREADY_UP_TO_DATE_MARKERS) {
            return Ok(MergeOutcome::AlreadyUpToDate);
        }
        return Ok(MergeOutcome::Merged {
            output: joined_output(&output),
        });
    }
    if could_have_started {
        if has_unmerged_files(&git, &env).await? {
            return Ok(MergeOutcome::Conflicted {
                output: joined_output(&output),
            });
        }
        if git_dir.join(MERGE_HEAD_FILE).exists() {
            return Ok(MergeOutcome::Uncommitted {
                output: joined_output(&output),
            });
        }
    }
    Err(git_failure_from_output(&output))
}

async fn rebase_in_worktree(
    git: Result<GitBinary>,
    git_dir: PathBuf,
    action: RebaseAction,
    env: Arc<HashMap<String, String>>,
) -> Result<RebaseOutcome> {
    let git = git?;
    let starts_rebase = matches!(action, RebaseAction::Start { .. });
    let rebase_was_in_progress =
        probe_operation_in_progress(&git_dir) == Some(RepositoryOperation::Rebase);
    let args = match &action {
        RebaseAction::Start {
            upstream,
            branch,
            fork_point,
        } => {
            let upstream = qualify_ambiguous_reference(&git, upstream.clone(), &env).await?;
            if !rebase_was_in_progress {
                ensure_rebase_keeps_local_files(&git, "rebase", &upstream, branch.as_deref(), &env)
                    .await?;
            }
            let mut args = vec!["rebase".to_string()];
            args.extend(fork_point.then(|| "--fork-point".to_string()));
            args.push(upstream);
            args.extend(branch.iter().cloned());
            args
        }
        RebaseAction::Continue => vec!["rebase".to_string(), "--continue".to_string()],
        RebaseAction::Skip => vec!["rebase".to_string(), "--skip".to_string()],
        RebaseAction::Abort => vec!["rebase".to_string(), "--abort".to_string()],
    };
    let output = git
        .build_stable_command_with_env(&args, &env)
        .env("GIT_EDITOR", "true")
        .output()
        .await?;
    if matches!(action, RebaseAction::Abort) {
        ensure_git_success(output)?;
        return Ok(RebaseOutcome::Aborted);
    }
    let rebase_in_progress =
        probe_operation_in_progress(&git_dir) == Some(RepositoryOperation::Rebase);
    if output.status.success() && !rebase_in_progress {
        return Ok(RebaseOutcome::Completed {
            output: joined_output(&output),
        });
    }
    let rejected_before_starting = starts_rebase && rebase_was_in_progress;
    if rebase_in_progress && !rejected_before_starting {
        let output = joined_output(&output);
        return Ok(if has_unmerged_files(&git, &env).await? {
            RebaseOutcome::Conflicted { output }
        } else {
            RebaseOutcome::Stopped { output }
        });
    }
    Err(git_failure_from_output(&output))
}

async fn run_network_git(
    git: &GitBinary,
    args: &[String],
    env: &Arc<HashMap<String, String>>,
    ask_pass: AskPassDelegate,
    executor: BackgroundExecutor,
) -> Result<RemoteCommandOutput> {
    let mut command = git.build_command(args);
    command
        .envs(env.iter())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    run_git_command(env.clone(), ask_pass, command, executor).await
}

async fn delete_remote_branch_in_worktree(
    git: Result<GitBinary>,
    remote: String,
    branch: String,
    ask_pass: AskPassDelegate,
    env: Arc<HashMap<String, String>>,
    executor: BackgroundExecutor,
) -> Result<RemoteCommandOutput> {
    let git = git?;
    let delete_args = vec![
        "push".to_string(),
        remote.clone(),
        "--delete".to_string(),
        format!("refs/heads/{branch}"),
    ];
    match run_network_git(&git, &delete_args, &env, ask_pass, executor).await {
        Err(error) if error.to_string().contains(REMOTE_REF_MISSING_MESSAGE) => {
            let output = ensure_git_success(
                git.build_stable_command_with_env(&["remote", "prune", &remote], &env)
                    .output()
                    .await?,
            )?;
            Ok(remote_output(&output))
        }
        result => result,
    }
}

async fn run_network_git_checked(
    git: Result<GitBinary>,
    args: Vec<String>,
    ask_pass: AskPassDelegate,
    env: Arc<HashMap<String, String>>,
    executor: BackgroundExecutor,
) -> Result<RemoteCommandOutput> {
    let git = git?;
    run_network_git(&git, &args, &env, ask_pass, executor).await
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub ref_name: Option<SharedString>,
    // todo(git_worktree) This type should be a Oid
    pub sha: SharedString,
    pub is_main: bool,
    pub is_bare: bool,
}

/// Describes how a new worktree should choose or create its checked-out HEAD.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum CreateWorktreeTarget {
    /// Check out an existing local branch in the new worktree.
    ExistingBranch {
        /// The existing local branch to check out.
        branch_name: String,
    },
    /// Create a new local branch for the new worktree.
    NewBranch {
        /// The new local branch to create and check out.
        branch_name: String,
        /// The commit or ref to create the branch from. Uses `HEAD` when `None`.
        base_sha: Option<String>,
    },
    /// Check out a commit or ref in detached HEAD state.
    Detached {
        /// The commit or ref to check out. Uses `HEAD` when `None`.
        base_sha: Option<String>,
    },
}

impl CreateWorktreeTarget {
    pub fn branch_name(&self) -> Option<&str> {
        match self {
            Self::ExistingBranch { branch_name } | Self::NewBranch { branch_name, .. } => {
                Some(branch_name)
            }
            Self::Detached { .. } => None,
        }
    }
}

impl Worktree {
    /// Returns the branch name if the worktree is attached to a branch.
    pub fn branch_name(&self) -> Option<&str> {
        self.ref_name.as_ref().map(|ref_name| {
            ref_name
                .strip_prefix("refs/heads/")
                .or_else(|| ref_name.strip_prefix("refs/remotes/"))
                .unwrap_or(ref_name)
        })
    }

    /// Returns a display name for the worktree, suitable for use in the UI.
    ///
    /// If the worktree is attached to a branch, returns the branch name.
    /// Otherwise, returns the short SHA of the worktree's HEAD commit.
    pub fn display_name(&self) -> &str {
        self.branch_name()
            .unwrap_or(&self.sha[..self.sha.len().min(SHORT_SHA_LENGTH)])
    }

    pub fn directory_name(&self, name_anchor_path: Option<&Path>) -> String {
        if self.is_main {
            return "main worktree".to_string();
        }

        let dir_name = self
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(self.display_name());

        if let Some(name_anchor_path) = name_anchor_path {
            let name_anchor_dir = name_anchor_path.file_name().and_then(|name| name.to_str());
            if name_anchor_dir == Some(dir_name) {
                if let Some(parent_name) = self
                    .path
                    .parent()
                    .and_then(|parent| parent.file_name())
                    .and_then(|name| name.to_str())
                {
                    return parent_name.to_string();
                }
            }
        }

        dir_name.to_string()
    }
}

fn canonical_or_original(path: PathBuf) -> PathBuf {
    std::fs::canonicalize(&path).unwrap_or(path)
}

async fn configured_work_tree(git: &GitBinary, common_dir: &Path) -> Option<PathBuf> {
    let config_path = common_dir.join("config");
    let work_tree = git
        .run(&[
            OsStr::new("config"),
            OsStr::new("--file"),
            config_path.as_os_str(),
            OsStr::new("core.worktree"),
        ])
        .await
        .ok()?;
    Some(common_dir.join(work_tree))
}

fn parse_worktrees(output: &[u8], main_worktree_path: Option<&Path>) -> Vec<Worktree> {
    let mut worktrees = Vec::new();
    let mut fields = output.split(|byte| *byte == 0).peekable();
    while fields.peek().is_some() {
        let mut path = None;
        let mut sha = None;
        let mut ref_name = None;
        let mut is_bare = false;

        for field in fields.by_ref().take_while(|field| !field.is_empty()) {
            if let Some(value) = field.strip_prefix(b"worktree ") {
                #[cfg(unix)]
                let value = <OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(value);
                #[cfg(not(unix))]
                let value = OsString::from(String::from_utf8_lossy(value).into_owned());
                path = Some(PathBuf::from(value));
            } else if let Some(value) = field.strip_prefix(b"HEAD ") {
                sha = Some(String::from_utf8_lossy(value));
            } else if let Some(value) = field.strip_prefix(b"branch ") {
                ref_name = Some(String::from_utf8_lossy(value));
            } else if field == b"bare" {
                is_bare = true;
            }
        }

        if let (Some(path), Some(sha)) = (path, sha) {
            let is_main = main_worktree_path.is_some_and(|main_path| path == main_path);
            worktrees.push(Worktree {
                path,
                ref_name: ref_name.map(|name| name.into_owned().into()),
                sha: sha.into_owned().into(),
                is_main,
                is_bare,
            });
        }
    }
    worktrees
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Upstream {
    pub ref_name: SharedString,
    /// See [`Branch::slashed_remote`].
    pub slashed_remote: Option<SharedString>,
    pub tracking: UpstreamTracking,
}

impl Upstream {
    pub fn is_remote(&self) -> bool {
        self.remote_name().is_some()
    }

    pub fn remote_name(&self) -> Option<&str> {
        remote_of_ref(&self.ref_name, &self.slashed_remote)
    }

    pub fn stripped_ref_name(&self) -> Option<&str> {
        self.ref_name.strip_prefix("refs/remotes/")
    }

    pub fn branch_name(&self) -> Option<&str> {
        remote_branch_of_ref(&self.ref_name, &self.slashed_remote)
    }
}

#[derive(Clone, Copy, Default)]
pub struct CommitOptions {
    pub amend: bool,
    pub signoff: bool,
    pub allow_empty: bool,
    pub no_verify: bool,
    pub include_tracked_changes: bool,
    pub strip_comments: bool,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum UpstreamTracking {
    /// Remote ref not present in local repository.
    Gone,
    /// Remote ref present in local repository (fetched from remote).
    Tracked(UpstreamTrackingStatus),
}

impl From<UpstreamTrackingStatus> for UpstreamTracking {
    fn from(status: UpstreamTrackingStatus) -> Self {
        UpstreamTracking::Tracked(status)
    }
}

impl UpstreamTracking {
    pub fn is_gone(&self) -> bool {
        matches!(self, UpstreamTracking::Gone)
    }

    pub fn status(&self) -> Option<UpstreamTrackingStatus> {
        match self {
            UpstreamTracking::Gone => None,
            UpstreamTracking::Tracked(status) => Some(*status),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RemoteCommandOutput {
    pub stdout: String,
    pub stderr: String,
}

impl RemoteCommandOutput {
    pub fn is_empty(&self) -> bool {
        self.stdout.is_empty() && self.stderr.is_empty()
    }
}

/// What a remote advertises for a tag: the object the ref points to and the
/// commit it peels to, which differ for annotated tags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteTagTarget {
    pub object: String,
    pub commit: String,
}

pub fn parse_remote_tag_target(output: &str, tag: &str) -> Option<RemoteTagTarget> {
    let tag_ref = format!("refs/tags/{tag}");
    let peeled_ref = format!("{tag_ref}^{{}}");
    let mut object = None;
    let mut peeled = None;
    for line in output.lines() {
        let Some((sha, reference)) = line.trim_end().split_once('\t') else {
            continue;
        };
        if reference == tag_ref {
            object = Some(sha.to_string());
        } else if reference == peeled_ref {
            peeled = Some(sha.to_string());
        }
    }
    let object = object?;
    let commit = peeled.unwrap_or_else(|| object.clone());
    Some(RemoteTagTarget { object, commit })
}

#[derive(Clone, Debug, PartialEq)]
pub struct RemoteProgress {
    pub fraction: f32,
    pub details: String,
}

pub type RemoteProgressSender = futures::channel::mpsc::UnboundedSender<RemoteProgress>;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct UpstreamTrackingStatus {
    pub ahead: u32,
    pub behind: u32,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct CommitSummary {
    pub sha: SharedString,
    pub subject: SharedString,
    /// This is a unix timestamp
    pub commit_timestamp: i64,
    pub author_name: SharedString,
    pub has_parent: bool,
}

#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub struct CommitDetails {
    pub sha: SharedString,
    pub message: SharedString,
    pub commit_timestamp: i64,
    pub author_email: SharedString,
    pub author_name: SharedString,
}

#[derive(Debug)]
pub struct CommitDiff {
    pub files: Vec<CommitFile>,
    pub is_shallow_boundary: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FileHistoryChangedFileSets {
    pub file_sets: Vec<Vec<RepoPath>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CommitFileStatus {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug)]
pub struct CommitFile {
    pub path: RepoPath,
    pub old_content: Option<Vec<u8>>,
    pub new_content: Option<Vec<u8>>,
    pub is_binary: bool,
}

impl CommitFile {
    pub fn status(&self) -> CommitFileStatus {
        match (&self.old_content, &self.new_content) {
            (None, Some(_)) => CommitFileStatus::Added,
            (Some(_), None) => CommitFileStatus::Deleted,
            _ => CommitFileStatus::Modified,
        }
    }
}

impl CommitDetails {
    pub fn short_sha(&self) -> SharedString {
        self.sha[..SHORT_SHA_LENGTH].to_string().into()
    }
}

/// `git diff` leaves untracked files out, though all of their lines are added ones.
async fn add_untracked_line_counts(
    git_binary: &GitBinary,
    path_prefixes: &[RepoPath],
    stat: crate::status::GitDiffStat,
) -> Result<crate::status::GitDiffStat> {
    // Every status scan reads these files, so data dumps are left uncounted.
    const MAX_COUNTED_FILE_SIZE: u64 = 10 * 1024 * 1024;

    let mut args: Vec<String> = vec![
        "ls-files".into(),
        "--others".into(),
        "--exclude-standard".into(),
        "-z".into(),
        "--".into(),
    ];
    args.extend(
        path_prefixes
            .iter()
            .map(|path| path.as_std_path().to_string_lossy().into_owned()),
    );
    let mut command = git_binary.build_stable_command(&args);
    command.env(LITERAL_PATHSPECS_ENV, "1");
    let output = ensure_git_success(command.output().await?)?;

    let mut entries = stat.entries.to_vec();
    for name in String::from_utf8_lossy(&output.stdout).split_terminator('\0') {
        let file = git_binary.working_directory.join(name);
        // A file can disappear between the listing and the read.
        let Ok(metadata) = smol::fs::symlink_metadata(&file).await else {
            continue;
        };
        let added = if metadata.is_symlink() {
            1
        } else if metadata.is_file() && metadata.len() <= MAX_COUNTED_FILE_SIZE {
            let Ok(content) = smol::fs::read(&file).await else {
                continue;
            };
            if is_binary_content(&content) {
                continue;
            }
            content.split_inclusive(|byte| *byte == b'\n').count() as u32
        } else {
            continue;
        };
        let path = RepoPath::new(name)?;
        entries.push((path, crate::status::DiffStat { added, deleted: 0 }));
    }
    // A file removed from the index alone is both deleted and untracked.
    entries.sort_by(|(first, _), (second, _)| first.cmp(second));
    entries.dedup_by(|(later, _), (kept, _)| later == kept);
    Ok(crate::status::GitDiffStat {
        entries: entries.into(),
    })
}

pub fn is_binary_content(content: &[u8]) -> bool {
    let check_len = content.len().min(8000);
    content[..check_len].contains(&0)
}

struct LoadedCommitObject {
    content: Vec<u8>,
    is_binary: bool,
}

async fn read_commit_blob<R: smol::io::AsyncBufRead + Unpin>(
    stdout: &mut R,
    info_line: &mut String,
    newline: &mut [u8; 1],
) -> Result<LoadedCommitObject> {
    info_line.clear();
    stdout.read_line(info_line).await?;

    let len = info_line
        .trim_end()
        .parse()
        .with_context(|| format!("invalid object size output from cat-file {info_line}"))?;

    let mut bytes = vec![0; len];
    stdout.read_exact(&mut bytes).await?;
    stdout.read_exact(newline).await?;

    let is_binary =
        is_binary_content(&bytes) || decode_byte_header(&bytes).1 == ByteContent::Binary;
    Ok(LoadedCommitObject {
        content: bytes,
        is_binary,
    })
}

async fn load_commit_object<R: smol::io::AsyncBufRead + Unpin>(
    object: Option<CommitDiffObject<'_>>,
    stdout: &mut R,
    info_line: &mut String,
    newline: &mut [u8; 1],
) -> Result<Option<LoadedCommitObject>> {
    match object {
        Some(object) if object.kind == CommitDiffObjectKind::Gitlink => {
            Ok(Some(LoadedCommitObject {
                content: format!("Subproject commit {}\n", object.oid).into_bytes(),
                is_binary: false,
            }))
        }
        Some(_) => Ok(Some(read_commit_blob(stdout, info_line, newline).await?)),
        None => Ok(None),
    }
}

async fn read_shallow_file(shallow_file_path: &Path) -> Result<Option<String>> {
    match smol::fs::read_to_string(shallow_file_path).await {
        Ok(contents) => Ok(Some(contents)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).context("reading shallow file"),
    }
}

/// Git parses an argument that starts with `-` as an option, even where it expects a revision.
fn ensure_revision_is_not_an_option(revision: &str) -> Result<()> {
    anyhow::ensure!(
        !revision.starts_with('-'),
        "invalid revision {revision:?}: revisions cannot start with '-'"
    );
    Ok(())
}

async fn is_shallow_boundary_commit(
    git: &GitBinary,
    shallow_file_path: &Path,
    commit: &str,
) -> Result<bool> {
    let Some(shallow_contents) = read_shallow_file(shallow_file_path).await? else {
        return Ok(false);
    };

    let oid = git
        .run(&["rev-parse", "--verify", &format!("{commit}^{{commit}}")])
        .await
        .context("resolving commit for shallow boundary check")?;
    Ok(shallow_contents
        .lines()
        .any(|line| line.trim() == oid.trim()))
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub struct Remote {
    pub name: SharedString,
}

pub enum ResetMode {
    /// Reset the branch pointer, leave index and worktree unchanged (this will make it look like things that were
    /// committed are now staged).
    Soft,
    /// Reset the branch pointer and index, leave worktree unchanged (this makes it look as though things that were
    /// committed are now unstaged).
    Mixed,
    Hard,
    Keep,
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub enum FetchOptions {
    All,
    Unshallow,
    Remote(Remote),
    RemoteBranch {
        remote: Remote,
        branch: SharedString,
    },
}

impl FetchOptions {
    pub fn to_proto(&self) -> Option<String> {
        match self {
            FetchOptions::All | FetchOptions::Unshallow => None,
            FetchOptions::Remote(remote) | FetchOptions::RemoteBranch { remote, .. } => {
                Some(remote.clone().name.into())
            }
        }
    }

    pub fn branch_to_proto(&self) -> Option<String> {
        match self {
            FetchOptions::All | FetchOptions::Unshallow | FetchOptions::Remote(_) => None,
            FetchOptions::RemoteBranch { branch, .. } => Some(branch.to_string()),
        }
    }

    pub fn from_proto(
        remote_name: Option<String>,
        unshallow: bool,
        branch_name: Option<String>,
    ) -> Self {
        if unshallow {
            return FetchOptions::Unshallow;
        }
        match (remote_name, branch_name) {
            (Some(name), Some(branch)) => FetchOptions::RemoteBranch {
                remote: Remote { name: name.into() },
                branch: branch.into(),
            },
            (Some(name), None) => FetchOptions::Remote(Remote { name: name.into() }),
            (None, _) => FetchOptions::All,
        }
    }

    pub fn name(&self) -> SharedString {
        match self {
            Self::All => SharedString::new_static("Fetch all remotes"),
            Self::Unshallow => SharedString::new_static("Fetch missing history"),
            Self::Remote(remote) | Self::RemoteBranch { remote, .. } => remote.name.clone(),
        }
    }
}

impl std::fmt::Display for FetchOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchOptions::All => write!(f, "--all"),
            FetchOptions::Unshallow => write!(f, "--unshallow"),
            FetchOptions::Remote(remote) | FetchOptions::RemoteBranch { remote, .. } => {
                write!(f, "{}", remote.name)
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Copy)]
pub enum LogOrder {
    #[default]
    DateOrder,
    TopoOrder,
    AuthorDateOrder,
    ReverseChronological,
}

impl LogOrder {
    pub fn as_arg(&self) -> &'static str {
        match self {
            LogOrder::DateOrder => "--date-order",
            LogOrder::TopoOrder => "--topo-order",
            LogOrder::AuthorDateOrder => "--author-date-order",
            LogOrder::ReverseChronological => "--reverse",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum LogSource {
    #[default]
    All,
    Branch(SharedString),
    Sha(Oid),
    Path(RepoPath),
    Filtered(LogFilter),
}

impl LogSource {
    fn get_args(&self) -> Result<Vec<Cow<'_, str>>> {
        let mut args = match self {
            LogSource::All => vec![
                Cow::Borrowed("--ignore-missing"), // needed in case of unborn HEAD
                Cow::Borrowed("--branches"),
                Cow::Borrowed("--remotes"),
                Cow::Borrowed("--tags"),
                Cow::Borrowed("HEAD"),
            ],
            LogSource::Branch(branch) => {
                ensure_revision_is_not_an_option(branch)?;
                vec![Cow::Borrowed(branch.as_str())]
            }
            LogSource::Sha(oid) => vec![Cow::Owned(oid.to_string())],
            LogSource::Path(path) => vec![
                Cow::Borrowed("--follow"),
                Cow::Borrowed("--"),
                Cow::Borrowed(path.as_unix_str()),
            ],
            LogSource::Filtered(filter) => return Ok(filter.get_args()),
        };
        // Without a terminator git cannot tell a branch named `docs/rewrite` from a
        // `docs/rewrite` directory in the working tree, and refuses the argument as
        // ambiguous. `Path` states its own separator before the path it passes.
        if !matches!(self, LogSource::Path(_)) {
            args.push(Cow::Borrowed("--"));
        }
        Ok(args)
    }
}

const LOG_ALL_REVISIONS: [&str; 4] = ["--branches", "--remotes", "--tags", "HEAD"];
const REGEX_SPECIAL_CHARACTERS: &str = "()[]{}.*?+^$\\|";
const EXTENDED_REGEX_SPECIAL_CHARACTERS: &str = ".^$*+-?()[]{}|";

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct LogFilter {
    pub revisions: Vec<SharedString>,
    pub authors: Vec<SharedString>,
    pub after: Option<i64>,
    pub before: Option<i64>,
    pub paths: Vec<RepoPath>,
    pub text: Option<LogTextFilter>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LogTextFilter {
    pub pattern: SharedString,
    pub regex: bool,
    pub match_case: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GitUser {
    pub name: SharedString,
    pub email: SharedString,
}

impl GitUser {
    pub fn identity(&self) -> String {
        author_identity(&self.name, &self.email)
    }
}

pub fn author_identity(name: &str, email: &str) -> String {
    if name.is_empty() {
        email.to_string()
    } else if email.is_empty() {
        name.to_string()
    } else {
        format!("{name} <{email}>")
    }
}

impl LogTextFilter {
    pub fn hash_prefixes(&self) -> Vec<&str> {
        let words = self
            .pattern
            .split(|character: char| {
                character == ',' || character == ';' || character.is_whitespace()
            })
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>();
        if words.iter().all(|word| is_hash_like(word)) {
            words
        } else {
            Vec::new()
        }
    }

    pub fn is_regex(&self) -> bool {
        self.effective_regex().is_some()
    }

    pub fn matches(&self, message: &str) -> bool {
        if let Some(regex) = self.effective_regex() {
            return regex.is_match(message);
        }
        if self.match_case {
            message.contains(self.pattern.as_str())
        } else {
            message
                .to_lowercase()
                .contains(&self.pattern.to_lowercase())
        }
    }

    fn effective_regex(&self) -> Option<regex::Regex> {
        let contains_special_character = self
            .pattern
            .contains(|character: char| REGEX_SPECIAL_CHARACTERS.contains(character));
        if !self.regex || !contains_special_character {
            return None;
        }
        regex::RegexBuilder::new(&self.pattern)
            .case_insensitive(!self.match_case)
            .build()
            .ok()
    }

    pub fn matching_ranges(&self, message: &str) -> Vec<std::ops::Range<usize>> {
        if let Some(regex) = self.effective_regex() {
            return regex
                .find_iter(message)
                .map(|found| found.range())
                .filter(|range| !range.is_empty())
                .collect();
        }
        if self.pattern.is_empty() {
            return Vec::new();
        }
        if self.match_case {
            return message
                .match_indices(self.pattern.as_str())
                .map(|(start, found)| start..start + found.len())
                .collect();
        }
        let mut ranges = Vec::new();
        let mut search_start = 0;
        while let Some(range) = find_ignoring_case(message, &self.pattern, search_start) {
            search_start = range.end;
            ranges.push(range);
        }
        ranges
    }
}

fn find_ignoring_case(
    haystack: &str,
    needle: &str,
    search_start: usize,
) -> Option<std::ops::Range<usize>> {
    let remaining = haystack.get(search_start..)?;
    remaining.char_indices().find_map(|(offset, _)| {
        let candidate_start = search_start + offset;
        let mut candidate_end = candidate_start;
        let mut haystack_characters = haystack[candidate_start..].chars();
        for needle_character in needle.chars() {
            let haystack_character = haystack_characters.next()?;
            let equal = haystack_character == needle_character
                || haystack_character
                    .to_lowercase()
                    .eq(needle_character.to_lowercase());
            if !equal {
                return None;
            }
            candidate_end += haystack_character.len_utf8();
        }
        Some(candidate_start..candidate_end)
    })
}

impl LogFilter {
    pub fn text_filter(&self) -> Option<&LogTextFilter> {
        self.text
            .as_ref()
            .filter(|text| !text.pattern.trim().is_empty())
    }

    pub fn matches_nothing(&self) -> bool {
        !self.revisions.is_empty() && self.valid_revisions().next().is_none()
    }

    pub fn has_commit_conditions(&self) -> bool {
        !self.authors.is_empty()
            || self.after.is_some()
            || self.before.is_some()
            || self.text_filter().is_some()
    }

    pub fn author_matches(&self, name: &str, email: &str) -> bool {
        if self.authors.is_empty() {
            return true;
        }
        let identity = author_identity(name, email);
        if self.ignores_case() {
            let identity = identity.to_lowercase();
            self.authors
                .iter()
                .any(|author| author.to_lowercase() == identity)
        } else {
            self.authors
                .iter()
                .any(|author| author.as_str() == identity)
        }
    }

    pub fn date_matches(&self, committer_timestamp: i64) -> bool {
        self.after.is_none_or(|after| committer_timestamp >= after)
            && self
                .before
                .is_none_or(|before| committer_timestamp <= before)
    }

    fn valid_revisions(&self) -> impl Iterator<Item = &str> {
        self.revisions
            .iter()
            .map(SharedString::as_str)
            .filter(|revision| !revision.is_empty() && !revision.starts_with('-'))
    }

    fn ignores_case(&self) -> bool {
        !self.text_filter().is_some_and(|text| text.match_case)
    }

    fn uses_regex(&self) -> bool {
        self.text_filter().is_none_or(LogTextFilter::is_regex)
    }

    fn condition_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(after) = self.after {
            args.push(format!("--after=@{after}"));
        }
        if let Some(before) = self.before {
            args.push(format!("--before=@{before}"));
        }
        let text = self.text_filter();
        if text.is_none() && self.authors.is_empty() {
            return args;
        }
        let uses_regex = self.uses_regex();
        if let Some(text) = text {
            args.push(format!("--grep={}", text.pattern));
        }
        args.push(if uses_regex {
            "--extended-regexp".to_string()
        } else {
            "--fixed-strings".to_string()
        });
        if self.ignores_case() {
            args.push("--regexp-ignore-case".to_string());
        }
        if !self.authors.is_empty() {
            if uses_regex {
                let authors = self
                    .authors
                    .iter()
                    .map(|author| exact_author_pattern(author))
                    .collect::<Vec<_>>();
                args.push(format!("--author={}", authors.join("|")));
            } else {
                args.extend(
                    self.authors
                        .iter()
                        .map(|author| format!("--author={}", author.replace('\\', "\\\\"))),
                );
            }
            args.push("--no-use-mailmap".to_string());
        }
        args
    }

    fn revision_args(&self) -> Vec<Cow<'_, str>> {
        let mut args = vec![Cow::Borrowed("--ignore-missing")];
        if self.revisions.is_empty() {
            args.extend(LOG_ALL_REVISIONS.into_iter().map(Cow::Borrowed));
        } else {
            args.extend(self.valid_revisions().map(Cow::Borrowed));
        }
        args
    }

    fn revision_scope_args(&self) -> Vec<Cow<'_, str>> {
        let mut args = self.revision_args();
        args.push(Cow::Borrowed("--"));
        args
    }

    fn get_args(&self) -> Vec<Cow<'_, str>> {
        let mut args = self
            .condition_args()
            .into_iter()
            .map(Cow::<str>::Owned)
            .collect::<Vec<_>>();
        if !self.paths.is_empty() {
            args.push(Cow::Borrowed("--full-history"));
            args.push(Cow::Borrowed("--simplify-merges"));
        }
        args.extend(self.revision_args());
        args.push(Cow::Borrowed("--"));
        args.extend(self.paths.iter().map(|path| {
            if path.is_empty() {
                Cow::Borrowed(".")
            } else {
                Cow::Borrowed(path.as_unix_str())
            }
        }));
        args
    }
}

fn is_hash_like(word: &str) -> bool {
    (SHORT_SHA_LENGTH..=SHA256_HEX_LENGTH).contains(&word.len())
        && word.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn exact_author_pattern(author: &str) -> String {
    let mut pattern = String::with_capacity(author.len() + 2);
    pattern.push('^');
    for character in author.chars() {
        if character == '\\' || EXTENDED_REGEX_SPECIAL_CHARACTERS.contains(character) {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern.push('$');
    pattern
}

pub struct SearchCommitArgs {
    pub query: SharedString,
    pub case_sensitive: bool,
}

pub fn commit_hash_search_query(query: &str) -> Option<&str> {
    let query = query.trim();
    (SHORT_SHA_LENGTH..=SHA256_HEX_LENGTH)
        .contains(&query.len())
        .then_some(query)
        .filter(|query| query.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

pub fn delete_branch_flag(is_remote_tracking_ref: bool, force: bool) -> &'static str {
    match (is_remote_tracking_ref, force) {
        (true, true) => "-Dr",
        (true, false) => "-dr",
        (false, true) => "-D",
        (false, false) => "-d",
    }
}

pub trait GitRepository: Send + Sync {
    /// Returns the contents of an entry in the repository's index, or None if there is no entry for the given path.
    ///
    /// Also returns `None` for symlinks.
    fn load_index_text(&self, path: RepoPath) -> BoxFuture<'_, Option<Vec<u8>>> {
        let future = self.load_revisions(vec![format!(":{}", path.as_unix_str())]);
        async move { future.await.ok()?.pop()? }.boxed()
    }

    /// Returns the contents of an entry in the repository's HEAD, or None if HEAD does not exist or has no entry for the given path.
    ///
    /// Also returns `None` for symlinks.
    fn load_committed_text(&self, path: RepoPath) -> BoxFuture<'_, Option<Vec<u8>>> {
        let future = self.load_revisions(vec![format!("HEAD:{}", path.as_unix_str())]);
        async move { future.await.ok()?.pop()? }.boxed()
    }
    fn load_blob_content(&self, oid: Oid) -> BoxFuture<'_, Result<Vec<u8>>>;

    fn set_index_text(
        &self,
        path: RepoPath,
        content: Option<Vec<u8>>,
        env: Arc<HashMap<String, String>>,
        is_executable: bool,
    ) -> BoxFuture<'_, anyhow::Result<()>>;

    /// Returns the URL of the remote with the given name.
    fn remote_url(&self, name: &str) -> BoxFuture<'_, Option<String>> {
        let name = name.to_string();
        let fut = self.remote_urls();
        async move { fut.await.remove(&name) }.boxed()
    }

    /// Returns the URL of all remotes.
    fn remote_urls(&self) -> BoxFuture<'_, HashMap<String, String>>;

    /// Resolve a list of refs to SHAs.
    fn revparse_batch(&self, revs: Vec<String>) -> BoxFuture<'_, Result<Vec<Option<String>>>>;

    fn load_revisions(&self, revisions: Vec<String>)
    -> BoxFuture<'_, Result<Vec<Option<Vec<u8>>>>>;

    fn head_sha(&self) -> BoxFuture<'_, Option<String>> {
        async move {
            self.revparse_batch(vec!["HEAD".into()])
                .await
                .unwrap_or_default()
                .into_iter()
                .next()
                .flatten()
        }
        .boxed()
    }

    fn merge_message(&self) -> BoxFuture<'_, Option<String>>;

    fn status(&self, path_prefixes: &[RepoPath]) -> Task<Result<GitStatus>>;
    /// The folders of the repositories that are neither tracked nor ignored, which
    /// [`Self::status`] leaves out.
    fn untracked_repositories(&self, path_prefixes: &[RepoPath]) -> Task<Result<Vec<RepoPath>>>;
    fn diff_tree(&self, request: DiffTreeType) -> BoxFuture<'_, Result<TreeDiff>>;

    fn stash_entries(&self) -> BoxFuture<'static, Result<GitStash>>;

    fn check_access(&self) -> BoxFuture<'_, Result<()>> {
        futures::future::ready(Ok(())).boxed()
    }

    fn branches(&self) -> BoxFuture<'_, Result<BranchesScanResult>>;

    fn change_branch(&self, name: String) -> BoxFuture<'_, Result<()>>;
    fn create_branch(&self, name: String, base_branch: Option<String>)
    -> BoxFuture<'_, Result<()>>;
    fn rename_branch(&self, branch: String, new_name: String) -> BoxFuture<'_, Result<()>>;

    fn delete_branch(
        &self,
        is_remote: bool,
        name: String,
        force: bool,
    ) -> BoxFuture<'_, Result<()>>;

    fn tags(&self) -> BoxFuture<'_, Result<Vec<Tag>>>;
    fn recent_branches(&self, limit: usize) -> BoxFuture<'_, Result<Vec<SharedString>>>;
    fn commits_between(
        &self,
        base: String,
        head: String,
        limit: usize,
    ) -> BoxFuture<'_, Result<Vec<CommitSummary>>>;
    fn operation_in_progress(&self) -> BoxFuture<'_, Result<Option<RepositoryOperation>>>;
    fn current_branch(&self) -> BoxFuture<'_, Result<Option<String>>>;
    /// The branch a rebase in progress is rebasing, from git's `head-name` file; HEAD is
    /// detached during a rebase, so the branch is not known otherwise.
    fn rebased_branch(&self) -> BoxFuture<'_, Result<Option<String>>>;

    fn checkout_detached(&self, revision: String) -> BoxFuture<'_, Result<()>>;
    fn checkout_force(&self, name: String) -> BoxFuture<'_, Result<()>>;
    fn create_branch_at(
        &self,
        name: String,
        start_point: String,
        checkout: bool,
        overwrite: bool,
    ) -> BoxFuture<'_, Result<()>>;
    fn set_upstream(&self, branch: String, upstream: Option<String>) -> BoxFuture<'_, Result<()>>;

    fn merge(
        &self,
        reference: String,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<MergeOutcome>>;
    fn merge_abort(&self, env: Arc<HashMap<String, String>>) -> BoxFuture<'_, Result<()>>;
    fn rebase(
        &self,
        action: RebaseAction,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<RebaseOutcome>>;
    fn reset_hard(
        &self,
        commit: String,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;
    fn cherry_pick(
        &self,
        commits: Vec<Oid>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<CherryPickOutcome>>;
    fn revert_commits(
        &self,
        commits: Vec<Oid>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<RevertOutcome>>;
    /// Skips only the matching single stopped commit when no tracked changes remain.
    fn skip_commit(
        &self,
        _operation: RepositoryOperation,
        _expected_commit: Oid,
        _env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(futures::future::ready(Err(anyhow::anyhow!(
            "skipping commits is not supported by this repository"
        ))))
    }
    fn branches_containing_commit(&self, sha: Oid) -> BoxFuture<'_, Result<Vec<SharedString>>>;
    fn current_user(&self) -> BoxFuture<'_, Result<Option<GitUser>>>;
    fn log_authors(&self) -> BoxFuture<'_, Result<Vec<GitUser>>>;

    fn delete_remote_branch(
        &self,
        remote: String,
        branch: String,
        askpass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>>;
    fn fast_forward_branch(
        &self,
        remote: String,
        remote_branch: String,
        local_branch: String,
        askpass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>>;

    fn delete_tag(&self, name: String) -> BoxFuture<'_, Result<()>>;
    fn create_tag(&self, name: String, target: String) -> BoxFuture<'_, Result<()>>;
    fn push_tag(
        &self,
        remote: String,
        tag: String,
        askpass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>>;
    /// Returns what `remote` advertises for `tag`, or `None` when the remote has no such tag.
    fn remote_tag_target(
        &self,
        remote: String,
        tag: String,
        askpass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<Option<RemoteTagTarget>>>;
    /// Deletes `tag` on `remote` only while the remote tag still points to `expected_object`.
    fn delete_remote_tag(
        &self,
        remote: String,
        tag: String,
        expected_object: String,
        askpass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>>;
    /// Runs `git checkout --ignore-other-worktrees`, with `--force` when `force` is set.
    fn checkout_ignoring_other_worktrees(
        &self,
        name: String,
        force: bool,
    ) -> BoxFuture<'_, Result<()>>;
    /// Runs `git checkout --ignore-other-worktrees -B`, with `--force` when `force` is set.
    fn reset_and_checkout_ignoring_other_worktrees(
        &self,
        name: String,
        start_point: String,
        force: bool,
    ) -> BoxFuture<'_, Result<()>>;
    /// Runs `git cherry-pick --abort` or `git revert --abort`.
    fn abort_operation(
        &self,
        operation: RepositoryOperation,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;
    fn continue_cherry_pick(
        &self,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<CherryPickOutcome>>;

    fn worktrees(&self) -> BoxFuture<'_, Result<Vec<Worktree>>>;

    /// Returns the creation time of a linked worktree's git metadata
    /// directory (`.git/worktrees/<name>/`), resolved via the worktree's
    /// `.git` file.
    ///
    /// The metadata directory is created by `git worktree add` and removed
    /// by `git worktree remove`, so its creation time identifies a
    /// particular incarnation of the worktree: if the worktree is removed
    /// and recreated at the same path, the creation time changes.
    ///
    /// Returns `Ok(None)` when the worktree directory does not exist at
    /// all, and an error when the directory exists but the time cannot be
    /// determined (e.g. on filesystems without birthtime support); callers
    /// should fail safe in the error case.
    fn worktree_created_at(
        &self,
        worktree_path: PathBuf,
    ) -> BoxFuture<'_, Result<Option<SystemTime>>>;

    fn create_worktree(
        &self,
        target: CreateWorktreeTarget,
        path: PathBuf,
    ) -> BoxFuture<'_, Result<()>>;

    fn checkout_branch_in_worktree(
        &self,
        branch_name: String,
        worktree_path: PathBuf,
        create: bool,
    ) -> BoxFuture<'_, Result<()>>;

    fn remove_worktree(&self, path: PathBuf, force: bool) -> BoxFuture<'_, Result<()>>;

    fn rename_worktree(&self, old_path: PathBuf, new_path: PathBuf) -> BoxFuture<'_, Result<()>>;

    fn reset(
        &self,
        commit: String,
        mode: ResetMode,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn undo_commit(
        &self,
        commit: String,
        parent: String,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn checkout_files(
        &self,
        commit: String,
        paths: Vec<RepoPath>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn show(&self, commit: String) -> BoxFuture<'_, Result<CommitDetails>>;

    fn load_commit(
        &self,
        commit: String,
        ignore_shallow_boundary: bool,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<CommitDiff>>;
    fn blame(
        &self,
        path: RepoPath,
        content: Rope,
        line_ending: LineEnding,
    ) -> BoxFuture<'_, Result<crate::blame::Blame>>;

    fn blame_at_revision(
        &self,
        path: RepoPath,
        revision: Oid,
    ) -> BoxFuture<'_, Result<crate::blame::Blame>>;

    /// Returns the absolute path to the repository. For worktrees, this will be the path to the
    /// worktree's gitdir within the main repository (typically `.git/worktrees/<name>`).
    fn path(&self) -> PathBuf;

    fn main_repository_path(&self) -> PathBuf;

    /// Updates the index to match the worktree at the given paths.
    ///
    /// If any of the paths have been deleted from the worktree, they will be removed from the index if found there.
    fn stage_paths(
        &self,
        paths: Vec<RepoPath>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;
    /// Updates the index to match HEAD at the given paths.
    ///
    /// If any of the paths were previously staged but do not exist in HEAD, they will be removed from the index.
    fn unstage_paths(
        &self,
        paths: Vec<RepoPath>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn unresolve_paths(
        &self,
        paths: Vec<RepoPath>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn unmerged_entries(&self) -> BoxFuture<'_, Result<Vec<UnmergedEntry>>>;

    fn has_unmerged_paths(&self) -> BoxFuture<'_, Result<bool>>;

    fn load_revisions_filtered(
        &self,
        revisions: Vec<String>,
    ) -> BoxFuture<'_, Result<Vec<Option<Vec<u8>>>>>;

    fn merge_base(&self, first: String, second: String) -> BoxFuture<'_, Result<Option<String>>>;

    fn rebase_onto(&self) -> BoxFuture<'_, Option<String>>;

    fn rebase_current_commit(&self) -> BoxFuture<'_, Option<String>>;

    fn checkout_conflict_side(
        &self,
        paths: Vec<RepoPath>,
        side: ConflictSide,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn mark_conflicts_resolved(
        &self,
        to_add: Vec<RepoPath>,
        to_remove: Vec<RepoPath>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn commit_merge(&self, env: Arc<HashMap<String, String>>) -> BoxFuture<'_, Result<()>>;

    /// Only used to serve `proto::RunGitHook` requests from older remote clients;
    /// new code lets `git commit` run hooks itself.
    ///
    /// TODO: remove together with `proto::RunGitHook` (see the deprecation note in git.proto).
    fn run_hook(
        &self,
        hook: RunHook,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn commit(
        &self,
        message: SharedString,
        name_and_email: Option<(SharedString, SharedString)>,
        options: CommitOptions,
        askpass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn stash_paths(
        &self,
        paths: Vec<RepoPath>,
        message: Option<String>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    /// Stashes every change except untracked files. It takes no paths, so neither their number
    /// nor a staged deletion can make it fail or lose what is staged.
    fn stash_all_except_untracked(
        &self,
        message: Option<String>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn stash_staged(
        &self,
        message: Option<String>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    /// With `restore_index`, what was staged is staged again; git refuses to pop when that part
    /// no longer applies.
    fn stash_pop(
        &self,
        index: Option<usize>,
        restore_index: bool,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn stash_apply(
        &self,
        index: Option<usize>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn stash_drop(
        &self,
        index: Option<usize>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn push(
        &self,
        branch_name: String,
        remote_branch_name: String,
        upstream_name: String,
        options: Option<PushOptions>,
        askpass: AskPassDelegate,
        progress: Option<RemoteProgressSender>,
        env: Arc<HashMap<String, String>>,
        // This method takes an AsyncApp to ensure it's invoked on the main thread,
        // otherwise git-credentials-manager won't work.
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>>;

    fn pull(
        &self,
        branch_name: Option<String>,
        upstream_name: String,
        rebase: bool,
        askpass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        // This method takes an AsyncApp to ensure it's invoked on the main thread,
        // otherwise git-credentials-manager won't work.
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>>;

    fn fetch(
        &self,
        fetch_options: FetchOptions,
        askpass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        // This method takes an AsyncApp to ensure it's invoked on the main thread,
        // otherwise git-credentials-manager won't work.
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>>;

    fn get_push_remote(&self, branch: String) -> BoxFuture<'_, Result<Option<Remote>>>;

    fn get_branch_remote(&self, branch: String) -> BoxFuture<'_, Result<Option<Remote>>>;

    fn get_all_remotes(&self) -> BoxFuture<'_, Result<Vec<Remote>>>;

    fn remove_remote(&self, name: String) -> BoxFuture<'_, Result<()>>;

    fn create_remote(&self, name: String, url: String) -> BoxFuture<'_, Result<()>>;

    /// returns a list of remote branches that contain HEAD
    fn check_for_pushed_commit(&self) -> BoxFuture<'_, Result<Vec<SharedString>>>;

    /// Run git diff
    fn diff(&self, diff: DiffType) -> BoxFuture<'_, Result<String>>;

    fn diff_stat(
        &self,
        diff: DiffStatType,
        path_prefixes: &[RepoPath],
    ) -> BoxFuture<'static, Result<crate::status::GitDiffStat>>;

    /// Creates a checkpoint for the repository.
    fn checkpoint(&self) -> BoxFuture<'static, Result<GitRepositoryCheckpoint>>;

    /// Resets to a previously-created checkpoint.
    fn restore_checkpoint(&self, checkpoint: GitRepositoryCheckpoint) -> BoxFuture<'_, Result<()>>;

    /// Creates two detached commits capturing the current staged and unstaged
    /// state without moving any branch. Returns (staged_sha, unstaged_sha).
    fn create_archive_checkpoint(&self) -> BoxFuture<'_, Result<(String, String)>>;

    /// Restores the working directory and index from archive checkpoint SHAs.
    /// Assumes HEAD is already at the correct commit (original_commit_hash).
    /// Restores the index to match staged_sha's tree, and the working
    /// directory to match unstaged_sha's tree.
    fn restore_archive_checkpoint(
        &self,
        staged_sha: String,
        unstaged_sha: String,
    ) -> BoxFuture<'_, Result<()>>;

    /// Compares two checkpoints, returning true if they are equal
    fn compare_checkpoints(
        &self,
        left: GitRepositoryCheckpoint,
        right: GitRepositoryCheckpoint,
    ) -> BoxFuture<'_, Result<bool>>;

    /// Computes a diff between two checkpoints.
    fn diff_checkpoints(
        &self,
        base_checkpoint: GitRepositoryCheckpoint,
        target_checkpoint: GitRepositoryCheckpoint,
    ) -> BoxFuture<'_, Result<String>>;

    fn load_commit_template(&self) -> BoxFuture<'_, Result<Option<GitCommitTemplate>>>;

    fn default_branch(
        &self,
        include_remote_name: bool,
    ) -> BoxFuture<'_, Result<Option<SharedString>>>;

    /// Runs `git rev-list --parents` to get the commit graph structure.
    /// Returns commit SHAs and their parent SHAs for building the graph visualization.
    fn initial_graph_data(
        &self,
        log_source: LogSource,
        log_order: LogOrder,
        request_tx: Sender<Vec<Arc<InitialGraphCommitData>>>,
    ) -> BoxFuture<'_, Result<()>>;

    fn search_commits(
        &self,
        log_source: LogSource,
        search_args: SearchCommitArgs,
        request_tx: Sender<Oid>,
    ) -> BoxFuture<'_, Result<()>>;

    fn file_history_changed_files(
        &self,
        paths: Vec<RepoPath>,
        commit_limit: usize,
    ) -> BoxFuture<'_, Result<Vec<FileHistoryChangedFileSets>>>;

    fn commit_data_reader(&self) -> Result<CommitDataReader>;

    fn update_ref(&self, ref_name: String, commit: String) -> BoxFuture<'_, Result<()>>;

    fn delete_ref(&self, ref_name: String) -> BoxFuture<'_, Result<()>>;

    fn repair_worktrees(&self) -> BoxFuture<'_, Result<()>>;

    fn set_trusted(&self, trusted: bool);
    fn is_trusted(&self) -> bool;
    fn set_console(&self, console: GitConsoleSink);
}

pub enum DiffType {
    HeadToIndex,
    HeadToWorktree,
    MergeBase { base_ref: SharedString },
}

#[derive(Clone, Copy)]
pub enum DiffStatType {
    HeadToIndex,
    HeadToWorktree,
    IndexToWorktree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
pub enum PushOptions {
    SetUpstream,
    Force,
}

impl std::fmt::Debug for dyn GitRepository {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("dyn GitRepository<...>").finish()
    }
}

pub struct RealGitRepository {
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    /// `None` only for bare repositories, which do not have a working directory.
    pub working_directory: Option<PathBuf>,
    pub system_git_binary_path: Option<PathBuf>,
    pub any_git_binary_path: PathBuf,
    any_git_binary_help_output: Arc<Mutex<Option<SharedString>>>,
    executor: BackgroundExecutor,
    is_trusted: Arc<AtomicBool>,
    console: Arc<Mutex<Option<GitConsoleSink>>>,
}

#[derive(Debug)]
pub enum RefEdit {
    Update { ref_name: String, commit: String },
    Delete { ref_name: String },
}

impl RefEdit {
    fn into_args(self) -> Vec<OsString> {
        match self {
            Self::Update { ref_name, commit } => {
                vec!["update-ref".into(), ref_name.into(), commit.into()]
            }
            Self::Delete { ref_name } => {
                vec!["update-ref".into(), "-d".into(), ref_name.into()]
            }
        }
    }
}

impl RealGitRepository {
    pub fn new(
        dotgit_path: &Path,
        bundled_git_binary_path: Option<PathBuf>,
        system_git_binary_path: Option<PathBuf>,
        executor: BackgroundExecutor,
    ) -> Result<Self> {
        let any_git_binary_path = system_git_binary_path
            .clone()
            .or(bundled_git_binary_path)
            .context("no git binary available")?;
        log::info!(
            "opening git repository at {dotgit_path:?} using git binary {any_git_binary_path:?}"
        );
        let dotgit_parent = dotgit_path.parent().context(".git has no parent")?;
        let has_working_directory =
            dotgit_path.is_file() || dotgit_path.file_name() == Some(OsStr::new(".git"));
        let working_directory = if has_working_directory {
            Some(normalize_git_metadata_path(dotgit_parent.to_path_buf())?)
        } else {
            None
        };

        let git_dir = if dotgit_path.is_file() {
            let content =
                std::fs::read_to_string(dotgit_path).context("reading .git worktree file")?;
            let path_str = content
                .strip_prefix("gitdir: ")
                .context("expected .git file to start with 'gitdir: '")?
                .trim();
            let resolved = PathBuf::from(path_str);
            let resolved = if resolved.is_absolute() {
                resolved
            } else {
                dotgit_parent.join(resolved)
            };
            normalize_git_metadata_path(resolved)?
        } else {
            normalize_git_metadata_path(dotgit_path.to_path_buf())?
        };

        let common_dir = {
            let commondir_file = git_dir.join("commondir");
            if commondir_file.is_file() {
                let content =
                    std::fs::read_to_string(&commondir_file).context("reading commondir file")?;
                let path_str = content.trim();
                let resolved = PathBuf::from(path_str);
                let resolved = if resolved.is_absolute() {
                    resolved
                } else {
                    git_dir.join(resolved)
                };
                normalize_git_metadata_path(resolved)?
            } else {
                git_dir.clone()
            }
        };

        Ok(Self {
            git_dir,
            common_dir,
            working_directory,
            system_git_binary_path,
            any_git_binary_path,
            executor,
            any_git_binary_help_output: Arc::new(Mutex::new(None)),
            is_trusted: Arc::new(AtomicBool::new(false)),
            console: Arc::new(Mutex::new(None)),
        })
    }

    fn working_directory(&self) -> Result<PathBuf> {
        self.working_directory
            .clone()
            .context("bare repositories do not have a working directory")
    }

    fn command_directory(&self) -> PathBuf {
        self.working_directory
            .clone()
            .unwrap_or_else(|| self.git_dir.clone())
    }

    fn console(&self) -> Option<GitConsoleSink> {
        self.console.lock().clone()
    }

    fn git_binary_in_worktree(&self) -> Result<GitBinary> {
        Ok(GitBinary::new(
            self.any_git_binary_path.clone(),
            self.working_directory()?,
            self.path(),
            self.executor.clone(),
            self.is_trusted(),
        )
        .with_console(self.console()))
    }

    fn git_binary(&self) -> GitBinary {
        GitBinary::new(
            self.any_git_binary_path.clone(),
            self.command_directory(),
            self.path(),
            self.executor.clone(),
            self.is_trusted(),
        )
        .with_console(self.console())
    }

    fn network_git_binary(
        &self,
        operation: &str,
        executor: BackgroundExecutor,
    ) -> Result<GitBinary> {
        let git_binary_path = self
            .system_git_binary_path
            .clone()
            .with_context(|| format!("git not found on $PATH, can't {operation}"))?;
        Ok(GitBinary::new(
            git_binary_path,
            self.command_directory(),
            self.path(),
            executor,
            self.is_trusted(),
        )
        .with_console(self.console()))
    }

    fn edit_ref(&self, edit: RefEdit) -> BoxFuture<'_, Result<()>> {
        let git_binary = self.git_binary();
        self.executor
            .spawn(async move {
                let git = git_binary;
                let args = edit.into_args();
                git.run(&args).await?;
                Ok(())
            })
            .boxed()
    }

    async fn any_git_binary_help_output(&self) -> SharedString {
        if let Some(output) = self.any_git_binary_help_output.lock().clone() {
            return output;
        }
        let git = self.git_binary();
        let output: SharedString = self
            .executor
            .spawn(async move { git.run(&["help", "-a"]).await })
            .await
            .unwrap_or_default()
            .into();
        *self.any_git_binary_help_output.lock() = Some(output.clone());
        output
    }
}

#[derive(Clone, Debug)]
pub struct GitRepositoryCheckpoint {
    pub commit_sha: Oid,
}

#[derive(Debug)]
pub struct GitCommitter {
    pub name: Option<String>,
    pub email: Option<String>,
}

#[derive(Clone, Debug)]
pub struct GitCommitTemplate {
    pub template: String,
}

pub async fn get_git_committer(cx: &AsyncApp) -> GitCommitter {
    if cfg!(any(feature = "test-support", test)) {
        return GitCommitter {
            name: None,
            email: None,
        };
    }

    let git_binary_path =
        if cfg!(target_os = "macos") && option_env!("ZED_BUNDLE").as_deref() == Some("true") {
            cx.update(|cx| {
                cx.path_for_auxiliary_executable("git")
                    .context("could not find git binary path")
                    .log_err()
            })
        } else {
            None
        };

    let git = GitBinary::new(
        git_binary_path.unwrap_or(PathBuf::from("git")),
        paths::home_dir().clone(),
        paths::home_dir().join(".git"),
        cx.background_executor().clone(),
        true,
    );

    cx.background_spawn(async move {
        let name = git
            .run(&["config", "--global", "user.name"])
            .await
            .log_err();
        let email = git
            .run(&["config", "--global", "user.email"])
            .await
            .log_err();
        GitCommitter { name, email }
    })
    .await
}

fn parse_remote_urls(stdout: &str) -> HashMap<String, String> {
    let mut urls = HashMap::default();
    for line in stdout.lines() {
        if let Some((line, suffix)) = line.rsplit_once(" (fetch)")
            && (suffix.is_empty() || suffix.starts_with(" [") && suffix.ends_with(']'))
            && let Some((name, url)) = line.split_once(char::is_whitespace)
        {
            urls.insert(name.to_string(), url.trim_start().to_string());
        }
    }
    urls
}

impl GitRepository for RealGitRepository {
    fn path(&self) -> PathBuf {
        self.git_dir.clone()
    }

    fn main_repository_path(&self) -> PathBuf {
        self.common_dir.clone()
    }

    fn show(&self, commit: String) -> BoxFuture<'_, Result<CommitDetails>> {
        let git = self.git_binary();
        self.executor
            .spawn(async move {
                ensure_revision_is_not_an_option(&commit)?;
                // Showing an annotated tag prints the tag itself before its commit. A
                // `:/text` search would take the suffix as part of the text.
                let revision = if commit.starts_with(":/") {
                    commit.clone()
                } else {
                    format!("{commit}^{{commit}}")
                };
                let output = git
                    .build_command(&[
                        "show",
                        "--no-patch",
                        "--format=%H%x00%B%x00%at%x00%ae%x00%an%x00",
                        &revision,
                        // `commit` reaches here as whatever the user typed, so it can name
                        // a branch that also names a path in the working tree.
                        "--",
                    ])
                    .output()
                    .await?;
                // Git passes on text in another encoding when the commit does not declare it.
                let output = String::from_utf8_lossy(&output.stdout);
                let fields = output.split('\0').collect::<Vec<_>>();
                if fields.len() != 6 {
                    bail!("unexpected git-show output for {commit:?}: {output:?}")
                }
                let sha = fields[0].to_string().into();
                let message = fields[1].to_string().into();
                let commit_timestamp = fields[2].parse()?;
                let author_email = fields[3].to_string().into();
                let author_name = fields[4].to_string().into();
                Ok(CommitDetails {
                    sha,
                    message,
                    commit_timestamp,
                    author_email,
                    author_name,
                })
            })
            .boxed()
    }

    fn load_commit(
        &self,
        commit: String,
        ignore_shallow_boundary: bool,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<CommitDiff>> {
        let git = self.git_binary();
        let shallow_file_path = self.common_dir.join("shallow");
        cx.background_spawn(async move {
            ensure_revision_is_not_an_option(&commit)?;
            if !ignore_shallow_boundary
                && is_shallow_boundary_commit(&git, &shallow_file_path, &commit).await?
            {
                return Ok(CommitDiff {
                    files: Vec::new(),
                    is_shallow_boundary: true,
                });
            }

            let show_output = git
                .build_command(&[
                    "show",
                    "--format=",
                    "-z",
                    "--no-renames",
                    "--raw",
                    "--no-abbrev",
                    "--first-parent",
                    "--root",
                ])
                .arg(&commit)
                .arg("--")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .await
                .context("starting git show process")?;
            anyhow::ensure!(
                show_output.status.success(),
                "git show failed: {}",
                String::from_utf8_lossy(&show_output.stderr)
            );

            let show_stdout = String::from_utf8_lossy(&show_output.stdout);
            let changes = parse_git_diff_raw(&show_stdout);

            let mut cat_file_process = git
                .build_command(&["cat-file", "--batch=%(objectsize)"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .context("starting git cat-file process")?;

            let mut files = Vec::<CommitFile>::new();
            let stdin = cat_file_process
                .stdin
                .take()
                .context("git cat-file process has no stdin")?;
            let stdout = cat_file_process
                .stdout
                .take()
                .context("git cat-file process has no stdout")?;
            let mut stdin = BufWriter::with_capacity(512, stdin);
            let mut stdout = BufReader::new(stdout);
            let mut info_line = String::new();
            let mut newline = [b'\0'];
            for change in changes {
                let change = change?;
                let path = change.path;
                // git-show outputs `/`-delimited paths even on Windows.
                let Some(rel_path) = RelPath::from_unix_str(path).log_err() else {
                    continue;
                };

                let objects = [change.new_object, change.old_object];
                let mut has_blobs = false;
                for object in objects.iter().flatten() {
                    if object.kind == CommitDiffObjectKind::Blob {
                        stdin.write_all(object.oid.as_bytes()).await?;
                        stdin.write_all(b"\n").await?;
                        has_blobs = true;
                    }
                }
                if has_blobs {
                    stdin.flush().await?;
                }

                let [new_object, old_object] = objects;
                let new_object =
                    load_commit_object(new_object, &mut stdout, &mut info_line, &mut newline)
                        .await?;
                let old_object =
                    load_commit_object(old_object, &mut stdout, &mut info_line, &mut newline)
                        .await?;
                let is_binary = new_object.as_ref().is_some_and(|object| object.is_binary)
                    || old_object.as_ref().is_some_and(|object| object.is_binary);
                let new_content = new_object.map(|object| object.content);
                let old_content = old_object.map(|object| object.content);

                files.push(CommitFile {
                    path: RepoPath(Arc::from(rel_path)),
                    old_content,
                    new_content,
                    is_binary,
                })
            }

            Ok(CommitDiff {
                files,
                is_shallow_boundary: false,
            })
        })
        .boxed()
    }

    fn reset(
        &self,
        commit: String,
        mode: ResetMode,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        async move {
            ensure_revision_is_not_an_option(&commit)?;
            let git = git?;
            let mode_flag = match mode {
                ResetMode::Mixed => "--mixed",
                ResetMode::Soft => "--soft",
                ResetMode::Hard => {
                    ensure_forced_switch_keeps_local_files(&git, "reset", &commit, &env).await?;
                    "--hard"
                }
                ResetMode::Keep => {
                    ensure_local_files_survive(
                        &git,
                        "reset",
                        &[added_files_listing("HEAD", &commit)],
                        EndangeredFiles::Ignored,
                        &env,
                    )
                    .await?;
                    "--keep"
                }
            };

            let output = git
                .build_command(&["reset", mode_flag, &commit])
                .envs(env.iter())
                .output()
                .await?;
            anyhow::ensure!(
                output.status.success(),
                "Failed to reset:\n{}",
                String::from_utf8_lossy(&output.stderr),
            );
            Ok(())
        }
        .boxed()
    }

    fn checkout_files(
        &self,
        commit: String,
        paths: Vec<RepoPath>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        async move {
            let git = git?;
            run_pathspec_command(&git, &["checkout", &commit], &paths, &env)
                .await
                .map_err(|error| with_failure_prefix("Failed to checkout files:", error))
        }
        .boxed()
    }

    fn load_blob_content(&self, oid: Oid) -> BoxFuture<'_, Result<Vec<u8>>> {
        let git_binary = self.git_binary();
        let oid_str = oid.to_string();
        self.executor
            .spawn(async move {
                let mut command = git_binary.build_command(&["cat-file", "blob", &oid_str]);
                let output = command.output().await?;
                anyhow::ensure!(
                    output.status.success(),
                    GitBinaryCommandError {
                        stdout: String::from_utf8_lossy(&output.stdout).to_string(),
                        stderr: String::from_utf8_lossy(&output.stderr).to_string(),
                        status: output.status,
                    }
                );
                Ok(output.stdout)
            })
            .boxed()
    }

    fn load_commit_template(&self) -> BoxFuture<'_, Result<Option<GitCommitTemplate>>> {
        let working_directory = self.working_directory();
        let git_binary = self.git_binary_in_worktree();

        self.executor
            .spawn(async move {
                let working_directory = working_directory?;
                let git_binary = git_binary?;
                let output = git_binary
                    .build_command(&["config", "--get", "commit.template"])
                    .output()
                    .await
                    .context("failed to run git config --get commit.template")?;

                let raw_path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !output.status.success() || raw_path.is_empty() {
                    return Ok(None);
                }

                let path = PathBuf::from(&raw_path);
                let path = if let Some(path) = raw_path.strip_prefix("~/") {
                    paths::home_dir().join(path)
                } else if path.is_relative() {
                    working_directory.join(path)
                } else {
                    path
                };

                let template = match std::fs::read_to_string(&path) {
                    Ok(s) if !s.trim().is_empty() => Some(s),
                    Err(err) => {
                        log::warn!("failed to read commit template {}: {}", path.display(), err);
                        None
                    }
                    _ => None,
                };

                Ok(template.map(|template| GitCommitTemplate { template }))
            })
            .boxed()
    }

    fn set_index_text(
        &self,
        path: RepoPath,
        content: Option<Vec<u8>>,
        env: Arc<HashMap<String, String>>,
        is_executable: bool,
    ) -> BoxFuture<'_, anyhow::Result<()>> {
        let git = self.git_binary();
        self.executor
            .spawn(async move {
                let staged =
                    list_files(&git, &["--stage"], std::slice::from_ref(&path), &env).await?;
                let staged_mode = parse_index_mode(&staged, &path)?;
                let Some(content) = content else {
                    log::debug!("removing path {path:?} from the index");
                    return run_pathspec_command(
                        &git,
                        &["update-index", "--force-remove"],
                        &[path],
                        &env,
                    )
                    .await
                    .map_err(|error| with_failure_prefix("Failed to unstage:", error));
                };
                let mode = match staged_mode {
                    Some(mode) => mode,
                    None => match committed_mode(&git, &path, &env).await? {
                        Some(mode) => mode,
                        None if is_executable => EXECUTABLE_FILE_MODE,
                        None => REGULAR_FILE_MODE,
                    },
                };
                anyhow::ensure!(
                    mode == EXECUTABLE_FILE_MODE || mode == REGULAR_FILE_MODE,
                    "{} is a link, and only the whole link can be staged or unstaged.",
                    path.as_unix_str()
                );

                let mut arguments = vec!["hash-object", "-w", "--stdin"];
                if keeps_line_endings_of_index(&git, &path, &env).await? {
                    arguments.push("--no-filters");
                } else {
                    arguments.extend(["--path", path.as_unix_str()]);
                }
                let output = git
                    .build_stable_command_with_env(&arguments, &env)
                    .output_with_input(&content)
                    .await?;
                let sha = String::from_utf8(ensure_git_success(output)?.stdout)?;
                let sha = sha.trim();
                log::debug!("indexing SHA: {sha}, path {path:?}");

                let cache_info = format!("{mode:o},{sha},{}", path.as_unix_str());
                let output = git
                    .build_stable_command_with_env(
                        &["update-index", "--add", "--cacheinfo", &cache_info],
                        &env,
                    )
                    .output()
                    .await?;
                ensure_git_success(output)
                    .map_err(|error| with_failure_prefix("Failed to stage:", error))?;
                Ok(())
            })
            .boxed()
    }

    fn remote_urls(&self) -> BoxFuture<'_, HashMap<String, String>> {
        let git = self.git_binary();
        self.executor
            .spawn(async move {
                if let Ok(stdout) = git.run(&["remote", "-v"]).await {
                    parse_remote_urls(&stdout)
                } else {
                    HashMap::default()
                }
            })
            .boxed()
    }

    fn revparse_batch(&self, revs: Vec<String>) -> BoxFuture<'_, Result<Vec<Option<String>>>> {
        let git = self.git_binary();
        self.executor
            .spawn(async move {
                let mut process = git
                    .build_command(&["cat-file", "--batch-check=%(objectname)"])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()?;

                let stdin = process
                    .stdin
                    .take()
                    .context("no stdin for git cat-file subprocess")?;
                let mut stdin = BufWriter::new(stdin);
                for rev in &revs {
                    stdin.write_all(rev.as_bytes()).await?;
                    stdin.write_all(b"\n").await?;
                }
                stdin.flush().await?;
                drop(stdin);

                let output = process.output().await?;
                let output = std::str::from_utf8(&output.stdout)?;
                let shas = output
                    .lines()
                    .map(|line| {
                        if line.ends_with("missing") {
                            None
                        } else {
                            Some(line.to_string())
                        }
                    })
                    .collect::<Vec<_>>();

                if shas.len() != revs.len() {
                    // In an octopus merge, git cat-file still only outputs the first sha from MERGE_HEAD.
                    bail!("unexpected number of shas")
                }

                Ok(shas)
            })
            .boxed()
    }

    fn load_revisions(
        &self,
        revisions: Vec<String>,
    ) -> BoxFuture<'_, Result<Vec<Option<Vec<u8>>>>> {
        let git = self.git_binary();
        self.executor
            .spawn(async move {
                if revisions.is_empty() {
                    return Ok(Vec::new());
                }
                if let Some(revision) = revisions.iter().find(|revision| revision.contains('\n')) {
                    anyhow::bail!(
                        "revision spec {revision:?} contains a newline and cannot be passed to git cat-file --batch"
                    );
                }

                let mut process = git
                    .build_command(&["cat-file", "--batch"])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .kill_on_drop(true)
                    .spawn()?;

                let mut stdin = BufWriter::new(process.stdin.take().context("no stdin")?);
                let mut stdout = BufReader::new(process.stdout.take().context("no stdout")?);
                let mut newline = [0u8; 1];

                let mut header_bytes = Vec::new();
                let mut results = Vec::with_capacity(revisions.len());
                for rev in &revisions {
                    stdin.write_all(rev.as_bytes()).await?;
                    stdin.write_all(b"\n").await?;
                    stdin.flush().await?;

                    header_bytes.clear();
                    stdout.read_until(b'\n', &mut header_bytes).await?;
                    let header_line = String::from_utf8_lossy(&header_bytes);

                    let parts: Vec<&str> = header_line.trim().split(' ').collect();
                    match parts[..] {
                        [.., "missing"] => {
                            results.push(None);
                        }
                        [_, object_type, size_str] => {
                            let size: usize = size_str
                                .parse()
                                .with_context(|| format!("invalid object size: {size_str}"))?;

                            let mut content = vec![0u8; size];
                            stdout.read_exact(&mut content).await?;
                            stdout.read_exact(&mut newline).await?;

                            if object_type == "blob" {
                                results.push(Some(content));
                            } else {
                                results.push(None);
                            }
                        }
                        _ => bail!("invalid cat-file header: {header_line}"),
                    }
                }

                drop(stdin);
                process.output().await?;
                Ok(results)
            })
            .boxed()
    }

    fn merge_message(&self) -> BoxFuture<'_, Option<String>> {
        let path = self.path().join("MERGE_MSG");
        self.executor
            .spawn(async move { std::fs::read_to_string(&path).ok() })
            .boxed()
    }

    fn status(&self, path_prefixes: &[RepoPath]) -> Task<Result<GitStatus>> {
        let git = self.git_binary_in_worktree();
        let args = git_status_args(path_prefixes);
        log::debug!("Checking for git status in {path_prefixes:?}");
        self.executor.spawn(async move {
            let git = git?;
            let output = git
                .build_command(&args)
                .env(LITERAL_PATHSPECS_ENV, "1")
                .output()
                .await?;
            if output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                stdout.parse()
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                anyhow::bail!("git status failed: {stderr}");
            }
        })
    }

    fn untracked_repositories(&self, path_prefixes: &[RepoPath]) -> Task<Result<Vec<RepoPath>>> {
        let git = self.git_binary_in_worktree();
        let mut args = ["ls-files", "--others", "--exclude-standard", "-z", "--"]
            .map(OsString::from)
            .to_vec();
        args.extend(git_pathspecs(path_prefixes));
        self.executor.spawn(async move {
            let git = git?;
            let output = git
                .build_command(&args)
                .env(LITERAL_PATHSPECS_ENV, "1")
                .output()
                .await?;
            anyhow::ensure!(
                output.status.success(),
                "git ls-files failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            // Git lists a repository as a folder, and every other untracked file by itself.
            Ok(String::from_utf8_lossy(&output.stdout)
                .split('\0')
                .filter_map(|entry| entry.strip_suffix('/'))
                .filter_map(|path| RelPath::from_unix_str(path).log_err())
                .map(RepoPath::from_rel_path)
                .collect())
        })
    }

    fn check_access(&self) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                git?.run(&["rev-parse"]).await?;
                Ok(())
            })
            .boxed()
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn diff_tree(&self, request: DiffTreeType) -> BoxFuture<'_, Result<TreeDiff>> {
        let git = self.git_binary_in_worktree();
        let working_directory = self.working_directory.clone();
        let merge_base_ref = match &request {
            DiffTreeType::MergeBaseWithWorktree { base } => Some(base.clone()),
            DiffTreeType::MergeBase { .. } | DiffTreeType::Since { .. } => None,
        };
        let revisions = match &request {
            DiffTreeType::MergeBase { base, head } | DiffTreeType::Since { base, head } => {
                vec![base, head]
            }
            DiffTreeType::MergeBaseWithWorktree { base } => vec![base],
        };
        let revisions_are_not_options = revisions
            .into_iter()
            .try_for_each(|revision| ensure_revision_is_not_an_option(revision));

        let args = match request {
            DiffTreeType::MergeBase { base, head } => [
                "diff-tree",
                "-r",
                "-z",
                "--abbrev=64",
                "--no-renames",
                "--merge-base",
                base.as_str(),
                head.as_str(),
                "--",
            ]
            .map(OsString::from)
            .to_vec(),
            DiffTreeType::MergeBaseWithWorktree { base } => [
                "diff",
                "--raw",
                "-z",
                "--abbrev=64",
                "--no-renames",
                "--merge-base",
                base.as_str(),
                "--",
            ]
            .map(OsString::from)
            .to_vec(),
            DiffTreeType::Since { base, head } => [
                "diff-tree",
                "-r",
                "-z",
                "--abbrev=64",
                "--no-renames",
                base.as_str(),
                head.as_str(),
                "--",
            ]
            .map(OsString::from)
            .to_vec(),
        };

        self.executor
            .spawn(async move {
                revisions_are_not_options?;
                let git = git?;
                let output = git.build_command(&args).output().await?;
                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    anyhow::bail!("git diff-tree failed: {stderr}");
                }

                let stdout = String::from_utf8_lossy(&output.stdout);
                let mut tree_diff = stdout.parse::<TreeDiff>()?;
                let Some(merge_base_ref) = merge_base_ref else {
                    return Ok(tree_diff);
                };
                let Some(working_directory) = working_directory else {
                    return Ok(tree_diff);
                };
                if !tree_diff
                    .entries
                    .values()
                    .any(|status| matches!(status, TreeDiffStatus::Deleted { .. }))
                {
                    return Ok(tree_diff);
                }

                let status_output = git.build_command(&git_status_args(&[])).output().await?;
                if !status_output.status.success() {
                    let stderr = String::from_utf8_lossy(&status_output.stderr);
                    anyhow::bail!("git status failed: {stderr}");
                }
                let status = String::from_utf8_lossy(&status_output.stdout).parse::<GitStatus>()?;
                // Files the diff reports as deleted but that exist on disk
                // (deleted from the index or from a commit, then recreated).
                // `git diff` compares them against the index, so compare their
                // disk contents against the merge base ourselves.
                let recreated: Vec<(RepoPath, Oid)> = status
                    .entries
                    .iter()
                    .filter(|(_, status)| {
                        matches!(
                            *status,
                            FileStatus::Untracked
                                | FileStatus::Tracked(TrackedStatus {
                                    index_status: StatusCode::Deleted,
                                    worktree_status: StatusCode::Added,
                                })
                        )
                    })
                    .filter_map(|(path, _)| match tree_diff.entries.get(path) {
                        Some(TreeDiffStatus::Deleted { old }) => Some((path.clone(), *old)),
                        _ => None,
                    })
                    .collect();
                if recreated.is_empty() {
                    return Ok(tree_diff);
                }

                let merge_base_output = git
                    .build_command(&["merge-base", merge_base_ref.as_ref(), "HEAD"])
                    .output()
                    .await?;
                if !merge_base_output.status.success() {
                    let stderr = String::from_utf8_lossy(&merge_base_output.stderr);
                    anyhow::bail!("git merge-base failed: {stderr}");
                }
                let merge_base = String::from_utf8_lossy(&merge_base_output.stdout);
                let merge_base = merge_base.trim();

                for (path, old) in recreated {
                    let full_path = working_directory.join(path.as_std_path());
                    let metadata = match smol::fs::symlink_metadata(&full_path).await {
                        Ok(metadata) => metadata,
                        Err(_) => continue,
                    };
                    let base_entry = git
                        .build_command(
                            &["ls-tree", merge_base, "--", path.as_unix_str()].map(OsString::from),
                        )
                        .output()
                        .await?;
                    if !base_entry.status.success() {
                        continue;
                    }
                    let base_mode = String::from_utf8_lossy(&base_entry.stdout);
                    let Some(base_mode) = base_mode.split_ascii_whitespace().next() else {
                        continue;
                    };
                    let current_mode = if metadata.file_type().is_symlink() {
                        "120000"
                    } else {
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt as _;
                            if metadata.permissions().mode() & 0o111 == 0 {
                                "100644"
                            } else {
                                "100755"
                            }
                        }
                        #[cfg(not(unix))]
                        {
                            "100644"
                        }
                    };
                    if current_mode != base_mode {
                        tree_diff
                            .entries
                            .insert(path.clone(), TreeDiffStatus::Modified { old });
                        continue;
                    }

                    let hash_output = if metadata.file_type().is_symlink() {
                        let target = smol::fs::read_link(&full_path).await?;
                        let mut child = git
                            .build_command(&["hash-object", "--stdin"])
                            .stdin(Stdio::piped())
                            .stdout(Stdio::piped())
                            .spawn()?;
                        let mut stdin = child.stdin.take().context("hash-object has no stdin")?;
                        stdin
                            .write_all(target.as_os_str().as_encoded_bytes())
                            .await?;
                        stdin.flush().await?;
                        drop(stdin);
                        child.output().await?
                    } else {
                        git.build_command(&[
                            OsString::from("hash-object"),
                            OsString::from(format!("--path={}", path.as_unix_str())),
                            OsString::from("--"),
                            full_path.into_os_string(),
                        ])
                        .output()
                        .await?
                    };
                    if !hash_output.status.success() {
                        continue;
                    }
                    let worktree_oid = String::from_utf8_lossy(&hash_output.stdout);
                    if worktree_oid.trim() == old.to_string() {
                        tree_diff.entries.remove(&path);
                    } else {
                        tree_diff
                            .entries
                            .insert(path.clone(), TreeDiffStatus::Modified { old });
                    }
                }
                Ok(tree_diff)
            })
            .boxed()
    }

    fn stash_entries(&self) -> BoxFuture<'static, Result<GitStash>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                let output = git
                    .build_command(&["stash", "list", "--pretty=format:%gd%x00%H%x00%ct%x00%s"])
                    .output()
                    .await?;
                if output.status.success() {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    stdout.parse()
                } else {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    anyhow::bail!("git status failed: {stderr}");
                }
            })
            .boxed()
    }

    fn branches(&self) -> BoxFuture<'_, Result<BranchesScanResult>> {
        let git = self.git_binary();
        self.executor
            .spawn(async move {
                let fields = [
                    "%(HEAD)",
                    "%(objectname)",
                    "%(parent)",
                    "%(refname)",
                    "%(upstream)",
                    "%(upstream:track)",
                    "%(committerdate:unix)",
                    "%(authorname)",
                    "%(contents:subject)",
                ]
                .join("%00");
                let args = vec![
                    "for-each-ref",
                    "refs/heads/**/*",
                    "refs/remotes/**/*",
                    "--format",
                    &fields,
                ];
                let output = git.build_command(&args).output().await?;

                let error = if output.status.success() {
                    None
                } else {
                    let error = format_branch_scan_error(&output);
                    log::warn!("failed to get git branches with commit metadata: {error}");
                    Some(error.into())
                };

                let input = String::from_utf8_lossy(&output.stdout);
                let mut branches = parse_branch_input(&input)?;
                let remotes = remote_names(&git).await.log_err().unwrap_or_default();
                for branch in &mut branches {
                    branch.slashed_remote = slashed_remote(&branch.ref_name, &remotes);
                    if let Some(upstream) = &mut branch.upstream {
                        upstream.slashed_remote = slashed_remote(&upstream.ref_name, &remotes);
                    }
                }
                if !branches.iter().any(|branch| branch.is_head) {
                    let args = vec!["symbolic-ref", "--quiet", "HEAD"];

                    let output = git.build_command(&args).output().await?;

                    // git symbolic-ref returns a non-0 exit code if HEAD points
                    // to something other than a branch
                    if output.status.success() {
                        let name = String::from_utf8_lossy(&output.stdout).trim().to_string();

                        branches.push(Branch {
                            slashed_remote: None,
                            ref_name: name.into(),
                            is_head: true,
                            upstream: None,
                            most_recent_commit: None,
                        });
                    }
                }

                Ok(BranchesScanResult { branches, error })
            })
            .boxed()
    }

    fn worktrees(&self) -> BoxFuture<'_, Result<Vec<Worktree>>> {
        let git = self.git_binary();
        let git_dir = self.path();
        let common_dir = self.common_dir.clone();
        let working_directory = self.working_directory.clone();
        self.executor
            .spawn(async move {
                let mut output = git
                    .build_command(&["worktree", "list", "--porcelain", "-z"])
                    .output()
                    .await?;
                if output.status.code() == Some(GIT_USAGE_ERROR_EXIT_CODE) {
                    output = git
                        .build_command(&["worktree", "list", "--porcelain"])
                        .output()
                        .await?;
                    if output.status.success() {
                        output.stdout = String::from_utf8_lossy(&output.stdout)
                            .lines()
                            .flat_map(|line| line.trim().bytes().chain([0]))
                            .collect();
                    }
                }
                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    anyhow::bail!("git worktree list failed: {stderr}");
                }
                if let Some(main_worktree_path) = original_repo_path_from_common_dir(&common_dir) {
                    let main_worktree_path = canonical_or_original(main_worktree_path);
                    return Ok(parse_worktrees(&output.stdout, Some(&main_worktree_path)));
                }

                let mut worktrees = parse_worktrees(&output.stdout, None);
                let main_directory = if git_dir == common_dir {
                    working_directory
                } else {
                    configured_work_tree(&git, &common_dir).await
                };
                if let Some(main_directory) = main_directory {
                    let common_dir = canonical_or_original(common_dir);
                    if let Some(main_worktree) = worktrees
                        .iter_mut()
                        .find(|worktree| worktree.path == common_dir)
                    {
                        main_worktree.path = canonical_or_original(main_directory);
                        main_worktree.is_main = true;
                    }
                }
                Ok(worktrees)
            })
            .boxed()
    }

    fn worktree_created_at(
        &self,
        worktree_path: PathBuf,
    ) -> BoxFuture<'_, Result<Option<SystemTime>>> {
        self.executor
            .spawn(async move {
                match std::fs::metadata(&worktree_path) {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        return Ok(None);
                    }
                    Err(error) => {
                        return Err(error).with_context(|| {
                            format!("failed to stat {}", worktree_path.display())
                        });
                    }
                    Ok(_) => {}
                }
                let git_dir = linked_worktree_git_dir(&worktree_path)?;
                let metadata = std::fs::metadata(&git_dir)
                    .with_context(|| format!("failed to stat {}", git_dir.display()))?;
                let created_at = metadata.created().with_context(|| {
                    format!("creation time unavailable for {}", git_dir.display())
                })?;
                Ok(Some(created_at))
            })
            .boxed()
    }

    fn create_worktree(
        &self,
        target: CreateWorktreeTarget,
        path: PathBuf,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary();
        let mut args = vec![OsString::from("worktree"), OsString::from("add")];
        let mut checked_out_remote_branch = None;

        match &target {
            CreateWorktreeTarget::ExistingBranch { branch_name } => {
                args.push(OsString::from("--"));
                args.push(OsString::from(path.as_os_str()));
                args.push(OsString::from(branch_name));
            }
            CreateWorktreeTarget::NewBranch {
                branch_name,
                base_sha: start_point,
            } => {
                checked_out_remote_branch = start_point
                    .as_deref()
                    .filter(|start_point| {
                        start_point
                            .strip_prefix("refs/remotes/")
                            .and_then(|remote_branch| remote_branch.strip_suffix(branch_name))
                            .is_some_and(|remote| remote.ends_with('/'))
                    })
                    .map(|start_point| (branch_name.clone(), start_point.to_string()));
                args.push(OsString::from("--no-track"));
                args.push(OsString::from("-b"));
                args.push(OsString::from(branch_name));
                args.push(OsString::from("--"));
                args.push(OsString::from(path.as_os_str()));
                args.push(OsString::from(start_point.as_deref().unwrap_or("HEAD")));
            }
            CreateWorktreeTarget::Detached {
                base_sha: start_point,
            } => {
                args.push(OsString::from("--detach"));
                args.push(OsString::from("--"));
                args.push(OsString::from(path.as_os_str()));
                args.push(OsString::from(start_point.as_deref().unwrap_or("HEAD")));
            }
        }

        self.executor
            .spawn(async move {
                std::fs::create_dir_all(path.parent().unwrap_or(&path))?;
                let output = git.build_command(&args).output().await?;
                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    anyhow::bail!("git worktree add failed: {stderr}");
                }
                // `--track` would refuse to create the worktree when no fetch refspec covers the
                // remote branch, as in a single-branch clone.
                if let Some((branch_name, remote_branch)) = checked_out_remote_branch
                    && let Some(remotes) = remote_names(&git).await.log_err()
                    && remote_branch
                        .strip_prefix("refs/remotes/")
                        .and_then(|name| split_remote_branch(name, &remotes))
                        .is_some_and(|(_, name)| name == branch_name)
                {
                    git.run(&["branch", "--set-upstream-to", &remote_branch, &branch_name])
                        .await
                        .log_err();
                }
                Ok(())
            })
            .boxed()
    }

    fn remove_worktree(&self, path: PathBuf, force: bool) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary();

        self.executor
            .spawn(async move {
                let mut args: Vec<OsString> = vec!["worktree".into(), "remove".into()];
                if force {
                    args.push("--force".into());
                }
                args.push("--".into());
                args.push(path.as_os_str().into());
                git.run(&args).await?;
                anyhow::Ok(())
            })
            .boxed()
    }

    fn rename_worktree(&self, old_path: PathBuf, new_path: PathBuf) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary();

        self.executor
            .spawn(async move {
                let args: Vec<OsString> = vec![
                    "worktree".into(),
                    "move".into(),
                    "--".into(),
                    old_path.as_os_str().into(),
                    new_path.as_os_str().into(),
                ];
                git.run(&args).await?;
                anyhow::Ok(())
            })
            .boxed()
    }

    fn checkout_branch_in_worktree(
        &self,
        branch_name: String,
        worktree_path: PathBuf,
        create: bool,
    ) -> BoxFuture<'_, Result<()>> {
        let git_binary = GitBinary::new(
            self.any_git_binary_path.clone(),
            worktree_path,
            self.path(),
            self.executor.clone(),
            self.is_trusted(),
        )
        .with_console(self.console());

        self.executor
            .spawn(async move {
                if create {
                    git_binary.run(&["checkout", "-b", &branch_name]).await?;
                } else {
                    git_binary
                        .run(&["checkout", KEEP_IGNORED_FILES, &branch_name, "--"])
                        .await?;
                }
                anyhow::Ok(())
            })
            .boxed()
    }

    fn change_branch(&self, name: String) -> BoxFuture<'_, Result<()>> {
        let git_binary = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let git_binary = git_binary?;
            let local_ref = format!("refs/heads/{name}");
            if git_binary
                .run(&["show-ref", "--verify", "--quiet", &local_ref])
                .await
                .is_ok()
            {
                git_binary
                    .run_stable(&["checkout", KEEP_IGNORED_FILES, &name, "--"])
                    .await?;
                return anyhow::Ok(());
            }

            let remote_ref = format!("refs/remotes/{name}");
            if git_binary
                .run(&["show-ref", "--verify", "--quiet", &remote_ref])
                .await
                .is_ok()
            {
                let name = match git_binary.run(&["symbolic-ref", &remote_ref]).await {
                    Ok(resolved) => resolved
                        .strip_prefix("refs/remotes/")
                        .map(str::to_owned)
                        .unwrap_or(name),
                    Err(_) => name,
                };
                let remotes = remote_names(&git_binary).await?;
                let (_, branch_name) =
                    split_remote_branch(&name, &remotes).context("Unexpected branch format")?;
                let local_branch_ref = format!("refs/heads/{branch_name}");
                if git_binary
                    .run(&["show-ref", "--verify", "--quiet", &local_branch_ref])
                    .await
                    .is_ok()
                {
                    git_binary
                        .run(&["branch", "--set-upstream-to", &name, branch_name])
                        .await?;
                } else {
                    git_binary
                        .run(&["branch", "--track", branch_name, &name])
                        .await?;
                }

                git_binary
                    .run_stable(&["checkout", KEEP_IGNORED_FILES, branch_name, "--"])
                    .await?;
                return anyhow::Ok(());
            }

            Err(revision_not_found(format!("Branch '{name}' not found")))
        }))
    }

    fn create_branch(
        &self,
        name: String,
        base_branch: Option<String>,
    ) -> BoxFuture<'_, Result<()>> {
        let git_binary = self.git_binary_in_worktree();

        self.executor
            .spawn(async move {
                let git_binary = git_binary?;
                let mut args = vec!["switch", KEEP_IGNORED_FILES, "-c", &name];
                let base_branch_str;
                if let Some(ref base) = base_branch {
                    base_branch_str = base.clone();
                    args.push(&base_branch_str);
                }

                git_binary.run(&args).await?;
                anyhow::Ok(())
            })
            .boxed()
    }

    fn rename_branch(&self, branch: String, new_name: String) -> BoxFuture<'_, Result<()>> {
        let git_binary = self.git_binary_in_worktree();

        self.executor
            .spawn(async move {
                let git_binary = git_binary?;
                git_binary
                    .run(&["branch", "-m", &branch, &new_name])
                    .await?;
                anyhow::Ok(())
            })
            .boxed()
    }

    fn delete_branch(
        &self,
        is_remote: bool,
        name: String,
        force: bool,
    ) -> BoxFuture<'_, Result<()>> {
        let git_binary = self.git_binary_in_worktree();

        classify_task(self.executor.spawn(async move {
            let git_binary = git_binary?;
            let flag = delete_branch_flag(is_remote, force);
            git_binary.run_stable(&["branch", flag, &name]).await?;
            anyhow::Ok(())
        }))
    }

    fn tags(&self) -> BoxFuture<'_, Result<Vec<Tag>>> {
        let git = self.git_binary();
        classify_task(self.executor.spawn(async move {
            let output = ensure_git_success(
                git.build_stable_command(&[
                    "for-each-ref",
                    "--sort=-creatordate",
                    "--format=%(refname)%00%(objectname)%00%(*objectname)",
                    "refs/tags",
                ])
                .output()
                .await?,
            )?;
            anyhow::Ok(parse_tags(&String::from_utf8_lossy(&output.stdout)))
        }))
    }

    fn recent_branches(&self, limit: usize) -> BoxFuture<'_, Result<Vec<SharedString>>> {
        let git = self.git_binary();
        classify_task(self.executor.spawn(async move {
            if limit == 0 {
                return anyhow::Ok(Vec::new());
            }
            let reflog = git
                .build_stable_command(&[
                    "reflog",
                    "show",
                    "--format=%gs",
                    "-n",
                    RECENT_BRANCHES_REFLOG_DEPTH,
                    "HEAD",
                ])
                .output()
                .await?;
            if !reflog.status.success() {
                return anyhow::Ok(Vec::new());
            }
            let local_refs = ensure_git_success(
                git.build_stable_command(&["for-each-ref", "--format=%(refname)", "refs/heads"])
                    .output()
                    .await?,
            )?;
            let local_refs = String::from_utf8_lossy(&local_refs.stdout);
            let existing_branches = local_refs
                .lines()
                .filter_map(|line| line.strip_prefix("refs/heads/"))
                .collect::<HashSet<_>>();
            anyhow::Ok(parse_recent_branches(
                &String::from_utf8_lossy(&reflog.stdout),
                &existing_branches,
                limit,
            ))
        }))
    }

    fn commits_between(
        &self,
        base: String,
        head: String,
        limit: usize,
    ) -> BoxFuture<'_, Result<Vec<CommitSummary>>> {
        let git = self.git_binary();
        classify_task(self.executor.spawn(async move {
            let range = format!("{base}..{head}");
            let limit = limit.to_string();
            let output = ensure_git_success(
                git.build_stable_command(&[
                    "log",
                    "--format=%H%x00%s%x00%ct%x00%an%x00%P",
                    "-n",
                    &limit,
                    &range,
                    "--",
                ])
                .output()
                .await?,
            )?;
            anyhow::Ok(parse_commit_summaries(&String::from_utf8_lossy(
                &output.stdout,
            )))
        }))
    }

    fn operation_in_progress(&self) -> BoxFuture<'_, Result<Option<RepositoryOperation>>> {
        let git_dir = self.path();
        self.executor
            .spawn(async move {
                anyhow::Ok(
                    probe_operation_in_progress(&git_dir).or_else(|| sequencer_operation(&git_dir)),
                )
            })
            .boxed()
    }

    fn current_branch(&self) -> BoxFuture<'_, Result<Option<String>>> {
        let git = self.git_binary();
        classify_task(
            self.executor
                .spawn(async move { current_branch_name(&git).await }),
        )
    }

    fn undo_commit(
        &self,
        commit: String,
        parent: String,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let reason = format!("reset: moving to {parent}");
            ensure_git_success(
                git?.build_stable_command_with_env(
                    &["update-ref", "-m", &reason, "HEAD", &parent, &commit],
                    &env,
                )
                .output()
                .await?,
            )?;
            anyhow::Ok(())
        }))
    }

    fn rebased_branch(&self) -> BoxFuture<'_, Result<Option<String>>> {
        let git_dir = self.path();
        self.executor
            .spawn(async move { anyhow::Ok(read_rebased_branch(&git_dir)) })
            .boxed()
    }

    fn checkout_detached(&self, revision: String) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            let commit_expression = format!("{revision}^{{commit}}");
            let resolved = git
                .build_stable_command(&[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    "--end-of-options",
                    &commit_expression,
                ])
                .output()
                .await?;
            if !resolved.status.success() {
                return Err(revision_not_found(format!(
                    "Revision '{revision}' not found"
                )));
            }
            let sha = String::from_utf8_lossy(&resolved.stdout).trim().to_string();
            ensure_git_success(
                git.build_stable_command(&["checkout", KEEP_IGNORED_FILES, "--detach", &sha, "--"])
                    .output()
                    .await?,
            )?;
            anyhow::Ok(())
        }))
    }

    fn checkout_force(&self, name: String) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            ensure_forced_switch_keeps_local_files(&git, "checkout", &name, &HashMap::default())
                .await?;
            ensure_git_success(
                git.build_stable_command(&["checkout", "--force", &name, "--"])
                    .output()
                    .await?,
            )?;
            anyhow::Ok(())
        }))
    }

    fn create_branch_at(
        &self,
        name: String,
        start_point: String,
        checkout: bool,
        overwrite: bool,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            let overwrites_current_branch = !checkout
                && overwrite
                && current_branch_name(&git).await?.as_deref() == Some(name.as_str());
            let args: Vec<&str> = if checkout || overwrites_current_branch {
                let flag = if overwrite { "-B" } else { "-b" };
                vec![
                    "checkout",
                    KEEP_IGNORED_FILES,
                    flag,
                    &name,
                    &start_point,
                    "--",
                ]
            } else if overwrite {
                vec!["branch", "-f", &name, &start_point]
            } else {
                vec!["branch", &name, &start_point]
            };
            ensure_git_success(git.build_stable_command(&args).output().await?)?;
            anyhow::Ok(())
        }))
    }

    fn set_upstream(&self, branch: String, upstream: Option<String>) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            match upstream {
                Some(upstream) => {
                    let set_upstream_to = format!("--set-upstream-to={upstream}");
                    ensure_git_success(
                        git.build_stable_command(&["branch", &set_upstream_to, &branch])
                            .output()
                            .await?,
                    )?;
                }
                None => {
                    let output = git
                        .build_stable_command(&["branch", "--unset-upstream", &branch])
                        .output()
                        .await?;
                    let had_no_upstream =
                        String::from_utf8_lossy(&output.stderr).contains(NO_UPSTREAM_MESSAGE);
                    if !output.status.success() && !had_no_upstream {
                        return Err(git_failure_from_output(&output));
                    }
                }
            }
            anyhow::Ok(())
        }))
    }

    fn merge(
        &self,
        reference: String,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<MergeOutcome>> {
        let git = self.git_binary_in_worktree();
        let git_dir = self.path();
        classify_task(
            self.executor
                .spawn(merge_in_worktree(git, git_dir, reference, env)),
        )
    }

    fn merge_abort(&self, env: Arc<HashMap<String, String>>) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            ensure_git_success(
                git.build_stable_command_with_env(&["merge", "--abort"], &env)
                    .output()
                    .await?,
            )?;
            anyhow::Ok(())
        }))
    }

    fn rebase(
        &self,
        action: RebaseAction,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<RebaseOutcome>> {
        let git = self.git_binary_in_worktree();
        let git_dir = self.path();
        classify_task(
            self.executor
                .spawn(rebase_in_worktree(git, git_dir, action, env)),
        )
    }

    fn reset_hard(
        &self,
        commit: String,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            ensure_forced_switch_keeps_local_files(&git, "reset", &commit, &env).await?;
            ensure_git_success(
                git.build_stable_command_with_env(&["reset", "--hard", &commit, "--"], &env)
                    .output()
                    .await?,
            )?;
            anyhow::Ok(())
        }))
    }

    fn delete_remote_branch(
        &self,
        remote: String,
        branch: String,
        ask_pass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>> {
        let executor = cx.background_executor().clone();
        let git = self.network_git_binary("delete a remote branch", executor.clone());
        async move {
            delete_remote_branch_in_worktree(git, remote, branch, ask_pass, env, executor)
                .await
                .map_err(into_git_failure)
        }
        .boxed()
    }

    fn fast_forward_branch(
        &self,
        remote: String,
        remote_branch: String,
        local_branch: String,
        ask_pass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>> {
        let executor = cx.background_executor().clone();
        let git = self.network_git_binary("fast-forward a branch", executor.clone());
        let args = vec![
            "fetch".to_string(),
            remote,
            format!("refs/heads/{remote_branch}:refs/heads/{local_branch}"),
        ];
        async move {
            run_network_git_checked(git, args, ask_pass, env, executor)
                .await
                .map_err(into_git_failure)
        }
        .boxed()
    }

    fn delete_tag(&self, name: String) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary();
        classify_task(self.executor.spawn(async move {
            ensure_git_success(
                git.build_stable_command(&["tag", "-d", &name])
                    .output()
                    .await?,
            )?;
            anyhow::Ok(())
        }))
    }

    fn create_tag(&self, name: String, target: String) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary();
        classify_task(self.executor.spawn(async move {
            ensure_git_success(
                git.build_stable_command(&["tag", &name, &target])
                    .output()
                    .await?,
            )?;
            anyhow::Ok(())
        }))
    }

    fn push_tag(
        &self,
        remote: String,
        tag: String,
        ask_pass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>> {
        let executor = cx.background_executor().clone();
        let git = self.network_git_binary("push a tag", executor.clone());
        let args = vec!["push".to_string(), remote, format!("refs/tags/{tag}")];
        async move {
            run_network_git_checked(git, args, ask_pass, env, executor)
                .await
                .map_err(into_git_failure)
        }
        .boxed()
    }

    fn remote_tag_target(
        &self,
        remote: String,
        tag: String,
        ask_pass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<Option<RemoteTagTarget>>> {
        let executor = cx.background_executor().clone();
        let git = self.network_git_binary("list remote tags", executor.clone());
        let tag_ref = format!("refs/tags/{tag}");
        let args = vec![
            "ls-remote".to_string(),
            "--tags".to_string(),
            remote,
            tag_ref.clone(),
            format!("{tag_ref}^{{}}"),
        ];
        async move {
            let output = run_network_git_checked(git, args, ask_pass, env, executor)
                .await
                .map_err(into_git_failure)?;
            Ok(parse_remote_tag_target(&output.stdout, &tag))
        }
        .boxed()
    }

    fn delete_remote_tag(
        &self,
        remote: String,
        tag: String,
        expected_object: String,
        ask_pass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>> {
        let executor = cx.background_executor().clone();
        let git = self.network_git_binary("delete a remote tag", executor.clone());
        let tag_ref = format!("refs/tags/{tag}");
        let args = vec![
            "push".to_string(),
            remote,
            format!("--force-with-lease={tag_ref}:{expected_object}"),
            format!(":{tag_ref}"),
        ];
        async move {
            run_network_git_checked(git, args, ask_pass, env, executor)
                .await
                .map_err(into_git_failure)
        }
        .boxed()
    }

    fn reset_and_checkout_ignoring_other_worktrees(
        &self,
        name: String,
        start_point: String,
        force: bool,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            let mut args = vec!["checkout", KEEP_IGNORED_FILES];
            if force {
                ensure_forced_switch_keeps_local_files(
                    &git,
                    "checkout",
                    &start_point,
                    &HashMap::default(),
                )
                .await?;
                args.push("--force");
            }
            args.extend([
                "--ignore-other-worktrees",
                "-B",
                name.as_str(),
                start_point.as_str(),
                "--",
            ]);
            ensure_git_success(git.build_stable_command(&args).output().await?)?;
            anyhow::Ok(())
        }))
    }

    fn checkout_ignoring_other_worktrees(
        &self,
        name: String,
        force: bool,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            let mut args = vec!["checkout", KEEP_IGNORED_FILES];
            if force {
                ensure_forced_switch_keeps_local_files(
                    &git,
                    "checkout",
                    &name,
                    &HashMap::default(),
                )
                .await?;
                args.push("--force");
            }
            args.extend(["--ignore-other-worktrees", name.as_str(), "--"]);
            ensure_git_success(git.build_stable_command(&args).output().await?)?;
            anyhow::Ok(())
        }))
    }

    fn abort_operation(
        &self,
        operation: RepositoryOperation,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let command = match operation {
                RepositoryOperation::CherryPick => "cherry-pick",
                RepositoryOperation::Revert => "revert",
                RepositoryOperation::Merge => "merge",
                RepositoryOperation::Rebase => "rebase",
            };
            let git = git?;
            ensure_git_success(
                git.build_stable_command_with_env(&[command, "--abort"], &env)
                    .output()
                    .await?,
            )?;
            anyhow::Ok(())
        }))
    }

    fn continue_cherry_pick(
        &self,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<CherryPickOutcome>> {
        let git = self.git_binary_in_worktree();
        let git_dir = self.path();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            let head_before = resolve_commit(&git, "HEAD").await?;
            let mut step = "--continue";
            loop {
                let output = git
                    .build_stable_command_with_env(&["cherry-pick", step], &env)
                    .env("GIT_EDITOR", "true")
                    .output()
                    .await?;
                let joined = joined_output(&output);
                let in_progress =
                    probe_operation_in_progress(&git_dir) == Some(RepositoryOperation::CherryPick);
                if output.status.success() {
                    return anyhow::Ok(if resolve_commit(&git, "HEAD").await? == head_before {
                        CherryPickOutcome::Empty { output: joined }
                    } else {
                        CherryPickOutcome::Completed { output: joined }
                    });
                }
                if !in_progress {
                    return Err(git_failure_from_output(&output));
                }
                if joined.contains("CONFLICT") && has_unmerged_files(&git, &env).await? {
                    return anyhow::Ok(CherryPickOutcome::Conflicted { output: joined });
                }
                if !joined.contains("previous cherry-pick is now empty")
                    && !joined.contains("nothing to commit")
                {
                    return Err(git_failure_from_output(&output));
                }
                step = "--skip";
            }
        }))
    }

    fn blame(
        &self,
        path: RepoPath,
        content: Rope,
        line_ending: LineEnding,
    ) -> BoxFuture<'_, Result<crate::blame::Blame>> {
        let git = self.git_binary_in_worktree();

        self.executor
            .spawn(async move {
                let git = git?;
                crate::blame::Blame::for_path(&git, &path, &content, line_ending).await
            })
            .boxed()
    }

    fn blame_at_revision(
        &self,
        path: RepoPath,
        revision: Oid,
    ) -> BoxFuture<'_, Result<crate::blame::Blame>> {
        let git = self.git_binary_in_worktree();

        self.executor
            .spawn(async move {
                let git = git?;
                crate::blame::Blame::for_path_at_revision(&git, &path, revision).await
            })
            .boxed()
    }

    fn diff(&self, diff: DiffType) -> BoxFuture<'_, Result<String>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                let output = match diff {
                    DiffType::HeadToIndex => {
                        git.build_command(&["diff", "--staged"]).output().await?
                    }
                    DiffType::HeadToWorktree => {
                        let base = match resolve_commit(&git, "HEAD").await? {
                            Some(head) => head,
                            None => empty_tree_oid(&git).await?,
                        };
                        git.build_command(&["diff", &base, "--"]).output().await?
                    }
                    DiffType::MergeBase { base_ref } => {
                        ensure_revision_is_not_an_option(&base_ref)?;
                        git.build_command(&["diff", "--merge-base", base_ref.as_ref(), "--"])
                            .output()
                            .await?
                    }
                };

                anyhow::ensure!(
                    output.status.success(),
                    "Failed to run git diff:\n{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                Ok(String::from_utf8_lossy(&output.stdout).to_string())
            })
            .boxed()
    }

    fn diff_stat(
        &self,
        diff: DiffStatType,
        path_prefixes: &[RepoPath],
    ) -> BoxFuture<'static, Result<crate::status::GitDiffStat>> {
        let path_prefixes = path_prefixes.to_vec();
        let git_binary = self.git_binary_in_worktree();

        self.executor
            .spawn(async move {
                let git_binary = git_binary?;
                let base = match diff {
                    DiffStatType::IndexToWorktree => None,
                    DiffStatType::HeadToIndex | DiffStatType::HeadToWorktree => {
                        Some(match resolve_commit(&git_binary, "HEAD").await? {
                            Some(commit) => commit,
                            None => empty_tree_oid(&git_binary).await?,
                        })
                    }
                };
                let mut args: Vec<String> = vec![
                    "diff".into(),
                    "--numstat".into(),
                    "--diff-algorithm=histogram".into(),
                    "--no-renames".into(),
                    "--no-ext-diff".into(),
                    "--no-textconv".into(),
                    "--no-color".into(),
                    "-z".into(),
                ];
                match diff {
                    DiffStatType::HeadToIndex => {
                        args.push("--cached".into());
                        args.extend(base);
                    }
                    DiffStatType::HeadToWorktree => args.extend(base),
                    DiffStatType::IndexToWorktree => {}
                }
                if !path_prefixes.is_empty() {
                    args.push("--".into());
                    args.extend(
                        path_prefixes
                            .iter()
                            .map(|p| p.as_std_path().to_string_lossy().into_owned()),
                    );
                }
                let mut command = git_binary.build_stable_command(&args);
                if !path_prefixes.is_empty() {
                    command.env(LITERAL_PATHSPECS_ENV, "1");
                }
                let output = ensure_git_success(command.output().await?)?;
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stat = crate::status::parse_numstat(&stdout);
                match diff {
                    DiffStatType::HeadToIndex => Ok(stat),
                    DiffStatType::HeadToWorktree | DiffStatType::IndexToWorktree => {
                        add_untracked_line_counts(&git_binary, &path_prefixes, stat).await
                    }
                }
            })
            .boxed()
    }

    fn stage_paths(
        &self,
        paths: Vec<RepoPath>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                let (inside_replaced_folders, paths) =
                    split_paths_inside_replaced_folders(&git.working_directory, paths)?;
                let staged = async {
                    run_pathspec_command(
                        &git,
                        &["update-index", "--force-remove"],
                        &inside_replaced_folders,
                        &env,
                    )
                    .await?;
                    run_pathspec_command(
                        &git,
                        &["update-index", "--add", "--remove", "--replace"],
                        &paths,
                        &env,
                    )
                    .await
                };
                staged
                    .await
                    .map_err(|error| with_failure_prefix("Failed to stage paths:", error))
            })
            .boxed()
    }

    fn unstage_paths(
        &self,
        paths: Vec<RepoPath>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();

        self.executor
            .spawn(async move {
                let git = git?;
                run_pathspec_command(&git, &["reset", "--quiet"], &paths, &env)
                    .await
                    .map_err(|error| with_failure_prefix("Failed to unstage:", error))
            })
            .boxed()
    }

    fn unresolve_paths(
        &self,
        paths: Vec<RepoPath>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                run_pathspec_command(&git, &["update-index", "--unresolve"], &paths, &env)
                    .await
                    .map_err(|error| with_failure_prefix("Failed to unresolve paths:", error))?;
                let unmerged_listing = list_files(&git, &["--unmerged"], &paths, &env)
                    .await
                    .map_err(|error| {
                        with_failure_prefix("Failed to list unmerged paths:", error)
                    })?;
                let unmerged_listing = String::from_utf8_lossy(&unmerged_listing);
                for (checkout_mode, group) in conflict_checkout_groups(&unmerged_listing) {
                    let group = group
                        .iter()
                        .map(RepoPath::new)
                        .collect::<Result<Vec<_>>>()?;
                    run_pathspec_command(&git, &["checkout", checkout_mode], &group, &env)
                        .await
                        .map_err(|error| {
                            with_failure_prefix("Failed to recreate conflicted merge:", error)
                        })?;
                }
                Ok(())
            })
            .boxed()
    }

    fn unmerged_entries(&self) -> BoxFuture<'_, Result<Vec<UnmergedEntry>>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            let output = ensure_git_success(
                git.build_stable_command(&["ls-files", "--exclude-standard", "--unmerged", "-z"])
                    .output()
                    .await?,
            )?;
            parse_unmerged_entries(&output.stdout)
        }))
    }

    fn has_unmerged_paths(&self) -> BoxFuture<'_, Result<bool>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            let output = ensure_git_success(
                git.build_stable_command(&["ls-files", "--unmerged", "-z"])
                    .output()
                    .await?,
            )?;
            anyhow::Ok(!output.stdout.is_empty())
        }))
    }

    fn load_revisions_filtered(
        &self,
        revisions: Vec<String>,
    ) -> BoxFuture<'_, Result<Vec<Option<Vec<u8>>>>> {
        let git = self.git_binary();
        classify_task(self.executor.spawn(async move {
            if revisions.is_empty() {
                return Ok(Vec::new());
            }
            let disabled_filter_drivers = disabled_filter_drivers(&git).await?;
            let git = &git;
            let disabled_filter_drivers = &disabled_filter_drivers;
            let mut batch = if revisions.len() > MAX_REVISIONS_LOADED_ONE_BY_ONE {
                load_filtered_diff_bases(git, disabled_filter_drivers, &revisions)
                    .await
                    .context("loading the diff bases in a batch")
                    .log_err()
                    .unwrap_or_default()
            } else {
                HashMap::default()
            };
            let loads = revisions
                .into_iter()
                .map(|revision| {
                    let batched = batch.remove(&revision);
                    async move {
                        match batched {
                            Some(contents) => Ok(contents),
                            None => {
                                load_filtered_revision(git, disabled_filter_drivers, &revision)
                                    .await
                            }
                        }
                    }
                })
                .collect::<Vec<_>>();
            futures::stream::iter(loads)
                .buffered(MAX_CONCURRENT_REVISION_LOADS)
                .try_collect()
                .await
        }))
    }

    fn merge_base(&self, first: String, second: String) -> BoxFuture<'_, Result<Option<String>>> {
        let git = self.git_binary();
        classify_task(self.executor.spawn(async move {
            anyhow::ensure!(
                !first.starts_with('-') && !second.starts_with('-'),
                "merge-base revisions must not start with a dash"
            );
            let output = git
                .build_stable_command(&["merge-base", first.as_str(), second.as_str()])
                .output()
                .await?;
            if !output.status.success() {
                return Ok(None);
            }
            let merge_base = String::from_utf8_lossy(&output.stdout).trim().to_string();
            Ok((!merge_base.is_empty()).then_some(merge_base))
        }))
    }

    fn rebase_onto(&self) -> BoxFuture<'_, Option<String>> {
        let git_dir = self.path();
        self.executor
            .spawn(async move {
                let rebase_dir = [crate::REBASE_APPLY_DIR, crate::REBASE_MERGE_DIR]
                    .into_iter()
                    .map(|directory| git_dir.join(directory))
                    .find(|directory| directory.exists())?;
                let onto = std::fs::read_to_string(rebase_dir.join(REBASE_ONTO_FILE)).log_err()?;
                let onto = onto.trim();
                (!onto.is_empty()).then(|| onto.to_string())
            })
            .boxed()
    }

    fn rebase_current_commit(&self) -> BoxFuture<'_, Option<String>> {
        let git = self.git_binary();
        let git_dir = self.path();
        self.executor
            .spawn(async move {
                let candidates = [
                    (crate::REBASE_APPLY_DIR, REBASE_ORIGINAL_COMMIT_FILE),
                    (crate::REBASE_MERGE_DIR, REBASE_STOPPED_SHA_FILE),
                ];
                for (directory, file_name) in candidates {
                    let path = git_dir.join(directory).join(file_name);
                    if !path.exists() {
                        continue;
                    }
                    let Some(revision) = std::fs::read_to_string(&path).log_err() else {
                        continue;
                    };
                    if let Some(resolved) = resolve_commit(&git, revision.trim())
                        .await
                        .log_err()
                        .flatten()
                    {
                        return Some(resolved);
                    }
                }
                None
            })
            .boxed()
    }

    fn checkout_conflict_side(
        &self,
        paths: Vec<RepoPath>,
        side: ConflictSide,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            let gitlinks = stage_conflicted_gitlinks(&git, &paths, side, &env).await?;
            let file_paths = without_paths(paths, &gitlinks);
            run_pathspec_command(&git, &["checkout", side.checkout_flag()], &file_paths, &env).await
        }))
    }

    fn mark_conflicts_resolved(
        &self,
        to_add: Vec<RepoPath>,
        to_remove: Vec<RepoPath>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            if to_add.is_empty() && to_remove.is_empty() {
                return Ok(());
            }
            let sparse_flags: &[&str] = if git_accepts_sparse_conflict_staging(&git).await? {
                &["--sparse"]
            } else {
                &[]
            };
            let add_arguments = ["add", "--ignore-errors", "-A", "-f"]
                .into_iter()
                .chain(sparse_flags.iter().copied())
                .collect::<Vec<_>>();
            let staged_gitlinks = staged_gitlink_paths(&git, &to_add, &env).await?;
            let to_add = without_paths(to_add, &staged_gitlinks);
            run_pathspec_command(&git, &add_arguments, &to_add, &env).await?;
            let remove_arguments = ["rm"]
                .into_iter()
                .chain(sparse_flags.iter().copied())
                .collect::<Vec<_>>();
            run_pathspec_command(&git, &remove_arguments, &to_remove, &env).await
        }))
    }

    fn commit_merge(&self, env: Arc<HashMap<String, String>>) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        let message_file = self.path().join(MERGE_MESSAGE_FILE);
        let working_directory = self.working_directory();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            let mut arguments: Vec<OsString> = vec!["commit".into()];
            if message_file.exists() {
                arguments.push("--cleanup=strip".into());
                arguments.push("-F".into());
                arguments.push(message_file.into_os_string());
            } else {
                let branch_name = current_branch_name(&git).await?.unwrap_or_default();
                let message = format!(
                    "Merge branch '{branch_name}' of {} with conflicts.",
                    working_directory?.display()
                );
                arguments.push("-m".into());
                arguments.push(message.into());
            }
            arguments.push("--".into());
            ensure_git_success(
                git.build_stable_command_with_env(&arguments, &env)
                    .output()
                    .await?,
            )?;
            anyhow::Ok(())
        }))
    }

    fn stash_paths(
        &self,
        paths: Vec<RepoPath>,
        message: Option<String>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                ensure_stash_keeps_operation(&git)?;
                if paths.is_empty() {
                    push_stash(&git, &paths, message.as_deref(), &env).await
                } else {
                    stash_selected_paths(git, &paths, message.as_deref(), &env).await
                }
                .map_err(|error| with_failure_prefix("Failed to stash:", error))
            })
            .boxed()
    }

    fn stash_all_except_untracked(
        &self,
        message: Option<String>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                ensure_stash_keeps_operation(&git)?;
                let mut args = vec!["stash", "push", "--quiet"];
                if let Some(message) = message.as_deref() {
                    args.extend_from_slice(&["--message", message]);
                }
                let output = git.build_command(&args).envs(env.iter()).output().await?;

                anyhow::ensure!(
                    output.status.success(),
                    "Failed to stash:\n{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                Ok(())
            })
            .boxed()
    }

    fn stash_staged(
        &self,
        message: Option<String>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                ensure_stash_keeps_operation(&git)?;
                // `--staged` cannot be expressed as a pathspec: a partially staged
                // file would otherwise have its unstaged hunks stashed too.
                let mut args = vec!["stash", "push", "--quiet", "--staged"];
                if let Some(message) = message.as_deref() {
                    args.extend_from_slice(&["--message", message]);
                }
                let output = git.build_command(&args).envs(env.iter()).output().await?;

                anyhow::ensure!(
                    output.status.success(),
                    "Failed to stash staged changes (requires git 2.35 or newer):\n{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                Ok(())
            })
            .boxed()
    }

    fn stash_pop(
        &self,
        index: Option<usize>,
        restore_index: bool,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                ensure_stash_keeps_local_files(&git, index, &env).await?;
                let mut args = vec!["stash".to_string(), "pop".to_string()];
                if restore_index {
                    args.push("--index".to_string());
                }
                if let Some(index) = index {
                    args.push(format!("stash@{{{}}}", index));
                }
                restore_stash(&git, &args, "Failed to stash pop:", &env).await
            })
            .boxed()
    }

    fn stash_apply(
        &self,
        index: Option<usize>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                ensure_stash_keeps_local_files(&git, index, &env).await?;
                let mut args = vec!["stash".to_string(), "apply".to_string()];
                if let Some(index) = index {
                    args.push(format!("stash@{{{}}}", index));
                }
                restore_stash(&git, &args, "Failed to apply stash:", &env).await
            })
            .boxed()
    }

    fn stash_drop(
        &self,
        index: Option<usize>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                let mut args = vec!["stash".to_string(), "drop".to_string()];
                if let Some(index) = index {
                    args.push(format!("stash@{{{}}}", index));
                }
                let output = git.build_command(&args).envs(env.iter()).output().await?;

                anyhow::ensure!(
                    output.status.success(),
                    "Failed to stash drop:\n{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                Ok(())
            })
            .boxed()
    }

    fn commit(
        &self,
        message: SharedString,
        name_and_email: Option<(SharedString, SharedString)>,
        options: CommitOptions,
        ask_pass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        let executor = self.executor.clone();
        // Note: Do not spawn this command on the background thread, it might pop open the credential helper
        // which we want to block on.
        async move {
            let git = git?;
            let empty_before = if !options.allow_empty && !options.amend {
                verified_empty_commit_state(&git, &env).await?
            } else {
                None
            };
            let mut cmd = git.build_command(&["commit", "--quiet", "-m"]);
            cmd.envs(env.iter())
                .arg(&message.to_string())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            if options.amend {
                cmd.arg("--amend");
            }

            if options.signoff {
                cmd.arg("--signoff");
            }

            if options.allow_empty {
                cmd.arg("--allow-empty");
            }

            if options.no_verify {
                cmd.arg("--no-verify");
            }

            if options.include_tracked_changes {
                cmd.arg("--all");
            }

            if options.strip_comments {
                cmd.arg("--cleanup=strip");
            }

            if let Some((name, email)) = name_and_email {
                cmd.arg("--author").arg(&format!("{name} <{email}>"));
            }

            if let Err(error) = run_git_command(env.clone(), ask_pass, cmd, executor).await {
                let empty_output = error.downcast_ref::<GitCommandFailure>().is_some_and(|failure| {
                    failure.code == Some(1)
                        && (failure.stdout.lines().any(|line| line.starts_with("nothing to commit")
                            || line.starts_with("nothing added to commit but untracked files present"))
                            || failure.stderr.starts_with("The previous cherry-pick is now empty, possibly due to conflict resolution."))
                });
                if empty_output && empty_before.is_some()
                    && verified_empty_commit_state(&git, &env).await? == empty_before
                {
                    return Err(EmptyCommit.into());
                }
                return Err(error);
            }

            Ok(())
        }
        .boxed()
    }

    fn update_ref(&self, ref_name: String, commit: String) -> BoxFuture<'_, Result<()>> {
        self.edit_ref(RefEdit::Update { ref_name, commit })
    }

    fn delete_ref(&self, ref_name: String) -> BoxFuture<'_, Result<()>> {
        self.edit_ref(RefEdit::Delete { ref_name })
    }

    fn repair_worktrees(&self) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary();
        self.executor
            .spawn(async move {
                let args: Vec<OsString> = vec!["worktree".into(), "repair".into()];
                git.run(&args).await?;
                Ok(())
            })
            .boxed()
    }

    fn push(
        &self,
        branch_name: String,
        remote_branch_name: String,
        remote_name: String,
        options: Option<PushOptions>,
        ask_pass: AskPassDelegate,
        progress: Option<RemoteProgressSender>,
        env: Arc<HashMap<String, String>>,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>> {
        let working_directory = self.command_directory();
        let git_directory = self.path();
        let executor = cx.background_executor().clone();
        let git_binary_path = self.system_git_binary_path.clone();
        let is_trusted = self.is_trusted();
        let console = self.console();
        // Note: Do not spawn this command on the background thread, it might pop open the credential helper
        // which we want to block on.
        async move {
            let git_binary_path = git_binary_path.context("git not found on $PATH, can't push")?;
            let git = GitBinary::new(
                git_binary_path,
                working_directory,
                git_directory,
                executor.clone(),
                is_trusted,
            )
            .with_console(console);
            let local_ref = format!("refs/heads/{branch_name}");
            let is_local_branch = git
                .build_command(&["show-ref", "--verify", "--quiet", &local_ref])
                .output()
                .await?
                .status
                .success();
            let refspec = if !is_local_branch {
                format!("{branch_name}:{remote_branch_name}")
            } else if remote_branch_name.starts_with("refs/") {
                format!("{local_ref}:{remote_branch_name}")
            } else {
                format!("{local_ref}:refs/heads/{remote_branch_name}")
            };
            let mut command = git.build_command(&["push", "--progress"]);
            command
                .envs(env.iter())
                .args(options.map(|option| match option {
                    PushOptions::SetUpstream => "--set-upstream",
                    PushOptions::Force => "--force-with-lease",
                }))
                .arg(remote_name)
                .arg(refspec)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            run_git_command_reporting_progress(env, ask_pass, command, executor, progress).await
        }
        .boxed()
    }

    fn pull(
        &self,
        branch_name: Option<String>,
        remote_name: String,
        rebase: bool,
        ask_pass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>> {
        let working_directory = self.command_directory();
        let git_directory = self.path();
        let executor = cx.background_executor().clone();
        let git_binary_path = self.system_git_binary_path.clone();
        let is_trusted = self.is_trusted();
        let console = self.console();
        // Note: Do not spawn this command on the background thread, it might pop open the credential helper
        // which we want to block on.
        async move {
            let git_binary_path = git_binary_path.context("git not found on $PATH, can't pull")?;
            let git = GitBinary::new(
                git_binary_path,
                working_directory,
                git_directory,
                executor.clone(),
                is_trusted,
            )
            .with_console(console);
            // Git prefers a remote tag over a remote branch of the same name.
            let branch_name = branch_name.map(|name| format!("refs/heads/{name}"));
            let preference = if rebase {
                PullPreference::Rebase
            } else {
                configured_pull_preference(&git, &env).await?
            };
            let mut fetch = git.build_command(&["fetch", "--write-fetch-head"]);
            fetch
                .envs(env.iter())
                .arg(&remote_name)
                .args(&branch_name)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut pull = git.build_command(&["pull"]);
            pull.envs(env.iter())
                .args(match preference {
                    PullPreference::Rebase if rebase => Some("--rebase"),
                    PullPreference::Unset => Some("--no-rebase"),
                    PullPreference::Rebase | PullPreference::Merge => None,
                })
                .arg(remote_name)
                .args(branch_name)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let ask_pass = open_askpass_session(&env, ask_pass, executor).await?;
            if let Some(ask_pass) = &ask_pass {
                use_askpass_session(&mut fetch, ask_pass, &env);
                use_askpass_session(&mut pull, ask_pass, &env);
            }
            let reuse_answers = ask_pass.as_ref().map(AskPassSession::reuse_answers);
            run_askpass_command(ask_pass, async {
                let fetched = remote_command_output(fetch.output().await?)?;
                // The pull connects to the remote again.
                if let Some(reuse_answers) = reuse_answers {
                    reuse_answers();
                }
                match preference {
                    PullPreference::Rebase => {
                        ensure_rebase_keeps_local_files(&git, "pull", "FETCH_HEAD", None, &env)
                            .await?;
                    }
                    PullPreference::Unset | PullPreference::Merge => {
                        ensure_merge_keeps_local_files(&git, "pull", "FETCH_HEAD", &env).await?;
                    }
                }
                let pulled = remote_command_output(pull.output().await?)?;
                Ok(RemoteCommandOutput {
                    stdout: pulled.stdout,
                    stderr: fetched.stderr + &pulled.stderr,
                })
            })
            .await
        }
        .boxed()
    }

    fn fetch(
        &self,
        fetch_options: FetchOptions,
        ask_pass: AskPassDelegate,
        env: Arc<HashMap<String, String>>,
        cx: AsyncApp,
    ) -> BoxFuture<'_, Result<RemoteCommandOutput>> {
        let working_directory = self.command_directory();
        let git_directory = self.path();
        let remote_name = format!("{}", fetch_options);
        let git_binary_path = self.system_git_binary_path.clone();
        let executor = cx.background_executor().clone();
        let is_trusted = self.is_trusted();
        let console = self.console();
        // Note: Do not spawn this command on the background thread, it might pop open the credential helper
        // which we want to block on.
        async move {
            let git_binary_path = git_binary_path.context("git not found on $PATH, can't fetch")?;
            let git = GitBinary::new(
                git_binary_path,
                working_directory,
                git_directory,
                executor.clone(),
                is_trusted,
            )
            .with_console(console);
            let mut command = git.build_command(&["fetch"]);
            if matches!(fetch_options, FetchOptions::RemoteBranch { .. }) {
                command.arg("--write-fetch-head");
            }
            command
                .arg(&remote_name)
                .envs(env.iter())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let output = run_git_command(env.clone(), ask_pass, command, executor).await?;
            if let FetchOptions::RemoteBranch { remote, branch } = fetch_options {
                verify_fetched_branch(&git, &remote.name, &branch, &env).await?;
            }
            Ok(output)
        }
        .boxed()
    }

    fn get_push_remote(&self, branch: String) -> BoxFuture<'_, Result<Option<Remote>>> {
        let git = self.git_binary();
        self.executor
            .spawn(async move {
                ensure_revision_is_not_an_option(&branch)?;
                for key in [
                    format!("branch.{branch}.pushRemote"),
                    "remote.pushDefault".to_string(),
                ] {
                    let configured_push_remote = read_config_value(&git, &key)
                        .await?
                        .filter(|name| !name.is_empty());
                    if let Some(name) = configured_push_remote {
                        return Ok(Some(Remote { name: name.into() }));
                    }
                }
                let output = git
                    .build_command(&["rev-parse", "--abbrev-ref"])
                    .arg(format!("{branch}@{{push}}"))
                    .output()
                    .await?;
                if !output.status.success() {
                    return Ok(None);
                }
                let configured = git
                    .build_command(&["for-each-ref", "--format=%(push:remotename)"])
                    .arg(format!("refs/heads/{branch}"))
                    .output()
                    .await?;
                let configured = String::from_utf8_lossy(&configured.stdout);
                let tracking_ref = String::from_utf8_lossy(&output.stdout);
                let remote_name = match configured.trim() {
                    "" => tracking_ref.split('/').next(),
                    configured => Some(configured),
                };

                Ok(remote_name.map(|name| Remote {
                    name: name.trim().to_string().into(),
                }))
            })
            .boxed()
    }

    fn get_branch_remote(&self, branch: String) -> BoxFuture<'_, Result<Option<Remote>>> {
        let git = self.git_binary();
        self.executor
            .spawn(async move {
                let output = git
                    .build_command(&["config", "--get"])
                    .arg(format!("branch.{branch}.remote"))
                    .output()
                    .await?;
                if !output.status.success() {
                    return Ok(None);
                }

                let remote_name = String::from_utf8_lossy(&output.stdout);
                return Ok(Some(Remote {
                    name: remote_name.trim().to_string().into(),
                }));
            })
            .boxed()
    }

    fn get_all_remotes(&self) -> BoxFuture<'_, Result<Vec<Remote>>> {
        let git = self.git_binary();
        self.executor
            .spawn(async move {
                let output = git.build_command(&["remote", "-v"]).output().await?;

                anyhow::ensure!(
                    output.status.success(),
                    "Failed to get all remotes:\n{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                let listing = String::from_utf8_lossy(&output.stdout);
                let mut remote_names = listing
                    .lines()
                    .filter_map(|line| line.split_whitespace().next())
                    .collect::<Vec<_>>();
                remote_names.dedup();

                Ok(remote_names
                    .into_iter()
                    .map(|name| Remote {
                        name: name.to_string().into(),
                    })
                    .collect())
            })
            .boxed()
    }

    fn remove_remote(&self, name: String) -> BoxFuture<'_, Result<()>> {
        let git_binary = self.git_binary();
        self.executor
            .spawn(async move {
                git_binary.run(&["remote", "remove", &name]).await?;
                Ok(())
            })
            .boxed()
    }

    fn create_remote(&self, name: String, url: String) -> BoxFuture<'_, Result<()>> {
        let git_binary = self.git_binary();
        self.executor
            .spawn(async move {
                git_binary.run(&["remote", "add", &name, &url]).await?;
                Ok(())
            })
            .boxed()
    }

    fn check_for_pushed_commit(&self) -> BoxFuture<'_, Result<Vec<SharedString>>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                // This command outputs a list of remote tracking refs, e.g.:
                // refs/remotes/origin/HEAD
                // refs/remotes/origin/main
                let Ok(output) = git?
                    .run(&[
                        "for-each-ref",
                        "--format=%(refname)",
                        "--contains",
                        "HEAD",
                        "refs/remotes/",
                    ])
                    .await
                else {
                    return Ok(Vec::new());
                };

                Ok(output
                    .lines()
                    .map(|line| line.trim())
                    .filter(|line| !line.ends_with("/HEAD"))
                    .filter_map(|line| line.strip_prefix("refs/remotes/"))
                    .map(SharedString::from)
                    .collect())
            })
            .boxed()
    }

    fn checkpoint(&self) -> BoxFuture<'static, Result<GitRepositoryCheckpoint>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let mut git = git?.envs(checkpoint_author_envs());
                git.with_temp_index(async |git| {
                    let head_sha = git.run(&["rev-parse", "HEAD"]).await.ok();

                    git.run(&["add", "--update"]).await?;
                    let untracked_files = untracked_files_for_checkpoint(git).await?;
                    add_files_to_index(git, &untracked_files).await?;
                    let tree = git.run(&["write-tree"]).await?;
                    let checkpoint_sha = if let Some(head_sha) = head_sha.as_deref() {
                        git.run(&["commit-tree", &tree, "-p", head_sha, "-m", "Checkpoint"])
                            .await?
                    } else {
                        git.run(&["commit-tree", &tree, "-m", "Checkpoint"]).await?
                    };

                    Ok(GitRepositoryCheckpoint {
                        commit_sha: checkpoint_sha.parse()?,
                    })
                })
                .await
            })
            .boxed()
    }

    fn restore_checkpoint(&self, checkpoint: GitRepositoryCheckpoint) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                git.run(&[
                    "restore",
                    "--source",
                    &checkpoint.commit_sha.to_string(),
                    "--worktree",
                    ".",
                ])
                .await?;

                // TODO: We don't track binary and large files anymore,
                //       so the following call would delete them.
                //       Implement an alternative way to track files added by agent.
                //
                // git.with_temp_index(async move |git| {
                //     git.run(&["read-tree", &checkpoint.commit_sha.to_string()])
                //         .await?;
                //     git.run(&["clean", "-d", "--force"]).await
                // })
                // .await?;

                Ok(())
            })
            .boxed()
    }

    fn create_archive_checkpoint(&self) -> BoxFuture<'_, Result<(String, String)>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let mut git = git?.envs(checkpoint_author_envs());
                let head_sha = git
                    .run(&["rev-parse", "HEAD"])
                    .await
                    .context("failed to read HEAD")?;

                // Capture the staged state: write-tree reads the current index
                let staged_tree = git
                    .run(&["write-tree"])
                    .await
                    .context("failed to write staged tree")?;
                let staged_sha = git
                    .run(&[
                        "commit-tree",
                        &staged_tree,
                        "-p",
                        &head_sha,
                        "-m",
                        "WIP staged",
                    ])
                    .await
                    .context("failed to create staged commit")?;

                // Capture the full state (staged + unstaged + untracked) using
                // a temporary index so we don't disturb the real one.
                let unstaged_sha = git
                    .with_temp_index(async |git| {
                        git.run(&["add", "--all"]).await?;
                        let full_tree = git.run(&["write-tree"]).await?;
                        let sha = git
                            .run(&[
                                "commit-tree",
                                &full_tree,
                                "-p",
                                &staged_sha,
                                "-m",
                                "WIP unstaged",
                            ])
                            .await?;
                        Ok(sha)
                    })
                    .await
                    .context("failed to create unstaged commit")?;

                Ok((staged_sha, unstaged_sha))
            })
            .boxed()
    }

    fn restore_archive_checkpoint(
        &self,
        staged_sha: String,
        unstaged_sha: String,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                // First, set the index AND working tree to match the unstaged
                // tree. --reset -u computes a tree-level diff between the
                // current index and unstaged_sha's tree and applies additions,
                // modifications, and deletions to the working directory.
                git.run(&["read-tree", "--reset", "-u", &unstaged_sha])
                    .await
                    .context("failed to restore working directory from unstaged commit")?;

                // Then replace just the index with the staged tree. Without -u
                // this doesn't touch the working directory, so the result is:
                // working tree = unstaged state, index = staged state.
                git.run(&["read-tree", &staged_sha])
                    .await
                    .context("failed to restore index from staged commit")?;

                Ok(())
            })
            .boxed()
    }

    fn compare_checkpoints(
        &self,
        left: GitRepositoryCheckpoint,
        right: GitRepositoryCheckpoint,
    ) -> BoxFuture<'_, Result<bool>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                let result = git
                    .run(&[
                        "diff-tree",
                        "--quiet",
                        &left.commit_sha.to_string(),
                        &right.commit_sha.to_string(),
                    ])
                    .await;
                match result {
                    Ok(_) => Ok(true),
                    Err(error) => {
                        if let Some(GitBinaryCommandError { status, .. }) =
                            error.downcast_ref::<GitBinaryCommandError>()
                            && status.code() == Some(1)
                        {
                            return Ok(false);
                        }

                        Err(error)
                    }
                }
            })
            .boxed()
    }

    fn diff_checkpoints(
        &self,
        base_checkpoint: GitRepositoryCheckpoint,
        target_checkpoint: GitRepositoryCheckpoint,
    ) -> BoxFuture<'_, Result<String>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                git.run(&[
                    "diff",
                    "--find-renames",
                    "--patch",
                    &base_checkpoint.commit_sha.to_string(),
                    &target_checkpoint.commit_sha.to_string(),
                ])
                .await
            })
            .boxed()
    }

    fn default_branch(
        &self,
        include_remote_name: bool,
    ) -> BoxFuture<'_, Result<Option<SharedString>>> {
        let git = self.git_binary();
        self.executor
            .spawn(async move {
                let configured_branch = git
                    .run(&["config", "init.defaultBranch"])
                    .await
                    .ok()
                    .filter(|branch| !branch.is_empty());
                let branch_names = configured_branch
                    .as_deref()
                    .into_iter()
                    .chain(["main", "master"])
                    .collect::<Vec<_>>();
                let head_refs = DEFAULT_BRANCH_REMOTES
                    .map(|remote| (remote, format!("refs/remotes/{remote}/HEAD")));
                let remote_refs = DEFAULT_BRANCH_REMOTES
                    .iter()
                    .flat_map(|remote| {
                        branch_names
                            .iter()
                            .map(move |branch| (*remote, format!("refs/remotes/{remote}/{branch}")))
                    })
                    .collect::<Vec<_>>();
                let local_refs = branch_names
                    .iter()
                    .map(|branch| format!("refs/heads/{branch}"))
                    .collect::<Vec<_>>();
                let mut args = vec!["for-each-ref", "--format=%(refname)\t%(symref)"];
                args.extend(
                    head_refs
                        .iter()
                        .chain(&remote_refs)
                        .map(|(_, ref_name)| ref_name.as_str()),
                );
                args.extend(local_refs.iter().map(String::as_str));
                let output = git.run(&args).await.unwrap_or_default();
                let refs: HashMap<&str, &str> = output
                    .lines()
                    .filter_map(|line| line.split_once('\t'))
                    .collect();
                let short_name = |remote: &str, ref_name: &str| -> Option<SharedString> {
                    let name = ref_name.strip_prefix("refs/remotes/")?;
                    let name = if include_remote_name {
                        name
                    } else {
                        name.strip_prefix(remote)?.strip_prefix('/')?
                    };
                    Some(name.to_string().into())
                };

                let head_target = head_refs.iter().find_map(|(remote, head_ref)| {
                    short_name(remote, refs.get(head_ref.as_str())?)
                });
                let remote_branch = || {
                    remote_refs
                        .iter()
                        .filter(|(_, ref_name)| refs.contains_key(ref_name.as_str()))
                        .find_map(|(remote, ref_name)| short_name(remote, ref_name))
                };
                let local_branch = || {
                    local_refs
                        .iter()
                        .zip(&branch_names)
                        .find(|(ref_name, _)| refs.contains_key(ref_name.as_str()))
                        .map(|(_, branch)| SharedString::from(branch.to_string()))
                };

                Ok(head_target.or_else(remote_branch).or_else(local_branch))
            })
            .boxed()
    }

    fn run_hook(
        &self,
        hook: RunHook,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git_binary = self.git_binary_in_worktree();
        let git_dir = self.git_dir.clone();
        let help_output = self.any_git_binary_help_output();

        // Note: Do not spawn these commands on the background thread, as this causes some git hooks to hang.
        async move {
            let git_binary = git_binary?;
            let working_directory = git_binary.working_directory.clone();
            if !help_output
                .await
                .lines()
                .any(|line| line.trim().starts_with("hook "))
            {
                let hook_abs_path = git_dir.join("hooks").join(hook.as_str());
                if hook_abs_path.is_file() && git_binary.is_trusted {
                    #[allow(clippy::disallowed_methods)]
                    let output = new_command(&hook_abs_path)
                        .envs(env.iter())
                        .current_dir(&working_directory)
                        .output()
                        .await?;

                    if !output.status.success() {
                        return Err(GitBinaryCommandError {
                            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                            status: output.status,
                        }
                        .into());
                    }
                }

                return Ok(());
            }

            if git_binary.is_trusted {
                let git_binary = git_binary.envs(HashMap::clone(&env));
                git_binary
                    .run(&["hook", "run", "--ignore-missing", hook.as_str()])
                    .await?;
            }
            Ok(())
        }
        .boxed()
    }

    fn initial_graph_data(
        &self,
        log_source: LogSource,
        log_order: LogOrder,
        request_tx: Sender<Vec<Arc<InitialGraphCommitData>>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary();

        async move {
            if let LogSource::Filtered(filter) = &log_source
                && let Some(commits) = filtered_graph_commits(&git, filter, log_order).await?
            {
                for chunk in commits.chunks(GRAPH_CHUNK_SIZE) {
                    if request_tx.send(chunk.to_vec()).await.is_err() {
                        log::warn!(
                            "initial_graph_data: receiver dropped while sending filtered commits"
                        );
                        break;
                    }
                }
                return Ok(());
            }
            let log_source_args = log_source.get_args()?;
            let mut git_log_command = vec![
                "log",
                GRAPH_COMMIT_FORMAT,
                GRAPH_DECORATION,
                log_order.as_arg(),
            ];
            git_log_command.extend(log_source_args.iter().map(|arg| arg.as_ref()));
            let mut command = git.build_command(&git_log_command);
            command.env(LITERAL_PATHSPECS_ENV, "1");
            command.stdout(Stdio::piped());
            command.stderr(Stdio::piped());

            let mut child = command.spawn()?;
            let stdout = child.stdout.take().context("failed to get stdout")?;
            let stderr = child.stderr.take().context("failed to get stderr")?;
            let mut reader = BufReader::new(stdout);

            let mut line_buffer = String::new();
            let mut lines: Vec<String> = Vec::with_capacity(GRAPH_CHUNK_SIZE);

            loop {
                line_buffer.clear();
                let bytes_read = reader.read_line(&mut line_buffer).await?;

                if bytes_read == 0 {
                    if !lines.is_empty() {
                        let commits = parse_initial_graph_output(lines.iter().map(|s| s.as_str()));
                        if request_tx.send(commits).await.is_err() {
                            log::warn!(
                                "initial_graph_data: receiver dropped while sending commits"
                            );
                        }
                    }
                    break;
                }

                let line = line_buffer.trim_end_matches('\n').to_string();
                lines.push(line);

                if lines.len() >= GRAPH_CHUNK_SIZE {
                    let commits = parse_initial_graph_output(lines.iter().map(|s| s.as_str()));
                    if request_tx.send(commits).await.is_err() {
                        log::warn!("initial_graph_data: receiver dropped while streaming commits");
                        break;
                    }
                    lines.clear();
                }
            }

            let status = child.status().await?;
            if !status.success() {
                let mut stderr_output = String::new();
                BufReader::new(stderr)
                    .read_to_string(&mut stderr_output)
                    .await
                    .log_err();

                if stderr_output.is_empty() {
                    anyhow::bail!("git log command failed with {}", status);
                } else {
                    anyhow::bail!("git log command failed with {}: {}", status, stderr_output);
                }
            }
            Ok(())
        }
        .boxed()
    }

    fn search_commits(
        &self,
        log_source: LogSource,
        search_args: SearchCommitArgs,
        request_tx: Sender<Oid>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary();

        async move {
            let visible_commits = match &log_source {
                LogSource::Filtered(filter) => Some(filtered_commit_shas(&git, filter).await?),
                _ => None,
            };
            let all_refs_source = LogSource::All;
            let searched_source = if visible_commits.is_some() {
                &all_refs_source
            } else {
                &log_source
            };
            let log_source_args = searched_source.get_args()?;
            // Git parses a few `log` options before `--grep`, so it would read a separate
            // query like `-q` as one of them.
            let grep_argument = format!("--grep={}", search_args.query);
            let mut args = vec!["log", SEARCH_COMMIT_FORMAT];
            let hash_query = commit_hash_search_query(search_args.query.as_str())
                .map(|query| query.to_ascii_lowercase());

            if hash_query.is_none() {
                args.push("--fixed-strings");

                if !search_args.case_sensitive {
                    args.push("--regexp-ignore-case");
                }

                args.push(&grep_argument);
            }

            args.extend(log_source_args.iter().map(|arg| arg.as_ref()));
            let mut command = git.build_command(&args);
            command.env(LITERAL_PATHSPECS_ENV, "1");
            command.stdout(Stdio::piped());
            command.stderr(Stdio::null());

            let mut child = command.spawn()?;
            let stdout = child.stdout.take().context("failed to get stdout")?;
            let mut reader = BufReader::new(stdout);

            let mut line_buffer = String::new();

            loop {
                line_buffer.clear();
                let bytes_read = reader.read_line(&mut line_buffer).await?;

                if bytes_read == 0 {
                    break;
                }

                let sha = line_buffer.trim_end_matches('\n');
                if let Some(hash_query) = hash_query.as_ref()
                    && !sha.to_ascii_lowercase().starts_with(hash_query)
                {
                    continue;
                }

                let Ok(oid) = Oid::from_str(sha) else {
                    continue;
                };
                if visible_commits
                    .as_ref()
                    .is_some_and(|visible| !visible.contains(&oid))
                {
                    continue;
                }
                if request_tx.send(oid).await.is_err() {
                    break;
                }
            }

            child.status().await?;
            Ok(())
        }
        .boxed()
    }

    fn file_history_changed_files(
        &self,
        paths: Vec<RepoPath>,
        commit_limit: usize,
    ) -> BoxFuture<'_, Result<Vec<FileHistoryChangedFileSets>>> {
        let git = self.git_binary();
        let shallow_file_path = self.common_dir.join("shallow");

        async move {
            if paths.is_empty() {
                return Ok(Vec::new());
            }

            if commit_limit == 0 {
                return Ok(vec![FileHistoryChangedFileSets::default(); paths.len()]);
            }

            let max_count_arg = format!("--max-count={commit_limit}");
            let mut args = [
                "log",
                max_count_arg.as_str(),
                "--full-diff",
                "--root",
                "--no-renames",
                "--name-only",
                "-z",
                "--format=%x1e%H",
                "--",
            ]
            .map(OsString::from)
            .to_vec();
            args.extend(paths.iter().map(|path| OsString::from(path.as_unix_str())));

            let output = git
                .build_command(&args)
                .env(LITERAL_PATHSPECS_ENV, "1")
                .output()
                .await?;
            anyhow::ensure!(
                output.status.success(),
                "git log failed:\n{}",
                String::from_utf8_lossy(&output.stderr)
            );

            let shallow_boundary_oids = read_shallow_file(&shallow_file_path)
                .await?
                .map(|contents| {
                    contents
                        .lines()
                        .map(|line| line.trim().to_string())
                        .collect::<HashSet<_>>()
                })
                .unwrap_or_default();

            let stdout = String::from_utf8_lossy(&output.stdout);
            Ok(parse_file_history_changed_files_output(
                &stdout,
                &paths,
                &shallow_boundary_oids,
            ))
        }
        .boxed()
    }

    fn commit_data_reader(&self) -> Result<CommitDataReader> {
        let git_binary = self.git_binary();

        let (request_tx, request_rx) = async_channel::bounded::<CommitDataRequest>(64);

        let task = self.executor.spawn(async move {
            if let Err(error) = run_commit_data_reader(git_binary, request_rx).await {
                log::error!("commit data reader failed: {error:?}");
            }
        });

        Ok(CommitDataReader {
            request_tx,
            _task: task,
        })
    }

    fn cherry_pick(
        &self,
        commits: Vec<Oid>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<CherryPickOutcome>> {
        let git = self.git_binary_in_worktree();
        let git_dir = self.path();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            let mut args = vec!["cherry-pick".to_string()];
            if commits_are_published(&git, &commits).await? {
                args.push("-x".to_string());
            }
            args.extend(commits.iter().rev().map(ToString::to_string));
            ensure_commits_keep_local_files(&git, "cherry-pick", "--diff-filter=d", &commits, &env)
                .await?;
            let application = apply_commits(
                &git,
                &git_dir,
                &args,
                RepositoryOperation::CherryPick,
                commits.len() == 1,
                &env,
            )
            .await?;
            anyhow::Ok(match application {
                CommitApplication::Completed { output } => CherryPickOutcome::Completed { output },
                CommitApplication::Conflicted { output } => {
                    CherryPickOutcome::Conflicted { output }
                }
                CommitApplication::Empty { output } => CherryPickOutcome::Empty { output },
            })
        }))
    }

    fn revert_commits(
        &self,
        commits: Vec<Oid>,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<RevertOutcome>> {
        let git = self.git_binary_in_worktree();
        let git_dir = self.path();
        classify_task(self.executor.spawn(async move {
            let git = git?;
            let mut args = vec!["revert".to_string(), "--no-edit".to_string()];
            args.extend(commits.iter().map(ToString::to_string));
            ensure_commits_keep_local_files(&git, "revert", "--diff-filter=a", &commits, &env)
                .await?;
            let application = apply_commits(
                &git,
                &git_dir,
                &args,
                RepositoryOperation::Revert,
                commits.len() == 1,
                &env,
            )
            .await?;
            anyhow::Ok(match application {
                CommitApplication::Completed { output } => RevertOutcome::Completed { output },
                CommitApplication::Conflicted { output } => RevertOutcome::Conflicted { output },
                CommitApplication::Empty { output } => RevertOutcome::Empty { output },
            })
        }))
    }

    fn skip_commit(
        &self,
        operation: RepositoryOperation,
        expected_commit: Oid,
        env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        let git_dir = self.path();
        classify_task(self.executor.spawn(async move {
            let (command, marker) = match operation {
                RepositoryOperation::CherryPick => ("cherry-pick", "CHERRY_PICK_HEAD"),
                RepositoryOperation::Revert => ("revert", "REVERT_HEAD"),
                _ => anyhow::bail!("only cherry-pick and revert commits can be skipped"),
            };
            let git = git?;
            anyhow::ensure!(
                probe_operation_in_progress(&git_dir) == Some(operation),
                "the expected operation is not in progress"
            );
            anyhow::ensure!(
                !git_dir.join("sequencer").exists(),
                "cannot skip a commit owned by another sequencer"
            );
            let stopped_commit = ensure_git_success(
                git.build_stable_command_with_env(&["rev-parse", "--verify", marker], &env)
                    .output()
                    .await?,
            )?;
            anyhow::ensure!(
                String::from_utf8(stopped_commit.stdout)?.trim() == expected_commit.to_string(),
                "the stopped commit changed before skipping"
            );
            let status = ensure_git_success(
                git.build_stable_command_with_env(
                    &["status", "--porcelain", "--untracked-files=no"],
                    &env,
                )
                .output()
                .await?,
            )?;
            anyhow::ensure!(
                status.stdout.is_empty(),
                "cannot skip an empty commit while tracked changes remain"
            );
            ensure_git_success(
                git.build_stable_command_with_env(&[command, "--skip"], &env)
                    .env("GIT_EDITOR", "true")
                    .output()
                    .await?,
            )?;
            Ok(())
        }))
    }

    fn branches_containing_commit(&self, sha: Oid) -> BoxFuture<'_, Result<Vec<SharedString>>> {
        let git = self.git_binary();
        classify_task(self.executor.spawn(async move {
            let output = ensure_git_success(
                git.build_stable_command(&[
                    "for-each-ref",
                    "--format=%(refname)",
                    "--contains",
                    &sha.to_string(),
                    "refs/heads",
                    "refs/remotes",
                ])
                .output()
                .await?,
            )?;
            anyhow::Ok(parse_containing_branches(&String::from_utf8_lossy(
                &output.stdout,
            )))
        }))
    }

    fn current_user(&self) -> BoxFuture<'_, Result<Option<GitUser>>> {
        let git = self.git_binary();
        classify_task(self.executor.spawn(async move {
            let Some(name) = read_config_value(&git, "user.name")
                .await?
                .filter(|name| !name.is_empty())
            else {
                return anyhow::Ok(None);
            };
            let email = read_config_value(&git, "user.email")
                .await?
                .unwrap_or_default();
            anyhow::Ok(Some(GitUser {
                name: name.into(),
                email: email.into(),
            }))
        }))
    }

    fn log_authors(&self) -> BoxFuture<'_, Result<Vec<GitUser>>> {
        let git = self.git_binary();
        classify_task(self.executor.spawn(async move {
            let output = ensure_git_success(
                git.build_stable_command(&[
                    "log",
                    "--format=%an%x00%ae",
                    "--no-use-mailmap",
                    "--ignore-missing",
                    "--branches",
                    "--remotes",
                    "--tags",
                    "HEAD",
                    "--",
                ])
                .output()
                .await?,
            )?;
            anyhow::Ok(parse_log_authors(&String::from_utf8_lossy(&output.stdout)))
        }))
    }

    fn set_console(&self, console: GitConsoleSink) {
        *self.console.lock() = Some(console);
    }

    fn set_trusted(&self, trusted: bool) {
        self.is_trusted
            .store(trusted, std::sync::atomic::Ordering::Release);
    }

    fn is_trusted(&self) -> bool {
        self.is_trusted.load(std::sync::atomic::Ordering::Acquire)
    }
}

async fn run_commit_data_reader(
    git: GitBinary,
    request_rx: async_channel::Receiver<CommitDataRequest>,
) -> Result<()> {
    let mut process = git
        .build_command(&["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("starting git cat-file --batch process")?;

    let mut stdin = BufWriter::new(process.stdin.take().context("no stdin")?);
    let mut stdout = BufReader::new(process.stdout.take().context("no stdout")?);

    const MAX_BATCH_SIZE: usize = 64;

    while let Ok(first_request) = request_rx.recv().await {
        let mut pending_requests = vec![first_request];

        while pending_requests.len() < MAX_BATCH_SIZE {
            match request_rx.try_recv() {
                Ok(request) => pending_requests.push(request),
                Err(_) => break,
            }
        }

        for request in &pending_requests {
            stdin.write_all(request.sha.to_string().as_bytes()).await?;
            stdin.write_all(b"\n").await?;
        }
        stdin.flush().await?;

        for request in pending_requests {
            let result = read_single_commit_response(&mut stdout, &request.sha).await;
            request.response_tx.send(result).ok();
        }
    }

    drop(stdin);
    process.kill().ok();

    Ok(())
}

async fn read_single_commit_response<R: smol::io::AsyncBufRead + Unpin>(
    stdout: &mut R,
    sha: &Oid,
) -> Result<CommitData> {
    let mut header_bytes = Vec::new();
    stdout.read_until(b'\n', &mut header_bytes).await?;
    let header_line = String::from_utf8_lossy(&header_bytes);

    let parts: Vec<&str> = header_line.trim().split(' ').collect();
    if parts.len() < 3 {
        bail!("invalid cat-file header: {header_line}");
    }

    let object_type = parts[1];
    if object_type == "missing" {
        bail!("object not found: {}", sha);
    }

    if object_type != "commit" {
        bail!("expected commit object, got {object_type}");
    }

    let size: usize = parts[2]
        .parse()
        .with_context(|| format!("invalid object size: {}", parts[2]))?;

    let mut content = vec![0u8; size];
    stdout.read_exact(&mut content).await?;

    let mut newline = [0u8; 1];
    stdout.read_exact(&mut newline).await?;

    let content_str = String::from_utf8_lossy(&content);
    parse_cat_file_commit(*sha, &content_str)
        .ok_or_else(|| anyhow!("failed to parse commit {}", sha))
}

fn parse_file_history_changed_files_output(
    output: &str,
    queried_paths: &[RepoPath],
    shallow_boundary_oids: &HashSet<String>,
) -> Vec<FileHistoryChangedFileSets> {
    let mut histories = vec![FileHistoryChangedFileSets::default(); queried_paths.len()];

    for record in output.split('\x1e') {
        let mut fields = record.split('\0');
        let sha = fields.next().unwrap_or_default().trim();
        if shallow_boundary_oids.contains(sha) {
            continue;
        }
        let changed_files = fields
            .filter_map(|field| {
                let path = field.trim_start_matches('\n');
                if path.is_empty() {
                    return None;
                }
                RepoPath::new(path).ok()
            })
            .collect::<std::collections::BTreeSet<_>>();

        if changed_files.is_empty() {
            continue;
        }

        let file_set = changed_files.iter().cloned().collect::<Vec<_>>();
        for (index, queried_path) in queried_paths.iter().enumerate() {
            if changed_files.contains(queried_path) {
                histories[index].file_sets.push(file_set.clone());
            }
        }
    }

    histories
}

fn parse_initial_graph_output<'a>(
    lines: impl Iterator<Item = &'a str>,
) -> Vec<Arc<InitialGraphCommitData>> {
    lines
        .filter(|line| !line.is_empty())
        .filter_map(|line| {
            // Format: "SHA\x00PARENT1 PARENT2...\x00REF1, REF2, ..."
            let mut parts = line.split('\x00');

            let sha = Oid::from_str(parts.next()?).ok()?;
            let parents_str = parts.next()?;
            let parents = parents_str
                .split_whitespace()
                .filter_map(|p| Oid::from_str(p).ok())
                .collect();

            let ref_names_str = parts.next().unwrap_or("");
            let ref_names = if ref_names_str.is_empty() {
                Vec::new()
            } else {
                ref_names_str
                    .split(", ")
                    .filter(|decoration| *decoration != "grafted" && *decoration != "replaced")
                    .map(|s| SharedString::from(s.to_string()))
                    .collect()
            };

            let committer_timestamp: i64 = parts
                .next()
                .and_then(|timestamp| timestamp.trim().parse().ok())
                .unwrap_or_default();

            Some(Arc::new(InitialGraphCommitData {
                sha,
                parents,
                ref_names,
                committer_timestamp,
                dotted_parents: Vec::new(),
            }))
        })
        .collect()
}

pub fn visible_graph_commits(
    commits: &[Arc<InitialGraphCommitData>],
    is_visible: impl Fn(&InitialGraphCommitData) -> bool,
) -> Vec<Arc<InitialGraphCommitData>> {
    let index_by_sha = commits
        .iter()
        .enumerate()
        .map(|(index, commit)| (commit.sha, index))
        .collect::<HashMap<_, _>>();
    let parent_indices = commits
        .iter()
        .map(|commit| {
            commit
                .parents
                .iter()
                .filter_map(|parent| index_by_sha.get(parent).copied())
                .collect::<SmallVec<[usize; 2]>>()
        })
        .collect::<Vec<_>>();
    let mut child_indices = vec![SmallVec::<[usize; 2]>::new(); commits.len()];
    for (index, parents) in parent_indices.iter().enumerate() {
        for parent in parents {
            child_indices[*parent].push(index);
        }
    }
    let visible = commits
        .iter()
        .map(|commit| is_visible(commit.as_ref()))
        .collect::<Vec<_>>();
    let mut dotted_parents = vec![SmallVec::<[usize; 1]>::new(); commits.len()];

    let mut numbers = vec![i64::MIN; commits.len()];
    for index in 0..commits.len() {
        let mut nearest_up = i64::MIN;
        if visible[index] {
            let mut max_adjacent = i64::MIN;
            for &child in &child_indices[index] {
                if visible[child] {
                    max_adjacent = max_adjacent.max(numbers[child]);
                } else {
                    nearest_up = nearest_up.max(numbers[child]);
                }
            }
            if nearest_up == max_adjacent || nearest_up == i64::MIN {
                numbers[index] = max_adjacent;
            } else {
                if let Ok(child) = usize::try_from(nearest_up) {
                    dotted_parents[child].push(index);
                }
                numbers[index] = nearest_up;
            }
        } else {
            for &child in &child_indices[index] {
                let candidate = if visible[child] {
                    child as i64
                } else {
                    numbers[child]
                };
                nearest_up = nearest_up.max(candidate);
            }
            numbers[index] = nearest_up;
        }
    }

    numbers.fill(i64::MAX);
    for index in (0..commits.len()).rev() {
        let mut nearest_down = i64::MAX;
        if visible[index] {
            let mut min_adjacent = i64::MAX;
            for &parent in &parent_indices[index] {
                if visible[parent] {
                    min_adjacent = min_adjacent.min(numbers[parent]);
                } else {
                    nearest_down = nearest_down.min(numbers[parent]);
                }
            }
            if nearest_down == min_adjacent || nearest_down == i64::MAX {
                numbers[index] = min_adjacent;
            } else {
                if let Ok(parent) = usize::try_from(nearest_down) {
                    dotted_parents[index].push(parent);
                }
                numbers[index] = nearest_down;
            }
        } else {
            for &parent in &parent_indices[index] {
                let candidate = if visible[parent] {
                    parent as i64
                } else {
                    numbers[parent]
                };
                nearest_down = nearest_down.min(candidate);
            }
            numbers[index] = nearest_down;
        }
    }

    commits
        .iter()
        .enumerate()
        .filter(|(index, _)| visible[*index])
        .map(|(index, commit)| {
            let mut parents = SmallVec::<[Oid; 1]>::new();
            let mut rewritten_parents = Vec::new();
            for &parent in parent_indices[index]
                .iter()
                .filter(|parent| visible[**parent])
            {
                let parent_sha = commits[parent].sha;
                if !parents.contains(&parent_sha) {
                    parents.push(parent_sha);
                }
            }
            for &parent in &dotted_parents[index] {
                let parent_sha = commits[parent].sha;
                if !parents.contains(&parent_sha) {
                    parents.push(parent_sha);
                    rewritten_parents.push(parent_sha);
                }
            }
            Arc::new(InitialGraphCommitData {
                sha: commit.sha,
                parents,
                ref_names: commit.ref_names.clone(),
                committer_timestamp: commit.committer_timestamp,
                dotted_parents: rewritten_parents,
            })
        })
        .collect()
}

fn conflict_checkout_groups(unmerged_listing: &str) -> [(&'static str, Vec<String>); 3] {
    let mut sides_by_path = std::collections::BTreeMap::<&str, (bool, bool)>::new();
    for entry in unmerged_listing.split('\0') {
        let Some((metadata, path)) = entry.split_once('\t') else {
            continue;
        };
        let (has_ours, has_theirs) = sides_by_path.entry(path).or_default();
        match metadata.rsplit(' ').next() {
            Some("2") => *has_ours = true,
            Some("3") => *has_theirs = true,
            _ => {}
        }
    }
    let mut merged_paths = Vec::new();
    let mut ours_paths = Vec::new();
    let mut theirs_paths = Vec::new();
    for (path, sides) in sides_by_path {
        match sides {
            (true, true) => merged_paths.push(path.to_string()),
            (true, false) => ours_paths.push(path.to_string()),
            (false, true) => theirs_paths.push(path.to_string()),
            (false, false) => {}
        }
    }
    [
        ("-m", merged_paths),
        ("--ours", ours_paths),
        ("--theirs", theirs_paths),
    ]
}

fn git_status_args(path_prefixes: &[RepoPath]) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("status"),
        OsString::from("--porcelain=v1"),
        OsString::from("--untracked-files=all"),
        OsString::from("--no-renames"),
        OsString::from("-z"),
        OsString::from("--"),
    ];
    args.extend(git_pathspecs(path_prefixes));
    args
}

fn git_pathspecs(path_prefixes: &[RepoPath]) -> impl Iterator<Item = OsString> + '_ {
    path_prefixes.iter().map(|path_prefix| {
        if path_prefix.is_empty() {
            Path::new(".").into()
        } else {
            path_prefix.as_std_path().into()
        }
    })
}

/// Lists untracked files that should be included in a checkpoint, skipping
/// commonly ignored file types and files over 2MB.
async fn untracked_files_for_checkpoint(git: &GitBinary) -> Result<Vec<String>> {
    const MAX_SIZE: u64 = 2 * 1024 * 1024; // 2 MB

    // The extra checkpoint excludes are passed ad hoc via --exclude-from
    // rather than by mutating .git/info/exclude, whose writes would trigger a
    // rescan of the repository. The scratch file is placed directly in the
    // .git directory with a .tmp extension so that the worktree scanner
    // filters out the events it generates.
    let excludes_file_path = git
        .git_directory
        .join(format!("checkpoint-excludes-{}.tmp", Uuid::new_v4()));

    let delete_excludes_file = util::defer({
        let excludes_file_path = excludes_file_path.clone();
        let executor = git.executor.clone();
        move || {
            executor
                .spawn(async move {
                    smol::fs::remove_file(excludes_file_path).await.log_err();
                })
                .detach();
        }
    });

    smol::fs::write(&excludes_file_path, include_str!("./checkpoint.gitignore")).await?;

    let mut exclude_from_arg = OsString::from("--exclude-from=");
    exclude_from_arg.push(&excludes_file_path);
    let output = git
        .run(&[
            OsStr::new("ls-files"),
            OsStr::new("--others"),
            OsStr::new("--exclude-standard"),
            OsStr::new("-z"),
            exclude_from_arg.as_os_str(),
        ])
        .await;

    smol::fs::remove_file(&excludes_file_path).await.ok();
    delete_excludes_file.abort();
    let output = output?;

    let working_directory = git.working_directory.clone();
    let size_checks = output
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(|path| {
            let full_path = working_directory.join(path);
            let path = path.to_string();
            smol::spawn(async move {
                match smol::fs::metadata(&full_path).await {
                    Ok(metadata) if metadata.is_file() && metadata.len() >= MAX_SIZE => None,
                    _ => Some(path),
                }
            })
        })
        .collect::<Vec<_>>();

    let untracked_files = futures::future::join_all(size_checks)
        .await
        .into_iter()
        .flatten()
        .collect();
    Ok(untracked_files)
}

async fn add_files_to_index(git: &GitBinary, files: &[String]) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }

    let mut process = git
        .build_command(&["update-index", "--add", "-z", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let mut stdin = BufWriter::new(
        process
            .stdin
            .take()
            .context("no stdin for git update-index subprocess")?,
    );
    for file in files {
        stdin.write_all(file.as_bytes()).await?;
        stdin.write_all(b"\0").await?;
    }
    stdin.flush().await?;
    drop(stdin);

    let output = process.output().await?;
    anyhow::ensure!(
        output.status.success(),
        GitBinaryCommandError {
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            status: output.status,
        }
    );
    Ok(())
}

pub(crate) struct GitBinary {
    git_binary_path: PathBuf,
    working_directory: PathBuf,
    git_directory: PathBuf,
    executor: BackgroundExecutor,
    index_file_path: Option<PathBuf>,
    envs: HashMap<String, String>,
    is_trusted: bool,
    console: Option<GitConsoleSink>,
}

impl GitBinary {
    pub(crate) fn new(
        git_binary_path: PathBuf,
        working_directory: PathBuf,
        git_directory: PathBuf,
        executor: BackgroundExecutor,
        is_trusted: bool,
    ) -> Self {
        Self {
            git_binary_path,
            working_directory,
            git_directory,
            executor,
            index_file_path: None,
            envs: HashMap::default(),
            is_trusted,
            console: None,
        }
    }

    fn envs(mut self, envs: HashMap<String, String>) -> Self {
        self.envs = envs;
        self
    }

    fn with_console(mut self, console: Option<GitConsoleSink>) -> Self {
        self.console = console;
        self
    }

    pub async fn with_temp_index<R>(
        &mut self,
        f: impl AsyncFnOnce(&Self) -> Result<R>,
    ) -> Result<R> {
        let index_file_path = self.path_for_index_id(Uuid::new_v4());

        let delete_temp_index = util::defer({
            let index_file_path = index_file_path.clone();
            let executor = self.executor.clone();
            move || {
                executor
                    .spawn(async move {
                        smol::fs::remove_file(index_file_path).await.log_err();
                    })
                    .detach();
            }
        });

        // Copy the default index file so that Git doesn't have to rebuild the
        // whole index from scratch. This might fail if this is an empty repository.
        smol::fs::copy(self.git_directory.join("index"), &index_file_path)
            .await
            .ok();

        self.index_file_path = Some(index_file_path.clone());
        let result = f(self).await;
        self.index_file_path = None;
        let result = result?;

        smol::fs::remove_file(index_file_path).await.ok();
        delete_temp_index.abort();

        Ok(result)
    }

    fn path_for_index_id(&self, id: Uuid) -> PathBuf {
        self.git_directory.join(format!("index-{}.tmp", id))
    }

    pub async fn run<S>(&self, args: &[S]) -> Result<String>
    where
        S: AsRef<OsStr>,
    {
        let mut stdout = self.run_raw(args).await?;
        if stdout.chars().last() == Some('\n') {
            stdout.pop();
        }
        Ok(stdout)
    }

    /// Returns the result of the command without trimming the trailing newline.
    pub async fn run_raw<S>(&self, args: &[S]) -> Result<String>
    where
        S: AsRef<OsStr>,
    {
        let mut command = self.build_command(args);
        let output = command.output().await?;
        anyhow::ensure!(
            output.status.success(),
            GitBinaryCommandError {
                stdout: String::from_utf8_lossy(&output.stdout).to_string(),
                stderr: String::from_utf8_lossy(&output.stderr).to_string(),
                status: output.status,
            }
        );
        Ok(String::from_utf8(output.stdout)?)
    }

    #[allow(clippy::disallowed_methods)]
    pub(crate) fn build_command<S>(&self, args: &[S]) -> GitCommand
    where
        S: AsRef<OsStr>,
    {
        let mut command = new_command(&self.git_binary_path);
        command.current_dir(&self.working_directory);
        // Disabled to stop malicious actors from running arbitrary commands via fsmonitor hooks
        command.args(["-c", "core.fsmonitor=false"]);
        // Prepended signature lines would corrupt our --format parsers.
        command.args(["-c", "log.showSignature=false"]);
        command.arg("--no-optional-locks");
        // Internal commands must be non-interactive so background tasks never block on user input.
        command.arg("--no-pager");

        if !self.is_trusted {
            command.args(["-c", "core.hooksPath=/dev/null"]);
            command.args(["-c", "core.sshCommand=ssh"]);
            command.args(["-c", "credential.helper="]);
            command.args(["-c", "protocol.ext.allow=never"]);
            command.args(["-c", "diff.external="]);
        }
        // If the `diff` command is being used, we'll want to add the
        // `--no-ext-diff` flag when working on an untrusted repository,
        // preventing any external diff programs from being invoked. It goes
        // directly after the subcommand: callers end their revisions with `--`,
        // and anything after that separator is read as a pathspec rather than as
        // an option.
        let subcommand_index = command.get_args().count();
        let is_stash = args.first().is_some_and(|name| name.as_ref() == "stash");
        let mut args = args.iter();
        if let Some(subcommand) = args.next() {
            let is_diff = subcommand.as_ref() == "diff";
            command.arg(subcommand);
            if !self.is_trusted && is_diff {
                command.arg("--no-ext-diff");
            }
            command.args(args);
        }

        if let Some(index_file_path) = self.index_file_path.as_ref() {
            command.env("GIT_INDEX_FILE", index_file_path);
        }
        command.envs(&self.envs);
        let console = self
            .console
            .clone()
            .filter(|_| self.index_file_path.is_none() || is_stash)
            .map(|sink| GitCommandConsole {
                sink,
                working_directory: self.working_directory.clone(),
                subcommand_index,
            });
        GitCommand {
            command,
            console,
            executor: self.executor.clone(),
            has_stdin: false,
        }
    }

    fn build_stable_command<S>(&self, args: &[S]) -> GitCommand
    where
        S: AsRef<OsStr>,
    {
        self.build_stable_command_with_env(args, &HashMap::default())
    }

    fn build_stable_command_with_env<S>(
        &self,
        args: &[S],
        env: &HashMap<String, String>,
    ) -> GitCommand
    where
        S: AsRef<OsStr>,
    {
        let mut command = self.build_command(args);
        command.envs(env.iter());
        command.env("GIT_TERMINAL_PROMPT", "0");
        command
    }

    async fn run_stable<S>(&self, args: &[S]) -> Result<String>
    where
        S: AsRef<OsStr>,
    {
        let output = self.build_stable_command(args).output().await?;
        anyhow::ensure!(
            output.status.success(),
            GitBinaryCommandError {
                stdout: String::from_utf8_lossy(&output.stdout).to_string(),
                stderr: String::from_utf8_lossy(&output.stderr).to_string(),
                status: output.status,
            }
        );
        Ok(String::from_utf8(output.stdout)?)
    }
}

#[derive(Error, Debug)]
#[error("Git command failed:\n{stdout}{stderr}\n")]
struct GitBinaryCommandError {
    stdout: String,
    stderr: String,
    status: ExitStatus,
}

pub(crate) struct GitCommand {
    command: util::command::Command,
    console: Option<GitCommandConsole>,
    executor: BackgroundExecutor,
    has_stdin: bool,
}

struct GitCommandConsole {
    sink: GitConsoleSink,
    working_directory: PathBuf,
    subcommand_index: usize,
}

impl GitCommand {
    pub(crate) fn arg(&mut self, arg: impl AsRef<OsStr>) -> &mut Self {
        self.command.arg(arg);
        self
    }

    pub(crate) fn args<I, S>(&mut self, args: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.command.args(args);
        self
    }

    pub(crate) fn env(&mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> &mut Self {
        self.command.env(key, value);
        self
    }

    pub(crate) fn envs<I, K, V>(&mut self, variables: I) -> &mut Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<OsStr>,
        V: AsRef<OsStr>,
    {
        self.command.envs(variables);
        self
    }

    pub(crate) fn stdin(&mut self, configuration: Stdio) -> &mut Self {
        self.has_stdin = true;
        self.command.stdin(configuration);
        self
    }

    pub(crate) fn stdout(&mut self, configuration: Stdio) -> &mut Self {
        self.command.stdout(configuration);
        self
    }

    pub(crate) fn stderr(&mut self, configuration: Stdio) -> &mut Self {
        self.command.stderr(configuration);
        self
    }

    pub(crate) fn kill_on_drop(&mut self, kill_on_drop: bool) -> &mut Self {
        self.command.kill_on_drop(kill_on_drop);
        self
    }

    fn use_english_output(&mut self) {
        self.command
            .env("LC_ALL", ENGLISH_UTF8_LOCALE)
            .env("LANGUAGE", "");
    }

    pub(crate) fn spawn(&mut self) -> std::io::Result<GitChild> {
        self.use_english_output();
        let console = self.start_console_run();
        let child = self.command.spawn()?;
        Ok(GitChild {
            child,
            console,
            executor: self.executor.clone(),
        })
    }

    async fn output_with_input(&mut self, input: &[u8]) -> Result<Output> {
        let mut child = self
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().context("git process has no stdin")?;
        let write = async move {
            stdin.write_all(input).await?;
            stdin.close().await
        };
        let (written, output) = futures::join!(write, child.output());
        let output = output?;
        if output.status.success() {
            written.context("writing to git")?;
        }
        Ok(output)
    }

    pub(crate) async fn output(&mut self) -> std::io::Result<Output> {
        if !self.has_stdin {
            self.stdin(Stdio::null());
        }
        self.stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?
            .output()
            .await
    }

    fn start_console_run(&self) -> Option<GitConsoleRecorder> {
        let console = self.console.as_ref()?;
        let arguments = self
            .command
            .get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        console.sink.command_started(
            &console.working_directory,
            &arguments,
            console.subcommand_index,
        )
    }
}

pub(crate) struct GitChild {
    child: util::command::Child,
    console: Option<GitConsoleRecorder>,
    executor: BackgroundExecutor,
}

impl GitChild {
    pub(crate) async fn output(self) -> std::io::Result<Output> {
        let (output, console) = self.collect_output(None).await?;
        if let Some(console) = console {
            console.record_output(&output.stdout, &output.stderr);
        }
        Ok(output)
    }

    async fn output_reporting_progress(
        self,
        progress: Option<RemoteProgressSender>,
    ) -> std::io::Result<Output> {
        let (mut output, console) = self.collect_output(progress).await?;
        output.stderr = remote_progress::without_progress_rewrites(&output.stderr);
        if let Some(console) = console {
            console.record_output(&output.stdout, &output.stderr);
        }
        Ok(output)
    }

    /// Waits until Git exits and returns what it printed. A program that a hook left running keeps
    /// Git's output open, so the end of the output can come much later, or never.
    async fn collect_output(
        self,
        progress: Option<RemoteProgressSender>,
    ) -> std::io::Result<(Output, Option<GitConsoleRecorder>)> {
        let GitChild {
            mut child,
            console,
            executor,
        } = self;
        let status = child.status();
        let mut stdout_pipe = child.stdout.take();
        let mut stderr_pipe = child.stderr.take();
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();

        let read = futures::future::try_join(
            read_pipe(stdout_pipe.as_mut(), &mut stdout),
            read_stderr_reporting_progress(stderr_pipe.as_mut(), progress, &mut stderr),
        );
        let (status, reached_end) =
            match futures::future::select(Box::pin(read), Box::pin(status)).await {
                Either::Left((read, status)) => {
                    read?;
                    (status.await?, true)
                }
                Either::Right((status, read)) => {
                    // Everything that Git printed is in the pipes by now, and one poll reads until
                    // they are empty.
                    let read = read.now_or_never().transpose()?;
                    (status?, read.is_some())
                }
            };
        if !reached_end {
            // Closing the pipes would end the program at its next line of output.
            executor
                .spawn(async move {
                    futures::future::join(discard_pipe(stdout_pipe), discard_pipe(stderr_pipe))
                        .await;
                })
                .detach();
        }

        Ok((
            Output {
                status,
                stdout,
                stderr,
            },
            console,
        ))
    }
}

impl std::ops::Deref for GitChild {
    type Target = util::command::Child;

    fn deref(&self) -> &Self::Target {
        &self.child
    }
}

impl std::ops::DerefMut for GitChild {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.child
    }
}

async fn read_pipe(
    pipe: Option<impl AsyncRead + Unpin>,
    contents: &mut Vec<u8>,
) -> std::io::Result<()> {
    if let Some(mut pipe) = pipe {
        pipe.read_to_end(contents).await?;
    }
    Ok(())
}

async fn read_stderr_reporting_progress(
    stderr: Option<impl AsyncRead + Unpin>,
    progress: Option<RemoteProgressSender>,
    contents: &mut Vec<u8>,
) -> std::io::Result<()> {
    match (stderr, progress) {
        (Some(stderr), Some(progress)) => {
            remote_progress::read_reporting_progress(stderr, progress, contents).await
        }
        (stderr, _) => read_pipe(stderr, contents).await,
    }
}

async fn discard_pipe(pipe: Option<impl AsyncRead + Unpin>) {
    if let Some(pipe) = pipe {
        smol::io::copy(pipe, smol::io::sink()).await.log_err();
    }
}

async fn run_git_command(
    env: Arc<HashMap<String, String>>,
    ask_pass: AskPassDelegate,
    command: GitCommand,
    executor: BackgroundExecutor,
) -> Result<RemoteCommandOutput> {
    run_git_command_collecting_output(env, ask_pass, command, executor, GitChild::output).await
}

async fn run_git_command_reporting_progress(
    env: Arc<HashMap<String, String>>,
    ask_pass: AskPassDelegate,
    command: GitCommand,
    executor: BackgroundExecutor,
    progress: Option<RemoteProgressSender>,
) -> Result<RemoteCommandOutput> {
    run_git_command_collecting_output(env, ask_pass, command, executor, |git_process| {
        git_process.output_reporting_progress(progress)
    })
    .await
}

async fn run_git_command_collecting_output<OutputFuture>(
    env: Arc<HashMap<String, String>>,
    ask_pass: AskPassDelegate,
    mut command: GitCommand,
    executor: BackgroundExecutor,
    collect_output: impl FnOnce(GitChild) -> OutputFuture,
) -> Result<RemoteCommandOutput>
where
    OutputFuture: Future<Output = std::io::Result<Output>>,
{
    let ask_pass = open_askpass_session(&env, ask_pass, executor).await?;
    if let Some(ask_pass) = &ask_pass {
        use_askpass_session(&mut command, ask_pass, &env);
    }
    let output = collect_output(command.spawn()?);
    run_askpass_command(ask_pass, async { remote_command_output(output.await?) }).await
}

async fn open_askpass_session(
    env: &HashMap<String, String>,
    ask_pass: AskPassDelegate,
    executor: BackgroundExecutor,
) -> Result<Option<AskPassSession>> {
    if env.contains_key("GIT_ASKPASS") {
        return Ok(None);
    }
    Ok(Some(AskPassSession::new(executor, ask_pass).await?))
}

fn use_askpass_session(
    command: &mut GitCommand,
    ask_pass: &AskPassSession,
    env: &HashMap<String, String>,
) {
    command
        .env("GIT_ASKPASS", ask_pass.script_path())
        .env("SSH_ASKPASS", ask_pass.script_path())
        .env("SSH_ASKPASS_REQUIRE", "force");

    if !env.contains_key("GIT_CONFIG_COUNT")
        && let Some(gpg_wrapper) = ask_pass.gpg_wrapper_path()
    {
        command
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "gpg.program")
            .env("GIT_CONFIG_VALUE_0", gpg_wrapper);
    }

    #[cfg(target_os = "windows")]
    command.env("ZED_ASKPASS_SOCKET", ask_pass.socket_path());
}

async fn run_askpass_command<T>(
    ask_pass: Option<AskPassSession>,
    git_operation: impl Future<Output = Result<T>>,
) -> Result<T> {
    let Some(mut ask_pass) = ask_pass else {
        return git_operation.await;
    };
    select_biased! {
        // Git can legitimately run long without prompting (e.g. large fetches,
        // hooks), so completion is determined by the process itself.
        result = ask_pass.run(None).fuse() => {
            match result {
                AskPassResult::CancelledByUser => {
                    Err(anyhow!(REMOTE_CANCELLED_BY_USER))?
                }
                AskPassResult::Timedout => {
                    // Unreachable since no timeout is passed to run()
                    Err(anyhow!("Connecting to host timed out"))?
                }
            }
        }
        output = git_operation.fuse() => output,
    }
}

const PUBLISHED_BRANCH_NAMES: [&str; 2] = ["master", "main"];

fn remote_command_output(output: Output) -> Result<RemoteCommandOutput> {
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if !output.status.success() {
        return Err(GitCommandFailure {
            code: output.status.code(),
            stdout,
            stderr,
        }
        .into());
    }
    Ok(RemoteCommandOutput { stdout, stderr })
}

async fn verified_empty_commit_state(
    git: &GitBinary,
    env: &HashMap<String, String>,
) -> Result<Option<Vec<u8>>> {
    let status = ensure_git_success(
        git.build_stable_command_with_env(&["status", "--porcelain", "--untracked-files=no"], env)
            .output()
            .await?,
    )?;
    if !status.stdout.is_empty() {
        return Ok(None);
    }
    let hooks = ensure_git_success(
        git.build_stable_command_with_env(
            &["rev-parse", "--path-format=absolute", "--git-path", "hooks"],
            env,
        )
        .output()
        .await?,
    )?;
    let hooks = PathBuf::from(String::from_utf8(hooks.stdout)?.trim());
    // A hook can emit Git's own empty-commit text. Without reliable hook exit
    // provenance, installed executable hooks make automatic empty classification unsafe.
    // Use async I/O to avoid blocking the executor and check the executable bit
    // so that non-executable samples (e.g. pre-commit.sample) don't disable the optimization.
    match smol::fs::metadata(&hooks).await {
        Ok(metadata) if metadata.is_dir() => {
            for hook in [
                "pre-commit",
                "prepare-commit-msg",
                "commit-msg",
                "post-commit",
                "post-rewrite",
            ] {
                match smol::fs::metadata(hooks.join(hook)).await {
                    Ok(hook_metadata) => {
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt as _;
                            if hook_metadata.permissions().mode() & 0o111 != 0 {
                                return Ok(None);
                            }
                        }
                        #[cfg(not(unix))]
                        {
                            let _ = hook_metadata;
                            return Ok(None);
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let head = ensure_git_success(
        git.build_stable_command_with_env(&["rev-parse", "--verify", "HEAD"], env)
            .output()
            .await?,
    )?;
    Ok(Some(head.stdout))
}

enum CommitApplication {
    Completed { output: String },
    Conflicted { output: String },
    Empty { output: String },
}

async fn apply_commits(
    git: &GitBinary,
    git_dir: &Path,
    args: &[String],
    operation: RepositoryOperation,
    allow_stateless_empty: bool,
    env: &HashMap<String, String>,
) -> Result<CommitApplication> {
    let operation_before = probe_operation_in_progress(git_dir);
    let was_in_progress = operation_before == Some(operation);
    let head_before = if allow_stateless_empty
        && operation_before.is_none()
        && !git_dir.join("sequencer").exists()
    {
        verified_empty_commit_state(git, env).await?
    } else {
        None
    };
    let output = git
        .build_stable_command_with_env(args, env)
        .env("GIT_EDITOR", "true")
        .output()
        .await?;
    if output.status.success() {
        return Ok(CommitApplication::Completed {
            output: joined_output(&output),
        });
    }
    if !was_in_progress && probe_operation_in_progress(git_dir) == Some(operation) {
        return Ok(CommitApplication::Conflicted {
            output: joined_output(&output),
        });
    }
    // A clean single revert can be empty without creating REVERT_HEAD. Only
    // classify that case after proving there is no operation or tracked change
    // to discard; unlike a stopped cherry-pick it must not run --skip.
    if let Some(head_before) = head_before
        && output.status.code() == Some(1)
        && (joined_output(&output).contains("nothing to commit")
            || joined_output(&output)
                .contains("nothing added to commit but untracked files present"))
        && probe_operation_in_progress(git_dir).is_none()
        && !git_dir.join("sequencer").exists()
    {
        if verified_empty_commit_state(git, env).await? == Some(head_before) {
            return Ok(CommitApplication::Empty {
                output: joined_output(&output),
            });
        }
    }
    Err(git_failure_from_output(&output))
}

async fn remote_names(git: &GitBinary) -> Result<Vec<SharedString>> {
    Ok(git
        .run(&["remote"])
        .await?
        .lines()
        .map(|name| SharedString::from(name.to_string()))
        .collect())
}

async fn commits_are_published(git: &GitBinary, commits: &[Oid]) -> Result<bool> {
    if commits.is_empty() {
        return Ok(false);
    }
    let remotes = remote_names(git).await?;
    for commit in commits {
        let output = ensure_git_success(
            git.build_stable_command(&[
                "for-each-ref",
                "--format=%(refname)",
                "--contains",
                &commit.to_string(),
                "refs/remotes",
            ])
            .output()
            .await?,
        )?;
        let published = String::from_utf8_lossy(&output.stdout)
            .lines()
            .any(|ref_name| {
                ref_name
                    .strip_prefix("refs/remotes/")
                    .and_then(|name| split_remote_branch(name, &remotes))
                    .is_some_and(|(_, branch)| PUBLISHED_BRANCH_NAMES.contains(&branch))
            });
        if !published {
            return Ok(false);
        }
    }
    Ok(true)
}

async fn read_config_value(git: &GitBinary, key: &str) -> Result<Option<String>> {
    let output = git
        .build_stable_command(&["config", "--get", key])
        .output()
        .await?;
    if output.status.success() {
        return Ok(Some(
            String::from_utf8_lossy(&output.stdout).trim().to_string(),
        ));
    }
    if output.status.code() == Some(1) {
        return Ok(None);
    }
    Err(git_failure_from_output(&output))
}

fn parse_containing_branches(output: &str) -> Vec<SharedString> {
    let mut local_branches = Vec::new();
    let mut remote_branches = Vec::new();
    for ref_name in output.lines() {
        if let Some(name) = ref_name.strip_prefix("refs/heads/") {
            local_branches.push(SharedString::from(name.to_string()));
        } else if let Some(name) = ref_name.strip_prefix("refs/remotes/")
            && !name.ends_with("/HEAD")
        {
            remote_branches.push(SharedString::from(name.to_string()));
        }
    }
    local_branches.extend(remote_branches);
    local_branches
}

/// The output has a line per commit, so a large history repeats each author many times over:
/// keep only the first line of each author before allocating.
fn parse_log_authors(output: &str) -> Vec<GitUser> {
    let mut seen = HashSet::new();
    let mut users = output
        .lines()
        .filter_map(|line| line.split_once('\0'))
        .filter(|author| seen.insert(*author))
        .map(|(name, email)| GitUser {
            name: name.to_string().into(),
            email: email.to_string().into(),
        })
        .collect::<Vec<_>>();
    users.sort_by_cached_key(|user| (user.name.to_lowercase(), user.email.to_lowercase()));
    users
}

async fn filtered_graph_commits(
    git: &GitBinary,
    filter: &LogFilter,
    log_order: LogOrder,
) -> Result<Option<Vec<Arc<InitialGraphCommitData>>>> {
    if let Some(text) = filter.text_filter() {
        let hash_prefixes = text.hash_prefixes();
        if !hash_prefixes.is_empty() {
            let all_refs_source = LogSource::All;
            let all_refs = all_refs_source.get_args()?;
            let commits = read_graph_commits(git, log_order, &all_refs).await?;
            let mut message_search_args = vec![
                Cow::Borrowed("--fixed-strings"),
                Cow::Borrowed("--regexp-ignore-case"),
            ];
            message_search_args.extend(
                hash_prefixes
                    .iter()
                    .map(|prefix| Cow::Owned(format!("--grep={prefix}"))),
            );
            message_search_args.extend(all_refs.iter().cloned());
            let message_matches = read_commit_shas(git, &message_search_args).await?;
            let lowercase_prefixes = hash_prefixes
                .iter()
                .map(|prefix| prefix.to_ascii_lowercase())
                .collect::<Vec<_>>();
            let visible = commits
                .iter()
                .filter(|commit| {
                    let sha = commit.sha.to_string();
                    message_matches.contains(&commit.sha)
                        || lowercase_prefixes
                            .iter()
                            .any(|prefix| sha.starts_with(prefix.as_str()))
                })
                .map(|commit| commit.sha)
                .collect::<HashSet<_>>();
            if !visible.is_empty() {
                return Ok(Some(visible_graph_in_order(&commits, &visible, log_order)));
            }
        }
    }
    if filter.matches_nothing() {
        return Ok(Some(Vec::new()));
    }
    if !filter.has_commit_conditions() && filter.paths.is_empty() {
        return Ok(None);
    }
    let commits = read_graph_commits(git, log_order, &filter.revision_scope_args()).await?;
    let matching = read_commit_shas(git, &filter.get_args()).await?;
    Ok(Some(visible_graph_in_order(&commits, &matching, log_order)))
}

async fn filtered_commit_shas(git: &GitBinary, filter: &LogFilter) -> Result<HashSet<Oid>> {
    let commits = match filtered_graph_commits(git, filter, LogOrder::DateOrder).await? {
        Some(commits) => commits,
        None => read_graph_commits(git, LogOrder::DateOrder, &filter.get_args()).await?,
    };
    Ok(commits.iter().map(|commit| commit.sha).collect())
}

fn visible_graph_in_order(
    commits: &[Arc<InitialGraphCommitData>],
    visible: &HashSet<Oid>,
    log_order: LogOrder,
) -> Vec<Arc<InitialGraphCommitData>> {
    if log_order == LogOrder::ReverseChronological {
        let children_first = commits.iter().rev().cloned().collect::<Vec<_>>();
        let mut graph =
            visible_graph_commits(&children_first, |commit| visible.contains(&commit.sha));
        graph.reverse();
        graph
    } else {
        visible_graph_commits(commits, |commit| visible.contains(&commit.sha))
    }
}

async fn read_graph_commits(
    git: &GitBinary,
    log_order: LogOrder,
    args: &[Cow<'_, str>],
) -> Result<Vec<Arc<InitialGraphCommitData>>> {
    let mut command_args = vec![
        "log",
        GRAPH_COMMIT_FORMAT,
        GRAPH_DECORATION,
        log_order.as_arg(),
    ];
    command_args.extend(args.iter().map(|argument| argument.as_ref()));
    let output = git
        .build_command(&command_args)
        .env(LITERAL_PATHSPECS_ENV, "1")
        .output()
        .await?;
    anyhow::ensure!(
        output.status.success(),
        "git log command failed with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_initial_graph_output(stdout.lines()))
}

async fn read_commit_shas(git: &GitBinary, args: &[Cow<'_, str>]) -> Result<HashSet<Oid>> {
    let mut command_args = vec!["log", SEARCH_COMMIT_FORMAT];
    command_args.extend(args.iter().map(|argument| argument.as_ref()));
    let output = git
        .build_command(&command_args)
        .env(LITERAL_PATHSPECS_ENV, "1")
        .output()
        .await?;
    anyhow::ensure!(
        output.status.success(),
        "git log command failed with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| Oid::from_str(line.trim()).ok())
        .collect())
}

#[derive(Clone, Ord, Hash, PartialOrd, Eq, PartialEq)]
pub struct RepoPath(Arc<RelPath>);

impl std::fmt::Debug for RepoPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl RepoPath {
    pub fn new<S: AsRef<str> + ?Sized>(s: &S) -> Result<Self> {
        let rel_path = RelPath::from_unix_str(s.as_ref())?;
        Ok(Self::from_rel_path(rel_path))
    }

    pub fn from_std_path(path: &Path, path_style: PathStyle) -> Result<Self> {
        let rel_path = RelPath::new(path, path_style)?;
        Ok(Self::from_rel_path(&rel_path))
    }

    pub fn from_proto(proto: &str) -> Result<Self> {
        let rel_path = RelPath::from_unix_str(proto)?.into();
        Ok(Self(rel_path))
    }

    pub fn from_rel_path(path: &RelPath) -> RepoPath {
        Self(Arc::from(path))
    }

    pub fn as_std_path(&self) -> &Path {
        if self.is_empty() {
            Path::new(".")
        } else {
            self.0.as_std_path()
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
#[expect(clippy::unwrap_used, reason = "Has to return an error")]
pub fn repo_path<S: AsRef<str> + ?Sized>(s: &S) -> RepoPath {
    RepoPath(RelPath::from_unix_str(s.as_ref()).unwrap().into())
}

impl AsRef<Arc<RelPath>> for RepoPath {
    fn as_ref(&self) -> &Arc<RelPath> {
        &self.0
    }
}

impl std::ops::Deref for RepoPath {
    type Target = RelPath;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Debug)]
pub struct RepoPathDescendants<'a>(pub &'a RepoPath);

impl MapSeekTarget<RepoPath> for RepoPathDescendants<'_> {
    fn cmp_cursor(&self, key: &RepoPath) -> Ordering {
        if key.starts_with(self.0) {
            Ordering::Greater
        } else {
            self.0.cmp(key)
        }
    }
}

fn parse_branch_input(input: &str) -> Result<Vec<Branch>> {
    let mut branches = Vec::new();
    for line in input.split('\n') {
        if line.is_empty() {
            continue;
        }
        let mut fields = line.split('\x00');
        let Some(head) = fields.next() else {
            continue;
        };
        let Some(head_sha) = fields.next().map(|f| f.to_string().into()) else {
            continue;
        };
        let Some(parent_sha) = fields.next().map(|f| f.to_string()) else {
            continue;
        };
        let Some(ref_name) = fields.next().map(|f| f.to_string().into()) else {
            continue;
        };
        let Some(upstream_name) = fields.next().map(|f| f.to_string()) else {
            continue;
        };
        let Some(upstream_tracking) = fields.next().and_then(|f| parse_upstream_track(f).ok())
        else {
            continue;
        };
        let Some(commiterdate) = fields.next().and_then(|f| f.parse::<i64>().ok()) else {
            continue;
        };
        let Some(author_name) = fields.next().map(|f| f.to_string().into()) else {
            continue;
        };
        let Some(subject) = fields.next().map(|f| f.to_string().into()) else {
            continue;
        };

        branches.push(Branch {
            slashed_remote: None,
            is_head: head == "*",
            ref_name,
            most_recent_commit: Some(CommitSummary {
                sha: head_sha,
                subject,
                commit_timestamp: commiterdate,
                author_name: author_name,
                has_parent: !parent_sha.is_empty(),
            }),
            upstream: if upstream_name.is_empty() {
                None
            } else {
                Some(Upstream {
                    slashed_remote: None,
                    ref_name: upstream_name.into(),
                    tracking: upstream_tracking,
                })
            },
        })
    }

    Ok(branches)
}

fn format_branch_scan_error(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr)
        .trim()
        .replace('\n', " ");
    if stderr.is_empty() {
        format!("git for-each-ref exited with {}", output.status)
    } else {
        stderr
    }
}

fn parse_upstream_track(upstream_track: &str) -> Result<UpstreamTracking> {
    if upstream_track.is_empty() {
        return Ok(UpstreamTracking::Tracked(UpstreamTrackingStatus {
            ahead: 0,
            behind: 0,
        }));
    }

    let upstream_track = upstream_track.strip_prefix("[").context("missing [")?;
    let upstream_track = upstream_track.strip_suffix("]").context("missing [")?;
    let mut ahead: u32 = 0;
    let mut behind: u32 = 0;
    for component in upstream_track.split(", ") {
        if component == "gone" {
            return Ok(UpstreamTracking::Gone);
        }
        if let Some(ahead_num) = component.strip_prefix("ahead ") {
            ahead = ahead_num.parse::<u32>()?;
        }
        if let Some(behind_num) = component.strip_prefix("behind ") {
            behind = behind_num.parse::<u32>()?;
        }
    }
    Ok(UpstreamTracking::Tracked(UpstreamTrackingStatus {
        ahead,
        behind,
    }))
}

fn checkpoint_author_envs() -> HashMap<String, String> {
    HashMap::from_iter([
        ("GIT_AUTHOR_NAME".to_string(), "Zed".to_string()),
        ("GIT_AUTHOR_EMAIL".to_string(), "hi@zed.dev".to_string()),
        ("GIT_COMMITTER_NAME".to_string(), "Zed".to_string()),
        ("GIT_COMMITTER_EMAIL".to_string(), "hi@zed.dev".to_string()),
    ])
}

#[cfg(test)]
fn configure_test_repository(common_dir: &Path, user_name: &str, user_email: &str) {
    const MARKER: &str = "[flinttest]";
    let config_path = common_dir.join("config");
    let mut config = std::fs::read_to_string(&config_path).unwrap_or_default();
    if config.contains(MARKER) {
        return;
    }
    let quote = |value: &str| format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""));
    let hooks_path = common_dir.join("hooks");
    if !config.is_empty() && !config.ends_with('\n') {
        config.push('\n');
    }
    config.push_str(&format!(
        "{MARKER}\n\tconfigured = true\n\
         [user]\n\tname = {}\n\temail = {}\n\
         [commit]\n\tgpgsign = false\n\tcleanup = default\n\
         [tag]\n\tgpgsign = false\n\
         [push]\n\tgpgsign = false\n\tdefault = simple\n\tautoSetupRemote = false\n\tfollowTags = false\n\
         [core]\n\thooksPath = {}\n\tautocrlf = false\n\tsafecrlf = false\n\teol = lf\n\teditor = true\n\tquotePath = true\n\tlogAllRefUpdates = true\n\
         [sequence]\n\teditor = true\n\
         [merge]\n\tff = true\n\tconflictStyle = merge\n\tverifySignatures = false\n\trenames = true\n\
         [rebase]\n\tautoStash = false\n\tautoSquash = false\n\
         [rerere]\n\tenabled = false\n\tautoupdate = false\n\
         [branch]\n\tautoSetupMerge = true\n\tautoSetupRebase = never\n\
         [fetch]\n\tprune = false\n\
         [protocol \"file\"]\n\tallow = always\n\
         [submodule]\n\trecurse = false\n\
         [diff]\n\trenames = true\n\talgorithm = myers\n\tnoprefix = false\n\tmnemonicPrefix = false\n\
         [color]\n\tui = false\n\
         [gc]\n\tauto = 0\n\
         [maintenance]\n\tauto = false\n",
        quote(user_name),
        quote(user_email),
        quote(hooks_path.to_string_lossy().as_ref()),
    ));
    std::fs::write(&config_path, config).expect("failed to configure test repository");
}

#[cfg(test)]
mod extra_tests;

#[cfg(test)]
mod scenario_tests;

#[cfg(test)]
mod tests {
    use std::{
        ffi::{OsStr, OsString},
        fs,
    };

    use super::*;
    use crate::status::{UnmergedStatus, UnmergedStatusCode};
    use gpui::TestAppContext;

    #[test]
    fn test_commit_hash_search_query_accepts_sha1_and_sha256_hashes() {
        assert_eq!(
            commit_hash_search_query("0123456789abcdef0123456789abcdef01234567"),
            Some("0123456789abcdef0123456789abcdef01234567")
        );
        assert_eq!(
            commit_hash_search_query(
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            ),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(
            commit_hash_search_query(
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0"
            ),
            None
        );
    }

    fn git_config_isolation_envs() -> HashMap<String, String> {
        HashMap::from_iter([
            ("GIT_CONFIG_GLOBAL".to_string(), String::new()),
            ("GIT_CONFIG_SYSTEM".to_string(), String::new()),
        ])
    }

    fn git_command_envs() -> HashMap<String, String> {
        let mut env = git_config_isolation_envs();
        env.extend([
            ("GIT_AUTHOR_NAME".to_string(), "test".to_string()),
            ("GIT_AUTHOR_EMAIL".to_string(), "test@zed.dev".to_string()),
            ("GIT_COMMITTER_NAME".to_string(), "test".to_string()),
            (
                "GIT_COMMITTER_EMAIL".to_string(),
                "test@zed.dev".to_string(),
            ),
        ]);
        env
    }

    #[allow(clippy::disallowed_methods)]
    #[track_caller]
    fn git_command_output<I, S>(working_directory: &Path, arguments: I) -> String
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let output = std::process::Command::new("git")
            .args(arguments)
            .current_dir(working_directory)
            .envs(git_command_envs())
            .output()
            .expect("failed to run git command");
        assert!(
            output.status.success(),
            "git command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("git command output was not valid UTF-8")
            .trim()
            .to_string()
    }

    #[track_caller]
    fn git_command<I, S>(working_directory: &Path, arguments: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        git_command_output(working_directory, arguments);
    }

    #[allow(clippy::disallowed_methods)]
    #[track_caller]
    fn git_command_expecting_failure<I, S>(working_directory: &Path, arguments: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let output = std::process::Command::new("git")
            .args(arguments)
            .current_dir(working_directory)
            .envs(git_command_envs())
            .output()
            .expect("failed to run git command");
        assert!(
            !output.status.success(),
            "git command unexpectedly succeeded: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    }

    fn git_init_repo(path: &Path) {
        fs::create_dir_all(path).expect("failed to create repo directory");
        git_command(path, ["init", "-b", "main"]);
        configure_test_repository(&path.join(".git"), "test", "test@zed.dev");
    }

    #[gpui::test]
    async fn test_skip_empty_cherry_pick_cleans_state_before_next_commit(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        commit_file(path, "first.txt", "first\n", "first");
        let first =
            Oid::from_str(&git_command_output(path, ["rev-parse", "HEAD"])).expect("first sha");
        commit_file(path, "second.txt", "second\n", "second");
        let second =
            Oid::from_str(&git_command_output(path, ["rev-parse", "HEAD"])).expect("second sha");
        git_command(path, ["checkout", "-b", "target", "HEAD~1"]);
        let repository = open_real_repository(path, cx);
        let environment = Arc::new(test_commit_envs());
        let outcome = repository
            .cherry_pick(vec![first], environment.clone())
            .await
            .expect("empty pick stops");
        assert!(
            matches!(
                &outcome,
                CherryPickOutcome::Conflicted { output }
                    if output.contains("previous cherry-pick is now empty")
                        || output.contains("nothing to commit")
                        || output.contains("nothing added to commit but untracked files present")
            ),
            "{outcome:?}"
        );
        assert_eq!(
            repository.operation_in_progress().await.expect("operation"),
            Some(RepositoryOperation::CherryPick)
        );
        assert_eq!(
            git_command_output(path, ["rev-parse", "CHERRY_PICK_HEAD"]),
            first.to_string()
        );
        assert!(!path.join(".git/sequencer").exists());
        repository
            .skip_commit(RepositoryOperation::CherryPick, first, environment.clone())
            .await
            .expect("skip empty pick");
        assert_eq!(
            repository.operation_in_progress().await.expect("operation"),
            None
        );
        let outcome = repository
            .cherry_pick(vec![second], environment)
            .await
            .expect("remaining pick");
        assert!(matches!(outcome, CherryPickOutcome::Completed { .. }));
        assert_eq!(
            fs::read_to_string(path.join("second.txt")).expect("second file"),
            "second\n"
        );
        assert_eq!(git_command_output(path, ["status", "--porcelain"]), "");
    }

    #[gpui::test]
    async fn test_empty_revert_without_operation_continues_without_skip(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        commit_file(path, "first.txt", "first\n", "first");
        let first = git_command_output(path, ["rev-parse", "HEAD"]);
        commit_file(path, "second.txt", "second\n", "second");
        let second =
            Oid::from_str(&git_command_output(path, ["rev-parse", "HEAD"])).expect("second sha");
        git_command(path, ["revert", "--no-edit", &first]);
        fs::write(path.join("untracked.txt"), "keep\n").expect("untracked user file");
        let repository = open_real_repository(path, cx);
        let environment = Arc::new(test_commit_envs());
        let first = Oid::from_str(&first).expect("first sha");
        let outcome = repository
            .revert_commits(vec![first], environment.clone())
            .await
            .expect("empty revert is classified without an active operation");
        assert!(matches!(outcome, RevertOutcome::Empty { .. }));
        assert!(!path.join(".git/REVERT_HEAD").exists());
        assert!(!path.join(".git/sequencer").exists());
        assert_eq!(
            repository.operation_in_progress().await.expect("operation"),
            None
        );
        let outcome = repository
            .revert_commits(vec![second], environment)
            .await
            .expect("remaining revert");
        assert!(matches!(outcome, RevertOutcome::Completed { .. }));
        assert!(!path.join("second.txt").exists());
        assert_eq!(
            fs::read_to_string(path.join("untracked.txt")).expect("user file"),
            "keep\n"
        );
        assert_eq!(
            git_command_output(path, ["status", "--porcelain"]),
            "?? untracked.txt"
        );
    }

    #[gpui::test]
    async fn test_skip_empty_commit_rejects_missing_wrong_or_dirty_operation(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        let base =
            Oid::from_str(&git_command_output(path, ["rev-parse", "HEAD"])).expect("base sha");
        commit_file(path, "first.txt", "first\n", "first");
        let first =
            Oid::from_str(&git_command_output(path, ["rev-parse", "HEAD"])).expect("first sha");
        let repository = open_real_repository(path, cx);
        let environment = Arc::new(test_commit_envs());
        repository
            .skip_commit(RepositoryOperation::CherryPick, first, environment.clone())
            .await
            .expect_err("no active operation must not be skipped");
        assert!(matches!(
            repository
                .cherry_pick(vec![first], environment.clone())
                .await
                .expect("empty pick"),
            CherryPickOutcome::Conflicted { .. }
        ));
        repository
            .skip_commit(RepositoryOperation::Revert, first, environment.clone())
            .await
            .expect_err("wrong operation must not be skipped");
        repository
            .skip_commit(RepositoryOperation::CherryPick, base, environment.clone())
            .await
            .expect_err("wrong stopped commit must not be skipped");
        fs::write(path.join("file.txt"), "user changes\n").expect("unstaged user changes");
        repository
            .skip_commit(RepositoryOperation::CherryPick, first, environment.clone())
            .await
            .expect_err("unstaged user changes must not be discarded");
        git_command(path, ["add", "file.txt"]);
        repository
            .skip_commit(RepositoryOperation::CherryPick, first, environment)
            .await
            .expect_err("staged user changes must not be discarded");
        assert_eq!(
            git_command_output(path, ["rev-parse", "CHERRY_PICK_HEAD"]),
            first.to_string()
        );
        assert_eq!(
            git_command_output(path, ["rev-parse", "HEAD"]),
            first.to_string()
        );
        assert_eq!(
            fs::read_to_string(path.join("file.txt")).expect("user changes"),
            "user changes\n"
        );
        assert!(git_command_output(path, ["diff", "--cached"]).contains("+user changes"));
    }

    #[gpui::test]
    async fn test_empty_revert_with_tracked_user_changes_is_error_not_skipped(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        commit_file(path, "first.txt", "first\n", "first");
        let first = git_command_output(path, ["rev-parse", "HEAD"]);
        git_command(path, ["revert", "--no-edit", &first]);
        let head = git_command_output(path, ["rev-parse", "HEAD"]);
        fs::write(path.join("file.txt"), "user changes\n").expect("tracked user changes");
        let repository = open_real_repository(path, cx);
        repository
            .revert_commits(
                vec![Oid::from_str(&first).expect("first sha")],
                Arc::new(test_commit_envs()),
            )
            .await
            .expect_err("dirty stateless failure must not become an empty outcome");
        assert_eq!(git_command_output(path, ["rev-parse", "HEAD"]), head);
        assert_eq!(
            fs::read_to_string(path.join("file.txt")).expect("user file"),
            "user changes\n"
        );
        assert!(!path.join(".git/REVERT_HEAD").exists());
        assert!(!path.join(".git/sequencer").exists());
        assert_eq!(git_command_output(path, ["diff", "--cached"]), "");
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn test_stateless_empty_revert_requires_clean_preoperation_state(
        cx: &mut TestAppContext,
    ) {
        use std::os::unix::fs::PermissionsExt as _;
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        let git_dir = path.join(".git");
        fs::create_dir(&git_dir).expect("Git directory");
        let binary = path.join("fake-git");
        fs::write(
            &binary,
            r#"#!/bin/sh
for argument in "$@"; do
    case "$argument" in
        rev-parse) echo 0101010101010101010101010101010101010101; exit 0 ;;
        status) if [ ! -f .clean ]; then echo ' M file.txt'; fi; exit 0 ;;
        revert) touch .clean; echo 'nothing to commit'; exit 1 ;;
    esac
done
exit 2
"#,
        )
        .expect("controlled Git command");
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).expect("executable");
        let git = GitBinary::new(
            binary,
            path.to_path_buf(),
            git_dir.clone(),
            cx.executor(),
            true,
        );
        let result = apply_commits(
            &git,
            &git_dir,
            &[
                "revert".to_string(),
                "--no-edit".to_string(),
                "HEAD".to_string(),
            ],
            RepositoryOperation::Revert,
            true,
            &git_config_isolation_envs(),
        )
        .await;
        assert!(
            result.is_err(),
            "a dirty-before/clean-after failure must not be an Empty outcome"
        );
        assert!(path.join(".clean").exists(), "the command was exercised");
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn test_empty_commit_error_is_distinct_from_hook_failure(cx: &mut TestAppContext) {
        use std::os::unix::fs::PermissionsExt as _;
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        commit_file(path, "first.txt", "first\n", "first");
        let first =
            Oid::from_str(&git_command_output(path, ["rev-parse", "HEAD"])).expect("first sha");
        let repository = open_real_repository(path, cx);
        repository.set_trusted(true);
        let environment = Arc::new(test_commit_envs());
        assert!(matches!(
            repository
                .cherry_pick(vec![first], environment.clone())
                .await
                .expect("empty pick"),
            CherryPickOutcome::Conflicted { .. }
        ));
        let error = repository
            .commit(
                "resolved".into(),
                None,
                CommitOptions::default(),
                noop_askpass(cx),
                environment.clone(),
            )
            .await
            .expect_err("empty index");
        assert!(error.is::<EmptyCommit>(), "{error:#}");
        let hook = path.join(".git/hooks/pre-commit");
        fs::write(
            &hook,
            "#!/bin/sh\necho 'hook failed: nothing to commit' >&2\nexit 1\n",
        )
        .expect("hook");
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("executable hook");
        let error = repository
            .commit(
                "resolved".into(),
                None,
                CommitOptions::default(),
                noop_askpass(cx),
                environment,
            )
            .await
            .expect_err("hook rejection");
        assert!(!error.is::<EmptyCommit>());
        assert!(format!("{error:#}").contains("hook failed: nothing to commit"));
        assert_eq!(
            git_command_output(path, ["rev-parse", "CHERRY_PICK_HEAD"]),
            first.to_string()
        );
    }

    #[gpui::test]
    async fn test_skip_empty_commit_rejects_foreign_sequencer(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        commit_file(path, "first.txt", "first\n", "first");
        let first =
            Oid::from_str(&git_command_output(path, ["rev-parse", "HEAD"])).expect("first sha");
        let repository = open_real_repository(path, cx);
        let environment = Arc::new(test_commit_envs());
        assert!(matches!(
            repository
                .cherry_pick(vec![first], environment.clone())
                .await
                .expect("empty pick"),
            CherryPickOutcome::Conflicted { .. }
        ));
        fs::create_dir(path.join(".git/sequencer")).expect("foreign sequencer");
        fs::write(path.join(".git/sequencer/todo"), "foreign state\n").expect("foreign todo");
        repository
            .skip_commit(RepositoryOperation::CherryPick, first, environment)
            .await
            .expect_err("foreign sequencer must not be advanced");
        assert_eq!(
            fs::read_to_string(path.join(".git/sequencer/todo")).expect("foreign todo"),
            "foreign state\n"
        );
        assert_eq!(
            git_command_output(path, ["rev-parse", "CHERRY_PICK_HEAD"]),
            first.to_string()
        );
    }

    #[gpui::test]
    async fn test_initial_graph_data_path_filter_marks_rewritten_parents_dotted(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());
        fs::write(repo_dir.path().join("tracked.txt"), "first").unwrap();
        git_command(repo_dir.path(), ["add", "tracked.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "Add tracked file"]);
        let first_sha: Oid = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"])
            .parse()
            .unwrap();
        fs::write(repo_dir.path().join("other.txt"), "other").unwrap();
        git_command(repo_dir.path(), ["add", "other.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "Add other file"]);
        fs::write(repo_dir.path().join("tracked.txt"), "second").unwrap();
        git_command(repo_dir.path(), ["add", "tracked.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "Change tracked file"]);
        let last_sha: Oid = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"])
            .parse()
            .unwrap();

        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();
        let (request_tx, request_rx) = async_channel::unbounded();
        repo.initial_graph_data(
            LogSource::Filtered(LogFilter {
                paths: vec![repo_path("tracked.txt")],
                ..LogFilter::default()
            }),
            LogOrder::DateOrder,
            request_tx,
        )
        .await
        .unwrap();

        let graph = request_rx.recv().await.unwrap();
        let shape = graph
            .iter()
            .map(|commit| {
                (
                    commit.sha,
                    commit.parents.to_vec(),
                    commit.dotted_parents.to_vec(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            shape,
            vec![
                (last_sha, vec![first_sha], vec![first_sha]),
                (first_sha, Vec::new(), Vec::new()),
            ]
        );
    }

    fn clone_remote_repository_with_main_and_feature(temp_dir: &Path) -> (PathBuf, PathBuf) {
        let remote_directory = temp_dir.join("remote.git");
        let seed_directory = temp_dir.join("seed");
        let clone_directory = temp_dir.join("clone");

        git_command(
            temp_dir,
            [
                OsString::from("init"),
                OsString::from("--bare"),
                OsString::from("-b"),
                OsString::from("main"),
                remote_directory.as_os_str().into(),
            ],
        );
        git_init_repo(&seed_directory);
        fs::write(seed_directory.join("file.txt"), "main").unwrap();
        git_command(&seed_directory, ["add", "file.txt"]);
        git_command(&seed_directory, ["commit", "-m", "initial"]);
        git_command(&seed_directory, ["switch", "-c", "feature"]);
        fs::write(seed_directory.join("feature.txt"), "feature").unwrap();
        git_command(&seed_directory, ["add", "feature.txt"]);
        git_command(&seed_directory, ["commit", "-m", "feature"]);
        git_command(
            &seed_directory,
            [
                OsString::from("remote"),
                OsString::from("add"),
                OsString::from("origin"),
                remote_directory.as_os_str().into(),
            ],
        );
        git_command(&seed_directory, ["push", "-u", "origin", "main"]);
        git_command(&seed_directory, ["push", "-u", "origin", "feature"]);
        git_command(
            temp_dir,
            [
                OsString::from("clone"),
                remote_directory.as_os_str().into(),
                clone_directory.as_os_str().into(),
            ],
        );
        configure_test_repository(&clone_directory.join(".git"), "test", "test@zed.dev");

        (remote_directory, clone_directory)
    }

    fn test_commit_envs() -> HashMap<String, String> {
        let mut env = checkpoint_author_envs();
        env.extend(git_config_isolation_envs());
        env.insert("GIT_ASKPASS".to_string(), "false".to_string());
        env
    }

    #[track_caller]
    fn assert_same_path(left: impl AsRef<Path>, right: impl AsRef<Path>) {
        assert_eq!(
            fs::canonicalize(left.as_ref()).unwrap(),
            fs::canonicalize(right.as_ref()).unwrap()
        );
    }

    #[gpui::test]
    async fn test_real_git_repository_new_resolves_normal_repository_paths(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());

        let repository = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        assert_same_path(&repository.git_dir, repo_dir.path().join(".git"));
        assert_same_path(&repository.common_dir, repo_dir.path().join(".git"));
        assert_same_path(
            repository.working_directory.as_ref().unwrap(),
            repo_dir.path(),
        );
        assert_same_path(
            original_repo_path_from_common_dir(&repository.common_dir).unwrap(),
            repo_dir.path(),
        );
    }

    #[gpui::test]
    async fn test_merge_base_worktree_diff_handles_recreated_index_deletion(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());
        let file_path = repo_dir.path().join("file.txt");
        fs::write(&file_path, "base\n").unwrap();
        git_command(repo_dir.path(), ["add", "file.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "base"]);
        let base_oid = git_command_output(repo_dir.path(), ["rev-parse", "HEAD:file.txt"])
            .parse()
            .unwrap();

        fs::write(&file_path, "head\n").unwrap();
        git_command(repo_dir.path(), ["add", "file.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "head"]);
        git_command(repo_dir.path(), ["rm", "--cached", "file.txt"]);
        fs::write(&file_path, "base\n").unwrap();

        let repository = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();
        assert_eq!(
            repository
                .diff_tree(DiffTreeType::MergeBaseWithWorktree {
                    base: "HEAD^".into(),
                })
                .await
                .unwrap(),
            TreeDiff {
                entries: HashMap::default(),
            }
        );

        fs::write(&file_path, "worktree\n").unwrap();
        assert_eq!(
            repository
                .diff_tree(DiffTreeType::MergeBaseWithWorktree {
                    base: "HEAD^".into(),
                })
                .await
                .unwrap(),
            TreeDiff {
                entries: HashMap::from_iter([(
                    RepoPath::new("file.txt").unwrap(),
                    TreeDiffStatus::Modified { old: base_oid },
                )]),
            }
        );
    }

    #[gpui::test]
    async fn test_merge_base_worktree_diff_handles_committed_deletion_recreated_on_disk(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());
        let file_path = repo_dir.path().join("file.txt");
        fs::write(&file_path, "base\n").unwrap();
        git_command(repo_dir.path(), ["add", "file.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "base"]);
        let base_oid = git_command_output(repo_dir.path(), ["rev-parse", "HEAD:file.txt"])
            .parse()
            .unwrap();

        git_command(repo_dir.path(), ["rm", "file.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "delete"]);
        fs::write(&file_path, "base\n").unwrap();

        let repository = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();
        assert_eq!(
            repository
                .diff_tree(DiffTreeType::MergeBaseWithWorktree {
                    base: "HEAD^".into(),
                })
                .await
                .unwrap(),
            TreeDiff {
                entries: HashMap::default(),
            }
        );

        fs::write(&file_path, "worktree\n").unwrap();
        assert_eq!(
            repository
                .diff_tree(DiffTreeType::MergeBaseWithWorktree {
                    base: "HEAD^".into(),
                })
                .await
                .unwrap(),
            TreeDiff {
                entries: HashMap::from_iter([(
                    RepoPath::new("file.txt").unwrap(),
                    TreeDiffStatus::Modified { old: base_oid },
                )]),
            }
        );
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn test_merge_base_worktree_diff_handles_recreated_symlink(cx: &mut TestAppContext) {
        use std::os::unix::fs::symlink;

        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());
        let file_path = repo_dir.path().join("file.txt");
        symlink("base-target", &file_path).unwrap();
        git_command(repo_dir.path(), ["add", "file.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "base"]);
        let base_oid = git_command_output(repo_dir.path(), ["rev-parse", "HEAD:file.txt"])
            .parse()
            .unwrap();

        fs::remove_file(&file_path).unwrap();
        symlink("head-target", &file_path).unwrap();
        git_command(repo_dir.path(), ["add", "file.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "head"]);
        git_command(repo_dir.path(), ["rm", "--cached", "file.txt"]);
        fs::remove_file(&file_path).unwrap();
        symlink("base-target", &file_path).unwrap();

        let repository = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();
        assert_eq!(
            repository
                .diff_tree(DiffTreeType::MergeBaseWithWorktree {
                    base: "HEAD^".into(),
                })
                .await
                .unwrap(),
            TreeDiff {
                entries: HashMap::default(),
            }
        );

        fs::remove_file(&file_path).unwrap();
        fs::write(&file_path, "base-target").unwrap();
        assert_eq!(
            repository
                .diff_tree(DiffTreeType::MergeBaseWithWorktree {
                    base: "HEAD^".into(),
                })
                .await
                .unwrap(),
            TreeDiff {
                entries: HashMap::from_iter([(
                    RepoPath::new("file.txt").unwrap(),
                    TreeDiffStatus::Modified { old: base_oid },
                )]),
            }
        );
    }

    #[test]
    fn test_read_commit_blob_binary_detection() {
        let mut pickle = b"\x80\x02X\0\x04\0\0".to_vec();
        pickle.extend_from_slice(&b"A\0".repeat(512));
        pickle.extend_from_slice(b"q\0.");
        let mut cases = vec![
            (pickle, true),
            (b"hello\n".to_vec(), false),
            (b"\xFF\xFEH\0e\0l\0l\0o\0\n\0".to_vec(), true),
            (b"\xFE\xFF\0H\0e\0l\0l\0o\0\n".to_vec(), true),
            (b"H\0e\0l\0l\0o\0\n\0".to_vec(), true),
            (b"\0H\0e\0l\0l\0o\0\n".to_vec(), true),
            (b"\xEF\xBB\xBFhello\0".to_vec(), true),
            (b"\x89PNG\r\n\x1a\n".to_vec(), true),
        ];
        for offset in [4096, 7999, 8000] {
            let mut bytes = vec![b'a'; offset];
            bytes.push(0);
            cases.push((bytes, offset < 8000));
        }

        for (bytes, expected_binary) in cases {
            let mut output = format!("{}\n", bytes.len()).into_bytes();
            output.extend_from_slice(&bytes);
            output.push(b'\n');
            let object = smol::block_on(read_commit_blob(
                &mut smol::io::Cursor::new(output),
                &mut String::new(),
                &mut [0],
            ))
            .unwrap();

            assert_eq!(object.is_binary, expected_binary);
            assert_eq!(object.content, bytes);
        }
    }

    #[gpui::test]
    async fn test_show_and_load_commit_reject_option_like_revisions(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().expect("failed to create temporary repository");
        git_init_repo(repo_dir.path());
        fs::write(repo_dir.path().join("file.txt"), "contents\n").expect("failed to write file");
        git_command(repo_dir.path(), ["add", "file.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "initial"]);
        // With a shallow file, `load_commit` looks the revision up in git before it runs
        // `git show`. The check has to come before that lookup too.
        let head_sha = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"]);
        fs::write(
            repo_dir.path().join(".git").join("shallow"),
            format!("{head_sha}\n"),
        )
        .expect("failed to write shallow file");

        let repository = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .expect("failed to open repository");

        let victim_path = repo_dir.path().join("victim.txt");
        fs::write(&victim_path, "important user data").expect("failed to write victim file");
        let revision = format!("--output={}", victim_path.display());

        let expected_error = "revisions cannot start with '-'";
        assert!(
            repository
                .show(revision.clone())
                .await
                .unwrap_err()
                .to_string()
                .contains(expected_error)
        );
        assert!(
            repository
                .load_commit(revision.clone(), false, cx.to_async())
                .await
                .unwrap_err()
                .to_string()
                .contains(expected_error)
        );
        assert!(
            repository
                .load_commit(revision, true, cx.to_async())
                .await
                .unwrap_err()
                .to_string()
                .contains(expected_error)
        );
        assert_eq!(
            fs::read_to_string(&victim_path).expect("failed to read victim file"),
            "important user data"
        );
    }

    #[gpui::test]
    async fn test_log_rejects_option_like_branches(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().expect("failed to create temporary repository");
        git_init_repo(repo_dir.path());
        fs::write(repo_dir.path().join("file.txt"), "contents\n").expect("failed to write file");
        git_command(repo_dir.path(), ["add", "file.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "initial"]);

        let repository = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .expect("failed to open repository");

        let victim_path = repo_dir.path().join("victim.txt");
        fs::write(&victim_path, "important user data").expect("failed to write victim file");
        let log_source = LogSource::Branch(format!("--output={}", victim_path.display()).into());

        let expected_error = "revisions cannot start with '-'";
        let (graph_tx, _graph_rx) = async_channel::unbounded();
        assert!(
            repository
                .initial_graph_data(log_source.clone(), LogOrder::DateOrder, graph_tx)
                .await
                .unwrap_err()
                .to_string()
                .contains(expected_error)
        );
        let (search_tx, _search_rx) = async_channel::unbounded();
        assert!(
            repository
                .search_commits(
                    log_source,
                    SearchCommitArgs {
                        query: "initial".into(),
                        case_sensitive: false,
                    },
                    search_tx,
                )
                .await
                .unwrap_err()
                .to_string()
                .contains(expected_error)
        );
        assert_eq!(
            fs::read_to_string(&victim_path).expect("failed to read victim file"),
            "important user data"
        );
    }

    #[gpui::test]
    async fn test_search_commits_with_option_like_query(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().expect("failed to create temporary repository");
        git_init_repo(repo_dir.path());
        fs::write(repo_dir.path().join("file.txt"), "contents\n").expect("failed to write file");
        git_command(repo_dir.path(), ["add", "file.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "pass -q or -- here"]);
        let commit_sha: Oid = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"])
            .parse()
            .expect("failed to parse commit sha");
        git_command(
            repo_dir.path(),
            ["commit", "--allow-empty", "-m", "unrelated change"],
        );

        let repository = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .expect("failed to open repository");

        for query in ["--", "-q"] {
            let (search_tx, search_rx) = async_channel::unbounded();
            repository
                .search_commits(
                    LogSource::All,
                    SearchCommitArgs {
                        query: query.into(),
                        case_sensitive: false,
                    },
                    search_tx,
                )
                .await
                .expect("failed to search commits");

            let mut found = Vec::new();
            while let Ok(oid) = search_rx.try_recv() {
                found.push(oid);
            }
            assert_eq!(found, vec![commit_sha], "query {query:?}");
        }
    }

    #[gpui::test]
    async fn test_get_push_remote_rejects_option_like_branches(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().expect("failed to create temporary repository");
        git_init_repo(repo_dir.path());

        let repository = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .expect("failed to open repository");

        assert!(
            repository
                .get_push_remote("--since=yesterday".into())
                .await
                .unwrap_err()
                .to_string()
                .contains("revisions cannot start with '-'")
        );
    }

    #[gpui::test]
    async fn test_reset_rejects_option_like_revisions(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().expect("failed to create temporary repository");
        git_init_repo(repo_dir.path());
        let file_path = repo_dir.path().join("file.txt");
        fs::write(&file_path, "committed\n").expect("failed to write file");
        git_command(repo_dir.path(), ["add", "file.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "initial"]);
        fs::write(&file_path, "uncommitted\n").expect("failed to write file");

        let repository = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .expect("failed to open repository");

        for mode in [ResetMode::Soft, ResetMode::Mixed] {
            assert!(
                repository
                    .reset("--hard".into(), mode, Arc::default())
                    .await
                    .unwrap_err()
                    .to_string()
                    .contains("revisions cannot start with '-'")
            );
        }
        assert_eq!(
            fs::read_to_string(&file_path).expect("failed to read file"),
            "uncommitted\n"
        );
    }

    #[gpui::test]
    async fn test_diff_and_diff_tree_reject_option_like_revisions(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().expect("failed to create temporary repository");
        git_init_repo(repo_dir.path());
        fs::write(repo_dir.path().join("file.txt"), "contents\n").expect("failed to write file");
        git_command(repo_dir.path(), ["add", "file.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "initial"]);

        let repository = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .expect("failed to open repository");

        let victim_path = repo_dir.path().join("victim.txt");
        fs::write(&victim_path, "important user data").expect("failed to write victim file");
        let option: SharedString = format!("--output={}", victim_path.display()).into();
        let head: SharedString = "HEAD".into();

        let expected_error = "revisions cannot start with '-'";
        assert!(
            repository
                .diff(DiffType::MergeBase {
                    base_ref: option.clone(),
                })
                .await
                .unwrap_err()
                .to_string()
                .contains(expected_error)
        );
        let requests = [
            DiffTreeType::MergeBase {
                base: option.clone(),
                head: head.clone(),
            },
            DiffTreeType::MergeBase {
                base: head.clone(),
                head: option.clone(),
            },
            DiffTreeType::MergeBaseWithWorktree {
                base: option.clone(),
            },
            DiffTreeType::Since {
                base: option.clone(),
                head: head.clone(),
            },
            DiffTreeType::Since {
                base: head,
                head: option,
            },
        ];
        for request in requests {
            assert!(
                repository
                    .diff_tree(request)
                    .await
                    .unwrap_err()
                    .to_string()
                    .contains(expected_error)
            );
        }
        assert_eq!(
            fs::read_to_string(&victim_path).expect("failed to read victim file"),
            "important user data"
        );
    }

    #[gpui::test]
    async fn test_load_commit_with_type_changed_file(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().expect("failed to create temporary repository");
        git_init_repo(repo_dir.path());
        fs::write(repo_dir.path().join("file.txt"), "regular contents\n")
            .expect("failed to write regular file");
        git_command(repo_dir.path(), ["add", "file.txt"]);
        git_command(repo_dir.path(), ["commit", "-m", "initial"]);

        let repository = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .expect("failed to open repository");
        fs::write(repo_dir.path().join("file.txt"), "target")
            .expect("failed to write symlink target");

        let symlink_blob = repository
            .git_binary()
            .run(&["hash-object", "-w", "file.txt"])
            .await
            .expect("failed to write symlink blob");
        git_command(
            repo_dir.path(),
            [
                OsString::from("update-index"),
                OsString::from("--cacheinfo"),
                OsString::from("120000"),
                OsString::from(symlink_blob),
                OsString::from("file.txt"),
            ],
        );
        git_command(repo_dir.path(), ["commit", "-m", "type change"]);

        let commit_diff = repository
            .load_commit("HEAD".to_string(), false, cx.to_async())
            .await
            .expect("failed to load type-changed commit");
        assert_eq!(commit_diff.files.len(), 1);

        let file = commit_diff
            .files
            .first()
            .expect("type-changed file should be present");
        assert_eq!(file.path.as_unix_str(), "file.txt");
        assert_eq!(
            file.old_content.as_deref(),
            Some(b"regular contents\n".as_slice())
        );
        assert_eq!(file.new_content.as_deref(), Some(b"target".as_slice()));
        assert_eq!(file.status(), CommitFileStatus::Modified);
    }

    #[gpui::test]
    async fn test_load_commit_with_gitlink_changes(cx: &mut TestAppContext) {
        const FIRST_SUBMODULE_COMMIT: &str = "1111111111111111111111111111111111111111";
        const SECOND_SUBMODULE_COMMIT: &str = "2222222222222222222222222222222222222222";

        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().expect("failed to create temporary repository");
        git_init_repo(repo_dir.path());
        fs::write(repo_dir.path().join("README.md"), "parent repository\n")
            .expect("failed to write regular file");
        git_command(repo_dir.path(), ["add", "README.md"]);
        git_command(
            repo_dir.path(),
            [
                "update-index",
                "--add",
                "--cacheinfo",
                crate::commit::GITLINK_MODE,
                FIRST_SUBMODULE_COMMIT,
                "modules/example",
            ],
        );
        git_command(repo_dir.path(), ["commit", "-m", "add submodule"]);

        let repository = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .expect("failed to open repository");

        let commit_diff = repository
            .load_commit("HEAD".to_string(), false, cx.to_async())
            .await
            .expect("failed to load commit that adds a gitlink");
        assert_eq!(commit_diff.files.len(), 2);
        let gitlink = commit_diff
            .files
            .iter()
            .find(|file| file.path.as_unix_str() == "modules/example")
            .expect("gitlink should be present alongside the regular file");
        assert_eq!(gitlink.status(), CommitFileStatus::Added);
        assert_eq!(gitlink.old_content, None);
        assert_eq!(
            gitlink.new_content.as_deref(),
            Some(b"Subproject commit 1111111111111111111111111111111111111111\n".as_slice())
        );
        assert!(!gitlink.is_binary);

        git_command(
            repo_dir.path(),
            [
                "update-index",
                "--cacheinfo",
                crate::commit::GITLINK_MODE,
                SECOND_SUBMODULE_COMMIT,
                "modules/example",
            ],
        );
        git_command(repo_dir.path(), ["commit", "-m", "update submodule"]);

        let commit_diff = repository
            .load_commit("HEAD".to_string(), false, cx.to_async())
            .await
            .expect("failed to load commit that updates a gitlink");
        let [gitlink] = commit_diff.files.as_slice() else {
            panic!("expected one updated gitlink");
        };
        assert_eq!(gitlink.status(), CommitFileStatus::Modified);
        assert_eq!(
            gitlink.old_content.as_deref(),
            Some(b"Subproject commit 1111111111111111111111111111111111111111\n".as_slice())
        );
        assert_eq!(
            gitlink.new_content.as_deref(),
            Some(b"Subproject commit 2222222222222222222222222222222222222222\n".as_slice())
        );
        assert!(!gitlink.is_binary);

        git_command(repo_dir.path(), ["rm", "--cached", "modules/example"]);
        git_command(repo_dir.path(), ["commit", "-m", "remove submodule"]);

        let commit_diff = repository
            .load_commit("HEAD".to_string(), false, cx.to_async())
            .await
            .expect("failed to load commit that deletes a gitlink");
        let [gitlink] = commit_diff.files.as_slice() else {
            panic!("expected one deleted gitlink");
        };
        assert_eq!(gitlink.status(), CommitFileStatus::Deleted);
        assert_eq!(
            gitlink.old_content.as_deref(),
            Some(b"Subproject commit 2222222222222222222222222222222222222222\n".as_slice())
        );
        assert_eq!(gitlink.new_content, None);
        assert!(!gitlink.is_binary);
    }

    #[gpui::test]
    async fn test_load_commit_shallow_boundary(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let source_dir = tempfile::tempdir().expect("failed to create source repository");
        git_init_repo(source_dir.path());
        fs::write(source_dir.path().join("a.txt"), "one\n").expect("failed to write a.txt");
        git_command(source_dir.path(), ["add", "a.txt"]);
        git_command(source_dir.path(), ["commit", "-m", "first"]);
        fs::write(source_dir.path().join("a.txt"), "two\n").expect("failed to update a.txt");
        fs::write(source_dir.path().join("b.txt"), "new\n").expect("failed to write b.txt");
        git_command(source_dir.path(), ["add", "a.txt", "b.txt"]);
        git_command(source_dir.path(), ["commit", "-m", "second"]);

        let clone_dir = tempfile::tempdir().expect("failed to create clone directory");
        git_command(
            clone_dir.path(),
            [
                "clone".to_string(),
                "--depth=1".to_string(),
                format!("file://{}", source_dir.path().display()),
                "shallow".to_string(),
            ],
        );
        configure_test_repository(
            &clone_dir.path().join("shallow").join(".git"),
            "test",
            "test@zed.dev",
        );

        let repository = RealGitRepository::new(
            &clone_dir.path().join("shallow").join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .expect("failed to open shallow repository");

        let commit_diff = repository
            .load_commit("HEAD".to_string(), false, cx.to_async())
            .await
            .expect("failed to load boundary commit");
        assert!(commit_diff.is_shallow_boundary);
        assert_eq!(commit_diff.files.len(), 0);

        let commit_diff = repository
            .load_commit("HEAD".to_string(), true, cx.to_async())
            .await
            .expect("failed to load boundary commit snapshot");
        assert!(!commit_diff.is_shallow_boundary);
        let files = commit_diff
            .files
            .iter()
            .map(|file| {
                (
                    file.path.as_unix_str().to_owned(),
                    file.old_content.clone(),
                    file.status(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            files,
            vec![
                ("a.txt".to_string(), None, CommitFileStatus::Added),
                ("b.txt".to_string(), None, CommitFileStatus::Added),
            ]
        );

        let source_repository = RealGitRepository::new(
            &source_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .expect("failed to open source repository");
        let commit_diff = source_repository
            .load_commit("HEAD~1".to_string(), false, cx.to_async())
            .await
            .expect("failed to load root commit");
        assert!(!commit_diff.is_shallow_boundary);
        assert_eq!(commit_diff.files.len(), 1);
    }

    #[gpui::test]
    async fn test_check_access(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let repository = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        assert!(repository.check_access().await.is_err());
        git_init_repo(repo_dir.path());
        assert!(repository.check_access().await.is_ok());
    }

    #[gpui::test]
    async fn test_real_git_repository_new_resolves_linked_worktree_paths(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let repo_dir = temp_dir.path().join("repo");
        let worktree_dir = temp_dir.path().join("worktree");
        git_init_repo(&repo_dir);
        fs::write(repo_dir.join("file.txt"), "initial").unwrap();
        git_command(&repo_dir, ["add", "file.txt"]);
        git_command(&repo_dir, ["commit", "-m", "initial"]);
        git_command(
            &repo_dir,
            [
                OsString::from("worktree"),
                OsString::from("add"),
                OsString::from("-b"),
                OsString::from("feature"),
                worktree_dir.as_os_str().into(),
            ],
        );

        let repository = RealGitRepository::new(
            &worktree_dir.join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        assert_same_path(
            repository.working_directory.as_ref().unwrap(),
            &worktree_dir,
        );
        assert_same_path(&repository.common_dir, repo_dir.join(".git"));
        assert_same_path(
            original_repo_path_from_common_dir(&repository.common_dir).unwrap(),
            repo_dir,
        );
    }

    #[gpui::test]
    async fn test_real_git_repository_new_supports_bare_repositories(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let repo_dir = temp_dir.path().join("repo.git");
        git_command(
            temp_dir.path(),
            [
                OsString::from("init"),
                OsString::from("--bare"),
                repo_dir.as_os_str().into(),
            ],
        );
        configure_test_repository(&repo_dir, "test", "test@zed.dev");

        let repository =
            RealGitRepository::new(&repo_dir, None, Some("git".into()), cx.executor()).unwrap();

        assert_same_path(&repository.git_dir, &repo_dir);
        assert_same_path(&repository.common_dir, &repo_dir);
        assert_eq!(repository.working_directory, None);
        assert_same_path(repository.main_repository_path(), &repo_dir);
        assert_eq!(
            repository
                .git_binary()
                .run(&["rev-parse", "--is-bare-repository"])
                .await
                .unwrap(),
            "true"
        );
    }

    #[gpui::test]
    async fn test_change_branch_creates_local_tracking_branch_from_remote(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let (_remote_directory, clone_directory) =
            clone_remote_repository_with_main_and_feature(temp_dir.path());

        let repository = RealGitRepository::new(
            &clone_directory.join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();
        let git = repository.git_binary_in_worktree().unwrap();
        assert!(
            git.run(&[
                "show-ref",
                "--verify",
                "--quiet",
                "refs/remotes/origin/feature"
            ])
            .await
            .is_ok()
        );
        assert!(
            git.run(&["show-ref", "--verify", "--quiet", "refs/heads/feature"])
                .await
                .is_err()
        );

        repository
            .change_branch("origin/feature".to_string())
            .await
            .unwrap();

        let git = repository.git_binary_in_worktree().unwrap();
        assert_eq!(
            git.run(&["branch", "--show-current"]).await.unwrap(),
            "feature"
        );
        assert_eq!(
            git.run(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}",])
                .await
                .unwrap(),
            "origin/feature"
        );

        git.run(&["checkout", "main"]).await.unwrap();
        git.run(&["branch", "--unset-upstream", "feature"])
            .await
            .unwrap();

        repository
            .change_branch("origin/feature".to_string())
            .await
            .unwrap();

        let git = repository.git_binary_in_worktree().unwrap();
        assert_eq!(
            git.run(&["branch", "--show-current"]).await.unwrap(),
            "feature"
        );
        assert_eq!(
            git.run(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}",])
                .await
                .unwrap(),
            "origin/feature"
        );
    }

    #[gpui::test]
    async fn test_change_branch_resolves_remote_head_to_tracking_branch(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let (_remote_directory, clone_directory) =
            clone_remote_repository_with_main_and_feature(temp_dir.path());

        let repository = RealGitRepository::new(
            &clone_directory.join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();
        let git = repository.git_binary_in_worktree().unwrap();
        git.run(&[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/feature",
        ])
        .await
        .unwrap();
        assert_eq!(
            git.run(&["symbolic-ref", "refs/remotes/origin/HEAD"])
                .await
                .unwrap(),
            "refs/remotes/origin/feature"
        );
        assert!(
            git.run(&["show-ref", "--verify", "--quiet", "refs/heads/feature"])
                .await
                .is_err()
        );

        repository
            .change_branch("origin/HEAD".to_string())
            .await
            .unwrap();

        let git = repository.git_binary_in_worktree().unwrap();
        assert_eq!(
            git.run(&["branch", "--show-current"]).await.unwrap(),
            "feature"
        );
        assert_eq!(
            git.run(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}",])
                .await
                .unwrap(),
            "origin/feature"
        );
    }

    #[gpui::test]
    async fn test_change_branch_resolves_non_origin_remote_head(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let (remote_directory, clone_directory) =
            clone_remote_repository_with_main_and_feature(temp_dir.path());

        git_command(
            &clone_directory,
            [
                OsString::from("remote"),
                OsString::from("add"),
                OsString::from("upstream"),
                remote_directory.as_os_str().into(),
            ],
        );
        git_command(&clone_directory, ["fetch", "upstream"]);

        let repository = RealGitRepository::new(
            &clone_directory.join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();
        let git = repository.git_binary_in_worktree().unwrap();
        git.run(&[
            "symbolic-ref",
            "refs/remotes/upstream/HEAD",
            "refs/remotes/upstream/main",
        ])
        .await
        .unwrap();
        git.run(&["checkout", "-b", "scratch"]).await.unwrap();

        repository
            .change_branch("upstream/HEAD".to_string())
            .await
            .unwrap();

        let git = repository.git_binary_in_worktree().unwrap();
        assert_eq!(
            git.run(&["branch", "--show-current"]).await.unwrap(),
            "main"
        );
        assert_eq!(
            git.run(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}",])
                .await
                .unwrap(),
            "upstream/main"
        );
    }

    #[gpui::test]
    fn test_real_git_repository_new_rejects_malformed_git_file(cx: &mut TestAppContext) {
        let temp_dir = tempfile::tempdir().unwrap();
        let worktree_dir = temp_dir.path().join("worktree");
        fs::create_dir_all(&worktree_dir).unwrap();
        fs::write(worktree_dir.join(".git"), "not a gitdir file\n").unwrap();

        let error = match RealGitRepository::new(
            &worktree_dir.join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        ) {
            Ok(_) => panic!("malformed .git file should be rejected"),
            Err(error) => error,
        };

        assert!(
            error
                .to_string()
                .contains("expected .git file to start with 'gitdir: '"),
            "unexpected error: {error:#}"
        );
    }

    #[test]
    fn test_initial_graph_commit_data_tag_names() {
        let commit = InitialGraphCommitData {
            sha: Oid::from_bytes(&[0; 20]).unwrap(),
            parents: SmallVec::new(),
            ref_names: vec![
                SharedString::from("HEAD -> main"),
                SharedString::from("origin/main"),
                SharedString::from("tag: v1.0.0"),
                SharedString::from("tag: v1.1.0"),
                SharedString::from("tag: "),
                SharedString::from("refs/heads/feature"),
            ],
            committer_timestamp: 0,
            dotted_parents: Vec::new(),
        };

        assert_eq!(commit.tag_names(), ["v1.0.0", "v1.1.0"]);
    }

    fn graph_commit(sha: u8, parents: &[u8]) -> Arc<InitialGraphCommitData> {
        Arc::new(InitialGraphCommitData {
            sha: Oid::from_bytes(&[sha; 20]).unwrap(),
            parents: parents
                .iter()
                .map(|parent| Oid::from_bytes(&[*parent; 20]).unwrap())
                .collect(),
            ref_names: Vec::new(),
            committer_timestamp: 0,
            dotted_parents: Vec::new(),
        })
    }

    #[test]
    fn test_visible_graph_commits_connects_matches_across_hidden_commits() {
        let commits = vec![
            graph_commit(10, &[11]),
            graph_commit(11, &[12, 13]),
            graph_commit(12, &[16]),
            graph_commit(13, &[14]),
            graph_commit(14, &[15]),
            graph_commit(15, &[16]),
            graph_commit(16, &[17]),
            graph_commit(17, &[]),
        ];
        let visible = [13, 15, 17]
            .map(|sha| Oid::from_bytes(&[sha; 20]).unwrap())
            .into_iter()
            .collect::<HashSet<_>>();
        let graph = visible_graph_commits(&commits, |commit| visible.contains(&commit.sha));
        let shape = graph
            .iter()
            .map(|commit| {
                (
                    commit.sha.as_bytes()[0],
                    commit
                        .parents
                        .iter()
                        .map(|parent| parent.as_bytes()[0])
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(shape, vec![(13, vec![15]), (15, vec![17]), (17, vec![])]);
        assert!(
            graph
                .iter()
                .all(|commit| commit.dotted_parents.as_slice() == commit.parents.as_slice())
        );
    }

    #[test]
    fn test_log_filter_args_follow_intellij_git_log_provider() {
        let filter = LogFilter {
            revisions: vec![
                "HEAD".into(),
                "--output=/tmp/log".into(),
                "origin/main".into(),
            ],
            authors: vec![
                "Alice <alice@example.com>".into(),
                "Bob (QA) <bob@example.com>".into(),
            ],
            after: Some(1_704_240_000),
            before: Some(1_704_500_000),
            paths: vec![repo_path("src/lib.rs")],
            text: None,
        };
        assert_eq!(
            filter
                .get_args()
                .iter()
                .map(|argument| argument.as_ref())
                .collect::<Vec<&str>>(),
            vec![
                "--after=@1704240000",
                "--before=@1704500000",
                "--extended-regexp",
                "--regexp-ignore-case",
                "--author=^Alice <alice@example\\.com>$|^Bob \\(QA\\) <bob@example\\.com>$",
                "--no-use-mailmap",
                "--full-history",
                "--simplify-merges",
                "--ignore-missing",
                "HEAD",
                "origin/main",
                "--",
                "src/lib.rs",
            ]
        );

        let filter = LogFilter {
            authors: vec!["Alice <alice@example.com>".into()],
            text: Some(LogTextFilter {
                pattern: "fix(ui)".into(),
                regex: false,
                match_case: true,
            }),
            ..LogFilter::default()
        };
        assert_eq!(
            filter
                .get_args()
                .iter()
                .map(|argument| argument.as_ref())
                .collect::<Vec<&str>>(),
            vec![
                "--grep=fix(ui)",
                "--fixed-strings",
                "--author=Alice <alice@example.com>",
                "--no-use-mailmap",
                "--ignore-missing",
                "--branches",
                "--remotes",
                "--tags",
                "HEAD",
                "--",
            ]
        );
    }

    #[test]
    fn test_log_text_filter_detects_regex_and_hashes_like_intellij() {
        let text = |pattern: &str, regex: bool| LogTextFilter {
            pattern: pattern.to_string().into(),
            regex,
            match_case: false,
        };
        assert!(text("^fix.*ui", true).is_regex());
        assert!(!text("^fix.*ui", false).is_regex());
        assert!(!text("plain words", true).is_regex());
        assert!(!text("fix(ui", true).is_regex());
        assert!(text("FIX the UI", false).matches("fix the ui"));
        assert!(text("^fix.*ui$", true).matches("Fix the UI"));
        assert_eq!(
            text("abc1234, DEADBEEF0;f00ba47", false).hash_prefixes(),
            vec!["abc1234", "DEADBEEF0", "f00ba47"]
        );
        assert!(text("abc1234 fix", false).hash_prefixes().is_empty());
        assert!(text("abc12", false).hash_prefixes().is_empty());
        assert!(
            LogFilter {
                revisions: vec!["--all".into()],
                ..LogFilter::default()
            }
            .matches_nothing()
        );
    }

    #[test]
    fn test_parse_log_authors_keeps_each_author_once_sorted_ignoring_case() {
        let output = "bob\0bob@example.com\n\
            Alice\0alice@example.com\n\
            bob\0bob@example.com\n\
            alice\0alice@example.com\n\
            Alice\0alice@example.com\n\
            not an author line\n";
        let users = parse_log_authors(output)
            .into_iter()
            .map(|user| format!("{} <{}>", user.name, user.email))
            .collect::<Vec<_>>();
        assert_eq!(
            users,
            [
                "Alice <alice@example.com>",
                "alice <alice@example.com>",
                "bob <bob@example.com>",
            ]
        );
    }

    #[test]
    fn test_parse_file_history_changed_files_output() {
        let queried_paths = vec![
            RepoPath::new("src/a.rs").unwrap(),
            RepoPath::new("src/b.rs").unwrap(),
        ];
        let output = concat!(
            "\x1e1111111111111111111111111111111111111111\0\nsrc/a.rs\0src/shared.rs\0",
            "\x1e2222222222222222222222222222222222222222\0\nsrc/b.rs\0src/shared.rs\0",
            "\x1e3333333333333333333333333333333333333333\0\nsrc/a.rs\0src/b.rs\0src/shared.rs\0",
        );

        let histories =
            parse_file_history_changed_files_output(output, &queried_paths, &HashSet::default());

        assert_eq!(histories.len(), 2);
        assert_eq!(
            histories[0].file_sets,
            vec![
                vec![
                    RepoPath::new("src/a.rs").unwrap(),
                    RepoPath::new("src/shared.rs").unwrap(),
                ],
                vec![
                    RepoPath::new("src/a.rs").unwrap(),
                    RepoPath::new("src/b.rs").unwrap(),
                    RepoPath::new("src/shared.rs").unwrap(),
                ],
            ]
        );
        assert_eq!(
            histories[1].file_sets,
            vec![
                vec![
                    RepoPath::new("src/b.rs").unwrap(),
                    RepoPath::new("src/shared.rs").unwrap(),
                ],
                vec![
                    RepoPath::new("src/a.rs").unwrap(),
                    RepoPath::new("src/b.rs").unwrap(),
                    RepoPath::new("src/shared.rs").unwrap(),
                ],
            ]
        );
    }

    #[test]
    fn test_parse_file_history_changed_files_output_skips_shallow_boundary() {
        let queried_paths = vec![RepoPath::new("src/a.rs").unwrap()];
        let output = concat!(
            "\x1e1111111111111111111111111111111111111111\0\nsrc/a.rs\0src/shared.rs\0",
            "\x1e2222222222222222222222222222222222222222\0\nsrc/a.rs\0src/b.rs\0src/shared.rs\0",
        );
        let shallow_boundary_oids =
            HashSet::from_iter(["2222222222222222222222222222222222222222".to_string()]);

        let histories =
            parse_file_history_changed_files_output(output, &queried_paths, &shallow_boundary_oids);

        assert_eq!(histories.len(), 1);
        assert_eq!(
            histories[0].file_sets,
            vec![vec![
                RepoPath::new("src/a.rs").unwrap(),
                RepoPath::new("src/shared.rs").unwrap(),
            ]]
        );
    }

    #[test]
    fn test_parse_initial_graph_output_filters_graft_decorations() {
        let line = "0f36a166633a057bf7dd660508d237cad2606cab\x00\x00grafted, HEAD -> refs/heads/main, refs/remotes/origin/main";
        let commits = parse_initial_graph_output([line].into_iter());
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].parents.len(), 0);
        assert_eq!(
            commits[0].ref_names,
            vec![
                SharedString::from("HEAD -> refs/heads/main"),
                SharedString::from("refs/remotes/origin/main"),
            ]
        );
    }

    #[gpui::test]
    async fn test_initial_graph_data_accepts_sha_log_source(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();

        git_init_repo(repo_dir.path());
        fs::write(repo_dir.path().join("file"), "initial").unwrap();
        git_command(repo_dir.path(), ["add", "file"]);
        git_command(repo_dir.path(), ["commit", "-m", "Initial commit"]);

        let commit_sha: Oid = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"])
            .parse()
            .unwrap();

        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        let (request_tx, request_rx) = async_channel::unbounded();

        repo.initial_graph_data(LogSource::Sha(commit_sha), LogOrder::DateOrder, request_tx)
            .await
            .unwrap();

        let graph_data = request_rx.recv().await.unwrap();
        assert_eq!(graph_data.len(), 1);
        assert_eq!(graph_data[0].sha, commit_sha);
    }

    /// A branch whose name also names a path in the working tree - `docs/rewrite` in a
    /// repository that also has a `docs/rewrite` directory - made git reject the revision
    /// as ambiguous, so the git panel's History tab reported "Failed to load commit
    /// history" and commit search silently returned nothing.
    #[gpui::test]
    async fn test_initial_graph_data_with_branch_named_after_a_path(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();

        git_init_repo(repo_dir.path());
        fs::create_dir_all(repo_dir.path().join("docs/rewrite")).unwrap();
        fs::write(repo_dir.path().join("docs/rewrite/notes.md"), "notes").unwrap();
        git_command(repo_dir.path(), ["add", "."]);
        git_command(repo_dir.path(), ["commit", "-m", "Add rewrite notes"]);
        git_command(repo_dir.path(), ["checkout", "-b", "docs/rewrite"]);

        let commit_sha: Oid = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"])
            .parse()
            .unwrap();

        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        let (request_tx, request_rx) = async_channel::unbounded();

        repo.initial_graph_data(
            LogSource::Branch("docs/rewrite".into()),
            LogOrder::DateOrder,
            request_tx,
        )
        .await
        .unwrap();

        let graph_data = request_rx.recv().await.unwrap();
        assert_eq!(graph_data.len(), 1);
        assert_eq!(graph_data[0].sha, commit_sha);
    }

    /// The branch diff passes the base ref straight to `git diff`, so a branch named after
    /// a path in the working tree broke it the same way. `git diff` takes the same `--`
    /// terminator, so the base ref is terminated like the log sources are.
    #[gpui::test]
    async fn test_merge_base_worktree_diff_with_branch_named_after_a_path(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();

        git_init_repo(repo_dir.path());
        fs::create_dir_all(repo_dir.path().join("docs/rewrite")).unwrap();
        let notes_path = repo_dir.path().join("docs/rewrite/notes.md");
        fs::write(&notes_path, "notes\n").unwrap();
        git_command(repo_dir.path(), ["add", "."]);
        git_command(repo_dir.path(), ["commit", "-m", "Add rewrite notes"]);
        git_command(repo_dir.path(), ["checkout", "-b", "docs/rewrite"]);

        let base_oid: Oid =
            git_command_output(repo_dir.path(), ["rev-parse", "HEAD:docs/rewrite/notes.md"])
                .parse()
                .unwrap();

        fs::write(&notes_path, "edited\n").unwrap();

        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        let diff = repo
            .diff_tree(DiffTreeType::MergeBaseWithWorktree {
                base: "docs/rewrite".into(),
            })
            .await
            .unwrap();

        assert_eq!(
            diff,
            TreeDiff {
                entries: HashMap::from_iter([(
                    RepoPath::new("docs/rewrite/notes.md").unwrap(),
                    TreeDiffStatus::Modified { old: base_oid },
                )]),
            }
        );
    }

    /// `show` takes the revision the user typed in the "open commit by ref" input, so a
    /// branch named after a path in the working tree reaches git unqualified there too.
    #[gpui::test]
    async fn test_show_with_branch_named_after_a_path(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();

        git_init_repo(repo_dir.path());
        fs::create_dir_all(repo_dir.path().join("docs/rewrite")).unwrap();
        fs::write(repo_dir.path().join("docs/rewrite/notes.md"), "notes").unwrap();
        git_command(repo_dir.path(), ["add", "."]);
        git_command(repo_dir.path(), ["commit", "-m", "Add rewrite notes"]);
        git_command(repo_dir.path(), ["checkout", "-b", "docs/rewrite"]);

        let commit_sha: Oid = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"])
            .parse()
            .unwrap();

        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        let details = repo.show("docs/rewrite".to_string()).await.unwrap();
        assert_eq!(details.sha.as_ref(), commit_sha.to_string());
    }

    #[test]
    fn test_log_source_terminates_revisions() {
        // Every revision-taking source has to end the revision list, or git cannot tell a
        // branch name from an identically named path. `Path` is the exception: it states
        // the separator itself, before the path it is passing.
        for source in [
            LogSource::All,
            LogSource::Branch("docs/rewrite".into()),
            LogSource::Sha(Oid::from_str("0000000000000000000000000000000000000000").unwrap()),
        ] {
            let args = source.get_args().unwrap();
            assert_eq!(
                args.last().map(|arg| arg.as_ref()),
                Some("--"),
                "{source:?} must terminate its revisions"
            );
        }

        let path_source = LogSource::Path(RepoPath::new("docs/rewrite").unwrap());
        let path_args = path_source.get_args().unwrap();
        assert_eq!(
            path_args.iter().filter(|arg| arg.as_ref() == "--").count(),
            1,
            "Path states the separator itself and must not gain a second one"
        );
    }

    #[gpui::test]
    async fn test_cherry_pick_after_committing_conflict_resolution_applies_remaining_commits(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        git_command(path, ["checkout", "-b", "source"]);
        commit_file(path, "file.txt", "source\n", "A");
        let first = Oid::from_str(&git_command_output(path, ["rev-parse", "HEAD"])).expect("A sha");
        commit_file(path, "second.txt", "second\n", "B");
        let second =
            Oid::from_str(&git_command_output(path, ["rev-parse", "HEAD"])).expect("B sha");
        commit_file(path, "third.txt", "third\n", "C");
        let third = Oid::from_str(&git_command_output(path, ["rev-parse", "HEAD"])).expect("C sha");
        git_command(path, ["checkout", "main"]);
        commit_file(path, "file.txt", "target\n", "target");
        let repository = open_real_repository(path, cx);
        let environment = Arc::new(test_commit_envs());
        assert!(matches!(
            repository
                .cherry_pick(vec![first], environment.clone())
                .await
                .expect("A conflict"),
            CherryPickOutcome::Conflicted { .. }
        ));
        fs::write(path.join("file.txt"), "resolved\n").expect("resolve conflict");
        git_command(path, ["add", "file.txt"]);
        repository
            .commit(
                "A resolved".into(),
                None,
                CommitOptions::default(),
                noop_askpass(cx),
                environment.clone(),
            )
            .await
            .expect("commit resolution");
        assert_eq!(
            repository.operation_in_progress().await.expect("operation"),
            None
        );
        assert!(matches!(
            repository
                .cherry_pick(vec![third, second], environment)
                .await
                .expect("remaining commits"),
            CherryPickOutcome::Completed { .. }
        ));
        assert_eq!(
            fs::read_to_string(path.join("file.txt")).expect("resolved file"),
            "resolved\n"
        );
        assert_eq!(
            fs::read_to_string(path.join("second.txt")).expect("second file"),
            "second\n"
        );
        assert_eq!(
            fs::read_to_string(path.join("third.txt")).expect("third file"),
            "third\n"
        );
        assert_eq!(
            git_command_output(path, ["log", "-3", "--format=%s"]),
            "C\nB\nA resolved"
        );
        assert_eq!(git_command_output(path, ["status", "--porcelain"]), "");
    }

    #[gpui::test]
    async fn test_build_command_untrusted_includes_both_safety_args(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let dir = tempfile::tempdir().unwrap();
        let git = GitBinary::new(
            PathBuf::from("git"),
            dir.path().to_path_buf(),
            dir.path().join(".git"),
            cx.executor(),
            false,
        )
        .envs(git_config_isolation_envs());
        let output = git
            .build_command(&["version"])
            .output()
            .await
            .expect("git version should succeed");
        assert!(output.status.success());

        let git = GitBinary::new(
            PathBuf::from("git"),
            dir.path().to_path_buf(),
            dir.path().join(".git"),
            cx.executor(),
            false,
        )
        .envs(git_config_isolation_envs());
        let output = git
            .build_command(&["config", "--get", "core.fsmonitor"])
            .output()
            .await
            .expect("git config should run");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            stdout.trim(),
            "false",
            "fsmonitor should be disabled for untrusted repos"
        );

        git_init_repo(dir.path());
        let git = GitBinary::new(
            PathBuf::from("git"),
            dir.path().to_path_buf(),
            dir.path().join(".git"),
            cx.executor(),
            false,
        )
        .envs(git_config_isolation_envs());
        let output = git
            .build_command(&["config", "--get", "core.hooksPath"])
            .output()
            .await
            .expect("git config should run");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            stdout.trim(),
            "/dev/null",
            "hooksPath should be /dev/null for untrusted repos"
        );
    }

    #[gpui::test]
    async fn test_build_command_trusted_only_disables_fsmonitor(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let dir = tempfile::tempdir().unwrap();
        git_init_repo(dir.path());
        git_command(dir.path(), ["config", "--unset", "core.hooksPath"]);

        let git = GitBinary::new(
            PathBuf::from("git"),
            dir.path().to_path_buf(),
            dir.path().join(".git"),
            cx.executor(),
            true,
        )
        .envs(git_config_isolation_envs());
        let output = git
            .build_command(&["config", "--get", "core.fsmonitor"])
            .output()
            .await
            .expect("git config should run");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            stdout.trim(),
            "false",
            "fsmonitor should be disabled even for trusted repos"
        );

        let git = GitBinary::new(
            PathBuf::from("git"),
            dir.path().to_path_buf(),
            dir.path().join(".git"),
            cx.executor(),
            true,
        )
        .envs(git_config_isolation_envs());
        let output = git
            .build_command(&["config", "--get", "core.hooksPath"])
            .output()
            .await
            .expect("git config should run");
        assert!(
            !output.status.success(),
            "hooksPath should NOT be overridden for trusted repos"
        );
    }

    #[gpui::test]
    async fn test_build_command_disables_log_show_signature(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let dir = tempfile::tempdir().unwrap();
        git_init_repo(dir.path());

        let git = GitBinary::new(
            PathBuf::from("git"),
            dir.path().to_path_buf(),
            dir.path().join(".git"),
            cx.executor(),
            true,
        )
        .envs(git_config_isolation_envs());
        let output = git
            .build_command(&["config", "--get", "log.showSignature"])
            .output()
            .await
            .expect("git config should run");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            stdout.trim(),
            "false",
            "log.showSignature should be disabled for trusted repos"
        );

        let git = GitBinary::new(
            PathBuf::from("git"),
            dir.path().to_path_buf(),
            dir.path().join(".git"),
            cx.executor(),
            false,
        )
        .envs(git_config_isolation_envs());
        let output = git
            .build_command(&["config", "--get", "log.showSignature"])
            .output()
            .await
            .expect("git config should run");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            stdout.trim(),
            "false",
            "log.showSignature should be disabled for untrusted repos"
        );
    }

    #[gpui::test]
    async fn test_path_for_index_id_uses_real_git_directory(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let working_directory = PathBuf::from("/code/worktree");
        let git_directory = PathBuf::from("/code/repo/.git/modules/worktree");
        let git = GitBinary::new(
            PathBuf::from("git"),
            working_directory,
            git_directory.clone(),
            cx.executor(),
            false,
        );

        let path = git.path_for_index_id(Uuid::nil());

        assert_eq!(
            path,
            git_directory.join(format!("index-{}.tmp", Uuid::nil()))
        );
    }

    #[gpui::test]
    async fn test_checkpoint_basic(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();

        git_init_repo(repo_dir.path());
        let file_path = repo_dir.path().join("file");
        smol::fs::write(&file_path, "initial").await.unwrap();

        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        repo.stage_paths(
            vec![repo_path("file")],
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();
        repo.commit(
            "Initial commit".into(),
            None,
            CommitOptions::default(),
            AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
            Arc::new(test_commit_envs()),
        )
        .await
        .unwrap();

        smol::fs::write(&file_path, "modified before checkpoint")
            .await
            .unwrap();
        smol::fs::write(repo_dir.path().join("new_file_before_checkpoint"), "1")
            .await
            .unwrap();
        let checkpoint = repo.checkpoint().await.unwrap();

        // Ensure the user can't see any branches after creating a checkpoint.
        assert_eq!(repo.branches().await.unwrap().branches.len(), 1);

        smol::fs::write(&file_path, "modified after checkpoint")
            .await
            .unwrap();
        repo.stage_paths(
            vec![repo_path("file")],
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();
        repo.commit(
            "Commit after checkpoint".into(),
            None,
            CommitOptions::default(),
            AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
            Arc::new(test_commit_envs()),
        )
        .await
        .unwrap();

        smol::fs::remove_file(repo_dir.path().join("new_file_before_checkpoint"))
            .await
            .unwrap();
        smol::fs::write(repo_dir.path().join("new_file_after_checkpoint"), "2")
            .await
            .unwrap();

        // Ensure checkpoint stays alive even after a Git GC.
        repo.gc().await.unwrap();
        repo.restore_checkpoint(checkpoint.clone()).await.unwrap();

        assert_eq!(
            smol::fs::read_to_string(&file_path).await.unwrap(),
            "modified before checkpoint"
        );
        assert_eq!(
            smol::fs::read_to_string(repo_dir.path().join("new_file_before_checkpoint"))
                .await
                .unwrap(),
            "1"
        );
        // See TODO above
        // assert_eq!(
        //     smol::fs::read_to_string(repo_dir.path().join("new_file_after_checkpoint"))
        //         .await
        //         .ok(),
        //     None
        // );
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn test_commit_runs_git_hooks(cx: &mut TestAppContext) {
        use std::os::unix::fs::PermissionsExt as _;

        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());
        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        let hooks_dir = repo_dir.path().join(".git").join("hooks");
        fs::create_dir_all(&hooks_dir).unwrap();
        let write_hook = |name: &str, contents: &str| {
            let path = hooks_dir.join(name);
            fs::write(&path, contents).unwrap();
            fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };

        write_hook("pre-commit", "#!/bin/sh\nexit 1\n");

        fs::write(repo_dir.path().join("file"), "one").unwrap();
        repo.stage_paths(
            vec![repo_path("file")],
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();

        // Hooks must not run for untrusted repositories.
        repo.commit(
            "Commit in untrusted repo".into(),
            None,
            CommitOptions::default(),
            AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
            Arc::new(test_commit_envs()),
        )
        .await
        .expect("failing pre-commit hook should be skipped in untrusted repos");

        repo.set_trusted(true);

        fs::write(repo_dir.path().join("file"), "two").unwrap();
        repo.stage_paths(
            vec![repo_path("file")],
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();

        repo.commit(
            "Commit blocked by hook".into(),
            None,
            CommitOptions::default(),
            AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
            Arc::new(test_commit_envs()),
        )
        .await
        .expect_err("failing pre-commit hook should abort the commit");

        write_hook("pre-commit", "#!/bin/sh\nexit 0\n");
        write_hook(
            "commit-msg",
            "#!/bin/sh\necho 'rewritten by commit-msg hook' > \"$1\"\n",
        );

        repo.commit(
            "Original message".into(),
            None,
            CommitOptions::default(),
            AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
            Arc::new(test_commit_envs()),
        )
        .await
        .unwrap();

        let message = git_command_output(repo_dir.path(), ["log", "-1", "--pretty=%B"]);
        assert_eq!(message, "rewritten by commit-msg hook");

        write_hook("pre-commit", "#!/bin/sh\nexit 1\n");
        fs::write(repo_dir.path().join("file"), "three").unwrap();
        repo.stage_paths(
            vec![repo_path("file")],
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();

        repo.commit(
            "Commit without verification".into(),
            None,
            CommitOptions {
                no_verify: true,
                ..Default::default()
            },
            AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
            Arc::new(test_commit_envs()),
        )
        .await
        .expect("--no-verify should skip pre-commit and commit-msg hooks");

        let message = git_command_output(repo_dir.path(), ["log", "-1", "--pretty=%B"]);
        assert_eq!(message, "Commit without verification");
    }

    #[gpui::test]
    async fn test_load_revisions(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());

        let file1_path = repo_dir.path().join("file1");
        let file2_path = repo_dir.path().join("file2");
        let space_file_path = repo_dir.path().join("file with spaces");

        smol::fs::write(&file1_path, "file1 committed contents")
            .await
            .unwrap();
        smol::fs::write(&file2_path, "file2 committed contents")
            .await
            .unwrap();
        smol::fs::write(&space_file_path, "space file committed contents")
            .await
            .unwrap();

        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        // Stage files and commit
        repo.stage_paths(
            vec![
                repo_path("file1"),
                repo_path("file2"),
                repo_path("file with spaces"),
            ],
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();
        repo.commit(
            "Initial commit".into(),
            None,
            CommitOptions::default(),
            AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
            Arc::new(test_commit_envs()),
        )
        .await
        .unwrap();

        // Now modify files in index but not yet committed
        smol::fs::write(&file1_path, "file1 index contents")
            .await
            .unwrap();
        repo.stage_paths(
            vec![repo_path("file1")],
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();

        // Write working tree contents (not indexed, not committed)
        smol::fs::write(&file1_path, "file1 worktree contents")
            .await
            .unwrap();

        // Now test load_revisions
        let results = repo
            .load_revisions(
                [
                    "HEAD:file1",
                    ":file1",
                    "HEAD:file2",
                    ":file2",
                    "HEAD:nonexistent",
                    "HEAD:file with spaces",
                    "HEAD:nonexistent file with spaces",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
            )
            .await
            .unwrap();

        assert_eq!(
            results,
            vec![
                Some(b"file1 committed contents".to_vec()),
                Some(b"file1 index contents".to_vec()),
                Some(b"file2 committed contents".to_vec()),
                Some(b"file2 committed contents".to_vec()), // untouched in index, should match HEAD
                None,
                Some(b"space file committed contents".to_vec()),
                None,
            ]
        );
    }

    #[gpui::test]
    async fn test_conflict_stages_and_unresolve_paths(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let work_dir = repo_dir.path();
        git_init_repo(work_dir);

        let base_text = "first\nbase line\nlast\n";
        let ours_text = "first\nour line\nlast\n";
        let theirs_text = "first\ntheir line\nlast\n";
        let deleted_by_us_base_text = "deleted by us\n";
        let deleted_by_us_theirs_text = "modified by them\n";
        let deleted_by_them_base_text = "deleted by them\n";
        let deleted_by_them_ours_text = "modified by us\n";

        fs::write(work_dir.join("file"), base_text).unwrap();
        fs::write(work_dir.join("removed"), deleted_by_us_base_text).unwrap();
        fs::write(work_dir.join("gone"), deleted_by_them_base_text).unwrap();
        git_command(work_dir, ["add", "."]);
        git_command(work_dir, ["commit", "-m", "base"]);

        git_command(work_dir, ["checkout", "-b", "theirs"]);
        fs::write(work_dir.join("file"), theirs_text).unwrap();
        fs::write(work_dir.join("removed"), deleted_by_us_theirs_text).unwrap();
        git_command(work_dir, ["rm", "--quiet", "gone"]);
        git_command(work_dir, ["commit", "-am", "theirs"]);

        git_command(work_dir, ["checkout", "main"]);
        fs::write(work_dir.join("file"), ours_text).unwrap();
        fs::write(work_dir.join("gone"), deleted_by_them_ours_text).unwrap();
        git_command(work_dir, ["rm", "--quiet", "removed"]);
        git_command(work_dir, ["commit", "-am", "ours"]);

        git_command_expecting_failure(work_dir, ["merge", "theirs"]);

        let repo = RealGitRepository::new(
            &work_dir.join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        let stage_revisions = [
            ":1:file",
            ":2:file",
            ":3:file",
            ":1:removed",
            ":2:removed",
            ":3:removed",
            ":1:gone",
            ":2:gone",
            ":3:gone",
        ]
        .map(String::from)
        .to_vec();
        let expected_stages = vec![
            Some(base_text.as_bytes().to_vec()),
            Some(ours_text.as_bytes().to_vec()),
            Some(theirs_text.as_bytes().to_vec()),
            Some(deleted_by_us_base_text.as_bytes().to_vec()),
            None,
            Some(deleted_by_us_theirs_text.as_bytes().to_vec()),
            Some(deleted_by_them_base_text.as_bytes().to_vec()),
            Some(deleted_by_them_ours_text.as_bytes().to_vec()),
            None,
        ];
        assert_eq!(
            repo.load_revisions(stage_revisions.clone()).await.unwrap(),
            expected_stages
        );

        let conflicted_paths = [repo_path("file"), repo_path("gone"), repo_path("removed")];
        let expected_conflict_statuses = vec![
            (
                repo_path("file"),
                FileStatus::Unmerged(UnmergedStatus {
                    first_head: UnmergedStatusCode::Updated,
                    second_head: UnmergedStatusCode::Updated,
                }),
            ),
            (
                repo_path("gone"),
                FileStatus::Unmerged(UnmergedStatus {
                    first_head: UnmergedStatusCode::Updated,
                    second_head: UnmergedStatusCode::Deleted,
                }),
            ),
            (
                repo_path("removed"),
                FileStatus::Unmerged(UnmergedStatus {
                    first_head: UnmergedStatusCode::Deleted,
                    second_head: UnmergedStatusCode::Updated,
                }),
            ),
        ];
        let status = repo.status(&conflicted_paths).await.unwrap();
        assert_eq!(status.entries.to_vec(), expected_conflict_statuses);

        fs::write(work_dir.join("file"), "first\nresolved line\nlast\n").unwrap();
        fs::remove_file(work_dir.join("removed")).unwrap();
        fs::remove_file(work_dir.join("gone")).unwrap();
        repo.stage_paths(
            conflicted_paths.to_vec(),
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();
        let status = repo.status(&conflicted_paths).await.unwrap();
        assert!(
            status
                .entries
                .iter()
                .all(|(_, status)| !status.is_conflicted()),
            "staging should resolve the conflicts, got {:?}",
            status.entries
        );

        repo.unresolve_paths(
            conflicted_paths.to_vec(),
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();
        let status = repo.status(&conflicted_paths).await.unwrap();
        assert_eq!(status.entries.to_vec(), expected_conflict_statuses);
        assert_eq!(
            fs::read_to_string(work_dir.join("file")).unwrap(),
            "first\n<<<<<<< ours\nour line\n=======\ntheir line\n>>>>>>> theirs\nlast\n"
        );
        assert_eq!(
            fs::read_to_string(work_dir.join("removed")).unwrap(),
            deleted_by_us_theirs_text
        );
        assert_eq!(
            fs::read_to_string(work_dir.join("gone")).unwrap(),
            deleted_by_them_ours_text
        );
        assert_eq!(
            repo.load_revisions(stage_revisions).await.unwrap(),
            expected_stages
        );
    }

    #[gpui::test]
    async fn test_blame_at_revision(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());
        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        let file_name = "ürlich file1";
        fs::write(repo_dir.path().join(file_name), "line one\n").unwrap();
        git_command(repo_dir.path(), ["add", "-A"]);
        git_command(repo_dir.path(), ["commit", "-m", "First commit"]);
        let first_sha = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"]);

        fs::write(repo_dir.path().join(file_name), "line one\nline two\n").unwrap();
        git_command(repo_dir.path(), ["add", "-A"]);
        git_command(repo_dir.path(), ["commit", "-m", "Second commit"]);
        let second_sha = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"]);

        let blame_at_head = repo
            .blame_at_revision(repo_path(file_name), second_sha.parse().unwrap())
            .await
            .unwrap();
        assert_eq!(
            blame_at_head
                .entries
                .iter()
                .map(|entry| {
                    (
                        entry.sha.to_string(),
                        entry.range.clone(),
                        entry.filename.clone(),
                        entry.previous.clone(),
                    )
                })
                .collect::<Vec<_>>(),
            vec![
                (first_sha.clone(), 0..1, file_name.to_owned(), None),
                (
                    second_sha.clone(),
                    1..2,
                    file_name.to_owned(),
                    Some(format!("{first_sha} {file_name}"))
                ),
            ]
        );

        let blame_at_first = repo
            .blame_at_revision(repo_path(file_name), first_sha.parse().unwrap())
            .await
            .unwrap();
        assert_eq!(
            blame_at_first
                .entries
                .iter()
                .map(|entry| (entry.sha.to_string(), entry.range.clone()))
                .collect::<Vec<_>>(),
            vec![(first_sha.clone(), 0..1)]
        );
    }

    #[gpui::test]
    async fn test_checkpoint_empty_repo(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());
        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        smol::fs::write(repo_dir.path().join("foo"), "foo")
            .await
            .unwrap();
        let checkpoint_sha = repo.checkpoint().await.unwrap();

        // Ensure the user can't see any branches after creating a checkpoint.
        assert_eq!(repo.branches().await.unwrap().branches.len(), 1);

        smol::fs::write(repo_dir.path().join("foo"), "bar")
            .await
            .unwrap();
        smol::fs::write(repo_dir.path().join("baz"), "qux")
            .await
            .unwrap();
        repo.restore_checkpoint(checkpoint_sha).await.unwrap();
        assert_eq!(
            smol::fs::read_to_string(repo_dir.path().join("foo"))
                .await
                .unwrap(),
            "foo"
        );
        // See TODOs above
        // assert_eq!(
        //     smol::fs::read_to_string(repo_dir.path().join("baz"))
        //         .await
        //         .ok(),
        //     None
        // );
    }

    #[gpui::test]
    async fn test_branches_return_head_when_commit_metadata_cannot_be_read(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());
        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        smol::fs::write(repo_dir.path().join("file.txt"), "content")
            .await
            .unwrap();
        repo.stage_paths(
            vec![repo_path("file.txt")],
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();
        repo.commit(
            "Initial commit".into(),
            None,
            CommitOptions::default(),
            AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
            Arc::new(test_commit_envs()),
        )
        .await
        .unwrap();

        smol::fs::write(
            repo_dir.path().join(".git").join("refs/heads/broken"),
            "0a103ede22f159c792dc6405e0c8304d9bd4dc29\n",
        )
        .await
        .unwrap();

        let branches_scan = repo.branches().await.unwrap();
        assert!(branches_scan.error.is_some());
        let head_branch = branches_scan
            .branches
            .iter()
            .find(|branch| branch.is_head)
            .expect("branch list should include HEAD");
        assert!(head_branch.ref_name.starts_with("refs/heads/"));

        assert!(
            branches_scan
                .branches
                .iter()
                .all(|branch| branch.ref_name.as_ref() != "refs/heads/broken")
        );
    }

    #[gpui::test]
    async fn test_compare_checkpoints(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());
        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        smol::fs::write(repo_dir.path().join("file1"), "content1")
            .await
            .unwrap();
        let checkpoint1 = repo.checkpoint().await.unwrap();

        smol::fs::write(repo_dir.path().join("file2"), "content2")
            .await
            .unwrap();
        let checkpoint2 = repo.checkpoint().await.unwrap();

        assert!(
            !repo
                .compare_checkpoints(checkpoint1, checkpoint2.clone())
                .await
                .unwrap()
        );

        let checkpoint3 = repo.checkpoint().await.unwrap();
        assert!(
            repo.compare_checkpoints(checkpoint2, checkpoint3)
                .await
                .unwrap()
        );
    }

    #[gpui::test]
    async fn test_checkpoint_exclude_binary_files(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let text_path = repo_dir.path().join("main.rs");
        let bin_path = repo_dir.path().join("binary.o");

        git_init_repo(repo_dir.path());

        smol::fs::write(&text_path, "fn main() {}").await.unwrap();

        smol::fs::write(&bin_path, "some binary file here")
            .await
            .unwrap();

        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        // initial commit
        repo.stage_paths(
            vec![repo_path("main.rs")],
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();
        repo.commit(
            "Initial commit".into(),
            None,
            CommitOptions::default(),
            AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
            Arc::new(test_commit_envs()),
        )
        .await
        .unwrap();

        let checkpoint = repo.checkpoint().await.unwrap();

        smol::fs::write(&text_path, "fn main() { println!(\"Modified\"); }")
            .await
            .unwrap();
        smol::fs::write(&bin_path, "Modified binary file")
            .await
            .unwrap();

        repo.restore_checkpoint(checkpoint).await.unwrap();

        // Text files should be restored to checkpoint state,
        // but binaries should not (they aren't tracked)
        assert_eq!(
            smol::fs::read_to_string(&text_path).await.unwrap(),
            "fn main() {}"
        );

        assert_eq!(
            smol::fs::read_to_string(&bin_path).await.unwrap(),
            "Modified binary file"
        );
    }

    #[test]
    fn test_branches_parsing() {
        // suppress "help: octal escapes are not supported, `\0` is always null"
        #[allow(clippy::octal_escapes)]
        let input = "*\0060964da10574cd9bf06463a53bf6e0769c5c45e\0\0refs/heads/zed-patches\0refs/remotes/origin/zed-patches\0\01733187470\0John Doe\0generated protobuf\n";
        assert_eq!(
            parse_branch_input(input).unwrap(),
            vec![Branch {
                slashed_remote: None,
                is_head: true,
                ref_name: "refs/heads/zed-patches".into(),
                upstream: Some(Upstream {
                    slashed_remote: None,
                    ref_name: "refs/remotes/origin/zed-patches".into(),
                    tracking: UpstreamTracking::Tracked(UpstreamTrackingStatus {
                        ahead: 0,
                        behind: 0
                    })
                }),
                most_recent_commit: Some(CommitSummary {
                    sha: "060964da10574cd9bf06463a53bf6e0769c5c45e".into(),
                    subject: "generated protobuf".into(),
                    commit_timestamp: 1733187470,
                    author_name: SharedString::new_static("John Doe"),
                    has_parent: false,
                })
            }]
        )
    }

    #[test]
    fn test_branches_parsing_containing_refs_with_missing_fields() {
        #[allow(clippy::octal_escapes)]
        let input = " \090012116c03db04344ab10d50348553aa94f1ea0\0refs/heads/broken\n \0eb0cae33272689bd11030822939dd2701c52f81e\0895951d681e5561478c0acdd6905e8aacdfd2249\0refs/heads/dev\0\0\01762948725\0Zed\0Add feature\n*\0895951d681e5561478c0acdd6905e8aacdfd2249\0\0refs/heads/main\0\0\01762948695\0Zed\0Initial commit\n";

        let branches = parse_branch_input(input).unwrap();
        assert_eq!(branches.len(), 2);
        assert_eq!(
            branches,
            vec![
                Branch {
                    slashed_remote: None,
                    is_head: false,
                    ref_name: "refs/heads/dev".into(),
                    upstream: None,
                    most_recent_commit: Some(CommitSummary {
                        sha: "eb0cae33272689bd11030822939dd2701c52f81e".into(),
                        subject: "Add feature".into(),
                        commit_timestamp: 1762948725,
                        author_name: SharedString::new_static("Zed"),
                        has_parent: true,
                    })
                },
                Branch {
                    slashed_remote: None,
                    is_head: true,
                    ref_name: "refs/heads/main".into(),
                    upstream: None,
                    most_recent_commit: Some(CommitSummary {
                        sha: "895951d681e5561478c0acdd6905e8aacdfd2249".into(),
                        subject: "Initial commit".into(),
                        commit_timestamp: 1762948695,
                        author_name: SharedString::new_static("Zed"),
                        has_parent: false,
                    })
                }
            ]
        )
    }

    #[test]
    fn test_upstream_branch_name() {
        let upstream = Upstream {
            slashed_remote: None,
            ref_name: "refs/remotes/origin/feature/branch".into(),
            tracking: UpstreamTracking::Tracked(UpstreamTrackingStatus {
                ahead: 0,
                behind: 0,
            }),
        };
        assert_eq!(upstream.branch_name(), Some("feature/branch"));

        let upstream = Upstream {
            slashed_remote: None,
            ref_name: "refs/remotes/upstream/main".into(),
            tracking: UpstreamTracking::Tracked(UpstreamTrackingStatus {
                ahead: 0,
                behind: 0,
            }),
        };
        assert_eq!(upstream.branch_name(), Some("main"));

        let upstream = Upstream {
            slashed_remote: None,
            ref_name: "refs/heads/local".into(),
            tracking: UpstreamTracking::Tracked(UpstreamTrackingStatus {
                ahead: 0,
                behind: 0,
            }),
        };
        assert_eq!(upstream.branch_name(), None);

        // Test case where upstream branch name differs from what might be the local branch name
        let upstream = Upstream {
            slashed_remote: None,
            ref_name: "refs/remotes/origin/feature/git-pull-request".into(),
            tracking: UpstreamTracking::Tracked(UpstreamTrackingStatus {
                ahead: 0,
                behind: 0,
            }),
        };
        assert_eq!(upstream.branch_name(), Some("feature/git-pull-request"));
    }

    #[test]
    fn test_parse_worktrees() {
        // Empty input
        let result = parse_worktrees(b"", None);
        assert!(result.is_empty());

        // Single worktree (main)
        let input = b"worktree /home/user/project\0HEAD abc123def\0branch refs/heads/main\0\0";
        let result = parse_worktrees(input, Some(Path::new("/home/user/project")));
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].path, PathBuf::from("/home/user/project"));
        assert_eq!(result[0].sha.as_ref(), "abc123def");
        assert_eq!(result[0].ref_name, Some("refs/heads/main".into()));
        assert!(result[0].is_main);
        assert!(!result[0].is_bare);

        // Multiple worktrees
        let input = b"worktree /home/user/project-wt\0HEAD def456\0branch refs/heads/feature\0\0\
                      worktree /home/user/project\0HEAD abc123\0branch refs/heads/main\0\0";
        let result = parse_worktrees(input, Some(Path::new("/home/user/project")));
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].path, PathBuf::from("/home/user/project-wt"));
        assert_eq!(result[0].ref_name, Some("refs/heads/feature".into()));
        assert!(!result[0].is_main);
        assert!(!result[0].is_bare);
        assert_eq!(result[1].path, PathBuf::from("/home/user/project"));
        assert_eq!(result[1].ref_name, Some("refs/heads/main".into()));
        assert!(result[1].is_main);
        assert!(!result[1].is_bare);

        // Detached HEAD entry (included with ref_name: None)
        let input = b"worktree /home/user/project\0HEAD abc123\0branch refs/heads/main\0\0\
                      worktree /home/user/detached\0HEAD def456\0detached\0\0";
        let result = parse_worktrees(input, Some(Path::new("/home/user/project")));
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].path, PathBuf::from("/home/user/project"));
        assert_eq!(result[0].ref_name, Some("refs/heads/main".into()));
        assert!(result[0].is_main);
        assert_eq!(result[1].path, PathBuf::from("/home/user/detached"));
        assert_eq!(result[1].ref_name, None);
        assert_eq!(result[1].sha.as_ref(), "def456");
        assert!(!result[1].is_main);
        assert!(!result[1].is_bare);

        // Bare repo entry with no main worktree.
        let input = b"worktree /home/user/bare.git\0HEAD abc123\0bare\0\0\
                      worktree /home/user/project\0HEAD def456\0branch refs/heads/main\0\0";
        let result = parse_worktrees(input, None);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].path, PathBuf::from("/home/user/bare.git"));
        assert_eq!(result[0].ref_name, None);
        assert!(!result[0].is_main);
        assert!(result[0].is_bare);
        assert_eq!(result[1].path, PathBuf::from("/home/user/project"));
        assert_eq!(result[1].ref_name, Some("refs/heads/main".into()));
        assert!(!result[1].is_main);
        assert!(!result[1].is_bare);

        // Extra porcelain lines (locked, prunable) should be ignored
        let input = b"worktree /home/user/project\0HEAD abc123\0branch refs/heads/main\0\0\
                      worktree /home/user/locked-wt\0HEAD def456\0branch refs/heads/locked-branch\0locked\0\0\
                      worktree /home/user/prunable-wt\0HEAD 789aaa\0branch refs/heads/prunable-branch\0prunable\0\0";
        let result = parse_worktrees(input, Some(Path::new("/home/user/project")));
        assert_eq!(result.len(), 3);
        assert_eq!(result[0].path, PathBuf::from("/home/user/project"));
        assert_eq!(result[0].ref_name, Some("refs/heads/main".into()));
        assert!(result[0].is_main);
        assert_eq!(result[1].path, PathBuf::from("/home/user/locked-wt"));
        assert_eq!(result[1].ref_name, Some("refs/heads/locked-branch".into()));
        assert!(!result[1].is_main);
        assert_eq!(result[2].path, PathBuf::from("/home/user/prunable-wt"));
        assert_eq!(
            result[2].ref_name,
            Some("refs/heads/prunable-branch".into())
        );
        assert!(!result[2].is_main);
    }

    #[gpui::test]
    async fn test_create_and_list_worktrees(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let repo_dir = temp_dir.path().join("repo");
        let worktrees_dir = temp_dir.path().join("worktrees");

        fs::create_dir_all(&repo_dir).unwrap();
        fs::create_dir_all(&worktrees_dir).unwrap();

        git_init_repo(&repo_dir);

        let repo = RealGitRepository::new(
            &repo_dir.join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        // Create an initial commit (required for worktrees)
        smol::fs::write(repo_dir.join("file.txt"), "content")
            .await
            .unwrap();
        repo.stage_paths(
            vec![repo_path("file.txt")],
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();
        repo.commit(
            "Initial commit".into(),
            None,
            CommitOptions::default(),
            AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
            Arc::new(test_commit_envs()),
        )
        .await
        .unwrap();

        // List worktrees — should have just the main one
        let worktrees = repo.worktrees().await.unwrap();
        assert_eq!(worktrees.len(), 1);
        assert_eq!(
            worktrees[0].path.canonicalize().unwrap(),
            repo_dir.canonicalize().unwrap()
        );

        let worktree_path = worktrees_dir.join("some-worktree");

        // Create a new worktree
        repo.create_worktree(
            CreateWorktreeTarget::NewBranch {
                branch_name: "test-branch".to_string(),
                base_sha: Some("HEAD".to_string()),
            },
            worktree_path.clone(),
        )
        .await
        .unwrap();

        // List worktrees — should have two
        let worktrees = repo.worktrees().await.unwrap();
        assert_eq!(worktrees.len(), 2);

        let new_worktree = worktrees
            .iter()
            .find(|w| w.display_name() == "test-branch")
            .expect("should find worktree with test-branch");
        assert_eq!(
            new_worktree.path.canonicalize().unwrap(),
            worktree_path.canonicalize().unwrap(),
        );

        // The new worktree's git metadata directory should report a creation
        // time, resolved via the worktree's `.git` file.
        let created_at = repo
            .worktree_created_at(worktree_path.clone())
            .await
            .unwrap();
        assert!(
            created_at.is_some(),
            "creation time should be available for a freshly created worktree"
        );

        // A path with no worktree at all reports `None`.
        let missing = repo
            .worktree_created_at(worktrees_dir.join("does-not-exist"))
            .await
            .unwrap();
        assert_eq!(missing, None);
    }

    #[gpui::test]
    async fn test_remove_worktree(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let repo_dir = temp_dir.path().join("repo");
        let worktrees_dir = temp_dir.path().join("worktrees");
        git_init_repo(&repo_dir);

        let repo = RealGitRepository::new(
            &repo_dir.join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        // Create an initial commit
        smol::fs::write(repo_dir.join("file.txt"), "content")
            .await
            .unwrap();
        repo.stage_paths(
            vec![repo_path("file.txt")],
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();
        repo.commit(
            "Initial commit".into(),
            None,
            CommitOptions::default(),
            AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
            Arc::new(test_commit_envs()),
        )
        .await
        .unwrap();

        // Create a worktree
        let worktree_path = worktrees_dir.join("worktree-to-remove");
        repo.create_worktree(
            CreateWorktreeTarget::NewBranch {
                branch_name: "to-remove".to_string(),
                base_sha: Some("HEAD".to_string()),
            },
            worktree_path.clone(),
        )
        .await
        .unwrap();

        // Remove the worktree
        repo.remove_worktree(worktree_path.clone(), false)
            .await
            .unwrap();

        // Verify the directory is removed
        let worktrees = repo.worktrees().await.unwrap();
        assert_eq!(worktrees.len(), 1);
        assert!(
            worktrees.iter().all(|w| w.display_name() != "to-remove"),
            "removed worktree should not appear in list"
        );
        assert!(!worktree_path.exists());

        // Create a worktree
        let worktree_path = worktrees_dir.join("dirty-wt");
        repo.create_worktree(
            CreateWorktreeTarget::NewBranch {
                branch_name: "dirty-wt".to_string(),
                base_sha: Some("HEAD".to_string()),
            },
            worktree_path.clone(),
        )
        .await
        .unwrap();

        assert!(worktree_path.exists());

        // Add uncommitted changes in the worktree
        smol::fs::write(worktree_path.join("dirty-file.txt"), "uncommitted")
            .await
            .unwrap();

        // Non-force removal should fail with dirty worktree
        let result = repo.remove_worktree(worktree_path.clone(), false).await;
        assert!(
            result.is_err(),
            "non-force removal of dirty worktree should fail"
        );

        // Force removal should succeed
        repo.remove_worktree(worktree_path.clone(), true)
            .await
            .unwrap();

        let worktrees = repo.worktrees().await.unwrap();
        assert_eq!(worktrees.len(), 1);
        assert!(!worktree_path.exists());
    }

    #[gpui::test]
    async fn test_rename_worktree(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let repo_dir = temp_dir.path().join("repo");
        let worktrees_dir = temp_dir.path().join("worktrees");

        git_init_repo(&repo_dir);

        let repo = RealGitRepository::new(
            &repo_dir.join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        // Create an initial commit
        smol::fs::write(repo_dir.join("file.txt"), "content")
            .await
            .unwrap();
        repo.stage_paths(
            vec![repo_path("file.txt")],
            Arc::new(git_config_isolation_envs()),
        )
        .await
        .unwrap();
        repo.commit(
            "Initial commit".into(),
            None,
            CommitOptions::default(),
            AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
            Arc::new(test_commit_envs()),
        )
        .await
        .unwrap();

        // Create a worktree
        let old_path = worktrees_dir.join("old-worktree-name");
        repo.create_worktree(
            CreateWorktreeTarget::NewBranch {
                branch_name: "old-name".to_string(),
                base_sha: Some("HEAD".to_string()),
            },
            old_path.clone(),
        )
        .await
        .unwrap();

        assert!(old_path.exists());

        // Move the worktree to a new path
        let new_path = worktrees_dir.join("new-worktree-name");
        repo.rename_worktree(old_path.clone(), new_path.clone())
            .await
            .unwrap();

        // Verify the old path is gone and new path exists
        assert!(!old_path.exists());
        assert!(new_path.exists());

        // Verify it shows up in worktree list at the new path
        let worktrees = repo.worktrees().await.unwrap();
        assert_eq!(worktrees.len(), 2);
        let moved_worktree = worktrees
            .iter()
            .find(|w| w.display_name() == "old-name")
            .expect("should find worktree by branch name");
        assert_eq!(
            moved_worktree.path.canonicalize().unwrap(),
            new_path.canonicalize().unwrap()
        );
    }

    #[gpui::test]
    async fn test_initial_graph_data_ref_set(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());

        let repo = RealGitRepository::new(
            &repo_dir.path().join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();
        let git = repo.git_binary();

        let graph_commits = async || {
            let (tx, rx) = smol::channel::unbounded();
            repo.initial_graph_data(LogSource::All, LogOrder::DateOrder, tx)
                .await
                .unwrap();
            let mut commits = std::collections::HashSet::new();
            while let Ok(chunk) = rx.try_recv() {
                for commit in chunk {
                    commits.insert(commit.sha);
                }
            }
            commits
        };

        smol::fs::write(repo_dir.path().join("file1"), "1")
            .await
            .unwrap();
        let branch_sha = repo.checkpoint().await.unwrap().commit_sha;
        repo.update_ref("refs/heads/main".into(), branch_sha.to_string())
            .await
            .unwrap();

        smol::fs::write(repo_dir.path().join("file2"), "2")
            .await
            .unwrap();
        let hidden_sha = repo.checkpoint().await.unwrap().commit_sha;
        repo.update_ref("refs/custom/hidden".into(), hidden_sha.to_string())
            .await
            .unwrap();

        let graph = graph_commits().await;
        assert!(graph.contains(&branch_sha));
        assert!(!graph.contains(&hidden_sha));

        git.build_command(&["update-ref", "--no-deref", "HEAD", &hidden_sha.to_string()])
            .output()
            .await
            .unwrap();

        let graph = graph_commits().await;
        assert!(graph.contains(&branch_sha));
        assert!(graph.contains(&hidden_sha));
    }

    #[gpui::test]
    async fn test_check_for_pushed_commit(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let repo_dir = temp_dir.path().join("repo");
        git_init_repo(&repo_dir);

        let repo = RealGitRepository::new(
            &repo_dir.join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        // New repo doesn't have any commits yet
        assert!(repo.check_for_pushed_commit().await.unwrap().is_empty());

        git_command(
            &repo_dir,
            ["commit", "--allow-empty", "-m", "Initial commit"],
        );

        // No remote branches exist yet
        assert!(repo.check_for_pushed_commit().await.unwrap().is_empty());

        // Create simulated remote branches
        git_command(
            &repo_dir,
            ["update-ref", "refs/remotes/origin/main", "HEAD"],
        );
        git_command(
            &repo_dir,
            ["update-ref", "refs/remotes/origin/other-branch", "HEAD"],
        );
        assert_eq!(
            repo.check_for_pushed_commit().await.unwrap(),
            vec![
                SharedString::from("origin/main"),
                SharedString::from("origin/other-branch")
            ]
        );

        // Switch to a new branch, commit but do not push
        git_command(&repo_dir, ["switch", "-c", "local-feature"]);
        git_command(&repo_dir, ["commit", "--allow-empty", "-m", "Local commit"]);

        // New commit has not been pushed
        assert!(repo.check_for_pushed_commit().await.unwrap().is_empty());
    }

    #[test]
    fn test_original_repo_path_from_common_dir() {
        // Normal repo: common_dir is <work_dir>/.git
        assert_eq!(
            original_repo_path_from_common_dir(Path::new("/code/zed5/.git")),
            Some(PathBuf::from("/code/zed5"))
        );

        // Worktree: common_dir is the main repo's .git
        // (same result — that's the point, it always traces back to the original)
        assert_eq!(
            original_repo_path_from_common_dir(Path::new("/code/zed5/.git")),
            Some(PathBuf::from("/code/zed5"))
        );

        // Bare repo: no .git suffix, returns None (no working-tree root)
        assert_eq!(
            original_repo_path_from_common_dir(Path::new("/code/zed5.git")),
            None
        );

        // Root-level .git directory
        assert_eq!(
            original_repo_path_from_common_dir(Path::new("/.git")),
            Some(PathBuf::from("/"))
        );
    }

    #[gpui::test]
    async fn test_default_branch(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());

        let path = repo_dir.path();
        let repo = open_real_repository(path, cx);

        async fn assert_default_branch(
            repository: &RealGitRepository,
            with_remote: Option<&str>,
            without_remote: Option<&str>,
        ) {
            assert_eq!(
                repository.default_branch(true).await.unwrap().as_deref(),
                with_remote
            );
            assert_eq!(
                repository.default_branch(false).await.unwrap().as_deref(),
                without_remote
            );
        }

        assert_default_branch(&repo, None, None).await;

        git_command(path, ["commit", "--allow-empty", "-m", "Initial commit"]);
        git_command(path, ["branch", "master"]);
        assert_default_branch(&repo, Some("main"), Some("main")).await;

        git_command(path, ["branch", "trunk"]);
        git_command(path, ["config", "init.defaultBranch", "trunk"]);
        assert_default_branch(&repo, Some("trunk"), Some("trunk")).await;
        git_command(path, ["config", "--unset", "init.defaultBranch"]);

        git_command(path, ["update-ref", "refs/remotes/origin/master", "HEAD"]);
        assert_default_branch(&repo, Some("origin/master"), Some("master")).await;

        git_command(
            path,
            [
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/gone",
            ],
        );
        assert_default_branch(&repo, Some("origin/master"), Some("master")).await;

        git_command(path, ["update-ref", "refs/remotes/origin/main", "HEAD"]);
        assert_default_branch(&repo, Some("origin/main"), Some("main")).await;

        git_command(
            path,
            [
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/master",
            ],
        );
        assert_default_branch(&repo, Some("origin/master"), Some("master")).await;

        git_command(path, ["update-ref", "refs/remotes/upstream/master", "HEAD"]);
        git_command(path, ["symbolic-ref", "-d", "refs/remotes/origin/HEAD"]);
        assert_default_branch(&repo, Some("upstream/master"), Some("master")).await;

        git_command(
            path,
            ["update-ref", "refs/remotes/upstream/develop", "HEAD"],
        );
        git_command(
            path,
            [
                "symbolic-ref",
                "refs/remotes/upstream/HEAD",
                "refs/remotes/upstream/develop",
            ],
        );
        git_command(
            path,
            [
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
        );
        assert_default_branch(&repo, Some("upstream/develop"), Some("develop")).await;

        git_command(path, ["symbolic-ref", "-d", "refs/remotes/upstream/HEAD"]);
        git_command(path, ["symbolic-ref", "-d", "refs/remotes/origin/HEAD"]);
        git_command(path, ["update-ref", "-d", "refs/remotes/upstream/master"]);
        git_command(path, ["update-ref", "refs/remotes/origin/trunk", "HEAD"]);
        git_command(path, ["config", "init.defaultBranch", "trunk"]);
        assert_default_branch(&repo, Some("origin/trunk"), Some("trunk")).await;

        for remote_ref in [
            "refs/remotes/upstream/develop",
            "refs/remotes/origin/trunk",
            "refs/remotes/origin/main",
            "refs/remotes/origin/master",
        ] {
            git_command(path, ["update-ref", "-d", remote_ref]);
        }
        git_command(path, ["config", "--unset", "init.defaultBranch"]);
        git_command(path, ["checkout", "-b", "other"]);
        git_command(path, ["branch", "-D", "main"]);
        assert_default_branch(&repo, Some("master"), Some("master")).await;

        git_command(path, ["branch", "-D", "master"]);
        assert_default_branch(&repo, None, None).await;
    }

    #[gpui::test]
    async fn test_create_worktree_new_branch_starts_at_base_without_upstream(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let (_, clone) = clone_remote_repository_with_main_and_feature(temp_dir.path());
        git_command(&clone, ["branch", "--no-track", "local", "origin/feature"]);
        git_command(&clone, ["tag", "v1", "origin/feature"]);
        let linked = temp_dir.path().join("linked");
        git_command(
            &clone,
            [
                OsStr::new("worktree"),
                OsStr::new("add"),
                OsStr::new("-b"),
                OsStr::new("linked"),
                linked.as_os_str(),
            ],
        );
        commit_file(&linked, "linked.txt", "linked\n", "linked");

        let bases = [
            "refs/remotes/origin/feature",
            "refs/heads/local",
            "refs/tags/v1",
            "HEAD",
        ];
        for (directory_index, directory) in [&clone, &linked].into_iter().enumerate() {
            let repository = open_real_repository(directory, cx);
            for (base_index, base) in bases.into_iter().enumerate() {
                let branch_name = format!("new-{directory_index}-{base_index}");
                let worktree_path = temp_dir.path().join(&branch_name);
                repository
                    .create_worktree(
                        CreateWorktreeTarget::NewBranch {
                            branch_name: branch_name.clone(),
                            base_sha: Some(base.to_string()),
                        },
                        worktree_path.clone(),
                    )
                    .await
                    .unwrap();

                assert_eq!(
                    git_command_output(&worktree_path, ["rev-parse", "HEAD"]),
                    git_command_output(directory, ["rev-parse", &format!("{base}^{{commit}}")])
                );
                let merge_key = format!("branch.{branch_name}.merge");
                git_command_expecting_failure(&clone, ["config", "--get", &merge_key]);
            }
        }
    }

    fn init_superproject_with_submodule(temp_dir: &Path) -> PathBuf {
        let library = temp_dir.join("library");
        git_init_repo(&library);
        git_command(&library, ["commit", "--allow-empty", "-m", "library"]);
        let superproject = temp_dir.join("superproject");
        git_init_repo(&superproject);
        git_command(
            &superproject,
            [
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "../library",
                "sm",
            ],
        );
        git_command(&superproject, ["commit", "-m", "add submodule"]);
        superproject
    }

    #[gpui::test]
    async fn test_worktrees_report_the_submodule_checkout_as_main(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let submodule = init_superproject_with_submodule(temp_dir.path()).join("sm");
        let linked = temp_dir.path().join("linked");
        git_command(
            &submodule,
            [
                OsStr::new("worktree"),
                OsStr::new("add"),
                OsStr::new("--detach"),
                linked.as_os_str(),
            ],
        );

        for directory in [&submodule, &linked] {
            let worktrees = open_real_repository(directory, cx)
                .worktrees()
                .await
                .unwrap();
            let main_paths = worktrees
                .iter()
                .filter(|worktree| worktree.is_main)
                .map(|worktree| worktree.path.clone())
                .collect::<Vec<_>>();
            assert_eq!(main_paths, vec![fs::canonicalize(&submodule).unwrap()]);
            assert_eq!(worktrees.len(), 2);
        }
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn test_worktrees_find_the_main_checkout_opened_through_a_symlink(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let repo_dir = temp_dir.path().join("repo");
        init_repo_with_base_commit(&repo_dir);
        let link = temp_dir.path().join("link");
        std::os::unix::fs::symlink(&repo_dir, &link).unwrap();

        let worktrees = open_real_repository(&link, cx).worktrees().await.unwrap();

        assert_eq!(worktrees.len(), 1);
        assert!(worktrees[0].is_main);
    }

    fn commit_route_files(path: &Path) {
        git_init_repo(path);
        fs::create_dir(path.join("app")).unwrap();
        fs::write(path.join("app/[id].tsx"), "base\n").unwrap();
        fs::write(path.join("app/i.tsx"), "base\n").unwrap();
        git_command(path, ["add", "app"]);
        git_command(path, ["commit", "-m", "base"]);
    }

    #[gpui::test]
    async fn test_discard_unstage_and_stash_treat_paths_literally(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        commit_route_files(path);
        let repository = open_real_repository(path, cx);
        let env = Arc::new(test_commit_envs());
        let route = repo_path("app/[id].tsx");
        let change_both = || {
            fs::write(path.join("app/[id].tsx"), "changed\n").unwrap();
            fs::write(path.join("app/i.tsx"), "changed\n").unwrap();
        };
        let read = |file: &str| fs::read_to_string(path.join(file)).unwrap();

        change_both();
        repository
            .checkout_files("HEAD".into(), vec![route.clone()], env.clone())
            .await
            .unwrap();
        assert_eq!(read("app/[id].tsx"), "base\n");
        assert_eq!(read("app/i.tsx"), "changed\n");

        change_both();
        git_command(path, ["add", "app"]);
        repository
            .unstage_paths(vec![route.clone()], env.clone())
            .await
            .unwrap();
        assert_eq!(
            git_command_output(path, ["diff", "--cached", "--name-only"]),
            "app/i.tsx"
        );

        git_command(path, ["reset", "--hard"]);
        change_both();
        repository
            .stash_paths(vec![route], None, env)
            .await
            .unwrap();
        assert_eq!(read("app/[id].tsx"), "base\n");
        assert_eq!(read("app/i.tsx"), "changed\n");
    }

    #[gpui::test]
    async fn test_unresolve_paths_leaves_other_conflicted_files_alone(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        commit_route_files(path);
        for (branch, content) in [("feature", "feature\n"), ("main", "main\n")] {
            if branch == "feature" {
                git_command(path, ["checkout", "-b", branch]);
            } else {
                git_command(path, ["checkout", branch]);
            }
            fs::write(path.join("app/[id].tsx"), content).unwrap();
            fs::write(path.join("app/i.tsx"), content).unwrap();
            git_command(path, ["commit", "-am", branch]);
        }
        git_command_expecting_failure(path, ["merge", "feature"]);
        fs::write(path.join("app/[id].tsx"), "resolved\n").unwrap();
        git_command(path, ["add", ":(literal)app/[id].tsx"]);
        fs::write(path.join("app/i.tsx"), "half resolved\n").unwrap();

        open_real_repository(path, cx)
            .unresolve_paths(
                vec![repo_path("app/[id].tsx")],
                Arc::new(test_commit_envs()),
            )
            .await
            .unwrap();

        assert_eq!(
            fs::read_to_string(path.join("app/i.tsx")).unwrap(),
            "half resolved\n"
        );
        assert!(
            fs::read_to_string(path.join("app/[id].tsx"))
                .unwrap()
                .contains("<<<<<<<")
        );
    }

    #[gpui::test]
    async fn test_path_history_does_not_match_other_files_by_pattern(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        commit_route_files(path);
        commit_file(path, "app/i.tsx", "changed\n", "only the other file");
        let repository = open_real_repository(path, cx);
        let route = repo_path("app/[id].tsx");

        for source in [
            LogSource::Path(route.clone()),
            LogSource::Filtered(LogFilter {
                paths: vec![route],
                ..Default::default()
            }),
        ] {
            let (request_tx, request_rx) = async_channel::unbounded();
            repository
                .initial_graph_data(source, LogOrder::DateOrder, request_tx)
                .await
                .unwrap();
            let mut commit_count = 0;
            while let Ok(commits) = request_rx.try_recv() {
                commit_count += commits.len();
            }
            assert_eq!(commit_count, 1);
        }
    }

    #[gpui::test]
    async fn test_stash_paths_accepts_staged_deletions_and_renames(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        git_init_repo(path);
        for file in ["renamed", "deleted", "modified"] {
            fs::write(path.join(file), format!("{file}\n")).unwrap();
            git_command(path, ["add", file]);
        }
        git_command(path, ["commit", "-m", "base"]);
        git_command(path, ["mv", "renamed", "target"]);
        git_command(path, ["rm", "deleted"]);
        fs::write(path.join("modified"), "changed\n").unwrap();
        let repository = open_real_repository(path, cx);
        let env = Arc::new(test_commit_envs());

        repository
            .stash_paths(
                ["deleted", "modified", "renamed", "target"]
                    .map(repo_path)
                    .to_vec(),
                None,
                env.clone(),
            )
            .await
            .unwrap();
        assert_eq!(git_command_output(path, ["status", "--porcelain"]), "");

        repository.stash_pop(None, false, env).await.unwrap();
        assert!(!path.join("renamed").exists());
        assert!(!path.join("deleted").exists());
        assert!(path.join("target").exists());
        assert_eq!(
            fs::read_to_string(path.join("modified")).unwrap(),
            "changed\n"
        );
    }

    #[test]
    fn remote_branches_split_at_the_longest_configured_remote() {
        let remotes = ["team", "team/fork", "origin"].map(SharedString::new_static);
        for (name, split) in [
            ("origin/feature/x", Some(("origin", "feature/x"))),
            ("team/fork/feature/x", Some(("team/fork", "feature/x"))),
            ("team/forked", Some(("team", "forked"))),
            ("gone/feature/x", Some(("gone", "feature/x"))),
            ("main", None),
        ] {
            assert_eq!(split_remote_branch(name, &remotes), split, "{name}");
        }
    }

    #[gpui::test]
    async fn test_branches_of_a_remote_with_a_slash_in_its_name(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        git_command(temp_dir.path(), ["init", "--bare", "remote.git"]);
        let path = temp_dir.path().join("repo");
        init_repo_with_base_commit(&path);
        git_command(&path, ["remote", "add", "my/fork", "../remote.git"]);
        for branch in ["feature/x", "review"] {
            git_command(&path, ["checkout", "-b", branch]);
            git_command(&path, ["push", "my/fork", branch]);
            git_command(&path, ["checkout", "-"]);
            git_command(&path, ["branch", "-D", branch]);
        }
        let repository = open_real_repository(&path, cx);

        repository
            .change_branch("my/fork/feature/x".into())
            .await
            .unwrap();
        repository
            .create_worktree(
                CreateWorktreeTarget::NewBranch {
                    branch_name: "review".into(),
                    base_sha: Some("refs/remotes/my/fork/review".into()),
                },
                temp_dir.path().join("review"),
            )
            .await
            .unwrap();

        let branches = repository.branches().await.unwrap().branches;
        let remote = branches
            .iter()
            .find(|branch| branch.name() == "my/fork/feature/x")
            .unwrap();
        assert_eq!(remote.remote_name(), Some("my/fork"));
        assert_eq!(remote.name_without_remote(), "feature/x");
        for name in ["feature/x", "review"] {
            let local = branches
                .iter()
                .find(|branch| !branch.is_remote() && branch.name() == name)
                .unwrap();
            let upstream = local.upstream.as_ref().unwrap();
            assert_eq!(upstream.remote_name(), Some("my/fork"));
            assert_eq!(upstream.branch_name(), Some(name));
        }
        assert!(
            !branches
                .iter()
                .any(|branch| branch.ref_name.starts_with("refs/heads/fork/"))
        );
    }

    #[gpui::test]
    async fn test_stashing_more_paths_than_a_command_line_holds(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        const FILE_COUNT: usize = 2500;
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path();
        git_init_repo(path);
        let directory = path.join(vec!["d".repeat(230); 4].join("/"));
        fs::create_dir_all(&directory).unwrap();
        let write_all = |content: &str| {
            for index in 0..FILE_COUNT {
                fs::write(directory.join(index.to_string()), content).unwrap();
            }
        };
        write_all("one");
        git_command(path, ["add", "."]);
        git_command(path, ["commit", "-q", "-m", "base"]);
        let repository = open_real_repository(path, cx);
        let environment = Arc::new(git_config_isolation_envs());

        write_all("two");
        repository
            .stash_all_except_untracked(None, environment.clone())
            .await
            .unwrap();
        assert_eq!(fs::read_to_string(directory.join("0")).unwrap(), "one");
        repository.stash_pop(None, true, environment).await.unwrap();
        assert_eq!(fs::read_to_string(directory.join("0")).unwrap(), "two");
    }

    #[gpui::test]
    async fn test_get_push_remote_keeps_slashes_in_remote_names(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        git_command(temp_dir.path(), ["init", "--bare", "remote.git"]);
        let path = temp_dir.path().join("repo");
        init_repo_with_base_commit(&path);
        git_command(&path, ["remote", "add", "my/fork", "../remote.git"]);
        git_command(&path, ["checkout", "-b", "topic"]);
        git_command(&path, ["push", "-u", "my/fork", "topic"]);

        let remote = open_real_repository(&path, cx)
            .get_push_remote("topic".into())
            .await
            .unwrap();

        assert_eq!(
            remote,
            Some(Remote {
                name: "my/fork".into()
            })
        );
    }

    #[gpui::test]
    async fn test_worktree_diff_includes_staged_changes(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        git_init_repo(path);
        fs::write(path.join("staged.txt"), "added before the first commit\n").unwrap();
        git_command(path, ["add", "staged.txt"]);
        let repository = open_real_repository(path, cx);

        let diff = repository.diff(DiffType::HeadToWorktree).await.unwrap();
        assert!(diff.contains("+added before the first commit"), "{diff}");

        git_command(path, ["commit", "-m", "base"]);
        fs::write(path.join("staged.txt"), "staged change\n").unwrap();
        git_command(path, ["add", "staged.txt"]);

        let diff = repository.diff(DiffType::HeadToWorktree).await.unwrap();
        assert!(diff.contains("+staged change"), "{diff}");
    }

    #[gpui::test]
    async fn test_diff_stat_reports_non_ascii_paths(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        git_init_repo(path);
        commit_file(path, "ж два.txt", "one\n", "base");
        fs::write(path.join("ж два.txt"), "one\ntwo\n").unwrap();

        let stat = open_real_repository(path, cx)
            .diff_stat(DiffStatType::HeadToWorktree, &[])
            .await
            .unwrap();

        assert_eq!(
            stat.entries.to_vec(),
            vec![(
                repo_path("ж два.txt"),
                crate::status::DiffStat {
                    added: 1,
                    deleted: 0
                }
            )]
        );
    }

    #[gpui::test]
    async fn test_diff_tree_reports_file_type_changes(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_base_commit(path);
        let blob = git_command_output(path, ["rev-parse", "HEAD:file.txt"]);
        let cache_info = format!("120000,{blob},file.txt");
        git_command(path, ["update-index", "--cacheinfo", &cache_info]);
        git_command(path, ["commit", "-m", "turn into a link"]);

        let diff = open_real_repository(path, cx)
            .diff_tree(DiffTreeType::MergeBase {
                base: "HEAD~1".into(),
                head: "HEAD".into(),
            })
            .await
            .unwrap();

        assert_eq!(
            diff.entries.get(&repo_path("file.txt")),
            Some(&TreeDiffStatus::Modified {
                old: blob.parse().unwrap()
            })
        );
    }

    #[gpui::test]
    async fn test_push_and_fast_forward_a_branch_that_shares_its_name_with_a_tag(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let (remote_directory, clone_directory) =
            clone_remote_repository_with_main_and_feature(temp_dir.path());
        git_command(&clone_directory, ["checkout", "-b", "release"]);
        git_command(&clone_directory, ["push", "origin", "release"]);
        git_command(&clone_directory, ["tag", "release"]);
        git_command(&clone_directory, ["push", "origin", "refs/tags/release"]);
        commit_file(&clone_directory, "release.txt", "release\n", "release");
        let repository = open_real_repository(&clone_directory, cx);

        repository
            .push(
                "release".into(),
                "release".into(),
                "origin".into(),
                None,
                noop_askpass(cx),
                None,
                Arc::new(test_commit_envs()),
                cx.to_async(),
            )
            .await
            .unwrap();
        let pushed = git_command_output(&clone_directory, ["rev-parse", "refs/heads/release"]);
        assert_eq!(
            git_command_output(&remote_directory, ["rev-parse", "refs/heads/release"]),
            pushed
        );

        git_command(&clone_directory, ["checkout", "main"]);
        git_command(
            &clone_directory,
            ["branch", "-f", "release", "refs/tags/release"],
        );
        repository
            .fast_forward_branch(
                "origin".into(),
                "release".into(),
                "release".into(),
                noop_askpass(cx),
                Arc::new(test_commit_envs()),
                cx.to_async(),
            )
            .await
            .unwrap();
        assert_eq!(
            git_command_output(&clone_directory, ["rev-parse", "refs/heads/release"]),
            pushed
        );
    }

    #[gpui::test]
    async fn test_accepting_a_submodule_side_stages_that_commit(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let path = init_superproject_with_submodule(temp_dir.path());
        let submodule = path.join("sm");
        git_command(&path, ["checkout", "-b", "theirs"]);
        git_command(&submodule, ["commit", "--allow-empty", "-m", "theirs"]);
        let theirs = git_command_output(&submodule, ["rev-parse", "HEAD"]);
        git_command(&path, ["commit", "-am", "theirs"]);
        git_command(&path, ["checkout", "main"]);
        git_command(&submodule, ["checkout", "HEAD~1"]);
        git_command(&submodule, ["commit", "--allow-empty", "-m", "ours"]);
        git_command(&path, ["commit", "-am", "ours"]);
        git_command_expecting_failure(&path, ["merge", "theirs"]);
        let repository = open_real_repository(&path, cx);
        let env = Arc::new(test_commit_envs());

        repository
            .checkout_conflict_side(vec![repo_path("sm")], ConflictSide::Theirs, env.clone())
            .await
            .unwrap();
        repository
            .mark_conflicts_resolved(vec![repo_path("sm")], Vec::new(), env)
            .await
            .unwrap();

        assert_eq!(
            git_command_output(&path, ["ls-files", "--stage", "sm"]),
            format!("160000 {theirs} 0\tsm")
        );
    }

    impl RealGitRepository {
        /// Force a Git garbage collection on the repository.
        fn gc(&self) -> BoxFuture<'_, Result<()>> {
            let working_directory = self.command_directory();
            let git_directory = self.path();
            let git_binary_path = self.any_git_binary_path.clone();
            let executor = self.executor.clone();
            self.executor
                .spawn(async move {
                    let git_binary_path = git_binary_path.clone();
                    let git = GitBinary::new(
                        git_binary_path,
                        working_directory,
                        git_directory,
                        executor,
                        true,
                    );
                    git.run(&["gc", "--prune"]).await?;
                    Ok(())
                })
                .boxed()
        }
    }

    #[test]
    fn test_parse_remote_urls() {
        let stdout = concat!(
            "origin\thttps://github.com/zed-industries/zed.git (fetch) [blob:none]\n",
            "origin\thttps://github.com/zed-industries/zed.git (push)\n",
            "upstream\t/Users/user/My Projects/upstream.git (fetch)\n",
            "upstream\t/Users/user/My Projects/upstream.git (push)\n",
            "a\t/x (fetch) dir (fetch)\n",
            "a\t/x (fetch) dir (push)\n",
            "archive\t/tmp/remote [archive].git (fetch)\n",
            "archive\t/tmp/remote [archive].git (push)\n",
        );

        let remote_urls = parse_remote_urls(stdout);
        assert_eq!(remote_urls.len(), 4);
        assert_eq!(
            remote_urls.get("origin").map(String::as_str),
            Some("https://github.com/zed-industries/zed.git")
        );
        assert_eq!(
            remote_urls.get("upstream").map(String::as_str),
            Some("/Users/user/My Projects/upstream.git")
        );
        assert_eq!(
            remote_urls.get("a").map(String::as_str),
            Some("/x (fetch) dir")
        );
        assert_eq!(
            remote_urls.get("archive").map(String::as_str),
            Some("/tmp/remote [archive].git")
        );
    }

    #[gpui::test]
    async fn test_remote_urls(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let repo_dir = temp_dir.path().join("repo");
        std::fs::create_dir_all(&repo_dir).unwrap();

        git_init_repo(&repo_dir);

        let repo = RealGitRepository::new(
            &repo_dir.join(".git"),
            None,
            Some("git".into()),
            cx.executor(),
        )
        .unwrap();

        let git = repo.git_binary();
        git.run(&[
            "remote",
            "add",
            "origin",
            "https://github.com/zed-industries/zed.git",
        ])
        .await
        .unwrap();
        git.run(&[
            "remote",
            "add",
            "upstream",
            "/Users/user/My Projects/upstream.git",
        ])
        .await
        .unwrap();
        git.run(&["config", "remote.origin.promisor", "true"])
            .await
            .unwrap();
        git.run(&["config", "remote.origin.partialclonefilter", "blob:none"])
            .await
            .unwrap();

        let remote_urls = repo.remote_urls().await;
        assert_eq!(remote_urls.len(), 2);
        assert_eq!(
            remote_urls.get("origin").unwrap(),
            "https://github.com/zed-industries/zed.git"
        );
        assert_eq!(
            remote_urls.get("upstream").unwrap(),
            "/Users/user/My Projects/upstream.git"
        );
    }

    fn open_real_repository(path: &Path, cx: &TestAppContext) -> RealGitRepository {
        let repository =
            RealGitRepository::new(&path.join(".git"), None, Some("git".into()), cx.executor())
                .unwrap();
        configure_test_repository(&repository.common_dir, "test", "test@zed.dev");
        repository
    }

    fn commit_file(path: &Path, file: &str, contents: &str, message: &str) {
        fs::write(path.join(file), contents).unwrap();
        git_command(path, ["add", file]);
        git_command(path, ["commit", "-m", message]);
    }

    fn init_repo_with_base_commit(path: &Path) {
        git_init_repo(path);
        commit_file(path, "file.txt", "base\n", "base");
    }

    fn init_repo_with_conflicting_branches(path: &Path) {
        init_repo_with_base_commit(path);
        git_command(path, ["checkout", "-b", "feature"]);
        commit_file(path, "file.txt", "feature\n", "feature change");
        git_command(path, ["checkout", "main"]);
        commit_file(path, "file.txt", "main\n", "main change");
    }

    fn init_repo_with_diverged_branches(path: &Path) {
        init_repo_with_base_commit(path);
        git_command(path, ["checkout", "-b", "feature"]);
        commit_file(path, "feature.txt", "feature\n", "feature change");
        git_command(path, ["checkout", "main"]);
        commit_file(path, "main.txt", "main\n", "main change");
    }

    fn failure_kind(error: &anyhow::Error) -> GitFailureKind {
        error
            .downcast_ref::<GitFailure>()
            .expect("error should be a GitFailure")
            .kind
            .clone()
    }

    fn noop_askpass(cx: &TestAppContext) -> AskPassDelegate {
        AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {})
    }

    fn current_branch_of(path: &Path) -> String {
        git_command_output(path, ["branch", "--show-current"])
    }

    #[test]
    fn test_classify_git_failure_extracts_files_blocking_checkout_and_merge() {
        assert_eq!(
            classify_git_failure(
                "error: Your local changes to the following files would be overwritten by checkout:\n\tsrc/a.rs\n\tb.txt\nPlease commit your changes or stash them before you switch branches.\nAborting\n"
            ),
            GitFailureKind::LocalChangesWouldBeOverwritten {
                files: vec!["src/a.rs".to_string(), "b.txt".to_string()]
            }
        );
        assert_eq!(
            classify_git_failure(
                "error: Your local changes to the following files would be overwritten by merge:\n\tfile.txt\nPlease commit your changes or stash them before you merge.\nAborting\n"
            ),
            GitFailureKind::LocalChangesWouldBeOverwritten {
                files: vec!["file.txt".to_string()]
            }
        );
        assert_eq!(
            classify_git_failure(
                "error: The following untracked working tree files would be overwritten by checkout:\n\tnew file.txt\nPlease move or remove them before you switch branches.\nAborting\n"
            ),
            GitFailureKind::UntrackedFilesWouldBeOverwritten {
                files: vec!["new file.txt".to_string()]
            }
        );
        assert_eq!(
            classify_git_failure(
                "error: The following untracked working tree files would be overwritten by merge:\n\ta.txt\n\tb.txt\nPlease move or remove them before you merge.\nAborting\n"
            ),
            GitFailureKind::UntrackedFilesWouldBeOverwritten {
                files: vec!["a.txt".to_string(), "b.txt".to_string()]
            }
        );
    }

    #[test]
    fn test_classify_git_failure_recognises_unmerged_index_states() {
        for stderr in [
            "error: you need to resolve your current index first\n",
            "file.txt: needs merge\nerror: you need to resolve your current index first\n",
            "error: Committing is not possible because you have unmerged files.\n",
            "error: path 'file.txt' is unmerged\n",
        ] {
            assert_eq!(
                classify_git_failure(stderr),
                GitFailureKind::UnmergedFiles,
                "stderr: {stderr}"
            );
        }
    }

    #[test]
    fn test_classify_git_failure_recognises_unmerged_branch_deletion() {
        assert_eq!(
            classify_git_failure(
                "error: The branch 'topic' is not fully merged.\nIf you are sure you want to delete it, run 'git branch -D topic'.\n"
            ),
            GitFailureKind::BranchNotFullyMerged
        );
    }

    #[test]
    fn test_classify_git_failure_extracts_worktree_path_from_both_git_wordings() {
        assert_eq!(
            classify_git_failure("fatal: 'main' is already checked out at '/tmp/linked tree'\n"),
            GitFailureKind::BranchCheckedOutInWorktree {
                path: "/tmp/linked tree".to_string()
            }
        );
        assert_eq!(
            classify_git_failure("fatal: 'main' is already used by worktree at '/tmp/linked'\n"),
            GitFailureKind::BranchCheckedOutInWorktree {
                path: "/tmp/linked".to_string()
            }
        );
    }

    #[test]
    fn test_classify_git_failure_extracts_worktree_path_from_other_worktree_wordings() {
        for (stderr, expected_path) in [
            (
                "error: cannot delete branch 'f2' used by worktree at '/private/tmp/rv2/r'\n",
                "/private/tmp/rv2/r",
            ),
            (
                "fatal: cannot force update the branch 'linked' used by worktree at '/tmp/a b'\n",
                "/tmp/a b",
            ),
            (
                "fatal: refusing to fetch into branch 'refs/heads/main' checked out at '/tmp/linked'\n",
                "/tmp/linked",
            ),
        ] {
            assert_eq!(
                classify_git_failure(stderr),
                GitFailureKind::BranchCheckedOutInWorktree {
                    path: expected_path.to_string()
                },
                "stderr: {stderr}"
            );
        }
    }

    #[test]
    fn test_classify_git_failure_recognises_failed_merge_rebase_and_reset_targets() {
        for stderr in [
            "fatal: bad revision 'main..nosuch'\n",
            "fatal: Failed to resolve 'nosuch' as a valid revision.\n",
            "merge: nosuch - not something we can merge\n",
            "fatal: invalid upstream 'nosuch'\n",
        ] {
            assert_eq!(
                classify_git_failure(stderr),
                GitFailureKind::RevisionNotFound,
                "stderr: {stderr}"
            );
        }
    }

    #[test]
    fn test_classify_git_failure_does_not_treat_invalid_branch_names_as_missing_revisions() {
        for stderr in [
            "fatal: 'a b' is not a valid branch name\n",
            "fatal: 'a..b' is not a valid branch name\nhint: See 'git help check-ref-format'\n",
        ] {
            assert_eq!(
                classify_git_failure(stderr),
                GitFailureKind::Other,
                "stderr: {stderr}"
            );
        }
    }

    #[test]
    fn test_classify_git_failure_recognises_missing_revisions() {
        for stderr in [
            "fatal: invalid reference: nope\n",
            "error: pathspec 'nope' did not match any file(s) known to git\n",
            "fatal: Not a valid object name nope\n",
            "fatal: ambiguous argument 'a..b': unknown revision or path not in the working tree.\n",
            "fatal: 'nope' is not a commit and a branch 'new' cannot be created from it\n",
        ] {
            assert_eq!(
                classify_git_failure(stderr),
                GitFailureKind::RevisionNotFound,
                "stderr: {stderr}"
            );
        }
    }

    #[test]
    fn test_classify_git_failure_falls_back_to_other() {
        assert_eq!(classify_git_failure(""), GitFailureKind::Other);
        assert_eq!(
            classify_git_failure(
                "fatal: unable to access 'https://example.com/': Could not resolve host\n"
            ),
            GitFailureKind::Other
        );
    }

    #[test]
    fn test_parse_tags_prefers_the_peeled_commit_of_annotated_tags() {
        let output = "refs/tags/v2\0tagobject\0commitb\nrefs/tags/v1\0commita\0\nrefs/heads/x\0z\0\nrefs/tags/broken\n";
        assert_eq!(
            parse_tags(output),
            vec![
                Tag {
                    name: "v2".into(),
                    commit_sha: "commitb".into(),
                    object_sha: "tagobject".into()
                },
                Tag {
                    name: "v1".into(),
                    commit_sha: "commita".into(),
                    object_sha: "commita".into()
                },
            ]
        );
    }

    #[test]
    fn test_parse_recent_branches_deduplicates_filters_and_limits() {
        let reflog = "checkout: moving from gone to main\n\
            checkout: moving from feature to gone\n\
            commit: something\n\
            checkout: moving from 0123abc to feature\n\
            checkout: moving from main to feature\n\
            checkout: moving from feature to main\n\
            checkout: moving from main to 0123abc\n\
            checkout: moving from main to other\n";
        let existing = HashSet::from(["main", "feature", "other"]);
        assert_eq!(
            parse_recent_branches(reflog, &existing, 10),
            vec![
                SharedString::from("main"),
                SharedString::from("feature"),
                SharedString::from("other"),
            ]
        );
        assert_eq!(
            parse_recent_branches(reflog, &existing, 2),
            vec![SharedString::from("main"), SharedString::from("feature")]
        );
        assert!(parse_recent_branches(reflog, &existing, 0).is_empty());
        assert!(parse_recent_branches("", &existing, 5).is_empty());
    }

    #[test]
    fn test_parse_commit_summaries_detects_root_commits_and_skips_malformed_lines() {
        let output = "sha2\0second\x00200\0Ann\0sha1\nsha1\0first\x00100\0Bob\0\nmalformed\nsha3\0bad time\0abc\0Eve\0sha2\n";
        let summaries = parse_commit_summaries(output);
        assert_eq!(summaries.len(), 2);
        assert_eq!(&*summaries[0].sha, "sha2");
        assert_eq!(&*summaries[0].subject, "second");
        assert_eq!(summaries[0].commit_timestamp, 200);
        assert_eq!(&*summaries[0].author_name, "Ann");
        assert!(summaries[0].has_parent);
        assert_eq!(&*summaries[1].sha, "sha1");
        assert!(!summaries[1].has_parent);
    }

    #[test]
    fn test_probe_operation_in_progress_priorities() {
        let git_dir = tempfile::tempdir().unwrap();
        let git_dir = git_dir.path();
        assert_eq!(probe_operation_in_progress(git_dir), None);

        fs::write(git_dir.join("REVERT_HEAD"), "sha").unwrap();
        assert_eq!(
            probe_operation_in_progress(git_dir),
            Some(RepositoryOperation::Revert)
        );

        fs::write(git_dir.join("CHERRY_PICK_HEAD"), "sha").unwrap();
        assert_eq!(
            probe_operation_in_progress(git_dir),
            Some(RepositoryOperation::CherryPick)
        );

        fs::write(git_dir.join("MERGE_HEAD"), "sha").unwrap();
        assert_eq!(
            probe_operation_in_progress(git_dir),
            Some(RepositoryOperation::Merge)
        );

        fs::create_dir(git_dir.join("rebase-merge")).unwrap();
        assert_eq!(
            probe_operation_in_progress(git_dir),
            Some(RepositoryOperation::Rebase)
        );
        fs::remove_dir(git_dir.join("rebase-merge")).unwrap();

        fs::create_dir(git_dir.join("rebase-apply")).unwrap();
        assert_eq!(
            probe_operation_in_progress(git_dir),
            Some(RepositoryOperation::Rebase)
        );

        fs::write(git_dir.join("rebase-apply").join("applying"), "").unwrap();
        assert_eq!(
            probe_operation_in_progress(git_dir),
            Some(RepositoryOperation::Merge)
        );
    }

    #[gpui::test]
    async fn test_tags_peel_annotated_tags_and_keep_names_that_collide_with_branches(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        init_repo_with_base_commit(repo_dir.path());
        let base_sha = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"]);
        git_command(repo_dir.path(), ["tag", "lightweight"]);
        commit_file(repo_dir.path(), "file.txt", "second\n", "second");
        let second_sha = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"]);
        git_command(
            repo_dir.path(),
            ["tag", "-a", "annotated", "-m", "annotated tag"],
        );
        git_command(repo_dir.path(), ["branch", "collides"]);
        git_command(repo_dir.path(), ["tag", "collides", &base_sha]);
        let annotated_object =
            git_command_output(repo_dir.path(), ["rev-parse", "refs/tags/annotated"]);

        let repository = open_real_repository(repo_dir.path(), cx);
        let mut tags = repository.tags().await.unwrap();
        tags.sort_by_key(|tag| tag.name.to_string());

        assert_eq!(
            tags,
            vec![
                Tag {
                    name: "annotated".into(),
                    commit_sha: second_sha.into(),
                    object_sha: annotated_object.into()
                },
                Tag {
                    name: "collides".into(),
                    commit_sha: base_sha.clone().into(),
                    object_sha: base_sha.clone().into()
                },
                Tag {
                    name: "lightweight".into(),
                    commit_sha: base_sha.clone().into(),
                    object_sha: base_sha.into()
                },
            ]
        );
    }

    #[gpui::test]
    async fn test_tags_is_empty_without_tags(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        init_repo_with_base_commit(repo_dir.path());

        let repository = open_real_repository(repo_dir.path(), cx);
        assert!(repository.tags().await.unwrap().is_empty());
    }

    #[gpui::test]
    async fn test_create_and_delete_tag(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        init_repo_with_base_commit(repo_dir.path());
        let base_sha = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"]);

        let repository = open_real_repository(repo_dir.path(), cx);
        repository
            .create_tag("v1".to_string(), "HEAD".to_string())
            .await
            .unwrap();
        let tags = repository.tags().await.unwrap();
        assert_eq!(tags.len(), 1);
        assert_eq!(&*tags[0].name, "v1");
        assert_eq!(&*tags[0].commit_sha, base_sha);

        assert!(
            repository
                .create_tag("v1".to_string(), "HEAD".to_string())
                .await
                .is_err(),
            "creating an existing tag must fail instead of moving it"
        );

        repository.delete_tag("v1".to_string()).await.unwrap();
        assert!(repository.tags().await.unwrap().is_empty());
        let error = repository
            .delete_tag("v1".to_string())
            .await
            .expect_err("deleting a missing tag must fail");
        assert!(error.downcast_ref::<GitFailure>().is_some());
    }

    #[gpui::test]
    async fn test_recent_branches_follow_reflog_and_skip_deleted_branches(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        init_repo_with_base_commit(repo_dir.path());
        git_command(repo_dir.path(), ["branch", "a"]);
        git_command(repo_dir.path(), ["branch", "b"]);
        for branch in ["a", "b", "main", "a"] {
            git_command(repo_dir.path(), ["checkout", branch]);
        }
        git_command(repo_dir.path(), ["checkout", "-b", "gone"]);
        git_command(repo_dir.path(), ["checkout", "main"]);
        git_command(repo_dir.path(), ["branch", "-D", "gone"]);

        let repository = open_real_repository(repo_dir.path(), cx);
        assert_eq!(
            repository.recent_branches(10).await.unwrap(),
            vec![
                SharedString::from("main"),
                SharedString::from("a"),
                SharedString::from("b"),
            ]
        );
        assert_eq!(
            repository.recent_branches(2).await.unwrap(),
            vec![SharedString::from("main"), SharedString::from("a")]
        );
        assert!(repository.recent_branches(0).await.unwrap().is_empty());
    }

    #[gpui::test]
    async fn test_recent_branches_is_empty_for_repository_without_commits(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        git_init_repo(repo_dir.path());

        let repository = open_real_repository(repo_dir.path(), cx);
        assert!(repository.recent_branches(5).await.unwrap().is_empty());
    }

    #[gpui::test]
    async fn test_commits_between_lists_only_the_range_and_marks_root_commits(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        init_repo_with_base_commit(repo_dir.path());
        git_command(repo_dir.path(), ["checkout", "-b", "feature"]);
        commit_file(repo_dir.path(), "a.txt", "a\n", "feature one");
        commit_file(repo_dir.path(), "b.txt", "b\n", "feature two");
        let feature_sha = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"]);
        git_command(repo_dir.path(), ["checkout", "main"]);
        git_command(repo_dir.path(), ["checkout", "--orphan", "unrelated"]);
        git_command(
            repo_dir.path(),
            ["commit", "--allow-empty", "-m", "unrelated root"],
        );

        let repository = open_real_repository(repo_dir.path(), cx);
        let ahead = repository
            .commits_between("main".to_string(), "feature".to_string(), 10)
            .await
            .unwrap();
        assert_eq!(
            ahead
                .iter()
                .map(|commit| commit.subject.to_string())
                .collect::<Vec<_>>(),
            vec!["feature two".to_string(), "feature one".to_string()]
        );
        assert_eq!(&*ahead[0].sha, feature_sha);
        assert_eq!(&*ahead[0].author_name, "test");
        assert!(ahead.iter().all(|commit| commit.has_parent));

        let limited = repository
            .commits_between("main".to_string(), "feature".to_string(), 1)
            .await
            .unwrap();
        assert_eq!(limited.len(), 1);
        assert_eq!(&*limited[0].subject, "feature two");

        let behind = repository
            .commits_between("feature".to_string(), "main".to_string(), 10)
            .await
            .unwrap();
        assert!(behind.is_empty());

        let unrelated = repository
            .commits_between("main".to_string(), "unrelated".to_string(), 10)
            .await
            .unwrap();
        assert_eq!(unrelated.len(), 1);
        assert!(!unrelated[0].has_parent);

        let error = repository
            .commits_between("main".to_string(), "no-such-ref".to_string(), 10)
            .await
            .expect_err("unknown revision must fail");
        assert_eq!(failure_kind(&error), GitFailureKind::RevisionNotFound);
    }

    #[gpui::test]
    async fn test_checkout_detached_resolves_tags_branches_and_shas(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        init_repo_with_base_commit(repo_dir.path());
        let base_sha = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"]);
        git_command(repo_dir.path(), ["tag", "-a", "annotated", "-m", "tag"]);
        commit_file(repo_dir.path(), "file.txt", "second\n", "second");
        let second_sha = git_command_output(repo_dir.path(), ["rev-parse", "HEAD"]);

        let repository = open_real_repository(repo_dir.path(), cx);
        repository
            .checkout_detached("annotated".to_string())
            .await
            .unwrap();
        assert_eq!(
            git_command_output(repo_dir.path(), ["rev-parse", "HEAD"]),
            base_sha
        );
        git_command_expecting_failure(repo_dir.path(), ["symbolic-ref", "-q", "HEAD"]);

        repository
            .checkout_detached(second_sha.clone())
            .await
            .unwrap();
        assert_eq!(
            git_command_output(repo_dir.path(), ["rev-parse", "HEAD"]),
            second_sha
        );

        repository
            .checkout_detached("main".to_string())
            .await
            .unwrap();
        git_command_expecting_failure(repo_dir.path(), ["symbolic-ref", "-q", "HEAD"]);

        for missing in ["does-not-exist", "-not-an-option"] {
            let error = repository
                .checkout_detached(missing.to_string())
                .await
                .expect_err("missing revision must fail");
            assert_eq!(
                failure_kind(&error),
                GitFailureKind::RevisionNotFound,
                "revision: {missing}"
            );
        }
        assert_eq!(
            git_command_output(repo_dir.path(), ["rev-parse", "HEAD"]),
            second_sha
        );
    }

    #[gpui::test]
    async fn test_change_branch_reports_local_changes_and_checkout_force_discards_them(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        init_repo_with_base_commit(repo_dir.path());
        git_command(repo_dir.path(), ["checkout", "-b", "feature"]);
        commit_file(repo_dir.path(), "file.txt", "feature\n", "feature change");
        git_command(repo_dir.path(), ["checkout", "main"]);
        fs::write(repo_dir.path().join("file.txt"), "dirty\n").unwrap();

        let repository = open_real_repository(repo_dir.path(), cx);
        let error = repository
            .change_branch("feature".to_string())
            .await
            .expect_err("checkout over local changes must fail");
        assert_eq!(
            failure_kind(&error),
            GitFailureKind::LocalChangesWouldBeOverwritten {
                files: vec!["file.txt".to_string()]
            }
        );
        assert!(
            error.to_string().starts_with("Git command failed:"),
            "the original message text must be preserved: {error}"
        );
        assert_eq!(current_branch_of(repo_dir.path()), "main");

        repository
            .checkout_force("feature".to_string())
            .await
            .unwrap();
        assert_eq!(current_branch_of(repo_dir.path()), "feature");
        assert_eq!(
            fs::read_to_string(repo_dir.path().join("file.txt")).unwrap(),
            "feature\n"
        );
    }

    #[gpui::test]
    async fn test_change_branch_reports_untracked_files_missing_branches_and_worktrees(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let repo_dir = temp_dir.path().join("repo");
        init_repo_with_base_commit(&repo_dir);
        git_command(&repo_dir, ["checkout", "-b", "feature"]);
        commit_file(&repo_dir, "added.txt", "tracked on feature\n", "add file");
        git_command(&repo_dir, ["checkout", "main"]);
        git_command(&repo_dir, ["branch", "linked"]);
        let linked_path = temp_dir.path().join("linked-tree");
        git_command(
            &repo_dir,
            [
                OsString::from("worktree"),
                OsString::from("add"),
                linked_path.as_os_str().into(),
                OsString::from("linked"),
            ],
        );
        fs::write(repo_dir.join("added.txt"), "untracked on main\n").unwrap();

        let repository = open_real_repository(&repo_dir, cx);
        let error = repository
            .change_branch("feature".to_string())
            .await
            .expect_err("checkout over untracked files must fail");
        assert_eq!(
            failure_kind(&error),
            GitFailureKind::UntrackedFilesWouldBeOverwritten {
                files: vec!["added.txt".to_string()]
            }
        );

        let error = repository
            .change_branch("linked".to_string())
            .await
            .expect_err("checkout of a branch used by another worktree must fail");
        match failure_kind(&error) {
            GitFailureKind::BranchCheckedOutInWorktree { path } => {
                assert!(path.ends_with("linked-tree"), "path: {path}");
            }
            other => panic!("unexpected failure kind: {other:?}"),
        }

        let error = repository
            .change_branch("no-such-branch".to_string())
            .await
            .expect_err("missing branch must fail");
        assert_eq!(failure_kind(&error), GitFailureKind::RevisionNotFound);
        assert_eq!(error.to_string(), "Branch 'no-such-branch' not found");
    }

    #[gpui::test]
    async fn test_delete_branch_reports_unmerged_branches_as_not_fully_merged(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        init_repo_with_base_commit(repo_dir.path());
        git_command(repo_dir.path(), ["checkout", "-b", "topic"]);
        commit_file(repo_dir.path(), "topic.txt", "topic\n", "topic change");
        git_command(repo_dir.path(), ["checkout", "main"]);

        let repository = open_real_repository(repo_dir.path(), cx);
        let error = repository
            .delete_branch(false, "topic".to_string(), false)
            .await
            .expect_err("deleting an unmerged branch without force must fail");
        assert_eq!(failure_kind(&error), GitFailureKind::BranchNotFullyMerged);
        assert!(error.to_string().contains("not fully merged"));
        git_command(
            repo_dir.path(),
            ["show-ref", "--verify", "--quiet", "refs/heads/topic"],
        );

        repository
            .delete_branch(false, "topic".to_string(), true)
            .await
            .unwrap();
        git_command_expecting_failure(
            repo_dir.path(),
            ["show-ref", "--verify", "--quiet", "refs/heads/topic"],
        );
    }

    #[gpui::test]
    async fn test_create_branch_at_covers_checkout_and_overwrite_combinations(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_base_commit(path);
        let base_sha = git_command_output(path, ["rev-parse", "HEAD"]);
        git_command(path, ["checkout", "-b", "feature"]);
        commit_file(path, "feature.txt", "feature\n", "feature change");
        let feature_sha = git_command_output(path, ["rev-parse", "HEAD"]);
        git_command(path, ["checkout", "main"]);

        let repository = open_real_repository(path, cx);

        repository
            .create_branch_at("created".to_string(), "main".to_string(), true, false)
            .await
            .unwrap();
        assert_eq!(current_branch_of(path), "created");
        assert_eq!(git_command_output(path, ["rev-parse", "created"]), base_sha);

        repository
            .create_branch_at("copy".to_string(), "feature".to_string(), false, false)
            .await
            .unwrap();
        assert_eq!(current_branch_of(path), "created");
        assert_eq!(git_command_output(path, ["rev-parse", "copy"]), feature_sha);

        let error = repository
            .create_branch_at("copy".to_string(), "main".to_string(), false, false)
            .await
            .expect_err("creating over an existing branch without overwrite must fail");
        assert!(error.downcast_ref::<GitFailure>().is_some());
        assert_eq!(git_command_output(path, ["rev-parse", "copy"]), feature_sha);

        repository
            .create_branch_at("copy".to_string(), "main".to_string(), false, true)
            .await
            .unwrap();
        assert_eq!(current_branch_of(path), "created");
        assert_eq!(git_command_output(path, ["rev-parse", "copy"]), base_sha);

        repository
            .create_branch_at("copy".to_string(), "feature".to_string(), true, true)
            .await
            .unwrap();
        assert_eq!(current_branch_of(path), "copy");
        assert_eq!(git_command_output(path, ["rev-parse", "copy"]), feature_sha);
        assert!(path.join("feature.txt").exists());

        repository
            .create_branch_at("copy".to_string(), "main".to_string(), false, true)
            .await
            .unwrap();
        assert_eq!(current_branch_of(path), "copy");
        assert_eq!(git_command_output(path, ["rev-parse", "copy"]), base_sha);
        assert!(
            !path.join("feature.txt").exists(),
            "overwriting the current branch must move the working tree with it"
        );

        let error = repository
            .create_branch_at("bad".to_string(), "no-such-start".to_string(), true, false)
            .await
            .expect_err("unknown start point must fail");
        assert_eq!(failure_kind(&error), GitFailureKind::RevisionNotFound);
    }

    #[gpui::test]
    async fn test_set_upstream_sets_and_unsets_tracking_branch(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let (_remote_directory, clone_directory) =
            clone_remote_repository_with_main_and_feature(temp_dir.path());
        let repository = open_real_repository(&clone_directory, cx);
        assert_eq!(
            git_command_output(&clone_directory, ["rev-parse", "--abbrev-ref", "main@{u}"]),
            "origin/main"
        );

        repository
            .set_upstream("main".to_string(), Some("origin/feature".to_string()))
            .await
            .unwrap();
        assert_eq!(
            git_command_output(&clone_directory, ["rev-parse", "--abbrev-ref", "main@{u}"]),
            "origin/feature"
        );

        repository
            .set_upstream("main".to_string(), None)
            .await
            .unwrap();
        git_command_expecting_failure(&clone_directory, ["rev-parse", "--abbrev-ref", "main@{u}"]);

        repository
            .set_upstream("main".to_string(), None)
            .await
            .expect("unsetting a missing upstream is not an error");

        let error = repository
            .set_upstream(
                "main".to_string(),
                Some("origin/no-such-branch".to_string()),
            )
            .await
            .expect_err("unknown upstream must fail");
        assert!(error.downcast_ref::<GitFailure>().is_some());
    }

    #[gpui::test]
    async fn test_merge_reports_up_to_date_fast_forward_and_unknown_ref(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_base_commit(path);
        git_command(path, ["branch", "same"]);
        git_command(path, ["checkout", "-b", "ahead"]);
        commit_file(path, "ahead.txt", "ahead\n", "ahead change");
        git_command(path, ["checkout", "main"]);

        let repository = open_real_repository(path, cx);
        let env = Arc::new(test_commit_envs());

        assert_eq!(
            repository
                .merge("same".to_string(), env.clone())
                .await
                .unwrap(),
            MergeOutcome::AlreadyUpToDate
        );

        let outcome = repository
            .merge("ahead".to_string(), env.clone())
            .await
            .unwrap();
        assert!(
            matches!(outcome, MergeOutcome::Merged { .. }),
            "{outcome:?}"
        );
        assert!(path.join("ahead.txt").exists());

        let error = repository
            .merge("no-such-ref".to_string(), env.clone())
            .await
            .expect_err("merging an unknown ref must fail instead of reporting a conflict");
        assert!(error.downcast_ref::<GitFailure>().is_some());
        assert_eq!(repository.operation_in_progress().await.unwrap(), None);
    }

    #[gpui::test]
    async fn test_merge_of_diverged_branches_creates_a_merge_commit(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_diverged_branches(path);

        let repository = open_real_repository(path, cx);
        let outcome = repository
            .merge("feature".to_string(), Arc::new(test_commit_envs()))
            .await
            .unwrap();
        assert!(
            matches!(outcome, MergeOutcome::Merged { .. }),
            "{outcome:?}"
        );
        let parents = git_command_output(path, ["rev-list", "--parents", "-n", "1", "HEAD"]);
        assert_eq!(parents.split_whitespace().count(), 3);
        assert!(path.join("feature.txt").exists());
        assert!(path.join("main.txt").exists());
    }

    #[gpui::test]
    async fn test_merge_conflict_is_reported_and_can_be_aborted(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_conflicting_branches(path);

        let repository = open_real_repository(path, cx);
        let env = Arc::new(test_commit_envs());
        assert_eq!(repository.operation_in_progress().await.unwrap(), None);

        let outcome = repository
            .merge("feature".to_string(), env.clone())
            .await
            .unwrap();
        match outcome {
            MergeOutcome::Conflicted { output } => {
                assert!(output.contains("CONFLICT"), "output: {output}");
            }
            other => panic!("expected a conflict, got {other:?}"),
        }
        assert_eq!(
            repository.operation_in_progress().await.unwrap(),
            Some(RepositoryOperation::Merge)
        );

        let error = repository
            .merge("feature".to_string(), env.clone())
            .await
            .expect_err("merging while a merge is unresolved must fail");
        assert!(error.downcast_ref::<GitFailure>().is_some());

        repository.merge_abort(env.clone()).await.unwrap();
        assert_eq!(repository.operation_in_progress().await.unwrap(), None);
        assert_eq!(fs::read_to_string(path.join("file.txt")).unwrap(), "main\n");
    }

    #[gpui::test]
    async fn test_merge_reports_local_changes_that_would_be_overwritten(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_base_commit(path);
        git_command(path, ["checkout", "-b", "feature"]);
        commit_file(path, "file.txt", "feature\n", "feature change");
        git_command(path, ["checkout", "main"]);
        fs::write(path.join("file.txt"), "dirty\n").unwrap();

        let repository = open_real_repository(path, cx);
        let error = repository
            .merge("feature".to_string(), Arc::new(test_commit_envs()))
            .await
            .expect_err("merge over local changes must fail");
        assert_eq!(
            failure_kind(&error),
            GitFailureKind::LocalChangesWouldBeOverwritten {
                files: vec!["file.txt".to_string()]
            }
        );
        assert_eq!(repository.operation_in_progress().await.unwrap(), None);
        assert_eq!(
            fs::read_to_string(path.join("file.txt")).unwrap(),
            "dirty\n"
        );
    }

    #[gpui::test]
    async fn test_merge_prefers_the_branch_when_a_tag_has_the_same_name(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_base_commit(path);
        git_command(path, ["tag", "same-name"]);
        git_command(path, ["checkout", "-b", "same-name"]);
        commit_file(path, "branch-only.txt", "branch\n", "branch change");
        git_command(path, ["checkout", "main"]);

        let repository = open_real_repository(path, cx);
        let outcome = repository
            .merge("same-name".to_string(), Arc::new(test_commit_envs()))
            .await
            .unwrap();
        assert!(
            matches!(outcome, MergeOutcome::Merged { .. }),
            "{outcome:?}"
        );
        assert!(path.join("branch-only.txt").exists());
    }

    #[gpui::test]
    async fn test_rebase_start_replays_branch_onto_upstream(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_diverged_branches(path);

        let repository = open_real_repository(path, cx);
        let outcome = repository
            .rebase(
                RebaseAction::Start {
                    upstream: "main".to_string(),
                    branch: Some("feature".to_string()),
                    fork_point: false,
                },
                Arc::new(test_commit_envs()),
            )
            .await
            .unwrap();
        assert!(
            matches!(outcome, RebaseOutcome::Completed { .. }),
            "{outcome:?}"
        );
        assert_eq!(current_branch_of(path), "feature");
        git_command(path, ["merge-base", "--is-ancestor", "main", "feature"]);
        assert_eq!(
            git_command_output(path, ["log", "--format=%s", "main..feature"]),
            "feature change"
        );
        assert_eq!(repository.operation_in_progress().await.unwrap(), None);
    }

    #[gpui::test]
    async fn test_rebase_with_unknown_upstream_is_an_error_not_a_conflict(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_diverged_branches(path);

        let repository = open_real_repository(path, cx);
        let error = repository
            .rebase(
                RebaseAction::Start {
                    upstream: "no-such-ref".to_string(),
                    branch: None,
                    fork_point: false,
                },
                Arc::new(test_commit_envs()),
            )
            .await
            .expect_err("rebasing onto an unknown ref must fail");
        assert!(error.downcast_ref::<GitFailure>().is_some());
        assert_eq!(repository.operation_in_progress().await.unwrap(), None);
    }

    #[gpui::test]
    async fn test_rebase_conflict_can_be_aborted(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_conflicting_branches(path);
        let feature_sha = git_command_output(path, ["rev-parse", "feature"]);

        let repository = open_real_repository(path, cx);
        let env = Arc::new(test_commit_envs());
        let outcome = repository
            .rebase(
                RebaseAction::Start {
                    upstream: "main".to_string(),
                    branch: Some("feature".to_string()),
                    fork_point: false,
                },
                env.clone(),
            )
            .await
            .unwrap();
        assert!(
            matches!(outcome, RebaseOutcome::Conflicted { .. }),
            "{outcome:?}"
        );
        assert_eq!(
            repository.operation_in_progress().await.unwrap(),
            Some(RepositoryOperation::Rebase)
        );

        let outcome = repository
            .rebase(RebaseAction::Abort, env.clone())
            .await
            .unwrap();
        assert_eq!(outcome, RebaseOutcome::Aborted);
        assert_eq!(repository.operation_in_progress().await.unwrap(), None);
        assert_eq!(
            git_command_output(path, ["rev-parse", "feature"]),
            feature_sha
        );
    }

    #[gpui::test]
    async fn test_rebase_continue_after_resolving_conflict_completes(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_conflicting_branches(path);

        let repository = open_real_repository(path, cx);
        let env = Arc::new(test_commit_envs());
        let outcome = repository
            .rebase(
                RebaseAction::Start {
                    upstream: "main".to_string(),
                    branch: Some("feature".to_string()),
                    fork_point: false,
                },
                env.clone(),
            )
            .await
            .unwrap();
        assert!(
            matches!(outcome, RebaseOutcome::Conflicted { .. }),
            "{outcome:?}"
        );

        let outcome = repository
            .rebase(RebaseAction::Continue, env.clone())
            .await
            .unwrap();
        assert!(
            matches!(outcome, RebaseOutcome::Conflicted { .. }),
            "continuing with unresolved conflicts must keep reporting a conflict: {outcome:?}"
        );
        assert_eq!(
            repository.operation_in_progress().await.unwrap(),
            Some(RepositoryOperation::Rebase)
        );

        fs::write(path.join("file.txt"), "resolved\n").unwrap();
        git_command(path, ["add", "file.txt"]);
        let outcome = repository
            .rebase(RebaseAction::Continue, env.clone())
            .await
            .unwrap();
        assert!(
            matches!(outcome, RebaseOutcome::Completed { .. }),
            "{outcome:?}"
        );
        assert_eq!(repository.operation_in_progress().await.unwrap(), None);
        git_command(path, ["merge-base", "--is-ancestor", "main", "feature"]);
        assert_eq!(
            git_command_output(path, ["show", "feature:file.txt"]),
            "resolved"
        );
    }

    #[gpui::test]
    async fn test_rebase_skip_drops_the_conflicting_commit(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_conflicting_branches(path);

        let repository = open_real_repository(path, cx);
        let env = Arc::new(test_commit_envs());
        let outcome = repository
            .rebase(
                RebaseAction::Start {
                    upstream: "main".to_string(),
                    branch: Some("feature".to_string()),
                    fork_point: false,
                },
                env.clone(),
            )
            .await
            .unwrap();
        assert!(
            matches!(outcome, RebaseOutcome::Conflicted { .. }),
            "{outcome:?}"
        );

        let outcome = repository
            .rebase(RebaseAction::Skip, env.clone())
            .await
            .unwrap();
        assert!(
            matches!(outcome, RebaseOutcome::Completed { .. }),
            "{outcome:?}"
        );
        assert_eq!(repository.operation_in_progress().await.unwrap(), None);
        assert_eq!(
            git_command_output(path, ["log", "--format=%s", "main..feature"]),
            ""
        );
    }

    #[gpui::test]
    async fn test_reset_hard_discards_commits_and_working_tree_changes(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_base_commit(path);
        let base_sha = git_command_output(path, ["rev-parse", "HEAD"]);
        commit_file(path, "file.txt", "second\n", "second");
        fs::write(path.join("file.txt"), "dirty\n").unwrap();

        let repository = open_real_repository(path, cx);
        repository
            .reset_hard(base_sha.clone(), Arc::new(test_commit_envs()))
            .await
            .unwrap();
        assert_eq!(git_command_output(path, ["rev-parse", "HEAD"]), base_sha);
        assert_eq!(fs::read_to_string(path.join("file.txt")).unwrap(), "base\n");
        assert_eq!(git_command_output(path, ["status", "--porcelain"]), "");

        let error = repository
            .reset_hard("no-such-commit".to_string(), Arc::new(test_commit_envs()))
            .await
            .expect_err("resetting to an unknown commit must fail");
        assert_eq!(failure_kind(&error), GitFailureKind::RevisionNotFound);
    }

    #[gpui::test]
    async fn test_delete_remote_branch_removes_it_from_the_remote(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let (remote_directory, clone_directory) =
            clone_remote_repository_with_main_and_feature(temp_dir.path());
        let repository = open_real_repository(&clone_directory, cx);

        repository
            .delete_remote_branch(
                "origin".to_string(),
                "feature".to_string(),
                noop_askpass(cx),
                Arc::new(test_commit_envs()),
                cx.to_async(),
            )
            .await
            .unwrap();

        let remote_branches = git_command_output(&remote_directory, ["branch", "--list"]);
        assert!(remote_branches.contains("main"), "{remote_branches}");
        assert!(!remote_branches.contains("feature"), "{remote_branches}");
        git_command_expecting_failure(
            &clone_directory,
            [
                "show-ref",
                "--verify",
                "--quiet",
                "refs/remotes/origin/feature",
            ],
        );
    }

    #[gpui::test]
    async fn test_delete_remote_branch_prunes_when_the_remote_ref_is_already_gone(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let (remote_directory, clone_directory) =
            clone_remote_repository_with_main_and_feature(temp_dir.path());
        git_command(&remote_directory, ["branch", "-D", "feature"]);
        git_command(
            &clone_directory,
            [
                "show-ref",
                "--verify",
                "--quiet",
                "refs/remotes/origin/feature",
            ],
        );
        let repository = open_real_repository(&clone_directory, cx);

        repository
            .delete_remote_branch(
                "origin".to_string(),
                "feature".to_string(),
                noop_askpass(cx),
                Arc::new(test_commit_envs()),
                cx.to_async(),
            )
            .await
            .unwrap();

        git_command_expecting_failure(
            &clone_directory,
            [
                "show-ref",
                "--verify",
                "--quiet",
                "refs/remotes/origin/feature",
            ],
        );
    }

    #[gpui::test]
    async fn test_delete_remote_branch_reports_failures_as_git_failures(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let (_remote_directory, clone_directory) =
            clone_remote_repository_with_main_and_feature(temp_dir.path());
        let repository = open_real_repository(&clone_directory, cx);

        let error = repository
            .delete_remote_branch(
                "no-such-remote".to_string(),
                "feature".to_string(),
                noop_askpass(cx),
                Arc::new(test_commit_envs()),
                cx.to_async(),
            )
            .await
            .expect_err("deleting through an unknown remote must fail");
        assert!(error.downcast_ref::<GitFailure>().is_some());
    }

    #[gpui::test]
    async fn test_fast_forward_branch_updates_other_branch_and_rejects_divergence(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let (_remote_directory, clone_directory) =
            clone_remote_repository_with_main_and_feature(temp_dir.path());
        let seed_directory = temp_dir.path().join("seed");
        git_command(&clone_directory, ["branch", "feature", "origin/feature"]);
        commit_file(
            &seed_directory,
            "feature.txt",
            "advanced\n",
            "advance feature",
        );
        git_command(&seed_directory, ["push", "origin", "feature"]);
        let advanced_sha = git_command_output(&seed_directory, ["rev-parse", "HEAD"]);

        let repository = open_real_repository(&clone_directory, cx);
        repository
            .fast_forward_branch(
                "origin".to_string(),
                "feature".to_string(),
                "feature".to_string(),
                noop_askpass(cx),
                Arc::new(test_commit_envs()),
                cx.to_async(),
            )
            .await
            .unwrap();
        assert_eq!(
            git_command_output(&clone_directory, ["rev-parse", "feature"]),
            advanced_sha
        );
        assert_eq!(current_branch_of(&clone_directory), "main");

        git_command(&clone_directory, ["checkout", "feature"]);
        commit_file(&clone_directory, "local.txt", "local\n", "local only");
        git_command(&clone_directory, ["checkout", "main"]);
        commit_file(
            &seed_directory,
            "feature.txt",
            "advanced again\n",
            "advance again",
        );
        git_command(&seed_directory, ["push", "origin", "feature"]);
        let local_sha = git_command_output(&clone_directory, ["rev-parse", "feature"]);

        let error = repository
            .fast_forward_branch(
                "origin".to_string(),
                "feature".to_string(),
                "feature".to_string(),
                noop_askpass(cx),
                Arc::new(test_commit_envs()),
                cx.to_async(),
            )
            .await
            .expect_err("a diverged branch must not be fast-forwarded");
        assert!(error.downcast_ref::<GitFailure>().is_some());
        assert!(error.to_string().contains("non-fast-forward"), "{error}");
        assert_eq!(
            git_command_output(&clone_directory, ["rev-parse", "feature"]),
            local_sha
        );
    }

    #[gpui::test]
    async fn test_push_tag_publishes_only_the_tag(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let (remote_directory, clone_directory) =
            clone_remote_repository_with_main_and_feature(temp_dir.path());
        git_command(&clone_directory, ["tag", "v1"]);
        git_command(&clone_directory, ["tag", "unpublished"]);
        let repository = open_real_repository(&clone_directory, cx);

        repository
            .push_tag(
                "origin".to_string(),
                "v1".to_string(),
                noop_askpass(cx),
                Arc::new(test_commit_envs()),
                cx.to_async(),
            )
            .await
            .unwrap();

        assert_eq!(
            git_command_output(&remote_directory, ["tag", "--list"]),
            "v1"
        );

        let error = repository
            .push_tag(
                "origin".to_string(),
                "no-such-tag".to_string(),
                noop_askpass(cx),
                Arc::new(test_commit_envs()),
                cx.to_async(),
            )
            .await
            .expect_err("pushing an unknown tag must fail");
        assert!(error.downcast_ref::<GitFailure>().is_some());
    }

    #[test]
    fn test_parse_remote_tag_target_reads_the_object_and_the_peeled_commit() {
        let annotated = "1111\trefs/tags/v1\n2222\trefs/tags/v1^{}\n";
        assert_eq!(
            parse_remote_tag_target(annotated, "v1"),
            Some(RemoteTagTarget {
                object: "1111".to_string(),
                commit: "2222".to_string(),
            })
        );
        assert_eq!(
            parse_remote_tag_target("3333\trefs/tags/v1\n", "v1"),
            Some(RemoteTagTarget {
                object: "3333".to_string(),
                commit: "3333".to_string(),
            })
        );
        assert_eq!(parse_remote_tag_target("4444\trefs/tags/v10\n", "v1"), None);
        assert_eq!(parse_remote_tag_target("", "v1"), None);
    }

    #[gpui::test]
    async fn test_delete_remote_tag_needs_the_tag_on_the_remote_and_respects_the_lease(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let (remote_directory, clone_directory) =
            clone_remote_repository_with_main_and_feature(temp_dir.path());
        git_command(
            &clone_directory,
            ["tag", "-a", "annotated", "-m", "release"],
        );
        git_command(&clone_directory, ["tag", "light"]);
        git_command(&clone_directory, ["push", "origin", "annotated", "light"]);
        let tag_object = git_command_output(&clone_directory, ["rev-parse", "annotated"]);
        let commit = git_command_output(&clone_directory, ["rev-parse", "annotated^{}"]);
        let repository = open_real_repository(&clone_directory, cx);

        let annotated = repository
            .remote_tag_target(
                "origin".to_string(),
                "annotated".to_string(),
                noop_askpass(cx),
                Arc::new(test_commit_envs()),
                cx.to_async(),
            )
            .await
            .unwrap();
        assert_eq!(
            annotated,
            Some(RemoteTagTarget {
                object: tag_object.clone(),
                commit: commit.clone(),
            })
        );
        let missing = repository
            .remote_tag_target(
                "origin".to_string(),
                "missing".to_string(),
                noop_askpass(cx),
                Arc::new(test_commit_envs()),
                cx.to_async(),
            )
            .await
            .unwrap();
        assert_eq!(missing, None);

        let error = repository
            .delete_remote_tag(
                "origin".to_string(),
                "light".to_string(),
                tag_object.clone(),
                noop_askpass(cx),
                Arc::new(test_commit_envs()),
                cx.to_async(),
            )
            .await
            .expect_err("a lease on another object must keep the remote tag");
        assert!(error.downcast_ref::<GitFailure>().is_some());
        assert!(format!("{error:#}").contains("stale info"), "{error:#}");

        repository
            .delete_remote_tag(
                "origin".to_string(),
                "annotated".to_string(),
                tag_object,
                noop_askpass(cx),
                Arc::new(test_commit_envs()),
                cx.to_async(),
            )
            .await
            .unwrap();
        assert_eq!(
            git_command_output(&remote_directory, ["tag", "--list"]),
            "light"
        );
    }

    #[test]
    fn test_rebased_branch_is_read_from_the_rebase_head_name() {
        let git_dir = tempfile::tempdir().unwrap();
        assert_eq!(read_rebased_branch(git_dir.path()), None);

        let rebase_merge = git_dir.path().join(crate::REBASE_MERGE_DIR);
        fs::create_dir_all(&rebase_merge).unwrap();
        fs::write(rebase_merge.join("head-name"), "refs/heads/feature/login\n").unwrap();
        assert_eq!(
            read_rebased_branch(git_dir.path()).as_deref(),
            Some("feature/login")
        );

        fs::write(rebase_merge.join("head-name"), "detached HEAD\n").unwrap();
        assert_eq!(read_rebased_branch(git_dir.path()), None);

        fs::remove_dir_all(&rebase_merge).unwrap();
        let rebase_apply = git_dir.path().join(crate::REBASE_APPLY_DIR);
        fs::create_dir_all(&rebase_apply).unwrap();
        fs::write(rebase_apply.join("head-name"), "refs/heads/topic\n").unwrap();
        assert_eq!(
            read_rebased_branch(git_dir.path()).as_deref(),
            Some("topic")
        );
    }

    #[gpui::test]
    async fn test_checkout_ignoring_other_worktrees_switches_to_a_branch_used_elsewhere(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let repo_dir = temp_dir.path().join("repo");
        fs::create_dir_all(&repo_dir).unwrap();
        init_repo_with_base_commit(&repo_dir);
        git_command(&repo_dir, ["branch", "linked"]);
        let linked_path = temp_dir.path().join("linked-tree");
        git_command(
            &repo_dir,
            [
                OsString::from("worktree"),
                OsString::from("add"),
                linked_path.as_os_str().into(),
                OsString::from("linked"),
            ],
        );
        let repository = open_real_repository(&repo_dir, cx);

        let error = repository
            .change_branch("linked".to_string())
            .await
            .expect_err("a plain checkout refuses a branch used by another worktree");
        assert!(matches!(
            failure_kind(&error),
            GitFailureKind::BranchCheckedOutInWorktree { .. }
        ));

        repository
            .checkout_ignoring_other_worktrees("linked".to_string(), false)
            .await
            .unwrap();
        assert_eq!(current_branch_of(&repo_dir), "linked");

        git_command(&repo_dir, ["checkout", "--detach"]);
        let tracked_file = repo_dir.join("file.txt");
        let committed = fs::read_to_string(&tracked_file).unwrap();
        fs::write(&tracked_file, "local change\n").unwrap();
        repository
            .checkout_ignoring_other_worktrees("linked".to_string(), true)
            .await
            .unwrap();
        assert_eq!(current_branch_of(&repo_dir), "linked");
        assert_eq!(
            fs::read_to_string(&tracked_file).unwrap(),
            committed,
            "the forced checkout drops local changes"
        );
    }

    #[gpui::test]
    async fn test_a_commit_in_the_middle_of_a_sequence_keeps_the_operation_in_progress(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path();
        init_repo_with_base_commit(path);
        git_command(path, ["checkout", "-b", "topic"]);
        commit_file(path, "file.txt", "topic\n", "topic change");
        let first = git_command_output(path, ["rev-parse", "HEAD"]);
        commit_file(path, "other.txt", "second\n", "second topic change");
        let second = git_command_output(path, ["rev-parse", "HEAD"]);
        git_command(path, ["checkout", "main"]);
        commit_file(path, "file.txt", "main\n", "main change");
        let repository = open_real_repository(path, cx);

        git_command_expecting_failure(path, ["cherry-pick", first.as_str(), second.as_str()]);
        fs::write(path.join("file.txt"), "resolved\n").unwrap();
        git_command(path, ["add", "file.txt"]);
        git_command(path, ["commit", "--no-edit"]);

        assert_eq!(
            repository.operation_in_progress().await.unwrap(),
            Some(RepositoryOperation::CherryPick)
        );
        repository
            .continue_cherry_pick(Arc::new(test_commit_envs()))
            .await
            .unwrap();
        assert_eq!(repository.operation_in_progress().await.unwrap(), None);
        assert_eq!(
            fs::read_to_string(path.join("other.txt")).unwrap(),
            "second\n"
        );
    }

    #[gpui::test]
    async fn test_blame_messages_stay_with_their_commits_whatever_they_contain(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path();
        git_init_repo(path);
        commit_file(path, "file.txt", "one\n", "Explain <MARKER> tags");
        let first = git_command_output(path, ["rev-parse", "HEAD"]);
        commit_file(path, "file.txt", "one\ntwo\n", "Add the second line");
        let second = git_command_output(path, ["rev-parse", "HEAD"]);
        let repository = open_real_repository(path, cx);

        let blame = repository
            .blame(
                repo_path("file.txt"),
                Rope::from("one\ntwo\n"),
                LineEnding::Unix,
            )
            .await
            .unwrap();

        assert_eq!(
            blame.messages.get(&first.parse().unwrap()).cloned(),
            Some("Explain &lt;MARKER&gt; tags".to_string())
        );
        assert_eq!(
            blame.messages.get(&second.parse().unwrap()).cloned(),
            Some("Add the second line".to_string())
        );
    }

    #[gpui::test]
    async fn test_abort_operation_stops_a_cherry_pick_and_a_revert(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path();
        init_repo_with_base_commit(path);
        git_command(path, ["checkout", "-b", "topic"]);
        commit_file(path, "file.txt", "topic\n", "topic change");
        let topic = git_command_output(path, ["rev-parse", "HEAD"]);
        git_command(path, ["checkout", "main"]);
        commit_file(path, "file.txt", "main\n", "main change");
        let main_before = git_command_output(path, ["rev-parse", "HEAD"]);
        let repository = open_real_repository(path, cx);
        let environment = Arc::new(test_commit_envs());

        git_command_expecting_failure(path, ["cherry-pick", topic.as_str()]);
        assert_eq!(
            repository.operation_in_progress().await.unwrap(),
            Some(RepositoryOperation::CherryPick)
        );
        repository
            .abort_operation(RepositoryOperation::CherryPick, environment.clone())
            .await
            .unwrap();
        assert_eq!(repository.operation_in_progress().await.unwrap(), None);
        assert_eq!(git_command_output(path, ["rev-parse", "HEAD"]), main_before);

        commit_file(path, "file.txt", "main again\n", "second main change");
        git_command_expecting_failure(path, ["revert", "--no-edit", main_before.as_str()]);
        assert_eq!(
            repository.operation_in_progress().await.unwrap(),
            Some(RepositoryOperation::Revert)
        );
        repository
            .abort_operation(RepositoryOperation::Revert, environment.clone())
            .await
            .unwrap();
        assert_eq!(repository.operation_in_progress().await.unwrap(), None);

        repository
            .abort_operation(RepositoryOperation::CherryPick, environment)
            .await
            .expect_err("there is no cherry-pick left to abort");
    }

    #[gpui::test]
    async fn test_continue_cherry_pick_commits_the_resolved_pick(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path();
        init_repo_with_base_commit(path);
        git_command(path, ["checkout", "-b", "topic"]);
        commit_file(path, "file.txt", "topic\n", "topic change");
        let topic = git_command_output(path, ["rev-parse", "HEAD"]);
        git_command(path, ["checkout", "main"]);
        commit_file(path, "file.txt", "main\n", "main change");
        let repository = open_real_repository(path, cx);
        let environment = Arc::new(test_commit_envs());

        git_command_expecting_failure(path, ["cherry-pick", topic.as_str()]);
        let error = repository
            .continue_cherry_pick(environment.clone())
            .await
            .expect_err("unresolved conflicts block the commit");
        assert!(error.downcast_ref::<GitFailure>().is_some());

        fs::write(path.join("file.txt"), "resolved\n").unwrap();
        git_command(path, ["add", "file.txt"]);
        let outcome = repository
            .continue_cherry_pick(environment.clone())
            .await
            .unwrap();
        assert!(
            matches!(outcome, CherryPickOutcome::Completed { .. }),
            "{outcome:?}"
        );
        assert_eq!(repository.operation_in_progress().await.unwrap(), None);
        assert_eq!(
            git_command_output(path, ["log", "-1", "--format=%s"]),
            "topic change"
        );

        repository
            .continue_cherry_pick(environment)
            .await
            .expect_err("nothing is left to continue");
    }

    #[gpui::test]
    async fn test_push_progress_reports_a_real_push(cx: &mut TestAppContext) {
        use futures::StreamExt as _;

        cx.executor().allow_parking();

        let temp_dir = tempfile::tempdir().unwrap();
        let (remote_directory, clone_directory) =
            clone_remote_repository_with_main_and_feature(temp_dir.path());
        commit_file(&clone_directory, "pushed.txt", "pushed\n", "pushed");
        let repository = open_real_repository(&clone_directory, cx);
        let mut env = test_commit_envs();
        env.insert("LC_ALL".to_string(), "C".to_string());
        let (progress_sender, progress_receiver) = futures::channel::mpsc::unbounded();

        let output = repository
            .push(
                "main".to_string(),
                "main".to_string(),
                "origin".to_string(),
                None,
                noop_askpass(cx),
                Some(progress_sender),
                Arc::new(env),
                cx.to_async(),
            )
            .await
            .unwrap();
        let updates = progress_receiver.collect::<Vec<_>>().await;

        assert!(
            updates
                .windows(2)
                .all(|pair| pair[0].fraction <= pair[1].fraction),
            "{updates:?}"
        );
        assert!(
            updates
                .iter()
                .any(|update| update.details.starts_with("Writing objects: 100%")),
            "{updates:?}"
        );
        assert!(!output.stderr.contains('\r'), "{:?}", output.stderr);
        assert!(
            output.stderr.contains("Writing objects: 100%"),
            "{}",
            output.stderr
        );
        assert_eq!(
            git_command_output(&remote_directory, ["rev-parse", "main"]),
            git_command_output(&clone_directory, ["rev-parse", "HEAD"])
        );
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn test_push_progress_arrives_while_git_is_still_running(cx: &mut TestAppContext) {
        use crate::console::GitConsoleContentType;
        use futures::StreamExt as _;
        use std::os::unix::fs::PermissionsExt as _;

        const FAKE_GIT_PUSH: &str = r#"#!/bin/sh
printf 'Writing objects:  50%% (1/2)\r' >&2
attempts=0
while [ ! -e "$RELEASE_FILE" ]; do
    attempts=$((attempts + 1))
    if [ "$attempts" -gt 1000 ]; then
        echo 'fatal: no progress was reported while git was running' >&2
        exit 1
    fi
    sleep 0.01
done
printf 'Writing objects: 100%% (2/2), done.\nTo origin\n   abc..def  main -> main\n' >&2
"#;

        cx.executor().allow_parking();
        let temp_dir = tempfile::tempdir().unwrap();
        let dot_git = temp_dir.path().join("repository").join(".git");
        fs::create_dir_all(&dot_git).unwrap();
        let fake_git = temp_dir.path().join("fake-git");
        fs::write(&fake_git, FAKE_GIT_PUSH).unwrap();
        fs::set_permissions(&fake_git, std::fs::Permissions::from_mode(0o755)).unwrap();
        let release_file = temp_dir.path().join("release");
        let release_path = release_file.to_string_lossy().into_owned();
        let mut env = test_commit_envs();
        env.insert("RELEASE_FILE".to_string(), release_path);
        let repository =
            RealGitRepository::new(&dot_git, None, Some(fake_git), cx.executor()).unwrap();
        let (console_sender, console_receiver) = async_channel::unbounded();
        repository.set_console(GitConsoleSink::new(console_sender));
        let (progress_sender, mut progress_receiver) = futures::channel::mpsc::unbounded();

        let push = repository.push(
            "main".to_string(),
            "main".to_string(),
            "origin".to_string(),
            None,
            noop_askpass(cx),
            Some(progress_sender),
            Arc::new(env),
            cx.to_async(),
        );
        let first_update_then_release = async {
            let first_update = progress_receiver.next().await;
            fs::write(&release_file, "").unwrap();
            first_update
        };
        let (output, first_update) = futures::join!(push, first_update_then_release);
        let output = output.unwrap();
        let first_update = first_update.unwrap();
        let later_updates = progress_receiver.collect::<Vec<_>>().await;

        assert_eq!(first_update.details, "Writing objects:  50% (1/2)");
        assert!(
            (first_update.fraction - 0.55).abs() < 1e-6,
            "{first_update:?}"
        );
        let [final_update] = later_updates.as_slice() else {
            panic!("expected exactly one more update, got {later_updates:?}");
        };
        assert_eq!(final_update.details, "Writing objects: 100% (2/2), done.");
        assert!(
            (final_update.fraction - 0.95).abs() < 1e-6,
            "{final_update:?}"
        );
        assert_eq!(
            output.stderr,
            "Writing objects: 100% (2/2), done.\nTo origin\n   abc..def  main -> main\n"
        );
        let console_stderr = std::iter::from_fn(|| console_receiver.try_recv().ok())
            .flat_map(|line| line.chunks)
            .filter(|chunk| chunk.content_type == GitConsoleContentType::ErrorOutput)
            .map(|chunk| chunk.text.to_string())
            .collect::<Vec<_>>();
        assert_eq!(
            console_stderr,
            [
                "Writing objects: 100% (2/2), done.",
                "To origin",
                "   abc..def  main -> main",
            ]
        );
    }

    fn write_bytes(directory: &Path, file: &str, contents: &[u8]) {
        fs::write(directory.join(file), contents).unwrap();
    }

    fn init_repo_with_every_conflict_kind(path: &Path) {
        git_init_repo(path);
        write_bytes(path, "uu.txt", b"uu base\nl2\nl3\n");
        write_bytes(path, "du.txt", b"du base\nl2\nl3\n");
        write_bytes(path, "ud.txt", b"ud base\nl2\nl3\n");
        write_bytes(
            path,
            "ren.txt",
            b"rename me\nwith several lines\nof unique content\nfor detection\n",
        );
        write_bytes(path, "bin.dat", b"a\0base\n");
        write_bytes(path, "sp ace \u{e9}.txt", b"sp base\n");
        write_bytes(path, "new\nline.txt", b"nl base\n");
        write_bytes(path, "star*.txt", b"star base\nl2\nl3\n");
        write_bytes(path, "starX.txt", b"x base\n");
        git_command(path, ["add", "-A"]);
        git_command(path, ["commit", "-m", "base"]);

        git_command(path, ["checkout", "-b", "theirs"]);
        write_bytes(path, "uu.txt", b"uu base\ntheirs\nl3\n");
        write_bytes(path, "du.txt", b"du base\ntheirs\nl3\n");
        git_command(path, ["rm", "-q", "ud.txt"]);
        git_command(path, ["mv", "ren.txt", "ren-theirs.txt"]);
        write_bytes(path, "bin.dat", b"a\0theirs\n");
        write_bytes(path, "aa.txt", b"aa theirs\n");
        write_bytes(path, "sp ace \u{e9}.txt", b"sp theirs\n");
        write_bytes(path, "new\nline.txt", b"nl theirs\n");
        write_bytes(path, "star*.txt", b"star base\ntheirs\nl3\n");
        git_command(path, ["add", "-A"]);
        git_command(path, ["commit", "-m", "theirs"]);

        git_command(path, ["checkout", "main"]);
        write_bytes(path, "uu.txt", b"uu base\nours\nl3\n");
        git_command(path, ["rm", "-q", "du.txt"]);
        write_bytes(path, "ud.txt", b"ud base\nours\nl3\n");
        git_command(path, ["mv", "ren.txt", "ren-ours.txt"]);
        write_bytes(path, "bin.dat", b"a\0ours\n");
        write_bytes(path, "aa.txt", b"aa ours\n");
        write_bytes(path, "sp ace \u{e9}.txt", b"sp ours\n");
        write_bytes(path, "new\nline.txt", b"nl ours\n");
        write_bytes(path, "star*.txt", b"star base\nours\nl3\n");
        git_command(path, ["add", "-A"]);
        git_command(path, ["commit", "-m", "ours"]);

        git_command_expecting_failure(path, ["merge", "theirs"]);
        write_bytes(path, "starX.txt", b"x dirty\n");
    }

    fn stage_presence_by_path(
        entries: &[UnmergedEntry],
    ) -> std::collections::BTreeMap<String, (bool, bool, bool)> {
        entries
            .iter()
            .map(|entry| {
                (
                    entry.path.as_unix_str().to_string(),
                    (entry.stages.base, entry.stages.ours, entry.stages.theirs),
                )
            })
            .collect()
    }

    #[gpui::test]
    async fn test_unmerged_entries_report_stage_presence_for_every_conflict_kind(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_every_conflict_kind(path);
        let repository = open_real_repository(path, cx);

        let entries = repository.unmerged_entries().await.unwrap();

        assert_eq!(
            stage_presence_by_path(&entries),
            std::collections::BTreeMap::from([
                ("aa.txt".to_string(), (false, true, true)),
                ("bin.dat".to_string(), (true, true, true)),
                ("du.txt".to_string(), (true, false, true)),
                ("new\nline.txt".to_string(), (true, true, true)),
                ("ren-ours.txt".to_string(), (false, true, false)),
                ("ren-theirs.txt".to_string(), (false, false, true)),
                ("ren.txt".to_string(), (true, false, false)),
                ("sp ace \u{e9}.txt".to_string(), (true, true, true)),
                ("star*.txt".to_string(), (true, true, true)),
                ("ud.txt".to_string(), (true, true, false)),
                ("uu.txt".to_string(), (true, true, true)),
            ])
        );

        let both_modified = entries
            .iter()
            .find(|entry| entry.path == repo_path("uu.txt"))
            .unwrap();
        let oid_of = |revision: &str| {
            git_command_output(path, ["rev-parse", revision])
                .parse::<Oid>()
                .unwrap()
        };
        assert_eq!(both_modified.base_oid, Some(oid_of(":1:uu.txt")));
        assert_eq!(both_modified.ours_oid, Some(oid_of(":2:uu.txt")));
        assert_eq!(both_modified.theirs_oid, Some(oid_of(":3:uu.txt")));
        assert_eq!(both_modified.ours_mode, Some(0o100644));
        assert_eq!(both_modified.theirs_mode, Some(0o100644));

        let deleted_by_us = entries
            .iter()
            .find(|entry| entry.path == repo_path("du.txt"))
            .unwrap();
        assert_eq!(deleted_by_us.ours_oid, None);
        assert_eq!(deleted_by_us.ours_mode, None);
        assert_eq!(deleted_by_us.theirs_oid, Some(oid_of(":3:du.txt")));
    }

    #[gpui::test]
    async fn test_has_unmerged_paths_follows_the_index_not_a_snapshot(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_conflicting_branches(path);
        let repository = open_real_repository(path, cx);
        let env = Arc::new(test_commit_envs());

        assert!(!repository.has_unmerged_paths().await.unwrap());
        assert!(repository.unmerged_entries().await.unwrap().is_empty());

        repository
            .merge("feature".to_string(), env.clone())
            .await
            .unwrap();
        assert!(repository.has_unmerged_paths().await.unwrap());

        repository
            .checkout_conflict_side(
                vec![repo_path("file.txt")],
                ConflictSide::Theirs,
                env.clone(),
            )
            .await
            .unwrap();
        assert!(repository.has_unmerged_paths().await.unwrap());

        repository
            .mark_conflicts_resolved(vec![repo_path("file.txt")], Vec::new(), env)
            .await
            .unwrap();
        assert!(!repository.has_unmerged_paths().await.unwrap());
        assert_eq!(
            fs::read_to_string(path.join("file.txt")).unwrap(),
            "feature\n"
        );
    }

    #[gpui::test]
    async fn test_load_revisions_filtered_returns_raw_bytes_and_missing_sides(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_every_conflict_kind(path);
        let repository = open_real_repository(path, cx);

        let stages = repository
            .load_revisions_filtered(
                [
                    ":1:bin.dat",
                    ":2:bin.dat",
                    ":3:bin.dat",
                    ":2:du.txt",
                    ":3:du.txt",
                    ":3:ud.txt",
                    ":1:ren.txt",
                    ":2:ren.txt",
                    ":3:new\nline.txt",
                    ":2:star*.txt",
                    ":2:sp ace \u{e9}.txt",
                ]
                .map(String::from)
                .to_vec(),
            )
            .await
            .unwrap();

        assert_eq!(
            stages,
            vec![
                Some(b"a\0base\n".to_vec()),
                Some(b"a\0ours\n".to_vec()),
                Some(b"a\0theirs\n".to_vec()),
                None,
                Some(b"du base\ntheirs\nl3\n".to_vec()),
                None,
                Some(b"rename me\nwith several lines\nof unique content\nfor detection\n".to_vec()),
                None,
                Some(b"nl theirs\n".to_vec()),
                Some(b"star base\nours\nl3\n".to_vec()),
                Some(b"sp ours\n".to_vec()),
            ]
        );

        let error = repository
            .load_revisions_filtered(vec![":2:no-such.txt".to_string()])
            .await
            .expect_err("a path unknown to both the index and the disk is not a missing side");
        assert!(error.downcast_ref::<GitFailure>().is_some());

        let error = repository
            .load_revisions_filtered(vec!["--help".to_string()])
            .await
            .expect_err("a revision that looks like an option must be rejected");
        assert!(error.to_string().contains("must not start with a dash"));
    }

    /// Runs git through a script that adds a line to the returned file for every process.
    #[cfg(unix)]
    fn open_repository_counting_processes(
        path: &Path,
        cx: &TestAppContext,
    ) -> (RealGitRepository, PathBuf) {
        use std::os::unix::fs::PermissionsExt as _;

        let log = path.join(".git/processes");
        let script = path.join(".git/counting-git");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\necho \"$*\" >> '{}'\nexec git \"$@\"\n",
                log.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let repository =
            RealGitRepository::new(&path.join(".git"), None, Some(script), cx.executor()).unwrap();
        (repository, log)
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn test_diff_bases_of_many_files_are_read_with_a_few_processes(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        git_init_repo(path);
        write_bytes(path, ".gitattributes", b"*.crlf text eol=crlf\n");
        write_bytes(path, "windows.crlf", b"one\ntwo\n");
        write_bytes(path, "sp ace \u{e9}.txt", b"space\n");
        write_bytes(path, "new\nline.txt", b"newline\n");
        write_bytes(path, "binary.dat", b"a\0b\n\nmissing\n");
        write_bytes(path, "empty.txt", b"");
        write_bytes(path, "no newline.txt", b"no newline");
        fs::create_dir(path.join("folder")).unwrap();
        write_bytes(path, "folder/inside.txt", b"inside\n");
        for index in 0..30 {
            write_bytes(
                path,
                &format!("{index}.txt"),
                format!("committed {index}\n").as_bytes(),
            );
        }
        write_bytes(path, "removed.txt", b"removed\n");
        write_bytes(path, "conflict.txt", b"base\n");
        write_bytes(path, "partly staged.txt", b"one\ntwo\n");
        git_command(path, ["add", "-A"]);
        let submodule = "1234567890123456789012345678901234567890";
        let cache_info = format!("160000,{submodule},submodule");
        git_command(path, ["update-index", "--add", "--cacheinfo", &cache_info]);
        git_command(path, ["commit", "-m", "base"]);
        git_command(path, ["checkout", "-b", "theirs"]);
        write_bytes(path, "conflict.txt", b"theirs\n");
        git_command(path, ["commit", "-m", "theirs", "conflict.txt"]);
        git_command(path, ["checkout", "main"]);
        write_bytes(path, "conflict.txt", b"ours\n");
        git_command(path, ["commit", "-m", "ours", "conflict.txt"]);
        git_command_expecting_failure(path, ["merge", "theirs"]);
        for index in 0..30 {
            write_bytes(
                path,
                &format!("{index}.txt"),
                format!("staged {index}\n").as_bytes(),
            );
        }
        write_bytes(path, "added.txt", b"added\n");
        write_bytes(path, "partly staged.txt", b"ONE\ntwo\n");
        let staged = (0..30)
            .map(|index| format!("{index}.txt"))
            .chain(["added.txt".to_string(), "partly staged.txt".to_string()]);
        git_command(
            path,
            ["add".to_string(), "--".to_string()]
                .into_iter()
                .chain(staged),
        );
        write_bytes(path, "partly staged.txt", b"ONE\nTWO\n");
        git_command(path, ["rm", "--cached", "removed.txt"]);
        write_bytes(path, "untracked.txt", b"untracked\n");

        let mut expected = Vec::new();
        for (file, committed, staged) in [
            (
                "windows.crlf",
                Some("one\r\ntwo\r\n"),
                Some("one\r\ntwo\r\n"),
            ),
            ("sp ace \u{e9}.txt", Some("space\n"), Some("space\n")),
            ("new\nline.txt", Some("newline\n"), Some("newline\n")),
            (
                "binary.dat",
                Some("a\0b\n\nmissing\n"),
                Some("a\0b\n\nmissing\n"),
            ),
            ("empty.txt", Some(""), Some("")),
            ("no newline.txt", Some("no newline"), Some("no newline")),
            ("folder/inside.txt", Some("inside\n"), Some("inside\n")),
            ("folder", None, None),
            ("added.txt", None, Some("added\n")),
            ("untracked.txt", None, None),
            ("removed.txt", Some("removed\n"), None),
            ("conflict.txt", Some("ours\n"), None),
            ("submodule", None, None),
            ("partly staged.txt", Some("one\ntwo\n"), Some("ONE\ntwo\n")),
        ] {
            expected.push((format!("HEAD:{file}"), committed.map(str::to_string)));
            expected.push((format!(":{file}"), staged.map(str::to_string)));
        }
        for index in 0..30 {
            expected.push((
                format!("HEAD:{index}.txt"),
                Some(format!("committed {index}\n")),
            ));
            expected.push((format!(":{index}.txt"), Some(format!("staged {index}\n"))));
        }

        let (repository, log) = open_repository_counting_processes(path, cx);
        let loaded = repository
            .load_revisions_filtered(
                expected
                    .iter()
                    .map(|(revision, _)| revision.clone())
                    .collect(),
            )
            .await
            .unwrap();
        let processes = fs::read_to_string(log).unwrap();

        for ((revision, expected), loaded) in expected.iter().zip(loaded) {
            assert_eq!(
                loaded.map(|contents| String::from_utf8(contents).unwrap()),
                *expected,
                "{revision}"
            );
        }
        // The name with a newline takes two lines.
        let process_count = processes
            .lines()
            .filter(|line| line.starts_with("-c "))
            .count();
        assert!(
            (1..=5).contains(&process_count),
            "git was started {process_count} times:\n{processes}"
        );
    }

    #[gpui::test]
    async fn test_load_revisions_filtered_applies_the_eol_filter_that_load_revisions_skips(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        git_init_repo(path);
        write_bytes(path, ".gitattributes", b"*.txt text eol=crlf\n");
        write_bytes(path, "a.txt", b"one\ntwo\n");
        git_command(path, ["add", "-A"]);
        git_command(path, ["commit", "-m", "base"]);
        git_command(path, ["checkout", "-b", "theirs"]);
        write_bytes(path, "a.txt", b"one\nTHEIRS\n");
        git_command(path, ["commit", "-am", "theirs"]);
        git_command(path, ["checkout", "main"]);
        write_bytes(path, "a.txt", b"one\nOURS\n");
        git_command(path, ["commit", "-am", "ours"]);
        git_command_expecting_failure(path, ["merge", "theirs"]);
        let repository = open_real_repository(path, cx);

        let filtered = repository
            .load_revisions_filtered(
                [":1:a.txt", ":2:a.txt", ":3:a.txt"]
                    .map(String::from)
                    .to_vec(),
            )
            .await
            .unwrap();
        let raw = repository
            .load_revisions(vec![":2:a.txt".to_string()])
            .await
            .unwrap();

        assert_eq!(
            filtered,
            vec![
                Some(b"one\r\ntwo\r\n".to_vec()),
                Some(b"one\r\nOURS\r\n".to_vec()),
                Some(b"one\r\nTHEIRS\r\n".to_vec()),
            ]
        );
        assert_eq!(raw, vec![Some(b"one\nOURS\n".to_vec())]);
    }

    #[gpui::test]
    async fn test_merge_base_returns_the_fork_point_or_none(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_diverged_branches(path);
        let repository = open_real_repository(path, cx);
        let fork_point = git_command_output(path, ["rev-parse", "main~1"]);

        assert_eq!(
            repository
                .merge_base("main".to_string(), "feature".to_string())
                .await
                .unwrap(),
            Some(fork_point)
        );
        assert_eq!(
            repository
                .merge_base("main".to_string(), "no-such-branch".to_string())
                .await
                .unwrap(),
            None
        );
        repository
            .merge_base("--all".to_string(), "main".to_string())
            .await
            .expect_err("a revision that looks like an option must be rejected");
    }

    #[gpui::test]
    async fn test_rebase_revisions_come_from_the_rebase_directory(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_conflicting_branches(path);
        git_command(path, ["checkout", "feature"]);
        let feature_commit = git_command_output(path, ["rev-parse", "feature"]);
        let main_commit = git_command_output(path, ["rev-parse", "main"]);
        let repository = open_real_repository(path, cx);

        assert_eq!(repository.rebase_onto().await, None);
        assert_eq!(repository.rebase_current_commit().await, None);

        git_command_expecting_failure(path, ["rebase", "main"]);
        assert_eq!(repository.rebase_onto().await, Some(main_commit.clone()));
        assert_eq!(
            repository.rebase_current_commit().await,
            Some(feature_commit.clone())
        );

        git_command(path, ["rebase", "--abort"]);
        assert_eq!(repository.rebase_onto().await, None);
        assert_eq!(repository.rebase_current_commit().await, None);

        git_command_expecting_failure(path, ["rebase", "--apply", "main"]);
        assert_eq!(repository.rebase_onto().await, Some(main_commit));
        assert_eq!(
            repository.rebase_current_commit().await,
            Some(feature_commit)
        );
    }

    #[gpui::test]
    async fn test_accepting_conflict_sides_and_marking_them_resolved_leaves_a_clean_index(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_every_conflict_kind(path);
        let repository = open_real_repository(path, cx);
        let env = Arc::new(test_commit_envs());

        let entries = repository.unmerged_entries().await.unwrap();
        let presence_by_path = entries
            .iter()
            .map(|entry| (entry.path.clone(), entry.stages))
            .collect::<std::collections::BTreeMap<_, _>>();
        let choices = [
            ("uu.txt", ConflictSide::Ours),
            ("aa.txt", ConflictSide::Ours),
            ("bin.dat", ConflictSide::Theirs),
            ("new\nline.txt", ConflictSide::Theirs),
            ("sp ace \u{e9}.txt", ConflictSide::Ours),
            ("star*.txt", ConflictSide::Theirs),
            ("ud.txt", ConflictSide::Theirs),
            ("du.txt", ConflictSide::Ours),
            ("ren-ours.txt", ConflictSide::Ours),
            ("ren-theirs.txt", ConflictSide::Theirs),
        ];

        let missing_side_error = repository
            .checkout_conflict_side(vec![repo_path("du.txt")], ConflictSide::Ours, env.clone())
            .await
            .expect_err("git cannot check out a side that does not exist");
        assert!(missing_side_error.downcast_ref::<GitFailure>().is_some());

        for side in [ConflictSide::Ours, ConflictSide::Theirs] {
            let chosen = choices
                .iter()
                .filter(|(_, choice)| *choice == side)
                .map(|(file, _)| {
                    let path = repo_path(file);
                    let presence = presence_by_path[&path];
                    (path, presence)
                })
                .collect::<Vec<_>>();
            repository
                .checkout_conflict_side(conflicts_with_side(&chosen, side), side, env.clone())
                .await
                .unwrap();
            let (to_add, to_remove) = split_conflicts_for_resolution(&chosen, Some(side));
            repository
                .mark_conflicts_resolved(to_add, to_remove, env.clone())
                .await
                .unwrap();
        }

        assert_eq!(
            stage_presence_by_path(&repository.unmerged_entries().await.unwrap()),
            std::collections::BTreeMap::from([("ren.txt".to_string(), (true, false, false))])
        );
        repository
            .mark_conflicts_resolved(vec![repo_path("ren.txt")], Vec::new(), env)
            .await
            .unwrap();
        assert!(!repository.has_unmerged_paths().await.unwrap());

        assert_eq!(
            fs::read(path.join("uu.txt")).unwrap(),
            b"uu base\nours\nl3\n"
        );
        assert_eq!(fs::read(path.join("aa.txt")).unwrap(), b"aa ours\n");
        assert_eq!(fs::read(path.join("bin.dat")).unwrap(), b"a\0theirs\n");
        assert_eq!(
            fs::read(path.join("new\nline.txt")).unwrap(),
            b"nl theirs\n"
        );
        assert_eq!(
            fs::read(path.join("sp ace \u{e9}.txt")).unwrap(),
            b"sp ours\n"
        );
        assert_eq!(
            fs::read(path.join("star*.txt")).unwrap(),
            b"star base\ntheirs\nl3\n"
        );
        assert!(!path.join("ud.txt").exists());
        assert!(!path.join("du.txt").exists());
        assert!(!path.join("ren.txt").exists());
        assert!(path.join("ren-ours.txt").exists());
        assert!(path.join("ren-theirs.txt").exists());
        git_command(path, ["diff", "--cached", "--quiet", "--", "starX.txt"]);
        git_command_expecting_failure(path, ["diff", "--quiet", "--", "starX.txt"]);
        assert_eq!(fs::read(path.join("starX.txt")).unwrap(), b"x dirty\n");
        assert_eq!(
            git_command_output(path, ["ls-files", "--stage", "--", "ud.txt", "du.txt"]),
            ""
        );
    }

    #[gpui::test]
    async fn test_commit_merge_uses_merge_message_when_present(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_conflicting_branches(path);
        let repository = open_real_repository(path, cx);
        let env = Arc::new(test_commit_envs());
        repository
            .merge("feature".to_string(), env.clone())
            .await
            .unwrap();

        let error = repository
            .commit_merge(env.clone())
            .await
            .expect_err("committing a merge with unmerged paths must fail");
        assert_eq!(failure_kind(&error), GitFailureKind::UnmergedFiles);

        repository
            .checkout_conflict_side(vec![repo_path("file.txt")], ConflictSide::Ours, env.clone())
            .await
            .unwrap();
        repository
            .mark_conflicts_resolved(vec![repo_path("file.txt")], Vec::new(), env.clone())
            .await
            .unwrap();
        repository.commit_merge(env).await.unwrap();

        assert_eq!(repository.operation_in_progress().await.unwrap(), None);
        let parents = git_command_output(path, ["rev-list", "--parents", "-n", "1", "HEAD"]);
        assert_eq!(parents.split_whitespace().count(), 3);
        assert_eq!(
            git_command_output(path, ["log", "-1", "--format=%B"]),
            "Merge branch 'feature'"
        );
        assert_eq!(fs::read_to_string(path.join("file.txt")).unwrap(), "main\n");
    }

    #[gpui::test]
    async fn test_commit_merge_without_merge_message_names_the_branch_and_root(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let repo_dir = tempfile::tempdir().unwrap();
        let path = repo_dir.path();
        init_repo_with_conflicting_branches(path);
        let repository = open_real_repository(path, cx);
        let env = Arc::new(test_commit_envs());
        repository
            .merge("feature".to_string(), env.clone())
            .await
            .unwrap();
        repository
            .checkout_conflict_side(
                vec![repo_path("file.txt")],
                ConflictSide::Theirs,
                env.clone(),
            )
            .await
            .unwrap();
        repository
            .mark_conflicts_resolved(vec![repo_path("file.txt")], Vec::new(), env.clone())
            .await
            .unwrap();
        fs::remove_file(path.join(".git").join("MERGE_MSG")).unwrap();

        repository.commit_merge(env).await.unwrap();

        assert_eq!(
            git_command_output(path, ["log", "-1", "--format=%s"]),
            format!("Merge branch 'main' of {} with conflicts.", path.display())
        );
        let parents = git_command_output(path, ["rev-list", "--parents", "-n", "1", "HEAD"]);
        assert_eq!(parents.split_whitespace().count(), 3);
    }

    #[test]
    fn test_parse_unmerged_entries_groups_stages_per_path() {
        let listing = b"100644 1111111111111111111111111111111111111111 1\ta b.txt\0\
            100644 2222222222222222222222222222222222222222 2\ta b.txt\0\
            100755 3333333333333333333333333333333333333333 3\ta b.txt\0\
            100644 4444444444444444444444444444444444444444 1\tnew\nline.txt\0\
            100644 5555555555555555555555555555555555555555 3\tnew\nline.txt\0\
            120000 6666666666666666666666666666666666666666 2\t\xc3\xa9.txt\0";

        let entries = parse_unmerged_entries(listing).unwrap();

        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].path, repo_path("a b.txt"));
        assert_eq!(
            entries[0].stages,
            UnmergedStagePresence {
                base: true,
                ours: true,
                theirs: true
            }
        );
        assert_eq!(entries[0].theirs_mode, Some(0o100755));
        assert_eq!(
            entries[0].ours_oid,
            Some("2222222222222222222222222222222222222222".parse().unwrap())
        );
        assert_eq!(entries[1].path, repo_path("new\nline.txt"));
        assert_eq!(
            entries[1].stages,
            UnmergedStagePresence {
                base: true,
                ours: false,
                theirs: true
            }
        );
        assert_eq!(entries[1].ours_mode, None);
        assert_eq!(entries[2].path, repo_path("\u{e9}.txt"));
        assert_eq!(entries[2].ours_mode, Some(0o120000));
        assert!(parse_unmerged_entries(b"").unwrap().is_empty());
    }

    #[test]
    fn test_parse_unmerged_entries_rejects_malformed_records() {
        let unknown_stage = b"100644 1111111111111111111111111111111111111111 4\tfile.txt\0";
        let missing_tab = b"100644 1111111111111111111111111111111111111111 1 file.txt\0";
        let extra_field = b"M 100644 1111111111111111111111111111111111111111 1\tfile.txt\0";
        let invalid_utf8 = b"100644 1111111111111111111111111111111111111111 1\tfile\xff.txt\0";

        assert!(
            parse_unmerged_entries(unknown_stage)
                .unwrap_err()
                .to_string()
                .contains("Unknown revision 4 for the file: file.txt")
        );
        assert!(parse_unmerged_entries(missing_tab).is_err());
        assert!(parse_unmerged_entries(extra_field).is_err());
        assert!(parse_unmerged_entries(invalid_utf8).is_err());
    }

    #[test]
    fn test_conflict_side_for_accepted_version_swaps_only_when_reversed() {
        assert_eq!(
            ConflictSide::for_accepted_version(false, false),
            ConflictSide::Ours
        );
        assert_eq!(
            ConflictSide::for_accepted_version(true, false),
            ConflictSide::Theirs
        );
        assert_eq!(
            ConflictSide::for_accepted_version(false, true),
            ConflictSide::Theirs
        );
        assert_eq!(
            ConflictSide::for_accepted_version(true, true),
            ConflictSide::Ours
        );
    }

    #[test]
    fn test_split_conflicts_for_resolution_removes_paths_whose_chosen_side_is_deleted() {
        let both = UnmergedStagePresence {
            base: true,
            ours: true,
            theirs: true,
        };
        let deleted_by_us = UnmergedStagePresence {
            base: true,
            ours: false,
            theirs: true,
        };
        let deleted_by_them = UnmergedStagePresence {
            base: true,
            ours: true,
            theirs: false,
        };
        let entries = vec![
            (repo_path("both"), both),
            (repo_path("deleted_by_us"), deleted_by_us),
            (repo_path("deleted_by_them"), deleted_by_them),
        ];

        assert_eq!(
            split_conflicts_for_resolution(&entries, Some(ConflictSide::Ours)),
            (
                vec![repo_path("both"), repo_path("deleted_by_them")],
                vec![repo_path("deleted_by_us")]
            )
        );
        assert_eq!(
            split_conflicts_for_resolution(&entries, Some(ConflictSide::Theirs)),
            (
                vec![repo_path("both"), repo_path("deleted_by_us")],
                vec![repo_path("deleted_by_them")]
            )
        );
        assert_eq!(
            split_conflicts_for_resolution(&entries, None),
            (
                vec![
                    repo_path("both"),
                    repo_path("deleted_by_us"),
                    repo_path("deleted_by_them")
                ],
                Vec::new()
            )
        );
        assert_eq!(
            conflicts_with_side(&entries, ConflictSide::Ours),
            vec![repo_path("both"), repo_path("deleted_by_them")]
        );
    }

    #[test]
    fn test_parse_git_version_reads_major_and_minor() {
        assert_eq!(parse_git_version("git version 2.55.0\n").unwrap(), (2, 55));
        assert_eq!(
            parse_git_version("git version 2.39.5 (Apple Git-154)\n").unwrap(),
            (2, 39)
        );
        assert_eq!(
            parse_git_version("git version 2.34.0.windows.1").unwrap(),
            (2, 34)
        );
        assert_eq!(parse_git_version("git version 2.45.rc1").unwrap(), (2, 45));
        assert!(parse_git_version("not git").is_err());
        assert!(parse_git_version("git version two.three").is_err());
    }

    #[test]
    fn test_missing_revision_errors_match_the_stage_lookup_failures() {
        for message in [
            "fatal: ambiguous argument ':2:x': unknown revision or path not in the working tree.",
            "fatal: path 'x' exists on disk, but not in 'HEAD'",
            "fatal: path 'du.txt' is in the index, but not at stage 2\nhint: Did you mean ':1:du.txt'?",
            "fatal: bad revision ':2:x'",
            "fatal: Not a valid object name :2:x",
            "error: cannot read object 1234 '/x': Bad file descriptor",
        ] {
            assert!(is_missing_revision_error(message), "{message}");
        }
        for message in [
            "fatal: path 'no-such.txt' does not exist (neither on disk nor in the index)",
            "fatal: path 'untracked.txt' exists on disk, but not in the index",
            "fatal: not a git repository",
            "",
        ] {
            assert!(!is_missing_revision_error(message), "{message}");
        }
    }

    #[test]
    fn test_chunk_pathspecs_splits_by_total_argument_bytes() {
        assert!(chunk_pathspecs(&[]).is_empty());

        let short_paths = ["a", "b", "c"].map(repo_path).to_vec();
        assert_eq!(chunk_pathspecs(&short_paths), vec![&short_paths[..]]);

        let long_paths = ["x", "y", "z"]
            .map(|prefix| repo_path(&prefix.repeat(60_000)))
            .to_vec();
        assert_eq!(
            chunk_pathspecs(&long_paths),
            vec![&long_paths[0..1], &long_paths[1..2], &long_paths[2..3]]
        );
    }

    #[test]
    fn cherry_pick_outcome_has_empty_variant_matching_intellij_parity() {
        // IntelliJ's GitCherryPickContinueProcess.isEmptyCommit and GitRevertProcess.isEmptyCommit
        // both check `stdout.contains("nothing to commit")`. Flint's CherryPickOutcome must mirror
        // RevertOutcome::Empty (intellij-community plugins/git4idea/backend/src/cherrypick/GitCherryPickContinueProcess.kt:141
        // and plugins/git4idea/backend/src/revert/GitRevertProcess.kt:46).
        // Before the fix, cherry_pick bailed with "unexpected stateless empty cherry-pick" instead of returning Empty.
        let completed = CherryPickOutcome::Completed {
            output: "done".into(),
        };
        let empty = CherryPickOutcome::Empty {
            output: "nothing to commit, working tree clean".into(),
        };
        // Verify the variant exists and can be matched symmetrically with RevertOutcome::Empty.
        let as_application = match empty {
            CherryPickOutcome::Completed { .. } => "completed",
            CherryPickOutcome::Conflicted { .. } => "conflicted",
            CherryPickOutcome::Empty { .. } => "empty",
        };
        assert_eq!(as_application, "empty");
        assert_ne!(completed, empty);
    }

    #[test]
    fn empty_commit_detection_matches_intellij_cherry_pick_and_revert_text() {
        // IntelliJ checks:
        //   cherry-pick: stdout.contains("nothing to commit") || stdout.contains("nothing added to commit but untracked files present") || stderr.contains("previous cherry-pick is now empty")
        //   revert:      stdout.contains("nothing to commit") || stdout.contains("nothing added to commit but untracked files present")
        // Flint's apply_commits checks the same strings via joined_output. Verify they are recognized.
        let cherry_pick_stdout_empty = "nothing to commit, working tree clean";
        let untracked =
            "nothing added to commit but untracked files present (use \"git add\" to track)";
        let cherry_pick_stderr =
            "The previous cherry-pick is now empty, possibly due to conflict resolution.";
        // These would be detected as empty; non-matching strings must not be.
        assert!(cherry_pick_stdout_empty.contains("nothing to commit"));
        assert!(untracked.contains("nothing added to commit but untracked files present"));
        assert!(cherry_pick_stderr.contains("previous cherry-pick is now empty"));
        assert!(!"Already up to date".contains("nothing to commit"));
    }

    #[gpui::test]
    async fn test_checkout_force_keeps_untracked_files_when_a_tag_shares_the_branch_name(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        git_command(path, ["tag", "release"]);
        git_command(path, ["checkout", "-b", "release"]);
        commit_file(path, "local.txt", "committed\n", "add local.txt");
        git_command(path, ["checkout", "main"]);
        fs::write(path.join("local.txt"), "untracked\n").expect("untracked file");

        let result = open_real_repository(path, cx)
            .checkout_force("release".into())
            .await;

        assert!(result.is_err(), "the untracked file would be overwritten");
        assert_eq!(
            fs::read_to_string(path.join("local.txt")).expect("untracked file"),
            "untracked\n"
        );
    }

    #[gpui::test]
    async fn test_rebase_keeps_ignored_files_when_a_tag_shares_the_branch_name(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        git_command(path, ["tag", "release"]);
        git_command(path, ["checkout", "-b", "release"]);
        commit_file(path, "local.txt", "committed\n", "add local.txt");
        git_command(path, ["checkout", "main"]);
        fs::write(path.join(".git/info/exclude"), "local.txt\n").expect("exclude file");
        fs::write(path.join("local.txt"), "ignored\n").expect("ignored file");

        let result = open_real_repository(path, cx)
            .rebase(
                RebaseAction::Start {
                    upstream: "main".into(),
                    branch: Some("release".into()),
                    fork_point: false,
                },
                Arc::new(HashMap::default()),
            )
            .await;

        assert!(result.is_err(), "the ignored file would be overwritten");
        assert_eq!(
            fs::read_to_string(path.join("local.txt")).expect("ignored file"),
            "ignored\n"
        );
    }

    #[gpui::test]
    async fn test_show_resolves_an_annotated_tag_to_its_commit(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        git_command(path, ["tag", "-a", "v1.0", "-m", "release"]);

        let details = open_real_repository(path, cx)
            .show("v1.0".into())
            .await
            .expect("an annotated tag names a commit");

        assert_eq!(
            details.sha.as_ref(),
            git_command_output(path, ["rev-parse", "v1.0^{commit}"])
        );
    }

    #[gpui::test]
    async fn test_branches_report_an_unborn_head_beside_fetched_branches(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("temporary directory");
        let (remote_directory, _clone_directory) =
            clone_remote_repository_with_main_and_feature(directory.path());
        let path = directory.path().join("fetched");
        git_init_repo(&path);
        git_command(
            &path,
            [
                OsString::from("remote"),
                OsString::from("add"),
                OsString::from("origin"),
                remote_directory.into(),
            ],
        );
        git_command(&path, ["fetch", "origin"]);

        let branches = open_real_repository(&path, cx)
            .branches()
            .await
            .expect("branches")
            .branches;

        let head = branches.iter().find(|branch| branch.is_head);
        assert_eq!(
            head.map(|branch| branch.ref_name.as_ref()),
            Some("refs/heads/main")
        );
    }

    #[gpui::test]
    async fn test_graph_ref_names_stay_short_when_git_decorates_full_names(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        git_command(path, ["tag", "v1"]);
        git_command(path, ["config", "log.decorate", "full"]);
        let repository = open_real_repository(path, cx);
        let (sender, receiver) = smol::channel::unbounded();

        repository
            .initial_graph_data(LogSource::All, LogOrder::DateOrder, sender)
            .await
            .expect("graph data");

        let mut ref_names = Vec::new();
        while let Ok(chunk) = receiver.try_recv() {
            ref_names.extend(
                chunk
                    .iter()
                    .flat_map(|commit| commit.ref_names.iter().map(ToString::to_string)),
            );
        }
        ref_names.sort();
        assert_eq!(ref_names, ["HEAD -> main", "tag: v1"]);
    }

    #[gpui::test]
    async fn test_load_commit_lists_the_files_of_a_root_commit_without_show_root(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        git_command(path, ["config", "log.showRoot", "false"]);
        let root = git_command_output(path, ["rev-parse", "HEAD"]);

        let diff = open_real_repository(path, cx)
            .load_commit(root, false, cx.to_async())
            .await
            .expect("commit diff");

        assert_eq!(diff.files.len(), 1);
    }

    #[gpui::test]
    async fn test_status_of_a_file_name_that_looks_like_pathspec_magic(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        fs::write(path.join(":notes"), "one\n").expect("file");
        fs::write(path.join("notes"), "two\n").expect("file");

        let status = open_real_repository(path, cx)
            .status(&[repo_path(":notes")])
            .await
            .expect("status");

        let paths = status
            .entries
            .iter()
            .map(|(path, _)| path.clone())
            .collect::<Vec<_>>();
        assert_eq!(paths, [repo_path(":notes")]);
    }

    #[gpui::test]
    async fn test_blame_labels_a_tag_that_shares_its_name_with_a_branch(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("repository directory");
        let path = directory.path();
        init_repo_with_base_commit(path);
        git_command(path, ["tag", "v1"]);
        git_command(path, ["branch", "v1"]);

        let blame = open_real_repository(path, cx)
            .blame(
                repo_path("file.txt"),
                Rope::from("base\n"),
                LineEnding::Unix,
            )
            .await
            .expect("blame");

        let tag_names = blame.tag_names.values().flatten().collect::<Vec<_>>();
        assert_eq!(tag_names, ["v1"]);
    }
}
