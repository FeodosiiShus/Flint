use agent_client_protocol_schema::v1 as schema;
use anyhow::Result;
use gpui::{Context, SharedString};
use serde::{Deserialize, Serialize};

use super::{
    AgentThread, Generated, Harness, RunningTurn, ThreadEntry, activity::Loading, omp, sessions,
};
use crate::acp;

pub(crate) const COMPACTING_NOTICE: &str = "Compacting the conversation…";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoticeKind {
    Info,
    Error,
    Compacting,
    LimitReached,
}

impl NoticeKind {
    pub fn is_error(self) -> bool {
        matches!(self, Self::Error)
    }
}

impl AgentThread {
    pub(crate) fn push_notice(&mut self, text: impl Into<SharedString>, is_error: bool) {
        self.entries.push(ThreadEntry::Notice {
            text: text.into(),
            kind: if is_error {
                NoticeKind::Error
            } else {
                NoticeKind::Info
            },
        });
    }

    pub(crate) fn push_agent_notice(&mut self, text: impl Into<SharedString>, is_error: bool) {
        let text = text.into();
        let kind = if is_error {
            NoticeKind::Error
        } else {
            NoticeKind::Info
        };
        if kind == NoticeKind::Error {
            self.entries.push(ThreadEntry::Notice { text, kind });
            return;
        }
        let replaying = self.loading.as_ref().is_some_and(|loading| {
            matches!(
                loading,
                Loading::Restored | Loading::Switch(_) | Loading::Reload(_)
            )
        });
        if replaying {
            self.entries.hold_notices();
            return;
        }
        if self.turn.is_some() {
            self.entries.open_notices();
        } else if self.entries.notices_are_held()
            || (!self.session_is_new && !self.entries.notices_were_opened())
        {
            self.entries.hold_notices();
            return;
        }
        let from = if self.turn.is_some() {
            self.entries
                .iter()
                .rposition(|entry| matches!(entry, ThreadEntry::User { .. }))
                .map_or(0, |last| last + 1)
        } else {
            0
        };
        let shown = self
            .entries
            .get(from..)
            .unwrap_or_default()
            .iter()
            .any(|entry| match entry {
                ThreadEntry::Notice { text: shown, .. } => *shown == text,
                ThreadEntry::User { .. }
                | ThreadEntry::Assistant { .. }
                | ThreadEntry::Thought { .. }
                | ThreadEntry::Tool(_)
                | ThreadEntry::TurnEnd(_)
                | ThreadEntry::Subagent(_) => false,
            });
        if shown {
            return;
        }
        // A status that an earlier turn already showed moves down to this one.
        let earlier = self.entries.iter().position(|entry| {
            matches!(entry, ThreadEntry::Notice { text: earlier, kind: NoticeKind::Info }
                if *earlier == text)
        });
        if let Some(index) = earlier {
            self.remove_entry(index);
        }
        self.entries.push(ThreadEntry::Notice { text, kind });
    }

    pub(crate) fn push_compacting_notice(&mut self) {
        self.entries.push(ThreadEntry::Notice {
            text: SharedString::new_static(COMPACTING_NOTICE),
            kind: NoticeKind::Compacting,
        });
    }

    pub(crate) fn push_failed_notice(&mut self, text: String, is_limit: bool) {
        self.entries.push(ThreadEntry::Notice {
            text: text.into(),
            kind: if is_limit {
                NoticeKind::LimitReached
            } else {
                NoticeKind::Error
            },
        });
    }

    pub(crate) fn end_compacting_notices(&mut self) {
        self.entries.update_each(|entry| match entry {
            ThreadEntry::Notice { kind, .. } if *kind == NoticeKind::Compacting => {
                *kind = NoticeKind::Info;
                true
            }
            _ => false,
        });
    }
}

impl AgentThread {
    /// What a finished turn leaves behind: its notice and stats, or why it
    /// failed. omp refused models are remembered here.
    pub(super) fn apply_turn_outcome(
        &mut self,
        response: Result<schema::PromptResponse>,
        turn: &mut RunningTurn,
        kiro_error_shown: bool,
        kiro_usage: Option<&schema::Usage>,
        generated: &Generated,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let mut failure = None;
        match response {
            Ok(response) => {
                // The provider answered this turn, so it includes the
                // session's model in the plan: take the mark off, in case the
                // plan changed since the provider refused it. A cancelled
                // turn does not count — one stopped before it was sent never
                // reached the provider at all.
                if self.harness == Harness::Omp
                    && response.stop_reason != schema::StopReason::Cancelled
                    && let Some(model) = self.chosen_model()
                {
                    omp::unavailable::clear_accepted(cx, &model);
                }
                let notice = match response.stop_reason {
                    schema::StopReason::MaxTokens => Some("The agent hit its token limit."),
                    schema::StopReason::MaxTurnRequests => {
                        Some("The agent hit its limit of requests for one turn.")
                    }
                    schema::StopReason::Refusal => Some("The agent refused to continue."),
                    schema::StopReason::Cancelled => Some("Stopped."),
                    _ => None,
                };
                if let Some(notice) = notice {
                    self.push_notice(notice, false);
                }
                if let Some(stats) =
                    self.turn_stats(&turn, response.usage.as_ref().or(kiro_usage), &generated)
                {
                    self.entries.push(ThreadEntry::TurnEnd(stats.clone()));
                    self.last_turn = Some(stats);
                }
            }
            Err(error) => {
                let limit = self.limit_reached(&error);
                let is_limit = limit.is_some();
                let message = limit.unwrap_or_else(|| format!("{error:#}"));
                // The provider refused the session's model: remember it, so
                // no picker offers it again until a turn on it goes through.
                // The model is the session's, whatever the message names, and
                // the reason shown keeps what the provider said, not the
                // transport wrapped around it. Look in what the provider
                // sent, not in `message`: a limit replaces it, and the
                // refusal behind it would be lost.
                let provider_text = error
                    .downcast_ref::<acp::RpcError>()
                    .map_or_else(|| format!("{error:#}"), |rpc| rpc.message.clone());
                if self.harness == Harness::Omp
                    && omp::unavailable::provider_says_model_is_not_included(&provider_text)
                    && let Some(model) = self.chosen_model()
                {
                    omp::unavailable::mark_rejected(cx, model, provider_text.into());
                }
                let waits_for_login =
                    sessions::is_auth_error(&message) && !self.features.auth_methods.is_empty();
                // The next message would most likely fail the same way. A turn
                // ended for the sake of a queued message still makes way for it.
                if !turn.is_stopping() && !waits_for_login {
                    self.queue.pause();
                }
                if waits_for_login {
                    self.opening_prompt = turn.message.take();
                    failure = Some(message);
                } else if turn.resent && acp::is_resource_not_found(&error) {
                    self.cut_off_at = self.last_user_entry();
                    failure = Some(message);
                } else if !kiro_error_shown {
                    // Kiro already showed why the turn failed; its prompt error
                    // only repeats it as "Internal error".
                    self.push_failed_notice(message, is_limit);
                }
            }
        }
        failure
    }
}
