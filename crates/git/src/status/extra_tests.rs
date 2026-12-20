use crate::repository::RepoPath;

use super::*;

macro_rules! tracked_status_case {
    ($($name:ident: ($index:expr, $worktree:expr) => ($index_code:expr, $worktree_code:expr, $stage:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let input = format!("{}{} file.txt\0", $index, $worktree);
                let status: GitStatus = input.parse().unwrap();
                assert_eq!(status.entries.len(), 1);
                assert_eq!(
                    status.entries[0].0,
                    RepoPath::new("file.txt").unwrap()
                );
                let expected = FileStatus::Tracked(TrackedStatus {
                    index_status: $index_code,
                    worktree_status: $worktree_code,
                });
                assert_eq!(status.entries[0].1, expected);
                assert_eq!(status.entries[0].1.staging(), $stage);
                assert!(!status.entries[0].1.is_conflicted());
                assert!(!status.entries[0].1.is_untracked());
                assert!(!status.entries[0].1.is_ignored());
            }
        )*
    };
}

tracked_status_case! {
    tracked_space_space: (' ', ' ') => (StatusCode::Unmodified, StatusCode::Unmodified, StageStatus::Unstaged),
    tracked_space_m: (' ', 'M') => (StatusCode::Unmodified, StatusCode::Modified, StageStatus::Unstaged),
    tracked_space_t: (' ', 'T') => (StatusCode::Unmodified, StatusCode::TypeChanged, StageStatus::Unstaged),
    tracked_space_a: (' ', 'A') => (StatusCode::Unmodified, StatusCode::Added, StageStatus::Unstaged),
    tracked_space_d: (' ', 'D') => (StatusCode::Unmodified, StatusCode::Deleted, StageStatus::Unstaged),
    tracked_space_r: (' ', 'R') => (StatusCode::Unmodified, StatusCode::Renamed, StageStatus::Unstaged),
    tracked_space_c: (' ', 'C') => (StatusCode::Unmodified, StatusCode::Copied, StageStatus::Unstaged),
    tracked_m_space: ('M', ' ') => (StatusCode::Modified, StatusCode::Unmodified, StageStatus::Staged),
    tracked_m_m: ('M', 'M') => (StatusCode::Modified, StatusCode::Modified, StageStatus::PartiallyStaged),
    tracked_m_t: ('M', 'T') => (StatusCode::Modified, StatusCode::TypeChanged, StageStatus::PartiallyStaged),
    tracked_m_a: ('M', 'A') => (StatusCode::Modified, StatusCode::Added, StageStatus::PartiallyStaged),
    tracked_m_d: ('M', 'D') => (StatusCode::Modified, StatusCode::Deleted, StageStatus::PartiallyStaged),
    tracked_m_r: ('M', 'R') => (StatusCode::Modified, StatusCode::Renamed, StageStatus::PartiallyStaged),
    tracked_m_c: ('M', 'C') => (StatusCode::Modified, StatusCode::Copied, StageStatus::PartiallyStaged),
    tracked_t_space: ('T', ' ') => (StatusCode::TypeChanged, StatusCode::Unmodified, StageStatus::Staged),
    tracked_t_m: ('T', 'M') => (StatusCode::TypeChanged, StatusCode::Modified, StageStatus::PartiallyStaged),
    tracked_t_t: ('T', 'T') => (StatusCode::TypeChanged, StatusCode::TypeChanged, StageStatus::PartiallyStaged),
    tracked_t_a: ('T', 'A') => (StatusCode::TypeChanged, StatusCode::Added, StageStatus::PartiallyStaged),
    tracked_t_d: ('T', 'D') => (StatusCode::TypeChanged, StatusCode::Deleted, StageStatus::PartiallyStaged),
    tracked_t_r: ('T', 'R') => (StatusCode::TypeChanged, StatusCode::Renamed, StageStatus::PartiallyStaged),
    tracked_t_c: ('T', 'C') => (StatusCode::TypeChanged, StatusCode::Copied, StageStatus::PartiallyStaged),
    tracked_a_space: ('A', ' ') => (StatusCode::Added, StatusCode::Unmodified, StageStatus::Staged),
    tracked_a_m: ('A', 'M') => (StatusCode::Added, StatusCode::Modified, StageStatus::PartiallyStaged),
    tracked_a_t: ('A', 'T') => (StatusCode::Added, StatusCode::TypeChanged, StageStatus::PartiallyStaged),
    tracked_a_d: ('A', 'D') => (StatusCode::Added, StatusCode::Deleted, StageStatus::PartiallyStaged),
    tracked_a_r: ('A', 'R') => (StatusCode::Added, StatusCode::Renamed, StageStatus::PartiallyStaged),
    tracked_a_c: ('A', 'C') => (StatusCode::Added, StatusCode::Copied, StageStatus::PartiallyStaged),
    tracked_d_space: ('D', ' ') => (StatusCode::Deleted, StatusCode::Unmodified, StageStatus::Staged),
    tracked_d_m: ('D', 'M') => (StatusCode::Deleted, StatusCode::Modified, StageStatus::PartiallyStaged),
    tracked_d_t: ('D', 'T') => (StatusCode::Deleted, StatusCode::TypeChanged, StageStatus::PartiallyStaged),
    tracked_d_a: ('D', 'A') => (StatusCode::Deleted, StatusCode::Added, StageStatus::PartiallyStaged),
    tracked_d_r: ('D', 'R') => (StatusCode::Deleted, StatusCode::Renamed, StageStatus::PartiallyStaged),
    tracked_d_c: ('D', 'C') => (StatusCode::Deleted, StatusCode::Copied, StageStatus::PartiallyStaged),
    tracked_r_space: ('R', ' ') => (StatusCode::Renamed, StatusCode::Unmodified, StageStatus::Staged),
    tracked_r_m: ('R', 'M') => (StatusCode::Renamed, StatusCode::Modified, StageStatus::PartiallyStaged),
    tracked_r_t: ('R', 'T') => (StatusCode::Renamed, StatusCode::TypeChanged, StageStatus::PartiallyStaged),
    tracked_r_a: ('R', 'A') => (StatusCode::Renamed, StatusCode::Added, StageStatus::PartiallyStaged),
    tracked_r_d: ('R', 'D') => (StatusCode::Renamed, StatusCode::Deleted, StageStatus::PartiallyStaged),
    tracked_r_r: ('R', 'R') => (StatusCode::Renamed, StatusCode::Renamed, StageStatus::PartiallyStaged),
    tracked_r_c: ('R', 'C') => (StatusCode::Renamed, StatusCode::Copied, StageStatus::PartiallyStaged),
    tracked_c_space: ('C', ' ') => (StatusCode::Copied, StatusCode::Unmodified, StageStatus::Staged),
    tracked_c_m: ('C', 'M') => (StatusCode::Copied, StatusCode::Modified, StageStatus::PartiallyStaged),
    tracked_c_t: ('C', 'T') => (StatusCode::Copied, StatusCode::TypeChanged, StageStatus::PartiallyStaged),
    tracked_c_a: ('C', 'A') => (StatusCode::Copied, StatusCode::Added, StageStatus::PartiallyStaged),
    tracked_c_d: ('C', 'D') => (StatusCode::Copied, StatusCode::Deleted, StageStatus::PartiallyStaged),
    tracked_c_r: ('C', 'R') => (StatusCode::Copied, StatusCode::Renamed, StageStatus::PartiallyStaged),
    tracked_c_c: ('C', 'C') => (StatusCode::Copied, StatusCode::Copied, StageStatus::PartiallyStaged),
}

