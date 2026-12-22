use std::path::{Path, PathBuf};

use git::repository::{Branch, Upstream, UpstreamTracking, UpstreamTrackingStatus, Worktree};
use gpui::SharedString;

use super::*;
use crate::branch_refs::{RefKind, RefTarget};
use crate::branches_popup::DeleteRef;
use git_ui_core::worktree_dialog::{BranchMode, NewWorktreePrefill};

struct Scenario {
    target: RefTarget,
    current_branch: Option<String>,
    head_short_sha: Option<String>,
    head_sha: Option<String>,
    tag_commit_sha: Option<String>,
    has_commits: bool,
    remotes: Vec<SharedString>,
    has_tracked_branch: bool,
    tracked_branch: Option<String>,
    other_worktree: Option<PathBuf>,
    fetching: bool,
    protected_branches: Vec<String>,
}

impl Scenario {
    fn new(target: RefTarget) -> Self {
        Self {
            target,
            current_branch: Some("main".to_string()),
            head_short_sha: Some("0123abcd".to_string()),
            head_sha: Some("0123abcd4567ef89".to_string()),
            tag_commit_sha: None,
            has_commits: true,
            remotes: vec![SharedString::from("origin")],
            has_tracked_branch: true,
            tracked_branch: None,
            other_worktree: None,
            fetching: false,
            protected_branches: Vec::new(),
        }
    }

    fn context(&self) -> MenuContext<'_> {
        MenuContext {
            target: &self.target,
            current_branch: self.current_branch.as_deref(),
            head_short_sha: self.head_short_sha.as_deref(),
            head_sha: self.head_sha.as_deref(),
            tag_commit_sha: self.tag_commit_sha.as_deref(),
            has_commits: self.has_commits,
            remotes: &self.remotes,
            has_tracked_branch: self.has_tracked_branch,
            tracked_branch: self.tracked_branch.as_deref(),
            other_worktree: self.other_worktree.as_deref(),
            fetching: self.fetching,
            protected_branches: &self.protected_branches,
        }
    }

    fn plan(&self) -> Vec<MenuItemPlan> {
        menu_plan(&self.context())
    }
}

fn labels(plan: &[MenuItemPlan]) -> Vec<String> {
    plan.iter()
        .map(|item| match item {
            MenuItemPlan::Separator => "---".to_string(),
            MenuItemPlan::Item(item) if item.enabled => item.label.clone(),
            MenuItemPlan::Item(item) => format!("[disabled] {}", item.label),
            MenuItemPlan::Submenu { label, items } => format!("{label} > {} items", items.len()),
        })
        .collect()
}

fn items(plan: &[MenuItemPlan]) -> Vec<&MenuItem> {
    plan.iter()
        .filter_map(|item| match item {
            MenuItemPlan::Item(item) => Some(item),
            MenuItemPlan::Submenu { .. } => None,
            MenuItemPlan::Separator => None,
        })
        .collect()
}

fn all_items<'a>(plan: &'a [MenuItemPlan], found: &mut Vec<&'a MenuItem>) {
    for item in plan {
        match item {
            MenuItemPlan::Separator => {}
            MenuItemPlan::Item(item) => found.push(item),
            MenuItemPlan::Submenu { items, .. } => all_items(items, found),
        }
    }
}

fn find(plan: &[MenuItemPlan], action: &MenuAction) -> MenuItem {
    items(plan)
        .into_iter()
        .find(|item| &item.action == action)
        .cloned()
        .expect("menu item present")
}

fn branch(upstream: Option<(&str, UpstreamTracking)>) -> Branch {
    Branch {
        slashed_remote: None,
        is_head: false,
        ref_name: SharedString::from("refs/heads/topic"),
        upstream: upstream.map(|(name, tracking)| Upstream {
            slashed_remote: None,
            ref_name: SharedString::from(name.to_string()),
            tracking,
        }),
        most_recent_commit: None,
    }
}

fn worktree(path: &str, ref_name: Option<&str>) -> Worktree {
    Worktree {
        path: PathBuf::from(path),
        ref_name: ref_name.map(|name| SharedString::from(name.to_string())),
        sha: SharedString::from("abc"),
        is_main: false,
        is_bare: false,
    }
}

fn well_formed(plan: &[MenuItemPlan]) {
    assert!(!matches!(plan.first(), Some(MenuItemPlan::Separator)));
    assert!(!matches!(plan.last(), Some(MenuItemPlan::Separator)));
    for pair in plan.windows(2) {
        assert!(
            !(matches!(pair[0], MenuItemPlan::Separator)
                && matches!(pair[1], MenuItemPlan::Separator))
        );
    }
}

#[test]
fn context_is_detached_without_current_branch() {
    let scenario = Scenario::new(RefTarget::local("topic"));
    assert!(!scenario.context().is_detached());
    let mut detached = Scenario::new(RefTarget::local("topic"));
    detached.current_branch = None;
    assert!(detached.context().is_detached());
}

