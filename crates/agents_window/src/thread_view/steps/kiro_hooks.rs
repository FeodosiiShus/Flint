use std::{collections::HashSet, ops::Range};

use gpui::SharedString;

use crate::thread::{NoticeKind, ThreadEntry};

use super::StepKind;

pub(crate) fn is_hook_notice(text: &str) -> bool {
    text.starts_with("Hook ")
}

pub(super) fn run_kind(
    entries: &[ThreadEntry],
    row: usize,
    entry: &ThreadEntry,
    waited_tools: &HashSet<SharedString>,
) -> Option<StepKind> {
    let kind = super::step_kind(entry, waited_tools)?;
    let ThreadEntry::Notice { text, .. } = entry else {
        return Some(kind);
    };
    if !is_hook_notice(text) {
        return Some(kind);
    }
    if joins_edit(entries, row, waited_tools, true) || joins_edit(entries, row, waited_tools, false)
    {
        Some(StepKind::Edit)
    } else {
        Some(kind)
    }
}

fn joins_edit(
    entries: &[ThreadEntry],
    row: usize,
    waited_tools: &HashSet<SharedString>,
    left: bool,
) -> bool {
    let mut index = row;
    loop {
        if left {
            let Some(next) = index.checked_sub(1) else {
                return false;
            };
            index = next;
        } else {
            index += 1;
            if index >= entries.len() {
                return false;
            }
        }
        let entry = &entries[index];
        if matches!(entry, ThreadEntry::Notice { text, .. } if is_hook_notice(text)) {
            continue;
        }
        return super::step_kind(entry, waited_tools) == Some(StepKind::Edit);
    }
}

pub(super) fn failed_hook_suffix(
    entries: &[ThreadEntry],
    rows: Range<usize>,
    separator: &str,
) -> String {
    let has_step = rows.clone().any(|row| {
        matches!(
            entries.get(row),
            Some(ThreadEntry::Tool(_) | ThreadEntry::Thought { .. })
        )
    });
    if !has_step {
        return String::new();
    }
    let mut suffix = String::new();
    for row in rows {
        if let Some(hook) = entries.get(row).and_then(failed_hook_name) {
            suffix.push_str(separator);
            suffix.push_str(hook);
        }
    }
    suffix
}

pub(super) fn failed_hook_count(
    entries: &[ThreadEntry],
    rows: Range<usize>,
    has_suffix: bool,
) -> usize {
    if has_suffix {
        return 0;
    }
    rows.filter_map(|row| entries.get(row))
        .filter(|entry| failed_hook_name(entry).is_some())
        .count()
}

fn failed_hook_name(entry: &ThreadEntry) -> Option<&str> {
    let ThreadEntry::Notice { text, kind } = entry else {
        return None;
    };
    let hook = text.strip_prefix("Hook ")?;
    let failed =
        *kind == NoticeKind::Error || hook.ends_with(": failed") || hook.ends_with(": blocked");
    failed.then_some(hook)
}
