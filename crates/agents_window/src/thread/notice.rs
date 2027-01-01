use gpui::SharedString;
use serde::{Deserialize, Serialize};

use super::{AgentThread, ThreadEntry, activity::Loading};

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
        self.note_replay_work();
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
        self.note_replay_work();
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
        self.note_replay_work();
        self.entries.push(ThreadEntry::Notice {
            text: SharedString::new_static(COMPACTING_NOTICE),
            kind: NoticeKind::Compacting,
        });
    }

    pub(crate) fn push_failed_notice(&mut self, text: String, is_limit: bool) {
        self.note_replay_work();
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