macro_rules! unmerged_case {
    ($($name:ident: $code:expr => ($first:expr, $second:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let input = format!("{} path.txt\0", $code);
                let status: GitStatus = input.parse().unwrap();
                assert_eq!(status.entries.len(), 1);
                let unmerged = FileStatus::Unmerged(UnmergedStatus {
                    first_head: $first,
                    second_head: $second,
                });
                assert_eq!(status.entries[0].1, unmerged);
                assert!(status.entries[0].1.is_conflicted());
                assert_eq!(status.entries[0].1.staging(), StageStatus::Unstaged);
                assert_eq!(status.entries[0].1.summary(), GitSummary::CONFLICT);
            }
        )*
    };
}

unmerged_case! {
    unmerged_aa: "AA" => (UnmergedStatusCode::Added, UnmergedStatusCode::Added),
    unmerged_dd: "DD" => (UnmergedStatusCode::Deleted, UnmergedStatusCode::Deleted),
    unmerged_au: "AU" => (UnmergedStatusCode::Added, UnmergedStatusCode::Updated),
    unmerged_ua: "UA" => (UnmergedStatusCode::Updated, UnmergedStatusCode::Added),
    unmerged_du: "DU" => (UnmergedStatusCode::Deleted, UnmergedStatusCode::Updated),
    unmerged_ud: "UD" => (UnmergedStatusCode::Updated, UnmergedStatusCode::Deleted),
    unmerged_uu: "UU" => (UnmergedStatusCode::Updated, UnmergedStatusCode::Updated),
}

