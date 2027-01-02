use super::*;

/// Like in IntelliJ, only "Accept and Finish" goes on with the rebase from the notification.
async fn resolve_update_from_notification(
    context: &BranchContext,
    report: &RebaseReport,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let report = &RebaseReport {
        stash: stash_of_current_operation(context, cx).await,
        ..report.clone()
    };
    let resolution = cx
        .update(|window, app| {
            context.resolve_conflicts(
                rebase_conflict_params(context, report),
                ResolverBehavior::ContinueRebase,
                ResolveMode::FromNotification,
                window,
                app,
            )
        })?
        .await;
    if resolution.proceed {
        if resolution.should_finish_merge {
            complete_rebase(context, report, cx).await;
        }
        return Ok(());
    }
    if resolution.all_resolved {
        integrate::notify(context, rebase_stopped_notice(), cx);
    }
    if resolution.should_finish_merge || resolution.all_resolved {
        report_kept_stash(context, report, cx);
    }
    Ok(())
}

pub(super) fn resolve_update_action(
    context: BranchContext,
    report: RebaseReport,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| {
        let context = context.clone();
        let report = report.clone();
        window
            .spawn(cx, async move |cx| {
                if let Err(error) = resolve_update_from_notification(&context, &report, cx).await {
                    integrate::notify_failure(&context, "Rebase failed", &error, cx);
                }
            })
            .detach();
    }
}
