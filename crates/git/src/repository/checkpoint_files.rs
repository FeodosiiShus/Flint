//! What a checkpoint takes from the working folder.

use std::ffi::{OsStr, OsString};

use anyhow::{Context as _, Result};
use futures::AsyncWriteExt as _;
use futures::io::BufWriter;
use uuid::Uuid;

use super::{GitBinary, GitBinaryCommandError};
use util::ResultExt as _;
use util::command::Stdio;

/// Lists untracked files that should be included in a checkpoint, skipping
/// commonly ignored file types and files over 2MB.
pub(crate) async fn untracked_files_for_checkpoint(git: &GitBinary) -> Result<Vec<String>> {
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

    smol::fs::write(&excludes_file_path, include_str!("../checkpoint.gitignore")).await?;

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

pub(crate) async fn add_files_to_index(git: &GitBinary, files: &[String]) -> Result<()> {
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
