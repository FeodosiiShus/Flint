use super::*;
use util::ResultExt as _;

use crate::merge_tool::conflict_resolution::labels::{MergeLabels, load_repository_facts};

const ABORT_MERGE_TITLE: &str = "Abort Merge";
const MERGE_ABORTED_MESSAGE: &str = "Merge abort succeeded";
const MERGE_ABORT_FAILED_TITLE: &str = "Merge abort failed";
const MERGE_RESTORE_OPERATION_TITLE: &str = "merge";
const MERGE_RESTORE_DESTINATION_NAME: &str = "HEAD";

pub(super) fn abort_merge(context: BranchContext, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = abort_merge_flow(&context, cx).await {
                integrate::notify_failure(&context, MERGE_ABORT_FAILED_TITLE, &error, cx);
            }
        })
        .detach();
}

async fn abort_merge_flow(context: &BranchContext, cx: &mut AsyncWindowContext) -> Result<()> {
    let mention = cx.update(|_, app| integrate::repository_mention(context, app))?;
    let message = abort_merge_message(context, &mention, cx).await;
    let answer = cx.prompt(
        PromptLevel::Warning,
        ABORT_MERGE_TITLE,
        Some(message.as_str()),
        &[
            PromptButton::cancel(CANCEL_LABEL),
            PromptButton::new(ABORT_LABEL),
        ],
    );
    if !matches!(answer.await, Ok(1)) {
        return Ok(());
    }
    let stash = stash_of_current_operation(context, cx).await;
    let receiver = context
        .repository
        .update(cx, |repository, _| repository.merge_abort());
    receiver.await??;
    cx.update(|_, app| context.dismiss_conflict_notification(app))?;
    integrate::restore_stash(
        context,
        stash,
        RestoreLabels::new(
            MERGE_RESTORE_OPERATION_TITLE,
            MERGE_RESTORE_DESTINATION_NAME,
        ),
        cx,
    )
    .await;
    integrate::notify(context, BranchNotice::info(MERGE_ABORTED_MESSAGE), cx);
    Ok(())
}

async fn abort_merge_message(
    context: &BranchContext,
    mention: &str,
    cx: &mut AsyncWindowContext,
) -> String {
    match abort_merge_branch_message(context, mention, cx).await {
        Some(message) => message,
        None => format!("Abort merge{mention}?"),
    }
}

async fn abort_merge_branch_message(
    context: &BranchContext,
    mention: &str,
    cx: &mut AsyncWindowContext,
) -> Option<String> {
    let fs = context
        .workspace
        .read_with(cx, |workspace, cx| {
            workspace.project().read(cx).fs().clone()
        })
        .ok()?;
    let facts = load_repository_facts(&context.repository, &fs, cx)
        .await
        .warn_on_err()?;
    let labels = MergeLabels::for_facts(&facts);
    let theirs = labels.theirs.as_deref()?;
    let yours = labels.yours.as_deref()?;
    Some(format!(
        "Stop merging {theirs} into {yours}{mention}? The conflicts you resolved so far will be lost."
    ))
}
