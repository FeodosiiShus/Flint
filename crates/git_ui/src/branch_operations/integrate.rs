#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2355 lines")
)]
use anyhow::Result;
use collections::HashSet;
use db::kvp::KeyValueStore;
use git::Oid;
use git::repository::{
    Branch, FetchOptions, GitFailure, GitFailureKind, MergeOutcome, Remote, RepositoryOperation,
};
use git::repository::{RepoPath, split_remote_branch};
use git::status::{DiffTreeType, FileStatus, StatusCode, TreeDiff, TreeDiffStatus};
use gpui::{App, AsyncWindowContext, PromptButton, PromptLevel, SharedString, Window};
use project::project_settings::ProjectSettings;
use regex::Regex;
use settings::Settings as _;
use util::{ResultExt as _, rel_path::RelPath};

use super::ongoing::{
    self, RebaseReport, UpdateConflicts, UpdateProgress, keep_stash_for_operation,
};
use super::push_dialog::RejectedPushOutcome;
use super::smart_operation::{
    RestoreLabels, SmartChoice, SmartOperation, UPDATE_OPERATION_TITLE, confirm_smart_operation,
    forget_operation_stash, local_changes_not_restored_notice, report_failed_restore,
    restore_local_changes, stash_local_changes, stash_message_now,
};
use super::update_dialog::{
    FixTrackedBranchDialog, ResetTarget, TrackedBranchChoice, UpdateOptionsDialog,
};
use super::{
    BranchContext, BranchNotice, UPDATE_BRANCHES_PROGRESS_TITLE, UPDATE_PROGRESS_TITLE,
    error_notice, merging_progress_title, quoted_ref_label, rebasing_onto_progress_title,
};
use crate::branch_refs::{RefKind, RefTarget, remote_names};
use crate::merge_tool::conflict_resolution::{
    ConflictParams, ResolveMode, ResolveOutcome, ResolverBehavior,
};

const UPDATE_METHOD_KEY: &str = "git_update_method";
const SHOW_UPDATE_OPTIONS_KEY: &str = "git_update_show_options";
const COMMIT_COUNT_LIMIT: usize = 10_000;
const DETACHED_HEAD_LABEL: &str = "HEAD";
const MERGE_OPERATION_TITLE: &str = "merge";
const RESET_OPERATION_TITLE: &str = "reset";
const VIEW_COMMITS_LABEL: &str = "View Commits";
const NO_TRACKED_BRANCH_TITLE: &str = "Cannot update";
const CHOOSE_UPSTREAM_BRANCH_LABEL: &str = "Choose upstream branch";
const PUBLISHED_COMMIT_DETAIL: &str = "You are trying to rebase some commits already pushed to a protected branch.\n\nRebasing them would duplicate commits, which is not recommended and most likely unwanted.";
const MERGE_NOT_COMMITTED_MESSAGE: &str = "The merge is not committed yet.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateMethod {
    #[default]
    Merge,
    Rebase,
}

impl UpdateMethod {
    pub fn label(self) -> &'static str {
        match self {
            Self::Merge => "Merge",
            Self::Rebase => "Rebase",
        }
    }

    fn stored_value(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Rebase => "rebase",
        }
    }

    fn from_stored(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("rebase") => Self::Rebase,
            _ => Self::Merge,
        }
    }
}

pub fn saved_update_method(cx: &App) -> UpdateMethod {
    let stored = KeyValueStore::global(cx)
        .read_kvp(UPDATE_METHOD_KEY)
        .log_err()
        .flatten();
    UpdateMethod::from_stored(stored.as_deref())
}

pub fn save_update_method(method: UpdateMethod, cx: &App) {
    write_preference(UPDATE_METHOD_KEY, method.stored_value().to_string(), cx);
}

pub fn should_show_update_options(cx: &App) -> bool {
    let stored = KeyValueStore::global(cx)
        .read_kvp(SHOW_UPDATE_OPTIONS_KEY)
        .log_err()
        .flatten();
    stored.as_deref().map(str::trim) != Some("false")
}

pub fn set_show_update_options(show: bool, cx: &App) {
    write_preference(SHOW_UPDATE_OPTIONS_KEY, show.to_string(), cx);
}

fn write_preference(key: &'static str, value: String, cx: &App) {
    let store = KeyValueStore::global(cx);
    db::write_and_log(cx, move || async move {
        store.write_kvp(key.to_string(), value).await
    });
}

pub fn merge_into_current(
    context: BranchContext,
    target: RefTarget,
    window: &mut Window,
    cx: &mut App,
) {
    let failure_title = format!("Could Not Merge {}", target.name);
    let saving = context.save_documents(cx);
    let progress = context.start_progress(merging_progress_title(&target.name), cx);
    window
        .spawn(cx, async move |cx| {
            saving.await;
            if let Err(error) = merge_flow(&context, &target, cx).await {
                notify_failure(&context, failure_title, &error, cx);
            }
            drop(progress);
        })
        .detach();
}

pub fn rebase_current_onto(
    context: BranchContext,
    target: RefTarget,
    window: &mut Window,
    cx: &mut App,
) {
    let saving = context.save_documents(cx);
    let progress = context.start_progress(rebasing_onto_progress_title(&target.name), cx);
    window
        .spawn(cx, async move |cx| {
            saving.await;
            if let Err(error) = rebase_flow(&context, &target, cx).await {
                notify_failure(&context, "Rebase failed", &error, cx);
            }
            drop(progress);
        })
        .detach();
}

pub fn pull_into_current(
    context: BranchContext,
    target: RefTarget,
    rebase: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let saving = context.save_documents(cx);
    let progress = context.start_progress(UPDATE_PROGRESS_TITLE, cx);
    window
        .spawn(cx, async move |cx| {
            saving.await;
            if let Err(error) = pull_flow(&context, &target, rebase, cx).await {
                notify_failure(&context, "Update failed", &error, cx);
            }
            drop(progress);
        })
        .detach();
}

pub fn update_branch(context: BranchContext, target: RefTarget, window: &mut Window, cx: &mut App) {
    update_branches(context, vec![target], window, cx);
}

/// Updates the selected local branches like IntelliJ's `updateBranches`: the
/// checked-out one through the update process, every other one with a single
/// `remote:local` fetch reported in one notification.
pub fn update_branches(
    context: BranchContext,
    targets: Vec<RefTarget>,
    window: &mut Window,
    cx: &mut App,
) {
    // A checkout reports its end before the branches are read again, and a branch that is
    // checked out by now must not be updated like the others.
    let scanned = context
        .repository
        .update(cx, |repository, _| repository.barrier());
    let progress = context.start_progress(UPDATE_BRANCHES_PROGRESS_TITLE, cx);
    window
        .spawn(cx, async move |cx| {
            scanned.await.log_err();
            let mut current = None;
            let mut others = Vec::new();
            for target in targets {
                let branch = cx.update(|_, app| context.find_branch(&target, app));
                match branch.log_err().flatten() {
                    Some(branch) if branch.is_head => current = Some(target),
                    _ => others.push(target),
                }
            }
            let saving = if current.is_some() {
                cx.update(|_, app| context.save_documents(app)).log_err()
            } else {
                None
            };
            if !others.is_empty()
                && let Err(error) = fast_forward_branches(&context, &others, cx).await
            {
                notify_failure(&context, "Update failed", &error, cx);
            }
            if current.is_some() {
                if let Some(saving) = saving {
                    saving.await;
                }
                let method = cx.update(|_, app| saved_update_method(app));
                let result = match method {
                    Ok(method) => update_current_flow(&context, method, cx).await,
                    Err(error) => Err(error),
                };
                if let Err(error) = result {
                    notify_failure(&context, "Update failed", &error, cx);
                }
            }
            drop(progress);
        })
        .detach();
}

