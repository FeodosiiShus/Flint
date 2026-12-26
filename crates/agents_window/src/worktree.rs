#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1633 lines")
)]
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use anyhow::{Context as _, Result, anyhow};
use askpass::AskPassDelegate;
use fs::Fs;
use futures::StreamExt as _;
use git::repository::{Branch, FetchOptions, GitRepository, Remote, RepoPath};
use git_ui_core::worktree_dialog::{
    NewWorktreeRequest, RepositoryRefs, WorktreeBranch, WorktreeFormBackend, WorktreeFormRepository,
};
use git_ui_core::worktree_service::RemoteBranchName;
use gpui::{App, AppContext as _, AsyncApp, Task};
use util::{ResultExt as _, paths::PathStyle, rel_path::RelPath};

use crate::thread::MAX_DIFF_BYTES;

/// Where an agent session runs: the folder itself, a fresh worktree from the
/// New Worktree form, or a worktree that already exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckoutChoice {
    Local,
    NewWorktree(NewWorktreeRequest),
    ExistingWorktree { path: PathBuf },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeEntry {
    pub path: PathBuf,
    pub branch: Option<String>,
    pub is_main: bool,
}

pub struct FolderRepository {
    pub repository: Arc<dyn GitRepository>,
    /// The folder's path inside its repository, kept when the session moves
    /// into another worktree so the agent starts in the same subproject.
    pub relative_folder: PathBuf,
    pub work_directory: PathBuf,
}

/// Finds the repository that contains `folder`, using the user's own git
/// like the rest of Flint does.
pub async fn repository_for_folder(
    fs: &dyn Fs,
    folder: &Path,
    git_binary: Option<&Path>,
) -> Result<Option<FolderRepository>> {
    if let Some(found) = repository_above(fs, folder, git_binary).await? {
        return Ok(Some(found));
    }
    match fs.canonicalize(folder).await {
        Ok(resolved) if resolved != folder => repository_above(fs, &resolved, git_binary).await,
        Ok(_) | Err(_) => Ok(None),
    }
}

async fn repository_above(
    fs: &dyn Fs,
    folder: &Path,
    git_binary: Option<&Path>,
) -> Result<Option<FolderRepository>> {
    for directory in folder.ancestors() {
        let dot_git = directory.join(".git");
        if fs.metadata(&dot_git).await.ok().flatten().is_none() {
            continue;
        }
        let repository = fs
            .open_repo(&dot_git, git_binary)
            .with_context(|| format!("opening the repository at {}", directory.display()))?;
        let relative_folder = folder.strip_prefix(directory)?.to_path_buf();
        return Ok(Some(FolderRepository {
            repository,
            relative_folder,
            work_directory: directory.to_path_buf(),
        }));
    }
    Ok(None)
}

/// The New Worktree form's view of the folders the Agents Window knows: each
/// is read through the repository that contains it.
pub struct FolderWorktreeFormBackend {
    pub fs: Arc<dyn Fs>,
    pub git_binary: Option<PathBuf>,
}

impl WorktreeFormBackend for FolderWorktreeFormBackend {
    fn load_refs(
        &self,
        repository: &WorktreeFormRepository,
        cx: &mut App,
    ) -> Task<Result<RepositoryRefs>> {
        let fs = self.fs.clone();
        let git_binary = self.git_binary.clone();
        let folder = repository.work_directory.clone();
        cx.background_spawn(async move {
            let folder_repository =
                repository_for_folder(fs.as_ref(), &folder, git_binary.as_deref())
                    .await?
                    .with_context(|| format!("{} is not in a git repository", folder.display()))?;
            let repository = folder_repository.repository.as_ref();
            let branches = repository.branches().await?;
            let mut worktrees = Vec::new();
            for worktree in repository.worktrees().await? {
                // A deleted folder holds neither its branch nor its path any more.
                if fs.is_dir(&worktree.path).await {
                    worktrees.push(worktree);
                }
            }
            let default_branch = repository.default_branch(true).await.log_err().flatten();
            let anchor_path = worktrees
                .iter()
                .find(|worktree| worktree.is_main)
                .map(|worktree| worktree.path.clone())
                .unwrap_or(folder_repository.work_directory);
            Ok(RepositoryRefs {
                branches: branches.branches,
                worktrees,
                default_branch,
                anchor_path,
            })
        })
    }
}

/// Those of `paths` that are in the repository, with their paths there.
pub async fn repo_paths<'a>(
    fs: &dyn Fs,
    found: &FolderRepository,
    paths: &'a [PathBuf],
) -> Result<Vec<(&'a PathBuf, RepoPath)>> {
    let resolved_directory = fs.canonicalize(&found.work_directory).await?;
    Ok(paths
        .iter()
        .filter_map(|path| {
            let relative = path
                .strip_prefix(&found.work_directory)
                .or_else(|_| path.strip_prefix(&resolved_directory))
                .ok()?;
            let relative = RelPath::new(relative, PathStyle::local()).ok()?;
            Some((path, RepoPath::from_rel_path(&relative)))
        })
        .collect())
}

pub struct ChangedPaths {
    /// The files that are not as in the last commit, except for ignored ones.
    pub files: Vec<RepoPath>,
    /// The folders of repositories inside, which tell of their files themselves: submodules that
    /// are not as committed, and repositories that this one does not track.
    pub repositories: Vec<PathBuf>,
}

/// What changed in the folder.
pub async fn changed_paths(fs: &dyn Fs, found: &FolderRepository) -> Result<ChangedPaths> {
    let folder = RelPath::new(&found.relative_folder, PathStyle::local())?;
    let folder = [RepoPath::from_rel_path(&folder)];
    let status = found.repository.status(&folder).await?;
    let mut repositories = found.repository.untracked_repositories(&folder).await?;
    let mut files = Vec::new();
    for (path, _) in status.entries.iter() {
        let absolute = found.work_directory.join(path.as_std_path());
        let is_folder = fs
            .metadata(&absolute)
            .await
            .ok()
            .flatten()
            .is_some_and(|metadata| metadata.is_dir && !metadata.is_symlink);
        if is_folder && fs.metadata(&absolute.join(".git")).await?.is_some() {
            repositories.push(path.clone());
        } else {
            files.push(path.clone());
        }
    }
    repositories.sort();
    repositories.dedup();
    files.retain(|file| {
        !repositories
            .iter()
            .any(|repository| file.starts_with(repository))
    });
    let common_directory = found.repository.main_repository_path();
    let mut folders = Vec::new();
    for path in repositories {
        let folder = found.work_directory.join(path.as_std_path());
        // Where another session works, unless a subagent of this one does, which is read apart.
        if !is_linked_worktree(fs, &folder, &common_directory).await {
            folders.push(folder);
        }
    }
    Ok(ChangedPaths {
        files,
        repositories: folders,
    })
}

