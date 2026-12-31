//! The diff between two checkpoints, for a repository of a project.

use anyhow::Result;
use futures::channel::oneshot;
use git::Oid;
use git::repository::{CheckpointFile, GitRepositoryCheckpoint, RepoPath};
use gpui::{AsyncApp, Entity};
use rpc::proto;
use util::ResultExt as _;
use util::rel_path::RelPath;

use super::{
    GitStore, LocalRepositoryState, RemoteRepositoryState, Repository, RepositoryId,
    RepositoryState, TypedEnvelope,
};

impl GitStore {
    pub(super) async fn handle_checkpoint_diff(
        this: Entity<Self>,
        envelope: TypedEnvelope<proto::GitCheckpointDiff>,
        mut cx: AsyncApp,
    ) -> Result<proto::GitCheckpointDiffResponse> {
        let repository_id = RepositoryId::from_proto(envelope.payload.repository_id);
        let repository_handle = Self::repository_for_request(&this, repository_id, &mut cx)?;
        let base = GitRepositoryCheckpoint {
            commit_sha: Oid::from_bytes(&envelope.payload.base_commit_sha)?,
        };
        let target = GitRepositoryCheckpoint {
            commit_sha: Oid::from_bytes(&envelope.payload.target_commit_sha)?,
        };
        let files = repository_handle
            .update(&mut cx, |repository, _| {
                repository.checkpoint_diff(base, target)
            })
            .await??;
        Ok(proto::GitCheckpointDiffResponse {
            files: files
                .into_iter()
                .map(|file| proto::CheckpointFileDiff {
                    path: file.path.as_ref().as_unix_str().to_owned(),
                    renamed_from: file
                        .renamed_from
                        .map(|path| path.as_ref().as_unix_str().to_owned()),
                    old_content: file.old_content,
                    new_content: file.new_content,
                    is_binary: file.is_binary,
                    is_truncated: file.is_truncated,
                    mode_changed: file.mode_changed,
                })
                .collect(),
        })
    }
}

impl Repository {
    pub fn checkpoint_diff(
        &mut self,
        base_checkpoint: GitRepositoryCheckpoint,
        target_checkpoint: GitRepositoryCheckpoint,
    ) -> oneshot::Receiver<Result<Vec<CheckpointFile>>> {
        let id = self.id;
        self.send_job("checkpoint_diff", None, move |repo, _cx| async move {
            match repo {
                RepositoryState::Local(LocalRepositoryState { backend, .. }) => {
                    backend
                        .checkpoint_diff(base_checkpoint, target_checkpoint)
                        .await
                }
                RepositoryState::Remote(RemoteRepositoryState { project_id, client }) => {
                    let response = client
                        .request(proto::GitCheckpointDiff {
                            project_id: project_id.0,
                            repository_id: id.to_proto(),
                            base_commit_sha: base_checkpoint.commit_sha.as_bytes().to_vec(),
                            target_commit_sha: target_checkpoint.commit_sha.as_bytes().to_vec(),
                        })
                        .await?;
                    let repo_path = |path: &str| {
                        RelPath::from_unix_str(path)
                            .log_err()
                            .map(RepoPath::from_rel_path)
                    };
                    Ok(response
                        .files
                        .into_iter()
                        .filter_map(|file| {
                            Some(CheckpointFile {
                                path: repo_path(&file.path)?,
                                renamed_from: file.renamed_from.as_deref().and_then(repo_path),
                                old_content: file.old_content,
                                new_content: file.new_content,
                                is_binary: file.is_binary,
                                is_truncated: file.is_truncated,
                                mode_changed: file.mode_changed,
                            })
                        })
                        .collect())
                }
            }
        })
    }
}
