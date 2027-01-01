use super::*;

/// Whether the commit being written amends the previous one. The head it would
/// rewrite is only known while an amend is pending, so it lives in that variant.
#[derive(Clone, PartialEq, Eq)]
enum AmendState {
    Off,
    Pending { head: Option<SharedString> },
}

/// The commit choices that are not the message itself: amending, signing off and
/// skipping hooks. The draft an amend displaced is kept here across both states,
/// as the serialized panel stores it either way.
pub(crate) struct CommitToggles {
    amend: AmendState,
    original_message: Option<String>,
    signoff_enabled: bool,
    skip_hooks_enabled: bool,
}

impl CommitToggles {
    pub(crate) fn new(
        signoff_enabled: bool,
        amend_pending: bool,
        original_message: Option<String>,
    ) -> Self {
        Self {
            amend: if amend_pending {
                AmendState::Pending { head: None }
            } else {
                AmendState::Off
            },
            original_message,
            signoff_enabled,
            skip_hooks_enabled: false,
        }
    }

    pub(crate) fn amend_pending(&self) -> bool {
        matches!(self.amend, AmendState::Pending { .. })
    }

    pub(crate) fn original_message(&self) -> Option<&String> {
        self.original_message.as_ref()
    }

    pub(crate) fn restore_amend(&mut self, pending: bool, original_message: Option<String>) {
        self.amend = if pending {
            AmendState::Pending { head: None }
        } else {
            AmendState::Off
        };
        self.original_message = original_message;
    }

    /// Enters the amend state, saving the draft it displaces.
    pub(crate) fn begin_amend(&mut self, current_message: &str, head: Option<SharedString>) {
        self.original_message = if current_message.trim().is_empty() {
            None
        } else {
            Some(current_message.to_owned())
        };
        self.amend = AmendState::Pending { head };
    }

    /// Leaves the amend state and hands back the draft it displaced.
    pub(crate) fn end_amend(&mut self) -> String {
        if self.amend_pending() {
            self.amend = AmendState::Off;
        }
        self.original_message.take().unwrap_or_default()
    }

    pub(crate) fn clear_original_message(&mut self) {
        self.original_message = None;
    }

    /// Records the head an amend started on, as the old `amend_head` field did.
    /// Returns `true` when HEAD has moved away from it, so the amend is stale.
    pub(crate) fn note_head(&mut self, head: &SharedString) -> bool {
        match &mut self.amend {
            AmendState::Pending { head: slot } => match slot {
                None => {
                    *slot = Some(head.clone());
                    false
                }
                Some(current) => current != head,
            },
            AmendState::Off => false,
        }
    }

    pub(crate) fn signoff_enabled(&self) -> bool {
        self.signoff_enabled
    }

    pub(crate) fn set_signoff_enabled(&mut self, value: bool) {
        self.signoff_enabled = value;
    }

    pub(crate) fn skip_hooks_enabled(&self) -> bool {
        self.skip_hooks_enabled
    }

    pub(crate) fn set_skip_hooks_enabled(&mut self, value: bool) -> bool {
        let changed = self.skip_hooks_enabled != value;
        self.skip_hooks_enabled = value;
        changed
    }

    pub(crate) fn commit_options(&self) -> CommitOptions {
        CommitOptions {
            amend: self.amend_pending(),
            signoff: self.signoff_enabled,
            allow_empty: false,
            no_verify: self.skip_hooks_enabled,
            include_tracked_changes: false,
            strip_comments: false,
        }
    }

    /// Sets the pending amend state, ensuring that the original commit message
    /// is either saved, when `value` is `true` and there's no pending amend, or
    /// restored, when `value` is `false` and there's a pending amend.
    pub(crate) fn head_sha(&self, panel: &GitPanel, cx: &App) -> Option<SharedString> {
        let repository = panel.active_repository.as_ref()?.read(cx);
        Some(repository.head_commit.as_ref()?.sha.clone())
    }
}
