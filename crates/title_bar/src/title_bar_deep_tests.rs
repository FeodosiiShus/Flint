use super::*;
use git::repository::RepositoryOperation;
use git::status::{GitSummary, TrackedSummary};
use gpui::SharedString;
use std::path::Path;

fn shared(text: &str) -> SharedString {
    SharedString::from(text.to_string())
}

fn summary(
    index: TrackedSummary,
    worktree: TrackedSummary,
    conflict: usize,
    untracked: usize,
) -> GitSummary {
    GitSummary {
        index,
        worktree,
        conflict,
        untracked,
        count: 0,
    }
}

fn tracked(added: usize, modified: usize, deleted: usize) -> TrackedSummary {
    TrackedSummary {
        added,
        modified,
        deleted,
    }
}

macro_rules! separator_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(project_tab_separators($input), $expected.to_vec());
        }
    };
}

separator_case!(separators_empty_slice, &[], &[] as &[bool]);
separator_case!(separators_one_hidden, &[false], &[false]);
separator_case!(separators_one_highlighted, &[true], &[false]);
separator_case!(separators_two_hidden, &[false, false], &[true, false]);
separator_case!(separators_two_first_active, &[true, false], &[false, false]);
separator_case!(
    separators_two_second_active,
    &[false, true],
    &[false, false]
);
separator_case!(
    separators_three_all_active,
    &[true, true, true],
    &[false, false, false]
);
separator_case!(
    separators_three_middle_active,
    &[false, true, false],
    &[false, false, false]
);
separator_case!(
    separators_three_left_active,
    &[true, false, false],
    &[false, true, false]
);
separator_case!(
    separators_three_right_active,
    &[false, false, true],
    &[true, false, false]
);
separator_case!(
    separators_four_middle_pair_active,
    &[false, true, true, false],
    &[false, false, false, false]
);
separator_case!(
    separators_four_ends_active,
    &[true, false, false, true],
    &[false, true, false, false]
);
separator_case!(
    separators_four_all_hidden,
    &[false, false, false, false],
    &[true, true, true, false]
);
separator_case!(
    separators_five_alternating,
    &[false, true, false, true, false],
    &[false, false, false, false, false]
);
separator_case!(
    separators_five_first_plain_rest_highlighted,
    &[false, true, true, true, true],
    &[false, false, false, false, false]
);
separator_case!(
    separators_five_only_last_hidden,
    &[true, true, true, true, false],
    &[false, false, false, false, false]
);
separator_case!(
    separators_six_alternating,
    &[false, true, false, true, false, true],
    &[false, false, false, false, false, false]
);
separator_case!(
    separators_six_all_hidden,
    &[false, false, false, false, false, false],
    &[true, true, true, true, true, false]
);
separator_case!(
    separators_seven_highlighted_edges,
    &[true, false, false, false, false, false, true],
    &[false, true, true, true, true, false, false]
);
separator_case!(
    separators_seven_all_hidden,
    &[false, false, false, false, false, false, false],
    &[true, true, true, true, true, true, false]
);

#[test]
fn separators_are_never_drawn_after_the_last_tab() {
    for count in 0..12 {
        let hidden = vec![false; count];
        let separators = project_tab_separators(&hidden);
        assert_eq!(separators.len(), count);
        if count > 0 {
            assert!(!separators[count - 1]);
        }
    }
}

#[test]
fn separators_only_follow_two_unhighlighted_neighbours() {
    for count in 0..10usize {
        for mask in 0..(1u32 << count.min(6)) {
            let highlighted: Vec<bool> = (0..count).map(|ix| (mask >> ix) & 1 == 1).collect();
            let separators = project_tab_separators(&highlighted);
            for index in 0..count.saturating_sub(1) {
                assert_eq!(
                    separators[index],
                    !highlighted[index] && !highlighted[index + 1],
                    "index {index} of {highlighted:?}"
                );
            }
        }
    }
}

