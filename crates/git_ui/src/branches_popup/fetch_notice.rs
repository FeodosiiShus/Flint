use gpui::SharedString;

use crate::branch_operations::BranchNotice;

const FETCH_SUCCESSFUL: &str = "Fetch successful";
const FETCH_FAILED: &str = "Fetch failed";

/// `GitFetchResult.showNotification`: a title-only notice on success, the errors on failure.
pub fn fetch_result_notice(failures: &[(SharedString, String)], several: bool) -> BranchNotice {
    if failures.is_empty() {
        return BranchNotice::info("").title(FETCH_SUCCESSFUL);
    }
    let message = failures
        .iter()
        .map(|(repository, error)| {
            if several {
                format!("{repository}: {error}")
            } else {
                error.clone()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    BranchNotice::error(message).title(FETCH_FAILED)
}

pub(crate) async fn fetch_failures(
    receivers: Vec<(
        SharedString,
        futures::channel::oneshot::Receiver<anyhow::Result<git::repository::RemoteCommandOutput>>,
    )>,
) -> (Vec<(SharedString, String)>, bool) {
    let mut failures = Vec::new();
    let mut cancelled = false;
    for (name, receiver) in receivers {
        let error = match receiver.await {
            Ok(Ok(_)) => continue,
            Ok(Err(error)) => error,
            Err(canceled) => anyhow::Error::new(canceled),
        };
        match crate::branch_operations::failure_text(&error) {
            Some(text) => failures.push((name, text.trim().to_string())),
            None => cancelled = true,
        }
    }
    (failures, cancelled)
}