pub fn update_project_label(show_options: bool) -> &'static str {
    if show_options {
        "Update Project…"
    } else {
        "Update Project"
    }
}

pub fn update_project(context: BranchContext, window: &mut Window, cx: &mut App) {
    if window.modifiers().shift || should_show_update_options(cx) {
        update_project_options(context, window, cx);
    } else {
        let method = saved_update_method(cx);
        update_current_branch(context, method, window, cx);
    }
}

pub fn update_project_options(context: BranchContext, window: &mut Window, cx: &mut App) {
    let method = saved_update_method(cx);
    let reset_target = reset_target(&context, cx);
    let dialog_context = context.clone();
    context.open_modal(window, cx, move |window, cx| {
        UpdateOptionsDialog::new(dialog_context, method, reset_target, window, cx)
    });
}

pub fn update_current_branch(
    context: BranchContext,
    method: UpdateMethod,
    window: &mut Window,
    cx: &mut App,
) {
    let saving = context.save_documents(cx);
    let progress = context.start_progress(UPDATE_PROGRESS_TITLE, cx);
    window
        .spawn(cx, async move |cx| {
            saving.await;
            if let Err(error) = update_current_flow(&context, method, cx).await {
                notify_failure(&context, "Update failed", &error, cx);
            }
            drop(progress);
        })
        .detach();
}

pub(super) fn update_from_chosen_branch(
    context: BranchContext,
    choice: TrackedBranchChoice,
    window: &mut Window,
    cx: &mut App,
) {
    let saving = context.save_documents(cx);
    let progress = context.start_progress(UPDATE_PROGRESS_TITLE, cx);
    window
        .spawn(cx, async move |cx| {
            saving.await;
            if let Err(error) = update_from_choice(&context, choice, cx).await {
                notify_failure(&context, "Update failed", &error, cx);
            }
            drop(progress);
        })
        .detach();
}

pub fn reset_to_remote_branch(context: BranchContext, window: &mut Window, cx: &mut App) {
    let saving = context.save_documents(cx);
    window
        .spawn(cx, async move |cx| {
            saving.await;
            if let Err(error) = reset_flow(&context, cx).await {
                notify_failure(&context, "Reset failed", &error, cx);
            }
        })
        .detach();
}

fn reset_target(context: &BranchContext, cx: &App) -> Option<ResetTarget> {
    let branch = context.current_branch(cx)?;
    let tracked = tracked_upstream(&branch)?;
    Some(ResetTarget {
        branch: SharedString::from(branch.name().to_string()),
        upstream: SharedString::from(tracked.reference),
    })
}

struct TrackedUpstream {
    remote: String,
    branch_name: String,
    reference: String,
}

fn tracked_upstream(branch: &Branch) -> Option<TrackedUpstream> {
    let upstream = branch.upstream.as_ref()?;
    Some(TrackedUpstream {
        remote: upstream.remote_name()?.to_string(),
        branch_name: upstream.branch_name()?.to_string(),
        reference: upstream.stripped_ref_name()?.to_string(),
    })
}

struct UpdateRequest {
    branch: String,
    upstream: String,
    remote: String,
    remote_branch: String,
    rebase: bool,
}

pub(super) fn git_failure(error: &anyhow::Error) -> Option<&GitFailure> {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<GitFailure>())
}

fn overwritten_files(error: &anyhow::Error) -> Option<Vec<String>> {
    match git_failure(error).map(|failure| &failure.kind) {
        Some(GitFailureKind::LocalChangesWouldBeOverwritten { files }) => Some(files.clone()),
        _ => None,
    }
}

pub(super) fn failure_notice(
    title: impl Into<SharedString>,
    error: &anyhow::Error,
) -> Option<BranchNotice> {
    error_notice("", error).map(|notice| notice.title(title))
}

pub(super) fn notify(context: &BranchContext, notice: BranchNotice, cx: &mut AsyncWindowContext) {
    cx.update(|_, app| context.notify(notice, app)).log_err();
}

pub(super) fn notify_failure(
    context: &BranchContext,
    title: impl Into<SharedString>,
    error: &anyhow::Error,
    cx: &mut AsyncWindowContext,
) {
    if let Some(notice) = failure_notice(title, error) {
        notify(context, notice, cx);
    }
}

pub(super) fn untracked_files_message(operation: &str, files: &[String]) -> String {
    format!(
        "Move or commit them before {operation}\n{}",
        listed_files(files)
    )
}

pub(super) fn listed_files(files: &[String]) -> String {
    const MAX_LISTED_FILES: usize = 5;
    let mut listed = files
        .iter()
        .take(MAX_LISTED_FILES)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    if files.len() > MAX_LISTED_FILES {
        listed.push_str(&format!("\nand {} more", files.len() - MAX_LISTED_FILES));
    }
    listed
}

pub(super) fn unmerged_files_error_notice(
    operation: &str,
    resolve_conflicts: impl Fn(&mut Window, &mut App) + 'static,
) -> BranchNotice {
    BranchNotice::error(format!(
        "You need to resolve all merge conflicts before {operation}.\nAfter resolving conflicts do not forget to commit your files to the current branch before switching to another branch."
    ))
    .title(format!("Cannot {operation} because of unmerged files"))
    .action("Resolve conflicts…", resolve_conflicts)
}

pub(super) fn resolve_unmerged_files(
    context: BranchContext,
    operation: &'static str,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| {
        context
            .resolve_conflicts(
                ConflictParams::for_unmerged_files_before(operation),
                ResolverBehavior::Plain,
                ResolveMode::Initial,
                window,
                cx,
            )
            .detach();
    }
}

pub(super) fn resolve_unfinished_merge(
    context: BranchContext,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| {
        context
            .resolve_conflicts(
                ConflictParams::for_unfinished_merge(),
                ResolverBehavior::CommitMergeWhenFinishRequested,
                ResolveMode::Initial,
                window,
                cx,
            )
            .detach();
    }
}

fn operation_name(operation: RepositoryOperation) -> &'static str {
    match operation {
        RepositoryOperation::Merge => "merge",
        RepositoryOperation::Rebase => "rebase",
        RepositoryOperation::CherryPick => "cherry-pick",
        RepositoryOperation::Revert => "revert",
    }
}

fn unfinished_operation_message(
    operation: RepositoryOperation,
    repository_name: &str,
    purpose: &str,
) -> String {
    format!(
        "There is an unfinished {} process in {repository_name}. You should complete or abort it before {purpose}.",
        operation_name(operation)
    )
}

