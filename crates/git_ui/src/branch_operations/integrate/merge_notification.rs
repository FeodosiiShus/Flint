use std::rc::Rc;

use anyhow::Result;
use gpui::{App, AsyncWindowContext, Window};

use super::super::ongoing::stash_of_current_operation;
use super::super::smart_operation::{RestoreLabels, local_changes_not_restored_notice};
use super::{
    BranchContext, MERGE_OPERATION_TITLE, RefTarget, merge_is_unfinished, merge_restore_labels,
    merged_notice, notify, notify_failure, restore_stash, update_notice,
};
use crate::branch_operations::ongoing::UpdateProgress;
use crate::merge_tool::conflict_resolution::{ConflictParams, ResolveMode, ResolverBehavior};

const UNFINISHED_MERGE_DESTINATION: &str = "HEAD";

/// The stash kept for a merge is restored only once the merge is finished:
/// closing the dialog with conflicts left keeps it, like IntelliJ does.
async fn resolve_merge_and_restore_stash(
    context: &BranchContext,
    params: ConflictParams,
    behavior: ResolverBehavior,
    mode: ResolveMode,
    labels: RestoreLabels,
    kept_operation: &'static str,
    cx: &mut AsyncWindowContext,
) -> Result<bool> {
    let stash = stash_of_current_operation(context, cx).await;
    let resolution =
        cx.update(|window, app| context.resolve_conflicts(params, behavior, mode, window, app))?;
    let resolution = resolution.await;
    if resolution.proceed && !merge_is_unfinished(context, cx).await? {
        restore_stash(context, stash, labels, cx).await;
        return Ok(true);
    }
    if resolution.should_finish_merge && stash.is_some() {
        notify(
            context,
            local_changes_not_restored_notice(kept_operation),
            cx,
        );
    }
    Ok(false)
}

fn spawn_merge_resolution(
    context: BranchContext,
    params: ConflictParams,
    behavior: ResolverBehavior,
    mode: ResolveMode,
    labels: RestoreLabels,
    failure_title: String,
    window: &mut Window,
    cx: &mut App,
) {
    window
        .spawn(cx, async move |cx| {
            let finished = resolve_merge_and_restore_stash(
                &context,
                params,
                behavior,
                mode,
                labels,
                MERGE_OPERATION_TITLE,
                cx,
            )
            .await;
            if let Err(error) = finished {
                notify_failure(&context, failure_title, &error, cx);
            }
        })
        .detach();
}

pub(crate) fn user_merge_conflict_params(
    context: &BranchContext,
    reference: String,
    target: RefTarget,
    current: String,
    protected_branches: Vec<String>,
) -> ConflictParams {
    let resolve_again = user_merge_resolve_again(
        context.clone(),
        reference.clone(),
        target.clone(),
        current.clone(),
        protected_branches.clone(),
    );
    ConflictParams {
        resolve_again: Some(Rc::new(resolve_again)),
        ..ConflictParams::for_user_merge(&reference)
    }
}

fn user_merge_resolve_again(
    context: BranchContext,
    reference: String,
    target: RefTarget,
    current: String,
    protected_branches: Vec<String>,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| {
        let context = context.clone();
        let reference = reference.clone();
        let target = target.clone();
        let current = current.clone();
        let protected_branches = protected_branches.clone();
        window
            .spawn(cx, async move |cx| {
                let params = user_merge_conflict_params(
                    &context,
                    reference.clone(),
                    target.clone(),
                    current.clone(),
                    protected_branches.clone(),
                );
                let finished = resolve_merge_and_restore_stash(
                    &context,
                    params,
                    ResolverBehavior::CommitMergeWhenFinishRequested,
                    ResolveMode::FromNotification,
                    merge_restore_labels(&reference),
                    MERGE_OPERATION_TITLE,
                    cx,
                )
                .await;
                match finished {
                    Ok(true) => notify(
                        &context,
                        merged_notice(&context, &target, &current, &protected_branches),
                        cx,
                    ),
                    Ok(false) => {}
                    Err(error) => {
                        notify_failure(&context, format!("Could Not Merge {reference}"), &error, cx)
                    }
                }
            })
            .detach();
    }
}

pub(crate) fn update_merge_conflict_params(
    context: &BranchContext,
    branch: String,
    upstream: String,
    progress: UpdateProgress,
) -> ConflictParams {
    let resolve_again = update_merge_resolve_again(context.clone(), branch, upstream, progress);
    ConflictParams {
        resolve_again: Some(Rc::new(resolve_again)),
        ..ConflictParams::for_update_by_merge()
    }
}

fn update_merge_resolve_again(
    context: BranchContext,
    branch: String,
    upstream: String,
    progress: UpdateProgress,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| {
        let context = context.clone();
        let branch = branch.clone();
        let upstream = upstream.clone();
        let progress = progress.clone();
        window
            .spawn(cx, async move |cx| {
                let params = update_merge_conflict_params(
                    &context,
                    branch.clone(),
                    upstream.clone(),
                    progress.clone(),
                );
                let finished = resolve_merge_and_restore_stash(
                    &context,
                    params,
                    ResolverBehavior::CommitMergeAlways,
                    ResolveMode::FromNotification,
                    RestoreLabels::update(),
                    super::super::smart_operation::UPDATE_OPERATION_TITLE,
                    cx,
                )
                .await;
                match finished {
                    Ok(true) => {
                        let notice =
                            update_notice(&context, Some(&branch), Some(&upstream), &progress, cx)
                                .await;
                        notify(&context, notice, cx);
                    }
                    Ok(false) => {}
                    Err(error) => notify_failure(&context, "Update failed", &error, cx),
                }
            })
            .detach();
    }
}

pub(crate) fn unfinished_merge_conflict_params(context: &BranchContext) -> ConflictParams {
    let resolve_again = unfinished_merge_resolve_again(context.clone());
    ConflictParams {
        resolve_again: Some(Rc::new(resolve_again)),
        ..ConflictParams::for_unfinished_merge()
    }
}

fn unfinished_merge_resolve_again(
    context: BranchContext,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| {
        let context = context.clone();
        spawn_merge_resolution(
            context.clone(),
            unfinished_merge_conflict_params(&context),
            ResolverBehavior::CommitMergeWhenFinishRequested,
            ResolveMode::FromNotification,
            RestoreLabels::new(MERGE_OPERATION_TITLE, UNFINISHED_MERGE_DESTINATION),
            "Could Not Merge".to_string(),
            window,
            cx,
        );
    }
}

pub(crate) fn resolve_unfinished_merge_action(
    context: BranchContext,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| {
        let context = context.clone();
        spawn_merge_resolution(
            context.clone(),
            unfinished_merge_conflict_params(&context),
            ResolverBehavior::CommitMergeWhenFinishRequested,
            ResolveMode::Initial,
            RestoreLabels::new(MERGE_OPERATION_TITLE, UNFINISHED_MERGE_DESTINATION),
            "Could Not Merge".to_string(),
            window,
            cx,
        );
    }
}