#[test]
fn context_is_current_only_for_matching_local_branch() {
    let current = Scenario::new(RefTarget::local("main"));
    assert!(current.context().is_current());
    let other = Scenario::new(RefTarget::local("topic"));
    assert!(!other.context().is_current());
    let remote = Scenario::new(RefTarget::remote("origin/main"));
    assert!(!remote.context().is_current());
    let tag = Scenario::new(RefTarget::tag("main"));
    assert!(!tag.context().is_current());
}

#[test]
fn context_is_current_matches_remote_kind_only_as_local_false() {
    let mut scenario = Scenario::new(RefTarget::remote("main"));
    scenario.current_branch = Some("main".to_string());
    assert!(!scenario.context().is_current());
    let mut detached = Scenario::new(RefTarget::local("main"));
    detached.current_branch = None;
    assert!(!detached.context().is_current());
}

#[test]
fn detached_head_tag_requires_matching_sha_on_detached_head() {
    let mut scenario = Scenario::new(RefTarget::tag("v1"));
    scenario.current_branch = None;
    scenario.tag_commit_sha = scenario.head_sha.clone();
    assert!(scenario.context().is_detached_head_tag());
    scenario.tag_commit_sha = Some("different".to_string());
    assert!(!scenario.context().is_detached_head_tag());
    scenario.tag_commit_sha = scenario.head_sha.clone();
    scenario.current_branch = Some("main".to_string());
    assert!(!scenario.context().is_detached_head_tag());
}

#[test]
fn detached_head_tag_requires_head_sha() {
    let mut scenario = Scenario::new(RefTarget::tag("v1"));
    scenario.current_branch = None;
    scenario.tag_commit_sha = scenario.head_sha.clone();
    scenario.head_sha = None;
    assert!(!scenario.context().is_detached_head_tag());
}

#[test]
fn detached_head_tag_is_false_for_local_branch() {
    let mut scenario = Scenario::new(RefTarget::local("main"));
    scenario.current_branch = None;
    scenario.tag_commit_sha = scenario.head_sha.clone();
    assert!(!scenario.context().is_detached_head_tag());
}

#[test]
fn current_label_quotes_current_branch() {
    let scenario = Scenario::new(RefTarget::local("topic"));
    assert_eq!(scenario.context().current_label(), "'main'");
}

#[test]
fn current_label_falls_back_to_head_short_sha_then_head() {
    let mut scenario = Scenario::new(RefTarget::local("topic"));
    scenario.current_branch = None;
    assert_eq!(scenario.context().current_label(), "'0123abcd'");
    scenario.head_short_sha = None;
    assert_eq!(scenario.context().current_label(), "'HEAD'");
}

#[test]
fn current_label_uses_quoted_ref_truncation_for_long_names() {
    let mut scenario = Scenario::new(RefTarget::local("topic"));
    let long = format!("feature/{}", "x".repeat(60));
    scenario.current_branch = Some(long.clone());
    assert_eq!(
        scenario.context().current_label(),
        crate::branch_operations::quoted_ref_label(&long)
    );
}

#[test]
fn context_has_remotes_reflects_remote_list() {
    let mut scenario = Scenario::new(RefTarget::local("topic"));
    assert!(scenario.context().has_remotes());
    scenario.remotes.clear();
    assert!(!scenario.context().has_remotes());
}

#[test]
fn current_local_branch_plan_omits_self_actions() {
    let plan = Scenario::new(RefTarget::local("main")).plan();
    let actions: Vec<&MenuAction> = items(&plan).iter().map(|item| &item.action).collect();
    assert!(!actions.contains(&&MenuAction::Checkout));
    assert!(!actions.contains(&&MenuAction::CheckoutAndRebase));
    assert!(!actions.contains(&&MenuAction::CompareWithCurrent));
    assert!(!actions.contains(&&MenuAction::RebaseCurrentOnto));
    assert!(!actions.contains(&&MenuAction::MergeIntoCurrent));
    assert!(!actions.contains(&&MenuAction::Delete));
    assert!(actions.contains(&&MenuAction::NewBranchFrom));
    assert!(actions.contains(&&MenuAction::ShowDiffWithWorkingTree));
    assert!(actions.contains(&&MenuAction::NewWorktreeFrom));
    assert!(actions.contains(&&MenuAction::Update));
    assert!(actions.contains(&&MenuAction::Push));
    assert!(actions.contains(&&MenuAction::Rename));
    well_formed(&plan);
}

#[test]
fn non_current_local_branch_plan_offers_checkout_compare_integrate_and_delete() {
    let plan = Scenario::new(RefTarget::local("topic")).plan();
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::Checkout)
    );
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::CheckoutAndRebase)
    );
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::CompareWithCurrent)
    );
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::RebaseCurrentOnto)
    );
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::MergeIntoCurrent)
    );
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::Delete)
    );
    well_formed(&plan);
}