fn rebase_not_allowed_message(operation: RepositoryOperation, repository_name: &str) -> String {
    let (process, advice) = match operation {
        RepositoryOperation::Merge => (
            "merge",
            "You should complete the merge before starting a rebase.",
        ),
        RepositoryOperation::Rebase => (
            "rebase",
            "You should complete it before starting another rebase.",
        ),
        RepositoryOperation::CherryPick => (
            "cherry-pick",
            "You should finish it before starting a rebase.",
        ),
        RepositoryOperation::Revert => ("revert", "You should finish it before starting a rebase."),
    };
    format!("There is an unfinished {process} process in {repository_name}.\n{advice}")
}

fn blocking_notice(
    context: &BranchContext,
    operation: RepositoryOperation,
    title: &'static str,
    purpose: &str,
    repository_name: &str,
) -> BranchNotice {
    let mut notice = BranchNotice::error(unfinished_operation_message(
        operation,
        repository_name,
        purpose,
    ))
    .title(title);
    match operation {
        RepositoryOperation::Merge => {
            notice = notice.action("Resolve…", resolve_unfinished_merge(context.clone()));
        }
        RepositoryOperation::Rebase => {
            notice = notice.action(
                "Resolve…",
                ongoing::resolve_rebase_action(context.clone(), RebaseReport::default()),
            );
        }
        RepositoryOperation::CherryPick | RepositoryOperation::Revert => {}
    }
    for action in ongoing::ongoing_actions(Some(operation)) {
        let action_context = context.clone();
        notice = notice.action(action.label(), move |window, cx| {
            ongoing::run_ongoing_action(action_context.clone(), action, window, cx)
        });
    }
    notice
}

fn repository_display_name(context: &BranchContext, cx: &App) -> String {
    context
        .repository
        .read(cx)
        .work_directory_abs_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "the repository".to_string())
}

pub(super) fn repository_name(
    context: &BranchContext,
    cx: &mut AsyncWindowContext,
) -> Result<String> {
    cx.update(|_, app| repository_display_name(context, app))
}

pub(super) fn repository_mention(context: &BranchContext, cx: &App) -> String {
    let has_several_repositories = context.workspace.upgrade().is_some_and(|workspace| {
        workspace
            .read(cx)
            .project()
            .read(cx)
            .git_store()
            .read(cx)
            .repositories()
            .len()
            > 1
    });
    if has_several_repositories {
        format!(" in {}", repository_display_name(context, cx))
    } else {
        String::new()
    }
}

pub(crate) fn protected_branch_patterns(cx: &App) -> Vec<String> {
    ProjectSettings::get_global(cx)
        .git
        .protected_branches
        .clone()
}

// IntelliJ's `GitSharedSettings.isBranchProtected` anchors each pattern so that
// "master" matches only "master" and not "any-master-here". The group keeps an alternation such
// as "main|master" anchored on both sides.
fn matches_whole_branch_name(name: &str, pattern: &str) -> bool {
    match Regex::new(&format!("^(?:{pattern})$")) {
        Ok(regex) => regex.is_match(name),
        Err(error) => {
            log::debug!("invalid protected branch pattern {pattern:?}: {error}");
            false
        }
    }
}

pub(crate) fn is_protected_branch_name(name: &str, patterns: &[String]) -> bool {
    patterns
        .iter()
        .any(|pattern| matches_whole_branch_name(name, pattern))
}

pub(crate) fn is_protected_remote_reference(
    reference: &str,
    remotes: &[SharedString],
    patterns: &[String],
) -> bool {
    split_remote_branch(reference, remotes)
        .is_some_and(|(_, branch)| is_protected_branch_name(branch, patterns))
}

/// IntelliJ's `isRebasingPublishedCommit`: some commit about to be rebased is
/// already reachable from a protected remote branch, so it is missing from
/// that branch's own `protected..branch` range.
fn rebases_published_commit(
    rebased: &HashSet<SharedString>,
    unpublished_per_protected_branch: &[HashSet<SharedString>],
) -> bool {
    unpublished_per_protected_branch
        .iter()
        .any(|unpublished| rebased.iter().any(|sha| !unpublished.contains(sha)))
}

fn pluralize(count: usize, singular: &str, plural: &str) -> String {
    let noun = if count == 1 { singular } else { plural };
    format!("{count} {noun}")
}

fn merge_success_message(reference: &str, current: &str) -> String {
    format!("Merged {reference} to {current}")
}

fn update_title(files: Option<usize>, commits: usize) -> String {
    let commits = pluralize(commits, "commit", "commits");
    match files {
        Some(files) => format!("{} updated in {commits}", pluralize(files, "file", "files")),
        None => format!("Updated in {commits}"),
    }
}

fn update_message(branch: Option<&str>, onto: Option<&str>) -> String {
    match (branch, onto) {
        (Some(branch), Some(onto)) => format!("Updated {branch} from {onto}"),
        (Some(branch), None) => format!("Updated {branch}"),
        (None, _) => "Updated the current branch".to_string(),
    }
}

fn fetched_targets_message(count: usize) -> String {
    format!("Fetched {count} targets")
}

fn reset_confirmation_message(branch: &str, upstream: &str) -> String {
    format!(
        "Do you want to reset local branch {branch} to {upstream}? Local commits will be dropped"
    )
}

pub(super) async fn operation_in_progress(
    context: &BranchContext,
    cx: &mut AsyncWindowContext,
) -> Result<Option<RepositoryOperation>> {
    let receiver = context
        .repository
        .update(cx, |repository, _| repository.operation_in_progress());
    receiver.await?
}

async fn unfinished_operation(
    context: &BranchContext,
    cx: &mut AsyncWindowContext,
) -> Option<RepositoryOperation> {
    operation_in_progress(context, cx).await.log_err().flatten()
}

async fn count_commits(
    context: &BranchContext,
    base: &str,
    head: &str,
    cx: &mut AsyncWindowContext,
) -> Result<usize> {
    let (base, head) = (base.to_string(), head.to_string());
    let receiver = context.repository.update(cx, |repository, _| {
        repository.commits_between(base, head, COMMIT_COUNT_LIMIT)
    });
    Ok(receiver.await??.len())
}

async fn head_sha(context: &BranchContext, cx: &mut AsyncWindowContext) -> Result<Option<String>> {
    let receiver = context
        .repository
        .update(cx, |repository, _| repository.head_sha());
    receiver.await?
}

async fn updated_file_count(
    context: &BranchContext,
    before: Option<&str>,
    cx: &mut AsyncWindowContext,
) -> Result<usize> {
    let after = head_sha(context, cx).await?;
    let (Some(before), Some(after)) = (before, after) else {
        return Ok(0);
    };
    if before == after {
        return Ok(0);
    }
    let diff_type = DiffTreeType::Since {
        base: SharedString::from(before.to_string()),
        head: SharedString::from(after),
    };
    let receiver = context
        .repository
        .update(cx, |repository, cx| repository.diff_tree(diff_type, cx));
    Ok(receiver.await??.entries.len())
}

