//! What would be lost with a linked worktree, and removing one that loses nothing the user wasn't
//! told about.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context as _, Result};
use gpui::{AsyncWindowContext, PromptLevel, SharedString, WeakEntity};
use ui::{ActivityIndicatorKind, prelude::*};
use util::ResultExt as _;
use workspace::MultiWorkspace;

use crate::{
    AgentsWindow,
    pull_request::{PullRequestState, read_pull_request},
    thread_store::ThreadId,
    usage::CommandRunner,
};

const INSPECTION_TIMEOUT: Duration = Duration::from_secs(60);
/// Git is not to be stopped while it deletes, and a build folder may take a while.
const REMOVAL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const MAX_NAMES: usize = 8;
const STOP_CHECK_INTERVAL: Duration = Duration::from_millis(100);
const STOP_TIMEOUT: Duration = Duration::from_secs(20);
/// What Git keeps for a worktree while an operation is unfinished, and goes with the worktree.
const UNFINISHED_OPERATIONS: [(&str, &str); 6] = [
    ("MERGE_HEAD", "merge"),
    ("rebase-merge", "rebase"),
    ("rebase-apply", "rebase"),
    ("CHERRY_PICK_HEAD", "cherry-pick"),
    ("REVERT_HEAD", "revert"),
    ("BISECT_LOG", "bisect"),
];

/// Why a worktree has to stay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Obstacle {
    MainWorktree,
    Locked,
    ContainsWorktree(PathBuf),
    UnfinishedOperation(&'static str),
    /// Changed or new files.
    Uncommitted(Vec<String>),
    /// Files whose changes Git was told not to report.
    Unreported(Vec<String>),
    /// Commits of the branch that no remote has.
    Unpushed {
        branch: String,
        commits: Vec<String>,
    },
    /// Commits that no branch, tag or remote has.
    DetachedCommits(Vec<String>),
    /// Another session, by its title.
    OtherSession(SharedString),
    /// An agent in a terminal of the project.
    TerminalAgent,
    /// Files with changes in the editor that are not on disk.
    Unsaved(Vec<String>),
    /// The session's agent took up work again.
    Working,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BranchFate {
    Deleted(String),
    /// Stays, as Git doesn't find its commits on the remote. GitHub has them: the pull request
    /// that ends with the very same commit is merged.
    KeptMerged {
        branch: String,
        pull_request: u64,
    },
    /// The branch others start from stays.
    KeptDefault(String),
    /// No branch is checked out.
    Detached,
}

/// What goes and what stays, for the user to agree to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Removal {
    root: PathBuf,
    main_worktree: PathBuf,
    /// Files and folders Git ignores, which it deletes without a word: files first.
    ignored: Vec<String>,
    branch: BranchFate,
    commit: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Tells why the branch is still there although it was to go.
    Removed { branch_problem: Option<String> },
    /// The worktree changed since the user agreed, and nothing was deleted.
    Changed(Box<Result<Removal, Obstacle>>),
}

struct ListedWorktree {
    path: PathBuf,
    is_locked: bool,
}

async fn git(commands: &dyn CommandRunner, directory: &Path, arguments: &[&str]) -> Result<String> {
    commands
        .run_in(directory, "git", arguments, INSPECTION_TIMEOUT)
        .await
}

fn listed_worktrees(porcelain: &str) -> Vec<ListedWorktree> {
    let mut worktrees = Vec::<ListedWorktree>::new();
    for line in porcelain.split('\0') {
        if let Some(path) = line.strip_prefix("worktree ") {
            worktrees.push(ListedWorktree {
                path: path.into(),
                is_locked: false,
            });
        } else if (line == "locked" || line.starts_with("locked "))
            && let Some(worktree) = worktrees.last_mut()
        {
            worktree.is_locked = true;
        }
    }
    worktrees
}

/// The files with changes and the ignored ones.
fn parse_status(porcelain: &str) -> (Vec<String>, Vec<String>) {
    let mut uncommitted = Vec::new();
    let mut ignored = Vec::new();
    let mut entries = porcelain.split('\0');
    while let Some(entry) = entries.next() {
        let Some((state, path)) = entry.split_at_checked(3) else {
            continue;
        };
        if state == "!! " {
            ignored.push(path.to_string());
            continue;
        }
        uncommitted.push(path.to_string());
        if state.contains(['R', 'C']) {
            // The name it had before.
            entries.next();
        }
    }
    ignored.sort_by_key(|path| (path.ends_with('/'), path.clone()));
    (uncommitted, ignored)
}