#[test]
fn local_branch_plan_labels_reference_target_and_current() {
    let plan = Scenario::new(RefTarget::local("topic")).plan();
    assert_eq!(
        labels(&plan),
        vec![
            "Checkout",
            "New Branch from 'topic'…",
            "Checkout and Rebase onto 'main'",
            "Checkout and Update",
            "---",
            "Compare with 'main'",
            "Show Diff with Working Tree",
            "---",
            "Rebase 'main' onto 'topic'",
            "Merge 'topic' into 'main'",
            "---",
            "New Worktree from 'topic'…",
            "---",
            "Update",
            "Push…",
            "---",
            "Rename…",
            "Delete",
        ]
    );
}

#[test]
fn local_branch_plan_with_multiple_remotes_keeps_single_update_item() {
    let mut scenario = Scenario::new(RefTarget::local("topic"));
    scenario.remotes = vec![
        SharedString::from("origin"),
        SharedString::from("upstream"),
        SharedString::from("fork"),
    ];
    let plan = scenario.plan();
    assert_eq!(
        items(&plan)
            .iter()
            .filter(|item| item.action == MenuAction::Update)
            .count(),
        1
    );
}

#[test]
fn local_branch_without_remotes_omits_update_and_checkout_update() {
    let mut scenario = Scenario::new(RefTarget::local("topic"));
    scenario.remotes.clear();
    let plan = scenario.plan();
    assert!(
        items(&plan)
            .iter()
            .all(|item| item.action != MenuAction::Update)
    );
    assert!(
        items(&plan)
            .iter()
            .all(|item| item.action != MenuAction::CheckoutAndUpdate)
    );
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::Push)
    );
}

#[test]
fn local_branch_without_tracked_branch_disables_update_with_reason() {
    let mut scenario = Scenario::new(RefTarget::local("feature/login"));
    scenario.has_tracked_branch = false;
    let plan = scenario.plan();
    let update = find(&plan, &MenuAction::Update);
    assert!(!update.enabled);
    assert_eq!(
        update.tooltip.as_deref(),
        Some("Tracked branch is not configured for 'feature/login'")
    );
    let checkout_update = find(&plan, &MenuAction::CheckoutAndUpdate);
    assert!(!checkout_update.enabled);
    assert_eq!(
        checkout_update.tooltip.as_deref(),
        Some("Tracked branch is not configured for 'feature/login'")
    );
}

#[test]
fn local_branch_fetching_disables_update_only() {
    let mut scenario = Scenario::new(RefTarget::local("topic"));
    scenario.fetching = true;
    let plan = scenario.plan();
    let update = find(&plan, &MenuAction::Update);
    assert!(!update.enabled);
    assert_eq!(update.tooltip.as_deref(), Some(FETCH_IN_PROGRESS_TOOLTIP));
    let checkout_update = find(&plan, &MenuAction::CheckoutAndUpdate);
    assert!(checkout_update.enabled);
    assert_eq!(checkout_update.tooltip, None);
}

#[test]
fn current_local_branch_without_tracked_branch_disables_update() {
    let mut scenario = Scenario::new(RefTarget::local("main"));
    scenario.has_tracked_branch = false;
    let plan = scenario.plan();
    let update = find(&plan, &MenuAction::Update);
    assert!(!update.enabled);
    assert!(
        update
            .tooltip
            .as_deref()
            .is_some_and(|tooltip| tooltip.contains("'main'"))
    );
}

#[test]
fn local_branch_with_other_worktree_opens_worktree_and_skips_rebase_checkout() {
    let mut scenario = Scenario::new(RefTarget::local("topic"));
    scenario.other_worktree = Some(PathBuf::from("/work/topic-worktree"));
    let plan = scenario.plan();
    let open = find(
        &plan,
        &MenuAction::OpenWorktree {
            path: PathBuf::from("/work/topic-worktree"),
        },
    );
    assert!(open.enabled);
    assert!(
        items(&plan)
            .iter()
            .all(|item| item.action != MenuAction::CheckoutAndRebase)
    );
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::CheckoutAndUpdate)
    );
}

#[test]
fn local_branch_without_other_worktree_offers_rebase_checkout() {
    let plan = Scenario::new(RefTarget::local("topic")).plan();
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::CheckoutAndRebase)
    );
    assert!(
        items(&plan)
            .iter()
            .all(|item| !matches!(item.action, MenuAction::OpenWorktree { .. }))
    );
}

#[test]
fn detached_head_local_branch_disables_rebase_with_tooltip() {
    let mut scenario = Scenario::new(RefTarget::local("topic"));
    scenario.current_branch = None;
    let plan = scenario.plan();
    let rebase = find(&plan, &MenuAction::RebaseCurrentOnto);
    assert!(!rebase.enabled);
    assert_eq!(
        rebase.tooltip.as_deref(),
        Some(DETACHED_HEAD_REBASE_TOOLTIP)
    );
    assert!(rebase.label.contains("'0123abcd'"));
}

