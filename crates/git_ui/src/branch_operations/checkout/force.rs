use anyhow::{Error, Result};
use git::repository::{DiscardedChanges, GitFailureKind, RepoPath};
use gpui::AsyncWindowContext;
use util::ResultExt as _;

use super::{
    StepOutcome, StepRun, StoppedRebase, execute_step, git_failure, receive, report_failure,
    stash_and_retry,
};
use crate::branch_operations::smart_operation::{
    SmartChoice, SmartOperation, confirm_smart_operation,
};
use crate::branch_operations::{BranchContext, integrate};

const NOT_RESTORED_TITLE: &str = "Local changes were not restored";

/// Asks what to do about the local changes of `files`, which the step would overwrite.
pub(super) async fn ask(
    context: BranchContext,
    run: StepRun,
    files: Vec<String>,
    cx: &mut AsyncWindowContext,
) -> Option<StepOutcome> {
    let operation = run.operation;
    let offers_force =
        operation == SmartOperation::Checkout && can_discard(&context, &files, cx).await;
    let Ok(decision) = cx.update(|window, cx| {
        confirm_smart_operation(&context, operation, files.clone(), offers_force, window, cx)
    }) else {
        return None;
    };
    match decision.await {
        SmartChoice::Cancel => None,
        SmartChoice::Force => force_step(context, run, files, cx).await,
        SmartChoice::Smart => stash_and_retry(&context, &run, cx).await,
    }
}

fn repository_paths(files: &[String]) -> Result<Vec<RepoPath>> {
    files.iter().map(|file| RepoPath::new(file)).collect()
}

async fn can_discard(
    context: &BranchContext,
    files: &[String],
    cx: &mut AsyncWindowContext,
) -> bool {
    let Some(paths) = repository_paths(files).log_err() else {
        return false;
    };
    let answer = context.repository.update(cx, |repository, _| {
        repository.can_discard_for_checkout(paths)
    });
    receive(answer).await.log_err().unwrap_or(false)
}

struct FailedStep {
    files: Vec<String>,
    discarded: DiscardedChanges,
    error: Error,
}

struct ForcedStep {
    files: Vec<String>,
    discarded: DiscardedChanges,
    outcome: Result<StepOutcome>,
}

async fn discard_for_step(
    context: &BranchContext,
    run: &StepRun,
    files: &[String],
    cx: &mut AsyncWindowContext,
) -> Option<DiscardedChanges> {
    match discard_changes(context, files, cx).await {
        Ok(discarded) => Some(discarded),
        Err(error) => {
            report_failure(context, run, &error, cx);
            None
        }
    }
}

async fn discard_changes(
    context: &BranchContext,
    files: &[String],
    cx: &mut AsyncWindowContext,
) -> Result<DiscardedChanges> {
    let paths = repository_paths(files)?;
    let discarding = context
        .repository
        .update(cx, |repository, _| repository.discard_for_checkout(paths));
    receive(discarding).await
}

async fn failed_step_files(
    context: &BranchContext,
    run: &StepRun,
    failure: FailedStep,
    cx: &mut AsyncWindowContext,
) -> Option<Vec<String>> {
    let FailedStep {
        mut files,
        discarded,
        error,
    } = failure;
    let restoring = context.repository.update(cx, |repository, _| {
        repository.restore_after_checkout(discarded)
    });
    match receive(restoring).await {
        Ok(true) => {}
        // The branch was switched anyway, so only the failure is left to show.
        Ok(false) => {
            report_failure(context, run, &error, cx);
            return None;
        }
        Err(restore_error) => {
            report_failure(context, run, &error, cx);
            integrate::notify_failure(context, NOT_RESTORED_TITLE, &restore_error, cx);
            return None;
        }
    }
    let Some(new_files) = newly_overwritten(&error) else {
        report_failure(context, run, &error, cx);
        return None;
    };
    files.extend(new_files);
    files.sort();
    files.dedup();
    Some(files)
}

async fn retry_after_failed_step(
    context: BranchContext,
    run: StepRun,
    failure: FailedStep,
    cx: &mut AsyncWindowContext,
) -> Option<StepOutcome> {
    let files = failed_step_files(&context, &run, failure, cx).await?;
    Box::pin(ask(context, run, files, cx)).await
}

async fn finish_forced_step(
    context: BranchContext,
    run: StepRun,
    step: ForcedStep,
    cx: &mut AsyncWindowContext,
) -> Option<StepOutcome> {
    let ForcedStep {
        files,
        discarded,
        outcome,
    } = step;
    match outcome {
        Ok(outcome) => {
            let forgetting = context
                .repository
                .update(cx, |repository, _| repository.forget_discarded(discarded));
            // A stash that stays behind loses nothing.
            receive(forgetting).await.log_err();
            Some(
                run.announce(&context, outcome, StoppedRebase::default(), cx)
                    .await,
            )
        }
        Err(error) => {
            let failure = FailedStep {
                files,
                discarded,
                error,
            };
            retry_after_failed_step(context, run, failure, cx).await
        }
    }
}

/// Discards the local changes of `files` only and runs the step as usual. `git checkout --force`
/// would also discard every change the dialog did not list.
async fn force_step(
    context: BranchContext,
    run: StepRun,
    files: Vec<String>,
    cx: &mut AsyncWindowContext,
) -> Option<StepOutcome> {
    let discarded = discard_for_step(&context, &run, &files, cx).await?;
    let outcome = execute_step(&context.repository, &run.step, cx).await;
    let step = ForcedStep {
        files,
        discarded,
        outcome,
    };
    finish_forced_step(context, run, step, cx).await
}

/// Files that got local changes while the dialog was open.
fn newly_overwritten(error: &Error) -> Option<Vec<String>> {
    match git_failure(error).map(|failure| &failure.kind) {
        Some(GitFailureKind::LocalChangesWouldBeOverwritten { files }) => Some(files.clone()),
        _ => None,
    }
}
