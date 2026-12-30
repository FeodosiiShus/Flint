//! The syntax colours of the code in a field's blocks. Only colours: the fields have no grammar
//! of their own, and their text stays as it is.

use std::ops::Range;

use editor::{Editor, HighlightKey, MultiBufferOffset};
use gpui::{Context, Task, WeakEntity};
use language::{HighlightId, Rope};
use theme::ActiveTheme as _;
use ui::prelude::*;
use util::ResultExt as _;
use workspace::AppState;

use super::fences;

/// Where the fields' keys for colours start, past those of the keywords.
const FIRST_KEY: usize = 1 << 20;

pub(super) struct Colors {
    painted: Vec<usize>,
    search: Task<()>,
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            painted: Vec::new(),
            search: Task::ready(()),
        }
    }
}

impl Colors {
    /// Colours the blocks of `editor` again, once their languages are loaded.
    pub(super) fn paint<T: 'static>(
        &mut self,
        text: String,
        editor: WeakEntity<Editor>,
        colors: fn(&mut T) -> &mut Colors,
        cx: &mut Context<T>,
    ) {
        let mut blocks = fences::blocks(&text);
        blocks.retain(|(language, _)| !language.is_empty());
        if blocks.is_empty() && self.painted.is_empty() {
            return;
        }
        let Some(registry) = AppState::try_global(cx).map(|state| state.languages.clone()) else {
            return;
        };
        self.search = cx.spawn(async move |this, cx| {
            let mut runs: Vec<(Range<usize>, HighlightId)> = Vec::new();
            for (language, code) in blocks {
                // An unknown word is not an error: its code stays plain.
                let Ok(language) = registry.language_for_name_or_extension(&language).await else {
                    continue;
                };
                let Some(block) = text.get(code.clone()).map(Rope::from) else {
                    continue;
                };
                let found = cx
                    .background_spawn(
                        async move { language.highlight_text(&block, 0..block.len()) },
                    )
                    .await;
                runs.extend(
                    found
                        .into_iter()
                        .map(|(range, id)| (range.start + code.start..range.end + code.start, id)),
                );
            }
            this.update(cx, |this, cx| {
                let painted = &mut colors(this).painted;
                editor
                    .update(cx, |editor, cx| apply(editor, &text, runs, painted, cx))
                    .log_err();
            })
            .log_err();
        });
    }
}

fn apply(
    editor: &mut Editor,
    text: &str,
    runs: Vec<(Range<usize>, HighlightId)>,
    painted: &mut Vec<usize>,
    cx: &mut Context<Editor>,
) {
    // A newer change has asked again.
    if editor.text(cx) != text {
        return;
    }
    for key in painted.drain(..) {
        editor.clear_highlights(HighlightKey::ConsoleAnsiHighlight(key), cx);
    }
    let snapshot = editor.buffer().read(cx).snapshot(cx);
    let syntax = cx.theme().syntax().clone();
    let mut by_key: Vec<(usize, HighlightId, Vec<Range<editor::Anchor>>)> = Vec::new();
    for (range, id) in runs {
        let range = snapshot.anchor_after(MultiBufferOffset(range.start))
            ..snapshot.anchor_before(MultiBufferOffset(range.end));
        let key = FIRST_KEY + usize::from(id);
        match by_key.iter_mut().find(|(other, _, _)| *other == key) {
            Some((_, _, ranges)) => ranges.push(range),
            None => by_key.push((key, id, vec![range])),
        }
    }
    for (key, id, ranges) in by_key {
        if let Some(style) = syntax.get(id) {
            editor.highlight_text(HighlightKey::ConsoleAnsiHighlight(key), ranges, *style, cx);
            painted.push(key);
        }
    }
    cx.notify();
}

/// The words of `editor` that have a colour of their language.
#[cfg(test)]
pub(super) fn colored(editor: &Editor, painted: &Colors, cx: &gpui::App) -> Vec<String> {
    let snapshot = editor.buffer().read(cx).snapshot(cx);
    let text = editor.buffer().read(cx).snapshot(cx).text();
    let mut ranges: Vec<Range<usize>> = painted
        .painted
        .iter()
        .filter_map(|key| editor.text_highlights(HighlightKey::ConsoleAnsiHighlight(*key), cx))
        .flat_map(|(_, ranges)| ranges)
        .map(|range| {
            let start: MultiBufferOffset = editor::ToOffset::to_offset(&range.start, &snapshot);
            let end: MultiBufferOffset = editor::ToOffset::to_offset(&range.end, &snapshot);
            start.0..end.0
        })
        .collect();
    ranges.sort_by_key(|range| range.start);
    ranges
        .into_iter()
        .filter_map(|range| text.get(range).map(str::to_string))
        .collect()
}
