use std::rc::Rc;

use anyhow::Result;
use git::Oid;
use git::repository::RepositoryOperation;
use git::status::DiffTreeType;
use gpui::{App, AsyncWindowContext, SharedString, Window};
use util::ResultExt as _;

use super::super::BranchNotice;
use super::super::ongoing::{UpdateProgress, stash_of_current_operation};
use super::super::smart_operation::{
    RestoreLabels, UPDATE_OPERATION_TITLE, forget_operation_stash,
    local_changes_not_restored_notice, report_failed_restore, restore_local_changes,
};
use super::{
    BranchContext, MERGE_OPERATION_TITLE, RefTarget, VIEW_COMMITS_LABEL, is_protected_branch_name,
    notify, notify_failure,
};
use crate::branch_refs::RefKind;
use crate::merge_tool::conflict_resolution::{ConflictParams, ResolveMode, ResolverBehavior};

const UNFINISHED_MERGE_DESTINATION: &str = "HEAD";

/// What differs between the three merges whose conflicts dialog may be
/// closed and finished later from its notice: the dialog wording and
/// behavior, the labels for restoring the kept stash, and the notice shown
/// once the merge is finished.
#[derive(Clone)]
enum MergeKind {
    UserMerge {
        reference: String,
        target: RefTarget,
        current: String,
        protected_branches: Vec<String>,
    },
    UpdateByMerge {
        branch: String,
        upstream: String,
        progress: UpdateProgress,
    },
    UnfinishedMerge,
}

impl MergeKind {
    fn params(&self) -> ConflictParams {
        match self {
            Self::UserMerge { reference, .. } => ConflictParams::for_user_merge(reference),
            Self::UpdateByMerge { .. } => ConflictParams::for_update_by_merge(),
            Self::UnfinishedMerge => ConflictParams::for_unfinished_merge(),
        }
    }

    fn behavior(&self) -> ResolverBehavior {
        match self {
            Self::UpdateByMerge { .. } => ResolverBehavior::CommitMergeAlways,
            Self::UserMerge { .. } | Self::UnfinishedMerge => {
                ResolverBehavior::CommitMergeWhenFinishRequested
            }
        }
    }

    fn restore_labels(&self) -> RestoreLabels {
        match self {
            Self::UserMerge { reference, .. } => merge_restore_labels(reference),
            Self::UpdateByMerge { .. } => RestoreLabels::update(),
            Self::UnfinishedMerge => {
                RestoreLabels::new(MERGE_OPERATION_TITLE, UNFINISHED_MERGE_DESTINATION)
            }
        }
    }

    fn kept_operation(&self) -> &'static str {
        match self {
            Self::UpdateByMerge { .. } => UPDATE_OPERATION_TITLE,
            Self::UserMerge { .. } | Self::UnfinishedMerge => MERGE_OPERATION_TITLE,
        }
    }

    fn failure_title(&self) -> String {
        match self {
            Self::UserMerge { reference, .. } => format!("Could Not Merge {reference}"),
            Self::UpdateByMerge { .. } => "Update failed".to_string(),
            Self::UnfinishedMerge => "Could Not Merge".to_string(),
        }
    }

    async fn show_finished(&self, context: &BranchContext, cx: &mut AsyncWindowContext) {
        match self {
            Self::UserMerge {
                target,
                current,
                protected_branches,
                ..
            } => notify(
                context,
                merged_notice(context, target, current, protected_branches),
                cx,
            ),
            Self::UpdateByMerge {
                branch,
                upstream,
                progress,
            } => {
                let notice =
                    update_notice(context, Some(branch), Some(upstream), progress, cx).await;
                notify(context, notice, cx);
            }
            Self::UnfinishedMerge => {}
        }
    }
}

/// A conflicted merge to finish from its notice (or, for an unfinished
/// merge, from the entry for it). The stash kept for the operation is
/// restored only once the merge is finished; closing the dialog with
/// conflicts left keeps it, like IntelliJ does.
#[derive(Clone)]
struct MergeRetry {
    context: BranchContext,
    kind: MergeKind,
}

impl MergeRetry {
    fn conflict_params(&self) -> ConflictParams {
        let retry = self.clone();
        ConflictParams {
            resolve_again: Some(Rc::new(move |window, cx| {
                retry.spawn(window, cx, ResolveMode::FromNotification);
            })),
            ..self.kind.params()
        }
    }

    fn spawn(&self, window: &mut Window, cx: &mut App, mode: ResolveMode) {
        let retry = self.clone();
        window
            .spawn(cx, async move |cx| {
                let finished = resolve_merge_and_restore_stash(&retry, mode, cx).await;
                match finished {
                    Ok(true) => retry.kind.show_finished(&retry.context, cx).await,
                    Ok(false) => {}
                    Err(error) => {
                        notify_failure(&retry.context, retry.kind.failure_title(), &error, cx)
                    }
                }
            })
            .detach();
    }
}

