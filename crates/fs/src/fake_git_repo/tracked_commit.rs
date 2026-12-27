use super::*;

impl FakeGitRepository {
    /// What a commit of tracked changes adds to the index. As Flint's real repository does,
    /// nothing when the index already holds staged changes.
    pub(super) async fn tracked_worktree_contents(
        &self,
    ) -> Result<Vec<(RepoPath, Option<Vec<u8>>)>> {
        let tracked_paths = self
            .with_state_async(false, |state| {
                if state.index_contents != state.head_contents {
                    return Ok(Vec::new());
                }
                Ok(state.index_contents.keys().cloned().collect::<Vec<_>>())
            })
            .await?;
        let working_directory = self.fake_working_directory();
        Ok(join_all(tracked_paths.into_iter().map(|path| {
            let absolute_path = working_directory.join(path.as_std_path());
            async move { (path, self.fs.load_bytes(&absolute_path).await.ok()) }
        }))
        .await)
    }
}
