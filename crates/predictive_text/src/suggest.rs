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
    prose,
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
    let Some(line) = live_line(&normalized, before, after) else {
        return Vec::new();
    };
    let Some(span) = finished_span(line) else {
        return Vec::new();
    };
    let (word_start, word_end) = (span.start, span.end);
    if word_start == word_end
        || !prose::may_precede_word(line, word_start)
        || !prose::is_prose_token(prose::token_around(line, word_start, word_end))
    {
        return Vec::new();
    }
    let mut suggestions = if word_end == line.len() {
        at_word_end(predictor, &normalized, line, word_start)
    } else {
        after_word(
            predictor,
            &LineCtx {
                before: &normalized,
                line,
            },
            &FinishedWord {
                start: word_start,
                end: word_end,
            },
        )
    };
    polish(&mut suggestions, before);
    suggestions.truncate(MAX_SUGGESTIONS);
    suggestions
}

/// The last line of `normalized`, when suggesting there is offered at all.
fn live_line<'a>(normalized: &'a str, before: &str, after: &str) -> Option<&'a str> {
    if text_follows(after) || prose::utf16_len(before) > prose::MAX_BUFFER {
        return None;
    }
    let line = normalized.rsplit('\n').next().unwrap_or(normalized);
    if prose::utf16_len(line) > prose::MAX_LINE
        || prose::is_command_line(line)
        || in_code(normalized, line, after)
    {
        return None;
    }
    Some(line)
}

/// Span of the word at the end of `line`, if the line ends in one.
fn finished_span(line: &str) -> Option<FinishedWord> {
    let word_end = line
        .char_indices()
        .rev()
        .find(|&(_, c)| prose::is_word_char(c))
        .map(|(at, c)| at + c.len_utf8())?;
    let head = line.get(..word_end).unwrap_or(line);
    let start = head
        .char_indices()
        .rev()
        .take_while(|&(_, c)| prose::is_word_char(c))
        .last()
        .map_or(word_end, |(at, _)| at);
    // A leading apostrophe is a quote, not part of the word.
    let tail = head.get(start..word_end).unwrap_or("");
    let start = word_end - tail.trim_start_matches('\'').len();
    Some(FinishedWord {
        start,
        end: word_end,
    })
}