#[test]
fn detached_head_without_short_sha_uses_head_in_labels() {
    let mut scenario = Scenario::new(RefTarget::local("topic"));
    scenario.current_branch = None;
    scenario.head_short_sha = None;
    let plan = scenario.plan();
    assert_eq!(
        find(&plan, &MenuAction::CheckoutAndRebase).label,
        "Checkout and Rebase onto 'HEAD'"
    );
    assert_eq!(
        find(&plan, &MenuAction::CompareWithCurrent).label,
        "Compare with 'HEAD'"
    );
    assert_eq!(
        find(&plan, &MenuAction::RebaseCurrentOnto).label,
        "Rebase 'HEAD' onto 'topic'"
    );
    assert_eq!(
        find(&plan, &MenuAction::MergeIntoCurrent).label,
        "Merge 'topic' into 'HEAD'"
    );
}

#[test]
fn local_tracked_branch_submenu_follows_push_and_retargets_items() {
    let mut scenario = Scenario::new(RefTarget::local("topic"));
    scenario.tracked_branch = Some("origin/topic".to_string());
    let plan = scenario.plan();
    let push_index = plan
        .iter()
        .position(
            |item| matches!(item, MenuItemPlan::Item(item) if item.action == MenuAction::Push),
        )
        .unwrap();
    let Some(MenuItemPlan::Submenu {
        label,
        items: submenu,
    }) = plan.get(push_index + 1)
    else {
        panic!("tracked branch submenu after push");
    };
    assert_eq!(label, "Tracked Branch 'origin/topic'");
    let remote = RefTarget::remote("origin/topic");
    for item in submenu.iter().filter_map(|item| match item {
        MenuItemPlan::Item(item) => Some(item),
        _ => None,
    }) {
        assert_eq!(item.target.as_ref(), Some(&remote), "{}", item.label);
    }
    assert!(submenu.iter().any(|item| matches!(
        item,
        MenuItemPlan::Item(item) if item.action == MenuAction::PullUsingMerge
    )));
}

#[test]
fn local_without_tracked_branch_has_no_submenu() {
    let plan = Scenario::new(RefTarget::local("topic")).plan();
    assert!(
        plan.iter()
            .all(|item| !matches!(item, MenuItemPlan::Submenu { .. }))
    );
}

#[test]
fn remote_branch_plan_has_no_self_integration_actions() {
    let plan = Scenario::new(RefTarget::remote("origin/main")).plan();
    let actions: Vec<&MenuAction> = items(&plan).iter().map(|item| &item.action).collect();
    assert!(!actions.contains(&&MenuAction::Update));
    assert!(!actions.contains(&&MenuAction::Push));
    assert!(!actions.contains(&&MenuAction::Rename));
    assert!(actions.contains(&&MenuAction::Checkout));
    assert!(actions.contains(&&MenuAction::NewBranchFrom));
    assert!(actions.contains(&&MenuAction::CheckoutAndRebase));
    assert!(actions.contains(&&MenuAction::CompareWithCurrent));
    assert!(actions.contains(&&MenuAction::RebaseCurrentOnto));
    assert!(actions.contains(&&MenuAction::MergeIntoCurrent));
    assert!(actions.contains(&&MenuAction::PullUsingRebase));
    assert!(actions.contains(&&MenuAction::PullUsingMerge));
    assert!(actions.contains(&&MenuAction::Delete));
}

#[test]
fn remote_branch_plan_labels_match_action_text() {
    let plan = Scenario::new(RefTarget::remote("origin/feature/x")).plan();
    assert_eq!(
        labels(&plan),
        vec![
            "Checkout",
            "New Branch from 'origin/feature/x'…",
            "Checkout and Rebase onto 'main'",
            "---",
            "Compare with 'main'",
            "Show Diff with Working Tree",
            "---",
            "Rebase 'main' onto 'origin/feature/x'",
            "Merge 'origin/feature/x' into 'main'",
            "---",
            "New Worktree from 'origin/feature/x'…",
            "---",
            "Pull into 'main' Using Rebase",
            "Pull into 'main' Using Merge",
            "---",
            "Delete",
        ]
    );
}

#[test]
fn remote_branch_protected_by_pattern_disables_delete() {
    let mut scenario = Scenario::new(RefTarget::remote("origin/main"));
    scenario.protected_branches = vec!["main".to_string()];
    let plan = scenario.plan();
    let delete = find(&plan, &MenuAction::Delete);
    assert!(!delete.enabled);
    assert_eq!(
        delete.tooltip.as_deref(),
        Some(PROTECTED_BRANCH_DELETE_TOOLTIP)
    );
}