pub(super) async fn update_notice(
    context: &BranchContext,
    branch: Option<&str>,
    onto: Option<&str>,
    progress: &UpdateProgress,
    cx: &mut AsyncWindowContext,
) -> BranchNotice {
    let files = updated_file_count(context, progress.head_before.as_deref(), cx)
        .await
        .log_err();
    let head_after = head_sha(context, cx).await.log_err().flatten();
    let notice = BranchNotice::success(update_message(branch, onto))
        .title(update_title(files, progress.commits));
    match updated_commits_range(progress.head_before.as_deref(), head_after.as_deref()) {
        Some(range) => {
            let workspace = context.workspace.clone();
            notice.action_keeping_notice(VIEW_COMMITS_LABEL, move |window, cx| {
                crate::git_panel::show_log_for_revisions(
                    &workspace,
                    vec![SharedString::from(range.clone())],
                    window,
                    cx,
                );
            })
        }
        None => notice,
    }
}

pub(super) fn updated_commits_range(before: Option<&str>, after: Option<&str>) -> Option<String> {
    match (before, after) {
        (Some(before), Some(after)) if before != after => Some(format!("{before}..{after}")),
        _ => None,
    }
}

async fn commit_shas_between(
    context: &BranchContext,
    base: &str,
    head: &str,
    cx: &mut AsyncWindowContext,
) -> Result<HashSet<SharedString>> {
    let (base, head) = (base.to_string(), head.to_string());
    let receiver = context.repository.update(cx, |repository, _| {
        repository.commits_between(base, head, COMMIT_COUNT_LIMIT)
    });
    Ok(receiver
        .await??
        .into_iter()
        .map(|commit| commit.sha)
        .collect())
}

pub(super) async fn confirm_published_rebase(
    context: &BranchContext,
    onto: &str,
    branch: &str,
    cx: &mut AsyncWindowContext,
) -> Result<bool> {
    let rebased = commit_shas_between(context, onto, branch, cx).await?;
    if rebased.is_empty() {
        return Ok(true);
    }
    let protected_remote_branches = cx.update(|_, app| {
        let patterns = protected_branch_patterns(app);
        context
            .repository
            .read(app)
            .branch_list
            .iter()
            .filter(|candidate| {
                candidate.is_remote()
                    && is_protected_branch_name(candidate.name_without_remote(), &patterns)
            })
            .map(|candidate| candidate.name().to_string())
            .collect::<Vec<_>>()
    })?;
    let mut unpublished_per_protected_branch = Vec::new();
    for remote_branch in protected_remote_branches {
        let base = format!("refs/remotes/{remote_branch}");
        unpublished_per_protected_branch
            .push(commit_shas_between(context, &base, branch, cx).await?);
    }
    if !rebases_published_commit(&rebased, &unpublished_per_protected_branch) {
        return Ok(true);
    }
    let answer = cx.prompt(
        PromptLevel::Warning,
        "Rebasing Published Commit",
        Some(PUBLISHED_COMMIT_DETAIL),
        &[
            PromptButton::cancel("Cancel"),
            PromptButton::new("Rebase Anyway"),
        ],
    );
    Ok(matches!(answer.await, Ok(1)))
}

async fn fetch(
    context: &BranchContext,
    options: FetchOptions,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let askpass = cx.update(|window, app| {
        context.askpass_delegate(format!("git fetch {}", options.name()), window, app)
    })?;
    let receiver = context
        .repository
        .update(cx, |repository, cx| repository.fetch(options, askpass, cx));
    receiver.await??;
    Ok(())
}

async fn merge_once(
    context: &BranchContext,
    reference: &str,
    cx: &mut AsyncWindowContext,
) -> Result<MergeOutcome> {
    let reference = reference.to_string();
    let receiver = context
        .repository
        .update(cx, |repository, _| repository.merge(reference));
    receiver.await?
}

async fn reset_hard(
    context: &BranchContext,
    commit: &str,
    confirmed_branch: &str,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let (commit, confirmed_branch) = (commit.to_string(), confirmed_branch.to_string());
    let receiver = context.repository.update(cx, |repository, _| {
        repository.reset_hard(commit, confirmed_branch)
    });
    receiver.await?
}

