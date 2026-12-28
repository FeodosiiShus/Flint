use gpui::SharedString;
use serde::{Deserialize, Serialize};

use super::{AgentThread, ThreadEntry};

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

    pub(crate) fn push_compacting_notice(&mut self) {
        self.entries.push(ThreadEntry::Notice {
            text: SharedString::new_static("Compacting the conversation…"),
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