#[test]
fn status_untracked_is_unstaged_and_has_changes() {
    let status: GitStatus = "?? new.txt\0".parse().unwrap();
    assert_eq!(status.entries.len(), 1);
    assert_eq!(status.entries[0].1, FileStatus::Untracked);
    assert!(status.entries[0].1.is_untracked());
    assert!(status.entries[0].1.has_changes());
    assert_eq!(status.entries[0].1.staging(), StageStatus::Unstaged);
    assert_eq!(status.entries[0].1.summary(), GitSummary::UNTRACKED);
}

#[test]
fn status_ignored_has_no_changes() {
    let status: GitStatus = "!! ignored.log\0".parse().unwrap();
    assert_eq!(status.entries.len(), 1);
    assert_eq!(status.entries[0].1, FileStatus::Ignored);
    assert!(status.entries[0].1.is_ignored());
    assert!(!status.entries[0].1.has_changes());
    assert_eq!(status.entries[0].1.staging(), StageStatus::Unstaged);
    assert_eq!(status.entries[0].1.summary(), GitSummary::UNCHANGED);
}

macro_rules! invalid_status_case {
    ($($name:ident: $code:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let input = format!("{} file.txt\0", $code);
                let status: GitStatus = input.parse().unwrap();
                assert!(status.entries.is_empty());
            }
        )*
    };
}

invalid_status_case! {
    invalid_status_gg: "GG",
    invalid_status_mg: "MG",
    invalid_status_gm: "GM",
    invalid_status_question_m: "?M",
    invalid_status_m_question: "M?",
    invalid_status_exclamation_m: "!M",
    invalid_status_u_g: "UG",
    invalid_status_g_u: "GU",
    invalid_status_u_question: "U?",
    invalid_status_question_u: "?U",
}

#[test]
fn status_skips_untracked_directories() {
    let status: GitStatus = "?? dir/\0?? file.txt\0".parse().unwrap();
    assert_eq!(status.entries.len(), 1);
    assert_eq!(status.entries[0].0, RepoPath::new("file.txt").unwrap());
}

#[test]
fn status_skips_entries_without_space_separator() {
    let status: GitStatus = "M\tfile.txt\0 M good.txt\0".parse().unwrap();
    assert_eq!(status.entries.len(), 1);
    assert_eq!(status.entries[0].0, RepoPath::new("good.txt").unwrap());
}

#[test]
fn status_sorts_entries_by_path() {
    let status: GitStatus = " M c.txt\0 M a.txt\0 M b.txt\0".parse().unwrap();
    let paths: Vec<_> = status
        .entries
        .iter()
        .map(|(path, _)| path.as_unix_str().to_string())
        .collect();
    assert_eq!(paths, ["a.txt", "b.txt", "c.txt"]);
}

#[test]
fn status_merges_deleted_index_and_untracked_worktree() {
    let status: GitStatus = "D  file.txt\0?? file.txt\0".parse().unwrap();
    assert_eq!(status.entries.len(), 1);
    assert_eq!(
        status.entries[0].1,
        FileStatus::Tracked(TrackedStatus {
            index_status: StatusCode::Deleted,
            worktree_status: StatusCode::Added,
        })
    );
}

#[test]
fn status_merges_untracked_then_deleted_index_in_either_order() {
    let status: GitStatus = "?? file.txt\0D  file.txt\0".parse().unwrap();
    assert_eq!(status.entries.len(), 1);
    assert_eq!(
        status.entries[0].1,
        FileStatus::Tracked(TrackedStatus {
            index_status: StatusCode::Deleted,
            worktree_status: StatusCode::Added,
        })
    );
}

#[test]
fn status_ignores_empty_entries_between_nulls() {
    let status: GitStatus = "\0\0 M file.txt\0\0".parse().unwrap();
    assert_eq!(status.entries.len(), 1);
}

