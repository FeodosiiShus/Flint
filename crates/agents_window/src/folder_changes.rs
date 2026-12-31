pub(crate) mod branch;
mod following;
mod renamed;
#[cfg(test)]
mod renamed_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod tests;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context as _, Result};
use fs::{Fs, MTime};
use futures::StreamExt as _;
use git::{
    DOT_GIT,
    repository::{GitRepository, RepoPath, Worktree},
    status::{DiffStat, FileStatus},
};
use gpui::{
    App, AppContext as _, AsyncApp, Context, Entity, SharedString, Subscription, Task, WeakEntity,
};
use project::git_store::{Repository, RepositoryEvent, RepositorySnapshot, decode_git_text};
use util::{ResultExt as _, rel_path::RelPath};

pub(crate) use self::following::FollowedFolders;
use crate::{
    checkout_watch::git_dir_watch::GitDirWatch,
    thread::{ComputedDiff, DiffState, FileDiff, MAX_DIFF_BYTES, git_diff::too_large_note},
    worktree::FolderRepository,
};

const MAX_COMPARED_FILES: usize = 1000;
const MAX_COMPARED_BYTES: u64 = 64 * 1024 * 1024;
const FILE_WATCH_LATENCY: Duration = Duration::from_millis(200);
pub(crate) const WATCH_PAUSE: Duration = Duration::from_secs(1);
const MAX_WAITING_EVENTS: usize = 1024;
const NOT_TEXT_NOTE: &str = "Not a text file";
const REPOSITORY_NOTE: &str = "Another repository";
const TOO_MANY_NOTE: &str = "Too many changes to compare line by line";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Refresh {
    Files,
    Everything,
}

#[derive(Clone)]
pub(crate) struct FolderFile {
    pub(crate) diff: ComputedDiff,
    pub(crate) version: usize,
    source: FileSource,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct FileSource {
    status: FileStatus,
    stat: Option<DiffStat>,
    head: Option<SharedString>,
    on_disk: Option<(MTime, u64)>,
    renamed_from: Option<PathBuf>,
}

struct ScannedFile {
    path: PathBuf,
    repo_path: RepoPath,
    source: FileSource,
    is_symlink: bool,
    is_folder: bool,
    old_repo_path: Option<RepoPath>,
}

#[derive(Default)]
struct Scan {
    files: Vec<ScannedFile>,
    nested_folders: Vec<PathBuf>,
}

pub(crate) struct FolderChanges {
    repository: Entity<Repository>,
    backend: Arc<dyn GitRepository>,
    fs: Arc<dyn Fs>,
    real_work_directory: PathBuf,
    files: Vec<FolderFile>,
    branch_files: Vec<FolderFile>,
    branch_commits: usize,
    rename_cache: Arc<parking_lot::Mutex<renamed::RenameCache>>,
    nested_folders: Vec<PathBuf>,
    branch: Option<SharedString>,
    status_error: Option<SharedString>,
    scan_error: Option<SharedString>,
    is_read: bool,
    is_shown: bool,
    queued: Option<Refresh>,
    refresh: Option<Task<()>>,
    _file_watch: Task<()>,
    _git_watch: Task<()>,
    _subscription: Subscription,
}

impl FolderChanges {
    fn new(
        found: FolderRepository,
        real_work_directory: PathBuf,
        fs: Arc<dyn Fs>,
        cx: &mut Context<Self>,
    ) -> Self {
        let backend = found.repository;
        // Only a folder the user has trusted may run hooks or repo config here,
        // exactly as in the editor: ask the same store, by this folder's path.
        let is_trusted = project::trusted_worktrees::TrustedWorktrees::try_get_global(cx)
            .is_some_and(|trusted| trusted.read(cx).can_trust_path(&found.work_directory, cx));
        backend.set_trusted(is_trusted);
        let repository = cx.new(|cx| {
            Repository::for_folder(backend.clone(), found.work_directory.into(), fs.clone(), cx)
        });
        let subscription = cx.subscribe(&repository, |this, _, event, cx| {
            if let RepositoryEvent::ScanError(error) = event {
                this.status_error = error.clone().map(Into::into);
                cx.notify();
            }
        });
        let mut this = Self {
            repository,
            backend,
            fs,
            real_work_directory,
            files: Vec::new(),
            branch_files: Vec::new(),
            branch_commits: 0,
            rename_cache: Default::default(),
            nested_folders: Vec::new(),
            branch: None,
            status_error: None,
            scan_error: None,
            is_read: false,
            is_shown: false,
            queued: None,
            refresh: None,
            _file_watch: Task::ready(()),
            _git_watch: Task::ready(()),
            _subscription: subscription,
        };
        this._git_watch = this.watch_git_directory(cx);
        this.refresh(Refresh::Everything, cx);
        this
    }

