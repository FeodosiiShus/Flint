//! What "Force Checkout" throws away, so that only the files the user was told about are
//! discarded and they come back when the checkout fails.

use std::fs::Permissions;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result};
use collections::HashMap;
use futures::FutureExt as _;
use futures::future::BoxFuture;
use util::ResultExt as _;

use super::{
    GitBinary, LITERAL_PATHSPECS_ENV, RealGitRepository, RepoPath, chunk_pathspecs,
    ensure_git_success, run_pathspec_command,
};

const STASH_MESSAGE: &str = "Discarded by Force Checkout";
const SUBMODULE_MODE: &str = "160000";

type Environment = Arc<HashMap<String, String>>;

/// The discarded changes, kept until the checkout they made room for has succeeded.
#[derive(Debug, Default)]
pub struct DiscardedChanges {
    files: Vec<SavedFile>,
    /// A stash of the index and the worktree, listed in `git stash list` until it is forgotten.
    stash: Option<String>,
    /// The commit and the branch `HEAD` was on.
    head: String,
}

#[derive(Debug)]
struct SavedFile {
    path: RepoPath,
    content: SavedContent,
}

/// The bytes on disk, which git may not give back as they were after its line ending and
/// filter conversions.
#[derive(Debug)]
enum SavedContent {
    Missing,
    File {
        bytes: Vec<u8>,
        permissions: Permissions,
    },
    Symlink(PathBuf),
}

pub trait ForcedCheckout: Send + Sync {
    /// Whether all of `files` can be saved and given back. A submodule cannot.
    fn can_discard(&self, files: Vec<RepoPath>) -> BoxFuture<'_, Result<bool>>;

    /// Sets `files`, and nothing else, back to `HEAD` in the index and the worktree.
    fn discard(
        &self,
        files: Vec<RepoPath>,
        env: Environment,
    ) -> BoxFuture<'_, Result<DiscardedChanges>>;

    /// Gives the changes back after a checkout that failed. Returns `false`, having written
    /// nothing, if `HEAD` moved all the same, as it does when a `post-checkout` hook fails: the
    /// old content would turn into staged reverts of the new branch.
    fn restore(&self, discarded: DiscardedChanges, env: Environment)
    -> BoxFuture<'_, Result<bool>>;

    fn forget(&self, discarded: DiscardedChanges, env: Environment) -> BoxFuture<'_, Result<()>>;
}

impl ForcedCheckout for RealGitRepository {
    fn can_discard(&self, files: Vec<RepoPath>) -> BoxFuture<'_, Result<bool>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move {
                let git = git?;
                let env = HashMap::default();
                let index = list(&git, &["ls-files", "--stage", "-z"], &files, &env).await?;
                let head = list(&git, &["ls-tree", "-z", "HEAD"], &files, &env).await?;
                Ok(!index
                    .iter()
                    .chain(&head)
                    .any(|entry| entry.mode == SUBMODULE_MODE))
            })
            .boxed()
    }

    fn discard(
        &self,
        files: Vec<RepoPath>,
        env: Environment,
    ) -> BoxFuture<'_, Result<DiscardedChanges>> {
        let git = self.git_binary_in_worktree();
        let work_directory = self.working_directory();
        self.executor
            .spawn(async move {
                let git = git?;
                let work_directory = work_directory?;
                discard(&git, &work_directory, files, &env).await
            })
            .boxed()
    }

    fn restore(
        &self,
        discarded: DiscardedChanges,
        env: Environment,
    ) -> BoxFuture<'_, Result<bool>> {
        let git = self.git_binary_in_worktree();
        let work_directory = self.working_directory();
        self.executor
            .spawn(async move {
                let git = git?;
                if current_head(&git, &env).await? != discarded.head {
                    // A stash that stays behind loses nothing.
                    drop_stash(&git, &discarded, &env).await.log_err();
                    return Ok(false);
                }
                restore(&git, &work_directory?, &discarded, &env).await?;
                drop_stash(&git, &discarded, &env).await?;
                Ok(true)
            })
            .boxed()
    }

    fn forget(&self, discarded: DiscardedChanges, env: Environment) -> BoxFuture<'_, Result<()>> {
        let git = self.git_binary_in_worktree();
        self.executor
            .spawn(async move { drop_stash(&git?, &discarded, &env).await })
            .boxed()
    }
}

