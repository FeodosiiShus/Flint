use git::repository::RepositoryOperation;

use super::*;
use crate::branch_operations::ongoing::OngoingOperationAction;

macro_rules! plan_matrix_cases {
    ($(($name:ident, $has_commits:expr, $operation:expr, $shows_options:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let input = TopActionsInput {
                    has_commits: $has_commits,
                    operation: $operation,
                    update_project_shows_options: $shows_options,
                };
                let items = top_actions_plan(&input);
                let actions: Vec<&TopAction> = items
                    .iter()
                    .filter_map(|item| match item {
                        TopActionItem::Action(action) => Some(action),
                        TopActionItem::Separator => None,
                    })
                    .collect();
                let update = actions
                    .iter()
                    .find(|action| action.kind == TopActionKind::UpdateProject)
                    .expect("update action");
                assert_eq!(
                    update.label,
                    if $shows_options {
                        "Update Project\u{2026}"
                    } else {
                        "Update Project"
                    }
                );
                let new_branch = actions
                    .iter()
                    .find(|action| action.kind == TopActionKind::NewBranch)
                    .expect("new branch action");
                let checkout = actions
                    .iter()
                    .find(|action| action.kind == TopActionKind::CheckoutTagOrRevision)
                    .expect("checkout action");
                assert_eq!(new_branch.enabled, $has_commits);
                assert_eq!(checkout.enabled, $has_commits);
                assert_eq!(
                    new_branch.disabled_reason,
                    if $has_commits {
                        None
                    } else {
                        Some(NEW_BRANCH_IN_EMPTY_REPOSITORY_TOOLTIP)
                    }
                );
                assert_eq!(
                    checkout.disabled_reason,
                    if $has_commits {
                        None
                    } else {
                        Some(CHECKOUT_IN_EMPTY_REPOSITORY_TOOLTIP)
                    }
                );
                let ongoing_kinds: Vec<OngoingOperationAction> = actions
                    .iter()
                    .filter_map(|action| match action.kind {
                        TopActionKind::Ongoing(kind) => Some(kind),
                        _ => None,
                    })
                    .collect();
                assert_eq!(
                    ongoing_kinds,
                    crate::branch_operations::ongoing::ongoing_actions($operation)
                );
                let first_separator = items
                    .iter()
                    .position(|item| matches!(item, TopActionItem::Separator))
                    .expect("plan has a separator");
                let new_branch_index = items
                    .iter()
                    .position(|item| {
                        matches!(
                            item,
                            TopActionItem::Action(action)
                                if action.kind == TopActionKind::NewBranch
                        )
                    })
                    .expect("new branch action");
                assert!(first_separator < new_branch_index);
            }
        )*
    };
}

plan_matrix_cases![
    (plan_none_has_commits_options, true, None, true),
    (plan_none_has_commits_no_options, true, None, false),
    (plan_none_empty_repo_options, false, None, true),
    (plan_none_empty_repo_no_options, false, None, false),
    (
        plan_merge_has_commits_options,
        true,
        Some(RepositoryOperation::Merge),
        true
    ),
    (
        plan_merge_has_commits_no_options,
        true,
        Some(RepositoryOperation::Merge),
        false
    ),
    (
        plan_merge_empty_repo_options,
        false,
        Some(RepositoryOperation::Merge),
        true
    ),
    (
        plan_merge_empty_repo_no_options,
        false,
        Some(RepositoryOperation::Merge),
        false
    ),
    (
        plan_rebase_has_commits_options,
        true,
        Some(RepositoryOperation::Rebase),
        true
    ),
    (
        plan_rebase_has_commits_no_options,
        true,
        Some(RepositoryOperation::Rebase),
        false
    ),
    (
        plan_rebase_empty_repo_options,
        false,
        Some(RepositoryOperation::Rebase),
        true
    ),
    (
        plan_rebase_empty_repo_no_options,
        false,
        Some(RepositoryOperation::Rebase),
        false
    ),
    (
        plan_cherry_pick_has_commits_options,
        true,
        Some(RepositoryOperation::CherryPick),
        true
    ),
    (
        plan_cherry_pick_has_commits_no_options,
        true,
        Some(RepositoryOperation::CherryPick),
        false
    ),
    (
        plan_cherry_pick_empty_repo_options,
        false,
        Some(RepositoryOperation::CherryPick),
        true
    ),
    (
        plan_cherry_pick_empty_repo_no_options,
        false,
        Some(RepositoryOperation::CherryPick),
        false
    ),
    (
        plan_revert_has_commits_options,
        true,
        Some(RepositoryOperation::Revert),
        true
    ),
    (
        plan_revert_has_commits_no_options,
        true,
        Some(RepositoryOperation::Revert),
        false
    ),
    (
        plan_revert_empty_repo_options,
        false,
        Some(RepositoryOperation::Revert),
        true
    ),
    (
        plan_revert_empty_repo_no_options,
        false,
        Some(RepositoryOperation::Revert),
        false
    ),
];

