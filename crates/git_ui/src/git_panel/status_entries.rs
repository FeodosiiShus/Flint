//! The status entries the panel lists for its active repository.

use super::*;

impl GitPanel {
    pub(crate) fn update_status_entries(&mut self, cx: &mut Context<Self>) {
        self.active_repository = self
            .detached_repository
            .clone()
            .or_else(|| self.project.read(cx).active_repository(cx));
        self.abandon_stale_amend(cx);
        self.status_entries.clear();
        self.single_staged_entry = None;
        self.single_tracked_entry = None;
        self.changes_count = 0;
        self.conflicted_staged_count = 0;
        self.new_staged_count = 0;
        self.tracked_count = 0;
        self.tracked_staged_count = 0;

        let Some(repo) = self.active_repository.as_ref() else {
            cx.notify();
            return;
        };
        let repo = repo.read(cx);

        let mut has_conflicts = false;
        let mut staged_count = 0;
        let mut last_staged_index = None;
        let mut tracked_change_count = 0;
        let mut last_tracked_index = None;
        for status_entry in repo.cached_status() {
            if let Some(pending) = repo.pending_ops_for_path(&status_entry.repo_path)
                && pending
                    .ops
                    .iter()
                    .any(|op| op.git_status == pending_op::GitStatus::Reverted && op.finished())
            {
                continue;
            }
            self.changes_count += 1;

            let is_conflict = repo.had_conflict_on_last_merge_head_change(&status_entry.repo_path);
            let staging = status_entry.status.staging();
            has_conflicts |= is_conflict;
            if !is_conflict && !status_entry.status.is_created() {
                tracked_change_count += 1;
                last_tracked_index = Some(self.status_entries.len());
            }
            if staging.has_staged() {
                staged_count += 1;
                last_staged_index = Some(self.status_entries.len());
            }
            self.status_entries.push(GitStatusEntry {
                repo_path: status_entry.repo_path,
                status: status_entry.status,
                staging,
            });
        }

        if !has_conflicts {
            if staged_count == 1
                && let Some(entry) =
                    last_staged_index.and_then(|index| self.status_entries.get(index))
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

        if tracked_change_count == 1 {
            self.single_tracked_entry = last_tracked_index
                .and_then(|index| self.status_entries.get(index))
                .cloned();
        }

        self.update_counts(repo);
        self.status_read = true;
        cx.notify();
    }
}
