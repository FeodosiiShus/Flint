//! What to offer at the cursor: the gates that keep suggestions out of code, and
//! the order of completions, next words and corrections.

use crate::{
    Predictor, Suggestion, SuggestionKind, apostrophes,
    ngram::{
        model::{Model, NONE, plain_suffix},
        next_words,
        query::{FINISHED_WORD_FACTOR, opposite_exclusive_word},
        text::{Slot, context_before},
        web::{LineLanguage, is_russian_only_letter, is_ukrainian_only_letter},
    },
    profanity, prose,
};

const MAX_SUGGESTIONS: usize = 5;
/// Confidence from which a next word is offered.
const NEXT_WORD_PROBABILITY: f32 = 0.2;
/// Once the best completion passes the show threshold, the others need this much
/// to be offered for cycling.
const ALTERNATIVE_CONFIDENCE: f64 = 0.03;
/// Shorter prefixes match too much of a dictionary.
const DICTIONARY_PREFIX: usize = 3;
/// What may stand between a misspelled word and the cursor.
const AFTER_CORRECTED: &str = " \t,.;:!?)\"";
const MAX_AFTER_CORRECTED: usize = 4;

pub fn suggest(predictor: &mut Predictor, before: &str, after: &str) -> Vec<Suggestion> {
    let normalized = apostrophes::normalize(before);
    if text_follows(after) || prose::utf16_len(before) > prose::MAX_BUFFER {
        return Vec::new();
    }
    let line = normalized.rsplit('\n').next().unwrap_or(&normalized);
    if prose::utf16_len(line) > prose::MAX_LINE
        || prose::is_command_line(line)
        || in_code(&normalized, line, after)
    {
        return Vec::new();
    }
    let word_end = line
        .char_indices()
        .rev()
        .find(|&(_, c)| prose::is_word_char(c))
        .map(|(at, c)| at + c.len_utf8());
    let Some(word_end) = word_end else {
        return Vec::new();
    };
    let word_start = line[..word_end]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| prose::is_word_char(c))
        .last()
        .map_or(word_end, |(at, _)| at);
    // A leading apostrophe is a quote, not part of the word.
    let word_start = word_end - line[word_start..word_end].trim_start_matches('\'').len();
    if word_start == word_end
        || !prose::may_precede_word(line, word_start)
        || !prose::is_prose_token(prose::token_around(line, word_start, word_end))
    {
        return Vec::new();
    }
    let mut suggestions = if word_end == line.len() {
        at_word_end(predictor, &normalized, line, word_start)
    } else {
        after_word(predictor, &normalized, line, word_start, word_end)
    };
    let apostrophe = apostrophes::typed_in(before);
    for suggestion in &mut suggestions {
        if suggestion.kind == SuggestionKind::Correction {
            // `replace` counted characters; bytes differ with `’`.
            let characters = suggestion.replace;
            suggestion.replace = before
                .chars()
                .rev()
                .take(characters)
                .map(char::len_utf8)
                .sum();
        }
        let insert = std::mem::take(&mut suggestion.insert);
        suggestion.insert = apostrophes::restore(insert, apostrophe);
    }
    suggestions.truncate(MAX_SUGGESTIONS);
    suggestions
}

/// Whether something follows the cursor on its line, which what is offered
/// would be drawn over.
fn text_follows(after: &str) -> bool {
    after
        .split('\n')
        .next()
        .is_some_and(|rest| !rest.trim().is_empty())
}

/// Whether the cursor is in a code span, a fenced block or a tag.
fn in_code(before: &str, line: &str, after: &str) -> bool {
    // A span still open at the cursor is not masked yet.
    if line.matches('`').count() % 2 == 1 {
        return true;
    }
    let probe = format!("{before}x{after}");
    prose::mask_non_prose(&probe).as_bytes().get(before.len()) == Some(&b' ')
}

fn completion(insert: String) -> Suggestion {
    Suggestion {
        replace: 0,
        insert,
        kind: SuggestionKind::Completion,
    }
}

