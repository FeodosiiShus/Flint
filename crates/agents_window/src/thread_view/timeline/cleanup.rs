//! Forgetting the state of rows that are gone.

use std::collections::HashSet;

use gpui::App;

use super::{EntryKey, Timeline};

impl Timeline {
    pub(super) fn forget_missing_entries(&mut self, _cx: &App) {
        let keys = self.keys.iter().flatten().collect::<HashSet<_>>();
        let run_keys = self
            .runs
            .iter()
            .filter_map(|run| self.run_key(run))
            .collect::<HashSet<_>>();
        let is_present = |key: &EntryKey| match key {
            EntryKey::Subagent { tool, .. } => keys.contains(&EntryKey::Tool(tool.clone())),
            EntryKey::Steps(_) => run_keys.contains(key),
            EntryKey::Tool(_)
            | EntryKey::Thought { .. }
            | EntryKey::ChildSession(_)
            | EntryKey::User { .. }
            | EntryKey::Notice { .. } => keys.contains(key),
            // A card row is present while its prompt is still shown.
            EntryKey::TurnFile {
                prompt, ordinal, ..
            } => keys.contains(&EntryKey::User {
                text: prompt.clone(),
                ordinal: *ordinal,
            }),
        };
        self.disclosed.retain(|key, _| is_present(key));
        self.thoughts.retain(|key, _| is_present(key));
        self.card_texts.retain(|(card, _), _| is_present(card));
        self.tool_texts
            .retain(|tool| is_present(&EntryKey::Tool(tool.clone())));
        self.tools
            .retain(|tool| is_present(&EntryKey::Tool(tool.clone())));
        self.turn_file_focus
            .borrow_mut()
            .retain(|key, _| is_present(key));
        self.turn_file_diffs
            .borrow_mut()
            .retain(|key, _| is_present(key));
    }
}
