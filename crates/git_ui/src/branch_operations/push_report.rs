use git::repository::RemoteCommandOutput;
use git::{GitHostingProviderRegistry, parse_git_remote_url};
use gpui::AsyncWindowContext;
use util::ResultExt as _;

use super::BranchContext;
use super::manage::{notify_failure, settle};
use super::push_dialog::PushRequest;
use super::push_result::{PushTarget, push_succeeded_notice};

pub(crate) async fn report_push_success(
    context: &BranchContext,
    request: &PushRequest,
    output: &RemoteCommandOutput,
    upstream_error: Option<anyhow::Error>,
    cx: &mut AsyncWindowContext,
) {
    let offer_pull_request = can_create_pull_request(context, &request.target, cx).await;
    let notice = push_succeeded_notice(
        &request.target,
        request.pushed_commits,
        output,
        offer_pull_request,
    );
    cx.update(|_, cx| {
        context.notify(notice, cx);
        if let Some(error) = upstream_error {
            notify_failure(context, "Could not set upstream", error, cx);
        }
    })
    .log_err();
}

async fn can_create_pull_request(
    context: &BranchContext,
    target: &PushTarget,
    cx: &mut AsyncWindowContext,
) -> bool {
    let remote_urls = settle(
        context
            .repository
            .update(cx, |repository, _| repository.remote_urls()),
    )
    .await
    .log_err();
    let Some(remote_url) = remote_urls.and_then(|urls| urls.get(&*target.remote).cloned()) else {
        return false;
    };
    let known_host = cx
        .update(|_, cx| {
            GitHostingProviderRegistry::try_global(cx)
                .is_some_and(|registry| parse_git_remote_url(registry, &remote_url).is_some())
        })
        .unwrap_or(false);
    if !known_host {
        return false;
    }
    let default_branch = settle(
        context
            .repository
            .update(cx, |repository, _| repository.default_branch(false)),
    )
    .await
    .log_err()
    .flatten();
    default_branch.as_deref() != Some(&*target.remote_branch)
}