#[test]
fn status_default_has_no_entries() {
    assert!(GitStatus::default().entries.is_empty());
}

#[test]
fn status_parses_nested_path_with_spaces() {
    let status: GitStatus = " M dir/sub dir/file name.txt\0".parse().unwrap();
    assert_eq!(status.entries.len(), 1);
    assert_eq!(
        status.entries[0].0,
        RepoPath::new("dir/sub dir/file name.txt").unwrap()
    );
}

macro_rules! stage_status_case {
    ($($name:ident: $stage:expr => ($fully_staged:expr, $fully_unstaged:expr, $has_staged:expr, $has_unstaged:expr, $bool:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let stage = $stage;
                assert_eq!(stage.is_fully_staged(), $fully_staged);
                assert_eq!(stage.is_fully_unstaged(), $fully_unstaged);
                assert_eq!(stage.has_staged(), $has_staged);
                assert_eq!(stage.has_unstaged(), $has_unstaged);
                assert_eq!(stage.as_bool(), $bool);
            }
        )*
    };
}

stage_status_case! {
    stage_status_staged_predicates: StageStatus::Staged => (true, false, true, false, Some(true)),
    stage_status_unstaged_predicates: StageStatus::Unstaged => (false, true, false, true, Some(false)),
    stage_status_partial_predicates: StageStatus::PartiallyStaged => (false, false, true, true, None),
}

#[test]
fn file_status_constructor_index_sets_index_only() {
    let status = FileStatus::index(StatusCode::Added);
    assert_eq!(
        status,
        FileStatus::Tracked(TrackedStatus {
            index_status: StatusCode::Added,
            worktree_status: StatusCode::Unmodified,
        })
    );
    assert_eq!(status.staging(), StageStatus::Staged);
}

#[test]
fn file_status_constructor_worktree_sets_worktree_only() {
    let status = FileStatus::worktree(StatusCode::Modified);
    assert_eq!(
        status,
        FileStatus::Tracked(TrackedStatus {
            index_status: StatusCode::Unmodified,
            worktree_status: StatusCode::Modified,
        })
    );
    assert_eq!(status.staging(), StageStatus::Unstaged);
}

#[test]
fn file_status_modified_detects_index_modification() {
    let status = StatusCode::Modified.index();
    assert!(status.is_modified());
    assert!(!status.is_created());
    assert!(!status.is_deleted());
    assert!(status.has_changes());
}

#[test]
fn file_status_modified_detects_worktree_modification() {
    let status = StatusCode::Modified.worktree();
    assert!(status.is_modified());
    assert!(status.has_changes());
}

#[test]
fn file_status_type_changed_is_excluded_from_change_predicates() {
    let status = StatusCode::TypeChanged.worktree();
    assert!(!status.is_modified());
    assert!(!status.is_created());
    assert!(!status.is_deleted());
    assert!(!status.has_changes());
    assert_eq!(status.summary().worktree, TrackedSummary::MODIFIED);
}

#[test]
fn file_status_created_detects_index_added() {
    let status = StatusCode::Added.index();
    assert!(status.is_created());
    assert!(!status.is_deleted());
    assert!(status.has_changes());
}

#[test]
fn file_status_created_detects_worktree_added() {
    let status = StatusCode::Added.worktree();
    assert!(status.is_created());
    assert!(status.has_changes());
}

#[test]
fn file_status_deleted_detects_index_deletion() {
    let status = StatusCode::Deleted.index();
    assert!(status.is_deleted());
    assert!(status.has_changes());
}

#[test]
fn file_status_deleted_detects_worktree_deletion() {
    let status = StatusCode::Deleted.worktree();
    assert!(status.is_deleted());
    assert!(status.has_changes());
}

#[test]
fn file_status_recreated_after_index_deletion_is_not_deleted() {
    let status = FileStatus::Tracked(TrackedStatus {
        index_status: StatusCode::Deleted,
        worktree_status: StatusCode::Added,
    });
    assert!(!status.is_deleted());
    assert!(status.is_created());
}

#[test]
fn file_status_renamed_has_no_simple_change_predicates() {
    let status = StatusCode::Renamed.index();
    assert!(!status.is_modified());
    assert!(!status.is_created());
    assert!(!status.is_deleted());
    assert!(!status.has_changes());
}

