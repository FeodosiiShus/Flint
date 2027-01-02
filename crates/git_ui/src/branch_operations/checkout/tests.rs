use super::*;

fn failure(kind: GitFailureKind, message: &str) -> anyhow::Error {
    anyhow::Error::new(GitFailure {
        kind,
        message: message.to_string(),
    })
}

fn notice_title(notice: &BranchNotice) -> Option<&str> {
    notice.title.as_deref()
}

fn action_labels(notice: &BranchNotice) -> Vec<&str> {
    notice.actions.iter().map(|action| &*action.label).collect()
}

#[test]
fn completion_notices_use_the_ide_wording() {
    let checked_out = Completion::CheckedOut {
        label: "main".to_string(),
    }
    .notice()
    .expect("notice");
    assert_eq!(&*checked_out.message, "Checked out main");
    assert_eq!(notice_title(&checked_out), None);

    let new_branch = Completion::CheckedOutNewBranch {
        name: "feature".to_string(),
        start: "origin/main".to_string(),
    }
    .notice()
    .expect("notice");
    assert_eq!(
        &*new_branch.message,
        "Checked out new branch feature from origin/main"
    );

    let created = Completion::BranchCreated {
        name: "feature".to_string(),
    }
    .notice()
    .expect("notice");
    assert_eq!(&*created.message, "Branch feature was created");

    let rebased = Completion::RebasedOnto {
        branch: "feature".to_string(),
        base: "main".to_string(),
    }
    .notice()
    .expect("notice");
    assert_eq!(
        &*rebased.message,
        "Checked out feature and rebased it on main"
    );
    assert_eq!(notice_title(&rebased), Some("Rebase successful"));

    assert!(Completion::Silent.notice().is_none());
}

#[test]
fn unhandled_local_changes_failure_falls_back_to_the_generic_checkout_failure_notice() {
    let run = StepRun::switch_branch("feature");
    let error = failure(
        GitFailureKind::LocalChangesWouldBeOverwritten {
            files: vec!["a.rs".to_string()],
        },
        "error: Your local changes would be overwritten",
    );
    let notice = failure_notice(&run, &error, |_, _| {});
    assert_eq!(notice_title(&notice), Some("Could not checkout feature"));
    assert_eq!(
        &*notice.message,
        "error: Your local changes would be overwritten"
    );
}

#[test]
fn unmerged_files_failure_offers_to_resolve_conflicts() {
    let run = StepRun::switch_branch("feature");
    let error = failure(GitFailureKind::UnmergedFiles, "needs merge");
    let notice = failure_notice(&run, &error, |_, _| {});
    assert_eq!(
        notice_title(&notice),
        Some("Cannot checkout because of unmerged files")
    );
    assert!(
        notice
            .message
            .starts_with("You need to resolve all merge conflicts before checkout.")
    );
    assert_eq!(action_labels(&notice), vec!["Resolve conflicts…"]);
}

#[test]
fn untracked_files_failure_lists_the_files_and_names_the_operation() {
    let run = StepRun::rebase("feature", "HEAD", "main", CHECKOUT_AND_REBASE_FAILED);
    let error = failure(
        GitFailureKind::UntrackedFilesWouldBeOverwritten {
            files: vec!["a.rs".to_string(), "b.rs".to_string()],
        },
        "untracked",
    );
    let notice = failure_notice(&run, &error, |_, _| {});
    assert_eq!(
        notice_title(&notice),
        Some("Untracked Files Prevent Rebase")
    );
    assert_eq!(
        &*notice.message,
        "Move or commit them before rebase\na.rs\nb.rs"
    );
    assert!(notice.actions.is_empty());
}

#[test]
fn worktree_failure_names_the_branch_and_the_path() {
    let run = StepRun::switch_branch("feature");
    let error = failure(
        GitFailureKind::BranchCheckedOutInWorktree {
            path: "/work/feature".to_string(),
        },
        "already checked out",
    );
    let notice = failure_notice(&run, &error, |_, _| {});
    assert_eq!(notice_title(&notice), Some("Worktree Conflict"));
    assert_eq!(
        &*notice.message,
        "Branch 'feature' is already checked out in a worktree at:\n/work/feature"
    );
}

#[test]
fn missing_revision_is_reported_under_the_checkout_title() {
    let run = StepRun::detach("deadbeef");
    let error = failure(GitFailureKind::RevisionNotFound, "not a valid object name");
    let notice = failure_notice(&run, &error, |_, _| {});
    assert_eq!(notice_title(&notice), Some("Could not checkout deadbeef"));
    assert_eq!(&*notice.message, "Revision not found");
}

