//! What a stash holds beside the diff of its commit.

use anyhow::{Context as _, Result};

use super::GitBinary;
use crate::commit::{CommitDiffEntry, parse_git_diff_raw};
use crate::status::StatusCode;

/// The raw diff of a commit, and for a stash that of the untracked files saved with it.
pub(super) async fn raw_changes(git: &GitBinary, commit: &str) -> Result<(String, String)> {
    let changes = show_raw(git, commit).await?;
    let untracked = match untracked_commit(git, commit).await? {
        Some(untracked) => show_raw(git, &untracked).await?,
        None => String::new(),
    };
    Ok((changes, untracked))
}

async fn show_raw(git: &GitBinary, commit: &str) -> Result<String> {
    let output = git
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
        .arg(commit)
        .arg("--")
        .output()
        .await
        .context("starting git show process")?;
    anyhow::ensure!(
        output.status.success(),
        "git show failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `git stash --include-untracked` records those files in a third parent of the stash.
/// Only the stash list tells such a commit from a merge of three branches.
async fn untracked_commit(git: &GitBinary, commit: &str) -> Result<Option<String>> {
    let stashes = git
        .build_command(&[
            "log",
            "--walk-reflogs",
            "--format=%H %P",
            "refs/stash",
            "--",
        ])
        .output()
        .await
        .context("listing stashes")?;
    // Git fails here when there is no stash at all.
    if !stashes.status.success() {
        return Ok(None);
    }
    let resolved = git
        .build_command(&["rev-parse", "--verify"])
        .arg(format!("{commit}^{{commit}}"))
        .output()
        .await
        .context("resolving the commit")?;
    let resolved = String::from_utf8_lossy(&resolved.stdout);
    Ok(String::from_utf8_lossy(&stashes.stdout)
        .lines()
        .find_map(|line| {
            let mut ids = line.split(' ');
            (ids.next() == Some(resolved.trim()))
                .then(|| ids.nth(2).map(str::to_string))
                .flatten()
        }))
}

pub(super) fn merge_changes<'a>(
    tracked: &'a str,
    untracked: &'a str,
) -> Result<Vec<CommitDiffEntry<'a>>> {
    let mut changes = parse_git_diff_raw(tracked).collect::<Result<Vec<_>>>()?;
    for file in parse_git_diff_raw(untracked) {
        let file = file?;
        // A file removed from the index alone is both a deletion and an untracked file.
        match changes.iter_mut().find(|change| change.path == file.path) {
            Some(change) => {
                change.status = StatusCode::Modified;
                change.new_object = file.new_object;
            }
            None => changes.push(file),
        }
    }
    changes.sort_by_key(|change| change.path);
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui::TestAppContext;

    use crate::repository::{GitRepository as _, RealGitRepository, repo_path};

    #[allow(clippy::disallowed_methods)]
    fn git(directory: &Path, arguments: &[&str]) {
        let output = std::process::Command::new("git")
            .args(arguments)
            .current_dir(directory)
            .env("GIT_CONFIG_GLOBAL", "")
            .env("GIT_CONFIG_SYSTEM", "")
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {arguments:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[gpui::test]
    async fn a_stash_shows_the_untracked_files_it_holds(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("a temporary directory");
        let root = directory.path();
        git(root, &["init", "-b", "main"]);
        std::fs::write(root.join("tracked.txt"), "one\n").expect("the file is written");
        git(root, &["add", "tracked.txt"]);
        git(root, &["commit", "-m", "first"]);
        std::fs::write(root.join("tracked.txt"), "one\ntwo\n").expect("the file is written");
        std::fs::write(root.join("untracked.txt"), "new\n").expect("the file is written");
        git(root, &["stash", "push", "--include-untracked", "-m", "all"]);

        let repository =
            RealGitRepository::new(&root.join(".git"), None, Some("git".into()), cx.executor())
                .expect("the repository opens");
        let diff = repository
            .load_commit("stash@{0}".to_string(), false, cx.to_async())
            .await
            .expect("the stash loads");

        let files: Vec<_> = diff
            .files
            .iter()
            .map(|file| {
                (
                    file.path.clone(),
                    file.old_content.clone(),
                    file.new_content.clone(),
                )
            })
            .collect();
        assert_eq!(
            files,
            vec![
                (
                    repo_path("tracked.txt"),
                    Some(b"one\n".to_vec()),
                    Some(b"one\ntwo\n".to_vec())
                ),
                (repo_path("untracked.txt"), None, Some(b"new\n".to_vec())),
            ]
        );
    }
}
