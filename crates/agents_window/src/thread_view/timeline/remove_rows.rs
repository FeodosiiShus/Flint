use gpui::Context;

use super::{EntryKey, Timeline};

impl Timeline {
    pub(super) fn remove_rows(&mut self, rows: std::ops::Range<usize>, cx: &mut Context<Self>) {
        self.hovered_prompt = None;
        // The keyboard stays on its message: only when the removed rows take its
        // own prompt away does it give that mark up, and prompts removed before
        // it move the mark down by that many places.
        if let Some(focused) = self.focused_prompt {
            // The thread has already taken the entries out, so its rows are the
            // ones after the removal. Ours are still the ones before it, and the
            // removed range speaks of those.
            let prompts = self
                .keys
                .iter()
                .enumerate()
                .filter_map(|(row, key)| matches!(key, Some(EntryKey::User { .. })).then_some(row))
                .collect::<Vec<_>>();
            self.focused_prompt = prompts.get(focused).copied().and_then(|chosen| {
                (!rows.contains(&chosen)).then(|| {
                    focused
                        - prompts
                            .iter()
                            .filter(|&&row| row < chosen && rows.contains(&row))
                            .count()
                })
            });
        }
        self.list.splice(rows.clone(), 0);
        self.keys.drain(rows.clone());
        self.messages.drain(rows.clone());
        self.report_texts.drain(rows.clone());
        self.parsed_texts
            .retain(|_, parsed| !rows.contains(&parsed.row));
        for parsed in self.parsed_texts.values_mut() {
            if parsed.row >= rows.end {
                parsed.row -= rows.len();
            }
        }
        self.rebuild_runs_from_row(rows.start, cx);
        self.forget_missing_entries(cx);
    }
}