#[test]
fn remote_branch_protected_by_glob_disables_delete() {
    let mut scenario = Scenario::new(RefTarget::remote("origin/release/2.0"));
    scenario.protected_branches = vec!["release/.*".to_string()];
    let plan = scenario.plan();
    let delete = find(&plan, &MenuAction::Delete);
    assert!(!delete.enabled);
    assert_eq!(
        delete.tooltip.as_deref(),
        Some(PROTECTED_BRANCH_DELETE_TOOLTIP)
    );
}

#[test]
fn remote_branch_not_protected_enables_delete() {
    let mut scenario = Scenario::new(RefTarget::remote("origin/feature/x"));
    scenario.protected_branches = vec!["main".to_string(), "master".to_string()];
    let plan = scenario.plan();
    let delete = find(&plan, &MenuAction::Delete);
    assert!(delete.enabled);
    assert_eq!(delete.tooltip, None);
}

#[test]
fn remote_branch_with_detached_head_still_allows_checkout_and_pull() {
    let mut scenario = Scenario::new(RefTarget::remote("origin/topic"));
    scenario.current_branch = None;
    let plan = scenario.plan();
    assert!(find(&plan, &MenuAction::Checkout).enabled);
    assert!(find(&plan, &MenuAction::PullUsingMerge).enabled);
    let rebase = find(&plan, &MenuAction::RebaseCurrentOnto);
    assert!(!rebase.enabled);
    assert_eq!(
        rebase.tooltip.as_deref(),
        Some(DETACHED_HEAD_REBASE_TOOLTIP)
    );
}

#[test]
fn tag_plan_without_remote_omits_push_group() {
    let mut scenario = Scenario::new(RefTarget::tag("v1.0"));
    scenario.remotes.clear();
    let plan = scenario.plan();
    assert!(
        items(&plan)
            .iter()
            .all(|item| !matches!(item.action, MenuAction::PushTag { .. }))
    );
    assert_eq!(
        labels(&plan),
        vec![
            "Checkout",
            "---",
            "Show Diff with Working Tree",
            "---",
            "Merge 'v1.0' into 'main'",
            "---",
            "New Worktree from 'v1.0'…",
            "---",
            "Delete",
        ]
    );
}

#[test]
fn tag_plan_with_five_remotes_lists_push_items_directly() {
    let mut scenario = Scenario::new(RefTarget::tag("v1.0"));
    scenario.remotes = (0..5)
        .map(|index| SharedString::from(format!("remote{index}")))
        .collect();
    let plan = scenario.plan();
    let push_items: Vec<String> = items(&plan)
        .into_iter()
        .filter_map(|item| match &item.action {
            MenuAction::PushTag { remote } => Some(format!("Push to {remote}")),
            _ => None,
        })
        .collect();
    assert_eq!(push_items.len(), 5);
    assert_eq!(push_items[0], "Push to remote0");
    assert!(
        plan.iter()
            .all(|item| !matches!(item, MenuItemPlan::Submenu { .. }))
    );
}

#[test]
fn tag_plan_with_six_remotes_collapses_push_into_submenu() {
    let mut scenario = Scenario::new(RefTarget::tag("v1.0"));
    scenario.remotes = (0..6)
        .map(|index| SharedString::from(format!("remote{index}")))
        .collect();
    let plan = scenario.plan();
    let Some(MenuItemPlan::Submenu { label, items: push }) = plan
        .iter()
        .find(|item| matches!(item, MenuItemPlan::Submenu { .. }))
    else {
        panic!("push tag submenu present");
    };
    assert_eq!(label, "Push Tag");
    assert_eq!(push.len(), 6);
    match &push[5] {
        MenuItemPlan::Item(item) => {
            assert_eq!(item.label, "Push to remote5");
            assert_eq!(
                item.action,
                MenuAction::PushTag {
                    remote: SharedString::from("remote5")
                }
            );
        }
        _ => panic!("submenu items are direct items"),
    }
}

#[test]
fn tag_under_detached_head_hides_checkout_merge_and_delete() {
    let mut scenario = Scenario::new(RefTarget::tag("v1.0"));
    scenario.current_branch = None;
    scenario.tag_commit_sha = scenario.head_sha.clone();
    let plan = scenario.plan();
    assert!(
        items(&plan)
            .iter()
            .all(|item| item.action != MenuAction::Checkout)
    );
    assert!(
        items(&plan)
            .iter()
            .all(|item| item.action != MenuAction::MergeIntoCurrent)
    );
    assert!(
        items(&plan)
            .iter()
            .all(|item| item.action != MenuAction::Delete)
    );
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::ShowDiffWithWorkingTree)
    );
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::NewWorktreeFrom)
    );
}

#[test]
fn tag_under_detached_head_at_other_commit_keeps_checkout_merge_delete() {
    let mut scenario = Scenario::new(RefTarget::tag("v1.0"));
    scenario.current_branch = None;
    scenario.tag_commit_sha = Some("other".to_string());
    let plan = scenario.plan();
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::Checkout)
    );
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::MergeIntoCurrent)
    );
    assert!(
        items(&plan)
            .iter()
            .any(|item| item.action == MenuAction::Delete)
    );
}

