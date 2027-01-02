use anyhow::{Error, Result};
use git::repository::{GitFailureKind, RepoPath};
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

/// Discards the local changes of `files` only and runs the step as usual. `git checkout --force`
/// would also discard every change the dialog did not list.
async fn force_step(
    context: BranchContext,
    run: StepRun,
    mut files: Vec<String>,
    cx: &mut AsyncWindowContext,
) -> Option<StepOutcome> {
    let discarding = repository_paths(&files).map(|paths| {
        context
            .repository
            .update(cx, |repository, _| repository.discard_for_checkout(paths))
    });
    let discarded = match discarding {
        Ok(discarding) => receive(discarding).await,
        Err(error) => Err(error),
    };
    let discarded = match discarded {
        Ok(discarded) => discarded,
        Err(error) => {
            report_failure(&context, &run, &error, cx);
            return None;
        }
    };
    match execute_step(&context.repository, &run.step, cx).await {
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
            let restoring = context.repository.update(cx, |repository, _| {
                repository.restore_after_checkout(discarded)
            });
            match receive(restoring).await {
                Ok(true) => {}
                // The branch was switched anyway, so only the failure is left to show.
                Ok(false) => {
                    report_failure(&context, &run, &error, cx);
                    return None;
                }
                Err(restore_error) => {
                    report_failure(&context, &run, &error, cx);
                    integrate::notify_failure(&context, NOT_RESTORED_TITLE, &restore_error, cx);
                    return None;
                }
            }
            match newly_overwritten(&error) {
                Some(new_files) => {
                    files.extend(new_files);
                    files.sort();
                    files.dedup();
                    Box::pin(ask(context, run, files, cx)).await
                }
                None => {
                    report_failure(&context, &run, &error, cx);
                    None
                }
            }
        }
    }
}

/// Files that got local changes while the dialog was open.
fn newly_overwritten(error: &Error) -> Option<Vec<String>> {
    match git_failure(error).map(|failure| &failure.kind) {
        Some(GitFailureKind::LocalChangesWouldBeOverwritten { files }) => Some(files.clone()),
        _ => None,
    }
}
