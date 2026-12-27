#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 6725 lines")
)]
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use collections::{HashMap, HashSet};
use db::kvp::KeyValueStore;
use editor::{Editor, EditorEvent};
use fs::Fs;
use futures::StreamExt as _;
use fuzzy::StringMatchCandidate;
use git::repository::{Branch, CreateWorktreeTarget, UpstreamTracking, Worktree as GitWorktree};
use gpui::{
    Action, AnyElement, App, AppContext as _, ClickEvent, Context, DismissEvent, Entity,
    EventEmitter, FocusHandle, Focusable, PathPromptOptions, SharedString, Subscription, Task,
    WeakEntity, Window, actions,
};
use picker::{Picker, PickerDelegate, PickerEditorPosition};
use project::Project;
use project::git_store::{Repository, worktrees_directory_for_repo};
use project::project_settings::ProjectSettings;
use serde::{Deserialize, Serialize};
use settings::Settings as _;
use ui::{
    ContextMenu, DialogButton, DialogWidth, HighlightedLabel, ListItem, ListItemSpacing,
    LoadingGate, Modal, ModalFooter, ModalHeader, PopoverMenu, Section, ToggleButtonGroup,
    ToggleButtonGroupStyle, ToggleButtonSimple, Tooltip, prelude::*,
};
use util::ResultExt as _;
use util::paths::{PathExt as _, PathStyle};
use workspace::{ModalView, Workspace, dock::DockPosition};
use zed_actions::NewWorktreeBranchTarget;

use crate::notifications::show_error_toast;
use crate::worktree_service::RemoteBranchName;

#[cfg(test)]
mod deep_tests;

actions!(
    git,
    [
        /// Opens the New Worktree dialog: choose the repository, a new or an existing branch, and
        /// where the worktree's folder goes.
        NewWorktree
    ]
);

/// The last location and mode used for a repository, keyed by its main worktree.
const REMEMBERED_CHOICES_KEY_PREFIX: &str = "git_worktree_form:";
const RECENT_REPOSITORIES_KEY: &str = "git_worktree_recent_repositories";
const MAX_RECENT_REPOSITORIES: usize = 10;
/// Filtering a list this long waits for typing to pause, so every keystroke does not start a
/// fuzzy match over all of it.
const FILTER_DEBOUNCE_THRESHOLD: usize = 2_000;
pub const FILTER_DEBOUNCE: Duration = Duration::from_millis(60);
const MAX_FILTER_MATCHES: usize = 5_000;
const LABEL_COLUMN_WIDTH: f32 = 6.5;
const BRANCH_LIST_HEIGHT: f32 = 13.;
const INVALID_FOLDER_CHARACTERS: [char; 3] = ['/', '\\', ':'];
const INVALID_REF_CHARACTERS: [char; 9] = [' ', '~', '^', ':', '?', '*', '[', '\\', '\x7f'];

/// A repository the form can create a worktree in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeFormRepository {
    pub name: SharedString,
    pub work_directory: PathBuf,
}

impl WorktreeFormRepository {
    pub fn new(work_directory: PathBuf) -> Self {
        let name = work_directory
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| work_directory.to_string_lossy().to_string());
        Self {
            name: name.into(),
            work_directory,
        }
    }
}

/// What a repository holds that the form offers, read when the repository is chosen.
#[derive(Clone, Debug, Default)]
pub struct RepositoryRefs {
    pub branches: Vec<Branch>,
    pub worktrees: Vec<GitWorktree>,
    /// The default branch, e.g. `origin/main`, or `main` without a remote one.
    pub default_branch: Option<SharedString>,
    /// The main worktree: linked worktrees of one repository share its location and choices.
    pub anchor_path: PathBuf,
}

/// Reads [`RepositoryRefs`]: Flint asks the project's repositories, the Agents Window opens
/// repositories by path.
pub trait WorktreeFormBackend {
    fn load_refs(
        &self,
        repository: &WorktreeFormRepository,
        cx: &mut App,
    ) -> Task<Result<RepositoryRefs>>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchMode {
    #[default]
    New,
    Existing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefKind {
    Local,
    Remote(RemoteBranchName),
    /// A ref the lists do not hold, such as the tag of New Worktree from 'v1.0'.
    Other {
        git_ref: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchEntry {
    /// `main` for a local branch, `origin/main` for a remote one.
    pub name: SharedString,
    pub kind: RefKind,
    pub is_head: bool,
    pub is_default: bool,
    /// The worktree a local branch is checked out in; git keeps a branch in one worktree.
    pub checked_out_at: Option<PathBuf>,
    pub upstream: Option<RemoteBranchName>,
}

impl BranchEntry {
    fn git_ref(&self) -> String {
        match &self.kind {
            RefKind::Local => format!("refs/heads/{}", self.name),
            RefKind::Remote(_) => format!("refs/remotes/{}", self.name),
            RefKind::Other { git_ref } => git_ref.clone(),
        }
    }

    /// The local branch a worktree of this entry checks out.
    fn local_branch_name(&self) -> &str {
        match &self.kind {
            RefKind::Remote(remote) => &remote.branch_name,
            RefKind::Local | RefKind::Other { .. } => &self.name,
        }
    }

    pub fn is_remote(&self) -> bool {
        matches!(self.kind, RefKind::Remote(_))
    }

    /// The note at the end of the branch's row: the worktree it is checked out in comes before
    /// being the current or the default branch.
    fn badge(&self) -> Option<SharedString> {
        if let Some(path) = &self.checked_out_at {
            Some(
                format!(
                    "in {}",
                    path.file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string())
                )
                .into(),
            )
        } else if self.is_head {
            Some(SharedString::new_static("current"))
        } else if self.is_default {
            Some(SharedString::new_static("default"))
        } else {
            None
        }
    }
}

/// A repository's refs, sorted and indexed for the form off the main thread.
#[derive(Debug)]
pub struct LoadedRefs {
    pub anchor_path: PathBuf,
    /// Bases for a new branch: local branches, then remote ones.
    pub bases: Arc<[BranchEntry]>,
    /// Branches to check out: local branches and the remote branches with no local twin.
    pub checkouts: Arc<[BranchEntry]>,
    base_candidates: Arc<[StringMatchCandidate]>,
    checkout_candidates: Arc<[StringMatchCandidate]>,
    local_names: HashSet<String>,
    remote_names: HashSet<String>,
    worktree_paths: HashSet<PathBuf>,
    default_base: Option<usize>,
}

impl LoadedRefs {
    pub fn new(refs: RepositoryRefs) -> Self {
        let RepositoryRefs {
            branches,
            worktrees,
            default_branch,
            anchor_path,
        } = refs;
        let checked_out: HashMap<String, PathBuf> = worktrees
            .iter()
            .filter(|worktree| !worktree.is_bare)
            .filter_map(|worktree| {
                let ref_name = worktree.ref_name.as_ref()?;
                let branch = ref_name.strip_prefix("refs/heads/")?;
                Some((branch.to_string(), worktree.path.clone()))
            })
            .collect();
        let worktree_paths = worktrees
            .iter()
            .map(|worktree| worktree.path.clone())
            .collect();

        let mut locals = Vec::new();
        let mut remotes = Vec::new();
        for branch in &branches {
            let name = branch.name();
            if branch.is_remote() {
                // `origin/HEAD` points at the default branch, which is listed itself.
                let Some(remote) = RemoteBranchName::from_branch(branch) else {
                    continue;
                };
                if remote.branch_name == "HEAD" {
                    continue;
                }
                let is_default = default_branch.as_deref() == Some(name);
                remotes.push((
                    branch.priority_key().1,
                    BranchEntry {
                        name: name.to_string().into(),
                        kind: RefKind::Remote(remote),
                        is_head: false,
                        is_default,
                        checked_out_at: None,
                        upstream: None,
                    },
                ));
            } else {
                let checked_out_at = checked_out.get(name).cloned();
                locals.push((
                    branch.priority_key().1,
                    BranchEntry {
                        name: name.to_string().into(),
                        kind: RefKind::Local,
                        is_head: branch.is_head,
                        is_default: false,
                        checked_out_at,
                        upstream: tracked_remote_upstream(branch),
                    },
                ));
            }
        }
        if !remotes.iter().any(|(_, entry)| entry.is_default)
            && let Some(default_branch) = default_branch.as_deref()
            && let Some((_, entry)) = locals
                .iter_mut()
                .find(|(_, entry)| entry.name.as_ref() == default_branch)
        {
            entry.is_default = true;
        }
        // The current branch first, then the most recently committed to, so the branches that
        // matter come first even among thousands.
        locals.sort_by(|(left_time, left), (right_time, right)| {
            right
                .is_head
                .cmp(&left.is_head)
                .then_with(|| right_time.cmp(left_time))
                .then_with(|| left.name.cmp(&right.name))
        });
        remotes.sort_by(|(left_time, left), (right_time, right)| {
            right
                .is_default
                .cmp(&left.is_default)
                .then_with(|| right_time.cmp(left_time))
                .then_with(|| left.name.cmp(&right.name))
        });
        let local_names: HashSet<String> = locals
            .iter()
            .map(|(_, entry)| entry.name.to_string())
            .collect();
        let remote_names: HashSet<String> = remotes
            .iter()
            .map(|(_, entry)| entry.name.to_string())
            .collect();

        let bases: Arc<[BranchEntry]> = locals
            .iter()
            .chain(remotes.iter())
            .map(|(_, entry)| entry.clone())
            .collect();
        let checkouts: Arc<[BranchEntry]> = locals
            .iter()
            .chain(
                remotes
                    .iter()
                    .filter(|(_, entry)| !local_names.contains(entry.local_branch_name())),
            )
            .map(|(_, entry)| entry.clone())
            .collect();
        let default_base = bases
            .iter()
            .position(|entry| entry.is_default)
            .or_else(|| bases.iter().position(|entry| entry.is_head))
            .or_else(|| (!bases.is_empty()).then_some(0));

        Self {
            anchor_path,
            base_candidates: candidates(&bases),
            checkout_candidates: candidates(&checkouts),
            bases,
            checkouts,
            local_names,
            remote_names,
            worktree_paths,
            default_base,
        }
    }

    pub fn entries(&self, mode: BranchMode) -> &Arc<[BranchEntry]> {
        match mode {
            BranchMode::New => &self.bases,
            BranchMode::Existing => &self.checkouts,
        }
    }

    fn candidates(&self, mode: BranchMode) -> &Arc<[StringMatchCandidate]> {
        match mode {
            BranchMode::New => &self.base_candidates,
            BranchMode::Existing => &self.checkout_candidates,
        }
    }

    pub fn default_base(&self) -> Option<&BranchEntry> {
        self.default_base.and_then(|index| self.bases.get(index))
    }

    /// What Existing Branch starts on: the first branch no worktree has checked out.
    pub fn default_checkout(&self) -> Option<&BranchEntry> {
        self.checkouts
            .iter()
            .find(|entry| entry.checked_out_at.is_none())
            .or_else(|| self.checkouts.first())
    }

    fn find(&self, mode: BranchMode, name: &str) -> Option<&BranchEntry> {
        self.entries(mode)
            .iter()
            .find(|entry| entry.name.as_ref() == name)
    }

    /// The entry Existing Branch offers for `name`: a remote branch whose local twin exists is
    /// checked out as that local branch.
    fn find_checkout(&self, name: &str) -> Option<&BranchEntry> {
        self.find(BranchMode::Existing, name).or_else(|| {
            let remote = self.find(BranchMode::New, name)?;
            self.find(BranchMode::Existing, remote.local_branch_name())
        })
    }
}

pub(crate) fn tracked_remote_upstream(branch: &Branch) -> Option<RemoteBranchName> {
    let upstream = branch.upstream.as_ref()?;
    if branch.is_remote() || upstream.tracking.is_gone() {
        return None;
    }
    RemoteBranchName::from_upstream(upstream)
}

pub(crate) fn upstream_ahead_of(branches: &[Branch], local_ref: &str) -> Option<String> {
    let upstream = branches
        .iter()
        .find(|branch| !branch.is_remote() && branch.ref_name.as_ref() == local_ref)?
        .upstream
        .as_ref()?;
    match upstream.tracking {
        UpstreamTracking::Tracked(status) if status.ahead == 0 && status.behind > 0 => {
            Some(upstream.ref_name.to_string())
        }
        UpstreamTracking::Tracked(_) | UpstreamTracking::Gone => None,
    }
}

fn candidates(entries: &[BranchEntry]) -> Arc<[StringMatchCandidate]> {
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| StringMatchCandidate::new(index, &entry.name))
        .collect()
}

/// `git check-ref-format --branch`: the names git refuses for a branch.
pub fn is_valid_branch_name(name: &str) -> bool {
    if name.is_empty()
        || name == "@"
        || name == "HEAD"
        || name.starts_with('-')
        || name.starts_with('/')
        || name.ends_with('/')
        || name.ends_with('.')
        || name.contains("..")
        || name.contains("//")
        || name.contains("@{")
        || name.chars().any(|character| {
            // Git refuses bytes below 0x20 only, so C1 controls like U+0085 are allowed.
            character.is_ascii_control() || INVALID_REF_CHARACTERS.contains(&character)
        })
    {
        return false;
    }
    name.split('/')
        .all(|component| !component.starts_with('.') && !component.ends_with(".lock"))
}

/// Why `name` cannot be the new branch, in IntelliJ's words for the conflicts it checks.
pub fn new_branch_problem(name: &str, refs: &LoadedRefs) -> Option<String> {
    if name.is_empty() {
        return Some("Specify name for the new branch".to_string());
    }
    if name.eq_ignore_ascii_case("HEAD") {
        return Some("HEAD is a reserved keyword".to_string());
    }
    if !is_valid_branch_name(name) {
        return Some(format!("{name} is not a valid branch name"));
    }
    if refs.local_names.contains(name) {
        return Some(format!(
            "Branch {name} already exists; choose Existing Branch to check it out"
        ));
    }
    if refs.remote_names.contains(name) {
        return Some(format!(
            "Branch name {name} conflicts with remote branch with the same name"
        ));
    }
    let directory = format!("{name}/");
    if refs
        .local_names
        .iter()
        .any(|local| local.starts_with(&directory))
    {
        return Some(format!(
            "Branch name {name} conflicts with local branch directory with the same name"
        ));
    }
    if let Some(branch) = name
        .match_indices('/')
        .map(|(index, _)| &name[..index])
        .find(|ancestor| refs.local_names.contains(*ancestor))
    {
        return Some(format!(
            "Branch name {name} conflicts with local branch {branch}"
        ));
    }
    None
}

pub fn folder_name_problem(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("Specify the name of the worktree folder".to_string());
    }
    if name == "." || name == ".." {
        return Some(format!("{name} cannot be a folder name"));
    }
    if name.contains(INVALID_FOLDER_CHARACTERS) {
        return Some("The folder name cannot contain /, \\ or :".to_string());
    }
    None
}

/// IntelliJ names a worktree's folder after its branch, with the characters a file name can't
/// hold (and whitespace) replaced by `_` (`sanitizeFileName`).
pub fn worktree_folder_name(branch: &str) -> String {
    let sanitized = branch
        .chars()
        .map(|character| {
            if character.is_whitespace() || INVALID_FOLDER_CHARACTERS.contains(&character) {
                '_'
            } else {
                character
            }
        })
        .collect::<String>();
    let trimmed = sanitized.trim_end_matches(['-', '_', '.']);
    if trimmed.is_empty() {
        "worktree".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Turns the typed location into an absolute path: `~` is the home directory, and `.` and `..`
/// are resolved so the preview shows where git will put the folder.
pub fn resolve_location(input: &str) -> Result<PathBuf, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Specify where to put the worktree".to_string());
    }
    let expanded = if input == "~" {
        util::paths::home_dir().clone()
    } else if let Some(rest) = input.strip_prefix("~/") {
        util::paths::home_dir().join(rest)
    } else {
        PathBuf::from(input)
    };
    if !expanded.is_absolute() {
        return Err("The location must be an absolute path".to_string());
    }
    let mut resolved = PathBuf::new();
    for component in expanded.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            other => resolved.push(other),
        }
    }
    Ok(resolved)
}

/// Where `git.worktree_directory` puts the worktrees of the repository at `anchor_path`.
pub fn default_location(anchor_path: &Path, cx: &App) -> Option<PathBuf> {
    let setting = &ProjectSettings::get_global(cx).git.worktree_directory;
    worktrees_directory_for_repo(anchor_path, setting, PathStyle::local()).log_err()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathStatus {
    Checking,
    Available,
    NotEmpty,
    NotADirectory,
    /// The path does not exist, and this file stands where one of its folders must go.
    UnderAFile(PathBuf),
    Unreadable(String),
}

/// Whether git can put a worktree at `path`: it must not exist, or be an empty directory.
pub async fn check_worktree_path(fs: &dyn Fs, path: &Path) -> PathStatus {
    match fs.metadata(path).await {
        // A missing path below a file reads as missing too, yet git cannot make its folders.
        Ok(None) => {
            for ancestor in path.ancestors().skip(1) {
                match fs.metadata(ancestor).await {
                    Ok(None) => {}
                    Ok(Some(metadata)) if !metadata.is_dir => {
                        return PathStatus::UnderAFile(ancestor.to_path_buf());
                    }
                    Ok(Some(_)) => break,
                    Err(error) => return PathStatus::Unreadable(format!("{error:#}")),
                }
            }
            PathStatus::Available
        }
        Ok(Some(metadata)) if !metadata.is_dir => PathStatus::NotADirectory,
        Ok(Some(_)) => match fs.read_dir(path).await {
            Ok(mut entries) => {
                if entries.next().await.is_some() {
                    PathStatus::NotEmpty
                } else {
                    PathStatus::Available
                }
            }
            Err(error) => PathStatus::Unreadable(format!("{error:#}")),
        },
        Err(error) => PathStatus::Unreadable(format!("{error:#}")),
    }
}

/// Where the worktree goes, when the location and the folder name make a path.
fn worktree_path_for(location: Result<PathBuf, String>, folder_name: &str) -> Option<PathBuf> {
    if folder_name_problem(folder_name).is_some() {
        return None;
    }
    Some(location.ok()?.join(folder_name))
}

/// What is wrong with the folder or the location, given what the disk check found at the path.
fn location_problem_for(
    folder_name: &str,
    location: Result<PathBuf, String>,
    worktree_paths: Option<&HashSet<PathBuf>>,
    path_status: &PathStatus,
) -> Option<String> {
    if let Some(problem) = folder_name_problem(folder_name) {
        return Some(problem);
    }
    let path = match location {
        Ok(location) => location.join(folder_name),
        Err(problem) => return Some(problem),
    };
    if worktree_paths.is_some_and(|paths| paths.contains(&path)) {
        return Some(format!("A worktree already exists at {}", path.display()));
    }
    match path_status {
        PathStatus::Checking | PathStatus::Available => None,
        PathStatus::NotEmpty => Some(format!(
            "{} already exists and is not empty",
            path.display()
        )),
        PathStatus::NotADirectory => Some(format!("{} is a file", path.display())),
        PathStatus::UnderAFile(file) => Some(format!("{} is a file", file.display())),
        PathStatus::Unreadable(error) => Some(format!("Cannot read {}: {error}", path.display())),
    }
}

/// The branch part of the form: the typed name and the base of a new branch, or the branch to
/// check out.
#[derive(Clone, Debug)]
struct BranchChoice<'a> {
    mode: BranchMode,
    new_branch_name: String,
    base: Option<&'a BranchEntry>,
    checkout: Option<&'a BranchEntry>,
}

fn branch_problem_for(choice: &BranchChoice<'_>, refs: &LoadedRefs) -> Option<String> {
    match choice.mode {
        BranchMode::New => {
            if let Some(problem) = new_branch_problem(&choice.new_branch_name, refs) {
                return Some(problem);
            }
            if choice.base.is_none() {
                return Some("Choose the branch to base the new one on".to_string());
            }
            None
        }
        BranchMode::Existing => {
            let Some(entry) = choice.checkout else {
                return Some("Choose the branch to check out".to_string());
            };
            if entry.is_head {
                return Some(format!("{} is checked out in this worktree", entry.name));
            }
            entry.checked_out_at.as_ref().map(|path| {
                format!(
                    "{} is checked out in {}",
                    entry.name,
                    path.compact().display()
                )
            })
        }
    }
}

/// The branch a valid form asks for: a remote branch with no local twin gets a local branch
/// tracking it, one with a twin checks the twin out.
fn worktree_branch(choice: &BranchChoice<'_>, refs: &LoadedRefs) -> Result<WorktreeBranch, String> {
    match choice.mode {
        BranchMode::New => {
            let base = choice
                .base
                .ok_or_else(|| "Choose the branch to base the new one on".to_string())?;
            Ok(WorktreeBranch::New {
                name: choice.new_branch_name.clone(),
                base_ref: base.git_ref(),
                base_remote: match &base.kind {
                    RefKind::Remote(remote) => Some(remote.clone()),
                    RefKind::Local => base.upstream.clone(),
                    RefKind::Other { .. } => None,
                },
            })
        }
        BranchMode::Existing => {
            let entry = choice
                .checkout
                .ok_or_else(|| "Choose the branch to check out".to_string())?;
            Ok(match &entry.kind {
                RefKind::Remote(remote) if !refs.local_names.contains(&remote.branch_name) => {
                    WorktreeBranch::Tracking {
                        remote: remote.clone(),
                    }
                }
                RefKind::Remote(remote) => WorktreeBranch::Existing {
                    name: remote.branch_name.clone(),
                },
                RefKind::Local | RefKind::Other { .. } => WorktreeBranch::Existing {
                    name: entry.name.to_string(),
                },
            })
        }
    }
}

/// The folder the form names after the branch until the user types their own.
fn suggested_folder_name(choice: &BranchChoice<'_>) -> String {
    let branch = match choice.mode {
        BranchMode::New => choice.new_branch_name.as_str(),
        BranchMode::Existing => choice
            .checkout
            .map(BranchEntry::local_branch_name)
            .unwrap_or_default(),
    };
    if branch.is_empty() {
        String::new()
    } else {
        worktree_folder_name(branch)
    }
}

/// What the form remembers for the repository: a location only when it differs from the
/// default.
fn choices_to_remember(
    location: Option<PathBuf>,
    default_location: Option<PathBuf>,
    mode: BranchMode,
) -> RememberedChoices {
    RememberedChoices {
        location: location
            .filter(|location| Some(location) != default_location.as_ref())
            .map(|location| location.to_string_lossy().to_string()),
        mode: Some(mode),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RememberedChoices {
    /// Kept only when it differs from `git.worktree_directory`, so a later change of the setting
    /// still applies to repositories that never had their own location.
    pub location: Option<String>,
    pub mode: Option<BranchMode>,
}

fn remembered_choices_key(anchor_path: &Path) -> String {
    format!("{REMEMBERED_CHOICES_KEY_PREFIX}{}", anchor_path.display())
}

pub fn remembered_choices(anchor_path: &Path, cx: &App) -> RememberedChoices {
    KeyValueStore::global(cx)
        .read_kvp(&remembered_choices_key(anchor_path))
        .log_err()
        .flatten()
        .and_then(|value| serde_json::from_str(&value).log_err())
        .unwrap_or_default()
}

fn remember_choices(anchor_path: &Path, choices: &RememberedChoices, cx: &App) {
    let Some(value) = serde_json::to_string(choices).log_err() else {
        return;
    };
    let key = remembered_choices_key(anchor_path);
    let store = KeyValueStore::global(cx);
    db::write_and_log(cx, move || async move { store.write_kvp(key, value).await });
}

/// The repositories worktrees were last created in, newest first.
pub fn recent_repositories(cx: &App) -> Vec<PathBuf> {
    KeyValueStore::global(cx)
        .read_kvp(RECENT_REPOSITORIES_KEY)
        .log_err()
        .flatten()
        .and_then(|value| serde_json::from_str::<Vec<PathBuf>>(&value).log_err())
        .unwrap_or_default()
}

/// `recent` with `repository` moved to the front, keeping the newest few.
fn with_recent_repository(mut recent: Vec<PathBuf>, repository: &Path) -> Vec<PathBuf> {
    recent.retain(|path| path != repository);
    recent.insert(0, repository.to_path_buf());
    recent.truncate(MAX_RECENT_REPOSITORIES);
    recent
}

fn remember_recent_repository(repository: &Path, cx: &App) {
    let recent = with_recent_repository(recent_repositories(cx), repository);
    let Some(value) = serde_json::to_string(&recent).log_err() else {
        return;
    };
    let store = KeyValueStore::global(cx);
    db::write_and_log(cx, move || async move {
        store
            .write_kvp(RECENT_REPOSITORIES_KEY.to_string(), value)
            .await
    });
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorktreeBranch {
    /// A new branch starting at `base_ref`.
    New {
        name: String,
        base_ref: String,
        base_remote: Option<RemoteBranchName>,
    },
    /// A local branch, checked out as it is.
    Existing { name: String },
    /// A remote branch with no local twin: a local branch of the same name that tracks it.
    Tracking { remote: RemoteBranchName },
}

/// What the form asks for once everything in it is valid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewWorktreeRequest {
    /// The work directory of the chosen repository.
    pub repository: PathBuf,
    pub path: PathBuf,
    pub branch: WorktreeBranch,
}

impl NewWorktreeRequest {
    pub fn branch_name(&self) -> &str {
        match &self.branch {
            WorktreeBranch::New { name, .. } | WorktreeBranch::Existing { name } => name,
            WorktreeBranch::Tracking { remote } => &remote.branch_name,
        }
    }

    pub fn target(&self) -> CreateWorktreeTarget {
        match &self.branch {
            WorktreeBranch::New { name, base_ref, .. } => CreateWorktreeTarget::NewBranch {
                branch_name: name.clone(),
                base_sha: Some(base_ref.clone()),
            },
            WorktreeBranch::Existing { name } => CreateWorktreeTarget::ExistingBranch {
                branch_name: name.clone(),
            },
            WorktreeBranch::Tracking { remote } => CreateWorktreeTarget::NewBranch {
                branch_name: remote.branch_name.clone(),
                base_sha: Some(format!("refs/remotes/{}", remote.display_name())),
            },
        }
    }

    /// The branch and the upstream to set once the worktree exists. Worktrees are added without
    /// tracking, so it is set explicitly.
    pub fn upstream(&self) -> Option<(String, String)> {
        match &self.branch {
            WorktreeBranch::Tracking { remote } => {
                Some((remote.branch_name.clone(), remote.display_name()))
            }
            WorktreeBranch::New { .. } | WorktreeBranch::Existing { .. } => None,
        }
    }

    pub fn with_fresh_base(mut self, branches: &[Branch]) -> Self {
        if let WorktreeBranch::New { base_ref, .. } = &mut self.branch
            && let Some(upstream) = upstream_ahead_of(branches, base_ref)
        {
            *base_ref = upstream;
        }
        self
    }

    pub(crate) fn local_base_ref(&self) -> Option<&str> {
        match &self.branch {
            WorktreeBranch::New { base_ref, .. } => base_ref
                .starts_with("refs/heads/")
                .then_some(base_ref.as_str()),
            WorktreeBranch::Existing { .. } | WorktreeBranch::Tracking { .. } => None,
        }
    }

    /// The remote to fetch first, so a worktree based on a remote branch starts from its tip.
    pub fn remote_to_fetch(&self) -> Option<&RemoteBranchName> {
        match &self.branch {
            WorktreeBranch::New { base_remote, .. } => base_remote.as_ref(),
            WorktreeBranch::Tracking { remote } => Some(remote),
            WorktreeBranch::Existing { .. } => None,
        }
    }

    /// The same request in the terms of the `git::CreateWorktree` action.
    pub fn branch_target(&self) -> NewWorktreeBranchTarget {
        match self.remote_to_fetch() {
            Some(remote) => NewWorktreeBranchTarget::RemoteBranch {
                remote_name: remote.remote_name.clone(),
                branch_name: remote.branch_name.clone(),
            },
            None => NewWorktreeBranchTarget::ExistingBranch {
                name: self.branch_name().to_string(),
            },
        }
    }

    pub fn folder_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| self.branch_name().to_string())
    }
}

