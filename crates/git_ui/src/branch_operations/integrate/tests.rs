use anyhow::anyhow;
use git::repository::{REMOTE_CANCELLED_BY_USER, Upstream, UpstreamTracking};

use super::*;

fn branch_tracking(upstream_ref: Option<&str>) -> Branch {
    Branch {
        slashed_remote: None,
        is_head: true,
        ref_name: "refs/heads/feature".into(),
        upstream: upstream_ref.map(|reference| Upstream {
            slashed_remote: None,
            ref_name: reference.to_string().into(),
            tracking: UpstreamTracking::Gone,
        }),
        most_recent_commit: None,
    }
}

#[test]
fn update_method_round_trips_through_its_stored_value() {
    for method in [UpdateMethod::Merge, UpdateMethod::Rebase] {
        assert_eq!(
            UpdateMethod::from_stored(Some(method.stored_value())),
            method
        );
    }
}

#[test]
fn update_method_defaults_to_merge_for_missing_or_unknown_values() {
    assert_eq!(UpdateMethod::from_stored(None), UpdateMethod::Merge);
    assert_eq!(UpdateMethod::from_stored(Some("")), UpdateMethod::Merge);
    assert_eq!(
        UpdateMethod::from_stored(Some("squash")),
        UpdateMethod::Merge
    );
    assert_eq!(
        UpdateMethod::from_stored(Some("branch_default")),
        UpdateMethod::Merge
    );
    assert_eq!(UpdateMethod::default(), UpdateMethod::Merge);
}

#[test]
fn update_method_labels_match_the_settings_page_entries() {
    assert_eq!(UpdateMethod::Merge.label(), "Merge");
    assert_eq!(UpdateMethod::Rebase.label(), "Rebase");
}

fn default_patterns() -> Vec<String> {
    vec!["master".to_string(), "main".to_string()]
}

#[test]
fn only_main_and_master_are_protected_branch_names_by_default() {
    let patterns = default_patterns();
    assert!(is_protected_branch_name("main", &patterns));
    assert!(is_protected_branch_name("master", &patterns));
    assert!(!is_protected_branch_name("feature/main", &patterns));
    assert!(!is_protected_branch_name("main2", &patterns));
}

#[test]
fn protected_branch_patterns_are_regular_expressions_matching_the_whole_name() {
    let patterns = vec!["release/.*".to_string(), "dev".to_string(), "[".to_string()];
    assert!(is_protected_branch_name("release/1.0", &patterns));
    assert!(is_protected_branch_name("dev", &patterns));
    assert!(!is_protected_branch_name("develop", &patterns));
    assert!(!is_protected_branch_name("main", &patterns));
    assert!(
        !is_protected_branch_name("[", &patterns),
        "invalid patterns match nothing"
    );
}

#[test]
fn remote_reference_is_protected_when_its_branch_part_is_protected() {
    let patterns = default_patterns();
    assert!(is_protected_remote_reference("origin/main", &[], &patterns));
    assert!(is_protected_remote_reference(
        "upstream/master",
        &[],
        &patterns
    ));
    assert!(!is_protected_remote_reference(
        "origin/feature/main",
        &[],
        &patterns
    ));
    assert!(!is_protected_remote_reference("main", &[], &patterns));
}

fn shas(values: &[&str]) -> HashSet<SharedString> {
    values
        .iter()
        .map(|value| SharedString::from(*value))
        .collect()
}

#[test]
fn a_rebase_is_published_when_a_protected_branch_already_has_one_of_the_commits() {
    let rebased = shas(&["a", "b"]);
    assert!(rebases_published_commit(&rebased, &[shas(&["b"])]));
    assert!(!rebases_published_commit(&rebased, &[shas(&["a", "b"])]));
    assert!(!rebases_published_commit(&rebased, &[]));
    assert!(rebases_published_commit(
        &rebased,
        &[shas(&["a", "b"]), shas(&["a"])]
    ));
    assert!(!rebases_published_commit(&HashSet::default(), &[shas(&[])]));
}

#[test]
fn stashed_changes_wait_for_the_conflicts_to_be_handled() {
    assert_eq!(
        stash_after_conflicts(true, true),
        StashAfterConflicts::Restore
    );
    assert_eq!(
        stash_after_conflicts(true, false),
        StashAfterConflicts::KeepAndReport
    );
    assert_eq!(
        stash_after_conflicts(false, true),
        StashAfterConflicts::Nothing
    );
    assert_eq!(
        stash_after_conflicts(false, false),
        StashAfterConflicts::Nothing
    );
}