macro_rules! icon_case {
    ($name:ident, $status:expr, $expected_icon:expr, $expected_color:expr) => {
        #[test]
        fn $name() {
            let (icon, color) = branch_status_icon($status, Color::Accent);
            assert_eq!(icon, $expected_icon);
            assert_eq!(color, $expected_color);
        }
    };
}

icon_case!(
    icon_conflict_only,
    summary(TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED, 1, 0),
    IconName::Warning,
    Color::VersionControlConflict
);
icon_case!(
    icon_conflict_beats_everything,
    summary(tracked(1, 1, 1), tracked(1, 1, 1), 1, 1),
    IconName::Warning,
    Color::VersionControlConflict
);
icon_case!(
    icon_index_modified_only,
    summary(tracked(0, 1, 0), TrackedSummary::UNCHANGED, 0, 0),
    IconName::SquareDot,
    Color::VersionControlModified
);
icon_case!(
    icon_worktree_modified_only,
    summary(TrackedSummary::UNCHANGED, tracked(0, 1, 0), 0, 0),
    IconName::SquareDot,
    Color::VersionControlModified
);
icon_case!(
    icon_index_and_worktree_modified,
    summary(tracked(0, 1, 0), tracked(0, 2, 0), 0, 0),
    IconName::SquareDot,
    Color::VersionControlModified
);
icon_case!(
    icon_index_added_only,
    summary(tracked(1, 0, 0), TrackedSummary::UNCHANGED, 0, 0),
    IconName::SquarePlus,
    Color::VersionControlAdded
);
icon_case!(
    icon_worktree_added_only,
    summary(TrackedSummary::UNCHANGED, tracked(2, 0, 0), 0, 0),
    IconName::SquarePlus,
    Color::VersionControlAdded
);
icon_case!(
    icon_untracked_only,
    summary(TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED, 0, 3),
    IconName::SquarePlus,
    Color::VersionControlAdded
);
icon_case!(
    icon_untracked_beats_deleted,
    summary(tracked(0, 0, 1), TrackedSummary::UNCHANGED, 0, 1),
    IconName::SquarePlus,
    Color::VersionControlAdded
);
icon_case!(
    icon_index_deleted_only,
    summary(tracked(0, 0, 1), TrackedSummary::UNCHANGED, 0, 0),
    IconName::SquareMinus,
    Color::VersionControlDeleted
);
icon_case!(
    icon_worktree_deleted_only,
    summary(TrackedSummary::UNCHANGED, tracked(0, 0, 1), 0, 0),
    IconName::SquareMinus,
    Color::VersionControlDeleted
);
icon_case!(
    icon_added_beats_deleted,
    summary(tracked(1, 0, 1), TrackedSummary::UNCHANGED, 0, 0),
    IconName::SquarePlus,
    Color::VersionControlAdded
);
icon_case!(
    icon_modified_beats_added,
    summary(tracked(1, 1, 0), TrackedSummary::UNCHANGED, 0, 0),
    IconName::SquareDot,
    Color::VersionControlModified
);
icon_case!(
    icon_modified_beats_untracked,
    summary(TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED, 0, 1),
    IconName::SquarePlus,
    Color::VersionControlAdded
);
icon_case!(
    icon_clean_with_accent,
    summary(TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED, 0, 0),
    IconName::GitBranch,
    Color::Accent
);

#[test]
fn clean_branch_icon_keeps_the_callers_clean_colour() {
    let (icon, color) = branch_status_icon(
        summary(TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED, 0, 0),
        Color::Success,
    );
    assert_eq!(icon, IconName::GitBranch);
    assert_eq!(color, Color::Success);
}

macro_rules! reusable_case {
    ($name:ident, $lookup_sha:expr, $lookup_tag:expr, $head_sha:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let lookup = Some(HeadTagLookup {
                head_sha: $lookup_sha.map(shared),
                tag: $lookup_tag.map(shared),
            });
            let head_sha = $head_sha.map(shared);
            let expected_lookup: Option<Option<&str>> = $expected;
            let expected = expected_lookup.map(|outer| outer.map(shared));
            assert_eq!(
                reusable_head_tag(lookup.as_ref(), head_sha.as_ref()),
                expected
            );
        }
    };
}

