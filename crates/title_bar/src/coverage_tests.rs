use std::path::Path;

use git::repository::RepositoryOperation;
use git::status::{GitSummary, TrackedSummary};
use gpui::SharedString;
use settings::{Settings as _, SettingsContent, WindowButtonLayoutContent};
use ui::{Color, IconName};

use crate::title_bar_settings::TitleBarSettings;
use crate::toolbar_widgets::upstream_tracking;
use crate::{
    BranchWidgetIcon, BranchWidgetPresentation, BranchWidgetTooltip, DETACHED_HEAD_TOOLTIP,
    HeadTagLookup, MAX_SHORT_SHA_LENGTH, REBASE_IN_PROGRESS_TOOLTIP, RepositoryWidgetState,
    branch_status_icon, branch_widget_presentation, branch_widget_tooltip_meta,
    branch_widget_tooltip_text, branch_widget_tooltip_title, incoming_outgoing_tooltip,
    linked_worktree_name_anchor, project_tab_separators, project_widget_tooltip, reusable_head_tag,
    short_sha, worktree_display_label,
};

fn shared(text: &str) -> SharedString {
    SharedString::from(text.to_string())
}

fn widget_state(
    operation: Option<RepositoryOperation>,
    head_tag: Option<&str>,
    rebased_branch: Option<&str>,
) -> RepositoryWidgetState {
    RepositoryWidgetState {
        operation,
        head_tag: head_tag.map(shared),
        rebased_branch: rebased_branch.map(shared),
    }
}

fn tracked(added: usize, modified: usize, deleted: usize) -> TrackedSummary {
    TrackedSummary {
        added,
        modified,
        deleted,
    }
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

macro_rules! short_sha_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(short_sha($input), $expected.to_string());
        }
    };
}

short_sha_case!(short_sha_empty, "", "");
short_sha_case!(short_sha_one_char, "a", "a");
short_sha_case!(short_sha_seven_chars, "0123456", "0123456");
short_sha_case!(short_sha_eight_chars, "01234567", "01234567");
short_sha_case!(short_sha_nine_chars, "012345678", "01234567");
short_sha_case!(
    short_sha_full_hash,
    "0123456789abcdef0123456789abcdef01234567",
    "01234567"
);
short_sha_case!(short_sha_unicode, "ünïcödé-sha", "ünïcödé-");
short_sha_case!(short_sha_emoji, "🚀🚀🚀🚀🚀🚀🚀🚀🚀", "🚀".repeat(8));
short_sha_case!(short_sha_spaces, "abc def ghi", "abc def ");
short_sha_case!(short_sha_tabs, "ab\tcd\tefg", "ab\tcd\tef");
short_sha_case!(short_sha_punctuation, "a-b_c.d+e", "a-b_c.d+");
short_sha_case!(short_sha_mixed_unicode, "é1ü2ö3ä4ß5", "é1ü2ö3ä4");

const SHORT_SHA_LENGTH: usize = 8;

#[test]
fn short_sha_constant_is_eight() {
    assert_eq!(MAX_SHORT_SHA_LENGTH, SHORT_SHA_LENGTH);
}

macro_rules! separator_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(project_tab_separators($input), $expected.to_vec());
        }
    };
}

separator_case!(separators_empty, &[], &[] as &[bool]);
separator_case!(separators_one_plain, &[false], &[false]);
separator_case!(separators_one_active, &[true], &[false]);
separator_case!(separators_two_plain, &[false, false], &[true, false]);
separator_case!(separators_two_first_active, &[true, false], &[false, false]);
separator_case!(
    separators_two_second_active,
    &[false, true],
    &[false, false]
);
separator_case!(
    separators_three_middle_active,
    &[false, true, false],
    &[false, false, false]
);
separator_case!(
    separators_three_first_active,
    &[true, false, false],
    &[false, true, false]
);
separator_case!(
    separators_three_last_active,
    &[false, false, true],
    &[true, false, false]
);
separator_case!(
    separators_four_alternating,
    &[false, true, false, true],
    &[false, false, false, false]
);
separator_case!(
    separators_four_plain,
    &[false, false, false, false],
    &[true, true, true, false]
);
separator_case!(
    separators_five_with_ends_highlighted,
    &[true, false, false, false, true],
    &[false, true, true, false, false]
);
separator_case!(
    separators_six_only_one_plain,
    &[true, true, false, true, true, true],
    &[false, false, false, false, false, false]
);
separator_case!(
    separators_seven_plain_after_active,
    &[true, false, false, false, false, false, false],
    &[false, true, true, true, true, true, false]
);

