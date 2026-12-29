use serde_json::Value;

use super::text;
use crate::thread::{AgentThread, NoticeKind, ThreadEntry};

impl AgentThread {
    pub(super) fn apply_kiro_hook_update(&mut self, info: &Value) {
        let Some(hook) = info.get("hook") else {
            return;
        };
        let Some(name) = text(hook, "name") else {
            return;
        };
        let status = text(hook, "status").unwrap_or_else(|| "ran".into());
        let notice_text = format!("Hook {name}: {status}");
        let kind = if status == "failed" {
            NoticeKind::Error
        } else {
            NoticeKind::Info
        };
        let turn_start = self
            .entries
            .iter()
            .rposition(|entry| matches!(entry, ThreadEntry::User { .. }))
            .map_or(0, |index| index + 1);
        let running = self
            .entries
            .iter()
            .enumerate()
            .skip(turn_start)
            .rev()
            .find_map(|(index, entry)| {
                let ThreadEntry::Notice { text, .. } = entry else {
                    return None;
                };
                (hook_status(text, name.as_ref()) == Some("running")).then_some(index)
            });
        if let Some(index) = running
            && let Some(ThreadEntry::Notice {
                text,
                kind: entry_kind,
            }) = self.entries.entry_mut(index)
        {
            *text = notice_text.into();
            *entry_kind = kind;
        } else {
            self.entries.push(ThreadEntry::Notice {
                text: notice_text.into(),
                kind,
            });
        }
    }
}

fn hook_status<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.strip_prefix("Hook ")?
        .strip_prefix(name)?
        .strip_prefix(": ")
}
