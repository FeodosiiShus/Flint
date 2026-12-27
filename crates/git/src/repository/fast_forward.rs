use super::*;

pub(super) struct Branch {
    pub remote: String,
    pub remote_branch: String,
    pub local_branch: String,
}

/// Git refuses to fetch into a branch that a worktree has checked out, so such a branch is
/// fetched and merged in that worktree.
pub(super) async fn fast_forward(
    git: Result<GitBinary>,
    branch: Branch,
    ask_pass: AskPassDelegate,
    env: Arc<HashMap<String, String>>,
    executor: BackgroundExecutor,
) -> Result<RemoteCommandOutput> {
    let mut git = git?;
    let Branch {
        remote,
        remote_branch,
        local_branch,
    } = branch;
    let holder = git
        .run(&[
            "for-each-ref",
            "--format=%(worktreepath)",
            &format!("refs/heads/{local_branch}"),
        ])
        .await?;
    let holder = holder.trim();
    let refspec = if holder.is_empty() {
        format!("refs/heads/{remote_branch}:refs/heads/{local_branch}")
    } else {
        git.set_working_directory(PathBuf::from(holder));
        format!("refs/heads/{remote_branch}")
    };
    let args = ["fetch".to_string(), remote, refspec];
    let fetched = run_network_git(&git, &args, &env, ask_pass, executor)
        .await
        .map_err(into_git_failure)?;
    if !holder.is_empty() {
        let output = git
            .build_stable_command_with_env(
                &["merge", "--ff-only", KEEP_IGNORED_FILES, "FETCH_HEAD"],
                &env,
            )
            .output()
            .await?;
        if !output.status.success() {
            return Err(git_failure_from_output(&output));
        }
    }
    Ok(fetched)
}