macro_rules! branch_icon_case {
    ($name:ident, $status:expr, $expected_icon:expr, $expected_color:expr) => {
        #[test]
        fn $name() {
            let (icon, color) = branch_status_icon($status, Color::Accent);
            assert_eq!(icon, $expected_icon);
            assert_eq!(color, $expected_color);
        }
    };
}

branch_icon_case!(
    branch_icon_clean_uses_fallback,
    summary(TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED, 0, 0),
    IconName::GitBranch,
    Color::Accent
);
branch_icon_case!(
    branch_icon_conflict_wins,
    summary(tracked(1, 1, 1), tracked(1, 1, 1), 2, 5),
    IconName::Warning,
    Color::VersionControlConflict
);
branch_icon_case!(
    branch_icon_index_modified,
    summary(tracked(0, 1, 0), TrackedSummary::UNCHANGED, 0, 0),
    IconName::SquareDot,
    Color::VersionControlModified
);
branch_icon_case!(
    branch_icon_worktree_modified,
    summary(TrackedSummary::UNCHANGED, tracked(0, 2, 0), 0, 0),
    IconName::SquareDot,
    Color::VersionControlModified
);
branch_icon_case!(
    branch_icon_untracked_only,
    summary(TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED, 0, 1),
    IconName::SquarePlus,
    Color::VersionControlAdded
);
branch_icon_case!(
    branch_icon_index_added,
    summary(tracked(3, 0, 0), TrackedSummary::UNCHANGED, 0, 0),
    IconName::SquarePlus,
    Color::VersionControlAdded
);
branch_icon_case!(
    branch_icon_worktree_added,
    summary(TrackedSummary::UNCHANGED, tracked(1, 0, 0), 0, 0),
    IconName::SquarePlus,
    Color::VersionControlAdded
);
branch_icon_case!(
    branch_icon_index_deleted,
    summary(tracked(0, 0, 1), TrackedSummary::UNCHANGED, 0, 0),
    IconName::SquareMinus,
    Color::VersionControlDeleted
);
branch_icon_case!(
    branch_icon_worktree_deleted,
    summary(TrackedSummary::UNCHANGED, tracked(0, 0, 4), 0, 0),
    IconName::SquareMinus,
    Color::VersionControlDeleted
);
branch_icon_case!(
    branch_icon_added_beats_deleted,
    summary(tracked(1, 0, 5), TrackedSummary::UNCHANGED, 0, 0),
    IconName::SquarePlus,
    Color::VersionControlAdded
);
branch_icon_case!(
    branch_icon_modified_beats_added,
    summary(tracked(5, 1, 0), TrackedSummary::UNCHANGED, 0, 0),
    IconName::SquareDot,
    Color::VersionControlModified
);
branch_icon_case!(
    branch_icon_deleted_and_untracked,
    summary(tracked(0, 0, 2), TrackedSummary::UNCHANGED, 0, 1),
    IconName::SquarePlus,
    Color::VersionControlAdded
);

#[test]
fn worktree_display_label_without_creation_keeps_label() {
    let main = shared("main");
    assert_eq!(worktree_display_label(&main, None, false), main);
    assert_eq!(worktree_display_label(&main, None, true), main);
}

#[test]
fn worktree_display_label_with_creation_prefixes_creating() {
    let main = shared("main");
    let branch = shared("feature/new");
    assert_eq!(
        worktree_display_label(&main, Some(&branch), false),
        shared("Creating feature/new…")
    );
}

#[test]
fn worktree_display_label_with_switch_prefixes_loading() {
    let main = shared("main");
    let branch = shared("feature/new");
    assert_eq!(
        worktree_display_label(&main, Some(&branch), true),
        shared("Loading feature/new…")
    );
}

#[test]
fn worktree_display_label_handles_empty_creation_label() {
    let main = shared("main");
    let empty = SharedString::default();
    assert_eq!(
        worktree_display_label(&main, Some(&empty), false),
        shared("Creating …")
    );
    assert_eq!(
        worktree_display_label(&main, Some(&empty), true),
        shared("Loading …")
    );
}

