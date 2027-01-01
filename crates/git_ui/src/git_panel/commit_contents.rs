use super::*;
use crate::git_panel::CommitLauncher;
use git::status::{StatusCode, TrackedStatus};

/// What will be committed, listed in the commit dialog.
pub(crate) struct CommitContentsList;

pub(crate) struct CommitFile {
    pub(crate) status: git::status::FileStatus,
    pub(crate) path: gpui::SharedString,
}

pub(crate) struct StatusFiles<'a> {
    pub files: &'a mut Vec<CommitFile>,
    pub untracked_excluded: &'a mut usize,
}

pub(crate) struct CommitContents {
    pub files: Vec<CommitFile>,
    pub untracked_excluded: usize,
    pub staged_only: bool,
}

pub(crate) struct StatusFilesRequest<'a> {
    pub panel: &'a GitPanel,
    pub repository: &'a project::git_store::Repository,
    pub use_staged_only: bool,
    pub out: &'a mut StatusFiles<'a>,
}

pub(crate) struct EditedFilesRequest<'a> {
    pub panel: &'a GitPanel,
    pub repository_entity: &'a Entity<project::git_store::Repository>,
    pub repository: &'a project::git_store::Repository,
    pub files: &'a mut Vec<CommitFile>,
}

impl CommitContentsList {
    pub(crate) fn commit_contents(
        &self,
        panel: &GitPanel,
        staged_only: bool,
        cx: &App,
    ) -> CommitContents {
        let use_staged_only = staged_only || panel.changes.has_staged_changes();
        let Some(repository_entity) = panel.active_repository.as_ref() else {
            return CommitContents {
                files: Vec::new(),
                untracked_excluded: 0,
                staged_only: use_staged_only,
            };
        };
        let repository = repository_entity.read(cx);
        let mut files = Vec::new();
        let mut untracked_excluded = 0usize;
        self.add_status_files(StatusFilesRequest {
            panel,
            repository,
            use_staged_only,
            out: &mut StatusFiles {
                files: &mut files,
                untracked_excluded: &mut untracked_excluded,
            },
        });
        if !use_staged_only {
            self.add_edited_files(
                EditedFilesRequest {
                    panel,
                    repository_entity,
                    repository,
                    files: &mut files,
                },
                cx,
            );
        }
        CommitContents {
            files,
            untracked_excluded,
            staged_only: use_staged_only,
        }
    }

    pub(crate) fn add_status_files(&self, request: StatusFilesRequest<'_>) {
        let StatusFilesRequest {
            panel,
            repository,
            use_staged_only,
            out,
        } = request;
        for entry in panel.changes.entries() {
            let stage_status = entry.stage_status(repository);
            let conflicted = entry.status.is_conflicted()
                || repository.had_conflict_on_last_merge_head_change(&entry.repo_path);
            let included = if use_staged_only {
                stage_status.has_staged()
            } else {
                !entry.status.is_created() && !conflicted
            };
            if included {
                out.files.push(CommitFile {
                    // The entry may be stale; the repository's own status is the fresher one
                    // that inclusion above already relied on.
                    status: repository
                        .status_for_path(&entry.repo_path)
                        .map(|status| status.status)
                        .unwrap_or(entry.status),
                    path: SharedString::from(entry.repo_path.as_unix_str()),
                });
            } else if !conflicted && entry.status.is_created() {
                *out.untracked_excluded += 1;
            }
        }
    }

    pub(crate) fn add_edited_files(&self, request: EditedFilesRequest<'_>, cx: &App) {
        let EditedFilesRequest {
            panel,
            repository_entity,
            repository,
            files,
        } = request;
        for (_, repo_path) in
            CommitLauncher.edited_files_in_repository(panel, repository_entity, cx)
        {
            if self.is_new_entry(panel, &repo_path)
                || self.already_included(panel, &repo_path, repository)
            {
                continue;
            }
            let status = repository
                .status_for_path(&repo_path)
                .map(|status| status.status)
                .unwrap_or(FileStatus::Tracked(TrackedStatus {
                    index_status: StatusCode::Unmodified,
                    worktree_status: StatusCode::Modified,
                }));
            files.push(CommitFile {
                status,
                path: SharedString::from(repo_path.as_unix_str()),
            });
        }
    }

    pub(crate) fn is_new_entry(&self, panel: &GitPanel, repo_path: &RepoPath) -> bool {
        panel.changes.entries().iter().any(|status_entry| {
            &status_entry.repo_path == repo_path && status_entry.status.is_created()
        })
    }

    pub(crate) fn already_included(
        &self,
        panel: &GitPanel,
        repo_path: &RepoPath,
        repository: &project::git_store::Repository,
    ) -> bool {
        panel.changes.entries().iter().any(|entry| {
            &entry.repo_path == repo_path
                && !entry.status.is_created()
                && !(entry.status.is_conflicted()
                    || repository.had_conflict_on_last_merge_head_change(&entry.repo_path))
        })
    }
}