    pub(crate) fn files(&self) -> &[FolderFile] {
        &self.files
    }

    pub(crate) fn branch_files(&self) -> &[FolderFile] {
        &self.branch_files
    }

    pub(crate) fn branch_commit_count(&self) -> usize {
        self.branch_commits
    }

    pub(crate) fn nested_folders(&self) -> &[PathBuf] {
        &self.nested_folders
    }

    pub(crate) fn real_work_directory(&self) -> &Path {
        &self.real_work_directory
    }

    pub(crate) fn git_directory(&self) -> PathBuf {
        self.backend.path()
    }

    pub(crate) fn error(&self) -> Option<&SharedString> {
        self.status_error.as_ref().or(self.scan_error.as_ref())
    }

    pub(crate) fn has_known_counts(&self) -> bool {
        self.is_read && self.error().is_none()
    }

    pub(crate) fn is_read(&self) -> bool {
        self.is_read
    }

    pub(crate) fn branch(&self) -> Option<&SharedString> {
        self.branch.as_ref()
    }

    /// Re-derives trust from the store, for a folder trusted or restricted
    /// after this scan began.
    pub(crate) fn refresh_trust(&self, cx: &mut App) {
        let is_trusted = project::trusted_worktrees::TrustedWorktrees::try_get_global(cx)
            .is_some_and(|trusted| {
                trusted
                    .read(cx)
                    .can_trust_path(&self.real_work_directory, cx)
            });
        self.backend.set_trusted(is_trusted);
    }

    pub(crate) fn repository(&self) -> &Entity<Repository> {
        &self.repository
    }

    pub(crate) fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        if self.is_shown == is_shown {
            return;
        }
        self.is_shown = is_shown;
        if is_shown {
            self._file_watch = self.watch_files(cx);
            self.refresh(Refresh::Files, cx);
        } else {
            self._file_watch = Task::ready(());
        }
    }

    pub(crate) fn refresh(&mut self, refresh: Refresh, cx: &mut Context<Self>) {
        let refresh = if self.error().is_some() {
            Refresh::Everything
        } else {
            refresh
        };
        self.queued = self.queued.max(Some(refresh));
        if self.refresh.is_some() {
            return;
        }
        self.refresh = Some(cx.spawn(async move |this, cx| {
            while let Ok(Some(refresh)) = this.update(cx, |this, _| this.queued.take()) {
                Self::read(&this, refresh, cx).await.log_err();
            }
            this.update(cx, |this, _| this.refresh = None).ok();
        }));
    }