#[test]
fn file_status_copied_has_no_simple_change_predicates() {
    let status = StatusCode::Copied.worktree();
    assert!(!status.is_modified());
    assert!(!status.is_created());
    assert!(!status.is_deleted());
    assert!(!status.has_changes());
}

#[test]
fn file_status_untracked_is_not_ignored() {
    assert!(!FileStatus::Untracked.is_ignored());
    assert!(!FileStatus::Untracked.is_conflicted());
}

#[test]
fn file_status_ignored_is_not_untracked() {
    assert!(!FileStatus::Ignored.is_untracked());
    assert!(!FileStatus::Ignored.is_conflicted());
    assert!(!FileStatus::Ignored.is_modified());
}

#[test]
fn file_status_unmerged_summary_is_conflict_only() {
    let status = FileStatus::Unmerged(UnmergedStatus {
        first_head: UnmergedStatusCode::Updated,
        second_head: UnmergedStatusCode::Updated,
    });
    assert_eq!(status.summary(), GitSummary::CONFLICT);
}

#[test]
fn file_status_summary_for_staged_modified() {
    let summary = StatusCode::Modified.index().summary();
    assert_eq!(summary.index, TrackedSummary::MODIFIED);
    assert_eq!(summary.worktree, TrackedSummary::UNCHANGED);
    assert_eq!(summary.count, 1);
    assert_eq!(summary.conflict, 0);
}

#[test]
fn file_status_summary_for_worktree_added() {
    let summary = StatusCode::Added.worktree().summary();
    assert_eq!(summary.index, TrackedSummary::UNCHANGED);
    assert_eq!(summary.worktree, TrackedSummary::ADDED);
    assert_eq!(summary.count, 1);
}

#[test]
fn file_status_summary_for_staged_and_worktree_deleted() {
    let summary = FileStatus::Tracked(TrackedStatus {
        index_status: StatusCode::Deleted,
        worktree_status: StatusCode::Deleted,
    })
    .summary();
    assert_eq!(summary.index, TrackedSummary::DELETED);
    assert_eq!(summary.worktree, TrackedSummary::DELETED);
    assert_eq!(summary.count, 1);
}

#[test]
fn file_status_summary_for_type_changed_counts_as_modified() {
    let summary = StatusCode::TypeChanged.index().summary();
    assert_eq!(summary.index, TrackedSummary::MODIFIED);
}

#[test]
fn file_status_summary_for_renamed_is_unchanged_counts() {
    let summary = StatusCode::Renamed.index().summary();
    assert_eq!(summary.index, TrackedSummary::UNCHANGED);
    assert_eq!(summary.count, 1);
}

#[test]
fn file_status_summary_for_unmodified_is_zero_counts() {
    let summary = StatusCode::Unmodified.index().summary();
    assert_eq!(summary.index, TrackedSummary::UNCHANGED);
    assert_eq!(summary.worktree, TrackedSummary::UNCHANGED);
    assert_eq!(summary.count, 1);
}

#[test]
fn tracked_summary_add_sums_all_counters() {
    let sum = TrackedSummary {
        added: 2,
        modified: 3,
        deleted: 4,
    } + TrackedSummary {
        added: 5,
        modified: 6,
        deleted: 7,
    };
    assert_eq!(
        sum,
        TrackedSummary {
            added: 7,
            modified: 9,
            deleted: 11,
        }
    );
}

#[test]
fn tracked_summary_add_assign_sums_all_counters() {
    let mut sum = TrackedSummary {
        added: 1,
        modified: 2,
        deleted: 3,
    };
    sum += TrackedSummary {
        added: 4,
        modified: 5,
        deleted: 6,
    };
    assert_eq!(
        sum,
        TrackedSummary {
            added: 5,
            modified: 7,
            deleted: 9,
        }
    );
}

#[test]
fn tracked_summary_sub_subtracts_all_counters() {
    let difference = TrackedSummary {
        added: 10,
        modified: 11,
        deleted: 12,
    } - TrackedSummary {
        added: 1,
        modified: 2,
        deleted: 3,
    };
    assert_eq!(
        difference,
        TrackedSummary {
            added: 9,
            modified: 9,
            deleted: 9,
        }
    );
}

#[test]
fn tracked_summary_unchanged_constant_is_zero() {
    assert_eq!(
        TrackedSummary::UNCHANGED,
        TrackedSummary {
            added: 0,
            modified: 0,
            deleted: 0,
        }
    );
}