async fn is_linked_worktree(fs: &dyn Fs, folder: &Path, common_directory: &Path) -> bool {
    // Only a `.git` file leads elsewhere; a repository has a folder of that name.
    let Ok(dot_git) = fs.load(&folder.join(".git")).await else {
        return false;
    };
    let Some(git_directory) = dot_git.trim().strip_prefix("gitdir:") else {
        return false;
    };
    let git_directory = resolve_symlinks(fs, &folder.join(git_directory.trim())).await;
    let worktrees = resolve_symlinks(fs, &common_directory.join("worktrees")).await;
    // The submodules of a worktree have their folders further down.
    git_directory.parent() == Some(worktrees.as_path())
}

/// What the last commit has of a file.
pub enum Committed {
    /// All of it: the file is as in the commit, which has this text unless it can't be shown.
    Whole(Option<String>),
    /// This text, which is not the one the file has now.
    Text(String),
    /// Not the file as it is: the commit has no such file, or the file is gone and the commit
    /// still has this text.
    Unlike(Option<String>),
}

impl Committed {
    /// The commit's text of a file that is not as in the commit, if it is not.
    pub fn uncommitted_text(&self) -> Option<Option<&str>> {
        match self {
            Committed::Whole(_) => None,
            Committed::Text(text) => Some(Some(text)),
            Committed::Unlike(text) => Some(text.as_deref()),
        }
    }
}

/// The text of the file, or `None` if there is no file.
pub async fn text_on_disk(fs: &dyn Fs, path: &Path) -> Result<Option<String>> {
    let Some(metadata) = fs.metadata(path).await? else {
        return Ok(None);
    };
    anyhow::ensure!(
        !metadata.is_dir && !metadata.is_fifo && metadata.len <= MAX_DIFF_BYTES as u64,
        "{} has no text to compare",
        path.display()
    );
    fs.load(path).await.map(Some)
}

/// What the last commit has of those of `paths` that are not as the agent left them, each read in
/// the repository that holds it, which need not be the one of the session's `folder`. A file
/// in no repository whose own folder is gone, as with a removed worktree, is gone as a whole.
/// Below the session's folder that only says that the agent deleted a folder, which stays listed,
/// unless the file was seen in a repository before. Those are kept in `seen_repositories`.
/// The files in `taken_back` are left out while their repository is still at the given HEAD.
pub async fn committed_files(
    fs: &dyn Fs,
    folder: &Path,
    git_binary: Option<&Path>,
    paths: &[PathBuf],
    taken_back: &HashMap<PathBuf, Option<String>>,
    seen_repositories: &mut HashSet<PathBuf>,
) -> HashMap<PathBuf, Committed> {
    let mut committed = HashMap::new();
    let mut repositories = BTreeMap::<&Path, Vec<PathBuf>>::new();
    // A disk that is not there says nothing about what was removed from it.
    let is_folder_there = fs.is_dir(folder).await;
    let is_disk_there = is_folder_there
        || match folder.parent() {
            Some(parent) => fs.is_dir(parent).await,
            None => true,
        };
    for path in paths.iter().filter(|path| path.is_absolute()) {
        let mut work_directory = None;
        for directory in path.ancestors().skip(1) {
            if fs
                .metadata(&directory.join(".git"))
                .await
                .ok()
                .flatten()
                .is_some()
            {
                work_directory = Some(directory);
                break;
            }
        }
        if let Some(work_directory) = work_directory {
            seen_repositories.insert(work_directory.to_path_buf());
            repositories
                .entry(work_directory)
                .or_default()
                .push(path.clone());
        } else if is_disk_there
            && (!(is_folder_there && path.starts_with(folder))
                || seen_repositories
                    .iter()
                    .any(|repository| path.starts_with(repository)))
            && let Some(parent) = path.parent()
            && matches!(fs.metadata(parent).await, Ok(None))
        {
            committed.insert(path.clone(), Committed::Whole(None));
        }
    }
    for (work_directory, paths) in repositories {
        let read = async {
            match repository_for_folder(fs, work_directory, git_binary).await? {
                Some(found) => committed_in_repository(fs, &found, &paths, taken_back).await,
                None => Ok(HashMap::new()),
            }
        };
        // One broken repository must not keep the files of the others.
        match read.await {
            Ok(found) => committed.extend(found),
            Err(error) => log::debug!(
                "reading what {} has committed: {error:#}",
                work_directory.display()
            ),
        }
    }
    committed
}

/// The files of `HEAD` as a checkout writes them, with its line endings and filters. A filter
/// that fails, such as one that is not installed, leaves them as they are stored.
pub(crate) async fn load_as_checked_out(
    repository: &dyn GitRepository,
    revisions: Vec<String>,
) -> Result<Vec<Option<Vec<u8>>>> {
    match repository.load_revisions_filtered(revisions.clone()).await {
        Ok(contents) => Ok(contents),
        Err(error) => {
            log::warn!("filtering committed files: {error:#}");
            repository.load_revisions(revisions).await
        }
    }
}

async fn committed_in_repository(
    fs: &dyn Fs,
    found: &FolderRepository,
    paths: &[PathBuf],
    taken_back: &HashMap<PathBuf, Option<String>>,
) -> Result<HashMap<PathBuf, Committed>> {
    let in_repository = repo_paths(fs, found, paths).await?;
    if in_repository.is_empty() {
        return Ok(HashMap::new());
    }
    let repo_paths = in_repository
        .iter()
        .map(|(_, repo_path)| repo_path.clone())
        .collect::<Vec<_>>();
    let status = found.repository.status(&repo_paths).await?;
    let changed = status
        .entries
        .iter()
        .map(|(repo_path, _)| repo_path)
        .collect::<HashSet<_>>();
    let revisions = in_repository
        .iter()
        .map(|(_, repo_path)| format!("HEAD:{}", repo_path.as_unix_str()))
        .collect();
    let committed_texts = load_as_checked_out(found.repository.as_ref(), revisions).await?;
    let head = if in_repository
        .iter()
        .any(|(path, _)| taken_back.contains_key(*path))
    {
        found.repository.head_sha().await
    } else {
        None
    };
    let mut committed = HashMap::new();
    for ((path, repo_path), text) in in_repository.into_iter().zip(committed_texts) {
        if taken_back.get(path) == Some(&head) {
            continue;
        }
        let is_file = fs.is_file(path).await;
        let is_in_commit = text.is_some();
        let text = text
            .and_then(|text| String::from_utf8(text).ok())
            .filter(|text| text.len() <= MAX_DIFF_BYTES);
        if changed.contains(&repo_path) {
            // The deletion of a file that the commit still has is not committed.
            match text {
                Some(text) if is_file => {
                    committed.insert(path.clone(), Committed::Text(text));
                }
                Some(text) => {
                    committed.insert(path.clone(), Committed::Unlike(Some(text)));
                }
                None if !is_in_commit => {
                    committed.insert(path.clone(), Committed::Unlike(None));
                }
                None => {}
            }
        } else if is_in_commit || !is_file {
            committed.insert(path.clone(), Committed::Whole(text));
        }
    }
    Ok(committed)
}