/// How a caller opens the form already filled in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewWorktreePrefill {
    /// The work directory of the repository to start on.
    pub repository: Option<PathBuf>,
    pub mode: Option<BranchMode>,
    /// New Branch: the name of the new branch.
    pub branch_name: Option<String>,
    /// New Branch: the base; Existing Branch: the branch to check out. A name the lists hold
    /// (`main`, `origin/main`), or a full ref such as `refs/tags/v1.0`.
    pub git_ref: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewWorktreeFormEvent {
    Submit {
        request: NewWorktreeRequest,
        in_new_window: bool,
    },
    /// The chosen branch is checked out in this worktree, which is opened instead.
    OpenWorktree(PathBuf),
    RepositoryChanged(WorktreeFormRepository),
    Dismissed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormField {
    Name,
    BranchList,
    Folder,
    Location,
}

#[derive(Debug)]
enum RefsState {
    NoRepository,
    Loading,
    Loaded(Arc<LoadedRefs>),
    Failed(SharedString),
}

impl RefsState {
    /// The refs, or why the form cannot ask for a worktree before they are read.
    fn loaded(&self) -> Result<&Arc<LoadedRefs>, String> {
        match self {
            RefsState::Loaded(refs) => Ok(refs),
            RefsState::Loading => Err("Loading branches…".to_string()),
            RefsState::Failed(error) => Err(format!("Cannot read the branches: {error}")),
            RefsState::NoRepository => Err("Choose a repository".to_string()),
        }
    }
}

/// The fields of a new worktree: repository, branch, folder and location. Hosts give it a surface
/// and act on its [`NewWorktreeFormEvent`]s.
pub struct NewWorktreeForm {
    backend: Rc<dyn WorktreeFormBackend>,
    fs: Arc<dyn Fs>,
    repositories: Vec<WorktreeFormRepository>,
    repository: Option<WorktreeFormRepository>,
    refs: RefsState,
    mode: BranchMode,
    branch_name_editor: Entity<Editor>,
    folder_name_editor: Entity<Editor>,
    location_editor: Entity<Editor>,
    branch_list: Entity<Picker<BranchListDelegate>>,
    /// The list's choice in each mode, so switching back keeps it.
    chosen_base: Option<BranchEntry>,
    chosen_checkout: Option<BranchEntry>,
    /// The folder follows the branch until the user names it.
    folder_name_is_custom: bool,
    location_is_custom: bool,
    /// What the form last filled the folder and the location with itself.
    auto_folder_name: String,
    auto_location: String,
    prefill: Option<NewWorktreePrefill>,
    mode_chosen_while_loading: bool,
    path_status: PathStatus,
    loading: LoadingGate,
    load_generation: usize,
    _load_refs: Task<()>,
    _check_path: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<NewWorktreeFormEvent> for NewWorktreeForm {}

impl Focusable for NewWorktreeForm {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.mode {
            BranchMode::New => self.branch_name_editor.focus_handle(cx),
            BranchMode::Existing => self.branch_list.focus_handle(cx),
        }
    }
}

impl NewWorktreeForm {
    pub fn new(
        backend: Rc<dyn WorktreeFormBackend>,
        fs: Arc<dyn Fs>,
        repositories: Vec<WorktreeFormRepository>,
        prefill: NewWorktreePrefill,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let branch_name_editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("feature/my-change", window, cx);
            if let Some(name) = &prefill.branch_name {
                editor.set_text(name.clone(), window, cx);
            }
            editor
        });
        let folder_name_editor = cx.new(|cx| Editor::single_line(window, cx));
        let location_editor = cx.new(|cx| Editor::single_line(window, cx));
        let mode = prefill.mode.unwrap_or_default();
        let form = cx.weak_entity();
        let branch_list = cx.new(|cx| {
            // The form fixes the list's height, so it scrolls instead of growing the dialog.
            Picker::uniform_list(BranchListDelegate::new(form, mode), window, cx)
                .fill_container()
                .reopenable(false, cx)
                .show_scrollbar(true)
        });

        let subscriptions = vec![
            cx.subscribe_in(
                &branch_name_editor,
                window,
                |this, _, event: &EditorEvent, window, cx| {
                    if matches!(event, EditorEvent::BufferEdited) {
                        this.follow_branch_with_folder_name(window, cx);
                        cx.notify();
                    }
                },
            ),
            cx.subscribe_in(
                &folder_name_editor,
                window,
                |this, editor, event: &EditorEvent, _, cx| {
                    if matches!(event, EditorEvent::BufferEdited) {
                        // Editors report edits after the fact, so the form's own edits are told
                        // apart from the user's by their text.
                        let text = editor.read(cx).text(cx);
                        this.folder_name_is_custom =
                            !text.trim().is_empty() && text != this.auto_folder_name;
                        this.check_path(cx);
                    }
                },
            ),
            cx.subscribe_in(
                &location_editor,
                window,
                |this, editor, event: &EditorEvent, _, cx| {
                    if matches!(event, EditorEvent::BufferEdited) {
                        this.location_is_custom = editor.read(cx).text(cx) != this.auto_location;
                        this.check_path(cx);
                    }
                },
            ),
            cx.observe_in(&branch_list, window, |this, _, window, cx| {
                this.take_list_choice(window, cx);
            }),
            cx.subscribe(&branch_list, |_, _, _: &DismissEvent, cx| {
                cx.emit(NewWorktreeFormEvent::Dismissed);
            }),
        ];

        let repository = prefill
            .repository
            .as_ref()
            .and_then(|path| {
                repositories
                    .iter()
                    .find(|repository| &repository.work_directory == path)
            })
            .or_else(|| repositories.first())
            .cloned();

        let mut this = Self {
            backend,
            fs,
            repositories,
            repository: None,
            refs: RefsState::NoRepository,
            mode,
            branch_name_editor,
            folder_name_editor,
            location_editor,
            branch_list,
            chosen_base: None,
            chosen_checkout: None,
            folder_name_is_custom: false,
            location_is_custom: false,
            auto_folder_name: String::new(),
            auto_location: String::new(),
            prefill: Some(prefill),
            mode_chosen_while_loading: false,
            path_status: PathStatus::Checking,
            loading: LoadingGate::new(),
            load_generation: 0,
            _load_refs: Task::ready(()),
            _check_path: Task::ready(()),
            _subscriptions: subscriptions,
        };
        if let Some(repository) = repository {
            this.select_repository(repository, window, cx);
        }
        this
    }

    pub fn repositories(&self) -> &[WorktreeFormRepository] {
        &self.repositories
    }

    pub fn repository(&self) -> Option<&WorktreeFormRepository> {
        self.repository.as_ref()
    }

    pub fn mode(&self) -> BranchMode {
        self.mode
    }

    pub fn loaded_refs(&self) -> Option<&Arc<LoadedRefs>> {
        match &self.refs {
            RefsState::Loaded(refs) => Some(refs),
            RefsState::NoRepository | RefsState::Loading | RefsState::Failed(_) => None,
        }
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.refs, RefsState::Loading)
    }

    pub fn is_settled(&self) -> bool {
        !self.is_loading() && self.path_status != PathStatus::Checking
    }

    pub fn load_error(&self) -> Option<&SharedString> {
        match &self.refs {
            RefsState::Failed(error) => Some(error),
            RefsState::NoRepository | RefsState::Loading | RefsState::Loaded(_) => None,
        }
    }

    pub fn branch_name_editor(&self) -> &Entity<Editor> {
        &self.branch_name_editor
    }

    pub fn folder_name_editor(&self) -> &Entity<Editor> {
        &self.folder_name_editor
    }

    pub fn location_editor(&self) -> &Entity<Editor> {
        &self.location_editor
    }

    pub fn branch_list(&self) -> &Entity<Picker<BranchListDelegate>> {
        &self.branch_list
    }

    pub fn path_status(&self) -> &PathStatus {
        &self.path_status
    }

    /// The branch the list has chosen in the current mode.
    pub fn chosen(&self) -> Option<&BranchEntry> {
        match self.mode {
            BranchMode::New => self.chosen_base.as_ref(),
            BranchMode::Existing => self.chosen_checkout.as_ref(),
        }
    }

    /// Replaces the offered repositories, keeping the chosen one when it is still offered.
    pub fn set_repositories(
        &mut self,
        repositories: Vec<WorktreeFormRepository>,
        select: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = select
            .and_then(|path| {
                repositories
                    .iter()
                    .find(|repository| repository.work_directory == path)
            })
            .or_else(|| {
                self.repository.as_ref().and_then(|current| {
                    repositories
                        .iter()
                        .find(|repository| repository.work_directory == current.work_directory)
                })
            })
            .or_else(|| repositories.first())
            .cloned();
        self.repositories = repositories;
        match selected {
            Some(repository) if self.repository.as_ref() != Some(&repository) => {
                self.select_repository(repository, window, cx)
            }
            Some(_) => cx.notify(),
            None => {
                self.repository = None;
                self.refs = RefsState::NoRepository;
                self._load_refs = Task::ready(());
                cx.notify();
            }
        }
    }

    /// Clears the branch the form just made and reads the repository again, so a form that stays
    /// open after creating a worktree knows the new branch and worktree.
    pub fn start_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.folder_name_is_custom = false;
        set_editor_text(&self.branch_name_editor, String::new(), window, cx);
        if let Some(repository) = self.repository.clone() {
            self.select_repository(repository, window, cx);
        }
    }

    /// Chooses the repository and loads its branches. A load still running for the repository
    /// chosen before is dropped, so its result never lands in this one.
    pub fn select_repository(
        &mut self,
        repository: WorktreeFormRepository,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = self.repository.as_ref() != Some(&repository);
        if changed
            && self.repository.is_some()
            && let Some(prefill) = &mut self.prefill
        {
            prefill.git_ref = None;
        }
        self.mode_chosen_while_loading = false;
        self.repository = Some(repository.clone());
        self.refs = RefsState::Loading;
        self.loading.set_loading(true, cx);
        self.chosen_base = None;
        self.chosen_checkout = None;
        self.location_is_custom = false;
        self.path_status = PathStatus::Checking;
        self._check_path = Task::ready(());
        self.branch_list.update(cx, |picker, cx| {
            picker.delegate.set_entries(None, None, self.mode);
            picker.set_query("", window, cx);
            picker.refresh(window, cx);
        });

        self.load_generation += 1;
        let generation = self.load_generation;
        let load = self.backend.load_refs(&repository, cx);
        self._load_refs = cx.spawn_in(window, async move |this, cx| {
            let loaded = match load.await {
                Ok(refs) => Ok(Arc::new(
                    cx.background_spawn(futures::future::lazy(move |_| LoadedRefs::new(refs)))
                        .await,
                )),
                Err(error) => Err(SharedString::from(format!("{error:#}"))),
            };
            this.update_in(cx, |this, window, cx| {
                if this.load_generation == generation {
                    this.apply_loaded_refs(loaded, window, cx);
                }
            })
            .log_err();
        });
        if changed {
            cx.emit(NewWorktreeFormEvent::RepositoryChanged(repository));
        }
        cx.notify();
    }

    fn apply_loaded_refs(
        &mut self,
        loaded: Result<Arc<LoadedRefs>, SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.loading.set_loading(false, cx);
        let refs = match loaded {
            Ok(refs) => refs,
            Err(error) => {
                self.refs = RefsState::Failed(error);
                cx.notify();
                return;
            }
        };
        let remembered = remembered_choices(&refs.anchor_path, cx);
        let prefill = self.prefill.take().unwrap_or_default();
        if !self.mode_chosen_while_loading
            && let Some(mode) = prefill.mode.or(remembered.mode)
            && mode != self.mode
        {
            // The dialog focused the field of the mode it opened in, which this one hides.
            let had_focus = self.focus_handle(cx).contains_focused(window, cx);
            self.mode = mode;
            if had_focus {
                window.focus(&self.focus_handle(cx), cx);
            }
        }
        let prefilled_ref = prefill.git_ref.as_deref();
        self.chosen_base = match (self.mode, prefilled_ref) {
            (BranchMode::New, Some(git_ref)) => Some(
                refs.find(BranchMode::New, git_ref)
                    .cloned()
                    .unwrap_or_else(|| other_ref(git_ref)),
            ),
            _ => None,
        }
        .or_else(|| refs.default_base().cloned())
        // A repository whose branches git cannot list still has a HEAD to start from.
        .or_else(|| Some(other_ref("HEAD")));
        self.chosen_checkout = match (self.mode, prefilled_ref) {
            (BranchMode::Existing, Some(git_ref)) => refs.find_checkout(git_ref).cloned(),
            _ => None,
        }
        .or_else(|| refs.default_checkout().cloned());

        let location = remembered
            .location
            .map(PathBuf::from)
            .or_else(|| default_location(&refs.anchor_path, cx));
        if !self.location_is_custom {
            let text = location
                .map(|location| location.to_string_lossy().to_string())
                .unwrap_or_default();
            self.auto_location = text.clone();
            set_editor_text(&self.location_editor, text, window, cx);
        }
        self.refs = RefsState::Loaded(refs);
        self.show_mode_in_list(window, cx);
        self.follow_branch_with_folder_name(window, cx);
        self.check_path(cx);
        cx.notify();
    }

    pub fn set_mode(&mut self, mode: BranchMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_loading() {
            self.mode_chosen_while_loading = true;
        }
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.show_mode_in_list(window, cx);
        self.follow_branch_with_folder_name(window, cx);
        match mode {
            BranchMode::New => window.focus(&self.branch_name_editor.focus_handle(cx), cx),
            BranchMode::Existing => window.focus(&self.branch_list.focus_handle(cx), cx),
        }
        cx.notify();
    }

    fn show_mode_in_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.mode;
        let chosen = self.chosen().cloned();
        let list = self.loaded_refs().map(|refs| {
            match chosen
                .as_ref()
                .filter(|chosen| matches!(chosen.kind, RefKind::Other { .. }))
            {
                // A tag or a commit the form was opened with heads the list, so it shows as
                // chosen.
                Some(other) => {
                    let entries: Arc<[BranchEntry]> = std::iter::once(other.clone())
                        .chain(refs.entries(mode).iter().cloned())
                        .collect();
                    let candidates = candidates(&entries);
                    (entries, candidates)
                }
                None => (refs.entries(mode).clone(), refs.candidates(mode).clone()),
            }
        });
        self.branch_list.update(cx, |picker, cx| {
            picker.delegate.set_entries(list, chosen, mode);
            picker.refresh_placeholder(window, cx);
            picker.refresh(window, cx);
        });
    }

    /// Picks up the branch the list chose: moving through the list chooses as it goes, like a
    /// list box.
    fn take_list_choice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.branch_list.read(cx).delegate.chosen.clone();
        let slot = match self.mode {
            BranchMode::New => &mut self.chosen_base,
            BranchMode::Existing => &mut self.chosen_checkout,
        };
        if *slot == chosen || chosen.is_none() {
            return;
        }
        *slot = chosen;
        self.follow_branch_with_folder_name(window, cx);
        cx.notify();
    }

    fn follow_branch_with_folder_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.folder_name_is_custom {
            let folder_name = suggested_folder_name(&self.branch_choice(cx));
            self.auto_folder_name = folder_name.clone();
            if self.folder_name_editor.read(cx).text(cx) != folder_name {
                set_editor_text(&self.folder_name_editor, folder_name, window, cx);
            }
        }
        self.check_path(cx);
    }

    pub fn set_location(&mut self, location: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let text = location.to_string_lossy().to_string();
        set_editor_text(&self.location_editor, text, window, cx);
        self.location_is_custom = true;
        self.check_path(cx);
        cx.notify();
    }

    fn browse_for_location(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(SharedString::new_static("Choose")),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some(location) = paths
                .await
                .ok()
                .and_then(|result| result.log_err().flatten())
                .and_then(|paths| paths.into_iter().next())
            else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                this.set_location(&location, window, cx)
            })
            .log_err();
        })
        .detach();
    }

    pub fn folder_name(&self, cx: &App) -> String {
        self.folder_name_editor.read(cx).text(cx).trim().to_string()
    }

    pub fn location(&self, cx: &App) -> Result<PathBuf, String> {
        resolve_location(&self.location_editor.read(cx).text(cx))
    }

    /// Where the worktree goes, when the location and the folder name make a path.
    pub fn worktree_path(&self, cx: &App) -> Option<PathBuf> {
        worktree_path_for(self.location(cx), &self.folder_name(cx))
    }

    /// Checks the folder on disk off the main thread; a newer check replaces this one.
    fn check_path(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.worktree_path(cx) else {
            self.path_status = PathStatus::Checking;
            self._check_path = Task::ready(());
            cx.notify();
            return;
        };
        self.path_status = PathStatus::Checking;
        let fs = self.fs.clone();
        self._check_path = cx.spawn(async move |this, cx| {
            let status = check_worktree_path(fs.as_ref(), &path).await;
            this.update(cx, |this, cx| {
                if this.worktree_path(cx).as_ref() == Some(&path) {
                    this.path_status = status;
                    cx.notify();
                }
            })
            .log_err();
        });
        cx.notify();
    }

    /// What is wrong with the branch part of the form, shown next to it.
    pub fn branch_problem(&self, cx: &App) -> Option<String> {
        let refs = self.loaded_refs()?;
        let mut choice = self.branch_choice(cx);
        if self.filter_hides_every_branch(cx) {
            choice.base = None;
            choice.checkout = None;
        }
        branch_problem_for(&choice, refs)
    }

    fn filter_hides_every_branch(&self, cx: &App) -> bool {
        let list = &self.branch_list.read(cx).delegate;
        !list.entries.is_empty() && list.matches.is_empty()
    }

    pub fn branch_notice(&self) -> Option<String> {
        match self.mode {
            BranchMode::New => {
                let base = self.chosen_base.as_ref()?;
                let upstream = base.upstream.as_ref()?;
                Some(format!(
                    "Starts from {} if {} is behind it",
                    upstream.display_name(),
                    base.name
                ))
            }
            BranchMode::Existing => {
                let entry = self
                    .chosen_checkout
                    .as_ref()
                    .filter(|entry| entry.checked_out_at.is_none())?;
                match &entry.kind {
                    RefKind::Remote(remote)
                        if self.loaded_refs().is_some_and(|refs| {
                            !refs.local_names.contains(&remote.branch_name)
                        }) =>
                    {
                        Some(format!(
                            "Creates local branch {} tracking {}",
                            remote.branch_name,
                            remote.display_name()
                        ))
                    }
                    RefKind::Remote(_) | RefKind::Local | RefKind::Other { .. } => None,
                }
            }
        }
    }

    fn branch_list_focused(&self, window: &Window, cx: &App) -> bool {
        self.branch_list
            .focus_handle(cx)
            .contains_focused(window, cx)
    }

    fn branch_choice(&self, cx: &App) -> BranchChoice<'_> {
        BranchChoice {
            mode: self.mode,
            new_branch_name: self.branch_name_editor.read(cx).text(cx).trim().to_string(),
            base: self.chosen_base.as_ref(),
            checkout: self.chosen_checkout.as_ref(),
        }
    }

    /// What is wrong with the folder or the location, shown under the path preview.
    pub fn location_problem(&self, cx: &App) -> Option<String> {
        location_problem_for(
            &self.folder_name(cx),
            self.location(cx),
            self.loaded_refs().map(|refs| &refs.worktree_paths),
            &self.path_status,
        )
    }

    /// The branch problem to show under the field: a field the user has not filled in yet keeps
    /// Create disabled without greeting them with an error.
    pub fn shown_branch_problem(&self, cx: &App) -> Option<String> {
        if self.mode == BranchMode::New
            && self.branch_name_editor.read(cx).text(cx).trim().is_empty()
        {
            return None;
        }
        self.branch_problem(cx)
    }

    /// The location problem to show, quiet while the folder name is still empty.
    pub fn shown_location_problem(&self, cx: &App) -> Option<String> {
        if self.folder_name(cx).is_empty() {
            return None;
        }
        self.location_problem(cx)
    }

    /// The request the form describes, or why it cannot be made yet.
    pub fn request(&self, cx: &App) -> Result<NewWorktreeRequest, String> {
        let Some(repository) = &self.repository else {
            return Err("Choose a repository".to_string());
        };
        let refs = self.refs.loaded()?;
        if let Some(problem) = self.branch_problem(cx) {
            return Err(problem);
        }
        if let Some(problem) = self.location_problem(cx) {
            return Err(problem);
        }
        if self.path_status == PathStatus::Checking {
            return Err("Checking the location…".to_string());
        }
        let path = self
            .worktree_path(cx)
            .ok_or_else(|| "Specify where to put the worktree".to_string())?;
        let branch = worktree_branch(&self.branch_choice(cx), refs)?;
        Ok(NewWorktreeRequest {
            repository: repository.work_directory.clone(),
            path,
            branch,
        })
    }

    /// Validates the form and remembers its choices for the repository.
    pub fn confirm(&mut self, cx: &mut Context<Self>) -> Result<NewWorktreeRequest, String> {
        let request = self.request(cx)?;
        if let Some(refs) = self.loaded_refs() {
            let location = self.location(cx).ok();
            let default = default_location(&refs.anchor_path, cx);
            let choices = choices_to_remember(location, default, self.mode);
            remember_choices(&refs.anchor_path, &choices, cx);
        }
        remember_recent_repository(&request.repository, cx);
        Ok(request)
    }

    pub fn submit(&mut self, in_new_window: bool, cx: &mut Context<Self>) {
        match self.confirm(cx) {
            Ok(request) => cx.emit(NewWorktreeFormEvent::Submit {
                request,
                in_new_window,
            }),
            Err(_) => cx.notify(),
        }
    }

    pub fn open_checked_out_worktree(&mut self, cx: &mut Context<Self>) {
        if self.mode != BranchMode::Existing {
            return;
        }
        if let Some(path) = self
            .chosen_checkout
            .as_ref()
            .filter(|entry| !entry.is_head)
            .and_then(|entry| entry.checked_out_at.clone())
        {
            cx.emit(NewWorktreeFormEvent::OpenWorktree(path));
        }
    }

    /// The fields Tab steps through. The branch list keeps Tab and the arrows for its own
    /// selection, like every picker, so only the text fields move on.
    fn fields(&self) -> &'static [FormField] {
        match self.mode {
            BranchMode::New => &[
                FormField::Name,
                FormField::BranchList,
                FormField::Folder,
                FormField::Location,
            ],
            BranchMode::Existing => &[
                FormField::BranchList,
                FormField::Folder,
                FormField::Location,
            ],
        }
    }

    fn field_focus_handle(&self, field: FormField, cx: &App) -> FocusHandle {
        match field {
            FormField::Name => self.branch_name_editor.focus_handle(cx),
            FormField::BranchList => self.branch_list.focus_handle(cx),
            FormField::Folder => self.folder_name_editor.focus_handle(cx),
            FormField::Location => self.location_editor.focus_handle(cx),
        }
    }

    fn focus_neighbor(
        &mut self,
        field: FormField,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fields = self.fields();
        let Some(index) = fields.iter().position(|candidate| *candidate == field) else {
            return;
        };
        let neighbor = if forward {
            fields.get(index + 1)
        } else {
            index.checked_sub(1).and_then(|index| fields.get(index))
        };
        if let Some(neighbor) = neighbor {
            window.focus(&self.field_focus_handle(*neighbor, cx), cx);
        }
    }

    /// Tab, Shift-Tab and the vertical arrows of a single-line field move to the next or the
    /// previous field instead of typing a tab into it.
    fn tab_stop(&self, field: FormField, element: Div, cx: &mut Context<Self>) -> Div {
        element
            .on_action(cx.listener(move |this, _: &menu::SelectNext, window, cx| {
                this.focus_neighbor(field, true, window, cx)
            }))
            .on_action(
                cx.listener(move |this, _: &menu::SelectPrevious, window, cx| {
                    this.focus_neighbor(field, false, window, cx)
                }),
            )
    }

    fn render_repository_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let label: SharedString = self
            .repository
            .as_ref()
            .map(|repository| repository.name.clone())
            .unwrap_or_else(|| SharedString::new_static("Choose a repository"));
        let tooltip: SharedString = self
            .repository
            .as_ref()
            .map(|repository| {
                repository
                    .work_directory
                    .compact()
                    .to_string_lossy()
                    .to_string()
            })
            .unwrap_or_default()
            .into();
        let repositories = self.repositories.clone();
        let selected = self.repository.clone();
        let form = cx.weak_entity();
        PopoverMenu::new("new-worktree-repository-menu")
            .trigger(
                Button::new("new-worktree-repository", label)
                    .style(ButtonStyle::Outlined)
                    .label_size(LabelSize::Small)
                    .start_icon(
                        Icon::new(IconName::Folder)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .end_icon(
                        Icon::new(IconName::ChevronDown)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .tooltip(Tooltip::text(tooltip)),
            )
            .menu(move |window, cx| {
                let repositories = repositories.clone();
                let selected = selected.clone();
                let form = form.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    for repository in repositories {
                        let form = form.clone();
                        let is_selected = selected.as_ref() == Some(&repository);
                        let label = format!(
                            "{} — {}",
                            repository.name,
                            repository.work_directory.compact().display()
                        );
                        menu = menu.toggleable_entry(
                            label,
                            is_selected,
                            IconPosition::Start,
                            None,
                            move |window, cx| {
                                let repository = repository.clone();
                                form.update(cx, |form, cx| {
                                    form.select_repository(repository, window, cx)
                                })
                                .log_err();
                            },
                        );
                    }
                    menu
                }))
            })
    }

    fn render_branch_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        let mode_toggle = ToggleButtonGroup::single_row(
            "new-worktree-branch-mode",
            [
                ToggleButtonSimple::new(
                    "New Branch",
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.set_mode(BranchMode::New, window, cx)
                    }),
                ),
                ToggleButtonSimple::new(
                    "Existing Branch",
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.set_mode(BranchMode::Existing, window, cx)
                    }),
                ),
            ],
        )
        .style(ToggleButtonGroupStyle::Outlined)
        .auto_width()
        .selected_index(match self.mode {
            BranchMode::New => 0,
            BranchMode::Existing => 1,
        });
        rows.push(form_row("Branch", mode_toggle).into_any_element());

        let problem = self.shown_branch_problem(cx);
        if self.mode == BranchMode::New {
            rows.push(
                form_row(
                    "Name",
                    self.tab_stop(
                        FormField::Name,
                        text_field(&self.branch_name_editor, cx),
                        cx,
                    ),
                )
                .into_any_element(),
            );
        }
        let list_label = match self.mode {
            BranchMode::New => "Based on",
            BranchMode::Existing => "Check out",
        };
        rows.push(
            h_flex()
                .w_full()
                .items_start()
                .gap_2()
                .child(h_flex().flex_none().h_9().child(field_label(list_label)))
                .child(self.render_branch_list(cx))
                .into_any_element(),
        );

        let notice = self
            .branch_notice()
            .filter(|_| !self.filter_hides_every_branch(cx));
        let open_worktree = (self.mode == BranchMode::Existing
            && !self.filter_hides_every_branch(cx))
        .then(|| {
            self.chosen_checkout
                .as_ref()
                .filter(|entry| !entry.is_head)
                .and_then(|entry| entry.checked_out_at.clone())
        })
        .flatten();
        if let Some(problem) = problem.filter(|_| self.loaded_refs().is_some()) {
            rows.push(
                under_field(
                    h_flex()
                        .gap_2()
                        .child(
                            Label::new(problem)
                                .size(LabelSize::Small)
                                .color(Color::Error),
                        )
                        .when(open_worktree.is_some(), |this| {
                            this.child(
                                Button::new("new-worktree-open-existing", "Open Worktree")
                                    .style(ButtonStyle::Outlined)
                                    .label_size(LabelSize::Small)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_checked_out_worktree(cx)
                                    })),
                            )
                        }),
                )
                .into_any_element(),
            );
        } else if let Some(notice) = notice {
            rows.push(
                under_field(
                    Label::new(notice)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
            );
        }
        rows
    }

    fn render_branch_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let status: Option<(SharedString, Color)> = match &self.refs {
            RefsState::Loading => self
                .loading
                .placeholder_visible()
                .then(|| (SharedString::new_static("Loading branches…"), Color::Muted)),
            RefsState::Failed(error) => Some((
                format!("Cannot read the branches: {error}").into(),
                Color::Error,
            )),
            RefsState::NoRepository => Some((
                SharedString::new_static("Choose a repository"),
                Color::Muted,
            )),
            RefsState::Loaded(_) => None,
        };
        v_flex()
            .debug_selector(|| "worktree-branch-list".into())
            .flex_1()
            .min_w_0()
            .h(rems(BRANCH_LIST_HEIGHT))
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor_background)
            .overflow_hidden()
            .child(self.branch_list.clone())
            .when_some(status, |this, (status, color)| {
                this.child(
                    div()
                        .debug_selector(|| "worktree-branches-status".into())
                        .px_2()
                        .py_1()
                        .child(Label::new(status).size(LabelSize::Small).color(color)),
                )
            })
    }

    fn render_location_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let preview = self.worktree_path(cx);
        let problem = self.shown_location_problem(cx);
        let location_row = h_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(self.tab_stop(
                FormField::Location,
                text_field(&self.location_editor, cx),
                cx,
            ))
            .child(
                Button::new("new-worktree-browse", "Browse…")
                    .style(ButtonStyle::Outlined)
                    .label_size(LabelSize::Small)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.browse_for_location(window, cx)),
                    ),
            );
        let status = match (problem, preview) {
            (Some(problem), _) => Label::new(problem)
                .size(LabelSize::Small)
                .color(Color::Error)
                .into_any_element(),
            (None, Some(path)) => h_flex()
                .gap_1()
                .min_w_0()
                .child(
                    Icon::new(IconName::GitWorktree)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(
                    Label::new(path.compact().to_string_lossy().to_string())
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate_start(),
                )
                .into_any_element(),
            (None, None) => div().into_any_element(),
        };
        vec![
            form_row(
                "Folder",
                self.tab_stop(
                    FormField::Folder,
                    text_field(&self.folder_name_editor, cx),
                    cx,
                ),
            )
            .into_any_element(),
            form_row("Location", location_row).into_any_element(),
            under_field(status).into_any_element(),
        ]
    }
}