#[test]
fn worktree_display_label_handles_unicode_creation_label() {
    let main = shared("main");
    let unicode = shared("ветка/αβγ");
    assert_eq!(
        worktree_display_label(&main, Some(&unicode), false),
        shared("Creating ветка/αβγ…")
    );
}

#[test]
fn branch_presentation_without_branch_sha_or_tag_is_none() {
    assert_eq!(
        branch_widget_presentation(None, None, &RepositoryWidgetState::default()),
        None
    );
}

#[test]
fn branch_presentation_shows_plain_branch() {
    assert_eq!(
        branch_widget_presentation(
            Some("main"),
            Some("0123abcd"),
            &widget_state(None, None, None)
        ),
        Some(BranchWidgetPresentation {
            text: "main".to_string(),
            icon: BranchWidgetIcon::Branch,
            tooltip: BranchWidgetTooltip::Branch,
        })
    );
}

#[test]
fn branch_presentation_detached_on_tag_shows_tag() {
    assert_eq!(
        branch_widget_presentation(
            None,
            Some("0123abcd"),
            &widget_state(None, Some("v2.1"), None)
        ),
        Some(BranchWidgetPresentation {
            text: "v2.1".to_string(),
            icon: BranchWidgetIcon::Tag,
            tooltip: BranchWidgetTooltip::DetachedHead,
        })
    );
}

#[test]
fn branch_presentation_detached_without_tag_shows_short_sha() {
    assert_eq!(
        branch_widget_presentation(None, Some("0123abcd"), &widget_state(None, None, None)),
        Some(BranchWidgetPresentation {
            text: "0123abcd".to_string(),
            icon: BranchWidgetIcon::Warning,
            tooltip: BranchWidgetTooltip::DetachedHead,
        })
    );
}

#[test]
fn branch_presentation_merge_prefixes_branch() {
    assert_eq!(
        branch_widget_presentation(
            Some("feature"),
            Some("0123abcd"),
            &widget_state(Some(RepositoryOperation::Merge), None, None)
        ),
        Some(BranchWidgetPresentation {
            text: "Merging feature".to_string(),
            icon: BranchWidgetIcon::Warning,
            tooltip: BranchWidgetTooltip::Branch,
        })
    );
}

#[test]
fn branch_presentation_rebase_prefixes_branch_and_uses_rebase_tooltip() {
    assert_eq!(
        branch_widget_presentation(
            Some("feature"),
            Some("0123abcd"),
            &widget_state(Some(RepositoryOperation::Rebase), None, None)
        ),
        Some(BranchWidgetPresentation {
            text: "Rebasing feature".to_string(),
            icon: BranchWidgetIcon::Warning,
            tooltip: BranchWidgetTooltip::RebaseInProgress,
        })
    );
}

#[test]
fn branch_presentation_cherry_pick_prefixes_branch() {
    assert_eq!(
        branch_widget_presentation(
            Some("feature"),
            None,
            &widget_state(Some(RepositoryOperation::CherryPick), None, None)
        )
        .map(|presentation| presentation.text),
        Some("Cherry-picking in feature".to_string())
    );
}

#[test]
fn branch_presentation_revert_prefixes_branch() {
    assert_eq!(
        branch_widget_presentation(
            Some("feature"),
            None,
            &widget_state(Some(RepositoryOperation::Revert), None, None)
        )
        .map(|presentation| presentation.text),
        Some("Reverting in feature".to_string())
    );
}

#[test]
fn branch_presentation_operation_without_branch_uses_sha_and_detached_tooltip() {
    assert_eq!(
        branch_widget_presentation(
            None,
            Some("deadbeef"),
            &widget_state(Some(RepositoryOperation::CherryPick), Some("v1"), None)
        ),
        Some(BranchWidgetPresentation {
            text: "Cherry-picking in deadbeef".to_string(),
            icon: BranchWidgetIcon::Warning,
            tooltip: BranchWidgetTooltip::DetachedHead,
        })
    );
}

#[test]
fn branch_presentation_rebase_without_branch_uses_rebased_branch() {
    assert_eq!(
        branch_widget_presentation(
            None,
            Some("deadbeef"),
            &widget_state(Some(RepositoryOperation::Rebase), None, Some("topic"))
        )
        .map(|presentation| presentation.text),
        Some("Rebasing topic".to_string())
    );
}

#[test]
fn branch_presentation_operation_uses_rebased_branch_only_for_rebase() {
    assert_eq!(
        branch_widget_presentation(
            None,
            Some("deadbeef"),
            &widget_state(Some(RepositoryOperation::Merge), None, Some("topic"))
        )
        .map(|presentation| presentation.text),
        Some("Merging deadbeef".to_string())
    );
}