pub async fn list_worktrees(repository: &dyn GitRepository) -> Result<Vec<WorktreeEntry>> {
    let worktrees = repository.worktrees().await?;
    Ok(worktrees
        .into_iter()
        .filter(|worktree| !worktree.is_bare)
        .map(|worktree| WorktreeEntry {
            branch: worktree.branch_name().map(ToOwned::to_owned),
            path: worktree.path,
            is_main: worktree.is_main,
        })
        .collect())
}

pub async fn list_present_worktrees(
    fs: &dyn Fs,
    repository: &dyn GitRepository,
) -> Result<Vec<WorktreeEntry>> {
    let mut present = Vec::new();
    for worktree in list_worktrees(repository).await? {
        if fs.is_dir(&worktree.path).await {
            present.push(worktree);
        }
    }
    Ok(present)
}

pub async fn fetch_remote(
    repository: &dyn GitRepository,
    remote_branch: &RemoteBranchName,
    cx: &mut AsyncApp,
) -> Result<()> {
    let remote_branch = if remote_branch.is_ambiguous() {
        let remotes = repository.get_all_remotes().await?;
        remote_branch.clone().with_configured_remote(&remotes)
    } else {
        remote_branch.clone()
    };
    let declined_prompt = Arc::new(OnceLock::new());
    let askpass = AskPassDelegate::new(cx, {
        let declined_prompt = declined_prompt.clone();
        move |prompt, _, _| {
            declined_prompt.get_or_init(|| prompt);
        }
    });
    let environment = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect();
    let fetch_options = FetchOptions::RemoteBranch {
        remote: Remote {
            name: remote_branch.remote_name.into(),
        },
        branch: remote_branch.branch_name.into(),
    };
    repository
        .fetch(fetch_options, askpass, Arc::new(environment), cx.clone())
        .await
        .map_err(|error| match declined_prompt.get() {
            Some(prompt) => anyhow!(
                "git needs input the Agents Window cannot ask for: {}",
                prompt.trim_end_matches('\0').trim()
            ),
            None => error,
        })?;
    Ok(())
}

/// Creates the worktree the New Worktree form asked for and returns its root.
pub async fn create_worktree(
    folder_repository: &FolderRepository,
    request: &NewWorktreeRequest,
) -> Result<PathBuf> {
    let repository = folder_repository.repository.as_ref();
    let worktrees = list_worktrees(repository).await?;
    anyhow::ensure!(
        !worktrees
            .iter()
            .any(|worktree| worktree.path == request.path),
        "a worktree already exists at {}",
        request.path.display()
    );
    repository
        .create_worktree(request.target(), request.path.clone())
        .await
        .with_context(|| format!("creating the worktree of branch {}", request.branch_name()))?;
    if let Some((branch, upstream)) = request.upstream() {
        // `git worktree add -b` only tracks the remote branch when
        // `branch.autoSetupMerge` allows it; the worktree is usable either way.
        repository
            .set_upstream(branch, Some(upstream))
            .await
            .log_err();
    }
    Ok(request.path.clone())
}

pub async fn create_worktree_or_roll_back(
    fs: &dyn Fs,
    folder_repository: &FolderRepository,
    request: &NewWorktreeRequest,
) -> Result<PathBuf> {
    let repository = folder_repository.repository.as_ref();
    forget_deleted_worktrees(fs, repository, request).await?;
    let was_listed = listed_worktree(fs, repository, &request.path)
        .await?
        .is_some();
    let absent_branch = match &request.branch {
        WorktreeBranch::New { .. } | WorktreeBranch::Tracking { .. } => {
            let scan = repository.branches().await?;
            let name = request.branch_name();
            (scan.error.is_none() && !has_local_branch(&scan.branches, name)).then_some(name)
        }
        WorktreeBranch::Existing { .. } => None,
    };
    let created = create_worktree(folder_repository, request).await;
    if created.is_err() {
        if !was_listed
            && let Some(path) = listed_worktree(fs, repository, &request.path)
                .await
                .log_err()
                .flatten()
        {
            repository.remove_worktree(path, true).await.log_err();
        }
        if let Some(name) = absent_branch
            && let Some(scan) = repository.branches().await.log_err()
            && has_local_branch(&scan.branches, name)
        {
            repository
                .delete_branch(false, name.to_string(), true)
                .await
                .log_err();
        }
    }
    created
}

/// Git keeps a worktree whose folder was deleted listed, and its branch and path taken.
/// Unregisters those that are in the way of `request`.
async fn forget_deleted_worktrees(
    fs: &dyn Fs,
    repository: &dyn GitRepository,
    request: &NewWorktreeRequest,
) -> Result<()> {
    let requested_path = resolve_symlinks(fs, &request.path).await;
    for worktree in list_worktrees(repository).await? {
        // Without a branch only the registration keeps the commits made there.
        let Some(branch) = &worktree.branch else {
            continue;
        };
        let is_in_the_way = branch == request.branch_name()
            || resolve_symlinks(fs, &worktree.path).await == requested_path;
        if worktree.is_main || !is_in_the_way || fs.is_dir(&worktree.path).await {
            continue;
        }
        // A folder whose parent is missing too may be on a drive that is not connected.
        let has_parent = match worktree.path.parent() {
            Some(parent) => fs.is_dir(parent).await,
            None => false,
        };
        anyhow::ensure!(
            has_parent,
            "the worktree {} is out of reach; connect its drive, or run `git worktree prune` \
             if it is gone for good",
            worktree.path.display()
        );
        let common_directory = repository.main_repository_path();
        anyhow::ensure!(
            !holds_submodules(fs, &common_directory, &worktree.path).await?,
            "the deleted worktree {} still has submodule repositories; \
             run `git worktree prune` once nothing in them is needed",
            worktree.path.display()
        );
        repository.remove_worktree(worktree.path, false).await?;
    }
    Ok(())
}