reusable_case!(
    reusable_missing_lookup_is_none,
    None,
    None,
    Some("abc"),
    None
);
reusable_case!(
    reusable_matching_sha_with_tag,
    Some("abc"),
    Some("v1"),
    Some("abc"),
    Some(Some("v1"))
);
reusable_case!(
    reusable_matching_sha_without_tag,
    Some("abc"),
    None,
    Some("abc"),
    Some(None)
);
reusable_case!(
    reusable_matching_sha_and_absent_head,
    Some("abc"),
    Some("v1"),
    None,
    None
);
reusable_case!(
    reusable_absent_sha_matches_absent_head,
    None,
    Some("v1"),
    None,
    Some(Some("v1"))
);
reusable_case!(
    reusable_mismatched_sha_needs_lookup,
    Some("abc"),
    Some("v1"),
    Some("def"),
    None
);
reusable_case!(
    reusable_absent_lookup_sha_with_head,
    None,
    Some("v1"),
    Some("abc"),
    None
);
reusable_case!(
    reusable_lookup_sha_with_absent_head,
    Some("abc"),
    Some("v1"),
    None,
    None
);
reusable_case!(
    reusable_absent_tag_and_same_sha,
    Some("abc"),
    None,
    Some("abc"),
    Some(None)
);

macro_rules! presentation_case {
    ($name:ident, $operation:expr, $branch:expr, $sha:expr, $tag:expr, $rebased:expr, $expected_text:expr, $expected_icon:expr, $expected_tooltip:expr) => {
        #[test]
        fn $name() {
            let operation: Option<RepositoryOperation> = $operation;
            let branch: Option<&str> = $branch;
            let short_sha: Option<&str> = $sha;
            let head_tag: Option<&str> = $tag;
            let rebased_branch: Option<&str> = $rebased;
            let state = RepositoryWidgetState {
                operation,
                head_tag: head_tag.map(shared),
                rebased_branch: rebased_branch.map(shared),
            };
            let actual = branch_widget_presentation(branch, short_sha, &state);
            let expected_text: Option<&str> = $expected_text;
            match expected_text {
                Some(text) => {
                    let presentation = actual.expect("expected a branch widget presentation");
                    assert_eq!(presentation.text, text);
                    assert_eq!(presentation.icon, $expected_icon);
                    assert_eq!(presentation.tooltip, $expected_tooltip);
                }
                None => assert!(actual.is_none()),
            }
        }
    };
}