    async fn read(this: &WeakEntity<Self>, refresh: Refresh, cx: &mut AsyncApp) -> Result<()> {
        let (repository, backend, fs, rename_cache) = this.read_with(cx, |this, _| {
            (
                this.repository.clone(),
                this.backend.clone(),
                this.fs.clone(),
                this.rename_cache.clone(),
            )
        })?;
        let scanned = repository.update(cx, |repository, cx| {
            match refresh {
                Refresh::Files => repository.refresh_files(cx),
                Refresh::Everything => repository.refresh_everything(cx),
            }
            repository.barrier()
        });
        scanned.await.context("the repository was closed")?;
        let snapshot = repository.read_with(cx, |repository, _| repository.snapshot());
        this.update(cx, |this, cx| this.show_branch(&snapshot, cx))?;
        let scan = cx
            .background_spawn({
                let fs = fs.clone();
                let backend = backend.clone();
                let snapshot = snapshot.clone();
                let rename_cache = rename_cache.clone();
                async move {
                    Scan::read(
                        &snapshot,
                        backend.as_ref(),
                        fs.as_ref(),
                        rename_cache.as_ref(),
                    )
                    .await
                }
            })
            .await;
        let waiting = this.update(cx, |this, cx| match scan {
            Ok(scan) => this.list(scan, cx),
            Err(error) => {
                this.show_scan_error(&error, cx);
                None
            }
        })?;
        let compared = match waiting {
            Some(waiting) => match compare(&repository, waiting, "HEAD", fs.clone(), cx).await {
                Ok(compared) => Some(compared),
                Err(error) => {
                    this.update(cx, |this, cx| this.show_scan_error(&error, cx))?;
                    return Ok(());
                }
            },
            None => None,
        };
        if let Some(compared) = compared {
            this.update(cx, |this, cx| this.show_texts(compared, cx))?;
        }
        let branch_scan = cx
            .background_spawn({
                let fs = fs.clone();
                async move {
                    branch::read(
                        &snapshot,
                        backend.as_ref(),
                        fs.as_ref(),
                        rename_cache.as_ref(),
                    )
                    .await
                }
            })
            .await;
        let branch_base = match &branch_scan.base {
            Some(base) => base.to_string(),
            None => String::new(),
        };
        let branch_waiting = this.update(cx, |this, cx| this.list_branch(branch_scan, cx))?;
        let branch_compared = match branch_waiting {
            Some(waiting) => match compare(&repository, waiting, &branch_base, fs, cx).await {
                Ok(compared) => Some(compared),
                Err(error) => {
                    log::warn!("comparing the branch changes: {error:#}");
                    None
                }
            },
            None => None,
        };
        if let Some(compared) = branch_compared {
            this.update(cx, |this, cx| this.show_branch_texts(compared, cx))?;
        }
        Ok(())
    }

    fn show_branch(&mut self, snapshot: &RepositorySnapshot, cx: &mut Context<Self>) {
        let branch = snapshot
            .branch
            .as_ref()
            .map(|branch| SharedString::from(branch.name().to_string()));
        if self.branch != branch {
            self.branch = branch;
            cx.notify();
        }
    }

    fn show_scan_error(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        log::warn!("listing the changed files: {error:#}");
        self.scan_error = Some(format!("{error:#}").into());
        cx.notify();
    }

    fn list(&mut self, scan: Scan, cx: &mut Context<Self>) -> Option<Vec<ScannedFile>> {
        let mut known = std::mem::take(&mut self.files)
            .into_iter()
            .map(|file| (file.diff.path().to_path_buf(), file))
            .collect::<HashMap<_, _>>();
        let known_count = known.len();
        let had_error = self.scan_error.take().is_some();
        let mut has_changed =
            had_error || !self.is_read || self.nested_folders != scan.nested_folders;
        let mut waiting = Vec::new();
        for scanned in scan.files {
            let previous = known.remove(&scanned.path);
            let is_as_before = previous
                .as_ref()
                .is_some_and(|previous| previous.source == scanned.source);
            let file = match previous {
                Some(previous) if is_as_before => previous,
                previous => {
                    has_changed = true;
                    FolderFile::listed(&scanned, previous.as_ref())
                }
            };
            if file.diff.state == DiffState::Pending {
                waiting.push(scanned);
            }
            self.files.push(file);
        }
        has_changed |= known_count > 0 && !known.is_empty();
        self.nested_folders = scan.nested_folders;
        self.is_read = true;
        if has_changed {
            cx.notify();
        }
        (self.is_shown && !waiting.is_empty()).then_some(waiting)
    }

