use super::{AgentThread, ThreadEntry};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    pub(crate) fn push_compacting_notice(&mut self) {
        self.entries.push(ThreadEntry::Notice {
            text: "Compacting the conversation…".into(),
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
}
