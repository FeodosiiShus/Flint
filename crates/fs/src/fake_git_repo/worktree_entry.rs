use super::*;

impl FakeGitRepository {
    /// The `.git/worktrees/<name>` folder of the worktree at `path`, which `git worktree remove`
    /// deletes. Like git, refuses a locked worktree, also with `--force`.
    pub(super) async fn unlocked_worktree_entry_dir(&self, path: &Path) -> Result<PathBuf> {
        // Read the worktree's .git file to find its entry directory. If the working tree is
        // already gone (e.g. the caller deleted it before asking git to clean up), fall back to
        // scanning `.git/worktrees/*/gitdir` for a matching path, mirroring real git's behavior
        // with `--force`.
        let entry_dir = if let Ok(content) = self.fs.load(&path.join(".git")).await {
            let gitdir = content
                .strip_prefix("gitdir:")
                .context("invalid .git file in worktree")?
                .trim();
            PathBuf::from(gitdir)
        } else {
            self.find_worktree_entry_dir_by_path(path)
                .await
                .with_context(|| format!("no worktree found at path: {}", path.display()))?
        };
        if let Ok(reason) = self.fs.load(&entry_dir.join("locked")).await {
            bail!(
                "fatal: cannot remove a locked working tree, lock reason: {}\n\
                 use 'remove -f -f' to override or unlock first",
                reason.trim()
            );
        }
        Ok(entry_dir)
    }
}
