//! Reset over the wire.
//!
//! A reset that the user confirmed for a branch has a message of its own: a server that
//! doesn't know it refuses the request, instead of ignoring the branch and resetting
//! whatever is checked out.

use anyhow::{Result, anyhow};
use client::ProjectId;
use git::repository::ResetMode;
use gpui::{AsyncApp, Entity};
use rpc::{
    AnyProtoClient, TypedEnvelope,
    proto::{self, git_reset},
};

use super::{GitStore, RepositoryId};

const UNHANDLED_CONFIRMED_RESET: &str = "message GitResetConfirmed was not handled";

pub(super) fn ensure_head_is_still_confirmed(
    confirmed: Option<&str>,
    current: Option<&str>,
) -> Result<()> {
    anyhow::ensure!(
        current == confirmed,
        "Nothing was reset: HEAD moved from {} to {} after you confirmed the reset.",
        confirmed.unwrap_or("a detached HEAD"),
        current.unwrap_or("a detached HEAD"),
    );
    Ok(())
}

/// `confirmed_head` is `None` for a reset that nobody confirmed for a branch, and
/// `Some(None)` for one confirmed on a detached HEAD.
pub(super) async fn send_remote_reset(
    client: AnyProtoClient,
    project_id: ProjectId,
    repository_id: RepositoryId,
    commit: String,
    reset_mode: ResetMode,
    confirmed_head: Option<Option<String>>,
) -> Result<()> {
    let mode = match reset_mode {
        ResetMode::Soft => git_reset::ResetMode::Soft,
        ResetMode::Mixed => git_reset::ResetMode::Mixed,
        ResetMode::Hard => git_reset::ResetMode::Hard,
        ResetMode::Keep => git_reset::ResetMode::Keep,
    }
    .into();
    let response = match confirmed_head {
        Some(confirmed_branch) => {
            client
                .request(proto::GitResetConfirmed {
                    project_id: project_id.0,
                    repository_id: repository_id.to_proto(),
                    commit,
                    mode,
                    confirmed_branch,
                })
                .await
        }
        None => {
            client
                .request(proto::GitReset {
                    project_id: project_id.0,
                    repository_id: repository_id.to_proto(),
                    commit,
                    mode,
                })
                .await
        }
    };
    response.map_err(readable_error)?;
    Ok(())
}

/// Drops the "RPC request ... failed" framing, so that the user reads what the server said.
fn readable_error(error: anyhow::Error) -> anyhow::Error {
    match error.downcast_ref::<proto::RpcError>() {
        Some(rpc_error) if rpc_error.raw_message() == UNHANDLED_CONFIRMED_RESET => anyhow!(
            "Nothing was reset: the server is too old to check which branch you confirmed. \
             Update the server and try again."
        ),
        Some(rpc_error) => anyhow!("{}", rpc_error.raw_message()),
        None => error,
    }
}

fn reset_mode(mode: git_reset::ResetMode) -> ResetMode {
    match mode {
        git_reset::ResetMode::Soft => ResetMode::Soft,
        git_reset::ResetMode::Mixed => ResetMode::Mixed,
        git_reset::ResetMode::Hard => ResetMode::Hard,
        git_reset::ResetMode::Keep => ResetMode::Keep,
    }
}

impl GitStore {
    /// The message without a confirmed branch. Older clients send it for every reset, so
    /// only the soft one, which Undo Commit needs and which keeps all files, is accepted.
    pub(super) async fn handle_reset(
        this: Entity<Self>,
        envelope: TypedEnvelope<proto::GitReset>,
        mut cx: AsyncApp,
    ) -> Result<proto::Ack> {
        let mode = reset_mode(envelope.payload.mode());
        match mode {
            ResetMode::Soft => {}
            ResetMode::Mixed | ResetMode::Hard | ResetMode::Keep => anyhow::bail!(
                "Nothing was reset: your app did not say which branch you confirmed. \
                 Update it and try again."
            ),
        }
        let repository_id = RepositoryId::from_proto(envelope.payload.repository_id);
        let repository = Self::repository_for_request(&this, repository_id, &mut cx)?;
        repository
            .update(&mut cx, |repository, cx| {
                repository.reset(envelope.payload.commit, mode, cx)
            })
            .await??;
        Ok(proto::Ack {})
    }

    pub(super) async fn handle_reset_confirmed(
        this: Entity<Self>,
        envelope: TypedEnvelope<proto::GitResetConfirmed>,
        mut cx: AsyncApp,
    ) -> Result<proto::Ack> {
        let mode = reset_mode(envelope.payload.mode());
        let repository_id = RepositoryId::from_proto(envelope.payload.repository_id);
        let repository = Self::repository_for_request(&this, repository_id, &mut cx)?;
        repository
            .update(&mut cx, |repository, cx| {
                repository.reset_confirmed_head(
                    envelope.payload.commit,
                    mode,
                    envelope.payload.confirmed_branch,
                    cx,
                )
            })
            .await??;
        Ok(proto::Ack {})
    }
}
