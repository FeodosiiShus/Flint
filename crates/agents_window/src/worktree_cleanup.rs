use std::path::Path;

use anyhow::Result;
use fs::Fs;

pub(crate) async fn has_uncommitted_changes(
    worktree: &Path,
    git_binary: Option<&Path>,
) -> Result<bool> {
    let status = crate::worktree::git_output(
        git_binary.unwrap_or(Path::new("git")),
        worktree,
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )
    .await?;
    Ok(!status.trim().is_empty())
}

pub(crate) async fn inspect(
    worktree: &Path,
    git_binary: Option<&Path>,
) -> (Result<Vec<String>>, bool) {
    let uncommitted = has_uncommitted_changes(worktree, git_binary)
        .await
        .unwrap_or_else(|error| {
            log::warn!("reading the uncommitted changes of a worktree: {error:#}");
            false
        });
    let ignored = crate::worktree::ignored_paths(worktree, git_binary).await;
    (ignored, uncommitted)
}

pub(crate) fn cleanup_detail(
    worktree: &Path,
    ignored: Result<Vec<String>>,
    uncommitted: bool,
) -> String {
    const NAMED: usize = 10;
    let mut detail = format!("{}\nIts branch stays.", worktree.display());
    if uncommitted {
        detail.push_str(
            "\n\nThe worktree has uncommitted changes and stays. Commit or discard them before deleting it.",
        );
    }
    match ignored {
        Ok(ignored) if ignored.is_empty() => {}
        Ok(ignored) => {
            if uncommitted {
                detail.push_str("\n\nThese files are ignored by git and stay with it:");
            } else {
                detail.push_str("\n\nThese files are ignored by git and will be deleted too:");
            }
            for path in ignored.iter().take(NAMED) {
                detail.push('\n');
                detail.push_str(path);
            }
            if ignored.len() > NAMED {
                detail.push_str(&format!("\nand {} more", ignored.len() - NAMED));
            }
        }
        Err(error) => {
            log::warn!("listing the ignored files of a worktree: {error:#}");
            if uncommitted {
                detail.push_str("\n\nFiles that git ignores stay in the worktree too.");
            } else {
                detail.push_str("\n\nFiles that git ignores will be deleted too.");
            }
        }
    }
    detail
}

fn uncommitted_problem(worktree: &Path) -> String {
    format!(
        "The worktree {} has uncommitted changes, so it was kept. Commit or discard them before deleting it.",
        worktree.display()
    )
}

pub(crate) async fn remove(
    fs: &dyn Fs,
    worktree: &Path,
    git_binary: Option<&Path>,
) -> Result<(), String> {
    if has_uncommitted_changes(worktree, git_binary)
        .await
        .unwrap_or_else(|error| {
            log::warn!("reading the uncommitted changes of a worktree: {error:#}");
            false
        })
    {
        return Err(uncommitted_problem(worktree));
    }
    match crate::worktree::remove_worktree(fs, worktree, git_binary).await {
        Ok(()) => Ok(()),
        Err(error) => {
            if has_uncommitted_changes(worktree, git_binary)
                .await
                .unwrap_or(false)
                || error.to_string().contains("modified or untracked")
            {
                Err(uncommitted_problem(worktree))
            } else {
                Err(format!(
                    "The worktree {} stays: {error:#}",
                    worktree.display()
                ))
            }
        }
    }
}
