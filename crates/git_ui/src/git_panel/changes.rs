use super::*;

/// The entries of the active repository, with the counts the panel derives from them
/// and the single entries a suggested commit message can name.
pub(crate) struct ChangesList {
    entries: Vec<GitStatusEntry>,
    single_staged_entry: Option<GitStatusEntry>,
    single_tracked_entry: Option<GitStatusEntry>,
    conflicted_staged_count: usize,
    new_staged_count: usize,
    tracked_count: usize,
    tracked_staged_count: usize,
    changes_count: usize,
    update_task: Task<()>,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct GitStatusEntry {
    pub(crate) repo_path: RepoPath,
    pub(crate) status: FileStatus,
    pub(crate) staging: StageStatus,
}

impl GitStatusEntry {
    pub(crate) fn stage_status(&self, repo: &Repository) -> StageStatus {
        pending_stage_status(&self.repo_path, repo)
            .or_else(|| {
                repo.status_for_path(&self.repo_path)
                    .map(|status| status.status.staging())
            })
            .unwrap_or(self.staging)
    }
}

pub(crate) fn pending_stage_status(path: &RepoPath, repo: &Repository) -> Option<StageStatus> {
    repo.pending_ops_for_path(path).and_then(|ops| {
        if ops.last_op_errored() {
            return None;
        }
        if ops.staging() || ops.staged() {
            Some(StageStatus::Staged)
        } else {
            Some(StageStatus::Unstaged)
        }
    })
}

fn was_reverted(repo: &Repository, repo_path: &RepoPath) -> bool {
    repo.pending_ops_for_path(repo_path).is_some_and(|pending| {
        pending
            .ops
            .iter()
            .any(|op| op.git_status == pending_op::GitStatus::Reverted && op.finished())
    })
}

pub(crate) fn repository_can_stage_all(repository: &Repository) -> bool {
    repository
        .cached_status()
        .any(|entry| entry.status.staging().has_unstaged())
}

pub(crate) fn repository_can_unstage_all(repository: &Repository) -> bool {
    repository.cached_status().any(|entry| {
        pending_stage_status(&entry.repo_path, repository)
            .unwrap_or_else(|| entry.status.staging())
            .has_staged()
    })
}

struct SingleStagedScan {
    has_conflicts: bool,
    staged_count: usize,
    last_staged_index: Option<usize>,
}

impl ChangesList {
    pub(crate) fn new() -> Self {
        Self {
            entries: Vec::new(),
            single_staged_entry: None,
            single_tracked_entry: None,
            conflicted_staged_count: 0,
            new_staged_count: 0,
            tracked_count: 0,
            tracked_staged_count: 0,
            changes_count: 0,
            update_task: Task::ready(()),
        }
    }

    pub(crate) fn entries(&self) -> &[GitStatusEntry] {
        &self.entries
    }

    pub(crate) fn changes_count(&self) -> usize {
        self.changes_count
    }

    pub(crate) fn total_staged_count(&self) -> usize {
        self.tracked_staged_count + self.new_staged_count + self.conflicted_staged_count
    }

    pub(crate) fn has_staged_changes(&self) -> bool {
        self.tracked_staged_count > 0
            || self.new_staged_count > 0
            || self.conflicted_staged_count > 0
    }

    pub(crate) fn has_tracked_changes(&self) -> bool {
        self.tracked_count > 0
    }

    pub(crate) fn has_unstaged_conflicts(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.status.is_conflicted() && entry.staging.has_unstaged())
    }

    pub(crate) fn single_staged_entry(&self) -> Option<&GitStatusEntry> {
        self.single_staged_entry.as_ref()
    }

    pub(crate) fn single_tracked_entry(&self) -> Option<&GitStatusEntry> {
        self.single_tracked_entry.as_ref()
    }

    pub(crate) fn take_update_task(&mut self) -> Task<()> {
        std::mem::replace(&mut self.update_task, Task::ready(()))
    }

    pub(crate) fn set_update_task(&mut self, task: Task<()>) {
        self.update_task = task;
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.single_staged_entry = None;
        self.single_tracked_entry = None;
        self.conflicted_staged_count = 0;
        self.new_staged_count = 0;
        self.tracked_count = 0;
        self.tracked_staged_count = 0;
        self.changes_count = 0;
    }

    pub(crate) fn rebuild(&mut self, repo: &Repository) {
        self.clear();

        let mut has_conflicts = false;
        let mut staged_count = 0;
        let mut last_staged_index = None;
        let mut tracked_change_count = 0;
        let mut last_tracked_index = None;
        for status_entry in repo.cached_status() {
            if was_reverted(repo, &status_entry.repo_path) {
                continue;
            }
            self.changes_count += 1;

            let is_conflict = repo.had_conflict_on_last_merge_head_change(&status_entry.repo_path);
            let staging = status_entry.status.staging();
            has_conflicts |= is_conflict;
            if !is_conflict && !status_entry.status.is_created() {
                tracked_change_count += 1;
                last_tracked_index = Some(self.entries.len());
            }
            if staging.has_staged() {
                staged_count += 1;
                last_staged_index = Some(self.entries.len());
            }
            self.entries.push(GitStatusEntry {
                repo_path: status_entry.repo_path,
                status: status_entry.status,
                staging,
            });
        }

        let scan = SingleStagedScan {
            has_conflicts,
            staged_count,
            last_staged_index,
        };
        self.pick_single_staged_entry(repo, scan);

        if tracked_change_count == 1 {
            self.single_tracked_entry = last_tracked_index
                .and_then(|index| self.entries.get(index))
                .cloned();
        }

        self.update_counts(repo);
    }

    fn pick_single_staged_entry(&mut self, repo: &Repository, scan: SingleStagedScan) {
        if scan.has_conflicts {
            return;
        }
        if scan.staged_count == 1
            && let Some(entry) = scan
                .last_staged_index
                .and_then(|index| self.entries.get(index))
        {
            if repo
                .pending_ops_for_path(&entry.repo_path)
                .is_none_or(|ops| ops.staged())
            {
                self.single_staged_entry = Some(entry.clone());
            }
        } else if repo.pending_ops_summary().item_summary.staging_count == 1
            && let Some(ops) = repo.pending_ops().find(|ops| ops.staging())
        {
            self.single_staged_entry =
                repo.status_for_path(&ops.repo_path)
                    .map(|status| GitStatusEntry {
                        repo_path: ops.repo_path.clone(),
                        status: status.status,
                        staging: StageStatus::Staged,
                    });
        }
    }

    pub(crate) fn update_counts(&mut self, repo: &Repository) {
        self.conflicted_staged_count = 0;
        self.new_staged_count = 0;
        self.tracked_count = 0;
        self.tracked_staged_count = 0;

        for status_entry in &self.entries {
            let has_staged = status_entry.stage_status(repo).has_staged();
            if repo.had_conflict_on_last_merge_head_change(&status_entry.repo_path) {
                if has_staged {
                    self.conflicted_staged_count += 1;
                }
            } else if status_entry.status.is_created() {
                if has_staged {
                    self.new_staged_count += 1;
                }
            } else {
                self.tracked_count += 1;
                if has_staged {
                    self.tracked_staged_count += 1;
                }
            }
        }
    }
}
