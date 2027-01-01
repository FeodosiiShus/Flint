use super::*;

/// Stashing: popping or applying the stash, and stashing with an optional
/// message prompted for in a dialog.
pub(crate) struct StashActions;

impl StashActions {
    pub fn stash_pop(
        &self,
        panel: &mut GitPanel,
        _: &StashPop,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        self.unstash(panel, true, window, cx);
    }

    pub fn stash_apply(
        &self,
        panel: &mut GitPanel,
        _: &StashApply,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        self.unstash(panel, false, window, cx);
    }

    fn unstash(
        &self,
        panel: &mut GitPanel,
        pop: bool,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        let Some(active_repository) = panel.active_repository.clone() else {
            return;
        };
        crate::stash_picker::unstash(
            active_repository,
            panel.workspace.clone(),
            None,
            pop,
            window,
            cx,
        )
        .detach();
    }

    pub fn stash_all(
        &self,
        panel: &mut GitPanel,
        _: &StashAll,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        self.prompt_for_stash_message(panel, StashKind::All, window, cx);
    }

    pub fn stash_tracked(
        &self,
        panel: &mut GitPanel,
        _: &StashTracked,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        self.prompt_for_stash_message(panel, StashKind::Tracked, window, cx);
    }

    pub fn stash_staged(
        &self,
        panel: &mut GitPanel,
        _: &StashStaged,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        self.prompt_for_stash_message(panel, StashKind::Staged, window, cx);
    }

    fn prompt_for_stash_message(
        &self,
        panel: &mut GitPanel,
        kind: StashKind,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        if panel.active_repository.is_none() {
            return;
        }
        // `git::StashAll` is also registered on the workspace, which dispatches it while
        // `Workspace` is leased, so opening the modal inline would re-enter that update.
        cx.defer_in(window, move |this, window, cx| {
            let panel = cx.entity().downgrade();
            this.workspace
                .update(cx, |workspace, cx| {
                    workspace.toggle_modal(window, cx, |window, cx| {
                        StashMessageModal::new(panel, kind, window, cx)
                    });
                })
                .ok();
        });
    }

    pub(crate) fn perform_stash(
        &self,
        panel: &mut GitPanel,
        kind: StashKind,
        message: Option<String>,
        cx: &mut Context<GitPanel>,
    ) {
        let Some(active_repository) = panel.active_repository.clone() else {
            return;
        };

        cx.spawn({
            async move |this, cx| {
                let stash_task = active_repository
                    .update(cx, |repo, cx| match kind {
                        StashKind::All => repo.stash_all(message, cx),
                        StashKind::Tracked => repo.stash_tracked(message, cx),
                        StashKind::Staged => repo.stash_staged(message, cx),
                    })
                    .await;
                this.update(cx, |this, cx| {
                    stash_task
                        .map_err(|e| {
                            panel_show_error_toast(this, kind.error_action(), e, cx);
                        })
                        .ok();
                    cx.notify();
                })
            }
        })
        .detach();
    }
}