async fn resolve_merge_and_restore_stash(
    retry: &MergeRetry,
    mode: ResolveMode,
    cx: &mut AsyncWindowContext,
) -> Result<bool> {
    let context = &retry.context;
    let stash = stash_of_current_operation(context, cx).await;
    let params = retry.conflict_params();
    let resolution = cx.update(|window, app| {
        context.resolve_conflicts(params, retry.kind.behavior(), mode, window, app)
    })?;
    let resolution = resolution.await;
    if resolution.proceed && !merge_is_unfinished(context, cx).await? {
        restore_stash(context, stash, retry.kind.restore_labels(), cx).await;
        return Ok(true);
    }
    if resolution.should_finish_merge && stash.is_some() {
        notify(
            context,
            local_changes_not_restored_notice(retry.kind.kept_operation()),
            cx,
        );
    }
    Ok(false)
}

pub(crate) fn user_merge_conflict_params(
    context: &BranchContext,
    reference: String,
    target: RefTarget,
    current: String,
    protected_branches: Vec<String>,
) -> ConflictParams {
    MergeRetry {
        context: context.clone(),
        kind: MergeKind::UserMerge {
            reference,
            target,
            current,
            protected_branches,
        },
    }
    .conflict_params()
}

pub(crate) fn update_merge_conflict_params(
    context: &BranchContext,
    branch: String,
    upstream: String,
    progress: UpdateProgress,
) -> ConflictParams {
    MergeRetry {
        context: context.clone(),
        kind: MergeKind::UpdateByMerge {
            branch,
            upstream,
            progress,
        },
    }
    .conflict_params()
}

pub(crate) fn unfinished_merge_conflict_params(context: &BranchContext) -> ConflictParams {
    MergeRetry {
        context: context.clone(),
        kind: MergeKind::UnfinishedMerge,
    }
    .conflict_params()
}

pub(crate) fn resolve_unfinished_merge_action(
    context: BranchContext,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| {
        MergeRetry {
            context: context.clone(),
            kind: MergeKind::UnfinishedMerge,
        }
        .spawn(window, cx, ResolveMode::Initial);
    }
}

pub(crate) fn pluralize(count: usize, singular: &str, plural: &str) -> String {
    let noun = if count == 1 { singular } else { plural };
    format!("{count} {noun}")
}

pub(crate) fn merge_success_message(reference: &str, current: &str) -> String {
    format!("Merged {reference} to {current}")
}

pub(crate) fn update_title(files: Option<usize>, commits: usize) -> String {
    let commits = pluralize(commits, "commit", "commits");
    match files {
        Some(files) => format!("{} updated in {commits}", pluralize(files, "file", "files")),
        None => format!("Updated in {commits}"),
    }
}

pub(crate) fn update_message(branch: Option<&str>, onto: Option<&str>) -> String {
    match (branch, onto) {
        (Some(branch), Some(onto)) => format!("Updated {branch} from {onto}"),
        (Some(branch), None) => format!("Updated {branch}"),
        (None, _) => "Updated the current branch".to_string(),
    }
}

async fn updated_file_count(
    context: &BranchContext,
    before: Option<&str>,
    cx: &mut AsyncWindowContext,
) -> Result<usize> {
    let after = super::head_sha(context, cx).await?;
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

pub(crate) async fn update_notice(
    context: &BranchContext,
    branch: Option<&str>,
    onto: Option<&str>,
    progress: &UpdateProgress,
    cx: &mut AsyncWindowContext,
) -> BranchNotice {
    let files = updated_file_count(context, progress.head_before.as_deref(), cx)
        .await
        .log_err();
    let head_after = super::head_sha(context, cx).await.log_err().flatten();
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

pub(crate) fn updated_commits_range(before: Option<&str>, after: Option<&str>) -> Option<String> {
    match (before, after) {
        (Some(before), Some(after)) if before != after => Some(format!("{before}..{after}")),
        _ => None,
    }
}

pub(crate) async fn restore_stash(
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

pub(crate) fn merge_restore_labels(reference: &str) -> RestoreLabels {
    RestoreLabels::new(MERGE_OPERATION_TITLE, reference.to_string())
}

pub(crate) fn merged_notice(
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
                super::super::manage::delete_ref(
                    delete_context.clone(),
                    delete_target.clone(),
                    window,
                    cx,
                )
            },
        );
    }
    notice
}

pub(crate) fn delete_merged_branch_label(name: &str) -> String {
    format!("Delete {name}")
}

pub(crate) async fn merge_is_unfinished(
    context: &BranchContext,
    cx: &mut AsyncWindowContext,
) -> Result<bool> {
    Ok(super::operation_in_progress(context, cx).await? == Some(RepositoryOperation::Merge))
}