#[test]
fn empty_repository_disables_every_item_including_submenus() {
    let mut scenario = Scenario::new(RefTarget::local("topic"));
    scenario.has_commits = false;
    scenario.tracked_branch = Some("origin/topic".to_string());
    let plan = scenario.plan();
    let mut found = Vec::new();
    all_items(&plan, &mut found);
    assert!(!found.is_empty());
    assert!(found.iter().all(|item| !item.enabled));
    assert!(
        found
            .iter()
            .all(|item| item.tooltip.as_deref() == Some(EMPTY_REPOSITORY_TOOLTIP))
    );
}

#[test]
fn empty_repository_leaves_separators_in_place() {
    let mut scenario = Scenario::new(RefTarget::remote("origin/topic"));
    scenario.has_commits = false;
    let plan = scenario.plan();
    assert!(
        plan.iter()
            .any(|item| matches!(item, MenuItemPlan::Separator))
    );
    well_formed(&plan);
}

#[test]
fn join_groups_skips_empty_groups_and_separates_non_empty_ones() {
    let plan = join_groups(vec![
        Vec::new(),
        vec![MenuItemPlan::Item(MenuItem::new(
            MenuAction::Checkout,
            "Checkout",
        ))],
        Vec::new(),
        vec![MenuItemPlan::Item(MenuItem::new(
            MenuAction::Delete,
            "Delete",
        ))],
    ]);
    assert_eq!(labels(&plan), vec!["Checkout", "---", "Delete"]);
}

#[test]
fn join_groups_with_only_empty_groups_is_empty() {
    assert!(join_groups(vec![Vec::new(), Vec::new()]).is_empty());
}

#[test]
fn disable_for_empty_repository_reaches_nested_items() {
    let mut plan = vec![
        MenuItemPlan::Item(MenuItem::new(MenuAction::Update, "Update")),
        MenuItemPlan::Separator,
        MenuItemPlan::Submenu {
            label: "Sub".to_string(),
            items: vec![MenuItemPlan::Item(MenuItem::new(
                MenuAction::Delete,
                "Delete",
            ))],
        },
    ];
    disable_for_empty_repository(&mut plan);
    assert_eq!(
        labels(&plan),
        vec!["[disabled] Update", "---", "Sub > 1 items"]
    );
    let MenuItemPlan::Submenu { items, .. } = &plan[2] else {
        panic!("submenu");
    };
    assert_eq!(labels(items), vec!["[disabled] Delete"]);
}

#[test]
fn retarget_sets_target_recursively_excluding_separators() {
    let target = RefTarget::remote("origin/main");
    let mut plan = vec![
        MenuItemPlan::Item(MenuItem::new(MenuAction::Checkout, "Checkout")),
        MenuItemPlan::Separator,
        MenuItemPlan::Submenu {
            label: "Sub".to_string(),
            items: vec![MenuItemPlan::Item(MenuItem::new(
                MenuAction::Delete,
                "Delete",
            ))],
        },
    ];
    retarget(&mut plan, &target);
    let MenuItemPlan::Item(first) = &plan[0] else {
        panic!("item");
    };
    assert_eq!(first.target.as_ref(), Some(&target));
    let MenuItemPlan::Submenu { items, .. } = &plan[2] else {
        panic!("submenu");
    };
    let MenuItemPlan::Item(second) = &items[0] else {
        panic!("nested item");
    };
    assert_eq!(second.target.as_ref(), Some(&target));
}

#[test]
fn menu_item_new_defaults_to_enabled_without_target() {
    let item = MenuItem::new(MenuAction::Checkout, "Checkout");
    assert!(item.enabled);
    assert_eq!(item.tooltip, None);
    assert_eq!(item.target, None);
    assert_eq!(item.label, "Checkout");
}

#[test]
fn menu_item_disabled_sets_reason() {
    let item = MenuItem::new(MenuAction::Update, "Update").disabled("not configured");
    assert!(!item.enabled);
    assert_eq!(item.tooltip.as_deref(), Some("not configured"));
}

#[test]
fn menu_item_target_or_prefers_explicit_target() {
    let menu_target = RefTarget::local("main");
    let mut item = MenuItem::new(MenuAction::Push, "Push…");
    assert_eq!(item.target_or(&menu_target), &menu_target);
    item.target = Some(RefTarget::remote("origin/main"));
    assert_eq!(
        item.target_or(&menu_target),
        &RefTarget::remote("origin/main")
    );
}