fn plan(has_commits: bool, operation: Option<RepositoryOperation>) -> Vec<TopActionItem> {
    top_actions_plan(&TopActionsInput {
        has_commits,
        operation,
        update_project_shows_options: true,
    })
}

fn labels(items: &[TopActionItem]) -> Vec<String> {
    items
        .iter()
        .map(|item| match item {
            TopActionItem::Action(action) => action.label.to_string(),
            TopActionItem::Separator => "---".to_string(),
        })
        .collect()
}

fn action(items: &[TopActionItem], kind: TopActionKind) -> TopAction {
    items
        .iter()
        .find_map(|item| match item {
            TopActionItem::Action(action) if action.kind == kind => Some(action.clone()),
            _ => None,
        })
        .expect("action present")
}

macro_rules! ongoing_label_cases {
    ($(($name:ident, $action:expr, $label:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($action.label(), $label);
            }
        )*
    };
}

ongoing_label_cases![
    (
        ongoing_label_abort_rebase,
        OngoingOperationAction::AbortRebase,
        "Abort Rebase"
    ),
    (
        ongoing_label_continue_rebase,
        OngoingOperationAction::ContinueRebase,
        "Continue Rebase"
    ),
    (
        ongoing_label_skip_commit,
        OngoingOperationAction::SkipCommit,
        "Skip Commit"
    ),
    (
        ongoing_label_abort_merge,
        OngoingOperationAction::AbortMerge,
        "Abort Merge"
    ),
    (
        ongoing_label_abort_cherry_pick,
        OngoingOperationAction::AbortCherryPick,
        "Abort Cherry-Pick"
    ),
    (
        ongoing_label_continue_cherry_pick,
        OngoingOperationAction::ContinueCherryPick,
        "Continue Cherry-Pick"
    ),
    (
        ongoing_label_abort_revert,
        OngoingOperationAction::AbortRevert,
        "Abort Revert"
    ),
];

#[test]
fn plan_without_operation_has_exactly_one_separator() {
    let items = plan(true, None);
    assert_eq!(
        items
            .iter()
            .filter(|item| matches!(item, TopActionItem::Separator))
            .count(),
        1
    );
}

#[test]
fn plan_puts_update_commit_push_first_with_their_icons() {
    let items = plan(true, None);
    assert_eq!(
        labels(&items)[..3],
        ["Update Project\u{2026}", "Commit\u{2026}", "Push\u{2026}"]
    );
    assert_eq!(
        action(&items, TopActionKind::UpdateProject).icon,
        Some(IconName::ArrowDown)
    );
    assert_eq!(
        action(&items, TopActionKind::Commit).icon,
        Some(IconName::GitCommit)
    );
    assert_eq!(
        action(&items, TopActionKind::Push).icon,
        Some(IconName::ArrowUpRight)
    );
}

#[test]
fn plan_new_branch_has_plus_icon() {
    let items = plan(true, None);
    assert_eq!(
        action(&items, TopActionKind::NewBranch).icon,
        Some(IconName::Plus)
    );
}