struct ListedEntry {
    mode: String,
    oid: String,
    /// The index stage, absent from a tree listing.
    stage: Option<String>,
    path: String,
}

/// Reads the `-z` output of `ls-files --stage` and `ls-tree`.
async fn list(
    git: &GitBinary,
    arguments: &[&str],
    paths: &[RepoPath],
    env: &HashMap<String, String>,
) -> Result<Vec<ListedEntry>> {
    let mut entries = Vec::new();
    for chunk in chunk_pathspecs(paths) {
        let output = ensure_git_success(
            git.build_stable_command_with_env(arguments, env)
                .env(LITERAL_PATHSPECS_ENV, "1")
                .arg("--")
                .args(chunk.iter().map(|path| path.as_unix_str()))
                .output()
                .await?,
        )?;
        let is_tree = arguments.first() == Some(&"ls-tree");
        for record in String::from_utf8_lossy(&output.stdout).split_terminator('\0') {
            let (metadata, path) = record
                .split_once('\t')
                .with_context(|| format!("malformed listing: {record:?}"))?;
            let mut fields = metadata.split(' ');
            let mode = fields.next();
            if is_tree {
                fields.next();
            }
            let (Some(mode), Some(oid)) = (mode, fields.next()) else {
                anyhow::bail!("malformed listing: {record:?}");
            };
            entries.push(ListedEntry {
                mode: mode.to_string(),
                oid: oid.to_string(),
                stage: fields.next().map(str::to_string),
                path: path.to_string(),
            });
        }
    }
    Ok(entries)
}

async fn discard(
    git: &GitBinary,
    work_directory: &Path,
    paths: Vec<RepoPath>,
    env: &HashMap<String, String>,
) -> Result<DiscardedChanges> {
    let index = list(git, &["ls-files", "--stage", "-z"], &paths, env).await?;
    let head = list(git, &["ls-tree", "-z", "HEAD"], &paths, env).await?;
    let listed_in = |entries: &[ListedEntry], path: &RepoPath| {
        entries.iter().any(|entry| entry.path == path.as_unix_str())
    };
    let mut in_head = Vec::new();
    let mut only_in_index = Vec::new();
    for path in &paths {
        if listed_in(&head, path) {
            in_head.push(path.clone());
        } else if listed_in(&index, path) {
            only_in_index.push(path.clone());
        } else {
            anyhow::bail!(
                "Nothing was discarded: Git does not track {}.",
                path.as_unix_str()
            );
        }
    }
    anyhow::ensure!(
        index
            .iter()
            .all(|entry| entry.stage.as_deref() == Some("0")),
        "Nothing was discarded: resolve the merge conflicts first."
    );

    let files = paths
        .into_iter()
        .map(|path| {
            let content = read(&work_directory.join(path.as_std_path()))?;
            Ok(SavedFile { path, content })
        })
        .collect::<Result<Vec<_>>>()?;
    let head_reference = current_head(git, env).await?;
    let stash = store_stash(git, env).await?;
    let discarded = DiscardedChanges {
        files,
        stash,
        head: head_reference,
    };

    let removed = async {
        // `git restore` runs the `post-checkout` hook, which is for the checkout that follows: a
        // failing hook must not stop it from happening.
        let restore_head = [
            "-c",
            "core.hooksPath=/dev/null",
            "restore",
            "--source=HEAD",
            "--staged",
            "--worktree",
        ];
        run_pathspec_command(git, &restore_head, &in_head, env).await?;
        run_pathspec_command(git, &["rm", "--force", "--quiet"], &only_in_index, env).await
    }
    .await;
    if let Err(error) = removed {
        restore(git, work_directory, &discarded, env).await?;
        drop_stash(git, &discarded, env).await.log_err();
        return Err(error);
    }
    Ok(discarded)
}

