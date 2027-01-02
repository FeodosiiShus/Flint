use fuzzy::StringMatchCandidate;

const LANGUAGE_SETTINGS_PREFIX: &str = "languages.$(language).";

fn is_word_separator(character: char) -> bool {
    character.is_whitespace() || matches!(character, '/' | '_' | '.' | '-')
}

fn is_edge_punctuation(character: char) -> bool {
    !character.is_alphanumeric() && !matches!(character, '+' | '#')
}

fn trim_word_edges(word: &str) -> &str {
    word.trim_start_matches(is_edge_punctuation)
        .trim_end_matches(is_edge_punctuation)
}

pub(super) fn searchable_json_path(json_path: &str) -> &str {
    json_path
        .strip_prefix(LANGUAGE_SETTINGS_PREFIX)
        .unwrap_or(json_path)
}

pub(super) fn query_terms(query: &str) -> Vec<String> {
    if query.starts_with('#') {
        return query
            .split_whitespace()
            .map(|term| term.to_lowercase())
            .filter(|term| !term.is_empty())
            .collect();
    }
    query
        .split(is_word_separator)
        .map(trim_word_edges)
        .filter(|term| !term.is_empty())
        .map(|term| term.to_lowercase())
        .collect()
}

fn prefix_bytes(word: &str, term: &str) -> Option<usize> {
    let mut word_chars = word.char_indices();
    for term_char in term.chars() {
        let (_, word_char) = word_chars.next()?;
        if !word_char.to_lowercase().eq(term_char.to_lowercase()) {
            return None;
        }
    }
    Some(word_chars.next().map_or(word.len(), |(index, _)| index))
}

pub(super) fn search_match_positions(text: &str, terms: &[String]) -> Vec<usize> {
    if terms.is_empty() {
        return Vec::new();
    }
    let mut positions = Vec::new();
    let mut word_start = None;
    for (index, character) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        if is_word_separator(character) {
            let Some(start) = word_start.take() else {
                continue;
            };
            let Some(raw_word) = text.get(start..index) else {
                continue;
            };
            let word_without_prefix = raw_word.trim_start_matches(is_edge_punctuation);
            let word_offset = start + raw_word.len() - word_without_prefix.len();
            let word = word_without_prefix.trim_end_matches(is_edge_punctuation);
            let matched = terms
                .iter()
                .filter_map(|term| prefix_bytes(word, term))
                .max()
                .unwrap_or(0);
            if matched > 0 {
                positions.extend(
                    word.char_indices()
                        .take_while(|(offset, _)| *offset < matched)
                        .map(|(offset, _)| word_offset + offset),
                );
            }
        } else if word_start.is_none() {
            word_start = Some(index);
        }
    }
    positions
}

pub(super) fn split_into_words(parts: &[&str]) -> Vec<String> {
    parts
        .iter()
        .flat_map(|part| {
            part.split(is_word_separator)
                .map(trim_word_edges)
                .filter(|word| !word.is_empty())
                .map(|word| word.to_lowercase())
        })
        .collect()
}

pub(super) struct SearchDocument {
    id: usize,
    words: Vec<String>,
}

impl SearchDocument {
    pub(super) fn new(id: usize, words: Vec<String>) -> Self {
        Self { id, words }
    }

    pub(super) fn id(&self) -> usize {
        self.id
    }

    pub(super) fn matches(&self, query_words: &[String]) -> bool {
        query_words.iter().all(|query_word| {
            self.words
                .iter()
                .any(|word| word.starts_with(query_word.as_str()))
        })
    }
}

pub(super) struct SearchIndex {
    pub(super) documents: Vec<SearchDocument>,
    pub(super) fuzzy_match_candidates: Vec<StringMatchCandidate>,
    pub(super) key_lut: Vec<SearchKeyLUTEntry>,
}

pub(super) struct SearchKeyLUTEntry {
    pub(super) page_index: usize,
    pub(super) header_index: usize,
    pub(super) item_index: usize,
    pub(super) json_path: Option<&'static str>,
}
