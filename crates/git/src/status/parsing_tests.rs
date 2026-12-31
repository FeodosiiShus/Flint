use super::*;

#[test]
fn every_status_letter_is_read_for_the_index_and_the_worktree() {
    use StageStatus::{PartiallyStaged, Staged, Unstaged};
    use StatusCode::{Added, Copied, Deleted, Modified, Renamed, TypeChanged, Unmodified};

    for (code, index_status, worktree_status, staging) in [
        (" M", Unmodified, Modified, Unstaged),
        ("M ", Modified, Unmodified, Staged),
        ("TA", TypeChanged, Added, PartiallyStaged),
        ("AT", Added, TypeChanged, PartiallyStaged),
        ("DR", Deleted, Renamed, PartiallyStaged),
        ("RC", Renamed, Copied, PartiallyStaged),
        ("CD", Copied, Deleted, PartiallyStaged),
    ] {
        let status: GitStatus = format!("{code} dir/a file\0").parse().unwrap();
        let expected = FileStatus::Tracked(TrackedStatus {
            index_status,
            worktree_status,
        });
        assert_eq!(
            status.entries.as_ref(),
            [(RepoPath::new("dir/a file").unwrap(), expected)],
            "{code:?}"
        );
        assert_eq!(expected.staging(), staging, "{code:?}");
    }
}

#[test]
fn entries_are_sorted_merged_and_unreadable_ones_are_skipped() {
    let recreated = FileStatus::Tracked(TrackedStatus {
        index_status: StatusCode::Deleted,
        worktree_status: StatusCode::Added,
    });
    let modified = StatusCode::Modified.worktree();
    for (input, expected) in [
        (
            " M c\0?? b\0!! a\0",
            &[
                ("a", FileStatus::Ignored),
                ("b", FileStatus::Untracked),
                ("c", modified),
            ][..],
        ),
        ("D  a\0?? a\0", &[("a", recreated)]),
        ("?? a\0D  a\0", &[("a", recreated)]),
        ("\0?? dir/\0M\tb\0 M a\0\0", &[("a", modified)]),
        ("GG a\0MG a\0?M a\0M? a\0!M a\0UG a\0GU a\0U? a\0", &[]),
    ] {
        let status: GitStatus = input.parse().unwrap();
        let entries = status
            .entries
            .iter()
            .map(|(path, status)| (path.as_unix_str(), *status))
            .collect::<Vec<_>>();
        assert_eq!(entries, expected, "{input:?}");
    }
}

#[test]
fn stage_status_tells_what_is_in_the_index_and_in_the_worktree() {
    for (stage, has_staged, has_unstaged, checkbox) in [
        (StageStatus::Staged, true, false, Some(true)),
        (StageStatus::Unstaged, false, true, Some(false)),
        (StageStatus::PartiallyStaged, true, true, None),
    ] {
        assert_eq!(stage.has_staged(), has_staged, "{stage:?}");
        assert_eq!(stage.has_unstaged(), has_unstaged, "{stage:?}");
        assert_eq!(stage.is_fully_staged(), !has_unstaged, "{stage:?}");
        assert_eq!(stage.is_fully_unstaged(), !has_staged, "{stage:?}");
        assert_eq!(stage.as_bool(), checkbox, "{stage:?}");
    }
}

#[test]
fn a_status_is_modified_created_or_deleted_on_either_side() {
    use StatusCode::{Added, Copied, Deleted, Modified, Renamed, TypeChanged};

    let recreated = FileStatus::Tracked(TrackedStatus {
        index_status: Deleted,
        worktree_status: Added,
    });
    for (status, modified, created, deleted) in [
        (Modified.index(), true, false, false),
        (Modified.worktree(), true, false, false),
        (Added.index(), false, true, false),
        (Added.worktree(), false, true, false),
        (Deleted.index(), false, false, true),
        (Deleted.worktree(), false, false, true),
        (recreated, false, true, false),
        (FileStatus::Untracked, false, true, false),
        (FileStatus::Ignored, false, false, false),
        (TypeChanged.worktree(), false, false, false),
        (Renamed.index(), false, false, false),
        (Copied.worktree(), false, false, false),
    ] {
        assert_eq!(status.is_modified(), modified, "{status:?}");
        assert_eq!(status.is_created(), created, "{status:?}");
        assert_eq!(status.is_deleted(), deleted, "{status:?}");
        let has_changes = modified || created || deleted;
        assert_eq!(status.has_changes(), has_changes, "{status:?}");
        assert_eq!(status.is_ignored(), status == FileStatus::Ignored);
        assert_eq!(status.is_untracked(), status == FileStatus::Untracked);
    }
}

