use std::ops::Range;

use crate::thread::{NoticeKind, ThreadEntry};

pub(crate) fn is_hook_notice(text: &str) -> bool {
    text.starts_with("Hook ")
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