#[test]
fn branch_presentation_rebase_without_branch_or_rebased_branch_uses_sha() {
    assert_eq!(
        branch_widget_presentation(
            None,
            Some("deadbeef"),
            &widget_state(Some(RepositoryOperation::Rebase), None, None)
        )
        .map(|presentation| presentation.text),
        Some("Rebasing deadbeef".to_string())
    );
}

#[test]
fn branch_presentation_operation_without_any_name_is_none() {
    assert_eq!(
        branch_widget_presentation(
            None,
            None,
            &widget_state(Some(RepositoryOperation::Merge), Some("v1"), Some("topic"))
        ),
        None
    );
}

#[test]
fn branch_presentation_branch_wins_over_rebased_branch_during_rebase() {
    assert_eq!(
        branch_widget_presentation(
            Some("main"),
            Some("deadbeef"),
            &widget_state(Some(RepositoryOperation::Rebase), None, Some("topic"))
        )
        .map(|presentation| presentation.text),
        Some("Rebasing main".to_string())
    );
}

#[test]
fn branch_presentation_long_branch_is_truncated_with_ellipsis() {
    let long = format!("feature/{}-tail1234", "a".repeat(120));
    let presentation =
        branch_widget_presentation(Some(&long), None, &RepositoryWidgetState::default()).unwrap();
    assert_eq!(presentation.text.chars().count(), 79);
    assert!(presentation.text.ends_with("…l1234"));
}

#[test]
fn branch_presentation_short_sha_is_not_truncated_when_detached() {
    let long_sha = "0123456789abcdef0123456789abcdef01234567";
    let presentation =
        branch_widget_presentation(None, Some(long_sha), &RepositoryWidgetState::default())
            .unwrap();
    assert_eq!(presentation.text, long_sha);
}

macro_rules! tooltip_title_case {
    ($name:ident, $branch:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(branch_widget_tooltip_title($branch), $expected);
        }
    };
}

tooltip_title_case!(tooltip_title_main, "main", "Git Branch: main");
tooltip_title_case!(tooltip_title_feature, "feature/x", "Git Branch: feature/x");
tooltip_title_case!(tooltip_title_empty, "", "Git Branch: ");
tooltip_title_case!(tooltip_title_unicode, "ветка", "Git Branch: ветка");
tooltip_title_case!(tooltip_title_spaces, "my branch", "Git Branch: my branch");

#[test]
fn tooltip_meta_none_when_both_missing() {
    assert_eq!(branch_widget_tooltip_meta(None, None), None);
}

#[test]
fn tooltip_meta_only_root() {
    assert_eq!(
        branch_widget_tooltip_meta(Some("flint"), None).as_deref(),
        Some("Root: flint")
    );
}

#[test]
fn tooltip_meta_only_incoming_outgoing() {
    assert_eq!(
        branch_widget_tooltip_meta(None, Some("2 incoming commits")).as_deref(),
        Some("2 incoming commits")
    );
}

#[test]
fn tooltip_meta_root_then_incoming_outgoing() {
    assert_eq!(
        branch_widget_tooltip_meta(Some("flint"), Some("1 incoming commit")).as_deref(),
        Some("Root: flint\n1 incoming commit")
    );
}

#[test]
fn tooltip_meta_keeps_empty_strings() {
    assert_eq!(
        branch_widget_tooltip_meta(Some(""), Some("")).as_deref(),
        Some("Root: \n")
    );
}

#[test]
fn tooltip_text_detached_head_ignores_branch_and_meta() {
    let (title, meta) = branch_widget_tooltip_text(
        BranchWidgetTooltip::DetachedHead,
        Some("main"),
        Some("flint"),
        Some("1 incoming commit"),
    );
    assert_eq!(title.as_ref(), DETACHED_HEAD_TOOLTIP);
    assert_eq!(meta, None);
}

#[test]
fn tooltip_text_branch_without_name_is_detached_tooltip() {
    let (title, meta) = branch_widget_tooltip_text(
        BranchWidgetTooltip::Branch,
        None,
        Some("flint"),
        Some("1 incoming commit"),
    );
    assert_eq!(title.as_ref(), DETACHED_HEAD_TOOLTIP);
    assert_eq!(meta, None);
}