#[test]
fn plan_new_worktree_has_worktree_icon() {
    let items = plan(true, None);
    assert_eq!(
        action(&items, TopActionKind::NewWorktree).icon,
        Some(IconName::GitWorktree)
    );
}

#[test]
fn plan_checkout_revision_has_no_icon() {
    let items = plan(true, None);
    assert_eq!(
        action(&items, TopActionKind::CheckoutTagOrRevision).icon,
        None
    );
}

#[test]
fn plan_empty_repository_still_offers_commit_and_push() {
    let items = plan(false, None);
    assert!(action(&items, TopActionKind::Commit).enabled);
    assert!(action(&items, TopActionKind::Push).enabled);
    assert!(action(&items, TopActionKind::UpdateProject).enabled);
    assert!(action(&items, TopActionKind::NewWorktree).enabled);
}

#[test]
fn plan_empty_repository_disables_new_branch_with_tooltip() {
    let items = plan(false, None);
    let item = action(&items, TopActionKind::NewBranch);
    assert!(!item.enabled);
    assert_eq!(
        item.disabled_reason,
        Some("Cannot create new branch in empty repository. Make initial commit first")
    );
}

#[test]
fn plan_empty_repository_disables_checkout_with_tooltip() {
    let items = plan(false, None);
    let item = action(&items, TopActionKind::CheckoutTagOrRevision);
    assert!(!item.enabled);
    assert_eq!(
        item.disabled_reason,
        Some("Checkout is not possible before the first commit.")
    );
}