async fn holds_submodules(fs: &dyn Fs, common_directory: &Path, worktree: &Path) -> Result<bool> {
    let registrations = common_directory.join("worktrees");
    if !fs.is_dir(&registrations).await {
        return Ok(false);
    }
    let dot_git = resolve_symlinks(fs, &worktree.join(".git")).await;
    let mut entries = fs.read_dir(&registrations).await?;
    while let Some(entry) = entries.next().await {
        let entry = entry?;
        let Some(registered) = fs.load(&entry.join("gitdir")).await.log_err() else {
            continue;
        };
        if resolve_symlinks(fs, Path::new(registered.trim_end())).await == dot_git {
            return Ok(fs.is_dir(&entry.join("modules")).await);
        }
    }
    Ok(false)
}

fn has_local_branch(branches: &[Branch], name: &str) -> bool {
    branches
        .iter()
        .any(|branch| !branch.is_remote() && branch.name() == name)
}

async fn listed_worktree(
    fs: &dyn Fs,
    repository: &dyn GitRepository,
    path: &Path,
) -> Result<Option<PathBuf>> {
    let path = resolve_symlinks(fs, path).await;
    for worktree in list_worktrees(repository).await? {
        if resolve_symlinks(fs, &worktree.path).await == path {
            return Ok(Some(worktree.path));
        }
    }
    Ok(None)
}

async fn resolve_symlinks(fs: &dyn Fs, path: &Path) -> PathBuf {
    for ancestor in path.ancestors() {
        if let Ok(resolved) = fs.canonicalize(ancestor).await
            && let Ok(rest) = path.strip_prefix(ancestor)
        {
            return if rest.as_os_str().is_empty() {
                resolved
            } else {
                resolved.join(rest)
            };
        }
    }
    path.to_path_buf()
}

pub fn orphaned_worktree_path(
    worktree: &Path,
    other_sessions: &[PathBuf],
    project_folders: &[PathBuf],
) -> Option<PathBuf> {
    let in_use = other_sessions
        .iter()
        .chain(project_folders)
        .any(|path| path.starts_with(worktree));
    (!in_use).then(|| worktree.to_path_buf())
}

pub async fn orphaned_worktree(
    fs: &dyn Fs,
    directory: &Path,
    other_sessions: &[PathBuf],
    project_folders: &[PathBuf],
    git_binary: Option<&Path>,
) -> Result<Option<PathBuf>> {
    let Some(repository) = repository_for_folder(fs, directory, git_binary).await? else {
        return Ok(None);
    };
    let work_directory = resolve_symlinks(fs, &repository.work_directory).await;
    let mut candidate = None;
    for worktree in list_worktrees(repository.repository.as_ref()).await? {
        // Without a branch nothing would keep the commits made there.
        if worktree.is_main || worktree.branch.is_none() {
            continue;
        }
        let resolved = resolve_symlinks(fs, &worktree.path).await;
        if resolved == work_directory {
            candidate = Some((worktree.path, resolved));
            break;
        }
    }
    let Some((worktree_path, resolved_worktree)) = candidate else {
        return Ok(None);
    };
    let mut resolved_sessions = Vec::with_capacity(other_sessions.len());
    for session in other_sessions {
        resolved_sessions.push(resolve_symlinks(fs, session).await);
    }
    let mut resolved_projects = Vec::with_capacity(project_folders.len());
    for project in project_folders {
        resolved_projects.push(resolve_symlinks(fs, project).await);
    }
    Ok(
        orphaned_worktree_path(&resolved_worktree, &resolved_sessions, &resolved_projects)
            .map(|_| worktree_path),
    )
}

/// The files and folders in the worktree that git ignores, which deleting it takes along
/// without a word. Files come first: a `.env` matters more than a build folder.
pub async fn ignored_paths(worktree: &Path, git_binary: Option<&Path>) -> Result<Vec<String>> {
    let listing = git_output(
        git_binary.unwrap_or(Path::new("git")),
        worktree,
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "-z",
        ],
    )
    .await?;
    let mut paths = listing
        .split_terminator('\0')
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    paths.sort_by_key(|path| path.ends_with('/'));
    Ok(paths)
}

pub async fn remove_worktree(fs: &dyn Fs, path: &Path, git_binary: Option<&Path>) -> Result<()> {
    let Some(repository) = repository_for_folder(fs, path, git_binary).await? else {
        return Err(anyhow!("{} is not in a git repository", path.display()));
    };
    let repository = fs.open_repo(&repository.repository.main_repository_path(), git_binary)?;
    let Err(error) = repository.remove_worktree(path.to_path_buf(), false).await else {
        return Ok(());
    };
    // Git removes a worktree that has submodules only by force, whatever state they are in.
    // The message can be translated, so `.gitmodules` counts too.
    if !error.to_string().contains("submodule") && !fs.is_file(&path.join(".gitmodules")).await {
        return Err(error);
    }
    ensure_nothing_is_lost(fs, git_binary.unwrap_or(Path::new("git")), path).await?;
    repository.remove_worktree(path.to_path_buf(), true).await
}