presentation_case!(
    presentation_branch_main,
    None,
    Some("main"),
    None,
    None,
    None,
    Some("main"),
    BranchWidgetIcon::Branch,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_branch_feature,
    None,
    Some("feature/login"),
    None,
    None,
    None,
    Some("feature/login"),
    BranchWidgetIcon::Branch,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_branch_empty_name,
    None,
    Some(""),
    None,
    None,
    None,
    Some(""),
    BranchWidgetIcon::Branch,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_branch_wins_over_tag,
    None,
    Some("main"),
    None,
    Some("v1.0"),
    None,
    Some("main"),
    BranchWidgetIcon::Branch,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_tag_detached_head,
    None,
    None,
    None,
    Some("v1.0"),
    None,
    Some("v1.0"),
    BranchWidgetIcon::Tag,
    BranchWidgetTooltip::DetachedHead
);
presentation_case!(
    presentation_tag_wins_over_sha,
    None,
    None,
    Some("abc12345"),
    Some("v1.0"),
    None,
    Some("v1.0"),
    BranchWidgetIcon::Tag,
    BranchWidgetTooltip::DetachedHead
);
presentation_case!(
    presentation_empty_tag_detached_head,
    None,
    None,
    Some("abc12345"),
    Some(""),
    None,
    Some(""),
    BranchWidgetIcon::Tag,
    BranchWidgetTooltip::DetachedHead
);
presentation_case!(
    presentation_sha_detached_head,
    None,
    None,
    Some("abc12345"),
    None,
    None,
    Some("abc12345"),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::DetachedHead
);
presentation_case!(
    presentation_no_source_is_none,
    None,
    None,
    None,
    None,
    None,
    None,
    BranchWidgetIcon::Branch,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_branch_ignores_rebased_when_clean,
    None,
    Some("main"),
    None,
    None,
    Some("develop"),
    Some("main"),
    BranchWidgetIcon::Branch,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_merge_branch,
    Some(RepositoryOperation::Merge),
    Some("main"),
    None,
    None,
    Some("develop"),
    Some("Merging main"),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_merge_uses_sha_when_detached,
    Some(RepositoryOperation::Merge),
    None,
    Some("abc12345"),
    None,
    None,
    Some("Merging abc12345"),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::DetachedHead
);
presentation_case!(
    presentation_merge_needs_a_name,
    Some(RepositoryOperation::Merge),
    None,
    None,
    Some("v1"),
    Some("develop"),
    None,
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_merge_ignores_rebased_branch,
    Some(RepositoryOperation::Merge),
    None,
    None,
    None,
    Some("develop"),
    None,
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_rebase_branch,
    Some(RepositoryOperation::Rebase),
    Some("feature"),
    None,
    None,
    Some("develop"),
    Some("Rebasing feature"),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::RebaseInProgress
);
presentation_case!(
    presentation_rebase_uses_rebased_branch,
    Some(RepositoryOperation::Rebase),
    None,
    Some("abc12345"),
    None,
    Some("develop"),
    Some("Rebasing develop"),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::RebaseInProgress
);
presentation_case!(
    presentation_rebase_uses_sha_without_rebased,
    Some(RepositoryOperation::Rebase),
    None,
    Some("abc12345"),
    None,
    None,
    Some("Rebasing abc12345"),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::RebaseInProgress
);
presentation_case!(
    presentation_rebase_without_name,
    Some(RepositoryOperation::Rebase),
    None,
    None,
    Some("v1"),
    None,
    None,
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::RebaseInProgress
);
presentation_case!(
    presentation_rebase_branch_wins_over_rebased,
    Some(RepositoryOperation::Rebase),
    Some("main"),
    None,
    None,
    Some("develop"),
    Some("Rebasing main"),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::RebaseInProgress
);
presentation_case!(
    presentation_cherry_pick_branch,
    Some(RepositoryOperation::CherryPick),
    Some("main"),
    None,
    None,
    None,
    Some("Cherry-picking in main"),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_cherry_pick_sha_detached,
    Some(RepositoryOperation::CherryPick),
    None,
    Some("abc12345"),
    None,
    None,
    Some("Cherry-picking in abc12345"),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::DetachedHead
);
presentation_case!(
    presentation_cherry_pick_ignores_rebased,
    Some(RepositoryOperation::CherryPick),
    None,
    Some("abc12345"),
    None,
    Some("develop"),
    Some("Cherry-picking in abc12345"),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::DetachedHead
);
presentation_case!(
    presentation_cherry_pick_without_name,
    Some(RepositoryOperation::CherryPick),
    None,
    None,
    Some("v1"),
    Some("develop"),
    None,
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_revert_branch,
    Some(RepositoryOperation::Revert),
    Some("main"),
    None,
    None,
    None,
    Some("Reverting in main"),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_revert_sha_detached,
    Some(RepositoryOperation::Revert),
    None,
    Some("abc12345"),
    None,
    None,
    Some("Reverting in abc12345"),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::DetachedHead
);
presentation_case!(
    presentation_revert_without_name,
    Some(RepositoryOperation::Revert),
    None,
    None,
    Some("v1"),
    Some("develop"),
    None,
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_operation_ignores_head_tag,
    Some(RepositoryOperation::Merge),
    None,
    Some("abc12345"),
    Some("v1"),
    None,
    Some("Merging abc12345"),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::DetachedHead
);
presentation_case!(
    presentation_branch_empty_with_operation,
    Some(RepositoryOperation::Merge),
    Some(""),
    None,
    None,
    None,
    Some("Merging "),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::Branch
);
presentation_case!(
    presentation_rebase_empty_branch_keeps_rebase_tooltip,
    Some(RepositoryOperation::Rebase),
    Some(""),
    None,
    None,
    Some("develop"),
    Some("Rebasing "),
    BranchWidgetIcon::Warning,
    BranchWidgetTooltip::RebaseInProgress
);
presentation_case!(
    presentation_clean_empty_tag,
    None,
    None,
    None,
    Some(""),
    None,
    Some(""),
    BranchWidgetIcon::Tag,
    BranchWidgetTooltip::DetachedHead
);