/// The cursor stands right behind the word starting at `word_start` of `line`.
fn at_word_end(
    predictor: &mut Predictor,
    before: &str,
    line: &str,
    word_start: usize,
) -> Vec<Suggestion> {
    let word = &line[word_start..];
    let head = &before[..before.len() - word.len()];
    let ranked = predictor.query.complete(&predictor.model, head, word);
    let threshold = f64::from(predictor.model.params.show_threshold);
    let confident = ranked
        .first()
        .is_some_and(|best| best.confidence >= threshold);
    let mut suggestions: Vec<Suggestion> = if confident {
        ranked
            .into_iter()
            .filter(|found| found.confidence >= ALTERNATIVE_CONFIDENCE)
            .map(|found| completion(found.suffix))
            .collect()
    } else {
        Vec::new()
    };
    if let Some(next) = next_words(&predictor.model, before, " ") {
        suggestions.truncate(MAX_SUGGESTIONS - 1);
        suggestions.push(next);
    }
    let has_completion = suggestions
        .iter()
        .any(|suggestion| suggestion.kind == SuggestionKind::Completion);
    if !has_completion {
        suggestions.extend(dictionary_completions(predictor, line, word));
    }
    suggestions
}

/// Everything one dictionary candidate check needs.
struct DictCandidate<'a> {
    predictor: &'a Predictor,
    word: &'a str,
    typed: &'a str,
    length: usize,
    exact_score: Option<f64>,
    language: Option<LineLanguage>,
    candidate: &'a str,
}

/// One dictionary candidate as a completion, when it extends the word.
fn dict_candidate(query: &DictCandidate<'_>) -> Option<(Suggestion, bool)> {
    let predictor = query.predictor;
    let candidate = query.candidate;
    let lower = apostrophes::normalize(candidate).to_lowercase();
    if !extends_word(query, &lower) {
        return None;
    }
    let candidate_id = predictor.model.vocab.find(&lower);
    if !beats_exact(query, candidate_id) {
        return None;
    }
    let opposite = opposite_dictionary_word(&OppositeWord {
        model: &predictor.model,
        lower: &lower,
        candidate_id,
        language: query.language,
    });
    let rest: String = candidate.chars().skip(query.length).collect();
    Some((
        completion(plain_suffix(&rest, query.word, query.length)),
        opposite,
    ))
}

/// Whether `lower` extends the typed word and is not forgotten or profane.
fn extends_word(query: &DictCandidate<'_>, lower: &str) -> bool {
    let extends = lower.starts_with(query.typed)
        && lower.chars().count() > query.length
        && lower.chars().all(prose::is_word_char);
    let unwanted = query.predictor.model.forgotten.contains(lower) || profanity::is_profane(lower);
    extends && !unwanted
}

/// Whether a candidate beats the finished typed word's score, when there is one.
fn beats_exact(query: &DictCandidate<'_>, candidate_id: Option<u32>) -> bool {
    let Some(exact_score) = query.exact_score else {
        return true;
    };
    let Some(candidate_id) = candidate_id else {
        return false;
    };
    word_score(&query.predictor.model, candidate_id) > exact_score * FINISHED_WORD_FACTOR
}

/// Whether the typed word itself is an opposite-language word.
fn exact_is_opposite(query: &ExactWord<'_>) -> bool {
    match query.found_id {
        Some(id) => opposite_exclusive_word(&query.predictor.model, id, query.language),
        None => match query.language {
            Some(LineLanguage::Russian) => query.typed.chars().any(is_ukrainian_only_letter),
            Some(LineLanguage::Ukrainian) => query.typed.chars().any(is_russian_only_letter),
            None => false,
        },
    }
}

/// Everything an exact-word check needs.
struct ExactWord<'a> {
    predictor: &'a Predictor,
    found_id: Option<u32>,
    language: Option<LineLanguage>,
    typed: &'a str,
}

/// Whether the word is known or was returned by the dictionary itself.
fn knows_word(query: &ExactWord<'_>, candidates: &[String], word: &str) -> bool {
    query.predictor.model.knows(query.typed)
        || candidates.iter().any(|candidate| {
            apostrophes::normalize(candidate)
                .chars()
                .flat_map(char::to_lowercase)
                .eq(word.chars().flat_map(char::to_lowercase))
        })
}

/// Preferred (non-opposite when any exist) suggestions, capped.
fn preferred(found: Vec<(Suggestion, bool)>) -> Vec<Suggestion> {
    let has_preferred = found.iter().any(|(_, opposite)| !opposite);
    found
        .into_iter()
        .filter(|(_, opposite)| !opposite || !has_preferred)
        .map(|(suggestion, _)| suggestion)
        .take(MAX_SUGGESTIONS)
        .collect()
}