#[test]
fn a_merged_branch_is_offered_for_deletion_without_quotes() {
    assert_eq!(delete_merged_branch_label("feature/x"), "Delete feature/x");
}

#[test]
fn an_update_by_merge_stashes_only_staged_or_overlapping_changes() {
    use git::status::TrackedStatus;
    let path = |name: &str| git::repository::repo_path(name);
    let staged = FileStatus::Tracked(TrackedStatus {
        index_status: StatusCode::Modified,
        worktree_status: StatusCode::Unmodified,
    });
    let unstaged = FileStatus::Tracked(TrackedStatus {
        index_status: StatusCode::Unmodified,
        worktree_status: StatusCode::Modified,
    });
    let incoming: HashSet<RepoPath> = [path("shared.rs")].into_iter().collect();

    assert!(merge_update_needs_stash(
        &[(path("other.rs"), staged)],
        &incoming
    ));
    assert!(merge_update_needs_stash(
        &[(path("shared.rs"), unstaged)],
        &incoming
    ));
    assert!(!merge_update_needs_stash(
        &[(path("other.rs"), unstaged)],
        &incoming
    ));
    assert!(
        !merge_update_needs_stash(&[(path("shared.rs"), FileStatus::Untracked)], &incoming),
        "untracked files are not local changes in IntelliJ's change lists"
    );
    assert!(!merge_update_needs_stash(&[], &incoming));
}

#[test]
fn view_commits_covers_exactly_the_updated_commits() {
    assert_eq!(
        updated_commits_range(Some("c1"), Some("c2")).as_deref(),
        Some("c1..c2")
    );
    assert_eq!(updated_commits_range(Some("c1"), Some("c1")), None);
    assert_eq!(updated_commits_range(None, Some("c2")), None);
}

#[test]
fn a_branch_without_a_tracked_branch_is_reported_like_intellij() {
    assert_eq!(
        no_tracked_branch_message("main"),
        "main has no tracked branch"
    );
}

#[test]
fn update_title_pluralizes_files_and_commits() {
    assert_eq!(update_title(Some(1), 1), "1 file updated in 1 commit");
    assert_eq!(update_title(Some(0), 2), "0 files updated in 2 commits");
    assert_eq!(update_title(Some(12), 5), "12 files updated in 5 commits");
}

#[test]
fn update_title_omits_the_file_count_when_it_could_not_be_computed() {
    assert_eq!(update_title(None, 1), "Updated in 1 commit");
    assert_eq!(update_title(None, 4), "Updated in 4 commits");
}

#[test]
fn update_message_names_the_branch_and_its_source_when_known() {
    assert_eq!(
        update_message(Some("main"), Some("origin/main")),
        "Updated main from origin/main"
    );
    assert_eq!(update_message(Some("main"), None), "Updated main");
    assert_eq!(update_message(None, None), "Updated the current branch");
}

#[test]
fn merge_success_message_uses_plain_reference_names() {
    assert_eq!(
        merge_success_message("feature/login", "main"),
        "Merged feature/login to main"
    );
}

#[test]
fn fetched_targets_message_uses_the_intellij_wording_for_every_count() {
    assert_eq!(fetched_targets_message(1), "Fetched 1 targets");
    assert_eq!(fetched_targets_message(3), "Fetched 3 targets");
}

#[test]
fn reset_confirmation_message_matches_the_intellij_wording() {
    assert_eq!(
        reset_confirmation_message("main", "origin/main"),
        "Do you want to reset local branch main to origin/main? Local commits will be dropped"
    );
}

#[test]
fn unfinished_operation_message_names_the_operation_and_purpose() {
    assert_eq!(
        unfinished_operation_message(RepositoryOperation::Merge, "flint", "starting a rebase"),
        "There is an unfinished merge process in flint. You should complete or abort it before starting a rebase."
    );
    assert!(
        unfinished_operation_message(RepositoryOperation::CherryPick, "flint", "merging")
            .contains("cherry-pick")
    );
}