// The checks follow Orca's `worktree-removal-preflight.ts` and `worktree-submodule-repositories.ts`.
async fn ensure_nothing_is_lost(fs: &dyn Fs, git: &Path, worktree: &Path) -> Result<()> {
    let name_of = |path: &Path, root: &Path| {
        format!(
            "the submodule {}",
            path.strip_prefix(root).unwrap_or(path).display()
        )
    };
    let mut checkouts = vec![worktree.to_path_buf()];
    while let Some(checkout) = checkouts.pop() {
        let index = git_output(git, &checkout, &["ls-files", "--stage", "-z"]).await?;
        for entry in index.split('\0') {
            let Some((_, gitlink)) = entry
                .strip_prefix("160000 ")
                .and_then(|entry| entry.split_once('\t'))
            else {
                continue;
            };
            let submodule = checkout.join(gitlink);
            let name = name_of(&submodule, worktree);
            if fs.metadata(&submodule.join(".git")).await?.is_none() {
                // `git status` doesn't see files in a submodule that is not checked out.
                if fs.is_dir(&submodule).await {
                    anyhow::ensure!(
                        fs.read_dir(&submodule).await?.next().await.is_none(),
                        "{name} is not checked out, but its folder has files"
                    );
                }
                continue;
            }
            let status = git_output(
                git,
                &submodule,
                &[
                    "status",
                    "--porcelain",
                    "--untracked-files=all",
                    "--ignored",
                    "--ignore-submodules=none",
                ],
            )
            .await?;
            anyhow::ensure!(
                status.is_empty(),
                "{name} has modified, untracked or ignored files"
            );
            // `git status` skips the files that are marked as unchanged.
            let marks = git_output(git, &submodule, &["ls-files", "-v", "-z"]).await?;
            for entry in marks.split('\0') {
                if let Some((mark, path)) = entry.split_once(' ')
                    && (mark == "S" || mark.chars().any(|mark| mark.is_ascii_lowercase()))
                {
                    anyhow::ensure!(
                        fs.metadata(&submodule.join(path)).await?.is_none(),
                        "{name} has files that git is told not to check for changes"
                    );
                }
            }
            ensure_pushed(git, &submodule, &[], &name).await?;
            checkouts.push(submodule);
        }
    }

    // A submodule's repository goes with the worktree, also when it is not checked out any more.
    let git_directory = git_output(git, worktree, &["rev-parse", "--absolute-git-dir"]).await?;
    let modules = Path::new(git_directory.trim_end()).join("modules");
    let mut directories = vec![modules.clone()];
    while let Some(directory) = directories.pop() {
        if !fs.is_dir(&directory).await {
            continue;
        }
        let mut entries = fs.read_dir(&directory).await?;
        while let Some(entry) = entries.next().await {
            let entry = entry?;
            if !fs.is_dir(&entry).await {
                return Err(anyhow!("{} is not a submodule repository", entry.display()));
            }
            if !fs.is_file(&entry.join("HEAD")).await {
                directories.push(entry);
                continue;
            }
            let name = name_of(&entry, &modules);
            let linked = entry.join("worktrees");
            if fs.is_dir(&linked).await {
                anyhow::ensure!(
                    fs.read_dir(&linked).await?.next().await.is_none(),
                    "{name} has worktrees of its own"
                );
            }
            ensure_pushed(git, &entry, &["--git-dir=.", "--work-tree=."], &name).await?;
            directories.push(entry.join("modules"));
        }
    }

    let status = git_output(
        git,
        worktree,
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )
    .await?;
    anyhow::ensure!(status.is_empty(), "it has modified or untracked files");
    Ok(())
}

async fn ensure_pushed(git: &Path, directory: &Path, location: &[&str], name: &str) -> Result<()> {
    let mut arguments = location.to_vec();
    arguments.extend([
        "rev-list",
        "--max-count=1",
        "--all",
        "--reflog",
        "--not",
        "--remotes",
    ]);
    let unpushed = git_output(git, directory, &arguments).await?;
    anyhow::ensure!(unpushed.is_empty(), "{name} has commits that no remote has");
    Ok(())
}