/// Corrections count characters; restore the typed apostrophes.
fn polish(suggestions: &mut [Suggestion], before: &str) {
    let apostrophe = apostrophes::typed_in(before);
    for suggestion in suggestions.iter_mut() {
        if suggestion.kind == SuggestionKind::Correction {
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

/// The dictionary offered the typed word itself, in any casing.
fn same_word(candidate: &str, word: &str) -> bool {
    apostrophes::normalize(candidate)
        .chars()
        .flat_map(char::to_lowercase)
        .eq(word.chars().flat_map(char::to_lowercase))
}

/// What is known about the typed word's dictionary entry.
struct ExactState {
    found_id: Option<u32>,
    language: Option<LineLanguage>,
}

fn letters_opposite(typed: &str, language: Option<LineLanguage>) -> bool {
    match language {
        Some(LineLanguage::Russian) => typed.chars().any(is_ukrainian_only_letter),
        Some(LineLanguage::Ukrainian) => typed.chars().any(is_russian_only_letter),
        None => false,
    }
}

/// The typed word is exclusively in the other language's alphabet.
fn exact_opposite(predictor: &Predictor, typed: &str, state: &ExactState) -> bool {
    state.found_id.map_or_else(
        || letters_opposite(typed, state.language),
        |id| opposite_exclusive_word(&predictor.model, id, state.language),
    )
}

/// Score of the exact word, when it may be offered.
fn exact_score(predictor: &Predictor, found_id: Option<u32>, opposite: bool) -> Option<f64> {
    found_id
        .filter(|&id| predictor.model.eligible(id) && !opposite)
        .map(|id| word_score(&predictor.model, id))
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
    let exact_state = ExactState { found_id, language };
    let exact_opposite = exact_opposite(predictor, &typed, &exact_state);
    let exact_score = exact_score(predictor, found_id, exact_opposite);
    let candidates = spell.completions(line, word);
    let word_itself_returned = candidates
        .iter()
        .any(|candidate| same_word(candidate, word));
    let known = KnownWord {
        exact_score,
        opposite: exact_opposite,
        itself_returned: word_itself_returned,
        typed: typed.clone(),
    };
    if known_word(predictor, &known) {
        return Vec::new();
    }
    let ctx = DictCtx {
        typed: &typed,
        word,
        exact_score,
        language,
        length,
    };
    dictionary_candidates(predictor, &candidates, &ctx)
}

/// What one dictionary candidate is checked against.
struct DictCtx<'a> {
    typed: &'a str,
    word: &'a str,
    exact_score: Option<f64>,
    language: Option<LineLanguage>,
    length: usize,
}

/// Whether the typed word needs no dictionary help.
struct KnownWord {
    exact_score: Option<f64>,
    opposite: bool,
    itself_returned: bool,
    typed: String,
}

fn known_word(predictor: &Predictor, word: &KnownWord) -> bool {
    word.exact_score.is_none()
        && !word.opposite
        && (predictor.model.knows(&word.typed) || word.itself_returned)
}

/// A candidate must beat the exact word by the finished-word factor.
fn clears_exact(
    predictor: &Predictor,
    candidate_id: Option<u32>,
    exact_score: Option<f64>,
) -> bool {
    let Some(exact_score) = exact_score else {
        return true;
    };
    let Some(candidate_id) = candidate_id else {
        return false;
    };
    word_score(&predictor.model, candidate_id) > exact_score * FINISHED_WORD_FACTOR
}

/// Shape of the typed word a candidate must extend.
struct WordShape<'a> {
    typed: &'a str,
    length: usize,
}

/// A candidate extends the typed word and is not forgotten or profane.
fn offerable_candidate(predictor: &Predictor, lower: &str, typed: &WordShape<'_>) -> bool {
    lower.starts_with(typed.typed)
        && lower.chars().count() > typed.length
        && lower.chars().all(prose::is_word_char)
        && !predictor.model.meta.forgotten.contains(lower)
        && !crate::profanity::is_profane(lower)
}

fn dictionary_candidates(
    predictor: &Predictor,
    candidates: &[String],
    ctx: &DictCtx<'_>,
) -> Vec<Suggestion> {
    let (typed, word, exact_score, language, length) = (
        ctx.typed,
        ctx.word,
        ctx.exact_score,
        ctx.language,
        ctx.length,
    );
    let mut found: Vec<(Suggestion, bool)> = Vec::new();
    for candidate in candidates {
        let candidate = candidate.as_str();
        let lower = apostrophes::normalize(&candidate).to_lowercase();
        if !offerable_candidate(predictor, &lower, &WordShape { typed, length }) {
            continue;
        }
        let candidate_id = predictor.model.vocab.find(&lower);
        if !clears_exact(predictor, candidate_id, exact_score) {
            continue;
        }
        let opposite = opposite_dictionary_word(&predictor.model, &lower, candidate_id, language);
        let rest: String = candidate.chars().skip(length).collect();
        found.push((completion(plain_suffix(&rest, word, length)), opposite));
    }
    let has_preferred = found.iter().any(|(_, opposite)| !opposite);
    found
        .into_iter()
        .filter(|(_, opposite)| !opposite || !has_preferred)
        .map(|(suggestion, _)| suggestion)
        .take(MAX_SUGGESTIONS)
        .collect()
}

fn word_score(model: &Model, id: u32) -> f64 {
    f64::from(model.count[id as usize]) + model.params.mu1 * model.p0(id)
}

fn opposite_dictionary_word(
    model: &Model,
    lower: &str,
    candidate_id: Option<u32>,
    language: Option<LineLanguage>,
) -> bool {
    let Some(language) = language else {
        return false;
    };
    match language {
        LineLanguage::Russian => {
            lower.chars().any(is_ukrainian_only_letter)
                || candidate_id.is_some_and(|id| {
                    let web_id = model.web_id[id as usize];
                    web_id != NONE && model.web.is_ukrainian_only(web_id as usize)
                })
        }
        LineLanguage::Ukrainian => {
            lower.chars().any(is_russian_only_letter)
                || candidate_id.is_some_and(|id| {
                    let web_id = model.web_id[id as usize];
                    web_id != NONE && model.web.is_russian_only(web_id as usize)
                })
        }
    }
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
        &next_words::PhraseStart {
            u: previous,
            v: model.vocab.find(&v)?,
        },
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
/// The full text and its last line.
struct LineCtx<'a> {
    before: &'a str,
    line: &'a str,
}

/// The word just finished, by its span in `line`.
struct FinishedWord {
    start: usize,
    end: usize,
}

fn after_word(predictor: &Predictor, ctx: &LineCtx<'_>, span: &FinishedWord) -> Vec<Suggestion> {
    let (before, line) = (ctx.before, ctx.line);
    let word = line.get(span.start..span.end).unwrap_or("");
    let trailing = line.get(span.end..).unwrap_or("");
    let mut suggestions = Vec::new();
    suggestions.extend(correction(
        predictor,
        &CorrectionWord {
            line: line.get(..span.end).unwrap_or(""),
            word,
            trailing,
        },
    ));
    let spaced = trailing.ends_with([' ', '\t']);
    if spaced || trailing.ends_with([',', ';', ')', '"']) {
        // The words follow what was typed, so only the separator is added.
        let lead = if spaced { "" } else { " " };
        let next = next_words(&predictor.model, before, lead);
        suggestions.extend(next);
    }
    suggestions
}

/// The word being corrected, with what follows it.
struct CorrectionWord<'a> {
    line: &'a str,
    word: &'a str,
    trailing: &'a str,
}

fn correction(predictor: &Predictor, target: &CorrectionWord<'_>) -> Option<Suggestion> {
    let (line, word, trailing) = (target.line, target.word, target.trailing);
    let spell = predictor.spell.as_ref()?;
    if trailing.chars().count() > MAX_AFTER_CORRECTED
        || !trailing.chars().all(|c| AFTER_CORRECTED.contains(c))
        || predictor.model.knows(&word.to_lowercase())
    {
        return None;
    }
    let corrected = spell.correction(line, word)?;
    let lower = corrected.to_lowercase();
    if corrected == word || predictor.model.meta.forgotten.contains(&lower) {
        return None;
    }
    Some(Suggestion {
        replace: word.chars().count() + trailing.chars().count(),
        insert: format!("{corrected}{trailing}"),
        kind: SuggestionKind::Correction,
    })
}