#[test]
fn rebase_not_allowed_message_follows_the_bundle_per_repository_state() {
    assert_eq!(
        rebase_not_allowed_message(RepositoryOperation::Merge, "flint"),
        "There is an unfinished merge process in flint.\nYou should complete the merge before starting a rebase."
    );
    assert_eq!(
        rebase_not_allowed_message(RepositoryOperation::Rebase, "flint"),
        "There is an unfinished rebase process in flint.\nYou should complete it before starting another rebase."
    );
    assert_eq!(
        rebase_not_allowed_message(RepositoryOperation::CherryPick, "flint"),
        "There is an unfinished cherry-pick process in flint.\nYou should finish it before starting a rebase."
    );
    assert_eq!(
        rebase_not_allowed_message(RepositoryOperation::Revert, "flint"),
        "There is an unfinished revert process in flint.\nYou should finish it before starting a rebase."
    );
}

#[test]
fn unmerged_files_error_notice_names_the_operation_and_offers_to_resolve() {
    let notice = unmerged_files_error_notice("merge", |_, _| {});
    assert_eq!(
        notice.title.as_deref(),
        Some("Cannot merge because of unmerged files")
    );
    assert_eq!(
        notice.message.as_ref(),
        "You need to resolve all merge conflicts before merge.\nAfter resolving conflicts do not forget to commit your files to the current branch before switching to another branch."
    );
    let labels: Vec<&str> = notice
        .actions
        .iter()
        .map(|action| action.label.as_ref())
        .collect();
    assert_eq!(labels, vec!["Resolve conflicts…"]);
}

#[test]
fn untracked_files_colliding_with_an_incoming_file_or_directory_are_overwritten() {
    let old = Oid::from_bytes(&[1; 20]).expect("a valid object id");
    let incoming = TreeDiff {
        entries: [
            ("same", TreeDiffStatus::Added),
            ("notes", TreeDiffStatus::Added),
            ("dd/deep/x", TreeDiffStatus::Modified { old }),
            ("gone", TreeDiffStatus::Deleted { old }),
            ("removed/x", TreeDiffStatus::Deleted { old }),
        ]
        .into_iter()
        .map(|(path, status)| (RepoPath::new(path).expect("a valid path"), status))
        .collect(),
    };
    let untracked = [
        "same",
        "notes/p",
        "notes.txt",
        "dd",
        "dd/deep/y",
        "gone/p",
        "removed",
    ]
    .into_iter()
    .map(|path| RepoPath::new(path).expect("a valid path"))
    .collect();

    assert_eq!(
        overwritten_untracked_files(untracked, &incoming),
        ["same", "notes/p", "dd"]
    );
}

#[test]
fn tracked_upstream_splits_remote_branch_and_reference() {
    let tracked = tracked_upstream(&branch_tracking(Some("refs/remotes/origin/feature/x")))
        .expect("remote upstream is tracked");
    assert_eq!(tracked.remote, "origin");
    assert_eq!(tracked.branch_name, "feature/x");
    assert_eq!(tracked.reference, "origin/feature/x");
}

#[test]
fn branch_without_a_remote_upstream_is_not_tracked() {
    assert!(tracked_upstream(&branch_tracking(None)).is_none());
    assert!(tracked_upstream(&branch_tracking(Some("refs/heads/main"))).is_none());
}

#[test]
fn git_failure_is_found_through_added_context() {
    let error = anyhow::Error::new(GitFailure {
        kind: GitFailureKind::LocalChangesWouldBeOverwritten {
            files: vec!["src/lib.rs".to_string()],
        },
        message: "local changes".to_string(),
    })
    .context("while merging");
    assert_eq!(
        overwritten_files(&error),
        Some(vec!["src/lib.rs".to_string()])
    );
    assert!(git_failure(&anyhow!("plain error")).is_none());
}

#[test]
fn overwritten_files_ignores_other_failure_kinds() {
    let error = anyhow::Error::new(GitFailure {
        kind: GitFailureKind::UnmergedFiles,
        message: "unmerged".to_string(),
    });
    assert_eq!(overwritten_files(&error), None);
}

#[test]
fn failure_notice_hides_user_cancellations() {
    assert!(failure_notice("Update failed", &anyhow!(REMOTE_CANCELLED_BY_USER)).is_none());
}

#[test]
fn failure_notice_carries_the_title_and_trimmed_git_message() {
    let notice = failure_notice("Update failed", &anyhow!("  fatal: no route to host\n"))
        .expect("ordinary errors are shown");
    assert_eq!(notice.message.as_ref(), "fatal: no route to host");
    assert_eq!(
        notice.title.as_ref().map(|title| title.as_ref()),
        Some("Update failed")
    );
}