fn lines(output: String) -> Vec<String> {
    output.lines().map(ToOwned::to_owned).collect()
}

/// Finds out what removing the worktree that `directory` is in would take away.
pub(crate) async fn inspect(
    commands: &dyn CommandRunner,
    directory: &Path,
) -> Result<Result<Removal, Obstacle>> {
    let paths = git(
        commands,
        directory,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
        ],
    )
    .await?;
    let paths = paths.lines().map(PathBuf::from).collect::<Vec<_>>();
    let [root, git_directory, common_directory] = paths.as_slice() else {
        anyhow::bail!("git named no worktree for {}", directory.display());
    };
    if git_directory == common_directory {
        return Ok(Err(Obstacle::MainWorktree));
    }

    let worktrees =
        listed_worktrees(&git(commands, root, &["worktree", "list", "--porcelain", "-z"]).await?);
    let main_worktree = worktrees
        .first()
        .context("git lists no worktrees")?
        .path
        .clone();
    if worktrees
        .iter()
        .any(|worktree| worktree.path == *root && worktree.is_locked)
    {
        return Ok(Err(Obstacle::Locked));
    }
    if let Some(inner) = worktrees
        .iter()
        .find(|worktree| worktree.path != *root && worktree.path.starts_with(root))
    {
        return Ok(Err(Obstacle::ContainsWorktree(inner.path.clone())));
    }
    for (file, operation) in UNFINISHED_OPERATIONS {
        if smol::fs::symlink_metadata(git_directory.join(file))
            .await
            .is_ok()
        {
            return Ok(Err(Obstacle::UnfinishedOperation(operation)));
        }
    }

    let status = git(
        commands,
        root,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignored=matching",
            "--ignore-submodules=none",
        ],
    )
    .await?;
    let (uncommitted, ignored) = parse_status(&status);
    if !uncommitted.is_empty() {
        return Ok(Err(Obstacle::Uncommitted(uncommitted)));
    }
    let mut unreported = Vec::new();
    for entry in git(commands, root, &["ls-files", "-v", "-z"])
        .await?
        .split('\0')
    {
        let Some((tag, path)) = entry.split_once(' ') else {
            continue;
        };
        let is_unreported = tag == "S" || tag.chars().all(|tag| tag.is_ascii_lowercase());
        // A sparse checkout leaves files out the same way.
        if is_unreported && smol::fs::symlink_metadata(root.join(path)).await.is_ok() {
            unreported.push(path.to_string());
        }
    }
    if !unreported.is_empty() {
        return Ok(Err(Obstacle::Unreported(unreported)));
    }

    let commit = git(commands, root, &["rev-parse", "HEAD"])
        .await?
        .trim()
        .to_string();
    let branch = git(commands, root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .await?
        .trim()
        .to_string();
    let branch = if branch == "HEAD" {
        let lost = git(
            commands,
            root,
            &[
                "log",
                "--format=%h %s",
                "HEAD",
                "--not",
                "--branches",
                "--tags",
                "--remotes",
            ],
        )
        .await?;
        if !lost.trim().is_empty() {
            return Ok(Err(Obstacle::DetachedCommits(lines(lost))));
        }
        BranchFate::Detached
    } else {
        let unpushed = git(
            commands,
            root,
            &["log", "--format=%h %s", "HEAD", "--not", "--remotes"],
        )
        .await?;
        if !unpushed.trim().is_empty() {
            let Some(pull_request) = merged_pull_request(commands, root, &commit).await else {
                return Ok(Err(Obstacle::Unpushed {
                    branch,
                    commits: lines(unpushed),
                }));
            };
            BranchFate::KeptMerged {
                branch,
                pull_request,
            }
        } else if is_default_branch(commands, root, &branch).await? {
            BranchFate::KeptDefault(branch)
        } else {
            BranchFate::Deleted(branch)
        }
    };
    Ok(Ok(Removal {
        root: root.clone(),
        main_worktree,
        ignored,
        branch,
        commit,
    }))
}

/// The merged pull request whose last commit is `commit`, as after a squash merge that deleted the
/// remote branch. Without a clear answer from GitHub there is none.
async fn merged_pull_request(
    commands: &dyn CommandRunner,
    root: &Path,
    commit: &str,
) -> Option<u64> {
    match read_pull_request(commands, root).await {
        Ok(pull_request) => (pull_request.state == PullRequestState::Merged
            && pull_request.head == commit)
            .then_some(pull_request.number),
        Err(error) => {
            log::debug!("GitHub does not say whether the branch is merged: {error:#}");
            None
        }
    }
}

