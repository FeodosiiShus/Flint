use anyhow::{Result, anyhow};
use futures::channel::oneshot;
use gpui::{App, SharedString, Window};
use util::ResultExt as _;

use super::{notify_failure, renamed_branch_message, settle};
use crate::branch_operations::{BranchContext, BranchNotice, renaming_progress_title};

pub(in crate::branch_operations) fn perform_rename_with_completion(
    context: BranchContext,
    old_name: SharedString,
    new_name: SharedString,
    unset_upstream: bool,
    window: &mut Window,
    cx: &mut App,
    completion: Option<oneshot::Sender<Result<()>>>,
) {
    let progress = context.start_progress(renaming_progress_title(&old_name, &new_name), cx);
    window
        .spawn(cx, async move |cx| {
            let _progress = progress;
            let mut completion = completion;
            let rename = context.repository.update(cx, |repository, _| {
                repository.rename_branch(old_name.to_string(), new_name.to_string())
            });
            if let Err(error) = settle(rename).await {
                let message = format!("{error:#}");
                if let Some(completion) = completion.take() {
                    completion.send(Err(anyhow!(message))).ok();
                }
                cx.update(|_window, cx| {
                    notify_failure(
                        &context,
                        format!("Could not rename {old_name} to {new_name}"),
                        error,
                        cx,
                    )
                })
                .log_err();
                return;
            }

            if unset_upstream {
                let unset = context.repository.update(cx, |repository, _| {
                    repository.set_upstream(new_name.to_string(), None)
                });
                if let Err(error) = settle(unset).await
                    && !is_no_upstream_error(&error)
                {
                    if let Some(completion) = completion.take() {
                        completion.send(Ok(())).ok();
                    }
                    cx.update(|_window, cx| {
                        notify_failure(
                            &context,
                            format!("Could not unset upstream of branch {new_name}"),
                            error,
                            cx,
                        )
                    })
                    .log_err();
                    return;
                }
            }

            if let Some(completion) = completion.take() {
                completion.send(Ok(())).ok();
            }
            cx.update(|_window, cx| {
                context.notify(
                    BranchNotice::success(renamed_branch_message(&old_name, &new_name)),
                    cx,
                );
            })
            .log_err();
        })
        .detach();
}

// IntelliJ's `GitRenameBranchOperation` ignores only this unset failure.
fn is_no_upstream_error(error: &anyhow::Error) -> bool {
    let text = format!("{error:#}");
    text.lines()
        .any(|line| line.contains("fatal:") && line.contains("has no upstream information"))
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;

    use super::*;

    #[test]
    fn only_a_missing_upstream_is_ignored_when_unsetting_it_after_a_rename() {
        assert!(is_no_upstream_error(&anyhow!(
            "fatal: branch 'x' has no upstream information"
        )));
        assert!(!is_no_upstream_error(&anyhow!(
            "fatal: could not lock config file .git/config"
        )));
    }
}
