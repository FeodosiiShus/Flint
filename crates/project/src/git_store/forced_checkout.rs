//! "Force Checkout" for local repositories. Remote projects do not offer it, so there is no
//! message for it.

use anyhow::{Context as _, Result, anyhow};
use futures::channel::oneshot;
use git::repository::{DiscardedChanges, ForcedCheckout, RepoPath};

use super::{LocalRepositoryState, Repository, RepositoryState};

const UNSUPPORTED: &str = "Force Checkout is not supported for this repository";

impl Repository {
    pub fn can_discard_for_checkout(
        &mut self,
        files: Vec<RepoPath>,
    ) -> oneshot::Receiver<Result<bool>> {
        self.send_job(
            "can_discard_for_checkout",
            None,
            move |state, _| async move {
                match state {
                    RepositoryState::Local(LocalRepositoryState { backend, .. }) => {
                        match backend.forced_checkout() {
                            Some(forced) => forced.can_discard(files).await,
                            None => Ok(false),
                        }
                    }
                    RepositoryState::Remote(_) => Ok(false),
                }
            },
        )
    }

    pub fn discard_for_checkout(
        &mut self,
        files: Vec<RepoPath>,
    ) -> oneshot::Receiver<Result<DiscardedChanges>> {
        self.send_forced_checkout_step("discard_for_checkout", move |forced, env| {
            forced.discard(files, env)
        })
    }

    pub fn restore_after_checkout(
        &mut self,
        discarded: DiscardedChanges,
    ) -> oneshot::Receiver<Result<()>> {
        self.send_forced_checkout_step("restore_after_checkout", move |forced, env| {
            forced.restore(discarded, env)
        })
    }

    pub fn forget_discarded(
        &mut self,
        discarded: DiscardedChanges,
    ) -> oneshot::Receiver<Result<()>> {
        self.send_forced_checkout_step("forget_discarded", move |forced, env| {
            forced.forget(discarded, env)
        })
    }

    fn send_forced_checkout_step<T: Send + 'static>(
        &mut self,
        description: &'static str,
        step: impl for<'a> FnOnce(
            &'a dyn ForcedCheckout,
            std::sync::Arc<collections::HashMap<String, String>>,
        ) -> futures::future::BoxFuture<'a, Result<T>>
        + 'static,
    ) -> oneshot::Receiver<Result<T>> {
        self.send_git_operation(description, None, move |state, _| async move {
            match state {
                RepositoryState::Local(LocalRepositoryState {
                    backend,
                    environment,
                    ..
                }) => {
                    let forced = backend.forced_checkout().context(UNSUPPORTED)?;
                    step(forced, environment).await
                }
                RepositoryState::Remote(_) => Err(anyhow!(UNSUPPORTED)),
            }
        })
    }
}