async fn is_default_branch(
    commands: &dyn CommandRunner,
    root: &Path,
    branch: &str,
) -> Result<bool> {
    if matches!(branch, "main" | "master") {
        return Ok(true);
    }
    let heads = git(
        commands,
        root,
        &[
            "for-each-ref",
            "--format=%(symref:lstrip=3)",
            "refs/remotes",
        ],
    )
    .await?;
    Ok(heads.lines().any(|head| head == branch))
}

/// Removes the worktree if it is still as the user saw it. Git is never forced: it refuses on its
/// own when there are changes by now, and keeps a branch it doesn't find merged.
pub(crate) async fn remove(commands: &dyn CommandRunner, agreed: &Removal) -> Result<Outcome> {
    let found = inspect(commands, &agreed.root).await?;
    if found.as_ref() != Ok(agreed) {
        return Ok(Outcome::Changed(Box::new(found)));
    }
    let root = agreed
        .root
        .to_str()
        .context("the worktree's path is not text")?;
    commands
        .run_in(
            &agreed.main_worktree,
            "git",
            &["worktree", "remove", "--", root],
            REMOVAL_TIMEOUT,
        )
        .await?;
    let branch_problem = match &agreed.branch {
        BranchFate::Deleted(branch) => git(
            commands,
            &agreed.main_worktree,
            &["branch", "-d", "--", branch],
        )
        .await
        .err()
        .map(|error| format!("{error:#}")),
        BranchFate::KeptMerged { .. } | BranchFate::KeptDefault(_) | BranchFate::Detached => None,
    };
    Ok(Outcome::Removed { branch_problem })
}

fn bullets(names: &[String]) -> String {
    let mut text = String::new();
    for name in names.iter().take(MAX_NAMES) {
        text.push_str(&format!("\n• {name}"));
    }
    if names.len() > MAX_NAMES {
        text.push_str(&format!("\n• and {} more", names.len() - MAX_NAMES));
    }
    text
}

impl Removal {
    /// What the user agrees to.
    pub(crate) fn description(&self) -> String {
        let mut parts = vec![format!("The folder {} is deleted.", self.root.display())];
        if !self.ignored.is_empty() {
            parts.push(format!(
                "These are not in Git and are lost with it:{}",
                bullets(&self.ignored)
            ));
        }
        match &self.branch {
            BranchFate::Deleted(branch) => parts.push(format!(
                "The local branch {branch} is deleted as well. All its commits are on the remote."
            )),
            BranchFate::KeptMerged {
                branch,
                pull_request,
            } => parts.push(format!(
                "Pull request #{pull_request} is merged and ends with the same commit, so \
                 GitHub has everything. The local branch {branch} stays."
            )),
            BranchFate::KeptDefault(branch) => parts.push(format!("The branch {branch} stays.")),
            BranchFate::Detached => {}
        }
        parts.join("\n\n")
    }
}

impl Obstacle {
    pub(crate) fn description(&self) -> String {
        match self {
            Obstacle::MainWorktree => {
                "This is the repository itself, not a separate worktree.".into()
            }
            Obstacle::Locked => {
                "The worktree is locked. Unlock it with git worktree unlock.".into()
            }
            Obstacle::ContainsWorktree(path) => {
                format!("Another worktree is inside of it: {}", path.display())
            }
            Obstacle::UnfinishedOperation(operation) => {
                format!("A {operation} is not finished there.")
            }
            Obstacle::Uncommitted(files) => {
                format!("It has changes that are not committed:{}", bullets(files))
            }
            Obstacle::Unreported(files) => format!(
                "Git was told not to report changes to these files, so they may be lost:{}",
                bullets(files)
            ),
            Obstacle::Unpushed { branch, commits } => format!(
                "The branch {branch} has commits that are not pushed:{}",
                bullets(commits)
            ),
            Obstacle::DetachedCommits(commits) => {
                format!("These commits are on no branch:{}", bullets(commits))
            }
            Obstacle::OtherSession(title) => format!("The session “{title}” works there too."),
            Obstacle::TerminalAgent => "An agent works there in the terminal.".into(),
            Obstacle::Unsaved(files) => {
                format!("The editor has unsaved changes to:{}", bullets(files))
            }
            Obstacle::Working => "The agent works again.".into(),
        }
    }
}