#[test]
fn shortcut_action_only_for_push_and_root_delete() {
    let push =
        shortcut_action(&MenuItem::new(MenuAction::Push, "Push…"), false).expect("push shortcut");
    assert!(push.partial_eq(&git::PushDialog));
    let delete = shortcut_action(&MenuItem::new(MenuAction::Delete, "Delete"), true)
        .expect("delete shortcut");
    assert!(delete.partial_eq(&DeleteRef));
    assert!(shortcut_action(&MenuItem::new(MenuAction::Delete, "Delete"), false).is_none());
    let mut tracked = MenuItem::new(MenuAction::Delete, "Delete");
    tracked.target = Some(RefTarget::remote("origin/main"));
    assert!(shortcut_action(&tracked, true).is_none());
}

#[test]
fn shortcut_action_is_none_for_unrelated_actions() {
    for action in [
        MenuAction::Checkout,
        MenuAction::NewBranchFrom,
        MenuAction::CompareWithCurrent,
        MenuAction::ShowDiffWithWorkingTree,
        MenuAction::Update,
        MenuAction::PullUsingRebase,
        MenuAction::PullUsingMerge,
        MenuAction::Rename,
        MenuAction::NewWorktreeFrom,
    ] {
        assert!(
            shortcut_action(&MenuItem::new(action.clone(), "label"), true).is_none(),
            "{action:?}"
        );
    }
}

#[test]
fn tracked_remote_branch_returns_none_without_upstream() {
    assert_eq!(tracked_remote_branch(&branch(None)), None);
}

#[test]
fn tracked_remote_branch_strips_remote_prefix() {
    let branch = branch(Some((
        "refs/remotes/origin/topic",
        UpstreamTracking::Tracked(UpstreamTrackingStatus {
            ahead: 2,
            behind: 1,
        }),
    )));
    assert_eq!(
        tracked_remote_branch(&branch).as_deref(),
        Some("origin/topic")
    );
}

#[test]
fn tracked_remote_branch_returns_none_for_gone_upstream() {
    let branch = branch(Some(("refs/remotes/origin/topic", UpstreamTracking::Gone)));
    assert_eq!(tracked_remote_branch(&branch), None);
}

#[test]
fn tracked_remote_branch_returns_none_for_local_or_tag_upstream() {
    assert_eq!(
        tracked_remote_branch(&branch(Some(("refs/heads/main", UpstreamTracking::Gone)))),
        None
    );
    assert_eq!(
        tracked_remote_branch(&branch(Some(("refs/tags/v1", UpstreamTracking::Gone)))),
        None
    );
}

#[test]
fn worktree_with_branch_requires_exact_refs_heads_match() {
    let worktrees = vec![
        worktree("/work/detached", None),
        worktree("/work/tag", Some("refs/tags/topic")),
        worktree("/work/topic", Some("refs/heads/topic")),
        worktree("/work/topic2", Some("refs/heads/topic")),
    ];
    assert_eq!(
        worktree_with_branch("topic", &worktrees),
        Some(Path::new("/work/topic"))
    );
    assert_eq!(worktree_with_branch("main", &worktrees), None);
    assert_eq!(worktree_with_branch("", &worktrees), None);
}

#[test]
fn worktree_with_branch_handles_nested_branch_names() {
    let worktrees = vec![worktree("/work/feature", Some("refs/heads/feature/login"))];
    assert_eq!(
        worktree_with_branch("feature/login", &worktrees),
        Some(Path::new("/work/feature"))
    );
    assert_eq!(worktree_with_branch("feature", &worktrees), None);
}

#[test]
fn worktree_prefill_for_local_branch_selects_existing() {
    assert_eq!(
        worktree_prefill(&RefTarget::local("feature/x")),
        NewWorktreePrefill {
            repository: None,
            mode: Some(BranchMode::Existing),
            branch_name: None,
            git_ref: Some("feature/x".to_string()),
        }
    );
}

#[test]
fn worktree_prefill_for_remote_branch_selects_existing_with_full_name() {
    assert_eq!(
        worktree_prefill(&RefTarget::remote("origin/feature/x")),
        NewWorktreePrefill {
            repository: None,
            mode: Some(BranchMode::Existing),
            branch_name: None,
            git_ref: Some("origin/feature/x".to_string()),
        }
    );
}

#[test]
fn worktree_prefill_for_tag_creates_new_branch_from_tag_ref() {
    assert_eq!(
        worktree_prefill(&RefTarget::tag("v1.0")),
        NewWorktreePrefill {
            repository: None,
            mode: Some(BranchMode::New),
            branch_name: None,
            git_ref: Some("refs/tags/v1.0".to_string()),
        }
    );
}

fn named_branch(name: &str, is_head: bool) -> Branch {
    Branch {
        slashed_remote: None,
        is_head,
        ref_name: SharedString::from(format!("refs/heads/{name}")),
        upstream: None,
        most_recent_commit: None,
    }
}

fn named_remote_branch(name: &str) -> Branch {
    Branch {
        slashed_remote: None,
        is_head: false,
        ref_name: SharedString::from(format!("refs/remotes/{name}")),
        upstream: None,
        most_recent_commit: None,
    }
}