#[test]
fn presentation_truncates_long_branch_names_through_the_git_utility() {
    let long_branch = "feature/".to_string() + &"a".repeat(120);
    let expected_text = git_ui_core::truncate_branch_name(&long_branch, MAX_BRANCH_NAME_LENGTH);
    let state = RepositoryWidgetState::default();
    let presentation = branch_widget_presentation(Some(&long_branch), None, &state).unwrap();
    assert_eq!(presentation.text, expected_text);
    assert!(presentation.text.chars().count() <= MAX_BRANCH_NAME_LENGTH);
    assert_eq!(MAX_BRANCH_NAME_LENGTH, 80);
}

#[test]
fn presentation_truncates_long_head_tags() {
    let long_tag = "v".repeat(120);
    let expected_text = git_ui_core::truncate_branch_name(&long_tag, MAX_BRANCH_NAME_LENGTH);
    let state = RepositoryWidgetState {
        head_tag: Some(shared(&long_tag)),
        ..Default::default()
    };
    let presentation = branch_widget_presentation(None, None, &state).unwrap();
    assert_eq!(presentation.text, expected_text);
    assert!(presentation.text.chars().count() <= MAX_BRANCH_NAME_LENGTH);
}

#[test]
fn presentation_does_not_truncate_a_detached_short_sha() {
    let state = RepositoryWidgetState::default();
    let presentation = branch_widget_presentation(None, Some("0123456789abcdef"), &state).unwrap();
    assert_eq!(presentation.text, "0123456789abcdef");
}

macro_rules! worktree_label_case {
    ($name:ident, $label:expr, $creation:expr, $is_switch:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let label = shared($label);
            let creation = $creation.map(shared);
            assert_eq!(
                &*worktree_display_label(&label, creation.as_ref(), $is_switch),
                $expected
            );
        }
    };
}

worktree_label_case!(worktree_label_plain, "main", None, false, "main");
worktree_label_case!(
    worktree_label_plain_switch_flag_ignored,
    "main",
    None,
    true,
    "main"
);
worktree_label_case!(
    worktree_label_creating,
    "main",
    Some("feature"),
    false,
    "Creating feature…"
);
worktree_label_case!(
    worktree_label_switching,
    "main",
    Some("feature"),
    true,
    "Loading feature…"
);
worktree_label_case!(
    worktree_label_creating_empty_name,
    "main",
    Some(""),
    false,
    "Creating …"
);
worktree_label_case!(
    worktree_label_switching_empty_name,
    "main",
    Some(""),
    true,
    "Loading …"
);
worktree_label_case!(worktree_label_empty_plain, "", None, false, "");
worktree_label_case!(
    worktree_label_unicode_creating,
    "main",
    Some("новая"),
    false,
    "Creating новая…"
);

macro_rules! tooltip_title_case {
    ($name:ident, $branch:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(branch_widget_tooltip_title($branch), $expected);
        }
    };
}

tooltip_title_case!(tooltip_title_main, "main", "Git Branch: main");
tooltip_title_case!(
    tooltip_title_feature_slash,
    "feature/login",
    "Git Branch: feature/login"
);
tooltip_title_case!(tooltip_title_empty, "", "Git Branch: ");
tooltip_title_case!(tooltip_title_spaces, "my branch", "Git Branch: my branch");
tooltip_title_case!(tooltip_title_unicode, "ветка", "Git Branch: ветка");