/// Who else may have something to lose in a worktree.
struct OtherUsers {
    sessions: Vec<(SharedString, PathBuf)>,
    unsaved_files: Vec<PathBuf>,
    /// The folders of the projects with a working agent in a terminal.
    terminal_agents: Vec<PathBuf>,
}

impl OtherUsers {
    async fn obstacle(self, root: &Path) -> Option<Obstacle> {
        for (title, directory) in self.sessions {
            if is_inside(&directory, root).await {
                return Some(Obstacle::OtherSession(title));
            }
        }
        let mut unsaved = Vec::new();
        for file in self.unsaved_files {
            if is_inside(&file, root).await {
                unsaved.push(file.to_string_lossy().into_owned());
            }
        }
        if !unsaved.is_empty() {
            return Some(Obstacle::Unsaved(unsaved));
        }
        for directory in self.terminal_agents {
            if is_inside(&directory, root).await {
                return Some(Obstacle::TerminalAgent);
            }
        }
        None
    }
}

/// Git names the worktree without symlinks, the app may know it by another path. A file that was
/// deleted, but still has changes in the editor, is found by its nearest folder.
async fn is_inside(path: &Path, root: &Path) -> bool {
    if path.starts_with(root) {
        return true;
    }
    for ancestor in path.ancestors() {
        if let Ok(real) = smol::fs::canonicalize(ancestor).await {
            return real.starts_with(root);
        }
    }
    false
}