    fn list_branch(
        &mut self,
        scan: branch::BranchScan,
        cx: &mut Context<Self>,
    ) -> Option<Vec<ScannedFile>> {
        let mut known = std::mem::take(&mut self.branch_files)
            .into_iter()
            .map(|file| (file.diff.path().to_path_buf(), file))
            .collect::<HashMap<_, _>>();
        let mut has_changed = self.branch_commits != scan.commits;
        self.branch_commits = scan.commits;
        let mut waiting = Vec::new();
        for scanned in scan.files {
            let previous = known.remove(&scanned.path);
            let is_as_before = previous
                .as_ref()
                .is_some_and(|previous| previous.source == scanned.source);
            let file = match previous {
                Some(previous) if is_as_before => previous,
                previous => {
                    has_changed = true;
                    FolderFile::listed(&scanned, previous.as_ref())
                }
            };
            if file.diff.state == DiffState::Pending {
                waiting.push(scanned);
            }
            self.branch_files.push(file);
        }
        has_changed |= !known.is_empty();
        if has_changed {
            cx.notify();
        }
        (self.is_shown && !waiting.is_empty()).then_some(waiting)
    }

    fn show_texts(&mut self, compared: HashMap<PathBuf, ComputedDiff>, cx: &mut Context<Self>) {
        apply_texts(&mut self.files, compared);
        cx.notify();
    }

    fn show_branch_texts(
        &mut self,
        compared: HashMap<PathBuf, ComputedDiff>,
        cx: &mut Context<Self>,
    ) {
        apply_texts(&mut self.branch_files, compared);
        cx.notify();
    }

    fn watch_git_directory(&self, cx: &mut Context<Self>) -> Task<()> {
        let backend = self.backend.clone();
        let fs = self.fs.clone();
        cx.spawn(async move |this, cx| {
            let mut watch = GitDirWatch::open(fs, backend.as_ref()).await;
            while let Some(changes) = watch.next().await {
                if !changes.checkout {
                    continue;
                }
                if this
                    .update(cx, |this, cx| this.refresh(Refresh::Everything, cx))
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(WATCH_PAUSE).await;
            }
        })
    }

    fn watch_files(&self, cx: &mut Context<Self>) -> Task<()> {
        let fs = self.fs.clone();
        let backend = self.backend.clone();
        let folder = self.real_work_directory.clone();
        cx.spawn(async move |this, cx| {
            let (events, _watcher) = fs.watch(&folder, FILE_WATCH_LATENCY).await;
            let mut events = events.ready_chunks(MAX_WAITING_EVENTS);
            let mut ignored = ignored_folders(backend.as_ref()).await;
            while let Some(events) = events.next().await {
                let is_listed = events
                    .iter()
                    .flatten()
                    .filter_map(|event| event.path.strip_prefix(&folder).ok())
                    .filter(|path| !path.starts_with(DOT_GIT))
                    .any(|path| !path.ancestors().any(|folder| ignored.contains(folder)));
                if !is_listed {
                    continue;
                }
                if this
                    .update(cx, |this, cx| this.refresh(Refresh::Files, cx))
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(WATCH_PAUSE).await;
                ignored = ignored_folders(backend.as_ref()).await;
            }
        })
    }
}