async fn current_head(git: &GitBinary, env: &HashMap<String, String>) -> Result<String> {
    let arguments = ["rev-parse", "HEAD", "--symbolic-full-name", "HEAD"];
    let output = ensure_git_success(
        git.build_stable_command_with_env(&arguments, env)
            .output()
            .await?,
    )?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

async fn store_stash(git: &GitBinary, env: &HashMap<String, String>) -> Result<Option<String>> {
    let output = ensure_git_success(
        git.build_stable_command_with_env(&["stash", "create"], env)
            .output()
            .await?,
    )?;
    let stash = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if stash.is_empty() {
        return Ok(None);
    }
    ensure_git_success(
        git.build_stable_command_with_env(
            &["stash", "store", "--message", STASH_MESSAGE, &stash],
            env,
        )
        .output()
        .await?,
    )?;
    Ok(Some(stash))
}

/// Drops the stash by its commit, since others may have been pushed on top of it.
async fn drop_stash(
    git: &GitBinary,
    discarded: &DiscardedChanges,
    env: &HashMap<String, String>,
) -> Result<()> {
    let Some(stash) = &discarded.stash else {
        return Ok(());
    };
    let output = ensure_git_success(
        git.build_stable_command_with_env(&["stash", "list", "--format=%H"], env)
            .output()
            .await?,
    )?;
    let position = String::from_utf8_lossy(&output.stdout)
        .lines()
        .position(|listed| listed == stash);
    if let Some(position) = position {
        let entry = format!("stash@{{{position}}}");
        ensure_git_success(
            git.build_stable_command_with_env(&["stash", "drop", "--quiet", &entry], env)
                .output()
                .await?,
        )?;
    }
    Ok(())
}

async fn restore(
    git: &GitBinary,
    work_directory: &Path,
    discarded: &DiscardedChanges,
    env: &HashMap<String, String>,
) -> Result<()> {
    restore_files(git, work_directory, discarded, env)
        .await
        .with_context(|| match &discarded.stash {
            Some(stash) => {
                format!("Your discarded changes are in the stash \"{STASH_MESSAGE}\" ({stash})")
            }
            None => "Could not give the discarded changes back".to_string(),
        })
}

async fn restore_files(
    git: &GitBinary,
    work_directory: &Path,
    discarded: &DiscardedChanges,
    env: &HashMap<String, String>,
) -> Result<()> {
    let paths = discarded
        .files
        .iter()
        .map(|file| file.path.clone())
        .collect::<Vec<_>>();
    // The second parent of a stash is the index; without a stash the index matched `HEAD`.
    let index_tree = match &discarded.stash {
        Some(stash) => format!("{stash}^2"),
        None => "HEAD".to_string(),
    };
    let staged = list(git, &["ls-tree", "-z", &index_tree], &paths, env).await?;
    for file in &discarded.files {
        let path = file.path.as_unix_str();
        let entry = staged.iter().find(|entry| entry.path == path);
        let cache_info = entry.map(|entry| format!("{},{},{path}", entry.mode, entry.oid));
        let arguments = match &cache_info {
            Some(cache_info) => vec!["update-index", "--add", "--cacheinfo", cache_info],
            None => vec!["update-index", "--force-remove", "--", path],
        };
        ensure_git_success(
            git.build_stable_command_with_env(&arguments, env)
                .output()
                .await?,
        )?;
        write(&work_directory.join(file.path.as_std_path()), &file.content)
            .with_context(|| format!("could not write {path}"))?;
    }
    Ok(())
}

fn read(path: &Path) -> Result<SavedContent> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(SavedContent::Missing),
        Err(error) => return Err(error.into()),
    };
    if metadata.is_symlink() {
        return Ok(SavedContent::Symlink(std::fs::read_link(path)?));
    }
    Ok(SavedContent::File {
        bytes: std::fs::read(path).with_context(|| format!("could not save {}", path.display()))?,
        permissions: metadata.permissions(),
    })
}

fn write(path: &Path, content: &SavedContent) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    if matches!(content, SavedContent::Missing) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match content {
        SavedContent::Missing => {}
        SavedContent::File { bytes, permissions } => {
            std::fs::write(path, bytes)?;
            std::fs::set_permissions(path, permissions.clone())?;
        }
        #[cfg(unix)]
        SavedContent::Symlink(target) => std::os::unix::fs::symlink(target, path)?,
        #[cfg(not(unix))]
        SavedContent::Symlink(_) => anyhow::bail!("symbolic links are not supported here"),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