#[test]
fn plan_rebase_lists_abort_continue_skip_in_order() {
    let items = plan(true, Some(RepositoryOperation::Rebase));
    let ongoing: Vec<&str> = items
        .iter()
        .filter_map(|item| match item {
            TopActionItem::Action(action) => match action.kind {
                TopActionKind::Ongoing(kind) => Some(kind.label()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(
        ongoing,
        vec!["Abort Rebase", "Continue Rebase", "Skip Commit"]
    );
}

#[test]
fn plan_merge_lists_only_abort_merge() {
    let items = plan(true, Some(RepositoryOperation::Merge));
    let ongoing: Vec<&str> = items
        .iter()
        .filter_map(|item| match item {
            TopActionItem::Action(action) => match action.kind {
                TopActionKind::Ongoing(kind) => Some(kind.label()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(ongoing, vec!["Abort Merge"]);
}

#[test]
fn plan_cherry_pick_lists_abort_and_continue() {
    let items = plan(true, Some(RepositoryOperation::CherryPick));
    let ongoing: Vec<&str> = items
        .iter()
        .filter_map(|item| match item {
            TopActionItem::Action(action) => match action.kind {
                TopActionKind::Ongoing(kind) => Some(kind.label()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(ongoing, vec!["Abort Cherry-Pick", "Continue Cherry-Pick"]);
}

#[test]
fn plan_revert_lists_only_abort_revert() {
    let items = plan(true, Some(RepositoryOperation::Revert));
    let ongoing: Vec<&str> = items
        .iter()
        .filter_map(|item| match item {
            TopActionItem::Action(action) => match action.kind {
                TopActionKind::Ongoing(kind) => Some(kind.label()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(ongoing, vec!["Abort Revert"]);
}

#[test]
fn plan_ongoing_actions_sit_after_separator_and_before_new_branch() {
    let items = plan(true, Some(RepositoryOperation::Rebase));
    let separator = items
        .iter()
        .position(|item| matches!(item, TopActionItem::Separator))
        .unwrap();
    let new_branch = items
        .iter()
        .position(|item| {
            matches!(item, TopActionItem::Action(action) if action.kind == TopActionKind::NewBranch)
        })
        .unwrap();
    assert_eq!(new_branch, separator + 4);
}

#[test]
fn plan_all_actions_are_enabled_when_repository_has_commits() {
    for operation in [
        None,
        Some(RepositoryOperation::Merge),
        Some(RepositoryOperation::Rebase),
        Some(RepositoryOperation::CherryPick),
        Some(RepositoryOperation::Revert),
    ] {
        let items = plan(true, operation);
        for item in &items {
            if let TopActionItem::Action(action) = item {
                assert!(action.enabled, "{} for {operation:?}", action.label);
                assert_eq!(action.disabled_reason, None);
            }
        }
    }
}

#[test]
fn plan_new_branch_and_checkout_share_disabled_reason_constants() {
    let items = plan(false, None);
    assert_eq!(
        action(&items, TopActionKind::NewBranch).disabled_reason,
        Some(NEW_BRANCH_IN_EMPTY_REPOSITORY_TOOLTIP)
    );
    assert_eq!(
        action(&items, TopActionKind::CheckoutTagOrRevision).disabled_reason,
        Some(CHECKOUT_IN_EMPTY_REPOSITORY_TOOLTIP)
    );
}

#[test]
fn top_action_shortcut_for_update_project_is_update_project() {
    let shortcut = action(&plan(true, None), TopActionKind::UpdateProject)
        .shortcut_action()
        .expect("shortcut");
    assert!(shortcut.partial_eq(&git::UpdateProject));
}

#[test]
fn top_action_shortcut_for_commit_is_commit() {
    let shortcut = action(&plan(true, None), TopActionKind::Commit)
        .shortcut_action()
        .expect("shortcut");
    assert!(shortcut.partial_eq(&git::Commit));
}

#[test]
fn top_action_shortcut_for_push_is_push_dialog() {
    let shortcut = action(&plan(true, None), TopActionKind::Push)
        .shortcut_action()
        .expect("shortcut");
    assert!(shortcut.partial_eq(&git::PushDialog));
    assert!(!shortcut.partial_eq(&git::Push));
}

#[test]
fn top_action_shortcut_for_new_branch_is_new_branch() {
    let shortcut = action(&plan(true, None), TopActionKind::NewBranch)
        .shortcut_action()
        .expect("shortcut");
    assert!(shortcut.partial_eq(&git::NewBranch));
}

#[test]
fn top_action_shortcut_for_checkout_revision_is_checkout_tag_or_revision() {
    let shortcut = action(&plan(true, None), TopActionKind::CheckoutTagOrRevision)
        .shortcut_action()
        .expect("shortcut");
    assert!(shortcut.partial_eq(&git::CheckoutTagOrRevision));
}

#[test]
fn top_action_shortcut_for_new_worktree_is_the_worktree_action() {
    let shortcut = action(&plan(true, None), TopActionKind::NewWorktree)
        .shortcut_action()
        .expect("shortcut");
    let expected = git_ui_core::worktree_dialog::new_worktree_action();
    assert!(shortcut.partial_eq(&*expected));
}

#[test]
fn ongoing_actions_have_no_shortcut() {
    let items = plan(true, Some(RepositoryOperation::Rebase));
    for item in &items {
        if let TopActionItem::Action(action) = item {
            if matches!(action.kind, TopActionKind::Ongoing(_)) {
                assert!(action.shortcut_action().is_none());
            }
        }
    }
}

#[test]
fn matching_actions_skips_unknown_query() {
    assert!(matching_actions(&plan(true, None), "qqqq").is_empty());
}

#[test]
fn matching_actions_matches_commit_label_and_highlights() {
    let matched = matching_actions(&plan(true, None), "commit");
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].action.kind, TopActionKind::Commit);
    assert_eq!(matched[0].highlight_positions, vec![0, 1, 2, 3, 4, 5]);
}

#[test]
fn matching_actions_matches_checkout_label_from_word_starts() {
    let matched = matching_actions(&plan(true, None), "ctr");
    let labels: Vec<&str> = matched
        .iter()
        .map(|matched| matched.action.label.as_ref())
        .collect();
    assert_eq!(labels, vec!["Checkout Tag or Revision\u{2026}"]);
    assert_eq!(matched[0].highlight_positions, vec![0, 9, 16]);
}

#[test]
fn matching_actions_keeps_plan_order_for_shared_match() {
    let matched = matching_actions(&plan(true, None), "new");
    let kinds: Vec<TopActionKind> = matched.iter().map(|m| m.action.kind).collect();
    assert_eq!(
        kinds,
        vec![TopActionKind::NewBranch, TopActionKind::NewWorktree]
    );
}

#[test]
fn matching_actions_matches_abort_rebase_label() {
    let matched = matching_actions(&plan(true, Some(RepositoryOperation::Rebase)), "abort");
    let labels: Vec<&str> = matched
        .iter()
        .map(|matched| matched.action.label.as_ref())
        .collect();
    assert_eq!(labels, vec!["Abort Rebase"]);
}

#[test]
fn matching_actions_with_blank_query_matches_every_action() {
    let items = plan(true, Some(RepositoryOperation::Merge));
    let matched = matching_actions(&items, "");
    let actions = items
        .iter()
        .filter(|item| matches!(item, TopActionItem::Action(_)))
        .count();
    assert_eq!(matched.len(), actions);
}

#[test]
fn matching_actions_trims_query_whitespace() {
    let padded = matching_actions(&plan(true, None), "  push  ");
    let plain = matching_actions(&plan(true, None), "push");
    assert_eq!(padded.len(), 1);
    assert_eq!(plain.len(), 1);
    assert_eq!(padded[0].action.kind, plain[0].action.kind);
    assert_eq!(padded[0].score, plain[0].score);
    assert_eq!(padded[0].highlight_positions, plain[0].highlight_positions);
}

#[test]
fn matching_actions_ignores_separators_only_plan() {
    let matched = matching_actions(&[TopActionItem::Separator], "");
    assert!(matched.is_empty());
}

#[test]
fn matching_actions_empty_plan_is_empty() {
    assert!(matching_actions(&[], "commit").is_empty());
}

#[test]
fn matching_actions_exact_case_beats_folded_case_score() {
    let exact = matching_actions(&plan(true, None), "Commit");
    let folded = matching_actions(&plan(true, None), "commit");
    assert_eq!(exact.len(), 1);
    assert_eq!(folded.len(), 1);
    assert!(exact[0].score > folded[0].score);
}

#[test]
fn matching_actions_reports_higher_score_for_earlier_match() {
    let start = matching_actions(&plan(true, None), "update");
    let middle = matching_actions(&plan(true, None), "date");
    assert_eq!(start.len(), 1);
    assert_eq!(middle.len(), 1);
    assert!(start[0].score > middle[0].score);
}

#[test]
fn matching_actions_disabled_actions_keep_enabled_false() {
    let matched = matching_actions(&plan(false, None), "branch");
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].action.kind, TopActionKind::NewBranch);
    assert!(!matched[0].action.enabled);
    assert_eq!(
        matched[0].action.disabled_reason,
        Some(NEW_BRANCH_IN_EMPTY_REPOSITORY_TOOLTIP)
    );
}

#[test]
fn matching_actions_unicode_query_does_not_match_ascii_labels() {
    assert!(matching_actions(&plan(true, None), "ветка").is_empty());
    assert!(matching_actions(&plan(true, None), "🚀").is_empty());
}

#[test]
fn matching_actions_query_longer_than_labels_is_empty() {
    let long = "x".repeat(500);
    assert!(matching_actions(&plan(true, None), &long).is_empty());
}

#[test]
fn top_action_kind_equality_distinguishes_ongoing_variants() {
    assert_ne!(
        TopActionKind::Ongoing(OngoingOperationAction::AbortRebase),
        TopActionKind::Ongoing(OngoingOperationAction::AbortMerge)
    );
    assert_eq!(
        TopActionKind::Ongoing(OngoingOperationAction::SkipCommit),
        TopActionKind::Ongoing(OngoingOperationAction::SkipCommit)
    );
}

#[test]
fn top_actions_input_is_copy_and_preserves_fields() {
    let input = TopActionsInput {
        has_commits: true,
        operation: Some(RepositoryOperation::Revert),
        update_project_shows_options: false,
    };
    let copy = input;
    assert_eq!(copy, input);
    assert!(input.has_commits);
    assert_eq!(input.operation, Some(RepositoryOperation::Revert));
    assert!(!input.update_project_shows_options);
}