fn dictionary_completions(predictor: &Predictor, line: &str, word: &str) -> Vec<Suggestion> {
    let Some(spell) = &predictor.spell else {
        return Vec::new();
    };
    let length = word.chars().count();
    if length < DICTIONARY_PREFIX || predictor.query.finished() {
        return Vec::new();
    }
    let typed = word.to_lowercase();
    let language = predictor.query.language();
    let found_id = predictor.model.vocab.find(&typed);
    let exact_query = ExactWord {
        predictor,
        found_id,
        language,
        typed: &typed,
    };
    let exact_opposite = exact_is_opposite(&exact_query);
    let exact_score = found_id
        .filter(|&id| predictor.model.eligible(id) && !exact_opposite)
        .map(|id| word_score(&predictor.model, id));
    let candidates = spell.completions(line, word);
    if exact_score.is_none() && !exact_opposite && knows_word(&exact_query, &candidates, word) {
        return Vec::new();
    }
    let found: Vec<(Suggestion, bool)> = candidates
        .iter()
        .filter_map(|candidate| {
            dict_candidate(&DictCandidate {
                predictor,
                word,
                typed: &typed,
                length,
                exact_score,
                language,
                candidate,
            })
        })
        .collect();
    preferred(found)
}

fn word_score(model: &Model, id: u32) -> f64 {
    let count = model.counts.count.get(id as usize).copied().unwrap_or(0.0);
    f64::from(count) + model.params.mu1 * model.p0(id)
}

/// Everything an opposite-dictionary-word check needs.
struct OppositeWord<'a> {
    model: &'a Model,
    lower: &'a str,
    candidate_id: Option<u32>,
    language: Option<LineLanguage>,
}

fn opposite_dictionary_word(query: &OppositeWord<'_>) -> bool {
    let Some(language) = query.language else {
        return false;
    };
    let web_id = query
        .candidate_id
        .and_then(|id| query.model.counts.web_id.get(id as usize).copied())
        .unwrap_or(NONE);
    match language {
        LineLanguage::Russian => {
            query.lower.chars().any(is_ukrainian_only_letter)
                || (web_id != NONE && query.model.web.is_ukrainian_only(web_id as usize))
        }
        LineLanguage::Ukrainian => {
            query.lower.chars().any(is_russian_only_letter)
                || (web_id != NONE && query.model.web.is_russian_only(web_id as usize))
        }
    }
}

/// The words following the last word of `before`, written after `lead`.
fn next_words(model: &Model, before: &str, lead: &str) -> Option<Suggestion> {
    // A stand-in word behind the cursor makes its context the words before it.
    let probe = format!("{before}{lead}x");
    let (mut u, mut v) = (String::new(), String::new());
    let context = context_before(
        &probe,
        probe.len() - 1,
        crate::ngram::text::ContextWords {
            u: &mut u,
            v: &mut v,
        },
    );
    if context.v != Slot::Word {
        return None;
    }
    let previous = model.resolve(context.u, &u);
    let words = next_words::phrase(
        model,
        &next_words::PhraseStart {
            u: previous,
            v: model.vocab.find(&v)?,
            threshold: NEXT_WORD_PROBABILITY,
        },
    );
    (!words.is_empty()).then(|| Suggestion {
        replace: 0,
        insert: format!("{lead}{}", words.join(" ")),
        kind: SuggestionKind::NextWords,
    })
}

/// The cursor stands behind spaces or punctuation that follow a word. A
/// correction's `replace` is in characters here.
fn after_word(
    predictor: &Predictor,
    before: &str,
    line: &str,
    word_start: usize,
    word_end: usize,
) -> Vec<Suggestion> {
    let word = &line[word_start..word_end];
    let trailing = &line[word_end..];
    let mut suggestions = Vec::new();
    suggestions.extend(correction(predictor, &line[..word_end], word, trailing));
    let spaced = trailing.ends_with([' ', '\t']);
    if spaced || trailing.ends_with([',', ';', ')', '"']) {
        // The words follow what was typed, so only the separator is added.
        let lead = if spaced { "" } else { " " };
        let next = next_words(&predictor.model, before, lead);
        suggestions.extend(next);
    }
    suggestions
}

fn correction(predictor: &Predictor, line: &str, word: &str, trailing: &str) -> Option<Suggestion> {
    let spell = predictor.spell.as_ref()?;
    if trailing.chars().count() > MAX_AFTER_CORRECTED
        || !trailing.chars().all(|c| AFTER_CORRECTED.contains(c))
        || predictor.model.knows(&word.to_lowercase())
    {
        return None;
    }
    let corrected = spell.correction(line, word)?;
    let lower = corrected.to_lowercase();
    if corrected == word || predictor.model.forgotten.contains(&lower) {
        return None;
    }
    Some(Suggestion {
        replace: word.chars().count() + trailing.chars().count(),
        insert: format!("{corrected}{trailing}"),
        kind: SuggestionKind::Correction,
    })
}
