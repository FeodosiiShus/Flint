use super::*;

/// The jobs that write files of the worktree because the user asked Flint to.
const WRITES_FILES: &[&str] = &[
    "abort_operation",
    "accept_conflict_side",
    "change_branch",
    "checkout_conflict_side",
    "checkout_branch_in_worktree",
    "checkout_detached",
    "checkout_files",
    "checkout_force",
    "checkout_ignoring_other_worktrees",
    "cherry_pick",
    "continue_cherry_pick",
    "create_branch",
    "create_branch_at",
    "discard_for_checkout",
    "fast_forward_branch",
    "merge",
    "merge_abort",
    "pull",
    "rebase",
    "reset",
    "reset_and_checkout_ignoring_other_worktrees",
    "reset_hard",
    "restore_archive_checkpoint",
    "restore_after_checkout",
    "restore_checkpoint",
    "revert_commits",
    "skip_commit",
    "stash_all_except_untracked",
    "stash_apply",
    "stash_entries",
    "stash_pop",
    "stash_staged",
];

impl Repository {
    pub(super) fn forget_removed_after(&self, job: &str, cx: &mut Context<Self>) {
        if !WRITES_FILES.contains(&job) {
            return;
        }
        let Some(history) = language::edit_history(cx) else {
            return;
        };
        let folder = self.work_directory_abs_path.clone();
        cx.background_spawn(async move {
            language::forget_removed_versions(&history, &folder).log_err();
        })
        .detach();
    }

    /// What such a job takes out of a file is not lost by surprise, so nothing is offered back.
    pub(super) fn forget_recent_edits_before(&self, job: &str, cx: &mut Context<Self>) {
        if !WRITES_FILES.contains(&job) {
            return;
        }
        let Some(git_store) = self.git_store() else {
            return;
        };
        let buffers = git_store.read(cx).buffer_store.read(cx).buffers();
        for buffer in buffers.collect::<Vec<_>>() {
            buffer.update(cx, |buffer, _| buffer.forget_recent_edits());
        }
    }
}