impl AgentsWindow {
    /// Closes the session and deletes the worktree it works in, once the user knows what goes
    /// with it. Says why when the worktree has to stay.
    pub(crate) fn delete_worktree(
        &mut self,
        id: ThreadId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let problem = match Self::close_and_delete(&this, id, cx).await {
                Ok(problem) => problem,
                Err(error) => Some(format!("{error:#}")),
            };
            if let Some(problem) = problem {
                show_message("The worktree was not deleted", &problem, cx).await;
            }
        })
        .detach();
    }

    /// Returns why the worktree stays, or `None` when it is gone or the user changed their mind.
    async fn close_and_delete(
        this: &WeakEntity<Self>,
        id: ThreadId,
        cx: &mut AsyncWindowContext,
    ) -> Result<Option<String>> {
        if !Self::stop_working_agent(this, id, cx).await? {
            return Ok(None);
        }
        let (commands, directory) = this.read_with(cx, |this, cx| {
            (
                this.services.commands.clone(),
                this.session_directory(id, cx),
            )
        })?;
        let directory = directory.context("the session is gone")?;
        let agreed = match inspect(commands.as_ref(), &directory).await? {
            Ok(removal) => removal,
            Err(obstacle) => return Ok(Some(obstacle.description())),
        };
        if let Some(obstacle) = Self::other_use(this, id, &agreed.root, cx).await? {
            return Ok(Some(obstacle.description()));
        }

        let answer = this.update_in(cx, |this, window, cx| {
            let title = this
                .sidebar
                .read(cx)
                .summary(id)
                .map(|session| session.title.clone())
                .unwrap_or_default();
            window.prompt(
                PromptLevel::Warning,
                &format!("Close “{title}” and delete its worktree?"),
                Some(&agreed.description()),
                &["Delete Worktree", "Cancel"],
                cx,
            )
        })?;
        if answer.await != Ok(0) {
            return Ok(None);
        }
        if let Some(obstacle) = Self::other_use(this, id, &agreed.root, cx).await? {
            return Ok(Some(obstacle.description()));
        }
        // The agent ends first, so that it changes nothing between the last look and the removal.
        let was_working = this.update_in(cx, |this, window, cx| {
            let is_working = this
                .session(id)
                .is_some_and(|session| session.thread.read(cx).status.is_running());
            if !is_working {
                this.remove_session(id, window, cx);
                this.store
                    .update(cx, |store, cx| store.set_archived(id, true, cx));
            }
            is_working
        })?;
        if was_working {
            return Ok(Some(Obstacle::Working.description()));
        }

        let outcome = remove(commands.as_ref(), &agreed).await;
        if !matches!(outcome, Ok(Outcome::Removed { .. })) {
            this.update(cx, |this, cx| this.restore_session(id, cx))?;
        }
        match outcome? {
            Outcome::Removed { branch_problem } => {
                if let Some(problem) = branch_problem {
                    show_message(
                        "The worktree is deleted, but its branch is not",
                        &problem,
                        cx,
                    )
                    .await;
                }
                Ok(None)
            }
            Outcome::Changed(found) => Ok(Some(match *found {
                Ok(removal) => format!(
                    "It changed in the meantime. This is how it is now:\n\n{}",
                    removal.description()
                ),
                Err(obstacle) => obstacle.description(),
            })),
        }
    }

    /// Returns whether the session's agent rests, after asking to stop one that works.
    async fn stop_working_agent(
        this: &WeakEntity<Self>,
        id: ThreadId,
        cx: &mut AsyncWindowContext,
    ) -> Result<bool> {
        let working = this.update_in(cx, |this, window, cx| {
            let session = this
                .session(id)
                .filter(|session| session.thread.read(cx).status.is_running())?;
            let thread = session.thread.clone();
            let answer = window.prompt(
                PromptLevel::Warning,
                &format!("Stop “{}”?", session.title(cx)),
                Some(
                    "The agent is still working. It has to stop before Flint can look at what \
                     would be deleted with the worktree.",
                ),
                &["Stop Agent", "Cancel"],
                cx,
            );
            Some((thread, answer))
        })?;
        let Some((thread, answer)) = working else {
            return Ok(true);
        };
        if answer.await != Ok(0) {
            return Ok(false);
        }
        thread.update(cx, |thread, cx| {
            if thread.status.is_running() {
                thread.cancel(cx);
            }
        });
        let mut waited = Duration::ZERO;
        while thread.read_with(cx, |thread, _| thread.status.is_running()) {
            anyhow::ensure!(waited < STOP_TIMEOUT, "the agent has not stopped yet");
            cx.background_executor().timer(STOP_CHECK_INTERVAL).await;
            waited += STOP_CHECK_INTERVAL;
        }
        Ok(true)
    }

    async fn other_use(
        this: &WeakEntity<Self>,
        id: ThreadId,
        root: &Path,
        cx: &mut AsyncWindowContext,
    ) -> Result<Option<Obstacle>> {
        let users = this.update(cx, |this, cx| this.other_users(id, cx))?;
        Ok(users.obstacle(root).await)
    }

    fn other_users(&self, id: ThreadId, cx: &mut Context<Self>) -> OtherUsers {
        let live = self
            .sessions
            .iter()
            .filter(|session| session.id != id)
            .map(|session| (session.title(cx), session.directory.clone()));
        let stored = self
            .store
            .read(cx)
            .entries()
            .filter(|stored| stored.id != id && !stored.archived)
            .map(|stored| (stored.display_title(), stored.directory.clone()));
        let sessions = live.chain(stored).collect();

        let mut unsaved_files = Vec::new();
        let mut terminal_agents = Vec::new();
        for window in cx.windows() {
            let Some(code_window) = window.downcast::<MultiWorkspace>() else {
                continue;
            };
            code_window
                .read_with(cx, |multi_workspace, cx| {
                    for workspace in multi_workspace.workspaces() {
                        let workspace_id = workspace.entity_id();
                        let workspace = workspace.read(cx);
                        for buffer in workspace.project().read(cx).opened_buffers(cx) {
                            let buffer = buffer.read(cx);
                            if buffer.is_dirty()
                                && let Some(file) = buffer.file().and_then(|file| file.as_local())
                            {
                                unsaved_files.push(file.abs_path(cx));
                            }
                        }
                        let activity = cx
                            .try_global::<workspace::AgentActivity>()
                            .and_then(|activity| activity.terminal_activity(workspace_id));
                        if matches!(
                            activity,
                            Some(
                                ActivityIndicatorKind::Running
                                    | ActivityIndicatorKind::NeedsAttention
                            )
                        ) {
                            terminal_agents.extend(
                                workspace
                                    .visible_worktrees(cx)
                                    .map(|worktree| worktree.read(cx).abs_path().to_path_buf()),
                            );
                        }
                    }
                })
                .log_err();
        }
        OtherUsers {
            sessions,
            unsaved_files,
            terminal_agents,
        }
    }
}

async fn show_message(title: &str, detail: &str, cx: &mut AsyncWindowContext) {
    let answer = cx
        .update(|window, cx| window.prompt(PromptLevel::Info, title, Some(detail), &["OK"], cx))
        .log_err();
    if let Some(answer) = answer {
        answer.await.ok();
    }
}

#[cfg(test)]
mod tests;
