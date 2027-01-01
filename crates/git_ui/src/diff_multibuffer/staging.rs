use super::*;

pub(crate) fn can_stage_all(diff: &DiffMultibuffer, cx: &App) -> bool {
    diff.repo(cx)
        .is_some_and(|repository| crate::git_panel::repository_can_stage_all(repository.read(cx)))
}

pub(crate) fn can_unstage_all(diff: &DiffMultibuffer, cx: &App) -> bool {
    diff.repo(cx)
        .is_some_and(|repository| crate::git_panel::repository_can_unstage_all(repository.read(cx)))
}

pub(crate) fn change_all_files_stage(
    diff: &mut DiffMultibuffer,
    stage: bool,
    cx: &mut Context<DiffMultibuffer>,
) {
    let Some(repository) = diff.repo(cx) else {
        return;
    };
    diff.workspace
        .update(cx, |workspace, cx| {
            if let Some(panel) = workspace.panel::<GitPanel>(cx) {
                panel.update(cx, |panel, cx| {
                    crate::git_panel::StagingActions
                        .change_repository_stage(panel, repository, stage, cx)
                });
            }
        })
        .log_err();
}

pub(crate) fn commit_in_shown_repository(
    diff: &mut DiffMultibuffer,
    force_mode: ForceMode,
    window: &mut Window,
    cx: &mut Context<DiffMultibuffer>,
) {
    let panel = diff
        .workspace
        .upgrade()
        .and_then(|workspace| workspace.read(cx).panel::<GitPanel>(cx));
    if let Some((panel, repository)) = panel.zip(diff.repo(cx))
        && (panel.read(cx).active_repository.as_ref() != Some(&repository)
            || panel.read(cx).pending.has_pending_commit_modal())
    {
        panel.update(cx, |panel, cx| {
            crate::git_panel::panel_lifecycle::open_commit_modal_for_repository(
                panel, repository, force_mode, window, cx,
            );
        });
    } else {
        cx.propagate();
    }
}
