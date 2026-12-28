use super::*;

pub(super) fn branch_of_linked_worktree(name: Option<String>, listed: &[Branch]) -> Option<Branch> {
    if listed.iter().any(|branch| branch.is_head) {
        return None;
    }
    Some(Branch {
        slashed_remote: None,
        is_head: true,
        ref_name: format!("refs/heads/{}", name?).into(),
        most_recent_commit: None,
        upstream: None,
    })
}

impl FakeGitRepository {
    pub(super) fn fake_untracked_repositories(&self, path_prefixes: &[RepoPath]) -> Vec<RepoPath> {
        self.folders_of_worktree(|path| {
            (path.file_name() == Some(std::ffi::OsStr::new(".git")))
                .then(|| path.parent())
                .flatten()
        })
        .into_iter()
        .filter(|path| path_prefixes.iter().any(|prefix| path.starts_with(prefix)))
        .collect()
    }

    pub(super) fn fake_ignored_folders(&self) -> Vec<RepoPath> {
        let Some(workdir_path) = self.dot_git_path.parent() else {
            return Vec::new();
        };
        let ignores = gitignores(&self.fs, workdir_path);
        self.folders_of_worktree(|path| {
            (path.starts_with(workdir_path) && is_ignored(&ignores, path)).then_some(path)
        })
    }

    pub(super) fn checked_out_in_linked_worktree(&self) -> Option<String> {
        if self.repository_dir_path == self.common_dir_path {
            return None;
        }
        let head = self
            .fs
            .read_file_sync(self.repository_dir_path.join("HEAD"))
            .ok()?;
        let head = String::from_utf8(head).ok()?;
        Some(head.trim().strip_prefix("ref: refs/heads/")?.to_string())
    }

    fn folders_of_worktree(&self, folder: impl Fn(&Path) -> Option<&Path>) -> Vec<RepoPath> {
        let Some(workdir_path) = self.dot_git_path.parent() else {
            return Vec::new();
        };
        self.fs
            .directories(true)
            .iter()
            .filter_map(|path| folder(path)?.strip_prefix(workdir_path).ok())
            .filter_map(|path| RelPath::new(path, PathStyle::local()).ok())
            .map(|path| RepoPath::from_rel_path(&path))
            .filter(|path| !path.is_empty())
            .collect()
    }
}