macro_rules! tooltip_meta_case {
    ($name:ident, $root:expr, $incoming:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(branch_widget_tooltip_meta($root, $incoming), $expected);
        }
    };
}

tooltip_meta_case!(tooltip_meta_empty, None, None, None);
tooltip_meta_case!(
    tooltip_meta_root,
    Some("repo"),
    None,
    Some("Root: repo".to_string())
);
tooltip_meta_case!(
    tooltip_meta_incoming,
    None,
    Some("1 incoming commit"),
    Some("1 incoming commit".to_string())
);
tooltip_meta_case!(
    tooltip_meta_both,
    Some("repo"),
    Some("2 incoming and 3 outgoing commits"),
    Some("Root: repo\n2 incoming and 3 outgoing commits".to_string())
);
tooltip_meta_case!(
    tooltip_meta_empty_root,
    Some(""),
    None,
    Some("Root: ".to_string())
);
tooltip_meta_case!(
    tooltip_meta_empty_incoming,
    None,
    Some(""),
    Some("".to_string())
);
tooltip_meta_case!(
    tooltip_meta_incoming_after_empty_root,
    Some(""),
    Some("1 outgoing commit"),
    Some("Root: \n1 outgoing commit".to_string())
);
tooltip_meta_case!(
    tooltip_meta_unicode_root,
    Some("проект"),
    None,
    Some("Root: проект".to_string())
);

macro_rules! tooltip_text_case {
    ($name:ident, $tooltip:expr, $branch:expr, $root:expr, $incoming:expr, $expected_title:expr, $expected_meta:expr) => {
        #[test]
        fn $name() {
            let (title, meta) = branch_widget_tooltip_text($tooltip, $branch, $root, $incoming);
            assert_eq!(title.as_ref(), $expected_title);
            assert_eq!(meta, $expected_meta);
        }
    };
}

tooltip_text_case!(
    tooltip_text_branch,
    BranchWidgetTooltip::Branch,
    Some("main"),
    None,
    None,
    "Git Branch: main",
    None
);
tooltip_text_case!(
    tooltip_text_branch_with_root,
    BranchWidgetTooltip::Branch,
    Some("main"),
    Some("repo"),
    None,
    "Git Branch: main",
    Some("Root: repo".to_string())
);
tooltip_text_case!(
    tooltip_text_branch_with_incoming,
    BranchWidgetTooltip::Branch,
    Some("main"),
    None,
    Some("1 incoming commit"),
    "Git Branch: main",
    Some("1 incoming commit".to_string())
);
tooltip_text_case!(
    tooltip_text_branch_with_both_meta,
    BranchWidgetTooltip::Branch,
    Some("main"),
    Some("repo"),
    Some("1 incoming commit"),
    "Git Branch: main",
    Some("Root: repo\n1 incoming commit".to_string())
);
tooltip_text_case!(
    tooltip_text_branch_without_name,
    BranchWidgetTooltip::Branch,
    None,
    Some("repo"),
    Some("1 incoming commit"),
    DETACHED_HEAD_TOOLTIP,
    None
);
tooltip_text_case!(
    tooltip_text_detached_head,
    BranchWidgetTooltip::DetachedHead,
    Some("main"),
    Some("repo"),
    Some("1 incoming commit"),
    DETACHED_HEAD_TOOLTIP,
    None
);
tooltip_text_case!(
    tooltip_text_detached_head_no_name,
    BranchWidgetTooltip::DetachedHead,
    None,
    None,
    None,
    DETACHED_HEAD_TOOLTIP,
    None
);
tooltip_text_case!(
    tooltip_text_rebase,
    BranchWidgetTooltip::RebaseInProgress,
    Some("main"),
    Some("repo"),
    Some("1 incoming commit"),
    REBASE_IN_PROGRESS_TOOLTIP,
    None
);
tooltip_text_case!(
    tooltip_text_rebase_without_name,
    BranchWidgetTooltip::RebaseInProgress,
    None,
    Some("repo"),
    None,
    REBASE_IN_PROGRESS_TOOLTIP,
    None
);
tooltip_text_case!(
    tooltip_text_empty_branch,
    BranchWidgetTooltip::Branch,
    Some(""),
    None,
    None,
    "Git Branch: ",
    None
);