impl FolderFile {
    fn listed(scanned: &ScannedFile, previous: Option<&Self>) -> Self {
        let is_new = scanned.source.status.is_created() && scanned.source.renamed_from.is_none();
        let path = scanned.path.clone();
        let stat = if scanned.source.renamed_from.is_some() {
            DiffStat::default()
        } else {
            scanned.source.stat.unwrap_or_default()
        };
        let mut diff = if scanned.is_folder {
            ComputedDiff::with_note(path, is_new, stat, REPOSITORY_NOTE.to_string())
        } else {
            ComputedDiff::waiting_for_texts(
                path,
                is_new,
                stat,
                previous.map(|previous| &previous.diff),
            )
        };
        diff.renamed_from = scanned.source.renamed_from.clone();
        let version = match previous {
            Some(previous) if previous.source.on_disk == scanned.source.on_disk => previous.version,
            Some(previous) => previous.version + 1,
            None => 1,
        };
        Self {
            diff,
            version,
            source: scanned.source.clone(),
        }
    }
}

impl Scan {
    async fn read(
        snapshot: &RepositorySnapshot,
        backend: &dyn GitRepository,
        fs: &dyn Fs,
        rename_cache: &parking_lot::Mutex<renamed::RenameCache>,
    ) -> Result<Self> {
        if !fs.is_dir(&snapshot.work_directory_abs_path).await {
            return Ok(Self::default());
        }
        let head = snapshot
            .head_commit
            .as_ref()
            .map(|commit| commit.sha.clone());
        let mut scan = Self::default();
        for entry in snapshot.status() {
            let path = snapshot.repo_path_to_abs_path(&entry.repo_path);
            let metadata = fs.metadata(&path).await.log_err().flatten();
            let is_folder =
                metadata.is_some_and(|metadata| metadata.is_dir && !metadata.is_symlink);
            if is_folder {
                scan.nested_folders.push(path.clone());
            }
            scan.files.push(ScannedFile {
                path,
                repo_path: entry.repo_path,
                source: FileSource {
                    status: entry.status,
                    stat: entry.diff_stat,
                    head: head.clone(),
                    on_disk: metadata.map(|metadata| (metadata.mtime, metadata.len)),
                    renamed_from: None,
                },
                is_symlink: metadata.is_some_and(|metadata| metadata.is_symlink),
                is_folder,
                old_repo_path: None,
            });
        }
        renamed::pair_renamed_files(&mut scan.files, "HEAD", backend, fs, rename_cache).await;
        let whole_repository = RepoPath::from_rel_path(RelPath::empty());
        for repository in backend.untracked_repositories(&[whole_repository]).await? {
            scan.nested_folders
                .push(snapshot.repo_path_to_abs_path(&repository));
        }
        if !scan.nested_folders.is_empty() {
            let worktrees = backend.worktrees().await?;
            scan.forget_worktrees_of_other_sessions(&worktrees, fs)
                .await;
        }
        Ok(scan)
    }

    async fn forget_worktrees_of_other_sessions(&mut self, worktrees: &[Worktree], fs: &dyn Fs) {
        let worktrees = worktrees
            .iter()
            .map(|worktree| worktree.path.as_path())
            .collect::<HashSet<_>>();
        let mut nested_folders = Vec::<PathBuf>::with_capacity(self.nested_folders.len());
        for folder in std::mem::take(&mut self.nested_folders) {
            let Some(real_folder) = fs.canonicalize(&folder).await.log_err() else {
                continue;
            };
            if !worktrees.contains(real_folder.as_path()) && !nested_folders.contains(&folder) {
                nested_folders.push(folder);
            }
        }
        self.nested_folders = nested_folders;
    }
}

fn apply_texts(files: &mut [FolderFile], mut compared: HashMap<PathBuf, ComputedDiff>) {
    for file in files {
        let Some(diff) = compared.remove(file.diff.path()) else {
            continue;
        };
        let has_same_texts = *file.diff.file == *diff.file;
        if has_same_texts && file.diff.lines == diff.lines {
            file.diff.state = diff.state;
            file.diff.place = diff.place;
        } else {
            file.diff = diff;
        }
    }
}