#[test]
fn failure_notice_prefers_the_git_failure_message_over_context() {
    let error = anyhow::Error::new(GitFailure {
        kind: GitFailureKind::Other,
        message: "error: pathspec 'nope' did not match\n".to_string(),
    })
    .context("updating branch");
    let notice = failure_notice("Update failed", &error).expect("failures are shown");
    assert_eq!(
        notice.message.as_ref(),
        "error: pathspec 'nope' did not match"
    );
}

#[test]
fn update_project_label_has_an_ellipsis_only_while_the_options_dialog_is_shown() {
    assert_eq!(update_project_label(true), "Update Project…");
    assert_eq!(update_project_label(false), "Update Project");
}

#[test]
fn an_alternation_pattern_still_matches_only_whole_names() {
    let patterns = vec!["main|master".to_string()];
    assert!(is_protected_branch_name("main", &patterns));
    assert!(is_protected_branch_name("master", &patterns));
    for unprotected in ["main-feature", "my-master", "mainmaster", "feature/main"] {
        assert!(
            !is_protected_branch_name(unprotected, &patterns),
            "{unprotected} is not protected"
        );
    }
    let release = vec!["release/.*|hotfix-\\d+".to_string()];
    assert!(is_protected_branch_name("release/1.0", &release));
    assert!(is_protected_branch_name("hotfix-12", &release));
    assert!(!is_protected_branch_name("hotfix-12-wip", &release));
    assert!(!is_protected_branch_name("pre-release/1.0", &release));
}

#[test]
fn protected_patterns_cover_empty_unicode_and_broken_patterns() {
    assert!(!is_protected_branch_name("main", &[]));
    let empty = vec![String::new()];
    assert!(is_protected_branch_name("", &empty));
    assert!(!is_protected_branch_name("main", &empty));
    let unicode = vec!["ветка/.+".to_string()];
    assert!(is_protected_branch_name("ветка/🚀", &unicode));
    assert!(!is_protected_branch_name("ветка/", &unicode));
    for broken in ["(", "[a-", "*", "a{2,1}", ")"] {
        assert!(
            !is_protected_branch_name(broken, &[broken.to_string()]),
            "{broken:?} matches nothing"
        );
    }
    let mixed = vec!["(".to_string(), "main".to_string()];
    assert!(
        is_protected_branch_name("main", &mixed),
        "one broken pattern does not hide the others"
    );
}

#[test]
fn a_remote_reference_is_split_at_its_first_slash() {
    let patterns = vec!["main".to_string(), "release/.*".to_string()];
    assert!(is_protected_remote_reference("fork/main", &[], &patterns));
    assert!(is_protected_remote_reference(
        "origin/release/2024",
        &[],
        &patterns
    ));
    assert!(!is_protected_remote_reference("origin/", &[], &patterns));
    assert!(!is_protected_remote_reference(
        "/main",
        &[],
        &[String::new()]
    ));
    assert!(is_protected_remote_reference("/main", &[], &patterns));
    assert!(!is_protected_remote_reference("", &[], &patterns));
}

#[test]
fn stored_update_methods_are_read_strictly_after_trimming() {
    for (stored, method) in [
        (Some(" rebase\n"), UpdateMethod::Rebase),
        (Some("\tbranch_default "), UpdateMethod::Merge),
        (Some("REBASE"), UpdateMethod::Merge),
        (Some("Rebase"), UpdateMethod::Merge),
        (Some("branch-default"), UpdateMethod::Merge),
        (Some(""), UpdateMethod::Merge),
        (Some("merge"), UpdateMethod::Merge),
        (None, UpdateMethod::Merge),
    ] {
        assert_eq!(UpdateMethod::from_stored(stored), method, "{stored:?}");
    }
}

#[test]
fn a_rebase_publishes_nothing_without_protected_branches_or_commits() {
    assert!(!rebases_published_commit(&shas(&["a"]), &[]));
    assert!(!rebases_published_commit(&shas(&[]), &[shas(&[])]));
    assert!(!rebases_published_commit(
        &shas(&["a", "b"]),
        &[shas(&["a", "b", "c"]), shas(&["a", "b"])]
    ));
    assert!(rebases_published_commit(
        &shas(&["a", "b"]),
        &[shas(&["a", "b"]), shas(&["a"])]
    ));
}

