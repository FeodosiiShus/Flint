use std::ops::Range;

use gpui::Context;

use super::{EntryKey, Timeline};

pub(super) fn remove_rows(timeline: &mut Timeline, rows: Range<usize>, cx: &mut Context<Timeline>) {
    timeline.hovered_prompt = None;
    // The keyboard stays on its message: only when the removed rows take its
    // own prompt away does it give that mark up, and prompts removed before
    // it move the mark down by that many places.
    if let Some(focused) = timeline.focused_prompt {
        // The thread has already taken the entries out, so its rows are the
        // ones after the removal. Ours are still the ones before it, and the
        // removed range speaks of those.
        let prompts = timeline
            .keys
            .iter()
            .enumerate()
            .filter_map(|(row, key)| matches!(key, Some(EntryKey::User { .. })).then_some(row))
            .collect::<Vec<_>>();
        timeline.focused_prompt = prompts.get(focused).copied().and_then(|chosen| {
            (!rows.contains(&chosen)).then(|| {
                focused
                    - prompts
                        .iter()
                        .filter(|&&row| row < chosen && rows.contains(&row))
                        .count()
            })
        });
    }
    timeline.list.splice(rows.clone(), 0);
    timeline.keys.drain(rows.clone());
    timeline.messages.drain(rows.clone());
    timeline.report_texts.drain(rows.clone());
    timeline
        .parsed_texts
        .retain(|_, parsed| !rows.contains(&parsed.row));
    for parsed in timeline.parsed_texts.values_mut() {
        if parsed.row >= rows.end {
            parsed.row -= rows.len();
        }
    }
    timeline.rebuild_runs_from_row(rows.start, cx);
    timeline.forget_missing_entries(cx);
}
