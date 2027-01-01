use super::*;

/// Amend, sign-off and skip-hooks: the panel-side work around `CommitToggles`.
/// Entering amend saves the draft it displaces; leaving it restores that draft.
pub(crate) struct AmendAndToggles;

impl AmendAndToggles {
    pub(crate) fn amend_pending(panel: &GitPanel) -> bool {
        panel.commit_toggles.amend_pending()
    }

    /// Sets the pending amend state, ensuring that the original commit message
    /// is either saved, when `value` is `true` and there's no pending amend, or
    /// restored, when `value` is `false` and there's a pending amend.
    pub(crate) fn set_amend_pending(panel: &mut GitPanel, value: bool, cx: &mut Context<GitPanel>) {
        if value && !panel.commit_toggles.amend_pending() {
            let current_message = panel.commit_message.buffer().read(cx).text();
            let head = panel.commit_toggles.head_sha(panel, cx);
            panel.commit_toggles.begin_amend(&current_message, head);
        } else if !value && panel.commit_toggles.amend_pending() {
            let message = panel.commit_toggles.end_amend();
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| {
                    let start = buffer.anchor_before(0);
                    let end = buffer.anchor_after(buffer.len());
                    buffer.edit([(start..end, message)], None, cx);
                });
        }

        CommitTextSuggester.refresh_commit_message_language(panel, cx);
        panel_lifecycle::serialize(panel, cx);
        cx.notify();
    }

    pub(crate) fn toggle_amend_pending(panel: &mut GitPanel, cx: &mut Context<GitPanel>) {
        Self::set_amend_pending(panel, !panel.commit_toggles.amend_pending(), cx);
        if panel.commit_toggles.amend_pending() {
            CommitTextSuggester.load_last_commit_message(panel, cx);
        }
    }

    pub(crate) fn abandon_stale_amend(panel: &mut GitPanel, cx: &mut Context<GitPanel>) {
        if !panel.commit_toggles.amend_pending() || panel.pending.commit_running() {
            return;
        }
        let Some(head) = panel.commit_toggles.head_sha(panel, cx) else {
            return;
        };
        if panel.commit_toggles.note_head(&head) {
            Self::set_amend_pending(panel, false, cx);
        }
    }

    pub(crate) fn signoff_enabled(panel: &GitPanel) -> bool {
        panel.commit_toggles.signoff_enabled()
    }

    pub(crate) fn skip_hooks_enabled(panel: &GitPanel) -> bool {
        panel.commit_toggles.skip_hooks_enabled()
    }

    pub(crate) fn set_skip_hooks_enabled(
        panel: &mut GitPanel,
        value: bool,
        cx: &mut Context<GitPanel>,
    ) {
        if panel.commit_toggles.set_skip_hooks_enabled(value) {
            cx.notify();
        }
    }

    pub(crate) fn toggle_skip_hooks(
        panel: &mut GitPanel,
        _: &SkipHooks,
        _window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        Self::set_skip_hooks_enabled(panel, !panel.commit_toggles.skip_hooks_enabled(), cx);
    }

    pub(crate) fn set_signoff_enabled(
        panel: &mut GitPanel,
        value: bool,
        cx: &mut Context<GitPanel>,
    ) {
        panel.commit_toggles.set_signoff_enabled(value);
        panel_lifecycle::serialize(panel, cx);
        cx.notify();
    }

    pub(crate) fn toggle_signoff_enabled(
        panel: &mut GitPanel,
        _: &Signoff,
        _window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        Self::set_signoff_enabled(panel, !panel.commit_toggles.signoff_enabled(), cx);
    }
}