#[test]
fn git_summary_add_sums_every_field() {
    let left = FileStatus::Untracked.summary();
    let right = StatusCode::Modified.index().summary();
    let sum = left + right;
    assert_eq!(sum.untracked, 1);
    assert_eq!(sum.index.modified, 1);
    assert_eq!(sum.count, 2);
}

#[test]
fn git_summary_add_assign_sums_every_field() {
    let mut sum = GitSummary::UNCHANGED;
    sum += GitSummary::CONFLICT;
    sum += GitSummary::UNTRACKED;
    assert_eq!(sum.conflict, 1);
    assert_eq!(sum.untracked, 1);
    assert_eq!(sum.count, 2);
}

#[test]
fn git_summary_sub_subtracts_every_field() {
    let sum = GitSummary::CONFLICT + GitSummary::UNTRACKED;
    let difference = sum - GitSummary::CONFLICT;
    assert_eq!(difference, GitSummary::UNTRACKED);
    let remaining = sum - GitSummary::UNTRACKED;
    assert_eq!(remaining, GitSummary::CONFLICT);
}

#[test]
fn git_summary_context_less_summary_adds() {
    use sum_tree::ContextLessSummary as _;

    let mut sum = GitSummary::zero();
    sum.add_summary(&GitSummary::UNTRACKED);
    sum.add_summary(&GitSummary::CONFLICT);
    assert_eq!(sum.untracked, 1);
    assert_eq!(sum.conflict, 1);
    assert_eq!(sum.count, 2);
}

#[test]
fn file_status_converts_into_git_summary() {
    let summary: GitSummary = FileStatus::Untracked.into();
    assert_eq!(summary, GitSummary::UNTRACKED);
}

#[test]
fn status_code_index_builds_expected_file_status() {
    let status = StatusCode::Copied.index();
    assert_eq!(
        status,
        FileStatus::Tracked(TrackedStatus {
            index_status: StatusCode::Copied,
            worktree_status: StatusCode::Unmodified,
        })
    );
}

#[test]
fn status_code_worktree_builds_expected_file_status() {
    let status = StatusCode::Deleted.worktree();
    assert_eq!(
        status,
        FileStatus::Tracked(TrackedStatus {
            index_status: StatusCode::Unmodified,
            worktree_status: StatusCode::Deleted,
        })
    );
}

#[test]
fn file_status_serializes_and_deserializes_tracked() {
    let status = FileStatus::Tracked(TrackedStatus {
        index_status: StatusCode::Added,
        worktree_status: StatusCode::Modified,
    });
    let json = serde_json::to_string(&status).unwrap();
    let decoded: FileStatus = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, status);
}

#[test]
fn file_status_serializes_and_deserializes_unmerged() {
    let status = FileStatus::Unmerged(UnmergedStatus {
        first_head: UnmergedStatusCode::Deleted,
        second_head: UnmergedStatusCode::Updated,
    });
    let json = serde_json::to_string(&status).unwrap();
    let decoded: FileStatus = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, status);
}

#[test]
fn status_code_serializes_and_deserializes_each_variant() {
    for code in [
        StatusCode::Modified,
        StatusCode::TypeChanged,
        StatusCode::Added,
        StatusCode::Deleted,
        StatusCode::Renamed,
        StatusCode::Copied,
        StatusCode::Unmodified,
    ] {
        let json = serde_json::to_string(&code).unwrap();
        let decoded: StatusCode = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, code);
    }
}

#[test]
fn tree_diff_parses_added_modified_and_deleted() {
    let input = concat!(
        ":000000 100644 0000000000000000000000000000000000000000 aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa A\0added.rs\0",
        ":100644 100644 bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb cccccccccccccccccccccccccccccccccccccccc M\0modified.rs\0",
        ":100644 000000 dddddddddddddddddddddddddddddddddddddddd 0000000000000000000000000000000000000000 D\0deleted.rs\0",
    );
    let diff: TreeDiff = input.parse().unwrap();
    assert_eq!(diff.entries.len(), 3);
    assert_eq!(
        diff.entries.get(&RepoPath::new("added.rs").unwrap()),
        Some(&TreeDiffStatus::Added)
    );
    assert_eq!(
        diff.entries.get(&RepoPath::new("modified.rs").unwrap()),
        Some(&TreeDiffStatus::Modified {
            old: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".parse().unwrap(),
        })
    );
    assert_eq!(
        diff.entries.get(&RepoPath::new("deleted.rs").unwrap()),
        Some(&TreeDiffStatus::Deleted {
            old: "dddddddddddddddddddddddddddddddddddddddd".parse().unwrap(),
        })
    );
}