#[test]
fn tooltip_text_rebase_with_name_is_rebase_tooltip() {
    let (title, meta) = branch_widget_tooltip_text(
        BranchWidgetTooltip::RebaseInProgress,
        Some("feature"),
        Some("flint"),
        Some("1 incoming commit"),
    );
    assert_eq!(title.as_ref(), REBASE_IN_PROGRESS_TOOLTIP);
    assert_eq!(meta, None);
}

#[test]
fn tooltip_text_rebase_without_name_is_detached_tooltip() {
    let (title, _) =
        branch_widget_tooltip_text(BranchWidgetTooltip::RebaseInProgress, None, None, None);
    assert_eq!(title.as_ref(), DETACHED_HEAD_TOOLTIP);
}

#[test]
fn tooltip_text_branch_with_name_only() {
    let (title, meta) =
        branch_widget_tooltip_text(BranchWidgetTooltip::Branch, Some("main"), None, None);
    assert_eq!(title.as_ref(), "Git Branch: main");
    assert_eq!(meta, None);
}

#[test]
fn tooltip_text_branch_with_root() {
    let (title, meta) = branch_widget_tooltip_text(
        BranchWidgetTooltip::Branch,
        Some("main"),
        Some("flint"),
        None,
    );
    assert_eq!(title.as_ref(), "Git Branch: main");
    assert_eq!(meta.as_deref(), Some("Root: flint"));
}

#[test]
fn tooltip_text_branch_with_incoming_outgoing() {
    let (title, meta) = branch_widget_tooltip_text(
        BranchWidgetTooltip::Branch,
        Some("main"),
        None,
        Some("3 outgoing commits"),
    );
    assert_eq!(title.as_ref(), "Git Branch: main");
    assert_eq!(meta.as_deref(), Some("3 outgoing commits"));
}

#[test]
fn tooltip_text_branch_with_root_and_incoming_outgoing() {
    let (title, meta) = branch_widget_tooltip_text(
        BranchWidgetTooltip::Branch,
        Some("feature/ü"),
        Some("flint"),
        Some("2 incoming and 1 outgoing commits"),
    );
    assert_eq!(title.as_ref(), "Git Branch: feature/ü");
    assert_eq!(
        meta.as_deref(),
        Some("Root: flint\n2 incoming and 1 outgoing commits")
    );
}

macro_rules! incoming_outgoing_case {
    ($name:ident, $incoming:expr, $outgoing:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                incoming_outgoing_tooltip($incoming, $outgoing).as_deref(),
                $expected
            );
        }
    };
}

incoming_outgoing_case!(incoming_outgoing_zero_zero, 0, 0, None);
incoming_outgoing_case!(incoming_outgoing_one_in, 1, 0, Some("1 incoming commit"));
incoming_outgoing_case!(incoming_outgoing_two_in, 2, 0, Some("2 incoming commits"));
incoming_outgoing_case!(incoming_outgoing_one_out, 0, 1, Some("1 outgoing commit"));
incoming_outgoing_case!(incoming_outgoing_five_out, 0, 5, Some("5 outgoing commits"));
incoming_outgoing_case!(
    incoming_outgoing_one_one,
    1,
    1,
    Some("1 incoming and 1 outgoing commits")
);
incoming_outgoing_case!(
    incoming_outgoing_two_three,
    2,
    3,
    Some("2 incoming and 3 outgoing commits")
);
incoming_outgoing_case!(
    incoming_outgoing_hundred_in,
    100,
    0,
    Some("100 incoming commits")
);
incoming_outgoing_case!(
    incoming_outgoing_hundred_out,
    0,
    100,
    Some("100 outgoing commits")
);
incoming_outgoing_case!(
    incoming_outgoing_max_values,
    u32::MAX,
    u32::MAX,
    Some("4294967295 incoming and 4294967295 outgoing commits")
);

#[test]
fn reusable_head_tag_returns_cached_tag_for_same_sha() {
    let lookup = HeadTagLookup {
        head_sha: Some(shared("aaaa")),
        tag: Some(shared("v1")),
    };
    assert_eq!(
        reusable_head_tag(Some(&lookup), Some(&shared("aaaa"))),
        Some(Some(shared("v1")))
    );
}

#[test]
fn reusable_head_tag_returns_cached_untagged_for_same_sha() {
    let lookup = HeadTagLookup {
        head_sha: Some(shared("aaaa")),
        tag: None,
    };
    assert_eq!(
        reusable_head_tag(Some(&lookup), Some(&shared("aaaa"))),
        Some(None)
    );
}

