use super::{GitBinary, git_failure_from_output};
use anyhow::Result;
use collections::HashMap;

/// Whether the index holds anything to commit. A commit of tracked changes asks git, because
/// the caller's status can be older than the index, and `git commit --all` would then add the
/// unstaged rest of a partially staged file.
pub(super) async fn exist(git: &GitBinary, env: &HashMap<String, String>) -> Result<bool> {
    let output = git
        .build_stable_command_with_env(
            &[
                "diff",
                "--cached",
                "--quiet",
                "--ignore-submodules=none",
                "--ita-invisible-in-index",
            ],
            env,
        )
        .output()
        .await?;
    match output.status.code() {
        Some(0) => Ok(false),
        Some(1) => Ok(true),
        _ => Err(git_failure_from_output(&output)),
    }
}
