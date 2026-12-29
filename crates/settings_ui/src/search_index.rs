use fuzzy::StringMatchCandidate;

pub(super) fn query_terms(query: &str) -> Vec<String> {
    let raw_query = query.starts_with('#');
    query
        .split(move |character: char| {
            if raw_query {
                character.is_whitespace()
            } else {
                !character.is_alphanumeric()
            }
        })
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
        .chain(std::iter::once((text.len(), '\0')))
    {
        if character.is_alphanumeric() {
            if word_start.is_none() {
                word_start = Some(index);
            }
        } else if let Some(start) = word_start.take() {
            let word = &text[start..index];
            let matched = terms
                .iter()
                .filter_map(|term| prefix_bytes(word, term))
                .max()
                .unwrap_or(0);
            if matched > 0 {
                positions.extend(
                    word[..matched]
                        .char_indices()
                        .map(|(offset, _)| start + offset),
                );
            }
        }
    }
    positions
}

pub(super) fn split_into_words(parts: &[&str]) -> Vec<String> {
    parts
        .iter()
        .flat_map(|s| {
            s.split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .map(|w| w.to_lowercase())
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
