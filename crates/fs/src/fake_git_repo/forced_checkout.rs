use std::sync::Arc;

use anyhow::Result;
use collections::HashMap;
use futures::FutureExt as _;
use futures::future::BoxFuture;
use git::repository::{DiscardedChanges, ForcedCheckout, GitFailureKind, RepoPath};

use super::FakeGitRepository;

/// The fake has no local changes to save: discarding them lifts the simulated refusal to
/// overwrite them.
impl ForcedCheckout for FakeGitRepository {
    fn can_discard(&self, _files: Vec<RepoPath>) -> BoxFuture<'_, Result<bool>> {
        async { Ok(true) }.boxed()
    }

    fn discard(
        &self,
        _files: Vec<RepoPath>,
        _env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<DiscardedChanges>> {
        self.with_state_async(true, |state| {
            state.simulated_failures.retain(|_, failure| {
                !matches!(
                    failure.kind,
                    GitFailureKind::LocalChangesWouldBeOverwritten { .. }
                )
            });
            Ok(DiscardedChanges::default())
        })
    }

    fn restore(
        &self,
        _discarded: DiscardedChanges,
        _env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<bool>> {
        async { Ok(true) }.boxed()
    }

    fn forget(
        &self,
        _discarded: DiscardedChanges,
        _env: Arc<HashMap<String, String>>,
    ) -> BoxFuture<'_, Result<()>> {
        async { Ok(()) }.boxed()
    }
}