pub(super) async fn restore_stash(
    context: &BranchContext,
    stash: Option<Oid>,
    labels: RestoreLabels,
    cx: &mut AsyncWindowContext,
) {
    if stash.is_none() {
        return;
    }
    let restoring =
        cx.update(|window, app| restore_local_changes(context, stash, labels, window, app));
    match restoring {
        Ok(task) => {
            if let Err(error) = task.await {
                report_failed_restore(context, &error, cx);
            }
        }
        Err(error) => {
            log::error!("could not restore stashed local changes: {error:#}");
        }
    }
    cx.update(|_, app| forget_operation_stash(&context.repository, app))
        .log_err();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StashAfterConflicts {
    Restore,
    KeepAndReport,
    Nothing,
}

/// IntelliJ's `GitMergeOperation` unstashes only once the conflicts are
/// handled, and reports the kept stash only if they were left unresolved.
fn stash_after_conflicts(stashed: bool, conflicts_resolved: bool) -> StashAfterConflicts {
    match (stashed, conflicts_resolved) {
        (false, _) => StashAfterConflicts::Nothing,
        (true, true) => StashAfterConflicts::Restore,
        (true, false) => StashAfterConflicts::KeepAndReport,
    }
}

fn merge_restore_labels(reference: &str) -> RestoreLabels {
    RestoreLabels::new(MERGE_OPERATION_TITLE, reference.to_string())
}

enum MergeAttempt {
    Finished {
        outcome: MergeOutcome,
        stash: Option<Oid>,
    },
    Cancelled,
    Failed(anyhow::Error),
}

async fn merge_with_smart_stash(
    context: &BranchContext,
    reference: &str,
    cx: &mut AsyncWindowContext,
) -> Result<MergeAttempt> {
    let first_error = match merge_once(context, reference, cx).await {
        Ok(outcome) => {
            return Ok(MergeAttempt::Finished {
                outcome,
                stash: None,
            });
        }
        Err(error) => error,
    };
    let Some(files) = overwritten_files(&first_error) else {
        return Ok(MergeAttempt::Failed(first_error));
    };
    let choice = cx
        .update(|window, app| {
            confirm_smart_operation(context, SmartOperation::Merge, files, false, window, app)
        })?
        .await;
    if !matches!(choice, SmartChoice::Smart) {
        return Ok(MergeAttempt::Cancelled);
    }
    let message = SmartOperation::Merge.stash_message();
    let stash = cx
        .update(|_, app| stash_local_changes(context, message, app))?
        .await?;
    match merge_once(context, reference, cx).await {
        Ok(outcome) => Ok(MergeAttempt::Finished { outcome, stash }),
        Err(error) => {
            restore_stash(context, stash, merge_restore_labels(reference), cx).await;
            Ok(MergeAttempt::Failed(error))
        }
    }
}

fn report_merge_failure(
    context: &BranchContext,
    reference: &str,
    error: &anyhow::Error,
    cx: &mut AsyncWindowContext,
) {
    let notice = match git_failure(error).map(|failure| &failure.kind) {
        Some(GitFailureKind::UnmergedFiles) => Some(unmerged_files_error_notice(
            "merge",
            resolve_unmerged_files(context.clone(), "merge"),
        )),
        Some(GitFailureKind::UntrackedFilesWouldBeOverwritten { files }) => Some(
            BranchNotice::error(untracked_files_message("merge", files))
                .title("Untracked Files Prevent Merge"),
        ),
        _ => failure_notice(format!("Could Not Merge {reference}"), error),
    };
    if let Some(notice) = notice {
        notify(context, notice, cx);
    }
}

async fn resolve_merge_conflicts(
    context: &BranchContext,
    params: ConflictParams,
    behavior: ResolverBehavior,
    cx: &mut AsyncWindowContext,
) -> Result<ResolveOutcome> {
    let resolution = cx.update(|window, app| {
        context.resolve_conflicts(params, behavior, ResolveMode::Initial, window, app)
    })?;
    Ok(resolution.await)
}

fn merged_notice(
    context: &BranchContext,
    target: &RefTarget,
    current: &str,
    protected_branches: &[String],
) -> BranchNotice {
    let mut notice = BranchNotice::success(merge_success_message(&target.name, current));
    if target.kind == RefKind::Local && !is_protected_branch_name(&target.name, protected_branches)
    {
        let delete_context = context.clone();
        let delete_target = target.clone();
        notice = notice.action(
            delete_merged_branch_label(&target.name),
            move |window, cx| {
                super::manage::delete_ref(delete_context.clone(), delete_target.clone(), window, cx)
            },
        );
    }
    notice
}

fn delete_merged_branch_label(name: &str) -> String {
    format!("Delete {name}")
}

fn merge_reference(context: &BranchContext, target: &RefTarget, cx: &App) -> String {
    let branches = &context.repository.read(cx).branch_list;
    let shares_branch_name = match target.kind {
        RefKind::Local => false,
        RefKind::Remote => branches
            .iter()
            .any(|branch| !branch.is_remote() && branch.name() == &*target.name),
        RefKind::Tag => branches.iter().any(|branch| branch.name() == &*target.name),
    };
    if shares_branch_name {
        target.full_ref_name()
    } else {
        target.name.to_string()
    }
}

async fn merge_is_unfinished(context: &BranchContext, cx: &mut AsyncWindowContext) -> Result<bool> {
    Ok(operation_in_progress(context, cx).await? == Some(RepositoryOperation::Merge))
}

fn report_uncommitted_merge(
    context: &BranchContext,
    reference: &str,
    output: Option<&str>,
    stashed_before: Option<&str>,
    cx: &mut AsyncWindowContext,
) {
    let notice = match output {
        Some(output) => {
            BranchNotice::error(format!("{}\n{MERGE_NOT_COMMITTED_MESSAGE}", output.trim()))
        }
        None => BranchNotice::warning(MERGE_NOT_COMMITTED_MESSAGE),
    };
    notify(
        context,
        notice.title(format!("Could Not Merge {reference}")),
        cx,
    );
    if let Some(operation) = stashed_before {
        notify(context, local_changes_not_restored_notice(operation), cx);
    }
}

async fn merge_flow(
    context: &BranchContext,
    target: &RefTarget,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let current = cx
        .update(|_, app| context.current_branch_name(app))?
        .map(|name| name.to_string())
        .unwrap_or_else(|| DETACHED_HEAD_LABEL.to_string());
    let reference = cx.update(|_, app| merge_reference(context, target, app))?;

    if let Some(operation) = unfinished_operation(context, cx).await {
        let name = repository_name(context, cx)?;
        let notice = blocking_notice(context, operation, "Cannot Merge", "merging", &name);
        notify(context, notice, cx);
        return Ok(());
    }

    let protected_branches = cx.update(|_, app| protected_branch_patterns(app))?;
    cx.update(|_, app| forget_operation_stash(&context.repository, app))?;
    match merge_with_smart_stash(context, &reference, cx).await? {
        MergeAttempt::Cancelled => {}
        MergeAttempt::Failed(error) => report_merge_failure(context, &reference, &error, cx),
        MergeAttempt::Finished { outcome, stash } => match outcome {
            MergeOutcome::AlreadyUpToDate => {
                restore_stash(context, stash, merge_restore_labels(&reference), cx).await;
                notify(context, BranchNotice::info("Already up to date"), cx);
            }
            MergeOutcome::Merged { .. } => {
                restore_stash(context, stash, merge_restore_labels(&reference), cx).await;
                notify(
                    context,
                    merged_notice(context, target, &current, &protected_branches),
                    cx,
                );
            }
            MergeOutcome::Uncommitted { output } => {
                keep_stash_for_operation(context, stash, cx).await;
                report_uncommitted_merge(
                    context,
                    &reference,
                    Some(&output),
                    stash.map(|_| MERGE_OPERATION_TITLE),
                    cx,
                );
            }
            MergeOutcome::Conflicted { .. } => {
                keep_stash_for_operation(context, stash, cx).await;
                let params = ConflictParams::for_user_merge(&reference);
                let resolution = resolve_merge_conflicts(
                    context,
                    params,
                    ResolverBehavior::CommitMergeWhenFinishRequested,
                    cx,
                )
                .await?;
                if resolution.proceed && merge_is_unfinished(context, cx).await? {
                    report_uncommitted_merge(
                        context,
                        &reference,
                        None,
                        stash.map(|_| MERGE_OPERATION_TITLE),
                        cx,
                    );
                    return Ok(());
                }
                match stash_after_conflicts(stash.is_some(), resolution.proceed) {
                    StashAfterConflicts::Restore => {
                        restore_stash(context, stash, merge_restore_labels(&reference), cx).await;
                    }
                    StashAfterConflicts::KeepAndReport => notify(
                        context,
                        local_changes_not_restored_notice(MERGE_OPERATION_TITLE),
                        cx,
                    ),
                    StashAfterConflicts::Nothing => {}
                }
                if resolution.proceed {
                    notify(
                        context,
                        merged_notice(context, target, &current, &protected_branches),
                        cx,
                    );
                }
            }
        },
    }
    Ok(())
}

async fn rebase_flow(
    context: &BranchContext,
    target: &RefTarget,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let Some(branch) = cx.update(|_, app| context.current_branch_name(app))? else {
        let notice = BranchNotice::warning("Rebase is not possible in the detached HEAD state")
            .title("Rebase not started");
        notify(context, notice, cx);
        return Ok(());
    };

    if let Some(operation) = unfinished_operation(context, cx).await {
        let name = repository_name(context, cx)?;
        let notice = BranchNotice::error(rebase_not_allowed_message(operation, &name))
            .title("Rebase not allowed");
        notify(context, notice, cx);
        return Ok(());
    }

    let upstream = target.full_ref_name();
    if !confirm_published_rebase(context, &upstream, "HEAD", cx).await? {
        return Ok(());
    }
    let report = RebaseReport {
        branch: Some(branch.to_string()),
        onto: Some(target.name.to_string()),
        stash: None,
        update: None,
    };
    ongoing::start_rebase(context, upstream, report, cx).await?;
    Ok(())
}

/// The checks IntelliJ's `GitRebaseProcess` runs before every rebase: no
/// unfinished operation, and confirmation before rebasing published commits.
pub(super) async fn rebase_may_start(
    context: &BranchContext,
    onto: &str,
    branch: &str,
    cx: &mut AsyncWindowContext,
) -> Result<bool> {
    if let Some(operation) = unfinished_operation(context, cx).await {
        let name = repository_name(context, cx)?;
        let notice = BranchNotice::error(rebase_not_allowed_message(operation, &name))
            .title("Rebase not allowed");
        notify(context, notice, cx);
        return Ok(false);
    }
    confirm_published_rebase(context, onto, branch, cx).await
}

async fn pull_flow(
    context: &BranchContext,
    target: &RefTarget,
    rebase: bool,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let Some(branch) = cx.update(|_, app| context.current_branch_name(app))? else {
        notify(context, BranchNotice::info("Nothing to update"), cx);
        return Ok(());
    };
    let remotes = cx.update(|_, app| remote_names(&context.repository.read(app).branch_list))?;
    let Some(remote) = target.remote_name(&remotes) else {
        notify(
            context,
            BranchNotice::error(format!("{} is not a remote branch", target.name))
                .title("Update failed"),
            cx,
        );
        return Ok(());
    };
    let request = UpdateRequest {
        branch: branch.to_string(),
        upstream: target.name.to_string(),
        remote: remote.to_string(),
        remote_branch: target.name_without_remote(&remotes).to_string(),
        rebase,
    };
    update_from(context, request, cx).await?;
    Ok(())
}

async fn update_current_flow(
    context: &BranchContext,
    method: UpdateMethod,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let Some(branch) = cx.update(|_, app| context.current_branch(app))? else {
        let notice = BranchNotice::error(
            "You are in the detached HEAD state. Check out a branch to update it.",
        )
        .title("Cannot Update: No Current Branch");
        notify(context, notice, cx);
        return Ok(());
    };
    let branch_name = branch.name().to_string();
    let Some(tracked) = tracked_upstream(&branch) else {
        notify(context, no_tracked_branch_notice(context, &branch_name), cx);
        return Ok(());
    };
    let rebase = match method {
        UpdateMethod::Merge => false,
        UpdateMethod::Rebase => true,
    };
    let request = UpdateRequest {
        branch: branch_name,
        upstream: tracked.reference,
        remote: tracked.remote,
        remote_branch: tracked.branch_name,
        rebase,
    };
    update_from(context, request, cx).await?;
    Ok(())
}

/// The update of IntelliJ's "Push Rejected" dialog (`GitPushOperation.update`): the tracked
/// branch is merged or rebased in like Update Project, which reports its own result. The push
/// is worth repeating only when the update left nothing unfinished and the branch now contains
/// the remote branch. After resolved conflicts the user checks the result before pushing it.
pub(super) async fn update_after_rejected_push(
    context: &BranchContext,
    rebase: bool,
    cx: &mut AsyncWindowContext,
) -> Result<RejectedPushOutcome> {
    let Some(branch) = cx.update(|_, app| context.current_branch(app))? else {
        return Ok(RejectedPushOutcome::Updated);
    };
    let Some(tracked) = tracked_upstream(&branch) else {
        return Ok(RejectedPushOutcome::Updated);
    };
    let saving = cx.update(|_, app| context.save_documents(app))?;
    saving.await;
    let progress = cx.update(|_, app| context.start_progress(UPDATE_PROGRESS_TITLE, app))?;
    let upstream_ref = format!("refs/remotes/{}", tracked.reference);
    let request = UpdateRequest {
        branch: branch.name().to_string(),
        upstream: tracked.reference,
        remote: tracked.remote,
        remote_branch: tracked.branch_name,
        rebase,
    };
    let updated = update_from(context, request, cx).await;
    drop(progress);
    let conflicts = updated?;
    if unfinished_operation(context, cx).await.is_some() {
        return Ok(RejectedPushOutcome::Updated);
    }
    if count_commits(context, "HEAD", &upstream_ref, cx).await? != 0 {
        return Ok(RejectedPushOutcome::Updated);
    }
    Ok(match conflicts {
        UpdateConflicts::None => RejectedPushOutcome::PushAgain,
        UpdateConflicts::Encountered => RejectedPushOutcome::ConflictsResolved,
    })
}

fn no_tracked_branch_message(branch: &str) -> String {
    format!("{branch} has no tracked branch")
}

fn no_tracked_branch_notice(context: &BranchContext, branch: &str) -> BranchNotice {
    let dialog_context = context.clone();
    BranchNotice::error(no_tracked_branch_message(branch))
        .title(NO_TRACKED_BRANCH_TITLE)
        .action(CHOOSE_UPSTREAM_BRANCH_LABEL, move |window, cx| {
            open_fix_tracked_branch_dialog(dialog_context.clone(), window, cx)
        })
}

pub(super) fn open_fix_tracked_branch_dialog(
    context: BranchContext,
    window: &mut Window,
    cx: &mut App,
) {
    let method = saved_update_method(cx);
    let dialog_context = context.clone();
    context.open_modal(window, cx, move |window, cx| {
        FixTrackedBranchDialog::new(dialog_context, method, window, cx)
    });
}

async fn update_from_choice(
    context: &BranchContext,
    choice: TrackedBranchChoice,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let Some(branch) = cx.update(|_, app| context.current_branch_name(app))? else {
        return Ok(());
    };
    let upstream = format!("{}/{}", choice.remote, choice.branch);
    if choice.set_as_tracked {
        let receiver = context.repository.update(cx, |repository, _| {
            repository.set_upstream(branch.to_string(), Some(upstream.clone()))
        });
        receiver.await??;
    }
    let request = UpdateRequest {
        branch: branch.to_string(),
        upstream,
        remote: choice.remote.to_string(),
        remote_branch: choice.branch,
        rebase: choice.method == UpdateMethod::Rebase,
    };
    update_from(context, request, cx).await?;
    Ok(())
}

async fn resolve_update_blockers(
    context: &BranchContext,
    cx: &mut AsyncWindowContext,
) -> Result<bool> {
    if unfinished_operation(context, cx).await == Some(RepositoryOperation::Rebase) {
        let resolution = resolve_merge_conflicts(
            context,
            ConflictParams::for_unfinished_rebase(),
            ResolverBehavior::ContinueRebase,
            cx,
        )
        .await?;
        if !resolution.proceed {
            return Ok(false);
        }
    }
    if unfinished_operation(context, cx).await == Some(RepositoryOperation::Merge) {
        let resolution = resolve_merge_conflicts(
            context,
            ConflictParams::for_unfinished_merge(),
            ResolverBehavior::CommitMergeWhenFinishRequested,
            cx,
        )
        .await?;
        if !resolution.proceed {
            return Ok(false);
        }
    }
    let resolution = resolve_merge_conflicts(
        context,
        ConflictParams::for_unmerged_files(),
        ResolverBehavior::CommitMergeWhenFinishRequested,
        cx,
    )
    .await?;
    Ok(resolution.proceed)
}

async fn update_from(
    context: &BranchContext,
    request: UpdateRequest,
    cx: &mut AsyncWindowContext,
) -> Result<UpdateConflicts> {
    if !resolve_update_blockers(context, cx).await? {
        return Ok(UpdateConflicts::None);
    }

    let options = FetchOptions::RemoteBranch {
        remote: Remote {
            name: SharedString::from(request.remote.clone()),
        },
        branch: SharedString::from(request.remote_branch.clone()),
    };
    fetch(context, options, cx).await?;

    let upstream_ref = format!("refs/remotes/{}", request.upstream);
    let incoming = count_commits(context, "HEAD", &upstream_ref, cx).await?;
    if incoming == 0 {
        notify(context, BranchNotice::info("Already up to date"), cx);
        return Ok(UpdateConflicts::None);
    }
    let progress = UpdateProgress {
        head_before: head_sha(context, cx).await?,
        commits: incoming,
    };

    if request.rebase {
        rebase_update(context, &request, upstream_ref, progress, cx).await
    } else {
        merge_update(context, &request, &upstream_ref, progress, cx).await
    }
}

async fn rebase_update(
    context: &BranchContext,
    request: &UpdateRequest,
    upstream_ref: String,
    progress: UpdateProgress,
    cx: &mut AsyncWindowContext,
) -> Result<UpdateConflicts> {
    if !confirm_published_rebase(context, &upstream_ref, "HEAD", cx).await? {
        return Ok(UpdateConflicts::None);
    }
    let report = RebaseReport {
        branch: Some(request.branch.clone()),
        onto: Some(request.upstream.clone()),
        stash: None,
        update: Some(progress),
    };
    ongoing::start_rebase(context, upstream_ref, report, cx).await
}

/// Mirrors IntelliJ's `GitMergeUpdater.isSaveNeeded`: local changes are stashed
/// before an update by merge only when something is staged, or when a locally
/// changed file is also changed by the incoming commits.
fn merge_update_needs_stash(
    local_changes: &[(RepoPath, FileStatus)],
    incoming_paths: &HashSet<RepoPath>,
) -> bool {
    local_changes.iter().any(|(path, status)| {
        let staged = match status {
            FileStatus::Tracked(tracked) => tracked.index_status != StatusCode::Unmodified,
            FileStatus::Unmerged(_) => true,
            FileStatus::Untracked | FileStatus::Ignored => false,
        };
        let tracked_change = !matches!(status, FileStatus::Untracked | FileStatus::Ignored);
        staged || (tracked_change && incoming_paths.contains(path))
    })
}

async fn merge_update_save_needed(
    context: &BranchContext,
    upstream_ref: &str,
    cx: &mut AsyncWindowContext,
) -> bool {
    let local_changes = context.repository.read_with(cx, |repository, _| {
        repository
            .cached_status()
            .map(|entry| (entry.repo_path, entry.status))
            .collect::<Vec<_>>()
    });
    if local_changes.is_empty() {
        return false;
    }
    let diff_type = DiffTreeType::Since {
        base: SharedString::new_static("HEAD"),
        head: SharedString::from(upstream_ref.to_string()),
    };
    let receiver = context
        .repository
        .update(cx, |repository, cx| repository.diff_tree(diff_type, cx));
    let incoming = receiver
        .await
        .map_err(anyhow::Error::from)
        .and_then(|diff| diff);
    match incoming {
        Ok(diff) => {
            let incoming_paths = diff.entries.into_keys().collect::<HashSet<_>>();
            merge_update_needs_stash(&local_changes, &incoming_paths)
        }
        Err(error) => {
            log::info!("could not list the files changed by the update: {error:#}");
            true
        }
    }
}

async fn merge_update(
    context: &BranchContext,
    request: &UpdateRequest,
    upstream_ref: &str,
    progress: UpdateProgress,
    cx: &mut AsyncWindowContext,
) -> Result<UpdateConflicts> {
    let stash = if merge_update_save_needed(context, upstream_ref, cx).await {
        let message = stash_message_now(UPDATE_OPERATION_TITLE);
        cx.update(|_, app| stash_local_changes(context, message, app))?
            .await?
    } else {
        None
    };
    if stash.is_none() {
        ongoing::forget_stash_of_previous_operation(context, cx).await;
    }
    let reference = cx.update(|_, app| {
        merge_reference(context, &RefTarget::remote(request.upstream.clone()), app)
    })?;
    let attempt = match merge_once(context, &reference, cx).await {
        Ok(outcome) => MergeAttempt::Finished { outcome, stash },
        Err(error) => {
            restore_stash(context, stash, RestoreLabels::update(), cx).await;
            MergeAttempt::Failed(error)
        }
    };
    let conflicts = match &attempt {
        MergeAttempt::Finished {
            outcome: MergeOutcome::Conflicted { .. },
            ..
        } => UpdateConflicts::Encountered,
        MergeAttempt::Finished { .. } | MergeAttempt::Failed(_) | MergeAttempt::Cancelled => {
            UpdateConflicts::None
        }
    };
    match attempt {
        MergeAttempt::Cancelled => {}
        MergeAttempt::Failed(error) => report_merge_failure(context, &request.upstream, &error, cx),
        MergeAttempt::Finished { outcome, stash } => match outcome {
            MergeOutcome::AlreadyUpToDate => {
                restore_stash(context, stash, RestoreLabels::update(), cx).await;
                notify(context, BranchNotice::info("Already up to date"), cx);
            }
            MergeOutcome::Merged { .. } => {
                restore_stash(context, stash, RestoreLabels::update(), cx).await;
                let notice = update_notice(
                    context,
                    Some(&request.branch),
                    Some(&request.upstream),
                    &progress,
                    cx,
                )
                .await;
                notify(context, notice, cx);
            }
            MergeOutcome::Uncommitted { output } => {
                keep_stash_for_operation(context, stash, cx).await;
                report_uncommitted_merge(
                    context,
                    &request.upstream,
                    Some(&output),
                    stash.map(|_| UPDATE_OPERATION_TITLE),
                    cx,
                );
            }
            MergeOutcome::Conflicted { .. } => {
                keep_stash_for_operation(context, stash, cx).await;
                let params = ConflictParams::for_update_by_merge();
                let resolution = resolve_merge_conflicts(
                    context,
                    params,
                    ResolverBehavior::CommitMergeAlways,
                    cx,
                )
                .await?;
                if resolution.proceed && merge_is_unfinished(context, cx).await? {
                    report_uncommitted_merge(
                        context,
                        &request.upstream,
                        None,
                        stash.map(|_| UPDATE_OPERATION_TITLE),
                        cx,
                    );
                    return Ok(conflicts);
                }
                match stash_after_conflicts(stash.is_some(), resolution.proceed) {
                    StashAfterConflicts::Restore => {
                        restore_stash(context, stash, RestoreLabels::update(), cx).await;
                    }
                    StashAfterConflicts::KeepAndReport => notify(
                        context,
                        local_changes_not_restored_notice(UPDATE_OPERATION_TITLE),
                        cx,
                    ),
                    StashAfterConflicts::Nothing => {}
                }
                if resolution.proceed {
                    let notice = update_notice(
                        context,
                        Some(&request.branch),
                        Some(&request.upstream),
                        &progress,
                        cx,
                    )
                    .await;
                    notify(context, notice, cx);
                }
            }
        },
    }
    Ok(conflicts)
}

async fn fast_forward_branches(
    context: &BranchContext,
    targets: &[RefTarget],
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let mut fetches = Vec::new();
    for target in targets {
        let Some(branch) = cx.update(|_, app| context.find_branch(target, app))? else {
            let notice = BranchNotice::error(format!(
                "Branch {} was not found",
                quoted_ref_label(&target.name)
            ))
            .title("Update failed");
            notify(context, notice, cx);
            return Ok(());
        };
        let Some(tracked) = tracked_upstream(&branch) else {
            let notice = BranchNotice::error(format!(
                "Tracked branch is not configured for {}",
                quoted_ref_label(&target.name)
            ))
            .title("Update failed");
            notify(context, notice, cx);
            return Ok(());
        };
        fetches.push((branch.name().to_string(), tracked));
    }

    for (local_branch, tracked) in &fetches {
        let askpass = cx.update(|window, app| {
            context.askpass_delegate(format!("git fetch {}", tracked.remote), window, app)
        })?;
        let receiver = context.repository.update(cx, |repository, cx| {
            repository.fast_forward_branch(
                tracked.remote.clone(),
                tracked.branch_name.clone(),
                local_branch.clone(),
                askpass,
                cx,
            )
        });
        receiver.await??;
    }
    notify(
        context,
        BranchNotice::success(fetched_targets_message(fetches.len())),
        cx,
    );
    Ok(())
}

async fn untracked_files_added_by(
    context: &BranchContext,
    revision: &str,
    cx: &mut AsyncWindowContext,
) -> Result<Vec<String>> {
    let untracked = context.repository.read_with(cx, |repository, _| {
        repository
            .cached_status()
            .filter(|entry| entry.status.is_untracked())
            .map(|entry| entry.repo_path)
            .collect::<Vec<_>>()
    });
    if untracked.is_empty() {
        return Ok(Vec::new());
    }
    let diff_type = DiffTreeType::Since {
        base: SharedString::new_static("HEAD"),
        head: SharedString::from(revision.to_string()),
    };
    let receiver = context
        .repository
        .update(cx, |repository, cx| repository.diff_tree(diff_type, cx));
    let incoming = receiver.await??;
    Ok(overwritten_untracked_files(untracked, &incoming))
}

fn overwritten_untracked_files(untracked: Vec<RepoPath>, incoming: &TreeDiff) -> Vec<String> {
    let mut written_files: HashSet<&RelPath> = HashSet::default();
    let mut written_directories: HashSet<&RelPath> = HashSet::default();
    for (path, status) in &incoming.entries {
        match status {
            TreeDiffStatus::Added | TreeDiffStatus::Modified { .. } => {
                written_files.insert(path);
                written_directories.extend(path.ancestors().skip(1));
            }
            TreeDiffStatus::Deleted { .. } => {}
        }
    }
    untracked
        .into_iter()
        .filter(|path| {
            let untracked_path: &RelPath = path;
            incoming.entries.contains_key(path)
                || written_directories.contains(untracked_path)
                || untracked_path
                    .ancestors()
                    .any(|ancestor| written_files.contains(ancestor))
        })
        .map(|path| path.as_unix_str().to_string())
        .collect()
}

async fn reset_flow(context: &BranchContext, cx: &mut AsyncWindowContext) -> Result<()> {
    let Some(branch) = cx.update(|_, app| context.current_branch(app))? else {
        let notice = BranchNotice::error(
            "You are in the detached HEAD state. Check out a branch to reset it.",
        )
        .title("Cannot Reset: No Current Branch");
        notify(context, notice, cx);
        return Ok(());
    };
    let branch_name = branch.name().to_string();
    let Some(tracked) = tracked_upstream(&branch) else {
        let notice = BranchNotice::error(format!(
            "Tracked branch is not configured for {}",
            quoted_ref_label(&branch_name)
        ))
        .title("Cannot Reset");
        notify(context, notice, cx);
        return Ok(());
    };
    if let Some(operation) = unfinished_operation(context, cx).await {
        let name = repository_name(context, cx)?;
        let notice = blocking_notice(context, operation, "Cannot Reset", "resetting", &name);
        notify(context, notice, cx);
        return Ok(());
    }

    let detail = reset_confirmation_message(&branch_name, &tracked.reference);
    let answer = cx.prompt(
        PromptLevel::Warning,
        "Reset to the Remote Branch",
        Some(detail.as_str()),
        &[PromptButton::cancel("Cancel"), PromptButton::new("Reset")],
    );
    if !matches!(answer.await, Ok(1)) {
        return Ok(());
    }

    let _progress = cx.update(|_, app| context.start_progress(UPDATE_PROGRESS_TITLE, app))?;
    let options = FetchOptions::Remote(Remote {
        name: SharedString::from(tracked.remote.clone()),
    });
    fetch(context, options, cx).await?;
    let upstream_ref = format!("refs/remotes/{}", tracked.reference);
    let overwritten = untracked_files_added_by(context, &upstream_ref, cx).await?;
    if !overwritten.is_empty() {
        let notice =
            BranchNotice::error(untracked_files_message(RESET_OPERATION_TITLE, &overwritten))
                .title("Untracked Files Prevent Reset");
        notify(context, notice, cx);
        return Ok(());
    }
    let message = stash_message_now(UPDATE_OPERATION_TITLE);
    let stash = cx
        .update(|_, app| stash_local_changes(context, message, app))?
        .await?;
    let result = reset_hard(context, &upstream_ref, &branch_name, cx).await;
    restore_stash(
        context,
        stash,
        RestoreLabels::new(RESET_OPERATION_TITLE, tracked.reference.clone()),
        cx,
    )
    .await;
    result?;
    let notice = BranchNotice::success(format!("Reset {} to {}", branch_name, tracked.reference))
        .title("Reset to the Remote Branch");
    notify(context, notice, cx);
    Ok(())
}

#[cfg(test)]
mod tests {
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
    fn untracked_files_message_lists_at_most_five_files_on_their_own_lines() {
        let message =
            untracked_files_message("merge", &["a.txt".to_string(), "b/c.txt".to_string()]);
        assert_eq!(message, "Move or commit them before merge\na.txt\nb/c.txt");

        let many = (0..8)
            .map(|index| format!("f{index}.txt"))
            .collect::<Vec<_>>();
        assert_eq!(
            untracked_files_message("rebase", &many),
            "Move or commit them before rebase\nf0.txt\nf1.txt\nf2.txt\nf3.txt\nf4.txt\nand 3 more"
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
}