#[test]
fn other_failures_show_the_git_message_even_through_error_context() {
    let run = StepRun::switch_branch("feature");
    let error = failure(GitFailureKind::Other, "  fatal: boom \n").context("while switching");
    let notice = failure_notice(&run, &error, |_, _| {});
    assert_eq!(&*notice.message, "fatal: boom");
    assert_eq!(notice_title(&notice), Some("Could not checkout feature"));
}

#[test]
fn non_git_failures_show_the_whole_error_chain() {
    let run = StepRun::switch_branch("feature");
    let error = anyhow!("disk full").context("could not write");
    let notice = failure_notice(&run, &error, |_, _| {});
    assert_eq!(&*notice.message, "could not write: disk full");
}

#[test]
fn creating_a_branch_with_checkout_reports_a_checked_out_new_branch() {
    let request = CreateBranchRequest {
        name: "feature".to_string(),
        start: "origin/main".to_string(),
        checkout: true,
        overwrite: true,
        peel_start: false,
    };
    let run = StepRun::create_branch(&request);
    assert_eq!(
        run.step,
        CheckoutStep::CreateBranch {
            name: "feature".to_string(),
            start_point: "origin/main".to_string(),
            checkout: true,
            overwrite: true,
            ignore_other_worktrees: false,
        }
    );
    assert_eq!(
        run.completion,
        Completion::CheckedOutNewBranch {
            name: "feature".to_string(),
            start: "origin/main".to_string(),
        }
    );
    assert_eq!(
        run.failure_title, "Could not checkout origin/main",
        "IntelliJ titles a failed remote checkout after the remote branch"
    );
}

#[test]
fn a_new_branch_from_head_reports_a_failed_creation_and_its_progress() {
    let request = CreateBranchRequest {
        name: "feature".to_string(),
        start: HEAD_REFERENCE.to_string(),
        checkout: true,
        overwrite: false,
        peel_start: true,
    };
    assert_eq!(
        StepRun::create_branch(&request).failure_title,
        "Could not create new branch feature"
    );
    assert_eq!(
        request.progress_title(),
        "Checking out new branch feature\u{2026}"
    );
    let from_main = CreateBranchRequest {
        start: "main".to_string(),
        ..request.clone()
    };
    assert_eq!(
        from_main.progress_title(),
        "Checking out feature from main\u{2026}"
    );
    let without_checkout = CreateBranchRequest {
        checkout: false,
        ..request
    };
    assert_eq!(
        without_checkout.progress_title(),
        "Creating branch feature\u{2026}"
    );
}

#[test]
fn a_failed_stash_is_titled_like_intellij_save_notification() {
    assert_eq!(
        stash_failure_title(SmartOperation::Checkout),
        "Could not save uncommitted changes on Checkout"
    );
    assert_eq!(
        stash_failure_title(SmartOperation::Rebase),
        "Could not save uncommitted changes on Rebase"
    );
}

#[test]
fn worktree_conflict_dialog_follows_the_intellij_texts_and_buttons() {
    assert_eq!(
        worktree_conflict_message("topic", "~/worktrees/topic"),
        "Branch 'topic' is already checked out in a worktree at:\n~/worktrees/topic"
    );
    assert_eq!(
        worktree_conflict_answer(Some(0)),
        WorktreeConflictAnswer::Cancel
    );
    assert_eq!(
        worktree_conflict_answer(Some(1)),
        WorktreeConflictAnswer::OpenExistingWorktree
    );
    assert_eq!(
        worktree_conflict_answer(Some(2)),
        WorktreeConflictAnswer::CheckoutAnyway
    );
    assert_eq!(
        worktree_conflict_answer(None),
        WorktreeConflictAnswer::Cancel
    );
}

#[test]
fn creating_a_branch_without_checkout_reports_a_created_branch() {
    let request = CreateBranchRequest {
        name: "feature".to_string(),
        start: "HEAD".to_string(),
        checkout: false,
        overwrite: false,
        peel_start: false,
    };
    let run = StepRun::create_branch(&request);
    assert_eq!(
        run.completion,
        Completion::BranchCreated {
            name: "feature".to_string()
        }
    );
}

#[test]
fn the_branch_created_before_a_remote_rebase_is_silent_and_never_checked_out() {
    let run = StepRun::create_branch_before_rebase("feature", "origin/feature", true);
    assert_eq!(
        run.step,
        CheckoutStep::CreateBranch {
            name: "feature".to_string(),
            start_point: "origin/feature".to_string(),
            checkout: false,
            overwrite: true,
            ignore_other_worktrees: false,
        }
    );
    assert_eq!(run.completion, Completion::Silent);
    assert_eq!(run.operation, SmartOperation::Rebase);
}

