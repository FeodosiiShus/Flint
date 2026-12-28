use super::*;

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
        self.folders_of_worktree(|path| is_ignored(&ignores, path).then_some(path))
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