#[test]
fn worktree_prefill_for_a_free_local_branch_checks_it_out() {
    let branches = [named_branch("main", true), named_branch("topic", false)];
    assert_eq!(
        worktree_prefill_for(&RefTarget::local("topic"), &branches, &[]),
        NewWorktreePrefill {
            repository: None,
            mode: Some(BranchMode::Existing),
            branch_name: None,
            git_ref: Some("topic".to_string()),
        }
    );
}

#[test]
fn worktree_prefill_for_the_current_branch_starts_a_new_branch_from_it() {
    let branches = [named_branch("main", true), named_branch("topic", false)];
    assert_eq!(
        worktree_prefill_for(&RefTarget::local("main"), &branches, &[]),
        NewWorktreePrefill {
            repository: None,
            mode: Some(BranchMode::New),
            branch_name: None,
            git_ref: Some("main".to_string()),
        }
    );
}

#[test]
fn worktree_prefill_for_a_local_branch_checked_out_elsewhere_starts_a_new_branch_from_it() {
    let branches = [named_branch("main", true), named_branch("topic", false)];
    let worktrees = [worktree("/work/topic", Some("refs/heads/topic"))];
    assert_eq!(
        worktree_prefill_for(&RefTarget::local("topic"), &branches, &worktrees),
        NewWorktreePrefill {
            repository: None,
            mode: Some(BranchMode::New),
            branch_name: None,
            git_ref: Some("topic".to_string()),
        }
    );
}

#[test]
fn worktree_prefill_for_a_remote_only_branch_tracks_it() {
    let branches = [
        named_branch("main", true),
        named_remote_branch("origin/main"),
        named_remote_branch("origin/review"),
    ];
    assert_eq!(
        worktree_prefill_for(&RefTarget::remote("origin/review"), &branches, &[]),
        NewWorktreePrefill {
            repository: None,
            mode: Some(BranchMode::Existing),
            branch_name: None,
            git_ref: Some("origin/review".to_string()),
        }
    );
}

#[test]
fn worktree_prefill_for_a_remote_branch_with_a_free_local_twin_checks_the_twin_out() {
    let branches = [
        named_branch("main", true),
        named_branch("topic", false),
        named_remote_branch("origin/main"),
        named_remote_branch("origin/topic"),
    ];
    assert_eq!(
        worktree_prefill_for(&RefTarget::remote("origin/topic"), &branches, &[]),
        NewWorktreePrefill {
            repository: None,
            mode: Some(BranchMode::Existing),
            branch_name: None,
            git_ref: Some("origin/topic".to_string()),
        }
    );
}

#[test]
fn worktree_prefill_for_a_remote_branch_whose_local_twin_is_checked_out_starts_a_new_branch() {
    let branches = [
        named_branch("main", true),
        named_branch("topic", false),
        named_remote_branch("origin/main"),
        named_remote_branch("origin/topic"),
    ];
    let worktrees = [worktree("/work/topic", Some("refs/heads/topic"))];
    assert_eq!(
        worktree_prefill_for(&RefTarget::remote("origin/topic"), &branches, &worktrees),
        NewWorktreePrefill {
            repository: None,
            mode: Some(BranchMode::New),
            branch_name: None,
            git_ref: Some("origin/topic".to_string()),
        }
    );
}

#[test]
fn worktree_prefill_for_a_tag_starts_a_new_branch_from_the_tag() {
    assert_eq!(
        worktree_prefill_for(&RefTarget::tag("v1.0"), &[], &[]),
        NewWorktreePrefill {
            repository: None,
            mode: Some(BranchMode::New),
            branch_name: None,
            git_ref: Some("refs/tags/v1.0".to_string()),
        }
    );
}

#[test]
fn new_worktree_from_label_quotes_verbatim() {
    assert_eq!(new_worktree_from_label("main"), "New Worktree from 'main'…");
    assert_eq!(
        new_worktree_from_label("a/b'c"),
        "New Worktree from 'a/b'c'…"
    );
}

#[test]
fn tracked_branch_submenu_label_and_items_use_remote_target() {
    let scenario = Scenario::new(RefTarget::local("topic"));
    let target = RefTarget::remote("origin/topic");
    let submenu = tracked_branch_submenu(&scenario.context(), "origin/topic");
    let MenuItemPlan::Submenu { label, items } = submenu else {
        panic!("submenu");
    };
    assert_eq!(label, "Tracked Branch 'origin/topic'");
    for item in items.iter().filter_map(|item| match item {
        MenuItemPlan::Item(item) => Some(item),
        _ => None,
    }) {
        assert_eq!(item.target.as_ref(), Some(&target), "{}", item.label);
    }
}

#[test]
fn menu_plan_kinds_follow_target_kind() {
    assert_eq!(RefTarget::local("a").kind, RefKind::Local);
    assert_eq!(RefTarget::remote("o/a").kind, RefKind::Remote);
    assert_eq!(RefTarget::tag("v1").kind, RefKind::Tag);
}