async fn compare(
    repository: &Entity<Repository>,
    files: Vec<ScannedFile>,
    revision: &str,
    fs: Arc<dyn Fs>,
    cx: &mut AsyncApp,
) -> Result<HashMap<PathBuf, ComputedDiff>> {
    let mut bytes_left = MAX_COMPARED_BYTES;
    let mut compared = HashMap::new();
    let mut readable = Vec::new();
    for file in files {
        let size = file.source.on_disk.map_or(0, |(_, size)| size);
        if readable.len() < MAX_COMPARED_FILES && size <= bytes_left {
            bytes_left -= size;
            readable.push(file);
        } else {
            let diff = file.with_note(TOO_MANY_NOTE);
            compared.insert(file.path, diff);
        }
    }
    let revisions = readable
        .iter()
        .filter_map(|file| {
            file.committed_repo_path()
                .map(|path| format!("{revision}:{}", path.as_unix_str()))
        })
        .collect::<Vec<_>>();
    let committed = if revisions.is_empty() {
        Vec::new()
    } else {
        repository
            .update(cx, |repository, cx| {
                repository.load_revision_contents(revisions, cx)
            })
            .await?
    };
    cx.background_spawn(async move {
        let mut committed = committed.into_iter();
        for file in readable {
            let old_bytes = match file.committed_repo_path() {
                Some(_) => Some(committed.next().flatten().unwrap_or_default()),
                None => None,
            };
            let diff = file.compare(old_bytes, fs.as_ref()).await;
            compared.insert(file.path, diff);
        }
        Ok(compared)
    })
    .await
}

impl ScannedFile {
    fn committed_repo_path(&self) -> Option<&RepoPath> {
        match &self.old_repo_path {
            Some(path) => Some(path),
            None if !self.source.status.is_created() => Some(&self.repo_path),
            None => None,
        }
    }

    fn is_new(&self) -> bool {
        self.source.status.is_created() && self.source.renamed_from.is_none()
    }

    fn with_note(&self, note: &str) -> ComputedDiff {
        let stat = if self.source.renamed_from.is_some() {
            DiffStat::default()
        } else {
            self.source.stat.unwrap_or_default()
        };
        let mut diff =
            ComputedDiff::with_note(self.path.clone(), self.is_new(), stat, note.to_string());
        diff.renamed_from = self.source.renamed_from.clone();
        diff
    }

    async fn compare(&self, old_bytes: Option<Vec<u8>>, fs: &dyn Fs) -> ComputedDiff {
        let old_size = old_bytes.as_ref().map_or(0, Vec::len);
        let new_size = self.source.on_disk.map_or(0, |(_, size)| size as usize);
        if old_size + new_size > MAX_DIFF_BYTES {
            return self.with_note(&too_large_note(old_size + new_size));
        }
        match self.texts(old_bytes, fs).await {
            Ok(texts) => {
                let stat = if self.source.renamed_from.is_some() {
                    None
                } else {
                    self.source.stat
                };
                let mut diff = ComputedDiff::with_texts(texts, stat);
                diff.renamed_from = self.source.renamed_from.clone();
                diff
            }
            Err(error) => {
                log::debug!("comparing {}: {error:#}", self.path.display());
                self.with_note(NOT_TEXT_NOTE)
            }
        }
    }

    async fn texts(&self, old_bytes: Option<Vec<u8>>, fs: &dyn Fs) -> Result<FileDiff> {
        let new_text = match self.source.on_disk {
            None => String::new(),
            Some(_) if self.is_symlink => fs
                .read_link(&self.path)
                .await?
                .to_string_lossy()
                .into_owned(),
            Some(_) => decode_git_text(fs.load_bytes(&self.path).await?)?,
        };
        Ok(FileDiff {
            path: self.path.clone(),
            old_text: old_bytes.map(decode_git_text).transpose()?,
            new_text,
        })
    }
}

async fn ignored_folders(backend: &dyn GitRepository) -> HashSet<PathBuf> {
    backend
        .ignored_folders()
        .await
        .log_err()
        .unwrap_or_default()
        .into_iter()
        .map(|path| path.as_std_path().to_path_buf())
        .collect()
}