#[test]
fn tree_diff_ignores_rename_and_copy_statuses() {
    let input = concat!(
        ":100644 100644 aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb R\0renamed.rs\0",
        ":100644 100644 cccccccccccccccccccccccccccccccccccccccc dddddddddddddddddddddddddddddddddddddddd C\0copied.rs\0",
    );
    let diff: TreeDiff = input.parse().unwrap();
    assert!(diff.entries.is_empty());
}

#[test]
fn tree_diff_rejects_missing_status() {
    let input = ":100644 100644 aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\0file.rs\0";
    assert!(input.parse::<TreeDiff>().is_err());
}

#[test]
fn tree_diff_rejects_invalid_old_oid() {
    let input = ":100644 100644 not-an-oid bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb M\0file.rs\0";
    assert!(input.parse::<TreeDiff>().is_err());
}

#[test]
fn tree_diff_rejects_unknown_status_letter() {
    let input = ":100644 100644 aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb X\0file.rs\0";
    assert!(input.parse::<TreeDiff>().is_err());
}

#[test]
fn tree_diff_empty_input_is_empty() {
    assert!(
        String::new()
            .parse::<TreeDiff>()
            .unwrap()
            .entries
            .is_empty()
    );
}

#[test]
fn tree_diff_ignores_trailing_unpaired_fields() {
    let input = ":100644";
    assert!(input.parse::<TreeDiff>().unwrap().entries.is_empty());
}

#[test]
fn tree_diff_multiline_status_requires_single_char() {
    let input = ":100644 100644 aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb MM\0file.rs\0";
    assert!(input.parse::<TreeDiff>().is_err());
}

#[test]
fn parse_numstat_parses_multiple_entries_with_spaces_in_path() {
    let stat = parse_numstat("1\t2\tdir/file with space.txt\n3\t4\tother.rs");
    assert_eq!(stat.entries.len(), 2);
    let by_path = |path: &str| {
        stat.entries
            .iter()
            .find(|(candidate, _)| candidate.as_unix_str() == path)
            .map(|(_, value)| *value)
    };
    assert_eq!(
        by_path("dir/file with space.txt"),
        Some(DiffStat {
            added: 1,
            deleted: 2
        })
    );
    assert_eq!(
        by_path("other.rs"),
        Some(DiffStat {
            added: 3,
            deleted: 4
        })
    );
}

#[test]
fn parse_numstat_sorts_entries_by_path() {
    let stat = parse_numstat("1\t1\tz.rs\n2\t2\ta.rs\n3\t3\tm.rs");
    let paths: Vec<_> = stat
        .entries
        .iter()
        .map(|(path, _)| path.as_unix_str())
        .collect();
    assert_eq!(paths, ["a.rs", "m.rs", "z.rs"]);
}

#[test]
fn parse_numstat_deduplicates_repeated_paths() {
    let stat = parse_numstat("1\t2\tsame.rs\n1\t2\tsame.rs\n");
    assert_eq!(stat.entries.len(), 1);
    assert_eq!(
        stat.entries[0].1,
        DiffStat {
            added: 1,
            deleted: 2
        }
    );
}

#[test]
fn parse_numstat_skips_negative_numbers() {
    let stat = parse_numstat("-1\t2\tfile.rs\n3\t4\tgood.rs\n");
    assert_eq!(stat.entries.len(), 1);
    assert_eq!(stat.entries[0].0, RepoPath::new("good.rs").unwrap());
}

#[test]
fn parse_numstat_skips_overflowing_numbers() {
    let stat = parse_numstat("999999999999999999999999\t1\tbig.rs\n");
    assert!(stat.entries.is_empty());
}

#[test]
fn parse_numstat_trims_surrounding_whitespace() {
    let stat = parse_numstat("  5\t6\tpath.rs  \n");
    assert_eq!(stat.entries.len(), 1);
    assert_eq!(
        stat.entries[0].1,
        DiffStat {
            added: 5,
            deleted: 6
        }
    );
}

