use super::*;

pub(super) async fn untracked_folders(
    git: &GitBinary,
    options: &[&str],
    path_prefixes: &[RepoPath],
) -> Result<Vec<RepoPath>> {
    let mut args = ["ls-files", "--others", "--exclude-standard", "-z"]
        .iter()
        .chain(options)
        .chain(&["--"])
        .map(OsString::from)
        .collect::<Vec<_>>();
    args.extend(git_pathspecs(path_prefixes));
    let output = git
        .build_command(&args)
        .env(LITERAL_PATHSPECS_ENV, "1")
        .output()
        .await?;
    anyhow::ensure!(
        output.status.success(),
        "git ls-files failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout)
        .split('\0')
        .filter_map(|entry| entry.strip_suffix('/'))
        .filter_map(|path| RelPath::from_unix_str(path).log_err())
        .map(RepoPath::from_rel_path)
        .collect())
}