#[test]
fn dialog_requests_keep_the_start_point_and_the_user_choices() {
    let request = CreateBranchRequest::from_dialog(
        NewBranchRequest {
            name: "feature".to_string(),
            checkout: false,
            overwrite: true,
        },
        "main".to_string(),
        false,
    );
    assert_eq!(
        request,
        CreateBranchRequest {
            name: "feature".to_string(),
            start: "main".to_string(),
            checkout: false,
            overwrite: true,
            peel_start: false,
        }
    );
}

#[test]
fn a_peeled_start_point_never_names_a_remote_ref_so_git_does_not_set_tracking() {
    let request = CreateBranchRequest::from_dialog(
        NewBranchRequest {
            name: "feature".to_string(),
            checkout: true,
            overwrite: false,
        },
        "origin/main".to_string(),
        true,
    );
    assert_eq!(request.git_start_point(), "origin/main^0");
    let run = StepRun::create_branch(&request);
    assert_eq!(
        run.step,
        CheckoutStep::CreateBranch {
            name: "feature".to_string(),
            start_point: "origin/main^0".to_string(),
            checkout: true,
            overwrite: false,
            ignore_other_worktrees: false,
        }
    );
    assert_eq!(
        run.completion,
        Completion::CheckedOutNewBranch {
            name: "feature".to_string(),
            start: "origin/main".to_string(),
        }
    );
}

#[test]
fn checking_out_a_remote_branch_keeps_the_plain_start_point_so_tracking_is_set() {
    let request = CreateBranchRequest::from_dialog(
        NewBranchRequest {
            name: "main".to_string(),
            checkout: true,
            overwrite: false,
        },
        "origin/main".to_string(),
        false,
    );
    assert_eq!(request.git_start_point(), "origin/main");
}

#[test]
fn only_rebase_steps_stash_local_changes_before_running() {
    assert!(stashes_local_changes_first(&CheckoutStep::RebaseOnto {
        upstream: "HEAD".to_string(),
        branch: "feature".to_string(),
    }));
    assert!(!stashes_local_changes_first(&CheckoutStep::SwitchBranch {
        name: "feature".to_string(),
        ignore_other_worktrees: false,
    }));
    assert!(!stashes_local_changes_first(&CheckoutStep::Detach {
        revision: "v1".to_string(),
    }));
    assert!(!stashes_local_changes_first(&CheckoutStep::CreateBranch {
        name: "feature".to_string(),
        start_point: "main".to_string(),
        checkout: false,
        overwrite: false,
        ignore_other_worktrees: false,
    }));
}

#[test]
fn only_an_existing_different_upstream_counts_as_tracking_a_different_remote() {
    assert!(tracks_different_remote(Some("origin/other"), "origin/main"));
    assert!(!tracks_different_remote(Some("origin/main"), "origin/main"));
    assert!(!tracks_different_remote(None, "origin/main"));
}

#[test]
fn checkout_prompt_offers_rebase_drop_and_cancel_in_that_order() {
    let prompt = LocalCommitsPrompt::rebase_or_drop("main", "origin/main");
    assert_eq!(prompt.title, "Checkout origin/main");
    assert_eq!(
        prompt.detail,
        "Local branch 'main' has commits that do not exist in 'origin/main'. Rebase 'main' \
         onto 'origin/main', or drop local commits?"
    );
    assert_eq!(
        prompt.answers,
        vec![
            ("Cancel", LocalCommitsAnswer::Cancel),
            ("Rebase onto Remote", LocalCommitsAnswer::Rebase),
            ("Drop Local Commits", LocalCommitsAnswer::Drop),
        ]
    );
}

#[test]
fn creating_without_checkout_only_offers_dropping_local_commits() {
    let request = CreateBranchRequest {
        name: "main".to_string(),
        start: "origin/main".to_string(),
        checkout: false,
        overwrite: true,
        peel_start: false,
    };
    let prompt = LocalCommitsPrompt::for_new_branch(&request);
    assert_eq!(prompt.title, "Create Branch from origin/main");
    assert_eq!(
        prompt.detail,
        "Local branch 'main' has commits that do not exist in 'origin/main'. Do you want to \
         drop local commits?"
    );
    assert_eq!(
        prompt.answers,
        vec![
            ("Cancel", LocalCommitsAnswer::Cancel),
            ("Drop Local Commits", LocalCommitsAnswer::Drop),
        ]
    );
}

#[test]
fn creating_with_checkout_offers_rebase_as_well() {
    let request = CreateBranchRequest {
        name: "main".to_string(),
        start: "origin/main".to_string(),
        checkout: true,
        overwrite: true,
        peel_start: false,
    };
    let prompt = LocalCommitsPrompt::for_new_branch(&request);
    assert_eq!(prompt.answers.len(), 3);
    assert_eq!(prompt.answers[1].1, LocalCommitsAnswer::Rebase);
}
