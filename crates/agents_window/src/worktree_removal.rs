//! What would be lost with a linked worktree, and removing one that loses nothing the user wasn't
//! told about.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context as _, Result};

use crate::usage::CommandRunner;

const INSPECTION_TIMEOUT: Duration = Duration::from_secs(60);
/// Git is not to be stopped while it deletes, and a build folder may take a while.
const REMOVAL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const MAX_NAMES: usize = 8;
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
    /// Commits that no branch, tag or remote has.
    DetachedCommits(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BranchFate {
    Deleted(String),
    /// Stays, with these commits that no remote has.
    KeptUnpushed {
        branch: String,
        commits: Vec<String>,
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
            BranchFate::KeptUnpushed {
                branch,
                commits: lines(unpushed),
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
        BranchFate::KeptUnpushed { .. } | BranchFate::KeptDefault(_) | BranchFate::Detached => None,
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
            BranchFate::KeptUnpushed { branch, commits } => parts.push(format!(
                "The branch {branch} stays, because these commits are not pushed:{}",
                bullets(commits)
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
            Obstacle::DetachedCommits(commits) => {
                format!("These commits are on no branch:{}", bullets(commits))
            }
        }
    }
}

#[cfg(test)]
mod tests;