#[test]
fn reusable_head_tag_returns_none_for_different_sha() {
    let lookup = HeadTagLookup {
        head_sha: Some(shared("aaaa")),
        tag: Some(shared("v1")),
    };
    assert_eq!(
        reusable_head_tag(Some(&lookup), Some(&shared("bbbb"))),
        None
    );
}

#[test]
fn reusable_head_tag_returns_none_without_lookup() {
    assert_eq!(reusable_head_tag(None, Some(&shared("aaaa"))), None);
}

#[test]
fn reusable_head_tag_returns_none_when_sha_missing_but_lookup_has_sha() {
    let lookup = HeadTagLookup {
        head_sha: Some(shared("aaaa")),
        tag: Some(shared("v1")),
    };
    assert_eq!(reusable_head_tag(Some(&lookup), None), None);
}

#[test]
fn reusable_head_tag_matches_missing_sha_when_lookup_also_missing() {
    let lookup = HeadTagLookup {
        head_sha: None,
        tag: Some(shared("v1")),
    };
    assert_eq!(
        reusable_head_tag(Some(&lookup), None),
        Some(Some(shared("v1")))
    );
}

#[test]
fn linked_worktree_name_anchor_prefers_main_worktree_path() {
    let main = Path::new("/repo");
    let identity = Path::new("/repo/.git");
    assert_eq!(
        linked_worktree_name_anchor(Some(main), Some(identity), true),
        Some(main)
    );
    assert_eq!(
        linked_worktree_name_anchor(Some(main), Some(identity), false),
        Some(main)
    );
}

#[test]
fn linked_worktree_name_anchor_uses_identity_for_linked_worktree() {
    let identity = Path::new("/repo/.git");
    assert_eq!(
        linked_worktree_name_anchor(None, Some(identity), true),
        Some(identity)
    );
}

#[test]
fn linked_worktree_name_anchor_ignores_identity_for_non_linked_worktree() {
    let identity = Path::new("/repo/.git");
    assert_eq!(
        linked_worktree_name_anchor(None, Some(identity), false),
        None
    );
}

#[test]
fn linked_worktree_name_anchor_handles_all_missing() {
    assert_eq!(linked_worktree_name_anchor(None, None, true), None);
    assert_eq!(linked_worktree_name_anchor(None, None, false), None);
}

#[test]
fn linked_worktree_name_anchor_uses_main_even_without_identity() {
    let main = Path::new("/repo");
    assert_eq!(
        linked_worktree_name_anchor(Some(main), None, true),
        Some(main)
    );
}

#[test]
fn project_tooltip_uses_path_when_present() {
    let name = shared("Flint");
    assert_eq!(
        project_widget_tooltip(&name, Some(Path::new("/opt/projects/flint"))),
        shared("/opt/projects/flint")
    );
}

#[test]
fn project_tooltip_uses_name_without_path() {
    let name = shared("Flint");
    assert_eq!(project_widget_tooltip(&name, None), name);
}

fn default_content() -> SettingsContent {
    settings::parse_json_with_comments(&settings::default_settings())
        .expect("default settings parse")
}

#[test]
fn title_bar_settings_defaults_match_default_json() {
    let settings = TitleBarSettings::from_settings(&default_content());
    assert!(!settings.show_branch_status_icon);
    assert!(settings.show_branch_name);
    assert!(!settings.show_worktree_name);
    assert!(!settings.show_menus);
    assert!(!settings.open_menus_on_hover);
    assert_eq!(settings.button_layout, None);
    assert!(settings.show_search_button);
    assert!(!settings.show_project_gradient);
}

macro_rules! title_bar_flag_case {
    ($name:ident, $field:ident, $value:expr) => {
        #[test]
        fn $name() {
            let mut content = default_content();
            content.title_bar.as_mut().unwrap().$field = Some($value);
            let settings = TitleBarSettings::from_settings(&content);
            assert_eq!(settings.$field, $value);
        }
    };
}