#[test]
fn summaries_count_each_side_and_can_be_added_and_taken_away() {
    let staged = StatusCode::TypeChanged.index().summary();
    assert_eq!(staged.index, TrackedSummary::MODIFIED);
    assert_eq!(staged.worktree, TrackedSummary::UNCHANGED);
    assert_eq!(
        StatusCode::Renamed.index().summary(),
        GitSummary {
            count: 1,
            ..GitSummary::UNCHANGED
        }
    );

    let both_sides = FileStatus::Tracked(TrackedStatus {
        index_status: StatusCode::Added,
        worktree_status: StatusCode::Deleted,
    })
    .summary();
    let others = GitSummary::CONFLICT + GitSummary::UNTRACKED;
    let total = others + both_sides + staged;
    assert_eq!(
        total,
        GitSummary {
            index: TrackedSummary {
                added: 1,
                modified: 1,
                deleted: 0
            },
            worktree: TrackedSummary::DELETED,
            conflict: 1,
            untracked: 1,
            count: 4,
        }
    );
    assert_eq!(total - both_sides - staged, others);

    let counts = |added, modified, deleted| TrackedSummary {
        added,
        modified,
        deleted,
    };
    assert_eq!(counts(3, 4, 5) + counts(3, 4, 5), counts(6, 8, 10));
}

#[test]
fn tree_diff_skips_renames_and_rejects_broken_records() {
    let old = "a".repeat(40);
    let new = "b".repeat(40);
    for status in ["R", "C"] {
        let diff: TreeDiff = format!(":100644 100644 {old} {new} {status}\0file\0")
            .parse()
            .unwrap();
        assert!(diff.entries.is_empty(), "{status}");
    }
    for metadata in [
        format!(":100644 100644 {old} {new}"),
        format!(":100644 100644 not-an-oid {new} M"),
        format!(":100644 100644 {old} {new} X"),
        format!(":100644 100644 {old} {new} MM"),
    ] {
        assert!(
            format!("{metadata}\0file\0").parse::<TreeDiff>().is_err(),
            "{metadata}"
        );
    }
}

#[test]
fn numstat_entries_are_sorted_without_repeats_and_keep_tabs_in_names() {
    let stat = parse_numstat("3\t4\tz\r\n1\t2\tdir\tname\n1\t2\tdir\tname\n");
    let entries = stat
        .entries
        .iter()
        .map(|(path, stat)| (path.as_unix_str(), stat.added, stat.deleted))
        .collect::<Vec<_>>();
    assert_eq!(entries, [("dir\tname", 1, 2), ("z", 3, 4)]);
}

#[test]
fn status_entries_that_are_too_short_or_cut_in_a_character_are_skipped() {
    let modified = StatusCode::Modified.worktree();
    for (input, expected) in [
        (" M a\0", &[("a", modified)][..]),
        ("M a\0 M a\0", &[("a", modified)][..]),
        (" M\0 M a\0", &[("a", modified)][..]),
        ("é a\0 M a\0", &[("a", modified)][..]),
        ("éé\0 M файл 😀.txt\0", &[("файл 😀.txt", modified)][..]),
    ] {
        let status: GitStatus = input.parse().unwrap();
        let entries = status
            .entries
            .iter()
            .map(|(path, status)| (path.as_unix_str(), *status))
            .collect::<Vec<_>>();
        assert_eq!(entries, expected, "{input:?}");
    }
}