#[test]
fn counts_are_pluralized_for_zero_one_and_many() {
    for (count, text) in [
        (0, "0 files"),
        (1, "1 file"),
        (2, "2 files"),
        (1_000_000, "1000000 files"),
    ] {
        assert_eq!(pluralize(count, "file", "files"), text);
    }
    assert_eq!(update_title(Some(0), 0), "0 files updated in 0 commits");
    assert_eq!(update_title(None, 1), "Updated in 1 commit");
}

#[test]
fn update_messages_need_a_branch_to_name_the_source() {
    assert_eq!(
        update_message(None, Some("origin/main")),
        "Updated the current branch"
    );
    assert_eq!(
        update_message(Some("feature/ünï"), Some("origin/feature/ünï")),
        "Updated feature/ünï from origin/feature/ünï"
    );
}

#[test]
fn no_commit_range_is_shown_without_both_ends() {
    assert_eq!(updated_commits_range(Some("c1"), None), None);
    assert_eq!(updated_commits_range(None, None), None);
    assert_eq!(
        updated_commits_range(Some(""), Some("c2")).as_deref(),
        Some("..c2")
    );
}

#[test]
fn operations_are_named_in_git_terms() {
    for (operation, name) in [
        (RepositoryOperation::Merge, "merge"),
        (RepositoryOperation::Rebase, "rebase"),
        (RepositoryOperation::CherryPick, "cherry-pick"),
        (RepositoryOperation::Revert, "revert"),
    ] {
        assert_eq!(operation_name(operation), name);
        assert!(
            unfinished_operation_message(operation, "мой репо", "checking out").starts_with(
                &format!("There is an unfinished {name} process in мой репо.")
            )
        );
        assert!(
            rebase_not_allowed_message(operation, "app")
                .starts_with(&format!("There is an unfinished {name} process in app.\n"))
        );
    }
}

#[test]
fn labels_and_messages_keep_branch_names_verbatim() {
    assert_eq!(
        delete_merged_branch_label("feature/ünï"),
        "Delete feature/ünï"
    );
    assert_eq!(
        merge_success_message("origin/ветка", "main"),
        "Merged origin/ветка to main"
    );
    assert_eq!(
        no_tracked_branch_message("feature/x"),
        "feature/x has no tracked branch"
    );
    assert_eq!(
        reset_confirmation_message("ветка", "origin/ветка"),
        "Do you want to reset local branch ветка to origin/ветка? Local commits will be dropped"
    );
    assert_eq!(fetched_targets_message(0), "Fetched 0 targets");
    assert_eq!(
        untracked_files_message("rebase", &["a b.txt".to_string(), "ünï".to_string()]),
        "Move or commit them before rebase\na b.txt\nünï"
    );
}

#[test]
fn unmerged_or_ignored_changes_decide_the_stash_on_their_own_terms() {
    use git::status::{TrackedStatus, UnmergedStatus, UnmergedStatusCode};
    let path = |name: &str| git::repository::repo_path(name);
    let incoming: HashSet<RepoPath> = [path("shared.rs")].into_iter().collect();
    let unmerged = FileStatus::Unmerged(UnmergedStatus {
        first_head: UnmergedStatusCode::Updated,
        second_head: UnmergedStatusCode::Updated,
    });
    assert!(merge_update_needs_stash(
        &[(path("other.rs"), unmerged)],
        &incoming
    ));
    assert!(!merge_update_needs_stash(
        &[(path("shared.rs"), FileStatus::Ignored)],
        &incoming
    ));
    let deleted_in_worktree = FileStatus::Tracked(TrackedStatus {
        index_status: StatusCode::Unmodified,
        worktree_status: StatusCode::Deleted,
    });
    assert!(merge_update_needs_stash(
        &[(path("shared.rs"), deleted_in_worktree)],
        &incoming
    ));
    assert!(!merge_update_needs_stash(
        &[(path("shared.rs"), deleted_in_worktree)],
        &HashSet::default()
    ));
}

#[test]
fn a_tracked_upstream_needs_a_remote_and_a_branch() {
    let tracked = tracked_upstream(&branch_tracking(Some("refs/remotes/origin/feature/ünï")))
        .expect("a remote upstream");
    assert_eq!(tracked.remote, "origin");
    assert_eq!(tracked.branch_name, "feature/ünï");
    assert_eq!(tracked.reference, "origin/feature/ünï");
    assert!(tracked_upstream(&branch_tracking(Some("refs/remotes/origin"))).is_none());
    assert!(tracked_upstream(&branch_tracking(Some("refs/heads/main"))).is_none());
    assert!(tracked_upstream(&branch_tracking(None)).is_none());
}