async fn git_output(git: &Path, directory: &Path, arguments: &[&str]) -> Result<String> {
    let output = util::command::new_command(git)
        .arg("--no-optional-locks")
        .args(arguments)
        .current_dir(directory)
        .output()
        .await?;
    anyhow::ensure!(
        output.status.success(),
        "git failed in {}: {}",
        directory.display(),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    // A path read lossily would look like a missing one, and so like nothing to lose.
    String::from_utf8(output.stdout).context("git printed a path that is not unicode")
}

pub fn session_directory(folder_repository: &FolderRepository, worktree: &Path) -> PathBuf {
    if folder_repository.relative_folder.as_os_str().is_empty() {
        worktree.to_path_buf()
    } else {
        worktree.join(&folder_repository.relative_folder)
    }
}

pub async fn present_session_directory(
    fs: &dyn Fs,
    folder_repository: &FolderRepository,
    worktree: &Path,
) -> PathBuf {
    let directory = session_directory(folder_repository, worktree);
    if fs.is_dir(&directory).await {
        directory
    } else {
        worktree.to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fs::FakeFs;
    use git_ui_core::worktree_dialog::WorktreeBranch;
    use git_ui_core::worktree_service::RemoteBranchName;
    use gpui::TestAppContext;
    use serde_json::json;

    fn new_branch_request(path: &str, name: &str, base: &str) -> NewWorktreeRequest {
        NewWorktreeRequest {
            repository: PathBuf::from("/code/app"),
            path: PathBuf::from(path),
            branch: WorktreeBranch::New {
                name: name.to_string(),
                base_ref: base.to_string(),
                base_remote: None,
            },
        }
    }

    #[gpui::test]
    async fn sessions_start_in_a_new_worktree_at_the_same_subfolder(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/code/app",
            json!({".git": {}, "packages": {"web": {"index.ts": ""}}}),
        )
        .await;

        let folder_repository =
            repository_for_folder(fs.as_ref(), Path::new("/code/app/packages/web"), None)
                .await
                .unwrap()
                .expect("folder is inside a repository");
        assert_eq!(folder_repository.work_directory, PathBuf::from("/code/app"));
        assert_eq!(
            folder_repository.relative_folder,
            PathBuf::from("packages/web")
        );

        let request = new_branch_request("/code/trees/agent-one", "agent-one", "refs/heads/main");
        let worktree = create_worktree(&folder_repository, &request).await.unwrap();
        assert_eq!(
            session_directory(&folder_repository, &worktree),
            PathBuf::from("/code/trees/agent-one/packages/web")
        );

        let worktrees = list_worktrees(folder_repository.repository.as_ref())
            .await
            .unwrap();
        assert_eq!(
            worktrees,
            vec![
                WorktreeEntry {
                    path: PathBuf::from("/code/app"),
                    branch: Some("main".into()),
                    is_main: true,
                },
                WorktreeEntry {
                    path: PathBuf::from("/code/trees/agent-one"),
                    branch: Some("agent-one".into()),
                    is_main: false,
                },
            ]
        );

        let error = create_worktree(&folder_repository, &request)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("already exists"), "{error:#}");
    }

    #[gpui::test]
    async fn a_remote_branch_gets_a_local_branch_that_tracks_it(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main", "origin/review"]);
        let folder_repository = repository_for_folder(fs.as_ref(), Path::new("/code/app"), None)
            .await
            .unwrap()
            .expect("folder is a repository");

        let request = NewWorktreeRequest {
            repository: PathBuf::from("/code/app"),
            path: PathBuf::from("/code/trees/review"),
            branch: WorktreeBranch::Tracking {
                remote: RemoteBranchName::parse("origin/review").unwrap(),
            },
        };
        create_worktree(&folder_repository, &request).await.unwrap();

        let branches = folder_repository.repository.branches().await.unwrap();
        let review = branches
            .branches
            .iter()
            .find(|branch| branch.name() == "review")
            .expect("a local review branch was created");
        assert_eq!(
            review
                .upstream
                .as_ref()
                .map(|upstream| upstream.ref_name.to_string()),
            Some("refs/remotes/origin/review".to_string())
        );
    }

    #[gpui::test]
    async fn git_errors_are_reported_with_the_branch(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main"]);
        let folder_repository = repository_for_folder(fs.as_ref(), Path::new("/code/app"), None)
            .await
            .unwrap()
            .expect("folder is a repository");

        let request = NewWorktreeRequest {
            repository: PathBuf::from("/code/app"),
            path: PathBuf::from("/code/trees/gone"),
            branch: WorktreeBranch::Existing {
                name: "gone".to_string(),
            },
        };
        let error = create_worktree(&folder_repository, &request)
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("creating the worktree of branch gone"),
            "{error:#}"
        );
    }

    #[gpui::test]
    async fn folders_outside_repositories_have_no_worktrees(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/notes", json!({"todo.md": ""})).await;
        assert!(
            repository_for_folder(fs.as_ref(), Path::new("/notes"), None)
                .await
                .unwrap()
                .is_none()
        );
    }
    #[gpui::test]
    async fn the_form_reads_branches_only_from_repositories(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/notes", json!({"todo.md": ""})).await;
        fs.insert_tree("/code/app", json!({".git": {}, "a.rs": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main", "topic"]);
        let backend = FolderWorktreeFormBackend {
            fs: fs.clone(),
            git_binary: None,
        };
        for folder in ["/notes", "/gone"] {
            let error = cx
                .update(|cx| {
                    backend.load_refs(&WorktreeFormRepository::new(PathBuf::from(folder)), cx)
                })
                .await
                .expect_err("not a repository");
            assert_eq!(
                format!("{error:#}"),
                format!("{folder} is not in a git repository")
            );
        }

        let refs = cx
            .update(|cx| {
                backend.load_refs(&WorktreeFormRepository::new(PathBuf::from("/code/app")), cx)
            })
            .await
            .expect("the repository is read");
        assert_eq!(refs.anchor_path, PathBuf::from("/code/app"));
        let mut names = refs
            .branches
            .iter()
            .map(|branch| branch.name().to_string())
            .collect::<Vec<_>>();
        names.sort();
        assert_eq!(names, ["main", "topic"]);
    }

    #[gpui::test]
    async fn worktree_folders_keep_unicode_and_spaces(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/code/my app",
            json!({".git": {}, "пакеты": {"веб": {"index.ts": ""}}}),
        )
        .await;
        fs.insert_branches(Path::new("/code/my app/.git"), &["main"]);
        let folder_repository =
            repository_for_folder(fs.as_ref(), Path::new("/code/my app/пакеты/веб"), None)
                .await
                .unwrap()
                .expect("folder is inside a repository");
        let request = NewWorktreeRequest {
            repository: PathBuf::from("/code/my app"),
            path: PathBuf::from("/code/my trees/ünï fix"),
            branch: WorktreeBranch::New {
                name: "ünï-fix".to_string(),
                base_ref: "refs/heads/main".to_string(),
                base_remote: None,
            },
        };
        let worktree = create_worktree(&folder_repository, &request).await.unwrap();
        assert_eq!(
            session_directory(&folder_repository, &worktree),
            PathBuf::from("/code/my trees/ünï fix/пакеты/веб")
        );
        let worktrees = list_worktrees(folder_repository.repository.as_ref())
            .await
            .unwrap();
        assert!(
            worktrees.iter().any(|worktree| {
                worktree.path == Path::new("/code/my trees/ünï fix")
                    && worktree.branch.as_deref() == Some("ünï-fix")
            }),
            "{worktrees:?}"
        );
    }

    async fn wt_ext_repository(fs: &FakeFs, path: &str) -> FolderRepository {
        repository_for_folder(fs, Path::new(path), None)
            .await
            .unwrap()
            .expect("folder is inside a repository")
    }

    #[test]
    fn wt_ext_checkout_choice_local_is_equal_only_to_itself() {
        assert_eq!(CheckoutChoice::Local, CheckoutChoice::Local);
        assert_ne!(
            CheckoutChoice::Local,
            CheckoutChoice::ExistingWorktree {
                path: PathBuf::from("/code/tree")
            }
        );
    }

    #[test]
    fn wt_ext_checkout_choice_existing_worktree_compares_paths() {
        let one = CheckoutChoice::ExistingWorktree {
            path: PathBuf::from("/code/one"),
        };
        let same = CheckoutChoice::ExistingWorktree {
            path: PathBuf::from("/code/one"),
        };
        let other = CheckoutChoice::ExistingWorktree {
            path: PathBuf::from("/code/two"),
        };
        assert_eq!(one, same);
        assert_ne!(one, other);
    }

    #[test]
    fn wt_ext_checkout_choice_new_worktree_compares_requests() {
        let one = CheckoutChoice::NewWorktree(new_branch_request("/trees/a", "a", "main"));
        let same = CheckoutChoice::NewWorktree(new_branch_request("/trees/a", "a", "main"));
        let other = CheckoutChoice::NewWorktree(new_branch_request("/trees/b", "b", "main"));
        assert_eq!(one, same);
        assert_ne!(one, other);
    }

    #[test]
    fn wt_ext_worktree_entry_compares_all_fields() {
        let entry = WorktreeEntry {
            path: PathBuf::from("/code/main"),
            branch: Some("main".into()),
            is_main: true,
        };
        assert_eq!(entry.clone(), entry);
        assert_ne!(
            entry,
            WorktreeEntry {
                is_main: false,
                ..entry.clone()
            }
        );
        assert_ne!(
            entry,
            WorktreeEntry {
                branch: None,
                ..entry.clone()
            }
        );
        assert_ne!(
            entry,
            WorktreeEntry {
                path: PathBuf::from("/code/other"),
                ..entry.clone()
            }
        );
    }

    #[gpui::test]
    async fn wt_ext_repository_root_has_empty_relative_folder(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        let repository = repository_for_folder(fs.as_ref(), Path::new("/code/app"), None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(repository.work_directory, PathBuf::from("/code/app"));
        assert!(repository.relative_folder.as_os_str().is_empty());
        assert_eq!(
            session_directory(&repository, Path::new("/code/trees/one")),
            PathBuf::from("/code/trees/one")
        );
    }

    #[gpui::test]
    async fn wt_ext_repository_nested_subfolder_keeps_relative_path(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/code/app",
            json!({".git": {}, "packages": {"web": {"index.ts": ""}}}),
        )
        .await;
        let repository =
            repository_for_folder(fs.as_ref(), Path::new("/code/app/packages/web"), None)
                .await
                .unwrap()
                .unwrap();
        assert_eq!(repository.work_directory, PathBuf::from("/code/app"));
        assert_eq!(repository.relative_folder, PathBuf::from("packages/web"));
        assert_eq!(
            session_directory(&repository, Path::new("/code/trees/one")),
            PathBuf::from("/code/trees/one/packages/web")
        );
    }

    #[gpui::test]
    async fn wt_ext_repository_deeply_nested_folder(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/code/app",
            json!({".git": {}, "a": {"b": {"c": {"file.rs": ""}}}}),
        )
        .await;
        let repository = repository_for_folder(fs.as_ref(), Path::new("/code/app/a/b/c"), None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(repository.work_directory, PathBuf::from("/code/app"));
        assert_eq!(repository.relative_folder, PathBuf::from("a/b/c"));
        assert_eq!(
            session_directory(&repository, Path::new("/trees/x")),
            PathBuf::from("/trees/x/a/b/c")
        );
    }

    #[gpui::test]
    async fn wt_ext_repository_uses_nearest_git_directory(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/outer",
            json!({".git": {}, "inner": {".git": {}, "pkg": {"lib.rs": ""}}}),
        )
        .await;
        let repository = repository_for_folder(fs.as_ref(), Path::new("/outer/inner/pkg"), None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(repository.work_directory, PathBuf::from("/outer/inner"));
        assert_eq!(repository.relative_folder, PathBuf::from("pkg"));
    }

    #[gpui::test]
    async fn wt_ext_repository_missing_folder_is_none(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        for path in ["/gone", "/code/else", "/"] {
            assert!(
                repository_for_folder(fs.as_ref(), Path::new(path), None)
                    .await
                    .unwrap()
                    .is_none(),
                "{path}"
            );
        }
    }

    #[gpui::test]
    async fn wt_ext_repository_folder_without_git_ancestor_is_none(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/notes/ideas", json!({"todo.md": ""})).await;
        assert!(
            repository_for_folder(fs.as_ref(), Path::new("/notes/ideas"), None)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[gpui::test]
    async fn wt_ext_session_directory_joins_unicode_relative_folder(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/code/проект",
            json!({".git": {}, "пакеты": {"веб": {"index.ts": ""}}}),
        )
        .await;
        let repository =
            repository_for_folder(fs.as_ref(), Path::new("/code/проект/пакеты/веб"), None)
                .await
                .unwrap()
                .unwrap();
        assert_eq!(
            session_directory(&repository, Path::new("/code/trees/новый")),
            PathBuf::from("/code/trees/новый/пакеты/веб")
        );
    }

    #[gpui::test]
    async fn wt_ext_list_worktrees_contains_main_first(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main"]);
        let repository = wt_ext_repository(&fs, "/code/app").await;
        let worktrees = list_worktrees(repository.repository.as_ref())
            .await
            .unwrap();
        assert_eq!(worktrees.len(), 1);
        assert_eq!(worktrees[0].path, PathBuf::from("/code/app"));
        assert_eq!(worktrees[0].branch.as_deref(), Some("main"));
        assert!(worktrees[0].is_main);
    }

    #[gpui::test]
    async fn wt_ext_create_worktree_adds_entry_with_branch_name(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main"]);
        let repository = wt_ext_repository(&fs, "/code/app").await;
        let request = new_branch_request("/code/trees/feature", "feature", "refs/heads/main");
        let created = create_worktree(&repository, &request).await.unwrap();
        assert_eq!(created, PathBuf::from("/code/trees/feature"));
        let worktrees = list_worktrees(repository.repository.as_ref())
            .await
            .unwrap();
        assert!(worktrees.iter().any(|entry| {
            entry.path == Path::new("/code/trees/feature")
                && entry.branch.as_deref() == Some("feature")
                && !entry.is_main
        }));
    }

    #[gpui::test]
    async fn wt_ext_create_two_worktrees_lists_both(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main"]);
        let repository = wt_ext_repository(&fs, "/code/app").await;
        for (index, name) in ["one", "two"].into_iter().enumerate() {
            let path = format!("/code/trees/{index}-{name}");
            let request = new_branch_request(&path, name, "refs/heads/main");
            assert_eq!(
                create_worktree(&repository, &request).await.unwrap(),
                PathBuf::from(&path)
            );
        }
        let worktrees = list_worktrees(repository.repository.as_ref())
            .await
            .unwrap();
        assert_eq!(worktrees.len(), 3);
        let names: Vec<_> = worktrees
            .iter()
            .filter_map(|entry| entry.branch.clone())
            .collect();
        assert!(names.contains(&"one".to_string()));
        assert!(names.contains(&"two".to_string()));
        assert!(names.contains(&"main".to_string()));
    }

    #[gpui::test]
    async fn wt_ext_duplicate_worktree_path_is_rejected(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main"]);
        let repository = wt_ext_repository(&fs, "/code/app").await;
        let request = new_branch_request("/code/trees/same", "same", "refs/heads/main");
        create_worktree(&repository, &request).await.unwrap();
        let error = create_worktree(&repository, &request).await.unwrap_err();
        let message = format!("{error:#}");
        assert!(message.contains("already exists"), "{message}");
        assert!(message.contains("/code/trees/same"), "{message}");
    }

    #[gpui::test]
    async fn wt_ext_existing_branch_worktree_has_that_branch(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main", "topic"]);
        let repository = wt_ext_repository(&fs, "/code/app").await;
        let request = NewWorktreeRequest {
            repository: PathBuf::from("/code/app"),
            path: PathBuf::from("/code/trees/topic"),
            branch: WorktreeBranch::Existing {
                name: "topic".to_string(),
            },
        };
        create_worktree(&repository, &request).await.unwrap();
        let worktrees = list_worktrees(repository.repository.as_ref())
            .await
            .unwrap();
        assert!(worktrees.iter().any(|entry| {
            entry.path == Path::new("/code/trees/topic") && entry.branch.as_deref() == Some("topic")
        }));
    }

    #[gpui::test]
    async fn wt_ext_missing_existing_branch_reports_branch_name(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main"]);
        let repository = wt_ext_repository(&fs, "/code/app").await;
        let request = NewWorktreeRequest {
            repository: PathBuf::from("/code/app"),
            path: PathBuf::from("/code/trees/nope"),
            branch: WorktreeBranch::Existing {
                name: "nope".to_string(),
            },
        };
        let error = create_worktree(&repository, &request).await.unwrap_err();
        assert!(
            format!("{error:#}").contains("creating the worktree of branch nope"),
            "{error:#}"
        );
    }

    #[gpui::test]
    async fn wt_ext_remote_tracking_branch_is_created_locally(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main", "origin/feature/x"]);
        let repository = wt_ext_repository(&fs, "/code/app").await;
        let request = NewWorktreeRequest {
            repository: PathBuf::from("/code/app"),
            path: PathBuf::from("/code/trees/x"),
            branch: WorktreeBranch::Tracking {
                remote: RemoteBranchName::parse("origin/feature/x").unwrap(),
            },
        };
        create_worktree(&repository, &request).await.unwrap();
        let branches = repository.repository.branches().await.unwrap();
        assert!(
            branches
                .branches
                .iter()
                .any(|branch| branch.name() == "feature/x")
        );
    }

    #[gpui::test]
    async fn wt_ext_form_backend_anchors_on_main_worktree(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/code/app",
            json!({".git": {}, "packages": {"web": {"index.ts": ""}}}),
        )
        .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main"]);
        let repository = wt_ext_repository(&fs, "/code/app/packages/web").await;
        let request = new_branch_request("/code/trees/backend", "backend", "refs/heads/main");
        create_worktree(&repository, &request).await.unwrap();
        let backend = FolderWorktreeFormBackend {
            fs: fs.clone(),
            git_binary: None,
        };
        let refs = cx
            .update(|cx| {
                backend.load_refs(
                    &WorktreeFormRepository::new(PathBuf::from("/code/app/packages/web")),
                    cx,
                )
            })
            .await
            .unwrap();
        assert_eq!(refs.anchor_path, PathBuf::from("/code/app"));
        assert!(refs.worktrees.iter().any(|worktree| worktree.is_main));
        assert!(
            refs.worktrees
                .iter()
                .any(|worktree| !worktree.is_main
                    && worktree.path == Path::new("/code/trees/backend"))
        );
    }

    #[gpui::test]
    async fn wt_ext_form_backend_lists_branches_created_by_worktree(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main"]);
        let repository = wt_ext_repository(&fs, "/code/app").await;
        let request = new_branch_request("/code/trees/new", "new-branch", "refs/heads/main");
        create_worktree(&repository, &request).await.unwrap();
        let backend = FolderWorktreeFormBackend {
            fs: fs.clone(),
            git_binary: None,
        };
        let refs = cx
            .update(|cx| {
                backend.load_refs(&WorktreeFormRepository::new(PathBuf::from("/code/app")), cx)
            })
            .await
            .unwrap();
        let mut names: Vec<_> = refs
            .branches
            .iter()
            .map(|branch| branch.name().to_string())
            .collect();
        names.sort();
        assert!(names.contains(&"main".to_string()));
        assert!(names.contains(&"new-branch".to_string()));
    }

    #[gpui::test]
    async fn wt_ext_session_directory_with_empty_relative_folder_is_worktree(
        cx: &mut TestAppContext,
    ) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        let repository = repository_for_folder(fs.as_ref(), Path::new("/code/app"), None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            session_directory(&repository, Path::new("/code/trees/one")),
            PathBuf::from("/code/trees/one")
        );
    }

    #[gpui::test]
    async fn wt_ext_session_directory_with_relative_folder_joins_it(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/code/app",
            json!({".git": {}, "packages": {"web": {"index.ts": ""}}}),
        )
        .await;
        let repository =
            repository_for_folder(fs.as_ref(), Path::new("/code/app/packages/web"), None)
                .await
                .unwrap()
                .unwrap();
        assert_eq!(
            session_directory(&repository, Path::new("/code/trees/one")),
            PathBuf::from("/code/trees/one/packages/web")
        );
    }

    #[test]
    fn orphaned_worktree_path_is_none_when_another_session_works_in_it() {
        let worktree = Path::new("/tmp/repo/worktrees/feature-a");
        for other in [
            "/tmp/repo/worktrees/feature-a",
            "/tmp/repo/worktrees/feature-a/",
            "/tmp/repo/worktrees/feature-a/nested",
        ] {
            assert_eq!(
                orphaned_worktree_path(worktree, &[PathBuf::from(other)], &[]),
                None,
                "{other}"
            );
        }
    }

    #[test]
    fn orphaned_worktree_path_compares_trailing_separators() {
        let with_separator = Path::new("/tmp/repo/worktrees/feature-a/");
        assert_eq!(
            orphaned_worktree_path(
                with_separator,
                &[PathBuf::from("/tmp/repo/worktrees/feature-a")],
                &[],
            ),
            None
        );
    }

    #[test]
    fn orphaned_worktree_path_is_none_when_a_project_folder_is_in_it() {
        let worktree = Path::new("/tmp/repo/worktrees/feature-a");
        for project in [
            "/tmp/repo/worktrees/feature-a/",
            "/tmp/repo/worktrees/feature-a/packages/app",
        ] {
            assert_eq!(
                orphaned_worktree_path(worktree, &[], &[PathBuf::from(project)]),
                None,
                "{project}"
            );
        }
        assert_eq!(
            orphaned_worktree_path(
                worktree,
                &[],
                &[
                    PathBuf::from("/tmp/repo"),
                    PathBuf::from("/tmp/repo/worktrees/feature-a-2"),
                ],
            ),
            Some(worktree.to_path_buf())
        );
    }

    #[test]
    fn orphaned_worktree_path_ignores_other_worktrees() {
        let worktree = Path::new("/tmp/repo/worktrees/feature-a");
        assert_eq!(
            orphaned_worktree_path(
                worktree,
                &[
                    PathBuf::from("/tmp/repo/worktrees/feature-a-2"),
                    PathBuf::from("/tmp/repo/worktrees/feature-b"),
                ],
                &[],
            ),
            Some(worktree.to_path_buf())
        );
        assert_eq!(
            orphaned_worktree_path(worktree, &[], &[]),
            Some(worktree.to_path_buf())
        );
    }
}
