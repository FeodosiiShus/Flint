//! The prompt offered after the remote rejects a push.

use super::super::integrate::{self, UpdateMethod};
use super::super::manage::notify_failure;
use super::super::push_result::PushTarget;
use super::{
    BranchContext, PUSH_REJECTED_CANCEL, PUSH_REJECTED_MERGE, PUSH_REJECTED_REBASE,
    PUSH_REJECTED_TITLE,
};
use gpui::{AnyWindowHandle, AsyncWindowContext, Entity, PromptLevel};
use util::ResultExt as _;
use workspace::ModalLayer;

pub(crate) enum RejectedPushOutcome {
    Updated,
    ConflictsResolved,
    NotUpdated,
    PushAgain,
}

/// IntelliJ's `GitRejectedPushUpdateDialog`, offered only when the pushed branch is the current
/// branch and the target is its tracked branch, as the update merges that branch in.
pub(crate) async fn update_after_rejection(
    context: &BranchContext,
    target: &PushTarget,
    remote_host: Option<&(Entity<ModalLayer>, AnyWindowHandle)>,
    cx: &mut AsyncWindowContext,
) -> RejectedPushOutcome {
    let pushes_tracked_branch = cx
        .update(|_, cx| {
            context.current_branch(cx).is_some_and(|branch| {
                *branch.name() == *target.branch
                    && branch.upstream.as_ref().is_some_and(|upstream| {
                        upstream.remote_name() == Some(&*target.remote)
                            && upstream.branch_name() == Some(&*target.remote_branch)
                    })
            })
        })
        .unwrap_or(false);
    if !pushes_tracked_branch {
        return RejectedPushOutcome::NotUpdated;
    }
    let saved_method = cx
        .update(|_, cx| integrate::saved_update_method(cx))
        .unwrap_or_default();
    let answers = push_rejected_answers(saved_method);
    let message = push_rejected_message(&target.branch);
    let answer = match remote_host {
        Some((_, host_window)) => {
            // The prompt must stand on the window that opened the dialog. That
            // window is hidden in the editor's place, so `Window::prompt` on it
            // would swap the editor back to the front; activate it first, which
            // swaps this window into its place instead.
            let outcome = host_window.update(cx, |_, window, cx| {
                window.activate_window();
                window.prompt(
                    PromptLevel::Warning,
                    PUSH_REJECTED_TITLE,
                    Some(&message),
                    &answers,
                    cx,
                )
            });
            match outcome {
                Ok(prompt) => prompt.await.log_err(),
                Err(error) => {
                    log::error!("could not prompt over the hosting window: {error:#}");
                    None
                }
            }
        }
        None => cx
            .prompt(
                PromptLevel::Warning,
                PUSH_REJECTED_TITLE,
                Some(&message),
                &answers,
            )
            .await
            .log_err(),
    };
    let rebase = match answer.and_then(|index| answers.get(index)) {
        Some(&PUSH_REJECTED_REBASE) => true,
        Some(&PUSH_REJECTED_MERGE) => false,
        _ => return RejectedPushOutcome::NotUpdated,
    };
    match integrate::update_after_rejected_push(context, rebase, cx).await {
        Ok(outcome) => outcome,
        Err(error) => {
            cx.update(|_, cx| notify_failure(context, "Update failed", error, cx))
                .log_err();
            RejectedPushOutcome::Updated
        }
    }
}

/// IntelliJ makes the update method saved in the Update dialog the default button.
pub(crate) fn push_rejected_answers(saved_method: UpdateMethod) -> [&'static str; 3] {
    match saved_method {
        UpdateMethod::Rebase => [
            PUSH_REJECTED_REBASE,
            PUSH_REJECTED_MERGE,
            PUSH_REJECTED_CANCEL,
        ],
        UpdateMethod::Merge => [
            PUSH_REJECTED_MERGE,
            PUSH_REJECTED_REBASE,
            PUSH_REJECTED_CANCEL,
        ],
    }
}

/// IntelliJ's `push.rejected.only.one.git.repo` followed by `push.rejected.merge.needed`.
pub(crate) fn push_rejected_message(branch: &str) -> String {
    format!(
        "Push of the current branch \"{branch}\" was rejected. Remote changes need to be merged before pushing."
    )
}
