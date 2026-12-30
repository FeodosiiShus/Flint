//! What to offer at the cursor: the gates that keep suggestions out of code, and
//! the order of completions, next words and corrections.

use crate::{
    Predictor, Suggestion, SuggestionKind, apostrophes,
    ngram::{
        model::{Model, plain_suffix},
        next_words,
        text::{Slot, context_before},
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
    if inside_word(after) || prose::utf16_len(before) > prose::MAX_BUFFER {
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

fn inside_word(after: &str) -> bool {
    let mut chars = after.chars();
    match chars.next() {
        Some('\'' | '\u{2019}' | '\u{02BC}') => chars.next().is_some_and(prose::is_letter),
        Some(c) => prose::is_letter(c) || c.is_ascii_digit() || c == '_',
        None => false,
    }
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

fn dictionary_completions(predictor: &Predictor, line: &str, word: &str) -> Vec<Suggestion> {
    let Some(spell) = &predictor.spell else {
        return Vec::new();
    };
    let length = word.chars().count();
    if length < DICTIONARY_PREFIX {
        return Vec::new();
    }
    let typed = word.to_lowercase();
    spell
        .completions(line, word)
        .into_iter()
        .filter_map(|candidate| {
            let lower = apostrophes::normalize(&candidate).to_lowercase();
            let extends = lower.starts_with(&typed)
                && lower.chars().count() > length
                && lower.chars().all(prose::is_word_char);
            let unwanted =
                predictor.model.forgotten.contains(&lower) || profanity::is_profane(&lower);
            if !extends || unwanted {
                return None;
            }
            let rest: String = candidate.chars().skip(length).collect();
            Some(completion(plain_suffix(&rest, word, length)))
        })
        .take(MAX_SUGGESTIONS)
        .collect()
}

/// The words following the last word of `before`, written after `lead`.
fn next_words(model: &Model, before: &str, lead: &str) -> Option<Suggestion> {
    // A stand-in word behind the cursor makes its context the words before it.
    let probe = format!("{before}{lead}x");
    let (mut u, mut v) = (String::new(), String::new());
    let context = context_before(&probe, probe.len() - 1, &mut u, &mut v);
    if context.v != Slot::Word {
        return None;
    }
    let previous = model.resolve(context.u, &u);
    let words = next_words::phrase(
        model,
        previous,
        model.vocab.find(&v)?,
        NEXT_WORD_PROBABILITY,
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
