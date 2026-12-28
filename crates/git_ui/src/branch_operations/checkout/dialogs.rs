use futures::channel::oneshot;
use gpui::{App, AsyncWindowContext, Window};
use util::ResultExt as _;

use super::{
    CHECKOUT_AND_REBASE_FAILED, CreateBranchRequest, HEAD_REFERENCE, LocalCommitsAnswer,
    LocalCommitsPrompt, REBASE_FAILED, StepRun, ask_local_commits, current_base_label,
    failure_message, is_current_branch, local_branch, local_commits_missing_from, rebase_may_start,
    run_step_async,
};
use crate::branch_operations::{BranchContext, BranchNotice, integrate, rebasing_progress_title};

pub(super) type CompletionSender = oneshot::Sender<anyhow::Result<()>>;

fn finish_ok(completion: Option<CompletionSender>) {
    if let Some(completion) = completion {
        completion.send(Ok(())).ok();
    }
}

fn finish_err(completion: Option<CompletionSender>, message: impl Into<String>) {
    if let Some(completion) = completion {
        let message: String = message.into();
        completion.send(Err(anyhow::anyhow!(message))).ok();
    }
}

pub(crate) fn rebase_remote_into_local(
    context: BranchContext,
    remote: String,
    local: String,
    reset: bool,
    window: &mut Window,
    cx: &mut App,
    completion: Option<CompletionSender>,
) {
    let saving = context.save_documents(cx);
    let progress = context.start_progress(rebasing_progress_title(&local), cx);
    window
        .spawn(cx, async move |cx| {
            saving.await;
            rebase_remote_flow(context, remote, local, reset, completion, cx).await;
            drop(progress);
        })
        .detach();
}

async fn rebase_remote_flow(
    context: BranchContext,
    remote: String,
    local: String,
    reset: bool,
    mut completion: Option<CompletionSender>,
    cx: &mut AsyncWindowContext,
) {
    let is_current = cx
        .update(|_, cx| is_current_branch(&context, &local, cx))
        .unwrap_or(false);
    if is_current {
        let message = format!("Cannot overwrite current branch {local}");
        finish_err(completion, message.clone());
        let notice = BranchNotice::error(message).title(CHECKOUT_AND_REBASE_FAILED);
        cx.update(|_, cx| context.notify(notice, cx)).log_err();
        return;
    }
    if reset {
        match local_commits_missing_from(&context, &local, &remote, cx).await {
            Ok(false) => {}
            Ok(true) => {
                let prompt =
                    LocalCommitsPrompt::drop_only(format!("Checkout {remote}"), &local, &remote);
                if ask_local_commits(&prompt, cx).await != LocalCommitsAnswer::Drop {
                    finish_ok(completion);
                    return;
                }
            }
            Err(error) => {
                finish_err(completion, failure_message(&error));
                integrate::notify_failure(&context, CHECKOUT_AND_REBASE_FAILED, &error, cx);
                return;
            }
        }
    }
    let base = cx
        .update(|_, cx| current_base_label(&context, cx))
        .unwrap_or_else(|_| HEAD_REFERENCE.to_string());
    let created = run_step_async(
        context.clone(),
        StepRun::create_branch_before_rebase(&local, &remote, reset)
            .with_completion(completion.take()),
        cx,
    )
    .await;
    if !created {
        return;
    }
    if !rebase_may_start(&context, &local, cx).await {
        finish_ok(completion);
        return;
    }
    let run = StepRun::rebase(&local, HEAD_REFERENCE, &base, CHECKOUT_AND_REBASE_FAILED)
        .with_completion(completion.take());
    run_step_async(context, run, cx).await;
}

pub(crate) fn create_branch_from(
    context: BranchContext,
    request: CreateBranchRequest,
    window: &mut Window,
    cx: &mut App,
    completion: Option<CompletionSender>,
) {
    let local_exists = local_branch(&context, &request.name, cx).is_some();
    let saving = context.save_documents(cx);
    let progress = context.start_progress(request.progress_title(), cx);
    window
        .spawn(cx, async move |cx| {
            saving.await;
            create_branch_flow(context, request, local_exists, completion, cx).await;
            drop(progress);
        })
        .detach();
}

async fn create_branch_flow(
    context: BranchContext,
    request: CreateBranchRequest,
    local_exists: bool,
    mut completion: Option<CompletionSender>,
    cx: &mut AsyncWindowContext,
) {
    if local_exists && request.overwrite {
        match local_commits_missing_from(&context, &request.name, &request.start, cx).await {
            Ok(false) => {}
            Ok(true) => {
                let prompt = LocalCommitsPrompt::for_new_branch(&request);
                match ask_local_commits(&prompt, cx).await {
                    LocalCommitsAnswer::Cancel => {
                        finish_ok(completion);
                        return;
                    }
                    LocalCommitsAnswer::Drop => {}
                    LocalCommitsAnswer::Rebase => {
                        let run = StepRun::rebase(
                            &request.name,
                            &request.start,
                            request.start_label(),
                            REBASE_FAILED,
                        )
                        .with_completion(completion.take());
                        run_step_async(context, run, cx).await;
                        return;
                    }
                }
            }
            Err(error) => {
                let failure_title = StepRun::create_branch(&request).failure_title;
                finish_err(completion, failure_message(&error));
                integrate::notify_failure(&context, failure_title, &error, cx);
                return;
            }
        }
    }
    run_step_async(
        context,
        StepRun::create_branch(&request).with_completion(completion.take()),
        cx,
    )
    .await;
}
