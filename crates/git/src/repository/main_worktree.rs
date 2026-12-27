use super::*;

/// The worktrees in the output of `git worktree list`, with the main one by its folder.
///
/// Git names the main worktree after the Git directory: the folder that holds it when it is a
/// real `.git`, otherwise the Git directory itself, as in a submodule or behind a `.git` symlink.
pub(super) async fn worktrees_with_main(
    output: &[u8],
    git: &GitBinary,
    git_dir: &Path,
    common_dir: &Path,
    working_directory: Option<PathBuf>,
) -> Vec<Worktree> {
    let real_common_dir = canonical_or_original(common_dir.to_path_buf());
    if let Some(main_directory) = original_repo_path_from_common_dir(common_dir) {
        let main_directory = canonical_or_original(main_directory);
        if main_directory.join(".git") == real_common_dir {
            return parse_worktrees(output, Some(&main_directory));
        }
    }

    let mut worktrees = parse_worktrees(output, None);
    let main_directory = if git_dir == common_dir {
        working_directory
    } else {
        configured_work_tree(git, common_dir).await
    };
    if let Some(main_directory) = main_directory {
        let listed_path =
            original_repo_path_from_common_dir(&real_common_dir).unwrap_or(real_common_dir);
        if let Some(main_worktree) = worktrees
            .iter_mut()
            .find(|worktree| worktree.path == listed_path)
        {
            main_worktree.path = canonical_or_original(main_directory);
            main_worktree.is_main = true;
        }
    }
    worktrees
}

fn canonical_or_original(path: PathBuf) -> PathBuf {
    std::fs::canonicalize(&path).unwrap_or(path)
}

async fn configured_work_tree(git: &GitBinary, common_dir: &Path) -> Option<PathBuf> {
    let config_path = common_dir.join("config");
    let work_tree = git
        .run(&[
            OsStr::new("config"),
            OsStr::new("--file"),
            config_path.as_os_str(),
            OsStr::new("core.worktree"),
        ])
        .await
        .ok()?;
    Some(common_dir.join(work_tree))
}

#[cfg(test)]
mod tests;