#[test]
fn parse_numstat_handles_crlf_lines() {
    let stat = parse_numstat("7\t8\tpath.rs\r\n");
    assert_eq!(stat.entries.len(), 1);
    assert_eq!(stat.entries[0].0, RepoPath::new("path.rs").unwrap());
}

#[test]
fn parse_numstat_skips_missing_path() {
    let stat = parse_numstat("1\t2\t\n3\t4\n5\t6\tvalid.rs\n");
    assert_eq!(stat.entries.len(), 1);
    assert_eq!(stat.entries[0].0, RepoPath::new("valid.rs").unwrap());
}

#[test]
fn parse_numstat_ignores_whitespace_only_lines() {
    let stat = parse_numstat("   \n\t\t\n1\t2\tok.rs\n");
    assert_eq!(stat.entries.len(), 1);
}

#[test]
fn parse_numstat_keeps_tabs_in_path_after_third_field() {
    let stat = parse_numstat("1\t2\tdir\tname.rs\n");
    assert_eq!(stat.entries.len(), 1);
    assert_eq!(stat.entries[0].0, RepoPath::new("dir\tname.rs").unwrap());
}

#[test]
fn diff_stat_equality_distinguishes_counts() {
    let default = DiffStat::default();
    assert_eq!(
        default,
        DiffStat {
            added: 0,
            deleted: 0
        }
    );
    assert_ne!(
        DiffStat {
            added: 1,
            deleted: 2
        },
        DiffStat {
            added: 2,
            deleted: 1
        }
    );
}

#[test]
fn tree_diff_status_clone_and_equality() {
    let status = TreeDiffStatus::Modified {
        old: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".parse().unwrap(),
    };
    assert_eq!(status.clone(), status);
}

#[test]
fn git_status_clone_preserves_entries() {
    let status: GitStatus = "M  file.rs\0?? other.rs\0".parse().unwrap();
    let cloned = status.clone();
    assert_eq!(cloned.entries.len(), 2);
    assert_eq!(cloned.entries[0], status.entries[0]);
    assert_eq!(cloned.entries[1], status.entries[1]);
}

#[test]
fn file_status_hash_distinguishes_variants() {
    use std::collections::HashSet;

    let mut set = HashSet::new();
    set.insert(FileStatus::Untracked);
    set.insert(FileStatus::Ignored);
    set.insert(StatusCode::Modified.index());
    set.insert(StatusCode::Modified.worktree());
    assert_eq!(set.len(), 4);
    set.insert(StatusCode::Modified.index());
    assert_eq!(set.len(), 4);
}

#[test]
fn tracked_status_from_impl_matches_variant() {
    let tracked = TrackedStatus {
        index_status: StatusCode::Added,
        worktree_status: StatusCode::Unmodified,
    };
    assert_eq!(FileStatus::from(tracked), FileStatus::Tracked(tracked));
}

#[test]
fn unmerged_status_from_impl_matches_variant() {
    let unmerged = UnmergedStatus {
        first_head: UnmergedStatusCode::Added,
        second_head: UnmergedStatusCode::Deleted,
    };
    assert_eq!(FileStatus::from(unmerged), FileStatus::Unmerged(unmerged));
}

#[test]
fn parse_numstat_handles_many_entries_in_order() {
    let input = (0..50)
        .map(|index| format!("{}\t{}\tfile{:03}.rs", index, index + 1, 49 - index))
        .collect::<Vec<_>>()
        .join("\n");
    let stat = parse_numstat(&input);
    assert_eq!(stat.entries.len(), 50);
    assert_eq!(stat.entries[0].0.as_unix_str(), "file000.rs");
    assert_eq!(stat.entries[49].0.as_unix_str(), "file049.rs");
}

#[test]
fn parse_numstat_empty_output_has_no_entries() {
    assert!(parse_numstat("").entries.is_empty());
    assert!(parse_numstat("\n\r\n\t").entries.is_empty());
}

#[test]
fn status_sorts_tracked_and_unmerged_entries_together() {
    let status: GitStatus = "UU b.txt\0 M a.txt\0?? c.txt\0".parse().unwrap();
    let paths: Vec<_> = status
        .entries
        .iter()
        .map(|(path, _)| path.as_unix_str())
        .collect();
    assert_eq!(paths, ["a.txt", "b.txt", "c.txt"]);
    assert!(status.entries[1].1.is_conflicted());
    assert!(status.entries[2].1.is_untracked());
}
