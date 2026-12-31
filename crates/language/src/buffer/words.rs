use std::{collections::BTreeMap, ops::Range};

use text::Anchor;

use crate::LanguageScope;

use super::{BufferSnapshot, CharClassifier, LanguageAwareStyling, WordsQuery};

impl BufferSnapshot {
    pub fn words_in_range(&self, query: WordsQuery) -> BTreeMap<String, Range<Anchor>> {
        let query_str = query.fuzzy_contents;
        if query_str.is_some_and(|query| query.is_empty()) {
            return BTreeMap::default();
        }

        let classifier = CharClassifier::new(self.language.clone().map(|language| LanguageScope {
            language,
            override_id: None,
        }));

        let mut base_before: Option<char> = None;
        let mut query_ix = 0;
        let query_chars = query_str.map(|query| query.chars().collect::<Vec<_>>());
        let query_len = query_chars.as_ref().map_or(0, |query| query.len());

        let mut words = BTreeMap::default();
        let mut current_word_start_ix = None;
        let mut chunk_ix = query.range.start;
        for chunk in self.chunks(
            query.range,
            LanguageAwareStyling {
                tree_sitter: false,
                diagnostics: false,
            },
        ) {
            for (i, c) in chunk.text.char_indices() {
                let ix = chunk_ix + i;
                if classifier.kind_with_base(c, base_before) == super::CharKind::Word {
                    if current_word_start_ix.is_none() {
                        current_word_start_ix = Some(ix);
                    }

                    if let Some(query_chars) = &query_chars
                        && let Some(query_char) = query_chars.get(query_ix)
                        && c.to_lowercase().eq(query_char.to_lowercase())
                    {
                        query_ix += 1;
                    }
                    if !CharClassifier::is_combining_mark(c) {
                        base_before = Some(c);
                    }
                    continue;
                } else if let Some(word_start) = current_word_start_ix.take()
                    && query_ix == query_len
                {
                    let word_range = self.anchor_before(word_start)..self.anchor_after(ix);
                    let mut word_text = self.text_for_range(word_start..ix).peekable();
                    let first_char = word_text
                        .peek()
                        .and_then(|first_chunk| first_chunk.chars().next());
                    // Skip empty and "words" starting with digits as a heuristic to reduce useless completions
                    if !query.skip_digits
                        || first_char.is_none_or(|first_char| !first_char.is_digit(10))
                    {
                        words.insert(word_text.collect(), word_range);
                    }
                }
                if current_word_start_ix.is_none() {
                    // A non-word character ends the current word; the next
                    // mark run starts a new base-less run.
                    if !classifier.is_word(c) {
                        base_before = None;
                    }
                }
                query_ix = 0;
            }
            chunk_ix += chunk.text.len();
        }

        words
    }
}
