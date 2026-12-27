use super::*;

pub(super) async fn merge_in_worktree(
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
    // `mergeOptions --no-commit` stops before the commit and still exits with 0. A fast-forward
    // leaves no `MERGE_HEAD` behind.
    let left_open = could_have_started && git_dir.join(MERGE_HEAD_FILE).exists();
    if output.status.success() && !left_open {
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
    let mut error = git_failure_from_output(&output);
    if let Some(GitFailure {
        kind: GitFailureKind::LocalChangesWouldBeOverwritten { files },
        ..
    }) = error.downcast_mut::<GitFailure>()
        && files.is_empty()
    {
        *files = staged_files(&git, &env).await?;
    }
    Err(error)
}

/// Git refuses a merge because of any staged file, but puts all their names on one line, where a
/// name with a space can't be told from two names.
async fn staged_files(git: &GitBinary, env: &HashMap<String, String>) -> Result<Vec<String>> {
    let output = ensure_git_success(
        git.build_stable_command_with_env(
            &[
                "diff",
                "--cached",
                "--name-only",
                "--no-renames",
                "-z",
                "HEAD",
            ],
            env,
        )
        .output()
        .await?,
    )?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .split_terminator('\0')
        .map(str::to_owned)
        .collect())
}