impl Render for NewWorktreeForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let branch_rows = self.render_branch_section(cx);
        let location_rows = self.render_location_section(cx);
        v_flex()
            .key_context("NewWorktreeForm")
            .w_full()
            .gap_2()
            .on_action(cx.listener(|this, _: &menu::Confirm, window, cx| {
                if !this.branch_list_focused(window, cx) {
                    this.submit(false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &menu::SecondaryConfirm, window, cx| {
                if !this.branch_list_focused(window, cx) {
                    this.submit(true, cx);
                }
            }))
            .child(form_row("Repository", self.render_repository_menu(cx)))
            .children(branch_rows)
            .children(location_rows)
    }
}

fn set_editor_text(editor: &Entity<Editor>, text: String, window: &mut Window, cx: &mut App) {
    editor.update(cx, |editor, cx| editor.set_text(text, window, cx));
}

fn other_ref(git_ref: &str) -> BranchEntry {
    let name = git_ref
        .strip_prefix("refs/tags/")
        .or_else(|| git_ref.strip_prefix("refs/heads/"))
        .unwrap_or(git_ref);
    BranchEntry {
        name: name.to_string().into(),
        kind: RefKind::Other {
            git_ref: git_ref.to_string(),
        },
        is_head: false,
        is_default: false,
        checked_out_at: None,
        upstream: None,
    }
}

fn field_label(label: &'static str) -> impl IntoElement {
    div()
        .debug_selector(move || format!("new-worktree-label-{label}"))
        .flex_none()
        .w(rems(LABEL_COLUMN_WIDTH))
        .pt_0p5()
        .child(Label::new(label).color(Color::Muted))
}

fn form_row(label: &'static str, content: impl IntoElement) -> Div {
    h_flex()
        .w_full()
        .gap_2()
        .child(field_label(label))
        .child(h_flex().flex_1().min_w_0().child(content))
}

/// Puts `content` under the fields, past the label column.
fn under_field(content: impl IntoElement) -> Div {
    h_flex()
        .w_full()
        .gap_2()
        .child(div().flex_none().w(rems(LABEL_COLUMN_WIDTH)))
        .child(div().flex_1().min_w_0().child(content))
}

fn text_field(editor: &Entity<Editor>, cx: &App) -> Div {
    let colors = cx.theme().colors();
    div()
        .flex_1()
        .min_w_0()
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(colors.border)
        .bg(colors.editor_background)
        .child(editor.clone())
}

#[derive(Clone, Debug)]
struct BranchMatch {
    entry_index: usize,
    positions: Vec<usize>,
}

/// The branch list of the form: a uniform list that filters off the main thread.
pub struct BranchListDelegate {
    form: WeakEntity<NewWorktreeForm>,
    mode: BranchMode,
    entries: Arc<[BranchEntry]>,
    candidates: Arc<[StringMatchCandidate]>,
    matches: Vec<BranchMatch>,
    selected_index: usize,
    chosen: Option<BranchEntry>,
}

impl BranchListDelegate {
    fn new(form: WeakEntity<NewWorktreeForm>, mode: BranchMode) -> Self {
        Self {
            form,
            mode,
            entries: Arc::from([]),
            candidates: Arc::from([]),
            matches: Vec::new(),
            selected_index: 0,
            chosen: None,
        }
    }

    fn set_entries(
        &mut self,
        list: Option<(Arc<[BranchEntry]>, Arc<[StringMatchCandidate]>)>,
        chosen: Option<BranchEntry>,
        mode: BranchMode,
    ) {
        let (entries, candidates) = list.unwrap_or_else(|| (Arc::from([]), Arc::from([])));
        self.entries = entries;
        self.candidates = candidates;
        self.matches.clear();
        self.selected_index = 0;
        self.chosen = chosen;
        self.mode = mode;
    }

    pub fn entries(&self) -> &[BranchEntry] {
        &self.entries
    }

    /// The entries the filter shows, in order.
    pub fn visible_entries(&self) -> Vec<&BranchEntry> {
        self.matches
            .iter()
            .filter_map(|branch_match| self.entries.get(branch_match.entry_index))
            .collect()
    }

    pub fn chosen(&self) -> Option<&BranchEntry> {
        self.chosen.as_ref()
    }

    fn entry_at(&self, index: usize) -> Option<&BranchEntry> {
        self.matches
            .get(index)
            .and_then(|branch_match| self.entries.get(branch_match.entry_index))
    }

    fn choose(&mut self, index: usize) {
        self.selected_index = index;
        if let Some(entry) = self.entry_at(index) {
            self.chosen = Some(entry.clone());
        }
    }
}

impl PickerDelegate for BranchListDelegate {
    type ListItem = AnyElement;

    fn name() -> &'static str {
        "new worktree branch list"
    }

    fn match_count(&self) -> usize {
        self.matches.len()
    }

    fn selected_index(&self) -> usize {
        self.selected_index
    }

    fn set_selected_index(
        &mut self,
        index: usize,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        self.choose(index);
        cx.notify();
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        match self.mode {
            BranchMode::New => "Filter the branches to start from…".into(),
            BranchMode::Existing => "Filter the branches to check out…".into(),
        }
    }

    fn no_matches_text(&self, _window: &mut Window, _cx: &mut App) -> Option<SharedString> {
        (!self.entries.is_empty()).then(|| SharedString::new_static("No branch matches"))
    }

    fn editor_position(&self) -> PickerEditorPosition {
        PickerEditorPosition::Start
    }

    fn select_on_hover(&self) -> bool {
        false
    }

    fn update_matches(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        let query = query.trim().to_string();
        if query.is_empty() {
            self.matches = (0..self.entries.len())
                .map(|entry_index| BranchMatch {
                    entry_index,
                    positions: Vec::new(),
                })
                .collect();
            let chosen_index = self
                .chosen
                .as_ref()
                .and_then(|chosen| self.entries.iter().position(|entry| entry == chosen));
            match chosen_index {
                Some(index) => self.selected_index = index,
                None => self.choose(0),
            }
            return Task::ready(());
        }
        let candidates = self.candidates.clone();
        let debounce = candidates.len() > FILTER_DEBOUNCE_THRESHOLD;
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |picker, cx| {
            if debounce {
                cx.background_executor().timer(FILTER_DEBOUNCE).await;
            }
            let matches = fuzzy::match_strings(
                &candidates,
                &query,
                true,
                true,
                MAX_FILTER_MATCHES,
                &Default::default(),
                executor,
            )
            .await;
            picker
                .update(cx, |picker, cx| {
                    let delegate = &mut picker.delegate;
                    delegate.matches = matches
                        .into_iter()
                        .map(|string_match| BranchMatch {
                            entry_index: string_match.candidate_id,
                            positions: string_match.positions,
                        })
                        .collect();
                    delegate.choose(0);
                    cx.notify();
                })
                .log_err();
        })
    }

    fn confirm(&mut self, secondary: bool, _window: &mut Window, cx: &mut Context<Picker<Self>>) {
        self.choose(self.selected_index);
        cx.notify();
        let form = self.form.clone();
        // The form takes the choice when the picker notifies, which happens after this update.
        cx.defer(move |cx| {
            form.update(cx, |form, cx| form.submit(secondary, cx))
                .log_err();
        });
    }

    fn dismissed(&mut self, _window: &mut Window, _cx: &mut Context<Picker<Self>>) {}

    fn render_match(
        &self,
        index: usize,
        selected: bool,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        let branch_match = self.matches.get(index)?;
        let entry = self.entries.get(branch_match.entry_index)?;
        let icon = match entry.kind {
            RefKind::Remote(_) => IconName::Server,
            RefKind::Local | RefKind::Other { .. } => IconName::GitBranch,
        };
        let badge = entry.badge();
        Some(
            div()
                .w_full()
                .debug_selector(move || format!("new-worktree-branch-{index}"))
                .child(
                    ListItem::new(index)
                        .inset(true)
                        .spacing(ListItemSpacing::Dense)
                        .toggle_state(selected)
                        .start_slot(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
                        .child(
                            HighlightedLabel::new(
                                entry.name.clone(),
                                branch_match.positions.clone(),
                            )
                            .size(LabelSize::Small)
                            .truncate(),
                        )
                        .when_some(badge, |this, badge| {
                            this.end_slot(
                                Label::new(badge)
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted),
                            )
                        })
                        // A click chooses the branch; Enter, not a click, creates the worktree.
                        .on_click(cx.listener(move |picker, _, window, cx| {
                            cx.stop_propagation();
                            picker.set_selected_index(index, None, false, window, cx);
                        })),
                )
                .into_any_element(),
        )
    }
}

/// Flint's backend: the project's repositories, read through their jobs.
pub struct ProjectWorktreeFormBackend {
    repositories: Vec<(PathBuf, WeakEntity<Repository>)>,
}

impl ProjectWorktreeFormBackend {
    pub fn new(repositories: &[Entity<Repository>], cx: &App) -> Self {
        Self {
            repositories: repositories
                .iter()
                .map(|repository| {
                    (
                        repository.read(cx).work_directory_abs_path.to_path_buf(),
                        repository.downgrade(),
                    )
                })
                .collect(),
        }
    }
}

impl WorktreeFormBackend for ProjectWorktreeFormBackend {
    fn load_refs(
        &self,
        repository: &WorktreeFormRepository,
        cx: &mut App,
    ) -> Task<Result<RepositoryRefs>> {
        let Some(entity) = self
            .repositories
            .iter()
            .find(|(path, _)| *path == repository.work_directory)
            .and_then(|(_, repository)| repository.upgrade())
        else {
            return Task::ready(Err(anyhow::anyhow!(
                "{} is no longer open",
                repository.work_directory.display()
            )));
        };
        let work_directory = repository.work_directory.clone();
        let (branches, worktrees, default_branch) = entity.update(cx, |repository, _| {
            (
                repository.branches(),
                repository.worktrees(),
                repository.default_branch(true),
            )
        });
        cx.background_spawn(async move {
            let branches = branches.await??;
            let worktrees = worktrees.await??;
            let default_branch = default_branch.await?.log_err().flatten();
            let anchor_path = worktrees
                .iter()
                .find(|worktree| worktree.is_main)
                .map(|worktree| worktree.path.clone())
                .unwrap_or(work_directory);
            Ok(RepositoryRefs {
                branches: branches.branches,
                worktrees,
                default_branch,
                anchor_path,
            })
        })
    }
}

/// The New Worktree dialog of a code window.
pub struct NewWorktreeModal {
    form: Entity<NewWorktreeForm>,
    workspace: WeakEntity<Workspace>,
    repositories: Vec<Entity<Repository>>,
    focused_dock: Option<DockPosition>,
    _subscription: Subscription,
    _form_observation: Subscription,
}

impl NewWorktreeModal {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        project: Entity<Project>,
        focused_dock: Option<DockPosition>,
        prefill: NewWorktreePrefill,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let repositories = project_repositories(&project, cx);
        let active_repository = project
            .read(cx)
            .active_repository(cx)
            .map(|repository| repository.read(cx).work_directory_abs_path.to_path_buf());
        let prefill = NewWorktreePrefill {
            repository: prefill.repository.or(active_repository),
            ..prefill
        };
        let backend = Rc::new(ProjectWorktreeFormBackend::new(&repositories, cx));
        let fs = project.read(cx).fs().clone();
        let form_repositories = repositories
            .iter()
            .map(|repository| {
                WorktreeFormRepository::new(
                    repository.read(cx).work_directory_abs_path.to_path_buf(),
                )
            })
            .collect();
        let form =
            cx.new(|cx| NewWorktreeForm::new(backend, fs, form_repositories, prefill, window, cx));
        let subscription = cx.subscribe_in(&form, window, Self::handle_form_event);
        let form_observation = cx.observe(&form, |_, _, cx| cx.notify());
        Self {
            form,
            workspace,
            repositories,
            focused_dock,
            _subscription: subscription,
            _form_observation: form_observation,
        }
    }

    pub fn form(&self) -> &Entity<NewWorktreeForm> {
        &self.form
    }

    fn handle_form_event(
        &mut self,
        _: &Entity<NewWorktreeForm>,
        event: &NewWorktreeFormEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            NewWorktreeFormEvent::Submit {
                request,
                in_new_window,
            } => {
                let Some(repository) = self
                    .repositories
                    .iter()
                    .find(|repository| {
                        repository.read(cx).work_directory_abs_path.as_ref() == request.repository
                    })
                    .cloned()
                else {
                    if let Some(workspace) = self.workspace.upgrade() {
                        show_error_toast(
                            workspace,
                            "worktree create",
                            anyhow!("Selected repository is no longer available"),
                            cx,
                        );
                    }
                    return;
                };
                let is_busy = self.workspace.upgrade().is_some_and(|workspace| {
                    workspace
                        .read(cx)
                        .active_worktree_creation()
                        .label
                        .is_some()
                });
                if is_busy {
                    if let Some(workspace) = self.workspace.upgrade() {
                        show_error_toast(
                            workspace,
                            "worktree create",
                            anyhow!("A worktree creation is already in progress"),
                            cx,
                        );
                    }
                    return;
                }
                let request = request.clone();
                let in_new_window = *in_new_window;
                let focused_dock = self.focused_dock;
                let task = self.workspace.update(cx, |workspace, cx| {
                    crate::worktree_service::create_worktree_from_request(
                        workspace,
                        repository,
                        request,
                        in_new_window,
                        window,
                        focused_dock,
                        cx,
                    )
                });
                let task = match task {
                    Ok(task) => task,
                    Err(_) => return,
                };
                cx.spawn_in(window, async move |this, cx| {
                    let result = task.await;
                    if result.is_ok() {
                        this.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
                    }
                })
                .detach();
            }
            NewWorktreeFormEvent::OpenWorktree(path) => {
                let action = zed_actions::SwitchWorktree {
                    path: path.clone(),
                    display_name: path
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string()),
                };
                let focused_dock = self.focused_dock;
                self.workspace
                    .update(cx, |workspace, cx| {
                        crate::worktree_service::handle_switch_worktree(
                            workspace,
                            &action,
                            window,
                            focused_dock,
                            cx,
                        )
                    })
                    .log_err();
                cx.emit(DismissEvent);
            }
            NewWorktreeFormEvent::Dismissed => cx.emit(DismissEvent),
            NewWorktreeFormEvent::RepositoryChanged(_) => {}
        }
    }
}

fn project_repositories(project: &Entity<Project>, cx: &App) -> Vec<Entity<Repository>> {
    let mut repositories: Vec<Entity<Repository>> = project
        .read(cx)
        .repositories(cx)
        .values()
        .cloned()
        .collect();
    repositories.sort_by_key(|repository| repository.read(cx).work_directory_abs_path.clone());
    repositories
}

impl EventEmitter<DismissEvent> for NewWorktreeModal {}

impl ModalView for NewWorktreeModal {}

impl Focusable for NewWorktreeModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.form.focus_handle(cx)
    }
}

impl Render for NewWorktreeModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let form = self.form.read(cx);
        let can_create = form.request(cx).is_ok();
        v_flex()
            .key_context("NewWorktreeModal")
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .dialog_surface(DialogWidth::Large, window, cx)
            .child(
                Modal::new("new-worktree-dialog", None)
                    .header(
                        ModalHeader::new()
                            .icon(
                                Icon::new(IconName::GitWorktree)
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            )
                            .headline("New Worktree")
                            .show_dismiss_button(true),
                    )
                    .section(Section::new().child(self.form.clone()))
                    .footer(
                        ModalFooter::new()
                            .end_button(
                                DialogButton::new("new-worktree-cancel", "Cancel")
                                    .default_button(false)
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                            )
                            .end_button(
                                div()
                                    .debug_selector(|| "new-worktree-create".into())
                                    .flex_none()
                                    .child(
                                        DialogButton::new("new-worktree-create", "Create")
                                            .default_button(true)
                                            .disabled(!can_create)
                                            .on_click(cx.listener(
                                                |this, event: &ClickEvent, _, cx| {
                                                    let in_new_window =
                                                        event.modifiers().secondary();
                                                    this.form.update(cx, |form, cx| {
                                                        form.submit(in_new_window, cx)
                                                    });
                                                },
                                            )),
                                    ),
                            ),
                    ),
            )
    }
}

/// Opens the New Worktree dialog in `workspace`, filled in with `prefill`.
pub fn open_new_worktree_dialog(
    workspace: &mut Workspace,
    prefill: NewWorktreePrefill,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let project = workspace.project().read(cx);
    let problem = if project.is_via_collab() {
        Some("Worktrees cannot be created in collaborative projects")
    } else if project.repositories(cx).is_empty() {
        Some("New Worktree needs a git repository in the project")
    } else {
        None
    };
    if let Some(problem) = problem {
        show_error_toast(cx.entity(), "worktree add", anyhow::anyhow!(problem), cx);
        return;
    }
    let weak_workspace = workspace.weak_handle();
    let project = workspace.project().clone();
    let focused_dock = workspace.focused_dock_position(window, cx);
    workspace.toggle_modal(window, cx, move |window, cx| {
        NewWorktreeModal::new(weak_workspace, project, focused_dock, prefill, window, cx)
    });
}

pub fn register(workspace: &mut Workspace) {
    workspace.register_action(|workspace, _: &NewWorktree, window, cx| {
        open_new_worktree_dialog(workspace, NewWorktreePrefill::default(), window, cx);
    });
}

/// The `Action` the branches popup shows as New Worktree…'s shortcut.
pub fn new_worktree_action() -> Box<dyn Action> {
    NewWorktree.boxed_clone()
}