title_bar_flag_case!(title_bar_status_icon_true, show_branch_status_icon, true);
title_bar_flag_case!(title_bar_status_icon_false, show_branch_status_icon, false);
title_bar_flag_case!(title_bar_branch_name_true, show_branch_name, true);
title_bar_flag_case!(title_bar_branch_name_false, show_branch_name, false);
title_bar_flag_case!(title_bar_worktree_name_true, show_worktree_name, true);
title_bar_flag_case!(title_bar_worktree_name_false, show_worktree_name, false);
title_bar_flag_case!(title_bar_menus_true, show_menus, true);
title_bar_flag_case!(title_bar_menus_false, show_menus, false);
title_bar_flag_case!(title_bar_hover_menus_true, open_menus_on_hover, true);
title_bar_flag_case!(title_bar_hover_menus_false, open_menus_on_hover, false);
title_bar_flag_case!(title_bar_search_true, show_search_button, true);
title_bar_flag_case!(title_bar_search_false, show_search_button, false);
title_bar_flag_case!(title_bar_gradient_true, show_project_gradient, true);
title_bar_flag_case!(title_bar_gradient_false, show_project_gradient, false);

#[test]
fn title_bar_button_layout_platform_default_is_none() {
    let mut content = default_content();
    content.title_bar.as_mut().unwrap().button_layout =
        Some(WindowButtonLayoutContent::PlatformDefault);
    let settings = TitleBarSettings::from_settings(&content);
    assert_eq!(settings.button_layout, None);
}

#[test]
fn title_bar_button_layout_standard_follows_platform_support() {
    let mut content = default_content();
    content.title_bar.as_mut().unwrap().button_layout = Some(WindowButtonLayoutContent::Standard);
    let settings = TitleBarSettings::from_settings(&content);
    if cfg!(any(target_os = "linux", target_os = "freebsd")) {
        assert!(settings.button_layout.is_some());
    } else {
        assert_eq!(settings.button_layout, None);
    }
}

#[test]
fn title_bar_button_layout_custom_parses_when_supported() {
    let mut content = default_content();
    content.title_bar.as_mut().unwrap().button_layout = Some(WindowButtonLayoutContent::Custom(
        "close:minimize,maximize".into(),
    ));
    let settings = TitleBarSettings::from_settings(&content);
    if cfg!(any(target_os = "linux", target_os = "freebsd")) {
        assert!(settings.button_layout.is_some());
    } else {
        assert_eq!(settings.button_layout, None);
    }
}

#[test]
fn title_bar_partial_flag_override_keeps_other_defaults() {
    let mut content = default_content();
    content.title_bar.as_mut().unwrap().show_menus = Some(true);
    let settings = TitleBarSettings::from_settings(&content);
    assert!(settings.show_menus);
    assert!(settings.show_branch_name);
    assert!(!settings.show_worktree_name);
    assert!(!settings.open_menus_on_hover);
    assert!(settings.show_search_button);
}

#[test]
fn title_bar_unset_search_and_gradient_use_fallbacks() {
    let mut content = default_content();
    {
        let title_bar = content.title_bar.as_mut().unwrap();
        title_bar.show_search_button = None;
        title_bar.show_project_gradient = None;
        title_bar.button_layout = None;
    }
    let settings = TitleBarSettings::from_settings(&content);
    assert!(settings.show_search_button);
    assert!(!settings.show_project_gradient);
    assert_eq!(settings.button_layout, None);
}

macro_rules! upstream_tracking_case {
    ($name:ident, $ahead:expr, $behind:expr, $expected_incoming:expr, $expected_outgoing:expr) => {
        #[test]
        fn $name() {
            let tracking = upstream_tracking($ahead, $behind);
            match tracking {
                None => {
                    assert!(!$expected_incoming && !$expected_outgoing);
                }
                Some(tracking) => {
                    assert_eq!(tracking.incoming, $expected_incoming);
                    assert_eq!(tracking.outgoing, $expected_outgoing);
                }
            }
        }
    };
}

upstream_tracking_case!(upstream_zero_zero, 0, 0, false, false);
upstream_tracking_case!(upstream_one_incoming, 0, 1, true, false);
upstream_tracking_case!(upstream_many_incoming, 0, 50, true, false);
upstream_tracking_case!(upstream_one_outgoing, 1, 0, false, true);
upstream_tracking_case!(upstream_many_outgoing, 50, 0, false, true);
upstream_tracking_case!(upstream_both, 1, 1, true, true);
upstream_tracking_case!(upstream_both_large, 100, 200, true, true);
upstream_tracking_case!(upstream_max_behind, 0, u32::MAX, true, false);
upstream_tracking_case!(upstream_max_ahead, u32::MAX, 0, false, true);