macro_rules! in_out_case {
    ($name:ident, $incoming:expr, $outgoing:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(incoming_outgoing_tooltip($incoming, $outgoing), $expected);
        }
    };
}

in_out_case!(in_out_zero_zero, 0, 0, None);
in_out_case!(
    in_out_one_incoming,
    1,
    0,
    Some("1 incoming commit".to_string())
);
in_out_case!(
    in_out_two_incoming,
    2,
    0,
    Some("2 incoming commits".to_string())
);
in_out_case!(
    in_out_zero_one_outgoing,
    0,
    1,
    Some("1 outgoing commit".to_string())
);
in_out_case!(
    in_out_zero_two_outgoing,
    0,
    2,
    Some("2 outgoing commits".to_string())
);
in_out_case!(
    in_out_one_each,
    1,
    1,
    Some("1 incoming and 1 outgoing commits".to_string())
);
in_out_case!(
    in_out_two_one,
    2,
    1,
    Some("2 incoming and 1 outgoing commits".to_string())
);
in_out_case!(
    in_out_one_three,
    1,
    3,
    Some("1 incoming and 3 outgoing commits".to_string())
);
in_out_case!(
    in_out_large_counts,
    1000,
    2500,
    Some("1000 incoming and 2500 outgoing commits".to_string())
);
in_out_case!(
    in_out_large_incoming_only,
    1000,
    0,
    Some("1000 incoming commits".to_string())
);
in_out_case!(
    in_out_large_outgoing_only,
    0,
    2500,
    Some("2500 outgoing commits".to_string())
);

macro_rules! anchor_case {
    ($name:ident, $main:expr, $identity:expr, $is_linked:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let main: Option<&Path> = $main.map(|path: &str| Path::new(path));
            let identity: Option<&Path> = $identity.map(|path: &str| Path::new(path));
            let expected: Option<&Path> = $expected.map(|path: &str| Path::new(path));
            assert_eq!(
                linked_worktree_name_anchor(main, identity, $is_linked),
                expected
            );
        }
    };
}

anchor_case!(
    anchor_main_path_wins,
    Some("/main"),
    Some("/repo"),
    true,
    Some("/main")
);
anchor_case!(
    anchor_main_path_wins_when_not_linked,
    Some("/main"),
    Some("/repo"),
    false,
    Some("/main")
);
anchor_case!(
    anchor_identity_used_for_linked_worktree,
    None,
    Some("/repo"),
    true,
    Some("/repo")
);
anchor_case!(
    anchor_linked_without_identity_is_none,
    None,
    None,
    true,
    None
);
anchor_case!(
    anchor_identity_ignored_when_not_linked,
    None,
    Some("/repo"),
    false,
    None
);
anchor_case!(anchor_nothing_is_none, None, None, false, None);
anchor_case!(
    anchor_root_main_path,
    Some("/"),
    Some("/repo"),
    true,
    Some("/")
);
anchor_case!(
    anchor_relative_identity,
    None,
    Some("repo/.git"),
    true,
    Some("repo/.git")
);

#[test]
fn project_gradient_colour_is_intellij_violet() {
    let expected: Hsla = rgb(PROJECT_GRADIENT_COLOR).into();
    assert_eq!(TitleBar::project_gradient_color(), expected);
}

#[test]
fn short_sha_limit_is_eight() {
    assert_eq!(MAX_SHORT_SHA_LENGTH, 8);
    assert_eq!(short_sha("0123456789"), "01234567");
}

#[test]
fn short_sha_handles_empty_and_short_values() {
    assert_eq!(short_sha(""), "");
    assert_eq!(short_sha("abc"), "abc");
    assert_eq!(short_sha("abcdefgh"), "abcdefgh");
}