#[cfg(test)]
#[path = "worktree_dialog_tests.rs"]
mod worktree_dialog_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    use futures::channel::oneshot;
    use git::repository::{CommitSummary, Upstream, UpstreamTracking};
    use gpui::{TestAppContext, VisualTestContext};
    use language::language_settings::AllLanguageSettings;
    use project::{FakeFs, WorktreeSettings};
    use serde_json::json;
    use settings::SettingsStore;
    use theme::LoadThemes;
    use util::path;
    use workspace::{MultiWorkspace, WorkspaceSettings};

    fn branch(ref_name: &str, is_head: bool, commit_timestamp: i64) -> Branch {
        Branch {
            slashed_remote: None,
            is_head,
            ref_name: ref_name.to_string().into(),
            upstream: None,
            most_recent_commit: Some(CommitSummary {
                sha: "deadbeef".into(),
                subject: "commit".into(),
                commit_timestamp,
                author_name: "author".into(),
                has_parent: true,
            }),
        }
    }

    fn worktree(path: &str, branch: Option<&str>, is_main: bool) -> GitWorktree {
        GitWorktree {
            path: PathBuf::from(path),
            ref_name: branch.map(|branch| format!("refs/heads/{branch}").into()),
            sha: "deadbeef".into(),
            is_main,
            is_bare: false,
        }
    }

    fn sample_refs() -> LoadedRefs {
        LoadedRefs::new(RepositoryRefs {
            branches: vec![
                branch("refs/heads/feature/x", false, 30),
                branch("refs/heads/main", true, 10),
                branch("refs/heads/topic", false, 20),
                branch("refs/heads/release", false, 20),
                branch("refs/remotes/origin/HEAD", false, 50),
                branch("refs/remotes/origin/main", false, 10),
                branch("refs/remotes/origin/review", false, 40),
                branch("refs/remotes/origin/topic", false, 20),
            ],
            worktrees: vec![
                worktree("/work/app", Some("main"), true),
                worktree("/work/trees/topic", Some("topic"), false),
            ],
            default_branch: Some("origin/main".into()),
            anchor_path: PathBuf::from("/work/app"),
        })
    }

    fn names(entries: &[BranchEntry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.name.as_ref()).collect()
    }

    #[test]
    fn branch_names_follow_git_check_ref_format() {
        for valid in [
            "main",
            "feature/login",
            "fix-1.2",
            "a/b/c",
            "user@host",
            "ünïcode",
        ] {
            assert!(is_valid_branch_name(valid), "{valid} is valid");
        }
        for invalid in [
            "",
            "@",
            "-starts-with-dash",
            "/leading",
            "trailing/",
            "trailing.",
            "two..dots",
            "double//slash",
            "at@{brace",
            "has space",
            "tilde~",
            "caret^",
            "colon:",
            "question?",
            "star*",
            "bracket[",
            "back\\slash",
            "control\u{7}",
            ".hidden",
            "feature/.hidden",
            "topic.lock",
            "feature/x.lock/y",
        ] {
            assert!(!is_valid_branch_name(invalid), "{invalid:?} is invalid");
        }
    }

    #[test]
    fn new_branch_problems_name_the_conflict_like_intellij() {
        let refs = sample_refs();
        let problem = |name: &str| new_branch_problem(name, &refs);
        assert_eq!(
            problem("").as_deref(),
            Some("Specify name for the new branch")
        );
        assert_eq!(
            problem("head").as_deref(),
            Some("HEAD is a reserved keyword")
        );
        assert_eq!(
            problem("bad name").as_deref(),
            Some("bad name is not a valid branch name")
        );
        assert_eq!(
            problem("topic").as_deref(),
            Some("Branch topic already exists; choose Existing Branch to check it out")
        );
        assert_eq!(
            problem("origin/review").as_deref(),
            Some("Branch name origin/review conflicts with remote branch with the same name")
        );
        assert_eq!(
            problem("feature").as_deref(),
            Some("Branch name feature conflicts with local branch directory with the same name")
        );
        assert_eq!(
            problem("main/child").as_deref(),
            Some("Branch name main/child conflicts with local branch main")
        );
        assert_eq!(problem("feature/y"), None);
        assert_eq!(problem("review"), None);
    }

    #[test]
    fn folder_names_are_named_after_the_branch_like_intellij() {
        assert_eq!(worktree_folder_name("feature/login"), "feature_login");
        assert_eq!(worktree_folder_name("fix it"), "fix_it");
        assert_eq!(worktree_folder_name("a\\b:c"), "a_b_c");
        assert_eq!(worktree_folder_name("v1.0."), "v1.0");
        assert_eq!(worktree_folder_name("__"), "worktree");

        assert_eq!(
            folder_name_problem("").as_deref(),
            Some("Specify the name of the worktree folder")
        );
        assert_eq!(
            folder_name_problem("..").as_deref(),
            Some(".. cannot be a folder name")
        );
        assert_eq!(
            folder_name_problem("a/b").as_deref(),
            Some("The folder name cannot contain /, \\ or :")
        );
        assert_eq!(folder_name_problem("feature_login"), None);
    }

    #[test]
    fn locations_expand_home_and_resolve_dots() {
        let home = util::paths::home_dir().clone();
        assert_eq!(resolve_location("~"), Ok(home.clone()));
        assert_eq!(resolve_location(" ~/trees "), Ok(home.join("trees")));
        assert_eq!(
            resolve_location(path!("/work/app/../trees/./x")),
            Ok(PathBuf::from(path!("/work/trees/x")))
        );
        assert_eq!(
            resolve_location("trees"),
            Err("The location must be an absolute path".to_string())
        );
        assert_eq!(
            resolve_location("  "),
            Err("Specify where to put the worktree".to_string())
        );
    }

    #[test]
    fn refs_are_sorted_and_remote_twins_of_local_branches_are_hidden() {
        let refs = sample_refs();
        // The current branch first, then by the last commit; the remote default branch first.
        assert_eq!(
            names(&refs.bases),
            [
                "main",
                "feature/x",
                "release",
                "topic",
                "origin/main",
                "origin/review",
                "origin/topic"
            ]
        );
        assert_eq!(
            names(&refs.checkouts),
            ["main", "feature/x", "release", "topic", "origin/review"]
        );
        let base = refs.default_base().expect("there is a default base");
        assert_eq!(base.name.as_ref(), "origin/main");
        assert!(base.is_default);
        assert_eq!(
            refs.default_checkout().map(|entry| entry.name.as_ref()),
            Some("feature/x"),
            "branches checked out elsewhere are not the default"
        );
        let topic = refs.find(BranchMode::Existing, "topic").expect("topic");
        assert_eq!(
            topic.checked_out_at,
            Some(PathBuf::from("/work/trees/topic"))
        );
        assert_eq!(
            refs.find_checkout("origin/topic")
                .map(|entry| entry.name.as_ref()),
            Some("topic"),
            "a remote branch with a local twin checks the local branch out"
        );
        assert!(
            refs.find_checkout("origin/review")
                .is_some_and(BranchEntry::is_remote)
        );
        assert!(refs.worktree_paths.contains(Path::new("/work/trees/topic")));
    }

    #[test]
    fn the_current_branch_is_the_default_base_without_a_remote_default() {
        let refs = LoadedRefs::new(RepositoryRefs {
            branches: vec![
                branch("refs/heads/develop", false, 50),
                branch("refs/heads/main", true, 10),
            ],
            worktrees: Vec::new(),
            default_branch: None,
            anchor_path: PathBuf::from("/work/app"),
        });
        assert_eq!(
            refs.default_base().map(|entry| entry.name.as_ref()),
            Some("main")
        );
    }

    #[test]
    fn requests_become_git_targets() {
        let remote = RemoteBranchName::parse("origin/review").expect("a remote branch");
        let tracking = NewWorktreeRequest {
            repository: PathBuf::from("/work/app"),
            path: PathBuf::from("/work/trees/review"),
            branch: WorktreeBranch::Tracking {
                remote: remote.clone(),
            },
        };
        assert_eq!(
            tracking.target(),
            CreateWorktreeTarget::NewBranch {
                branch_name: "review".to_string(),
                base_sha: Some("refs/remotes/origin/review".to_string()),
            }
        );
        assert_eq!(
            tracking.upstream(),
            Some(("review".to_string(), "origin/review".to_string()))
        );
        assert_eq!(tracking.remote_to_fetch(), Some(&remote));
        assert_eq!(
            tracking.branch_target(),
            NewWorktreeBranchTarget::RemoteBranch {
                remote_name: "origin".to_string(),
                branch_name: "review".to_string(),
            }
        );
        assert_eq!(tracking.folder_name(), "review");

        let existing = NewWorktreeRequest {
            branch: WorktreeBranch::Existing {
                name: "topic".to_string(),
            },
            ..tracking.clone()
        };
        assert_eq!(
            existing.target(),
            CreateWorktreeTarget::ExistingBranch {
                branch_name: "topic".to_string()
            }
        );
        assert_eq!(existing.upstream(), None);
        assert_eq!(existing.remote_to_fetch(), None);

        let new_branch = NewWorktreeRequest {
            branch: WorktreeBranch::New {
                name: "feature/y".to_string(),
                base_ref: "refs/remotes/origin/main".to_string(),
                base_remote: RemoteBranchName::parse("origin/main"),
            },
            ..tracking
        };
        assert_eq!(
            new_branch.target(),
            CreateWorktreeTarget::NewBranch {
                branch_name: "feature/y".to_string(),
                base_sha: Some("refs/remotes/origin/main".to_string()),
            }
        );
        assert_eq!(new_branch.upstream(), None);
        assert_eq!(
            new_branch
                .remote_to_fetch()
                .map(RemoteBranchName::display_name),
            Some("origin/main".to_string())
        );
    }

    fn branch_without_commits(ref_name: &str) -> Branch {
        Branch {
            slashed_remote: None,
            most_recent_commit: None,
            ..branch(ref_name, false, 0)
        }
    }

    fn bare_worktree(path: &str, branch: Option<&str>) -> GitWorktree {
        GitWorktree {
            is_bare: true,
            ..worktree(path, branch, false)
        }
    }

    fn loaded(
        branches: Vec<Branch>,
        worktrees: Vec<GitWorktree>,
        default_branch: Option<&str>,
    ) -> LoadedRefs {
        LoadedRefs::new(RepositoryRefs {
            branches,
            worktrees,
            default_branch: default_branch.map(|name| SharedString::from(name.to_string())),
            anchor_path: PathBuf::from("/work/app"),
        })
    }

    fn local_entry(name: &str) -> BranchEntry {
        BranchEntry {
            name: SharedString::from(name.to_string()),
            kind: RefKind::Local,
            is_head: false,
            is_default: false,
            checked_out_at: None,
            upstream: None,
        }
    }

    fn remote_entry(name: &str) -> BranchEntry {
        BranchEntry {
            kind: RefKind::Remote(RemoteBranchName::parse(name).expect("a remote branch name")),
            ..local_entry(name)
        }
    }

    #[test]
    fn branch_names_git_refuses_are_refused_wherever_the_problem_sits() {
        let long_invalid = format!("{}..{}", "a".repeat(200), "b".repeat(200));
        for invalid in [
            "-",
            "--",
            "-x/y",
            "/",
            "//",
            "a/",
            "/a",
            "a//b",
            ".",
            "..",
            "...",
            "..x",
            "x..",
            "a/../b",
            "a/./b",
            "a/.b",
            ".a/b",
            "a.",
            "a/b.",
            "a/.",
            ".lock",
            "a.lock",
            "a/b.lock",
            "a.lock/b",
            "a/.lock/b",
            "@{",
            "@{u}",
            "a@{1}",
            "main@{upstream}",
            "a b",
            " a",
            "a ",
            "a\tb",
            "a\nb",
            "a\rb",
            "a\0b",
            "\u{1b}[31m",
            "a\u{7f}",
            "a~1",
            "a^2",
            "a:b",
            "a?",
            "a*",
            "a[0]",
            "a\\b",
            long_invalid.as_str(),
        ] {
            assert!(!is_valid_branch_name(invalid), "{invalid:?} is refused");
        }
    }

    #[test]
    fn branch_names_git_accepts_are_accepted_however_unusual() {
        let long_name = "x".repeat(1_000);
        let long_nested = vec!["segment"; 100].join("/");
        for valid in [
            "a",
            "@x",
            "x@",
            "@@",
            "a@b",
            "a{b}",
            "a}",
            "a-",
            "a_",
            "a/-b",
            "a.b",
            "a.b.c",
            "a.lock.b",
            "a.lockx",
            "lock",
            "head/x",
            "refs/heads/x",
            "a/b/c/d/e/f",
            "1",
            "2024.01.01",
            "ветка/фикс",
            "日本語",
            "🚀-launch",
            "a\u{a0}b",
            "a'b",
            "a\"b",
            "a#b",
            "a!b",
            "a$b",
            "a%b",
            "a&b",
            "a=b",
            "a+b",
            "a,b",
            "a;b",
            "a<b>",
            "a|b",
            long_name.as_str(),
            long_nested.as_str(),
        ] {
            assert!(is_valid_branch_name(valid), "{valid:?} is accepted");
        }
    }

    #[test]
    fn head_is_reserved_in_any_letter_case_but_only_as_the_whole_name() {
        let refs = sample_refs();
        for reserved in ["HEAD", "head", "Head", "hEaD"] {
            assert_eq!(
                new_branch_problem(reserved, &refs).as_deref(),
                Some("HEAD is a reserved keyword"),
                "{reserved}"
            );
        }
        for allowed in ["HEADS", "my-head", "HEAD/x", "x/HEAD", "heads"] {
            assert_eq!(new_branch_problem(allowed, &refs), None, "{allowed}");
        }
    }

    #[test]
    fn an_empty_repository_has_nothing_to_conflict_with() {
        let refs = LoadedRefs::new(RepositoryRefs::default());
        assert_eq!(new_branch_problem("main", &refs), None);
        assert_eq!(new_branch_problem("feature/x/y", &refs), None);
        assert_eq!(new_branch_problem("ветка", &refs), None);
        assert_eq!(
            new_branch_problem("", &refs).as_deref(),
            Some("Specify name for the new branch")
        );
        assert_eq!(
            new_branch_problem("a..b", &refs).as_deref(),
            Some("a..b is not a valid branch name")
        );
    }

    #[test]
    fn a_new_branch_conflicts_with_every_ancestor_and_descendant_branch() {
        let refs = loaded(
            vec![
                branch("refs/heads/a/b/c", false, 2),
                branch("refs/heads/x", true, 1),
            ],
            Vec::new(),
            None,
        );
        let problem = |name: &str| new_branch_problem(name, &refs);
        assert_eq!(
            problem("a").as_deref(),
            Some("Branch name a conflicts with local branch directory with the same name")
        );
        assert_eq!(
            problem("a/b").as_deref(),
            Some("Branch name a/b conflicts with local branch directory with the same name")
        );
        assert_eq!(
            problem("a/b/c").as_deref(),
            Some("Branch a/b/c already exists; choose Existing Branch to check it out")
        );
        assert_eq!(
            problem("a/b/c/d").as_deref(),
            Some("Branch name a/b/c/d conflicts with local branch a/b/c")
        );
        assert_eq!(
            problem("x/y/z").as_deref(),
            Some("Branch name x/y/z conflicts with local branch x")
        );
        for free in ["ab", "a/bc", "a/b/cd", "a/b/c-d", "xy", "y/x", "b/c"] {
            assert_eq!(problem(free), None, "{free} is free");
        }
    }

    #[test]
    fn the_first_problem_with_a_new_branch_name_is_reported() {
        let refs = loaded(
            vec![
                branch("refs/heads/ветка", true, 2),
                branch("refs/remotes/origin/ветка", false, 1),
            ],
            Vec::new(),
            None,
        );
        assert_eq!(
            new_branch_problem("ветка", &refs).as_deref(),
            Some("Branch ветка already exists; choose Existing Branch to check it out"),
            "an existing local branch wins over the remote conflict"
        );
        assert_eq!(
            new_branch_problem("ветка/..", &refs).as_deref(),
            Some("ветка/.. is not a valid branch name"),
            "an invalid name is reported before any conflict"
        );
        assert_eq!(
            new_branch_problem("origin/ветка", &refs).as_deref(),
            Some("Branch name origin/ветка conflicts with remote branch with the same name")
        );
    }

    #[test]
    fn a_new_branch_conflicts_only_with_a_remote_branch_of_the_same_full_name() {
        let refs = loaded(
            vec![
                branch("refs/heads/main", true, 2),
                branch("refs/remotes/origin/review", false, 1),
                branch("refs/remotes/origin/feature/deep", false, 1),
            ],
            Vec::new(),
            None,
        );
        for free in [
            "origin",
            "review",
            "origin/review/x",
            "origin/feature",
            "upstream/review",
        ] {
            assert_eq!(new_branch_problem(free, &refs), None, "{free} is free");
        }
        assert!(new_branch_problem("origin/feature/deep", &refs).is_some());
    }

    #[test]
    fn folder_name_problems_cover_names_no_folder_can_have() {
        for (name, problem) in [
            ("", Some("Specify the name of the worktree folder")),
            (".", Some(". cannot be a folder name")),
            ("..", Some(".. cannot be a folder name")),
            ("/", Some("The folder name cannot contain /, \\ or :")),
            ("a/b", Some("The folder name cannot contain /, \\ or :")),
            ("a\\b", Some("The folder name cannot contain /, \\ or :")),
            ("a:b", Some("The folder name cannot contain /, \\ or :")),
            (":", Some("The folder name cannot contain /, \\ or :")),
            ("../x", Some("The folder name cannot contain /, \\ or :")),
            ("...", None),
            (".hidden", None),
            ("-dash", None),
            ("мой проект", None),
            ("🚀", None),
            ("a b", None),
            ("v1.0", None),
        ] {
            assert_eq!(folder_name_problem(name).as_deref(), problem, "{name:?}");
        }
        assert_eq!(folder_name_problem(&"x".repeat(300)), None);
    }

    #[test]
    fn folder_names_replace_every_character_a_file_name_cannot_hold() {
        for (branch, folder) in [
            ("a/b/c", "a_b_c"),
            ("a\tb", "a_b"),
            ("a\nb", "a_b"),
            ("a\u{3000}b", "a_b"),
            ("a b  c", "a_b__c"),
            ("a:b", "a_b"),
            ("a\\b", "a_b"),
            ("feature/", "feature"),
            ("x-_.", "x"),
            ("x.-_", "x"),
            ("-x", "-x"),
            ("_x", "_x"),
            (".x", ".x"),
            ("v1.0", "v1.0"),
            ("", "worktree"),
            ("/", "worktree"),
            ("...", "worktree"),
            ("-", "worktree"),
            ("   ", "worktree"),
            ("ветка/фикс", "ветка_фикс"),
            ("🚀/launch", "🚀_launch"),
            ("日本語", "日本語"),
            ("release/2024.01", "release_2024.01"),
        ] {
            assert_eq!(worktree_folder_name(branch), folder, "{branch:?}");
        }
    }

    #[test]
    fn long_branch_names_keep_their_whole_folder_name() {
        let branch = format!("{}/{}", "team".repeat(50), "fix".repeat(50));
        let folder = worktree_folder_name(&branch);
        assert_eq!(folder.chars().count(), branch.chars().count());
        assert_eq!(folder, branch.replace('/', "_"));
        assert_eq!(folder_name_problem(&folder), None);
    }

    #[test]
    fn locations_resolve_like_the_preview_shows_them() {
        let home = util::paths::home_dir().clone();
        for (input, resolved) in [
            (path!("/"), PathBuf::from(path!("/"))),
            (path!("/.."), PathBuf::from(path!("/"))),
            (path!("/a/b/../../.."), PathBuf::from(path!("/"))),
            (path!("/a/./b/"), PathBuf::from(path!("/a/b"))),
            (path!("/a/b/."), PathBuf::from(path!("/a/b"))),
            (path!("/a b/c"), PathBuf::from(path!("/a b/c"))),
            (path!("/ünï/мой/🚀"), PathBuf::from(path!("/ünï/мой/🚀"))),
            ("~/", home.clone()),
            ("~/./trees/..", home.clone()),
            ("~/a b", home.join("a b")),
        ] {
            assert_eq!(resolve_location(input), Ok(resolved), "{input:?}");
        }
        assert_eq!(
            resolve_location("\t/work/trees\n"),
            Ok(PathBuf::from("/work/trees")),
            "surrounding whitespace is not part of the location"
        );
        assert_eq!(
            resolve_location("~/../shared"),
            Ok(home
                .parent()
                .map(|parent| parent.join("shared"))
                .unwrap_or_else(|| PathBuf::from("/shared")))
        );
    }

    #[test]
    fn locations_that_are_not_absolute_are_refused() {
        for relative in [
            "~user/trees",
            "./trees",
            "../trees",
            "trees/x",
            "ветка",
            "~~",
        ] {
            assert_eq!(
                resolve_location(relative),
                Err("The location must be an absolute path".to_string()),
                "{relative:?}"
            );
        }
        for empty in ["", " ", "\t", "\n", " \r\n "] {
            assert_eq!(
                resolve_location(empty),
                Err("Specify where to put the worktree".to_string()),
                "{empty:?}"
            );
        }
    }

    #[test]
    fn an_empty_repository_offers_no_branch() {
        let refs = LoadedRefs::new(RepositoryRefs::default());
        assert!(refs.bases.is_empty());
        assert!(refs.checkouts.is_empty());
        assert!(refs.entries(BranchMode::New).is_empty());
        assert!(refs.entries(BranchMode::Existing).is_empty());
        assert!(refs.candidates(BranchMode::New).is_empty());
        assert_eq!(refs.default_base(), None);
        assert_eq!(refs.default_checkout(), None);
        assert_eq!(refs.find(BranchMode::New, "main"), None);
        assert_eq!(refs.find_checkout("origin/main"), None);
        assert_eq!(refs.find_checkout(""), None);
    }

    #[test]
    fn a_repository_with_only_remote_branches_checks_them_out_as_tracking_branches() {
        let refs = loaded(
            vec![
                branch("refs/remotes/origin/feature", false, 5),
                branch("refs/remotes/origin/main", false, 1),
                branch("refs/remotes/origin/HEAD", false, 9),
            ],
            Vec::new(),
            Some("origin/main"),
        );
        assert_eq!(names(&refs.bases), ["origin/main", "origin/feature"]);
        assert_eq!(names(&refs.checkouts), ["origin/main", "origin/feature"]);
        assert!(refs.bases.iter().all(BranchEntry::is_remote));
        assert_eq!(
            refs.default_base().map(|entry| entry.name.as_ref()),
            Some("origin/main")
        );
        assert_eq!(
            refs.default_checkout().map(|entry| entry.name.as_ref()),
            Some("origin/main")
        );
        let feature = refs.find_checkout("origin/feature").expect("listed");
        assert_eq!(
            feature.kind,
            RefKind::Remote(RemoteBranchName {
                remote_name: "origin".to_string(),
                branch_name: "feature".to_string(),
            })
        );
        assert_eq!(feature.local_branch_name(), "feature");
        assert_eq!(
            refs.find_checkout("refs/remotes/origin/feature"),
            None,
            "the lists hold short names"
        );
    }

    #[test]
    fn a_detached_head_without_a_remote_default_starts_from_the_newest_branch() {
        let refs = loaded(
            vec![
                branch("refs/heads/old", false, 1),
                branch("refs/heads/new", false, 9),
                branch("refs/remotes/origin/newest", false, 99),
            ],
            Vec::new(),
            None,
        );
        assert_eq!(names(&refs.bases), ["new", "old", "origin/newest"]);
        assert_eq!(
            refs.default_base().map(|entry| entry.name.as_ref()),
            Some("new"),
            "local branches come before remote ones even when older"
        );
        assert!(refs.bases.iter().all(|entry| !entry.is_head));
    }

    #[test]
    fn a_default_branch_that_is_not_listed_falls_back_to_the_current_branch() {
        let refs = loaded(
            vec![
                branch("refs/heads/develop", false, 9),
                branch("refs/heads/main", true, 1),
                branch("refs/remotes/upstream/main", false, 5),
            ],
            Vec::new(),
            Some("origin/main"),
        );
        assert!(refs.bases.iter().all(|entry| !entry.is_default));
        assert_eq!(
            refs.default_base().map(|entry| entry.name.as_ref()),
            Some("main")
        );
    }

    #[test]
    fn only_the_remote_branch_named_as_default_is_the_default() {
        let refs = loaded(
            vec![
                branch("refs/remotes/upstream/main", false, 9),
                branch("refs/remotes/origin/main", false, 1),
            ],
            Vec::new(),
            Some("origin/main"),
        );
        let defaults: Vec<&str> = refs
            .bases
            .iter()
            .filter(|entry| entry.is_default)
            .map(|entry| entry.name.as_ref())
            .collect();
        assert_eq!(defaults, ["origin/main"]);
        assert_eq!(names(&refs.bases), ["origin/main", "upstream/main"]);
    }

    #[test]
    fn branches_without_commits_sort_last_and_ties_sort_by_name() {
        let refs = loaded(
            vec![
                branch_without_commits("refs/heads/zeta"),
                branch("refs/heads/beta", false, 5),
                branch_without_commits("refs/heads/alpha"),
                branch("refs/heads/alpha2", false, 5),
                branch("refs/heads/gamma", false, 7),
                branch_without_commits("refs/remotes/origin/b"),
                branch_without_commits("refs/remotes/origin/a"),
                branch("refs/remotes/origin/c", false, 1),
            ],
            Vec::new(),
            None,
        );
        assert_eq!(
            names(&refs.bases),
            [
                "gamma", "alpha2", "beta", "alpha", "zeta", "origin/c", "origin/a", "origin/b"
            ]
        );
    }

    #[test]
    fn the_current_branch_leads_even_when_it_is_the_oldest() {
        let refs = loaded(
            vec![
                branch("refs/heads/fresh", false, 100),
                branch_without_commits("refs/heads/unborn"),
            ],
            Vec::new(),
            None,
        );
        assert_eq!(names(&refs.bases), ["fresh", "unborn"]);
        let refs = loaded(
            vec![
                branch("refs/heads/fresh", false, 100),
                Branch {
                    slashed_remote: None,
                    is_head: true,
                    ..branch_without_commits("refs/heads/unborn")
                },
            ],
            Vec::new(),
            None,
        );
        assert_eq!(names(&refs.bases), ["unborn", "fresh"]);
        assert_eq!(
            refs.default_base().map(|entry| entry.name.as_ref()),
            Some("unborn")
        );
    }

    #[test]
    fn remote_heads_and_malformed_remote_refs_are_left_out() {
        let refs = loaded(
            vec![
                branch("refs/heads/main", true, 1),
                branch("refs/remotes/origin/HEAD", false, 1),
                branch("refs/remotes/upstream/HEAD", false, 1),
                branch("refs/remotes/weird", false, 1),
                branch("refs/remotes/origin/", false, 1),
                branch("refs/remotes//orphan", false, 1),
                branch("refs/remotes/origin/feature/HEAD", false, 1),
                branch("refs/remotes/origin/HEADS", false, 1),
            ],
            Vec::new(),
            None,
        );
        assert_eq!(
            names(&refs.bases),
            ["main", "origin/HEADS", "origin/feature/HEAD"],
            "only a remote's own HEAD is left out"
        );
    }

    #[test]
    fn remote_twins_of_a_local_branch_are_hidden_for_every_remote() {
        let refs = loaded(
            vec![
                branch("refs/heads/x", true, 1),
                branch("refs/remotes/origin/x", false, 3),
                branch("refs/remotes/upstream/x", false, 2),
                branch("refs/remotes/fork/y", false, 1),
                branch("refs/remotes/fork/feature/x", false, 1),
            ],
            Vec::new(),
            None,
        );
        assert_eq!(
            names(&refs.bases),
            ["x", "origin/x", "upstream/x", "fork/feature/x", "fork/y"]
        );
        assert_eq!(
            names(&refs.checkouts),
            ["x", "fork/feature/x", "fork/y"],
            "a nested branch whose last segment matches is no twin"
        );
        for twin in ["origin/x", "upstream/x"] {
            assert_eq!(
                refs.find_checkout(twin).map(|entry| entry.name.as_ref()),
                Some("x"),
                "{twin} checks out the local branch"
            );
        }
    }

    #[test]
    fn nested_and_unicode_branches_keep_their_names() {
        let refs = loaded(
            vec![
                branch("refs/heads/feature/ünï/fix", true, 2),
                branch("refs/remotes/origin/feature/ünï/fix", false, 2),
                branch("refs/remotes/origin/ветка/🚀", false, 1),
            ],
            vec![worktree("/work/trees/ünï", Some("feature/ünï/fix"), false)],
            None,
        );
        assert_eq!(
            names(&refs.checkouts),
            ["feature/ünï/fix", "origin/ветка/🚀"]
        );
        assert_eq!(
            refs.find_checkout("origin/feature/ünï/fix")
                .and_then(|entry| entry.checked_out_at.clone()),
            Some(PathBuf::from("/work/trees/ünï"))
        );
        let rocket = refs.find_checkout("origin/ветка/🚀").expect("listed");
        assert_eq!(rocket.local_branch_name(), "ветка/🚀");
        assert_eq!(rocket.git_ref(), "refs/remotes/origin/ветка/🚀");
    }

    #[test]
    fn only_branches_checked_out_in_a_worktree_with_files_are_marked() {
        let refs = loaded(
            vec![
                branch("refs/heads/main", true, 4),
                branch("refs/heads/bare-branch", false, 3),
                branch("refs/heads/feature/x", false, 2),
                branch("refs/heads/free", false, 1),
            ],
            vec![
                worktree("/work/app", Some("main"), true),
                bare_worktree("/work/app.git", Some("bare-branch")),
                worktree("/work/trees/x", Some("feature/x"), false),
                worktree("/work/trees/detached", None, false),
                GitWorktree {
                    ref_name: Some("refs/tags/v1".into()),
                    ..worktree("/work/trees/tag", None, false)
                },
            ],
            None,
        );
        let checked_out = |name: &str| {
            refs.find(BranchMode::Existing, name)
                .and_then(|entry| entry.checked_out_at.clone())
        };
        assert_eq!(checked_out("main"), Some(PathBuf::from("/work/app")));
        assert_eq!(checked_out("bare-branch"), None);
        assert_eq!(
            checked_out("feature/x"),
            Some(PathBuf::from("/work/trees/x"))
        );
        assert_eq!(checked_out("free"), None);
        assert_eq!(
            refs.default_checkout().map(|entry| entry.name.as_ref()),
            Some("bare-branch")
        );
        for path in [
            "/work/app",
            "/work/app.git",
            "/work/trees/x",
            "/work/trees/detached",
            "/work/trees/tag",
        ] {
            assert!(refs.worktree_paths.contains(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn with_every_branch_checked_out_the_first_one_is_still_offered() {
        let refs = loaded(
            vec![
                branch("refs/heads/main", true, 2),
                branch("refs/heads/topic", false, 1),
            ],
            vec![
                worktree("/work/app", Some("main"), true),
                worktree("/work/trees/topic", Some("topic"), false),
            ],
            None,
        );
        assert_eq!(
            refs.default_checkout().map(|entry| entry.name.as_ref()),
            Some("main")
        );
    }

    #[test]
    fn filter_candidates_point_back_at_their_entries() {
        let refs = sample_refs();
        for mode in [BranchMode::New, BranchMode::Existing] {
            let entries = refs.entries(mode);
            let candidates = refs.candidates(mode);
            assert_eq!(entries.len(), candidates.len());
            for (index, candidate) in candidates.iter().enumerate() {
                assert_eq!(candidate.id, index);
                assert_eq!(
                    Some(candidate.string.as_str()),
                    entries.get(index).map(|entry| entry.name.as_ref())
                );
            }
        }
        assert!(candidates(&[]).is_empty());
    }

    #[test]
    fn entries_name_their_git_ref_and_the_local_branch_they_check_out() {
        let local = local_entry("feature/x");
        assert_eq!(local.git_ref(), "refs/heads/feature/x");
        assert_eq!(local.local_branch_name(), "feature/x");
        assert!(!local.is_remote());

        let remote = remote_entry("upstream/feature/x");
        assert_eq!(remote.git_ref(), "refs/remotes/upstream/feature/x");
        assert_eq!(remote.local_branch_name(), "feature/x");
        assert!(remote.is_remote());

        let tag = other_ref("refs/tags/v1.0");
        assert_eq!(tag.git_ref(), "refs/tags/v1.0");
        assert_eq!(tag.local_branch_name(), "v1.0");
        assert!(!tag.is_remote());
    }

    #[test]
    fn refs_the_lists_do_not_hold_keep_their_full_ref_and_a_short_name() {
        for (git_ref, name) in [
            ("refs/tags/v1.0", "v1.0"),
            ("refs/tags/release/2024", "release/2024"),
            ("refs/heads/main", "main"),
            ("refs/heads/ветка", "ветка"),
            ("refs/remotes/origin/x", "refs/remotes/origin/x"),
            ("HEAD", "HEAD"),
            ("deadbeef", "deadbeef"),
            ("", ""),
        ] {
            let entry = other_ref(git_ref);
            assert_eq!(entry.name.as_ref(), name, "{git_ref:?}");
            assert_eq!(
                entry.kind,
                RefKind::Other {
                    git_ref: git_ref.to_string()
                }
            );
            assert_eq!(entry.git_ref(), git_ref);
            assert!(!entry.is_head && !entry.is_default);
            assert_eq!(entry.checked_out_at, None);
            assert_eq!(entry.badge(), None);
        }
    }

    #[test]
    fn badges_name_the_worktree_first_then_the_current_then_the_default_branch() {
        let checked_out = |path: &str| BranchEntry {
            checked_out_at: Some(PathBuf::from(path)),
            ..local_entry("main")
        };
        assert_eq!(
            checked_out("/work/trees/topic").badge().as_deref(),
            Some("in topic")
        );
        assert_eq!(
            checked_out("/work/trees/мой проект").badge().as_deref(),
            Some("in мой проект")
        );
        assert_eq!(checked_out("/").badge().as_deref(), Some("in /"));
        assert_eq!(
            BranchEntry {
                is_head: true,
                is_default: true,
                ..checked_out("/work/app")
            }
            .badge()
            .as_deref(),
            Some("in app"),
            "where the branch is checked out matters most"
        );
        assert_eq!(
            BranchEntry {
                is_head: true,
                is_default: true,
                ..local_entry("main")
            }
            .badge()
            .as_deref(),
            Some("current")
        );
        assert_eq!(
            BranchEntry {
                is_default: true,
                ..remote_entry("origin/main")
            }
            .badge()
            .as_deref(),
            Some("default")
        );
        assert_eq!(local_entry("main").badge(), None);
        assert_eq!(remote_entry("origin/main").badge(), None);
    }

    #[test]
    fn sample_refs_badge_the_branches_it_marks() {
        let refs = sample_refs();
        let badges: Vec<(&str, Option<String>)> = refs
            .bases
            .iter()
            .map(|entry| {
                (
                    entry.name.as_ref(),
                    entry.badge().map(|badge| badge.to_string()),
                )
            })
            .collect();
        assert_eq!(
            badges,
            [
                ("main", Some("in app".to_string())),
                ("feature/x", None),
                ("release", None),
                ("topic", Some("in topic".to_string())),
                ("origin/main", Some("default".to_string())),
                ("origin/review", None),
                ("origin/topic", None),
            ]
        );
    }

    #[test]
    fn requests_name_their_branch_and_fall_back_to_it_for_the_folder() {
        let remote = RemoteBranchName::parse("origin/feature/x").expect("a remote branch");
        let tracking = NewWorktreeRequest {
            repository: PathBuf::from("/work/app"),
            path: PathBuf::from("/"),
            branch: WorktreeBranch::Tracking { remote },
        };
        assert_eq!(tracking.branch_name(), "feature/x");
        assert_eq!(tracking.folder_name(), "feature/x");
        assert_eq!(
            tracking.target(),
            CreateWorktreeTarget::NewBranch {
                branch_name: "feature/x".to_string(),
                base_sha: Some("refs/remotes/origin/feature/x".to_string()),
            }
        );
        assert_eq!(
            tracking.upstream(),
            Some(("feature/x".to_string(), "origin/feature/x".to_string()))
        );

        let from_local = NewWorktreeRequest {
            path: PathBuf::from("/work/trees/мой проект"),
            branch: WorktreeBranch::New {
                name: "spike".to_string(),
                base_ref: "refs/heads/main".to_string(),
                base_remote: None,
            },
            ..tracking.clone()
        };
        assert_eq!(from_local.branch_name(), "spike");
        assert_eq!(from_local.folder_name(), "мой проект");
        assert_eq!(from_local.remote_to_fetch(), None);
        assert_eq!(
            from_local.branch_target(),
            NewWorktreeBranchTarget::ExistingBranch {
                name: "spike".to_string()
            }
        );

        let existing = NewWorktreeRequest {
            branch: WorktreeBranch::Existing {
                name: "topic".to_string(),
            },
            ..tracking
        };
        assert_eq!(
            existing.branch_target(),
            NewWorktreeBranchTarget::ExistingBranch {
                name: "topic".to_string()
            }
        );
        assert_eq!(existing.folder_name(), "topic");
    }

    #[test]
    fn repositories_are_named_after_their_folder() {
        for (work_directory, name) in [
            ("/work/app", "app"),
            ("/work/app/", "app"),
            ("/work/мой репо", "мой репо"),
            ("/work/🚀", "🚀"),
            ("/", "/"),
        ] {
            let repository = WorktreeFormRepository::new(PathBuf::from(work_directory));
            assert_eq!(repository.name.as_ref(), name, "{work_directory}");
            assert_eq!(repository.work_directory, PathBuf::from(work_directory));
        }
    }

    #[test]
    fn remembered_choices_read_back_what_was_written() {
        let choices = RememberedChoices {
            location: Some("/work/мои деревья".to_string()),
            mode: Some(BranchMode::Existing),
        };
        let json = serde_json::to_string(&choices).expect("serializable");
        assert_eq!(
            serde_json::from_str::<RememberedChoices>(&json).ok(),
            Some(choices)
        );
        let empty = serde_json::to_string(&RememberedChoices::default()).expect("serializable");
        assert_eq!(
            serde_json::from_str::<RememberedChoices>(&empty).ok(),
            Some(RememberedChoices::default())
        );
    }

    #[test]
    fn remembered_choices_keep_what_they_can_read_and_refuse_the_rest() {
        for (raw, expected) in [
            ("{}", Some(RememberedChoices::default())),
            (
                r#"{"mode":"existing"}"#,
                Some(RememberedChoices {
                    mode: Some(BranchMode::Existing),
                    ..RememberedChoices::default()
                }),
            ),
            (
                r#"{"mode":"new","base":"main","location":null}"#,
                Some(RememberedChoices {
                    mode: Some(BranchMode::New),
                    location: None,
                }),
            ),
            (
                r#"{"base":"main","written_by":"a later version"}"#,
                Some(RememberedChoices::default()),
            ),
            (r#"{"mode":"Existing"}"#, None),
            (r#"{"mode":"bogus"}"#, None),
            (r#"{"mode":1}"#, None),
            (r#"{"base":["main"]}"#, Some(RememberedChoices::default())),
            ("null", None),
            ("[]", None),
            ("\"main\"", None),
            ("", None),
            ("{", None),
            ("not json", None),
        ] {
            assert_eq!(
                serde_json::from_str::<RememberedChoices>(raw).ok(),
                expected,
                "{raw:?}"
            );
        }
    }

    #[test]
    fn branch_modes_are_stored_in_snake_case_and_default_to_a_new_branch() {
        assert_eq!(BranchMode::default(), BranchMode::New);
        for (mode, stored) in [
            (BranchMode::New, "\"new\""),
            (BranchMode::Existing, "\"existing\""),
        ] {
            assert_eq!(serde_json::to_string(&mode).ok().as_deref(), Some(stored));
            assert_eq!(serde_json::from_str::<BranchMode>(stored).ok(), Some(mode));
        }
        assert!(serde_json::from_str::<BranchMode>("\"New\"").is_err());
        assert!(serde_json::from_str::<BranchMode>("\"\"").is_err());
    }

    #[test]
    fn remembered_choices_are_kept_apart_per_repository() {
        let app = remembered_choices_key(Path::new("/work/app"));
        assert_eq!(app, "git_worktree_form:/work/app");
        assert_ne!(app, remembered_choices_key(Path::new("/work/app2")));
        assert_ne!(app, remembered_choices_key(Path::new("/work/App")));
        assert_eq!(
            remembered_choices_key(Path::new("/work/мой репо")),
            "git_worktree_form:/work/мой репо"
        );
    }

    fn new_branch_choice<'a>(name: &str, base: Option<&'a BranchEntry>) -> BranchChoice<'a> {
        BranchChoice {
            mode: BranchMode::New,
            new_branch_name: name.to_string(),
            base,
            checkout: None,
        }
    }

    fn checkout_choice(checkout: Option<&BranchEntry>) -> BranchChoice<'_> {
        BranchChoice {
            mode: BranchMode::Existing,
            new_branch_name: String::new(),
            base: None,
            checkout,
        }
    }

    #[test]
    fn the_worktree_path_joins_the_location_and_a_valid_folder_name() {
        let location = || Ok(PathBuf::from("/work/trees"));
        assert_eq!(
            worktree_path_for(location(), "spike"),
            Some(PathBuf::from("/work/trees/spike"))
        );
        assert_eq!(
            worktree_path_for(location(), "мой проект"),
            Some(PathBuf::from("/work/trees/мой проект"))
        );
        assert_eq!(
            worktree_path_for(Ok(PathBuf::from("/")), "x"),
            Some(PathBuf::from("/x"))
        );
        for invalid in ["", ".", "..", "a/b", "a:b", "a\\b"] {
            assert_eq!(worktree_path_for(location(), invalid), None, "{invalid:?}");
        }
        assert_eq!(
            worktree_path_for(Err("The location must be an absolute path".into()), "x"),
            None
        );
    }

    #[test]
    fn location_problems_name_the_folder_before_the_location_and_the_disk() {
        let unreadable = PathStatus::Unreadable("denied".to_string());
        assert_eq!(
            location_problem_for(
                "",
                Err("Specify where to put the worktree".into()),
                None,
                &unreadable
            )
            .as_deref(),
            Some("Specify the name of the worktree folder")
        );
        assert_eq!(
            location_problem_for(
                "x",
                Err("The location must be an absolute path".into()),
                None,
                &unreadable
            )
            .as_deref(),
            Some("The location must be an absolute path")
        );
    }

    #[test]
    fn location_problems_follow_what_the_disk_check_found() {
        let problem = |status: PathStatus| {
            location_problem_for("spike", Ok(PathBuf::from("/work/trees")), None, &status)
        };
        assert_eq!(problem(PathStatus::Checking), None);
        assert_eq!(problem(PathStatus::Available), None);
        assert_eq!(
            problem(PathStatus::NotEmpty).as_deref(),
            Some("/work/trees/spike already exists and is not empty")
        );
        assert_eq!(
            problem(PathStatus::NotADirectory).as_deref(),
            Some("/work/trees/spike is a file")
        );
        assert_eq!(
            problem(PathStatus::UnderAFile(PathBuf::from("/work/trees"))).as_deref(),
            Some("/work/trees is a file"),
            "the file in the way is named, not the folder that cannot be made"
        );
        assert_eq!(
            problem(PathStatus::Unreadable(
                "Permission denied (os error 13)".into()
            ))
            .as_deref(),
            Some("Cannot read /work/trees/spike: Permission denied (os error 13)")
        );
        assert_eq!(
            problem(PathStatus::Unreadable(String::new())).as_deref(),
            Some("Cannot read /work/trees/spike: ")
        );
    }

    #[test]
    fn an_existing_worktree_is_reported_whatever_the_disk_says() {
        let mut worktree_paths = HashSet::default();
        worktree_paths.insert(PathBuf::from("/work/trees/topic"));
        for status in [
            PathStatus::Checking,
            PathStatus::Available,
            PathStatus::NotEmpty,
            PathStatus::NotADirectory,
        ] {
            assert_eq!(
                location_problem_for(
                    "topic",
                    Ok(PathBuf::from("/work/trees")),
                    Some(&worktree_paths),
                    &status
                )
                .as_deref(),
                Some("A worktree already exists at /work/trees/topic"),
                "{status:?}"
            );
        }
        assert_eq!(
            location_problem_for(
                "other",
                Ok(PathBuf::from("/work/trees")),
                Some(&worktree_paths),
                &PathStatus::Available
            ),
            None
        );
        assert_eq!(
            location_problem_for(
                "topic",
                Ok(PathBuf::from("/work/trees")),
                None,
                &PathStatus::Available
            ),
            None,
            "before the refs load no worktree is known"
        );
    }

    #[test]
    fn a_new_branch_needs_a_valid_free_name_and_a_base() {
        let refs = sample_refs();
        let main = local_entry("main");
        assert_eq!(
            branch_problem_for(&new_branch_choice("spike", Some(&main)), &refs),
            None
        );
        assert_eq!(
            branch_problem_for(&new_branch_choice("spike", None), &refs).as_deref(),
            Some("Choose the branch to base the new one on")
        );
        assert_eq!(
            branch_problem_for(&new_branch_choice("", None), &refs).as_deref(),
            Some("Specify name for the new branch"),
            "the name is reported before the base"
        );
        assert_eq!(
            branch_problem_for(&new_branch_choice("topic", Some(&main)), &refs).as_deref(),
            Some("Branch topic already exists; choose Existing Branch to check it out")
        );
        assert_eq!(
            branch_problem_for(&new_branch_choice("a b", Some(&main)), &refs).as_deref(),
            Some("a b is not a valid branch name")
        );
    }

    #[test]
    fn an_existing_branch_must_be_chosen_and_free() {
        let refs = sample_refs();
        assert_eq!(
            branch_problem_for(&checkout_choice(None), &refs).as_deref(),
            Some("Choose the branch to check out")
        );
        let free = local_entry("release");
        assert_eq!(
            branch_problem_for(&checkout_choice(Some(&free)), &refs),
            None
        );
        let busy = BranchEntry {
            checked_out_at: Some(PathBuf::from("/work/trees/topic")),
            ..local_entry("topic")
        };
        assert_eq!(
            branch_problem_for(&checkout_choice(Some(&busy)), &refs).as_deref(),
            Some("topic is checked out in /work/trees/topic")
        );
        let remote = remote_entry("origin/review");
        assert_eq!(
            branch_problem_for(&checkout_choice(Some(&remote)), &refs),
            None
        );
    }

    #[test]
    fn the_branch_name_typed_in_existing_mode_does_not_matter() {
        let refs = sample_refs();
        let free = local_entry("release");
        let choice = BranchChoice {
            new_branch_name: "bad name..".to_string(),
            ..checkout_choice(Some(&free))
        };
        assert_eq!(branch_problem_for(&choice, &refs), None);
        assert_eq!(
            worktree_branch(&choice, &refs),
            Ok(WorktreeBranch::Existing {
                name: "release".to_string()
            })
        );
    }

    #[test]
    fn a_new_branch_starts_from_the_git_ref_of_its_base() {
        let refs = sample_refs();
        for (base, base_ref, base_remote) in [
            (local_entry("main"), "refs/heads/main", None),
            (
                remote_entry("origin/feature/x"),
                "refs/remotes/origin/feature/x",
                RemoteBranchName::parse("origin/feature/x"),
            ),
            (other_ref("refs/tags/v1.0"), "refs/tags/v1.0", None),
            (other_ref("HEAD"), "HEAD", None),
        ] {
            assert_eq!(
                worktree_branch(&new_branch_choice("spike", Some(&base)), &refs),
                Ok(WorktreeBranch::New {
                    name: "spike".to_string(),
                    base_ref: base_ref.to_string(),
                    base_remote,
                }),
                "{base_ref}"
            );
        }
        assert_eq!(
            worktree_branch(&new_branch_choice("spike", None), &refs),
            Err("Choose the branch to base the new one on".to_string())
        );
    }

    #[test]
    fn a_checked_out_remote_branch_tracks_it_unless_a_local_twin_exists() {
        let refs = sample_refs();
        let review = remote_entry("origin/review");
        assert_eq!(
            worktree_branch(&checkout_choice(Some(&review)), &refs),
            Ok(WorktreeBranch::Tracking {
                remote: RemoteBranchName::parse("origin/review").expect("remote"),
            })
        );
        let topic = remote_entry("origin/topic");
        assert_eq!(
            worktree_branch(&checkout_choice(Some(&topic)), &refs),
            Ok(WorktreeBranch::Existing {
                name: "topic".to_string()
            })
        );
        let nested = remote_entry("upstream/feature/x");
        assert_eq!(
            worktree_branch(&checkout_choice(Some(&nested)), &refs),
            Ok(WorktreeBranch::Existing {
                name: "feature/x".to_string()
            }),
            "the twin of a nested remote branch is its whole branch name"
        );
        let tag = other_ref("refs/tags/v1.0");
        assert_eq!(
            worktree_branch(&checkout_choice(Some(&tag)), &refs),
            Ok(WorktreeBranch::Existing {
                name: "v1.0".to_string()
            })
        );
        assert_eq!(
            worktree_branch(&checkout_choice(None), &refs),
            Err("Choose the branch to check out".to_string())
        );
    }

    #[test]
    fn the_suggested_folder_follows_the_branch_the_mode_uses() {
        let main = local_entry("main");
        assert_eq!(
            suggested_folder_name(&new_branch_choice("feature/login", Some(&main))),
            "feature_login"
        );
        assert_eq!(
            suggested_folder_name(&new_branch_choice("", Some(&main))),
            ""
        );
        let remote = remote_entry("origin/feature/ünï");
        assert_eq!(
            suggested_folder_name(&checkout_choice(Some(&remote))),
            "feature_ünï",
            "a remote branch is named after the local branch it becomes"
        );
        assert_eq!(suggested_folder_name(&checkout_choice(None)), "");
        let tag = other_ref("refs/tags/v1.0");
        assert_eq!(suggested_folder_name(&checkout_choice(Some(&tag))), "v1.0");
    }

    #[test]
    fn the_location_is_remembered_only_when_it_differs_from_the_default() {
        let default = Some(PathBuf::from("/work/worktrees/app"));
        assert_eq!(
            choices_to_remember(
                Some(PathBuf::from("/work/worktrees/app")),
                default.clone(),
                BranchMode::New,
            ),
            RememberedChoices {
                location: None,
                mode: Some(BranchMode::New),
            }
        );
        assert_eq!(
            choices_to_remember(
                Some(PathBuf::from("/work/мои")),
                default.clone(),
                BranchMode::Existing,
            ),
            RememberedChoices {
                location: Some("/work/мои".to_string()),
                mode: Some(BranchMode::Existing),
            }
        );
        assert_eq!(
            choices_to_remember(Some(PathBuf::from("/x")), None, BranchMode::New).location,
            Some("/x".to_string())
        );
        assert_eq!(
            choices_to_remember(None, default, BranchMode::New).location,
            None
        );
    }

    #[test]
    fn recent_repositories_move_to_the_front_without_repeats_and_stay_few() {
        let path = |name: &str| PathBuf::from(format!("/work/{name}"));
        assert_eq!(
            with_recent_repository(Vec::new(), &path("a")),
            vec![path("a")]
        );
        assert_eq!(
            with_recent_repository(vec![path("a"), path("b"), path("c")], &path("c")),
            vec![path("c"), path("a"), path("b")]
        );
        assert_eq!(
            with_recent_repository(vec![path("a"), path("a")], &path("a")),
            vec![path("a")],
            "duplicates read back from the store are dropped too"
        );
        let many: Vec<PathBuf> = (0..MAX_RECENT_REPOSITORIES + 5)
            .map(|index| path(&index.to_string()))
            .collect();
        let recent = with_recent_repository(many, &path("new"));
        assert_eq!(recent.len(), MAX_RECENT_REPOSITORIES);
        assert_eq!(recent.first(), Some(&path("new")));
        assert_eq!(
            recent.last(),
            Some(&path(&(MAX_RECENT_REPOSITORIES - 2).to_string()))
        );
    }

    #[test]
    fn the_form_explains_why_refs_are_not_ready() {
        assert_eq!(
            RefsState::NoRepository.loaded().err().as_deref(),
            Some("Choose a repository")
        );
        assert_eq!(
            RefsState::Loading.loaded().err().as_deref(),
            Some("Loading branches…")
        );
        assert_eq!(
            RefsState::Failed(SharedString::new_static("fatal: not a git repository"))
                .loaded()
                .err()
                .as_deref(),
            Some("Cannot read the branches: fatal: not a git repository")
        );
        let refs = Arc::new(sample_refs());
        assert!(RefsState::Loaded(refs).loaded().is_ok());
    }

    fn init_test(cx: &mut TestAppContext) {
        zlog::init_test();
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(LoadThemes::JustBase, cx);
            AllLanguageSettings::register(cx);
            editor::init(cx);
            ProjectSettings::register(cx);
            WorktreeSettings::register(cx);
            WorkspaceSettings::register(cx);
            cx.set_global(db::AppDatabase::test_new());
        });
    }

    const DOT_GIT: &str = path!("/root/project/.git");

    async fn repository_project(
        branches: &[&str],
        cx: &mut TestAppContext,
    ) -> (Arc<FakeFs>, Entity<Project>) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        cx.update(|cx| <dyn Fs>::set_global(fs.clone(), cx));
        fs.insert_tree(
            path!("/root"),
            json!({
                "project": { ".git": {}, "src": { "main.rs": "fn main() {}" } },
                "other": { ".git": {}, "lib.rs": "" },
            }),
        )
        .await;
        fs.insert_branches(Path::new(DOT_GIT), branches);
        fs.insert_branches(Path::new(path!("/root/other/.git")), &["trunk", "api"]);
        let project = Project::test(
            fs.clone(),
            [
                path!("/root/project").as_ref(),
                path!("/root/other").as_ref(),
            ],
            cx,
        )
        .await;
        project
            .update(cx, |project, cx| project.git_scans_complete(cx))
            .await;
        (fs, project)
    }

    fn project_repository(
        project: &Entity<Project>,
        cx: &mut VisualTestContext,
    ) -> Entity<Repository> {
        project.read_with(cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .find(|repository| {
                    repository.read(cx).work_directory_abs_path.as_ref()
                        == Path::new(path!("/root/project"))
                })
                .cloned()
                .expect("the project repository is open")
        })
    }

    fn open_dialog(
        workspace: &Entity<Workspace>,
        prefill: NewWorktreePrefill,
        cx: &mut VisualTestContext,
    ) -> Entity<NewWorktreeForm> {
        let prefill = NewWorktreePrefill {
            repository: prefill
                .repository
                .or_else(|| Some(PathBuf::from(path!("/root/project")))),
            ..prefill
        };
        workspace.update_in(cx, |workspace, window, cx| {
            open_new_worktree_dialog(workspace, prefill, window, cx)
        });
        cx.run_until_parked();
        dialog_form(workspace, cx).expect("the New Worktree dialog is open")
    }

    fn dialog_form(
        workspace: &Entity<Workspace>,
        cx: &mut VisualTestContext,
    ) -> Option<Entity<NewWorktreeForm>> {
        workspace.read_with(cx, |workspace, cx| {
            workspace
                .active_modal::<NewWorktreeModal>(cx)
                .map(|modal| modal.read(cx).form().clone())
        })
    }

    fn set_text(editor: &Entity<Editor>, text: &str, cx: &mut VisualTestContext) {
        editor.update_in(cx, |editor, window, cx| editor.set_text(text, window, cx));
        cx.run_until_parked();
    }

    fn text(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
        editor.read_with(cx, |editor, cx| editor.text(cx))
    }

    fn choose(form: &Entity<NewWorktreeForm>, name: &str, cx: &mut VisualTestContext) {
        let list = form.read_with(cx, |form, _| form.branch_list().clone());
        list.update_in(cx, |picker, window, cx| {
            let index = picker
                .delegate
                .visible_entries()
                .iter()
                .position(|entry| entry.name.as_ref() == name)
                .unwrap_or_else(|| panic!("{name} is listed"));
            picker.set_selected_index(index, None, true, window, cx);
        });
        cx.run_until_parked();
    }

    fn request(
        form: &Entity<NewWorktreeForm>,
        cx: &mut VisualTestContext,
    ) -> Result<NewWorktreeRequest, String> {
        form.read_with(cx, |form, cx| form.request(cx))
    }

    fn submit(form: &Entity<NewWorktreeForm>, cx: &mut VisualTestContext) {
        form.update(cx, |form, cx| form.submit(false, cx));
        cx.run_until_parked();
    }

    async fn worktree_refs(
        repository: &Entity<Repository>,
        cx: &mut VisualTestContext,
    ) -> Vec<(PathBuf, Option<String>)> {
        repository
            .update(cx, |repository, _| repository.worktrees())
            .await
            .expect("the job ran")
            .expect("git listed the worktrees")
            .into_iter()
            .map(|worktree| {
                (
                    worktree.path,
                    worktree.ref_name.map(|ref_name| ref_name.to_string()),
                )
            })
            .collect()
    }

    fn active_roots(
        multi_workspace: &Entity<MultiWorkspace>,
        cx: &mut VisualTestContext,
    ) -> Vec<PathBuf> {
        multi_workspace.read_with(cx, |multi_workspace, cx| {
            multi_workspace
                .workspace()
                .read(cx)
                .root_paths(cx)
                .into_iter()
                .map(|path| path.to_path_buf())
                .collect()
        })
    }

    #[gpui::test]
    async fn the_branch_list_loads_for_the_chosen_repository(cx: &mut TestAppContext) {
        let (_fs, project) =
            repository_project(&["main", "topic", "origin/main", "origin/review"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);

        form.read_with(cx, |form, _| {
            assert_eq!(
                form.repositories()
                    .iter()
                    .map(|repository| repository.work_directory.clone())
                    .collect::<Vec<_>>(),
                [
                    PathBuf::from(path!("/root/other")),
                    PathBuf::from(path!("/root/project"))
                ]
            );
            assert_eq!(
                form.repository().map(|repository| repository.name.as_ref()),
                Some("project")
            );
            assert_eq!(form.mode(), BranchMode::New);
            let refs = form.loaded_refs().expect("the branches loaded");
            assert_eq!(
                names(&refs.bases),
                ["main", "topic", "origin/main", "origin/review"]
            );
            assert_eq!(
                form.chosen().map(|entry| entry.name.as_ref()),
                Some("origin/main"),
                "a new branch starts from the remote default branch"
            );
        });
        let list = form.read_with(cx, |form, _| form.branch_list().clone());
        list.read_with(cx, |picker, _| {
            assert_eq!(
                names(picker.delegate.entries()),
                ["main", "topic", "origin/main", "origin/review"]
            );
        });
        assert_eq!(
            text(
                &form.read_with(cx, |form, _| form.location_editor().clone()),
                cx
            ),
            path!("/root/worktrees/project")
        );

        form.update_in(cx, |form, window, cx| {
            let other = form.repositories()[0].clone();
            form.select_repository(other, window, cx);
            assert!(form.is_loading());
            assert!(form.loaded_refs().is_none());
        });
        cx.run_until_parked();
        form.read_with(cx, |form, _| {
            let refs = form
                .loaded_refs()
                .expect("the other repository's branches loaded");
            assert_eq!(names(&refs.bases), ["trunk", "api"]);
        });
        list.read_with(cx, |picker, _| {
            assert_eq!(names(picker.delegate.entries()), ["trunk", "api"]);
        });
        assert_eq!(
            text(
                &form.read_with(cx, |form, _| form.location_editor().clone()),
                cx
            ),
            path!("/root/worktrees/other")
        );
    }

    #[gpui::test]
    async fn a_new_branch_worktree_is_created_and_opened(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let repository = project_repository(&project, cx);
        let form = open_dialog(
            &workspace,
            NewWorktreePrefill {
                git_ref: Some("topic".to_string()),
                ..NewWorktreePrefill::default()
            },
            cx,
        );
        assert_eq!(
            request(&form, cx),
            Err("Specify name for the new branch".to_string())
        );
        let (branch_name_editor, folder_name_editor) = form.read_with(cx, |form, _| {
            (
                form.branch_name_editor().clone(),
                form.folder_name_editor().clone(),
            )
        });
        // The fake repository lists only the worktrees of branches without a slash.
        set_text(&branch_name_editor, "login", cx);
        assert_eq!(text(&folder_name_editor, cx), "login");
        let expected_path = PathBuf::from(path!("/root/worktrees/project/login"));
        assert_eq!(
            request(&form, cx),
            Ok(NewWorktreeRequest {
                repository: PathBuf::from(path!("/root/project")),
                path: expected_path.clone(),
                branch: WorktreeBranch::New {
                    name: "login".to_string(),
                    base_ref: "refs/heads/topic".to_string(),
                    base_remote: None,
                },
            })
        );

        submit(&form, cx);
        assert!(
            dialog_form(&workspace, cx).is_none(),
            "Create closes the dialog"
        );
        let worktrees = worktree_refs(&repository, cx).await;
        assert!(
            worktrees.contains(&(expected_path.clone(), Some("refs/heads/login".to_string()))),
            "{worktrees:?}"
        );
        let mut roots = active_roots(&multi_workspace, cx);
        roots.sort();
        let mut expected = vec![expected_path, PathBuf::from(path!("/root/other"))];
        expected.sort();
        assert_eq!(roots, expected);
    }

    #[gpui::test]
    async fn the_create_button_enables_once_the_form_is_valid(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let repository = project_repository(&project, cx);
        let form = open_dialog(
            &workspace,
            NewWorktreePrefill {
                git_ref: Some("topic".to_string()),
                ..NewWorktreePrefill::default()
            },
            cx,
        );
        let branch_name_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
        set_text(&branch_name_editor, "login", cx);
        assert!(request(&form, cx).is_ok());
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let create_button = cx
            .debug_bounds("new-worktree-create")
            .expect("the Create button is rendered");
        cx.simulate_click(create_button.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(
            dialog_form(&workspace, cx).is_none(),
            "clicking Create closes the dialog"
        );
        let expected_path = PathBuf::from(path!("/root/worktrees/project/login"));
        let worktrees = worktree_refs(&repository, cx).await;
        assert!(
            worktrees.contains(&(expected_path, Some("refs/heads/login".to_string()))),
            "{worktrees:?}"
        );
    }

    #[gpui::test]
    async fn clicking_a_branch_only_selects_it(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic", "release"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(
            &workspace,
            NewWorktreePrefill {
                mode: Some(BranchMode::Existing),
                ..NewWorktreePrefill::default()
            },
            cx,
        );
        let list = form.read_with(cx, |form, _| form.branch_list().clone());
        let current = form
            .read_with(cx, |form, _| {
                form.chosen().map(|entry| entry.name.to_string())
            })
            .expect("a branch is chosen");
        let (target_index, target_name) = list.read_with(cx, |picker, _| {
            picker
                .delegate
                .visible_entries()
                .iter()
                .enumerate()
                .find(|(_, entry)| entry.name.as_ref() != current.as_str() && !entry.is_head)
                .map(|(index, entry)| (index, entry.name.to_string()))
                .expect("another free branch is listed")
        });
        let events: Rc<RefCell<Vec<NewWorktreeFormEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let recorded = events.clone();
        let _subscription = cx.update(|_, cx| {
            cx.subscribe(&form, move |_, event: &NewWorktreeFormEvent, _| {
                recorded.borrow_mut().push(event.clone());
            })
        });
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let selector = format!("new-worktree-branch-{target_index}");
        let row = cx
            .debug_bounds_with_prefix(&selector)
            .into_iter()
            .find(|(found, _)| found == &selector)
            .map(|(_, bounds)| bounds)
            .expect("the branch row is painted");
        cx.simulate_click(row.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        form.read_with(cx, |form, _| {
            assert_eq!(
                form.chosen().map(|entry| entry.name.as_ref()),
                Some(target_name.as_str())
            );
        });
        assert!(
            events.borrow().is_empty(),
            "clicking a branch does not submit"
        );
        assert!(
            dialog_form(&workspace, cx).is_some(),
            "clicking a branch keeps the dialog open"
        );
    }

    #[gpui::test]
    async fn enter_in_the_branch_list_submits_once_and_creates(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let repository = project_repository(&project, cx);
        let form = open_dialog(
            &workspace,
            NewWorktreePrefill {
                mode: Some(BranchMode::Existing),
                ..NewWorktreePrefill::default()
            },
            cx,
        );
        form.update_in(cx, |form, window, cx| {
            assert!(
                form.branch_list()
                    .focus_handle(cx)
                    .contains_focused(window, cx),
                "the branch list has focus"
            );
        });
        let expected = request(&form, cx).expect("the form is valid").path;
        let submits: Rc<RefCell<Vec<NewWorktreeFormEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let recorded = submits.clone();
        let _subscription = cx.update(|_, cx| {
            cx.subscribe(&form, move |_, event: &NewWorktreeFormEvent, _| {
                recorded.borrow_mut().push(event.clone());
            })
        });
        cx.update(|_, cx| {
            cx.bind_keys([
                gpui::KeyBinding::new("enter", menu::Confirm, None),
                gpui::KeyBinding::new("cmd-enter", menu::SecondaryConfirm, None),
            ]);
        });

        cx.simulate_keystrokes("enter");
        cx.run_until_parked();

        {
            let events = submits.borrow();
            assert_eq!(
                events
                    .iter()
                    .filter(|event| matches!(event, NewWorktreeFormEvent::Submit { .. }))
                    .count(),
                1,
                "Enter in the branch list submits exactly once: {events:?}"
            );
        }
        assert!(
            dialog_form(&workspace, cx).is_none(),
            "the dialog closes after creating"
        );
        assert!(
            worktree_refs(&repository, cx)
                .await
                .contains(&(expected, Some("refs/heads/topic".to_string())))
        );
    }

    #[gpui::test]
    async fn a_branch_from_the_remote_default_branch_can_open_in_a_new_window(
        cx: &mut TestAppContext,
    ) {
        let (_fs, project) = repository_project(&["main", "origin/main"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let repository = project_repository(&project, cx);
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        let branch_name_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
        set_text(&branch_name_editor, "fresh", cx);
        let expected_path = PathBuf::from(path!("/root/worktrees/project/fresh"));
        assert_eq!(
            request(&form, cx).map(|request| request.branch),
            Ok(WorktreeBranch::New {
                name: "fresh".to_string(),
                base_ref: "refs/remotes/origin/main".to_string(),
                base_remote: RemoteBranchName::parse("origin/main"),
            })
        );
        let roots_before = active_roots(&multi_workspace, cx);
        let windows_before = cx.update(|_, cx| cx.windows().len());

        form.update(cx, |form, cx| form.submit(true, cx));
        cx.run_until_parked();
        let worktrees = worktree_refs(&repository, cx).await;
        assert!(
            worktrees.contains(&(expected_path, Some("refs/heads/fresh".to_string()))),
            "{worktrees:?}"
        );
        assert_eq!(cx.update(|_, cx| cx.windows().len()), windows_before + 1);
        assert_eq!(
            active_roots(&multi_workspace, cx),
            roots_before,
            "this window keeps its project"
        );
        workspace.read_with(cx, |workspace, _| {
            assert!(workspace.active_worktree_creation().label.is_none());
        });
    }

    #[gpui::test]
    async fn an_existing_local_branch_is_checked_out_in_the_worktree(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic", "origin/topic"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let repository = project_repository(&project, cx);
        // New Worktree from 'origin/topic' checks the local twin out.
        let form = open_dialog(
            &workspace,
            NewWorktreePrefill {
                mode: Some(BranchMode::Existing),
                git_ref: Some("origin/topic".to_string()),
                ..NewWorktreePrefill::default()
            },
            cx,
        );
        form.read_with(cx, |form, _| {
            assert_eq!(form.mode(), BranchMode::Existing);
            let chosen = form.chosen().expect("a branch is chosen");
            assert_eq!(chosen.name.as_ref(), "topic");
            assert_eq!(chosen.kind, RefKind::Local);
        });
        let expected_path = PathBuf::from(path!("/root/worktrees/project/topic"));
        assert_eq!(
            request(&form, cx),
            Ok(NewWorktreeRequest {
                repository: PathBuf::from(path!("/root/project")),
                path: expected_path.clone(),
                branch: WorktreeBranch::Existing {
                    name: "topic".to_string()
                },
            })
        );

        submit(&form, cx);
        assert!(
            worktree_refs(&repository, cx)
                .await
                .contains(&(expected_path.clone(), Some("refs/heads/topic".to_string())))
        );
        let mut roots = active_roots(&multi_workspace, cx);
        roots.sort();
        let mut expected = vec![expected_path, PathBuf::from(path!("/root/other"))];
        expected.sort();
        assert_eq!(roots, expected);
    }

    #[gpui::test]
    async fn a_remote_only_branch_gets_a_local_tracking_branch(cx: &mut TestAppContext) {
        let (fs, project) = repository_project(&["main", "origin/main", "origin/review"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let repository = project_repository(&project, cx);
        let form = open_dialog(
            &workspace,
            NewWorktreePrefill {
                mode: Some(BranchMode::Existing),
                ..NewWorktreePrefill::default()
            },
            cx,
        );
        let list = form.read_with(cx, |form, _| form.branch_list().clone());
        list.read_with(cx, |picker, _| {
            assert_eq!(
                names(picker.delegate.entries()),
                ["main", "origin/review"],
                "origin/main has a local twin, origin/review does not"
            );
        });
        choose(&form, "origin/review", cx);
        let folder_name_editor = form.read_with(cx, |form, _| form.folder_name_editor().clone());
        assert_eq!(text(&folder_name_editor, cx), "review");
        let expected_path = PathBuf::from(path!("/root/worktrees/project/review"));
        assert_eq!(
            request(&form, cx),
            Ok(NewWorktreeRequest {
                repository: PathBuf::from(path!("/root/project")),
                path: expected_path.clone(),
                branch: WorktreeBranch::Tracking {
                    remote: RemoteBranchName::parse("origin/review").expect("a remote branch"),
                },
            })
        );

        submit(&form, cx);
        assert!(
            worktree_refs(&repository, cx)
                .await
                .contains(&(expected_path.clone(), Some("refs/heads/review".to_string())))
        );
        let upstream = fs
            .with_git_state(Path::new(DOT_GIT), false, |state| {
                state.upstreams.get("review").cloned()
            })
            .expect("the repository exists");
        assert_eq!(
            upstream,
            Some(Upstream {
                slashed_remote: None,
                ref_name: "refs/remotes/origin/review".into(),
                tracking: UpstreamTracking::Tracked(git::repository::UpstreamTrackingStatus {
                    ahead: 0,
                    behind: 0,
                }),
            })
        );
        let mut roots = active_roots(&multi_workspace, cx);
        roots.sort();
        let mut expected = vec![expected_path, PathBuf::from(path!("/root/other"))];
        expected.sort();
        assert_eq!(roots, expected);
    }

    #[gpui::test]
    async fn a_branch_checked_out_elsewhere_offers_its_worktree(cx: &mut TestAppContext) {
        let (fs, project) = repository_project(&["main", "topic"], cx).await;
        let topic_worktree = PathBuf::from(path!("/root/trees/topic"));
        fs.insert_tree(path!("/root/trees/topic"), json!({ "a.rs": "" }))
            .await;
        fs.add_linked_worktree_for_repo(
            Path::new(DOT_GIT),
            true,
            GitWorktree {
                path: topic_worktree.clone(),
                ref_name: Some("refs/heads/topic".into()),
                sha: "deadbeef".into(),
                is_main: false,
                is_bare: false,
            },
        )
        .await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(
            &workspace,
            NewWorktreePrefill {
                mode: Some(BranchMode::Existing),
                git_ref: Some("topic".to_string()),
                ..NewWorktreePrefill::default()
            },
            cx,
        );
        let problem = format!(
            "topic is checked out in {}",
            topic_worktree.compact().display()
        );
        form.read_with(cx, |form, cx| {
            assert_eq!(
                form.chosen().and_then(|entry| entry.checked_out_at.clone()),
                Some(topic_worktree.clone())
            );
            assert_eq!(form.branch_problem(cx), Some(problem.clone()));
        });
        assert_eq!(request(&form, cx), Err(problem));

        form.update(cx, |form, cx| form.open_checked_out_worktree(cx));
        cx.run_until_parked();
        assert!(dialog_form(&workspace, cx).is_none());
        let mut roots = active_roots(&multi_workspace, cx);
        roots.sort();
        let mut expected = vec![topic_worktree, PathBuf::from(path!("/root/other"))];
        expected.sort();
        assert_eq!(roots, expected);
    }

    #[gpui::test]
    async fn the_location_and_mode_are_remembered_per_repository(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic", "origin/main"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        let (branch_name_editor, location_editor) = form.read_with(cx, |form, _| {
            (
                form.branch_name_editor().clone(),
                form.location_editor().clone(),
            )
        });
        set_text(&branch_name_editor, "spike", cx);
        set_text(&location_editor, path!("/root/elsewhere"), cx);
        choose(&form, "topic", cx);
        let request = form
            .update(cx, |form, cx| form.confirm(cx))
            .expect("the form is valid");
        assert_eq!(request.path, PathBuf::from(path!("/root/elsewhere/spike")));
        cx.run_until_parked();
        let anchor = PathBuf::from(path!("/root/project"));
        assert_eq!(
            cx.update(|_, cx| remembered_choices(&anchor, cx)),
            RememberedChoices {
                location: Some(path!("/root/elsewhere").to_string()),
                mode: Some(BranchMode::New),
            }
        );
        assert_eq!(
            cx.update(|_, cx| recent_repositories(cx)),
            [PathBuf::from(path!("/root/project"))]
        );

        workspace.update_in(cx, |workspace, window, cx| {
            workspace.hide_modal(window, cx);
        });
        cx.run_until_parked();
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        let location_editor = form.read_with(cx, |form, _| form.location_editor().clone());
        assert_eq!(text(&location_editor, cx), path!("/root/elsewhere"));
        form.read_with(cx, |form, _| {
            assert_eq!(form.mode(), BranchMode::New);
            assert_eq!(
                form.chosen().map(|entry| entry.name.as_ref()),
                Some("origin/main"),
                "the base of the previous worktree does not replace the default branch"
            );
        });

        // Going back to the default location forgets the repository's own one, so later changes
        // of `git.worktree_directory` apply again.
        set_text(&location_editor, path!("/root/worktrees/project"), cx);
        form.update_in(cx, |form, window, cx| {
            form.set_mode(BranchMode::Existing, window, cx)
        });
        choose(&form, "topic", cx);
        form.update(cx, |form, cx| form.confirm(cx))
            .expect("the form is valid");
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| remembered_choices(&anchor, cx)),
            RememberedChoices {
                location: None,
                mode: Some(BranchMode::Existing),
            }
        );
    }

    #[gpui::test]
    async fn existing_folders_and_branches_block_creation(cx: &mut TestAppContext) {
        let (fs, project) = repository_project(&["main", "topic"], cx).await;
        fs.insert_tree(
            path!("/root/worktrees/project"),
            json!({ "busy": { "file.txt": "" }, "empty": {}, "file": "" }),
        )
        .await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        let (branch_name_editor, folder_name_editor, location_editor) =
            form.read_with(cx, |form, _| {
                (
                    form.branch_name_editor().clone(),
                    form.folder_name_editor().clone(),
                    form.location_editor().clone(),
                )
            });

        set_text(&branch_name_editor, "topic", cx);
        assert_eq!(
            request(&form, cx),
            Err("Branch topic already exists; choose Existing Branch to check it out".to_string())
        );

        set_text(&branch_name_editor, "busy", cx);
        form.read_with(cx, |form, _| {
            assert_eq!(form.path_status(), &PathStatus::NotEmpty)
        });
        assert_eq!(
            request(&form, cx),
            Err(format!(
                "{} already exists and is not empty",
                path!("/root/worktrees/project/busy")
            ))
        );

        set_text(&branch_name_editor, "file", cx);
        assert_eq!(
            request(&form, cx),
            Err(format!(
                "{} is a file",
                path!("/root/worktrees/project/file")
            ))
        );

        set_text(&branch_name_editor, "empty", cx);
        form.read_with(cx, |form, _| {
            assert_eq!(form.path_status(), &PathStatus::Available)
        });
        assert!(
            request(&form, cx).is_ok(),
            "an empty folder can hold the worktree"
        );

        set_text(&folder_name_editor, "a/b", cx);
        assert_eq!(
            request(&form, cx),
            Err("The folder name cannot contain /, \\ or :".to_string())
        );
        set_text(&folder_name_editor, "fresh", cx);
        set_text(&location_editor, "relative/path", cx);
        assert_eq!(
            request(&form, cx),
            Err("The location must be an absolute path".to_string())
        );

        // The main worktree is where git already has a worktree.
        set_text(&location_editor, path!("/root"), cx);
        set_text(&folder_name_editor, "project", cx);
        assert_eq!(
            request(&form, cx),
            Err(format!(
                "A worktree already exists at {}",
                path!("/root/project")
            ))
        );
    }

    #[gpui::test]
    async fn an_untouched_form_shows_no_errors_but_cannot_be_created(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        form.read_with(cx, |form, cx| {
            assert_eq!(form.shown_branch_problem(cx), None);
            assert_eq!(form.shown_location_problem(cx), None);
            assert_eq!(
                form.request(cx).err().as_deref(),
                Some("Specify name for the new branch")
            );
        });

        let branch_name_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
        set_text(&branch_name_editor, "topic", cx);
        form.read_with(cx, |form, cx| {
            assert_eq!(
                form.shown_branch_problem(cx).as_deref(),
                Some("Branch topic already exists; choose Existing Branch to check it out"),
                "a name the user typed is checked at once"
            );
        });
    }

    #[gpui::test]
    async fn the_folder_follows_the_branch_until_it_is_named(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic", "release"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        let (branch_name_editor, folder_name_editor) = form.read_with(cx, |form, _| {
            (
                form.branch_name_editor().clone(),
                form.folder_name_editor().clone(),
            )
        });
        set_text(&branch_name_editor, "fix/crash on start", cx);
        assert_eq!(text(&folder_name_editor, cx), "fix_crash_on_start");

        set_text(&folder_name_editor, "crash", cx);
        set_text(&branch_name_editor, "fix/other", cx);
        assert_eq!(
            text(&folder_name_editor, cx),
            "crash",
            "a named folder is kept"
        );
        form.update_in(cx, |form, window, cx| {
            form.set_mode(BranchMode::Existing, window, cx)
        });
        cx.run_until_parked();
        assert_eq!(text(&folder_name_editor, cx), "crash");

        set_text(&folder_name_editor, "", cx);
        assert_eq!(
            text(&folder_name_editor, cx),
            "",
            "clearing the folder hands it back to the branch on its next change"
        );
        choose(&form, "topic", cx);
        assert_eq!(text(&folder_name_editor, cx), "topic");

        form.update_in(cx, |form, window, cx| {
            form.set_mode(BranchMode::New, window, cx)
        });
        cx.run_until_parked();
        assert_eq!(text(&folder_name_editor, cx), "fix_other");
        form.read_with(cx, |form, _| {
            assert_eq!(
                form.chosen().map(|entry| entry.name.as_ref()),
                Some("main"),
                "each mode keeps its own choice"
            );
        });
    }

    #[gpui::test]
    async fn a_tag_starts_a_new_branch(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(
            &workspace,
            NewWorktreePrefill {
                mode: Some(BranchMode::New),
                git_ref: Some("refs/tags/v1.0".to_string()),
                ..NewWorktreePrefill::default()
            },
            cx,
        );
        let branch_name_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
        set_text(&branch_name_editor, "hotfix", cx);
        assert_eq!(
            request(&form, cx).map(|request| request.branch),
            Ok(WorktreeBranch::New {
                name: "hotfix".to_string(),
                base_ref: "refs/tags/v1.0".to_string(),
                base_remote: None,
            })
        );
    }

    #[gpui::test]
    async fn git_errors_leave_no_worktree_behind(cx: &mut TestAppContext) {
        let (fs, project) = repository_project(&["main", "topic"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let repository = project_repository(&project, cx);
        fs.with_git_state(Path::new(DOT_GIT), false, |state| {
            state.simulated_create_worktree_error = Some("fatal: disk full".to_string());
        })
        .expect("the repository exists");
        let before = worktree_refs(&repository, cx).await;

        let request = NewWorktreeRequest {
            repository: PathBuf::from(path!("/root/project")),
            path: PathBuf::from(path!("/root/worktrees/project/doomed")),
            branch: WorktreeBranch::New {
                name: "doomed".to_string(),
                base_ref: "refs/heads/main".to_string(),
                base_remote: None,
            },
        };
        let task = workspace.update_in(cx, |workspace, window, cx| {
            crate::worktree_service::create_worktree_from_request(
                workspace,
                repository.clone(),
                request,
                false,
                window,
                None,
                cx,
            )
        });
        cx.run_until_parked();
        let error = task.await.expect_err("git refused");
        assert!(format!("{error:#}").contains("disk full"), "{error:#}");

        assert_eq!(worktree_refs(&repository, cx).await, before);
        assert!(
            fs.metadata(Path::new(path!("/root/worktrees/project/doomed")))
                .await
                .expect("metadata")
                .is_none()
        );
        workspace.read_with(cx, |workspace, _| {
            assert!(workspace.active_worktree_creation().label.is_none());
        });
        assert_eq!(
            active_roots(&multi_workspace, cx),
            [
                PathBuf::from(path!("/root/project")),
                PathBuf::from(path!("/root/other"))
            ]
        );
    }
    #[gpui::test]
    async fn submit_with_missing_repository_keeps_modal_and_form_state(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        let branch_name_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
        set_text(&branch_name_editor, "keep-me", cx);

        workspace.update(cx, |workspace, cx| {
            let modal = workspace
                .active_modal::<NewWorktreeModal>(cx)
                .expect("modal open");
            modal.update(cx, |modal, _| {
                modal.repositories.clear();
            });
        });

        submit(&form, cx);

        assert!(
            dialog_form(&workspace, cx).is_some(),
            "modal should stay open when the selected repository is missing"
        );
        assert_eq!(text(&branch_name_editor, cx), "keep-me");
    }

    #[gpui::test]
    async fn submit_while_creation_in_progress_keeps_modal_and_form_state(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        let branch_name_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
        set_text(&branch_name_editor, "busy-feature", cx);

        workspace.update(cx, |workspace, cx| {
            workspace.set_active_worktree_creation(Some("existing".into()), false, cx);
        });

        submit(&form, cx);

        assert!(
            dialog_form(&workspace, cx).is_some(),
            "modal should stay open when a worktree creation is already in progress"
        );
        assert_eq!(text(&branch_name_editor, cx), "busy-feature");

        workspace.update(cx, |workspace, cx| {
            workspace.set_active_worktree_creation(None, false, cx);
        });
    }

    #[gpui::test]
    async fn a_destination_under_a_file_never_reaches_git(cx: &mut TestAppContext) {
        let (fs, project) = repository_project(&["main"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let repository = project_repository(&project, cx);
        let before = worktree_refs(&repository, cx).await;
        let request = NewWorktreeRequest {
            repository: PathBuf::from(path!("/root/project")),
            path: PathBuf::from(path!("/root/project/src/main.rs/spike")),
            branch: WorktreeBranch::New {
                name: "spike".to_string(),
                base_ref: "refs/heads/main".to_string(),
                base_remote: None,
            },
        };
        let task = workspace.update_in(cx, |workspace, window, cx| {
            crate::worktree_service::create_worktree_from_request(
                workspace,
                repository.clone(),
                request,
                false,
                window,
                None,
                cx,
            )
        });
        cx.run_until_parked();
        let error = task.await.err().expect("the destination is refused");
        assert!(
            format!("{error:#}")
                .contains(&format!("{} is a file", path!("/root/project/src/main.rs"))),
            "{error:#}"
        );
        assert_eq!(worktree_refs(&repository, cx).await, before);
        assert_eq!(
            fs.load(Path::new(path!("/root/project/src/main.rs")))
                .await
                .ok()
                .as_deref(),
            Some("fn main() {}"),
            "the file is left as it was"
        );
    }

    #[gpui::test]
    async fn a_folder_filled_after_the_check_is_never_removed(cx: &mut TestAppContext) {
        let (fs, project) = repository_project(&["main", "topic"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let repository = project_repository(&project, cx);
        // The folder gets the user's files while the dialog sits open, and git then fails.
        fs.insert_tree(
            path!("/root/worktrees/project/notes"),
            json!({ "draft.md": "keep me" }),
        )
        .await;
        fs.with_git_state(Path::new(DOT_GIT), false, |state| {
            state.simulated_create_worktree_error =
                Some("fatal: '/root/worktrees/project/notes' already exists".to_string());
        })
        .expect("the repository exists");

        let request = NewWorktreeRequest {
            repository: PathBuf::from(path!("/root/project")),
            path: PathBuf::from(path!("/root/worktrees/project/notes")),
            branch: WorktreeBranch::New {
                name: "notes".to_string(),
                base_ref: "refs/heads/main".to_string(),
                base_remote: None,
            },
        };
        let task = workspace.update_in(cx, |workspace, window, cx| {
            crate::worktree_service::create_worktree_from_request(
                workspace,
                repository.clone(),
                request,
                false,
                window,
                None,
                cx,
            )
        });
        cx.run_until_parked();
        let error = task.await.expect_err("the folder is taken");
        assert!(
            format!("{error:#}").contains("already exists and is not empty"),
            "{error:#}"
        );
        assert_eq!(
            fs.load(Path::new(path!("/root/worktrees/project/notes/draft.md")))
                .await
                .ok()
                .as_deref(),
            Some("keep me"),
            "the user's folder survives the failed creation"
        );
    }

    #[gpui::test]
    async fn a_refused_worktree_folder_is_not_rolled_back(cx: &mut TestAppContext) {
        let (fs, project) = repository_project(&["main"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let repository = project_repository(&project, cx);
        let taken = PathBuf::from(path!("/root/worktrees/project/taken"));
        fs.insert_tree(&taken, json!({ "draft.md": "keep me" }))
            .await;

        // `git worktree add` refuses a folder that has files, and leaves it as it was.
        let (sender, receiver) = oneshot::channel();
        sender
            .send(Err(anyhow::anyhow!(
                "fatal: '{}' already exists",
                taken.display()
            )))
            .expect("the receiver waits");
        let fs_for_rollback: Arc<dyn Fs> = fs.clone();
        let task = workspace.update_in(cx, |_, window, cx| {
            let creation = vec![(repository.clone(), taken.clone(), receiver)];
            cx.spawn_in(window, async move |_, cx| {
                crate::worktree_service::await_and_rollback_on_failure(
                    creation,
                    fs_for_rollback,
                    cx,
                )
                .await
            })
        });
        cx.run_until_parked();
        let error = task.await.expect_err("git refused");
        assert!(format!("{error:#}").contains("already exists"), "{error:#}");
        assert_eq!(
            fs.load(&taken.join("draft.md")).await.ok().as_deref(),
            Some("keep me"),
            "a folder git refused to use is the user's, not a half-made worktree"
        );
    }

    #[gpui::test]
    async fn tab_moves_between_the_fields(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        cx.update(|_, cx| {
            cx.bind_keys([
                gpui::KeyBinding::new("tab", menu::SelectNext, None),
                gpui::KeyBinding::new("shift-tab", menu::SelectPrevious, None),
            ])
        });
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        let focused = |cx: &mut VisualTestContext| {
            form.update_in(cx, |form, window, cx| {
                [
                    ("name", form.branch_name_editor().focus_handle(cx)),
                    ("list", form.branch_list().focus_handle(cx)),
                    ("folder", form.folder_name_editor().focus_handle(cx)),
                    ("location", form.location_editor().focus_handle(cx)),
                ]
                .into_iter()
                .find(|(_, handle)| handle.contains_focused(window, cx))
                .map(|(name, _)| name)
            })
        };
        assert_eq!(focused(cx), Some("name"));
        cx.simulate_input("spike");
        cx.simulate_keystrokes("tab");
        assert_eq!(focused(cx), Some("list"));
        assert_eq!(
            text(
                &form.read_with(cx, |form, _| form.branch_name_editor().clone()),
                cx
            ),
            "spike",
            "Tab leaves the name as it was typed"
        );
        form.update_in(cx, |form, window, cx| {
            window.focus(&form.folder_name_editor().focus_handle(cx), cx)
        });
        cx.simulate_keystrokes("tab");
        assert_eq!(focused(cx), Some("location"));
        cx.simulate_keystrokes("shift-tab shift-tab");
        assert_eq!(focused(cx), Some("list"));
        form.update_in(cx, |form, window, cx| {
            window.focus(&form.branch_name_editor().focus_handle(cx), cx)
        });
        cx.simulate_keystrokes("shift-tab");
        assert_eq!(focused(cx), Some("name"), "the first field stays put");
    }

    #[gpui::test]
    async fn a_remembered_existing_branch_mode_focuses_the_branch_list(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        form.update_in(cx, |form, window, cx| {
            form.set_mode(BranchMode::Existing, window, cx)
        });
        choose(&form, "topic", cx);
        form.update(cx, |form, cx| form.confirm(cx))
            .expect("the form is valid");
        workspace.update_in(cx, |workspace, window, cx| workspace.hide_modal(window, cx));
        cx.run_until_parked();

        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        form.update_in(cx, |form, window, cx| {
            assert_eq!(form.mode(), BranchMode::Existing);
            assert!(
                form.branch_list()
                    .focus_handle(cx)
                    .contains_focused(window, cx),
                "the list of branches to check out has the keyboard, not the hidden name field"
            );
        });
        assert!(
            dialog_form(&workspace, cx).is_some(),
            "the dialog stays open"
        );
    }

    #[gpui::test]
    async fn projects_without_repositories_get_no_dialog(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(path!("/notes"), json!({ "todo.md": "" }))
            .await;
        let project = Project::test(fs.clone(), [path!("/notes").as_ref()], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        workspace.update_in(cx, |workspace, window, cx| {
            open_new_worktree_dialog(workspace, NewWorktreePrefill::default(), window, cx)
        });
        cx.run_until_parked();
        assert!(dialog_form(&workspace, cx).is_none());
    }

    #[gpui::test]
    async fn the_new_worktree_action_opens_the_dialog(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        workspace.update_in(cx, |workspace, window, cx| {
            register(workspace);
            window.focus(&workspace.active_pane().focus_handle(cx), cx);
            cx.notify();
        });
        cx.run_until_parked();
        cx.dispatch_action(NewWorktree);
        cx.run_until_parked();
        let form = dialog_form(&workspace, cx).expect("the dialog is open");
        form.read_with(cx, |form, _| {
            assert_eq!(
                form.repository()
                    .map(|repository| repository.work_directory.clone()),
                Some(PathBuf::from(path!("/root/project"))),
                "the dialog starts on the active repository"
            );
        });

        cx.dispatch_action(menu::Cancel);
        cx.run_until_parked();
        assert!(
            dialog_form(&workspace, cx).is_none(),
            "Escape closes the dialog"
        );
    }

    /// Answers loads only when the test says so, to see what the form does meanwhile.
    #[derive(Default)]
    struct ManualBackend {
        pending: RefCell<Vec<(PathBuf, oneshot::Sender<Result<RepositoryRefs>>)>>,
    }

    impl ManualBackend {
        fn answer(&self, path: &str, refs: RepositoryRefs) -> bool {
            let mut pending = self.pending.borrow_mut();
            let Some(index) = pending
                .iter()
                .position(|(pending_path, _)| pending_path == Path::new(path))
            else {
                panic!("no load of {path} is waiting");
            };
            let (_, sender) = pending.remove(index);
            sender.send(Ok(refs)).is_ok()
        }
    }

    impl WorktreeFormBackend for ManualBackend {
        fn load_refs(
            &self,
            repository: &WorktreeFormRepository,
            cx: &mut App,
        ) -> Task<Result<RepositoryRefs>> {
            let (sender, receiver) = oneshot::channel();
            self.pending
                .borrow_mut()
                .push((repository.work_directory.clone(), sender));
            cx.background_spawn(async move { receiver.await? })
        }
    }

    fn refs_with_branches(anchor: &str, branches: Vec<Branch>) -> RepositoryRefs {
        RepositoryRefs {
            branches,
            worktrees: vec![worktree(anchor, Some("main"), true)],
            default_branch: None,
            anchor_path: PathBuf::from(anchor),
        }
    }

    fn manual_form<'a>(
        repositories: &[&str],
        cx: &'a mut TestAppContext,
    ) -> (
        Rc<ManualBackend>,
        Entity<NewWorktreeForm>,
        &'a mut VisualTestContext,
    ) {
        manual_form_with_prefill(repositories, NewWorktreePrefill::default(), cx)
    }

    fn manual_form_with_prefill<'a>(
        repositories: &[&str],
        prefill: NewWorktreePrefill,
        cx: &'a mut TestAppContext,
    ) -> (
        Rc<ManualBackend>,
        Entity<NewWorktreeForm>,
        &'a mut VisualTestContext,
    ) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        let backend = Rc::new(ManualBackend::default());
        let repositories: Vec<WorktreeFormRepository> = repositories
            .iter()
            .map(|path| WorktreeFormRepository::new(PathBuf::from(path)))
            .collect();
        let (form, cx) = cx.add_window_view({
            let backend: Rc<dyn WorktreeFormBackend> = backend.clone();
            move |window, cx| NewWorktreeForm::new(backend, fs, repositories, prefill, window, cx)
        });
        (backend, form, cx)
    }

    fn set_upstream_status(fs: &FakeFs, branch: &str, status: Option<(u32, u32)>) {
        fs.with_git_state(Path::new(DOT_GIT), true, |state| match status {
            Some((ahead, behind)) => {
                state.upstreams.insert(
                    branch.to_string(),
                    Upstream {
                        slashed_remote: None,
                        ref_name: format!("refs/remotes/origin/{branch}").into(),
                        tracking: UpstreamTracking::Tracked(
                            git::repository::UpstreamTrackingStatus { ahead, behind },
                        ),
                    },
                );
            }
            None => {
                state.upstreams.remove(branch);
            }
        })
        .expect("the repository exists");
    }

    fn branch_start_point(fs: &FakeFs, branch: &str) -> Option<String> {
        fs.with_git_state(Path::new(DOT_GIT), false, |state| {
            state.refs.get(&format!("refs/heads/{branch}")).cloned()
        })
        .expect("the repository exists")
    }

    fn prefill_base(git_ref: &str) -> NewWorktreePrefill {
        NewWorktreePrefill {
            git_ref: Some(git_ref.to_string()),
            ..NewWorktreePrefill::default()
        }
    }

    #[gpui::test]
    async fn a_local_only_default_branch_is_the_default_base(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["topic", "main"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        form.read_with(cx, |form, _| {
            let chosen = form.chosen().expect("a base is chosen");
            assert_eq!(chosen.name.as_ref(), "main");
            assert!(chosen.is_default);
        });
    }

    #[gpui::test]
    async fn a_local_base_starts_from_its_upstream_only_when_it_is_merely_behind(
        cx: &mut TestAppContext,
    ) {
        let (fs, project) = repository_project(&["main", "origin/main"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());

        for (name, status, start_point) in [
            ("behind", Some((0, 3)), "refs/remotes/origin/main"),
            ("equal", Some((0, 0)), "refs/heads/main"),
            ("ahead", Some((2, 0)), "refs/heads/main"),
            ("diverged", Some((2, 3)), "refs/heads/main"),
            ("untracked", None, "refs/heads/main"),
        ] {
            set_upstream_status(&fs, "main", status.map(|_| (0, 0)));
            cx.run_until_parked();
            let form = open_dialog(&workspace, prefill_base("main"), cx);
            assert_eq!(
                form.read_with(cx, |form, _| form.branch_notice()),
                status.map(|_| "Starts from origin/main if main is behind it".to_string()),
                "{name}"
            );
            let branch_name_editor =
                form.read_with(cx, |form, _| form.branch_name_editor().clone());
            set_text(&branch_name_editor, name, cx);
            set_upstream_status(&fs, "main", status);

            form.update(cx, |form, cx| form.submit(true, cx));
            cx.run_until_parked();

            assert_eq!(
                branch_start_point(&fs, name).as_deref(),
                Some(start_point),
                "{name}"
            );
            assert!(dialog_form(&workspace, cx).is_none(), "{name}");
        }
    }

    #[gpui::test]
    async fn a_failed_fetch_creates_nothing_until_use_local_is_chosen(cx: &mut TestAppContext) {
        let (fs, project) = repository_project(&["main", "origin/main"], cx).await;
        set_upstream_status(&fs, "main", Some((0, 3)));
        fs.set_simulated_git_failure_for_repo(
            Path::new(DOT_GIT),
            fs::FakeGitOperation::Fetch,
            Some((
                git::repository::GitFailureKind::Other,
                "fatal: unable to access the remote",
            )),
        );
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, prefill_base("main"), cx);
        let branch_name_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
        set_text(&branch_name_editor, "offline", cx);

        submit(&form, cx);
        assert_eq!(
            branch_start_point(&fs, "offline"),
            None,
            "nothing is created when the fetch fails"
        );
        workspace.update_in(cx, |workspace, window, cx| {
            workspace.hide_modal(window, cx);
        });
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let use_local = cx
            .debug_bounds("BALLOON_ACTION_0")
            .expect("the toast offers the local ref");
        cx.simulate_click(use_local.center(), gpui::Modifiers::none());
        cx.run_until_parked();

        assert_eq!(
            branch_start_point(&fs, "offline").as_deref(),
            Some("refs/remotes/origin/main")
        );
    }

    fn has_branch(fs: &FakeFs, branch: &str) -> bool {
        fs.with_git_state(Path::new(DOT_GIT), false, |state| {
            state.branches.contains(branch)
        })
        .expect("the repository exists")
    }

    #[gpui::test]
    async fn a_failed_creation_deletes_the_branch_it_made(cx: &mut TestAppContext) {
        let (fs, project) = repository_project(&["main"], cx).await;
        fs.set_simulated_git_failure_for_repo(
            Path::new(DOT_GIT),
            fs::FakeGitOperation::PostCheckout,
            Some((
                git::repository::GitFailureKind::Other,
                "post-checkout hook failed",
            )),
        );
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let repository = project_repository(&project, cx);
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        let branch_name_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
        set_text(&branch_name_editor, "spike", cx);

        submit(&form, cx);

        assert_eq!(worktree_refs(&repository, cx).await.len(), 1);
        assert!(!has_branch(&fs, "spike"));
    }

    #[gpui::test]
    async fn a_failed_creation_keeps_a_branch_that_was_already_there(cx: &mut TestAppContext) {
        let (fs, project) = repository_project(&["main"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        let branch_name_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
        set_text(&branch_name_editor, "spike", cx);
        fs.insert_branches(Path::new(DOT_GIT), &["spike"]);

        submit(&form, cx);

        assert!(has_branch(&fs, "spike"));
    }

    #[gpui::test]
    async fn a_location_through_a_symlink_creates_the_worktree_where_git_lists_it(
        cx: &mut TestAppContext,
    ) {
        let (fs, project) = repository_project(&["main"], cx).await;
        fs.insert_tree(path!("/root/real"), json!({})).await;
        fs.create_symlink(
            Path::new(path!("/root/link")),
            PathBuf::from(path!("/root/real")),
        )
        .await
        .expect("the fake file system makes symlinks");
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let repository = project_repository(&project, cx);
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        let branch_name_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
        set_text(&branch_name_editor, "spike", cx);
        form.update_in(cx, |form, window, cx| {
            form.set_location(Path::new(path!("/root/link")), window, cx)
        });
        cx.run_until_parked();

        form.update(cx, |form, cx| form.submit(true, cx));
        cx.run_until_parked();

        let worktrees = worktree_refs(&repository, cx).await;
        assert!(
            worktrees.contains(&(
                PathBuf::from(path!("/root/real/spike")),
                Some("refs/heads/spike".to_string())
            )),
            "{worktrees:?}"
        );
    }

    #[gpui::test]
    async fn a_worktree_can_be_created_in_a_nested_repository(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        cx.update(|cx| <dyn Fs>::set_global(fs.clone(), cx));
        fs.insert_tree(
            path!("/root"),
            json!({
                "project": {
                    ".git": {},
                    "vendor": { "lib": { ".git": {}, "lib.rs": "" } },
                },
            }),
        )
        .await;
        fs.insert_branches(Path::new(DOT_GIT), &["main"]);
        fs.insert_branches(Path::new(path!("/root/project/vendor/lib/.git")), &["main"]);
        let project = Project::test(fs.clone(), [path!("/root/project").as_ref()], cx).await;
        project
            .update(cx, |project, cx| project.git_scans_complete(cx))
            .await;
        let nested = project.read_with(cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .find(|repository| {
                    repository.read(cx).work_directory_abs_path.as_ref()
                        == Path::new(path!("/root/project/vendor/lib"))
                })
                .cloned()
                .expect("the nested repository is open")
        });
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(
            &workspace,
            NewWorktreePrefill {
                repository: Some(PathBuf::from(path!("/root/project/vendor/lib"))),
                ..NewWorktreePrefill::default()
            },
            cx,
        );
        let branch_name_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
        set_text(&branch_name_editor, "spike", cx);
        let expected_path = request(&form, cx).expect("the form is valid").path;

        form.update(cx, |form, cx| form.submit(true, cx));
        cx.run_until_parked();

        let worktrees = worktree_refs(&nested, cx).await;
        assert!(
            worktrees.contains(&(expected_path, Some("refs/heads/spike".to_string()))),
            "{worktrees:?}"
        );
    }

    #[gpui::test]
    async fn a_mode_chosen_while_loading_survives_the_load(cx: &mut TestAppContext) {
        let (backend, form, cx) = manual_form(&["/work/app"], cx);
        cx.update(|_, cx| {
            remember_choices(
                Path::new("/work/app"),
                &RememberedChoices {
                    location: None,
                    mode: Some(BranchMode::New),
                },
                cx,
            )
        });
        cx.run_until_parked();
        form.update_in(cx, |form, window, cx| {
            form.set_mode(BranchMode::Existing, window, cx)
        });
        assert!(backend.answer(
            "/work/app",
            refs_with_branches("/work/app", vec![branch("refs/heads/main", true, 1)]),
        ));
        cx.run_until_parked();
        assert_eq!(
            form.read_with(cx, |form, _| form.mode()),
            BranchMode::Existing
        );
    }

    #[gpui::test]
    async fn a_prefilled_base_stays_with_its_repository(cx: &mut TestAppContext) {
        let (backend, form, cx) = manual_form_with_prefill(
            &["/work/first", "/work/second"],
            prefill_base("refs/tags/v1"),
            cx,
        );
        cx.run_until_parked();
        form.update_in(cx, |form, window, cx| {
            let second = form.repositories()[1].clone();
            form.select_repository(second, window, cx)
        });
        cx.run_until_parked();
        assert!(backend.answer(
            "/work/second",
            refs_with_branches("/work/second", vec![branch("refs/heads/main", true, 1)]),
        ));
        cx.run_until_parked();
        form.read_with(cx, |form, _| {
            assert_eq!(form.chosen().map(|entry| entry.name.as_ref()), Some("main"));
        });
    }

    #[gpui::test]
    async fn a_filter_that_matches_no_branch_creates_nothing(cx: &mut TestAppContext) {
        let (backend, form, cx) = manual_form(&["/work/app"], cx);
        cx.run_until_parked();
        assert!(backend.answer(
            "/work/app",
            refs_with_branches("/work/app", vec![branch("refs/heads/main", true, 1)]),
        ));
        cx.run_until_parked();
        let branch_name_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
        set_text(&branch_name_editor, "spike", cx);
        assert!(request(&form, cx).is_ok());
        let list = form.read_with(cx, |form, _| form.branch_list().clone());

        list.update_in(cx, |picker, window, cx| picker.set_query("zzz", window, cx));
        cx.run_until_parked();
        assert_eq!(
            request(&form, cx),
            Err("Choose the branch to base the new one on".to_string())
        );

        list.update_in(cx, |picker, window, cx| picker.set_query("", window, cx));
        cx.run_until_parked();
        assert!(request(&form, cx).is_ok());
    }

    #[gpui::test]
    async fn the_list_selects_the_chosen_one_of_two_branches_with_the_same_name(
        cx: &mut TestAppContext,
    ) {
        let (backend, form, cx) = manual_form(&["/work/app"], cx);
        cx.run_until_parked();
        assert!(backend.answer(
            "/work/app",
            RepositoryRefs {
                default_branch: Some("origin/main".into()),
                ..refs_with_branches(
                    "/work/app",
                    vec![
                        branch("refs/heads/origin/main", false, 1),
                        branch("refs/remotes/origin/main", false, 2),
                    ],
                )
            },
        ));
        cx.run_until_parked();
        let list = form.read_with(cx, |form, _| form.branch_list().clone());
        list.read_with(cx, |picker, _| {
            let delegate = &picker.delegate;
            assert!(delegate.visible_entries()[delegate.selected_index()].is_remote());
        });
    }

    #[gpui::test]
    async fn the_branch_list_label_is_level_with_the_search_line(cx: &mut TestAppContext) {
        let (backend, _form, cx) = manual_form(&["/work/app"], cx);
        assert!(backend.answer(
            "/work/app",
            refs_with_branches("/work/app", vec![branch("refs/heads/main", true, 1)]),
        ));
        cx.run_until_parked();

        let label = cx
            .debug_bounds("new-worktree-label-Based on")
            .expect("the label is painted");
        let list = cx
            .debug_bounds("worktree-branch-list")
            .expect("the list is painted");
        let search_line = cx.update(|window, _| gpui::rems(2.25).to_pixels(window.rem_size()));
        let search_text_middle = list.top() + gpui::px(1.) + search_line / 2.;
        let label_text_middle = label.center().y + gpui::px(1.);
        assert!(
            (label_text_middle - search_text_middle).abs() <= gpui::px(1.),
            "{label:?} is not level with the search of {list:?}"
        );
    }

    #[gpui::test]
    async fn only_a_slow_load_says_that_branches_are_loading(cx: &mut TestAppContext) {
        let (backend, form, cx) = manual_form(&["/work/app", "/work/other"], cx);
        cx.run_until_parked();
        assert!(form.read_with(cx, |form, _| form.is_loading()));
        assert_eq!(cx.debug_bounds("worktree-branches-status"), None);

        cx.executor().advance_clock(ui::LOADING_SHOW_DELAY);
        cx.run_until_parked();
        assert!(cx.debug_bounds("worktree-branches-status").is_some());

        assert!(backend.answer(
            "/work/app",
            refs_with_branches("/work/app", vec![branch("refs/heads/main", true, 1)]),
        ));
        cx.run_until_parked();
        assert_eq!(
            cx.debug_bounds("worktree-branches-status"),
            None,
            "the branches take the place of the text as soon as they are there"
        );
    }

    #[gpui::test]
    async fn a_repository_switch_drops_the_load_still_running(cx: &mut TestAppContext) {
        let (backend, form, cx) = manual_form(&["/work/slow", "/work/fast"], cx);
        cx.run_until_parked();
        assert!(form.read_with(cx, |form, _| form.is_loading()));
        assert_eq!(request(&form, cx), Err("Loading branches…".to_string()));

        form.update_in(cx, |form, window, cx| {
            let fast = form.repositories()[1].clone();
            form.select_repository(fast, window, cx)
        });
        cx.run_until_parked();
        assert!(
            !backend.answer(
                "/work/slow",
                refs_with_branches("/work/slow", vec![branch("refs/heads/slow", true, 1)]),
            ),
            "the slow repository's load was dropped with its task"
        );
        assert!(backend.answer(
            "/work/fast",
            refs_with_branches("/work/fast", vec![branch("refs/heads/fast", true, 1)]),
        ));
        cx.run_until_parked();
        form.read_with(cx, |form, _| {
            assert_eq!(
                form.repository().map(|repository| repository.name.as_ref()),
                Some("fast")
            );
            let refs = form.loaded_refs().expect("the fast repository loaded");
            assert_eq!(names(&refs.bases), ["fast"]);
            assert_eq!(refs.anchor_path, PathBuf::from("/work/fast"));
        });
    }

    #[gpui::test]
    async fn a_load_that_fails_is_reported_in_place_of_the_list(cx: &mut TestAppContext) {
        let (backend, form, cx) = manual_form(&["/work/broken"], cx);
        cx.run_until_parked();
        let (_, sender) = backend.pending.borrow_mut().remove(0);
        sender
            .send(Err(anyhow::anyhow!("fatal: not a git repository")))
            .expect("the form waits for the load");
        cx.run_until_parked();
        form.read_with(cx, |form, _| {
            assert_eq!(
                form.load_error().map(|error| error.as_ref()),
                Some("fatal: not a git repository")
            );
        });
        assert_eq!(
            request(&form, cx),
            Err("Cannot read the branches: fatal: not a git repository".to_string())
        );
    }

    #[gpui::test]
    async fn large_branch_lists_filter_off_the_main_thread_after_typing_pauses(
        cx: &mut TestAppContext,
    ) {
        const BRANCH_COUNT: usize = 10_000;
        let (backend, form, cx) = manual_form(&["/work/monorepo"], cx);
        cx.run_until_parked();
        let branches = (0..BRANCH_COUNT)
            .flat_map(|index| {
                [
                    branch(
                        &format!("refs/heads/team/branch-{index:05}"),
                        index == 0,
                        index as i64,
                    ),
                    branch(
                        &format!("refs/remotes/origin/remote-{index:05}"),
                        false,
                        index as i64,
                    ),
                ]
            })
            .collect();
        assert!(backend.answer(
            "/work/monorepo",
            refs_with_branches("/work/monorepo", branches)
        ));
        cx.run_until_parked();
        let list = form.read_with(cx, |form, _| form.branch_list().clone());
        list.read_with(cx, |picker, _| {
            assert_eq!(picker.delegate.entries().len(), BRANCH_COUNT * 2);
            assert_eq!(picker.delegate.match_count(), BRANCH_COUNT * 2);
        });

        list.update_in(cx, |picker, window, cx| {
            picker.set_query("branch-0420", window, cx)
        });
        list.update_in(cx, |picker, window, cx| {
            picker.set_query("branch-04242", window, cx)
        });
        cx.run_until_parked();
        list.read_with(cx, |picker, _| {
            assert_eq!(
                picker.delegate.match_count(),
                BRANCH_COUNT * 2,
                "the filter waits for typing to pause"
            );
        });

        cx.executor().advance_clock(FILTER_DEBOUNCE);
        cx.run_until_parked();
        list.read_with(cx, |picker, _| {
            let visible = picker.delegate.visible_entries();
            assert_eq!(
                visible.first().map(|entry| entry.name.as_ref()),
                Some("team/branch-04242")
            );
            assert!(visible.len() <= MAX_FILTER_MATCHES);
            assert_eq!(
                picker.delegate.chosen().map(|entry| entry.name.as_ref()),
                Some("team/branch-04242"),
                "the best match is chosen as the list filters"
            );
        });
        form.read_with(cx, |form, _| {
            assert_eq!(
                form.chosen().map(|entry| entry.name.as_ref()),
                Some("team/branch-04242")
            );
        });

        list.update_in(cx, |picker, window, cx| picker.set_query("", window, cx));
        cx.run_until_parked();
        list.read_with(cx, |picker, _| {
            assert_eq!(picker.delegate.match_count(), BRANCH_COUNT * 2);
            let selected = picker.delegate.selected_index();
            assert_eq!(
                picker.delegate.visible_entries()[selected].name.as_ref(),
                "team/branch-04242",
                "clearing the filter keeps the choice in view"
            );
        });
    }

    #[gpui::test]
    async fn small_branch_lists_filter_without_waiting(cx: &mut TestAppContext) {
        let (backend, form, cx) = manual_form(&["/work/app"], cx);
        cx.run_until_parked();
        assert!(backend.answer(
            "/work/app",
            refs_with_branches(
                "/work/app",
                vec![
                    branch("refs/heads/main", true, 3),
                    branch("refs/heads/feature/login", false, 2),
                    branch("refs/heads/fix/logout", false, 1),
                ],
            )
        ));
        cx.run_until_parked();
        let list = form.read_with(cx, |form, _| form.branch_list().clone());
        list.update_in(cx, |picker, window, cx| picker.set_query("log", window, cx));
        cx.run_until_parked();
        list.read_with(cx, |picker, _| {
            let mut visible: Vec<&str> = picker
                .delegate
                .visible_entries()
                .into_iter()
                .map(|entry| entry.name.as_ref())
                .collect();
            visible.sort_unstable();
            assert_eq!(visible, ["feature/login", "fix/logout"]);
        });
    }
    #[gpui::test]
    async fn worktree_paths_are_checked_up_to_the_nearest_folder(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/work"),
            json!({ "busy": { "a.txt": "" }, "empty": {}, "notes.txt": "" }),
        )
        .await;
        let status = |path: &'static str| {
            let fs = fs.clone();
            async move { check_worktree_path(fs.as_ref(), Path::new(path)).await }
        };
        assert_eq!(status(path!("/work/fresh")).await, PathStatus::Available);
        assert_eq!(
            status(path!("/work/new/deeper/fresh")).await,
            PathStatus::Available,
            "git makes the missing folders"
        );
        assert_eq!(status(path!("/work/empty")).await, PathStatus::Available);
        assert_eq!(status(path!("/work/busy")).await, PathStatus::NotEmpty);
        assert_eq!(
            status(path!("/work/notes.txt")).await,
            PathStatus::NotADirectory
        );
        assert_eq!(
            status(path!("/work/notes.txt/fresh")).await,
            PathStatus::UnderAFile(PathBuf::from(path!("/work/notes.txt")))
        );
        assert_eq!(
            status(path!("/work/notes.txt/a/b")).await,
            PathStatus::UnderAFile(PathBuf::from(path!("/work/notes.txt")))
        );
    }

    #[gpui::test]
    async fn a_location_inside_a_file_is_refused(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        let (branch_name_editor, location_editor) = form.read_with(cx, |form, _| {
            (
                form.branch_name_editor().clone(),
                form.location_editor().clone(),
            )
        });
        set_text(&branch_name_editor, "spike", cx);
        set_text(&location_editor, path!("/root/project/src/main.rs"), cx);
        let problem = format!("{} is a file", path!("/root/project/src/main.rs"));
        assert_eq!(request(&form, cx), Err(problem.clone()));
        form.read_with(cx, |form, cx| {
            assert_eq!(form.shown_location_problem(cx), Some(problem));
        });

        set_text(&location_editor, path!("/root/brand new/place"), cx);
        assert_eq!(
            request(&form, cx).map(|request| request.path),
            Ok(PathBuf::from(path!("/root/brand new/place/spike"))),
            "a location that does not exist yet is made by git"
        );
    }

    #[gpui::test]
    async fn unicode_and_spaces_reach_the_request_intact(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        let (branch_name_editor, folder_name_editor, location_editor) =
            form.read_with(cx, |form, _| {
                (
                    form.branch_name_editor().clone(),
                    form.folder_name_editor().clone(),
                    form.location_editor().clone(),
                )
            });
        set_text(&branch_name_editor, "  ünï/fix-ß  ", cx);
        assert_eq!(text(&folder_name_editor, cx), "ünï_fix-ß");
        set_text(&location_editor, path!("/root/my trees"), cx);
        let made = request(&form, cx).expect("the form is valid");
        assert_eq!(made.path, PathBuf::from(path!("/root/my trees/ünï_fix-ß")));
        assert_eq!(
            made.branch,
            WorktreeBranch::New {
                name: "ünï/fix-ß".to_string(),
                base_ref: "refs/heads/main".to_string(),
                base_remote: None,
            },
            "the name is trimmed, not otherwise changed"
        );

        set_text(&folder_name_editor, "  мой проект  ", cx);
        assert_eq!(
            request(&form, cx).map(|request| request.path),
            Ok(PathBuf::from(path!("/root/my trees/мой проект")))
        );
        set_text(&branch_name_editor, "ünï fix", cx);
        assert_eq!(
            request(&form, cx).err().as_deref(),
            Some("ünï fix is not a valid branch name")
        );
    }

    #[gpui::test]
    async fn a_stored_base_from_an_older_version_is_ignored(cx: &mut TestAppContext) {
        let (_fs, project) = repository_project(&["main", "topic"], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        let anchor = PathBuf::from(path!("/root/project"));
        let stored = serde_json::json!({
            "location": path!("/root/kept"),
            "mode": "new",
            "base": "topic",
        });
        let store = cx.update(|_, cx| KeyValueStore::global(cx));
        store
            .write_kvp(remembered_choices_key(&anchor), stored.to_string())
            .await
            .expect("the store takes the value");
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        form.read_with(cx, |form, _| {
            assert_eq!(
                form.chosen().map(|entry| entry.name.as_ref()),
                Some("main"),
                "the stored base is not restored"
            );
        });
        assert_eq!(
            text(
                &form.read_with(cx, |form, _| form.location_editor().clone()),
                cx
            ),
            path!("/root/kept"),
            "the remembered location still comes back"
        );
        workspace.update_in(cx, |workspace, window, cx| workspace.hide_modal(window, cx));
        cx.run_until_parked();

        store
            .write_kvp(remembered_choices_key(&anchor), "not json".to_string())
            .await
            .expect("the store takes the value");
        assert_eq!(
            cx.update(|_, cx| remembered_choices(&anchor, cx)),
            RememberedChoices::default(),
            "unreadable choices are forgotten, not an error"
        );
        let form = open_dialog(&workspace, NewWorktreePrefill::default(), cx);
        assert_eq!(
            text(
                &form.read_with(cx, |form, _| form.location_editor().clone()),
                cx
            ),
            path!("/root/worktrees/project")
        );
    }

    #[gpui::test]
    async fn a_repository_without_branches_starts_from_head(cx: &mut TestAppContext) {
        let (backend, form, cx) = manual_form(&["/work/fresh"], cx);
        cx.run_until_parked();
        assert!(backend.answer("/work/fresh", refs_with_branches("/work/fresh", Vec::new())));
        cx.run_until_parked();
        let list = form.read_with(cx, |form, _| form.branch_list().clone());
        list.read_with(cx, |picker, _| {
            assert_eq!(names(picker.delegate.entries()), ["HEAD"]);
        });
        let branch_name_editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
        set_text(&branch_name_editor, "first", cx);
        assert_eq!(
            request(&form, cx).map(|request| request.branch),
            Ok(WorktreeBranch::New {
                name: "first".to_string(),
                base_ref: "HEAD".to_string(),
                base_remote: None,
            })
        );

        form.update_in(cx, |form, window, cx| {
            form.set_mode(BranchMode::Existing, window, cx)
        });
        cx.run_until_parked();
        list.read_with(cx, |picker, _| {
            assert!(picker.delegate.entries().is_empty())
        });
        assert_eq!(
            request(&form, cx),
            Err("Choose the branch to check out".to_string())
        );
        form.update(cx, |form, cx| form.open_checked_out_worktree(cx));
    }

    #[gpui::test]
    async fn no_repository_to_offer_explains_itself(cx: &mut TestAppContext) {
        let (_backend, form, cx) = manual_form(&[], cx);
        cx.run_until_parked();
        form.read_with(cx, |form, _| {
            assert!(form.repository().is_none());
            assert!(!form.is_loading());
        });
        assert_eq!(request(&form, cx), Err("Choose a repository".to_string()));
    }

    #[gpui::test]
    async fn repositories_that_go_away_are_not_offered(cx: &mut TestAppContext) {
        let (backend, form, cx) = manual_form(&["/work/one", "/work/two"], cx);
        cx.run_until_parked();
        assert!(backend.answer(
            "/work/one",
            refs_with_branches("/work/one", vec![branch("refs/heads/main", true, 1)]),
        ));
        cx.run_until_parked();
        form.update_in(cx, |form, window, cx| {
            form.set_repositories(Vec::new(), None, window, cx)
        });
        assert_eq!(
            request(&form, cx),
            Err("Choose a repository".to_string()),
            "a repository that went away is not offered any more"
        );
        form.update_in(cx, |form, window, cx| {
            form.set_repositories(
                vec![WorktreeFormRepository::new(PathBuf::from("/work/two"))],
                Some(Path::new("/work/one")),
                window,
                cx,
            )
        });
        cx.run_until_parked();
        form.read_with(cx, |form, _| {
            assert_eq!(
                form.repository()
                    .map(|repository| repository.work_directory.clone()),
                Some(PathBuf::from("/work/two")),
                "asked for a repository no longer offered, the form takes the first one"
            );
            assert!(form.is_loading());
        });
    }

    mod properties {
        use super::*;
        use proptest::prelude::*;
        use std::process::Command;

        /// Names refused on purpose although git takes them: `@` stands for HEAD in revisions,
        /// and older git versions still take `HEAD` as a branch name.
        const REFUSED_BEYOND_GIT: [&str; 2] = ["@", "HEAD"];

        const REF_NAME_PIECES: &[&str] = &[
            "a", "main", "feature", "/", ".", "..", "-", "_", "@", "{", "}", "@{", "~", "^", ":",
            "?", "*", "[", "\\", " ", "\t", "\n", "\u{7f}", "\u{1b}", "\u{85}", "\u{a0}", "é",
            "日本", "🚀", ".lock", "lock", "HEAD", "#", "'",
        ];

        fn ref_name() -> impl Strategy<Value = String> {
            prop_oneof![
                3 => prop::collection::vec(prop::sample::select(REF_NAME_PIECES), 0..8)
                    .prop_map(|pieces| pieces.concat()),
                1 => "[^\\x00]{0,12}",
            ]
        }

        #[allow(clippy::disallowed_methods)]
        fn git_accepts_branch_name(name: &str) -> bool {
            Command::new("git")
                .args(["check-ref-format", "--branch", name])
                // Outside a repository `@{-1}` cannot resolve to the previous branch.
                .env("GIT_DIR", "/nonexistent-flint-ref-format-oracle")
                .output()
                .expect("git runs")
                .status
                .success()
        }

        #[test]
        fn the_git_oracle_tells_valid_names_from_invalid_ones() {
            assert!(git_accepts_branch_name("feature/x"));
            assert!(git_accepts_branch_name("a\u{85}b"));
            assert!(!git_accepts_branch_name("a..b"));
            assert!(!git_accepts_branch_name("@{-1}"));
            assert!(!git_accepts_branch_name("-x"));
        }

        fn config(cases: u32) -> ProptestConfig {
            ProptestConfig {
                cases,
                failure_persistence: None,
                ..ProptestConfig::default()
            }
        }

        proptest! {
            #![proptest_config(config(512))]

            #[test]
            fn branch_names_match_git_check_ref_format(name in ref_name()) {
                let expected =
                    git_accepts_branch_name(&name) && !REFUSED_BEYOND_GIT.contains(&name.as_str());
                prop_assert_eq!(is_valid_branch_name(&name), expected, "{:?}", name);
            }
        }

        proptest! {
            #![proptest_config(config(256))]

            #[test]
            fn a_folder_named_after_any_branch_is_usable_and_stable(branch in ref_name()) {
                let folder = worktree_folder_name(&branch);
                prop_assert_eq!(folder_name_problem(&folder), None, "{:?} -> {:?}", branch, folder);
                prop_assert!(!folder.chars().any(char::is_whitespace), "{:?}", folder);
                prop_assert!(!folder.ends_with(['-', '_', '.']), "{:?}", folder);
                prop_assert_eq!(worktree_folder_name(&folder), folder);
            }

            #[test]
            fn a_resolved_location_is_absolute_plain_and_stable(
                segments in prop::collection::vec(prop_oneof!["[a-zé]{1,4}", Just(".".to_string()), Just("..".to_string())], 0..8),
            ) {
                let input = format!("/{}", segments.join("/"));
                let resolved = resolve_location(&input).expect("an absolute input resolves");
                prop_assert!(resolved.is_absolute());
                prop_assert!(
                    resolved
                        .components()
                        .all(|component| !matches!(component, Component::CurDir | Component::ParentDir)),
                    "{:?}",
                    resolved
                );
                prop_assert_eq!(
                    resolve_location(&resolved.to_string_lossy()),
                    Ok(resolved.clone())
                );
                let plain_segments = segments
                    .iter()
                    .filter(|segment| !matches!(segment.as_str(), "." | ".."))
                    .count();
                prop_assert!(resolved.components().count() <= plain_segments + 1);
            }

            #[test]
            fn a_relative_location_is_refused(input in "[a-z.][a-z./ ]{0,10}") {
                prop_assert_eq!(
                    resolve_location(&input),
                    Err("The location must be an absolute path".to_string())
                );
            }

            #[test]
            fn the_preview_is_the_folder_directly_inside_the_location(
                location in "(/[a-zé ]{1,4}){0,4}",
                branch in ref_name(),
            ) {
                let location = resolve_location(if location.is_empty() { "/" } else { &location })
                    .expect("an absolute location resolves");
                let folder = worktree_folder_name(&branch);
                let preview = worktree_path_for(Ok(location.clone()), &folder)
                    .expect("a sanitized folder always makes a path");
                prop_assert_eq!(preview.parent(), Some(location.as_path()));
                prop_assert_eq!(
                    preview.file_name().and_then(|name| name.to_str()),
                    Some(folder.as_str())
                );
                prop_assert_eq!(worktree_path_for(Err("no location".to_string()), &folder), None);
            }

            #[test]
            fn remembered_choices_read_back_equal(
                location in prop::option::of(".*"),
                mode in prop::option::of(prop_oneof![Just(BranchMode::New), Just(BranchMode::Existing)]),
            ) {
                let choices = RememberedChoices { location, mode };
                let json = serde_json::to_string(&choices).expect("serializes");
                prop_assert_eq!(serde_json::from_str::<RememberedChoices>(&json).ok(), Some(choices));
            }

            #[test]
            fn a_remembered_location_restores_the_location_that_was_used(
                location in prop::option::of("(/[a-z]{1,3}){1,3}"),
                default in prop::option::of("(/[a-z]{1,3}){1,3}"),
            ) {
                let location = location.map(PathBuf::from);
                let default = default.map(PathBuf::from);
                let remembered =
                    choices_to_remember(location.clone(), default.clone(), BranchMode::Existing);
                let restored = remembered.location.clone().map(PathBuf::from).or(default.clone());
                prop_assert_eq!(restored, location.clone().or(default.clone()));
                prop_assert_eq!(
                    remembered.location.is_some(),
                    location.is_some() && location != default
                );
                prop_assert_eq!(remembered.mode, Some(BranchMode::Existing));
            }

            #[test]
            fn the_recent_repositories_put_the_newest_first_once(
                recent in prop::collection::vec("/r[0-9]", 0..12),
                repository in "/r[0-9]",
            ) {
                let recent: Vec<PathBuf> = recent.into_iter().map(PathBuf::from).collect();
                let repository = PathBuf::from(repository);
                let updated = with_recent_repository(recent.clone(), &repository);
                prop_assert_eq!(updated.first(), Some(&repository));
                prop_assert!(updated.len() <= MAX_RECENT_REPOSITORIES);
                prop_assert_eq!(
                    updated.iter().filter(|path| **path == repository).count(),
                    1
                );
                let expected_rest: Vec<&PathBuf> = recent
                    .iter()
                    .filter(|path| **path != repository)
                    .take(MAX_RECENT_REPOSITORIES - 1)
                    .collect();
                prop_assert_eq!(updated.iter().skip(1).collect::<Vec<_>>(), expected_rest);
            }
        }
    }
}
