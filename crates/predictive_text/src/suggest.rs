//! What to offer at the cursor: the gates that keep suggestions out of code, and
//! the order of completions, next words and corrections.

use crate::{
    Predictor, Suggestion, SuggestionKind, apostrophes,
    ngram::{
        model::{Model, plain_suffix},
        next_words,
        query::FINISHED_WORD_FACTOR,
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
    let Some((word_start, word_end)) = word_bounds(line) else {
        return Vec::new();
    };
    let mut suggestions = if word_end == line.len() {
        predictor.at_word_end(&normalized, line, word_start)
    } else {
        predictor.after_word(&normalized, line, word_start..word_end)
    };
    let apostrophe = apostrophes::typed_in(before);
    restore_apostrophes(&mut suggestions, before, apostrophe);
    suggestions.truncate(MAX_SUGGESTIONS);
    suggestions
}

/// Byte range of the word the cursor is on, if it is a completable word.
fn word_bounds(line: &str) -> Option<(usize, usize)> {
    let word_end = line
        .char_indices()
        .rev()
        .find(|&(_, c)| prose::is_word_char(c))
        .map(|(at, c)| at + c.len_utf8())?;
    let word_start = line
        .get(..word_end)
        .map(|s| {
            s.char_indices()
                .rev()
                .take_while(|&(_, c)| prose::is_word_char(c))
                .last()
                .map_or(word_end, |(at, _)| at)
        })
        .unwrap_or(word_end);
    // A leading apostrophe is a quote, not part of the word.
    let trimmed = line
        .get(word_start..word_end)
        .map(|s| s.trim_start_matches('\'').len())
        .unwrap_or(0);
    let word_start = word_end - trimmed;
    if word_start == word_end
        || !prose::may_precede_word(line, word_start)
        || !prose::is_prose_token(prose::token_around(line, word_start, word_end))
    {
        return None;
    }
    Some((word_start, word_end))
}

/// Whether something follows the cursor on its line, which what is offered
/// would be drawn over.
fn restore_apostrophes(suggestions: &mut [Suggestion], before: &str, apostrophe: char) {
    for suggestion in suggestions {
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
}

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

impl Predictor {
    /// The cursor stands right behind the word starting at `word_start` of `line`.
    fn at_word_end(&mut self, before: &str, line: &str, word_start: usize) -> Vec<Suggestion> {
        let word = line.get(word_start..).unwrap_or("");
        let head_len = before.len().saturating_sub(word.len());
        let head = before.get(..head_len).unwrap_or("");
        let ranked = self.query.complete(&self.model, head, word);
        let threshold = f64::from(self.model.params.show_threshold);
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
        if let Some(next) = next_words(&self.model, before, " ") {
            suggestions.truncate(MAX_SUGGESTIONS - 1);
            suggestions.push(next);
        }
        let has_completion = suggestions
            .iter()
            .any(|suggestion| suggestion.kind == SuggestionKind::Completion);
        if !has_completion {
            suggestions.extend(dictionary_completions(self, line, word));
        }
        suggestions
    }
}

struct OppositeInput<'a> {
    model: &'a Model,
    lower: &'a str,
    candidate_id: Option<u32>,
    language: Option<LineLanguage>,
}

struct SkipState {
    exact_score_none: bool,
    exact_opposite: bool,
    knows: bool,
    returned: bool,
}

struct DictionaryQuery<'a> {
    predictor: &'a Predictor,
    typed: &'a str,
    word: &'a str,
    length: usize,
    exact_score: Option<f64>,
    language: Option<LineLanguage>,
}

fn exact_score_allows(ctx: &DictionaryQuery<'_>, candidate_id: Option<u32>) -> bool {
    let Some(exact_score) = ctx.exact_score else {
        return true;
    };
    let Some(candidate_id) = candidate_id else {
        return false;
    };
    word_score(&ctx.predictor.model, candidate_id) > exact_score * FINISHED_WORD_FACTOR
}

fn candidate_opposite(input: OppositeInput<'_>) -> bool {
    let OppositeInput {
        model,
        lower,
        candidate_id,
        language,
    } = input;
    match language {
        Some(LineLanguage::Russian) => {
            lower.chars().any(is_ukrainian_only_letter)
                || candidate_id.is_some_and(|id| {
                    crate::ngram::query::opposite_exclusive_word(model, id, language)
                })
        }
        Some(LineLanguage::Ukrainian) => {
            lower.chars().any(is_russian_only_letter)
                || candidate_id.is_some_and(|id| {
                    crate::ngram::query::opposite_exclusive_word(model, id, language)
                })
        }
        None => false,
    }
}

fn process_candidate(ctx: &DictionaryQuery<'_>, candidate: &str) -> Option<(Suggestion, bool)> {
    let lower = apostrophes::normalize(candidate).to_lowercase();
    let extends = lower.starts_with(ctx.typed)
        && lower.chars().count() > ctx.length
        && lower.chars().all(prose::is_word_char);
    let unwanted = ctx.predictor.model.forgotten.contains(&lower) || profanity::is_profane(&lower);
    if !extends || unwanted {
        return None;
    }
    let candidate_id = ctx.predictor.model.vocab.find(&lower);
    if !exact_score_allows(ctx, candidate_id) {
        return None;
    }
    let opposite = candidate_opposite(OppositeInput {
        model: &ctx.predictor.model,
        lower: &lower,
        candidate_id,
        language: ctx.language,
    });
    let rest: String = candidate.chars().skip(ctx.length).collect();
    Some((
        completion(plain_suffix(&rest, ctx.word, ctx.length)),
        opposite,
    ))
}

impl Predictor {
    fn exact_opposite_and_score(
        &self,
        typed: &str,
        found_id: Option<u32>,
        language: Option<LineLanguage>,
    ) -> (bool, Option<f64>) {
        let exact_opposite = found_id.map_or_else(
            || match language {
                Some(LineLanguage::Russian) => typed.chars().any(is_ukrainian_only_letter),
                Some(LineLanguage::Ukrainian) => typed.chars().any(is_russian_only_letter),
                None => false,
            },
            |id| crate::ngram::query::opposite_exclusive_word(&self.model, id, language),
        );
        let exact_score = found_id
            .filter(|&id| self.model.eligible(id) && !exact_opposite)
            .map(|id| word_score(&self.model, id));
        (exact_opposite, exact_score)
    }
}

impl Predictor {
    fn word_returned(candidates: &[String], word: &str) -> bool {
        candidates.iter().any(|candidate| {
            apostrophes::normalize(candidate)
                .chars()
                .flat_map(char::to_lowercase)
                .eq(word.chars().flat_map(char::to_lowercase))
        })
    }

    fn should_skip_dictionary(state: SkipState) -> bool {
        state.exact_score_none && !state.exact_opposite && (state.knows || state.returned)
    }

    fn dictionary_candidates(&self, line: &str, word: &str) -> Vec<Suggestion> {
        let Some(spell) = &self.spell else {
            return Vec::new();
        };
        let length = word.chars().count();
        if length < DICTIONARY_PREFIX || self.query.finished() {
            return Vec::new();
        }
        let typed = word.to_lowercase();
        let language = self.query.language();
        let found_id = self.model.vocab.find(&typed);
        let (exact_opposite, exact_score) =
            self.exact_opposite_and_score(&typed, found_id, language);
        let candidates = spell.completions(line, word);
        let word_itself_returned = Self::word_returned(&candidates, word);
        if Self::should_skip_dictionary(SkipState {
            exact_score_none: exact_score.is_none(),
            exact_opposite,
            knows: self.model.knows(&typed),
            returned: word_itself_returned,
        }) {
            return Vec::new();
        }
        let ctx = DictionaryQuery {
            predictor: self,
            typed: &typed,
            word,
            length,
            exact_score,
            language,
        };
        let mut found: Vec<(Suggestion, bool)> = Vec::new();
        for candidate in &candidates {
            if let Some(item) = process_candidate(&ctx, candidate) {
                found.push(item);
            }
        }
        let has_preferred = found.iter().any(|(_, opposite)| !opposite);
        found
            .into_iter()
            .filter(|(_, opposite)| !opposite || !has_preferred)
            .map(|(suggestion, _)| suggestion)
            .take(MAX_SUGGESTIONS)
            .collect()
    }
}

fn dictionary_completions(predictor: &Predictor, line: &str, word: &str) -> Vec<Suggestion> {
    predictor.dictionary_candidates(line, word)
}

fn word_score(model: &Model, id: u32) -> f64 {
    let count = model.counts.count.get(id as usize).copied().unwrap_or(0.0);
    f64::from(count) + model.params.mu1 * model.p0(id)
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

impl Predictor {
    /// The cursor stands behind spaces or punctuation that follow a word. A
    /// correction's `replace` is in characters here.
    fn after_word(
        &self,
        before: &str,
        line: &str,
        range: std::ops::Range<usize>,
    ) -> Vec<Suggestion> {
        let word_start = range.start;
        let word_end = range.end;
        let word = line.get(word_start..word_end).unwrap_or("");
        let trailing = line.get(word_end..).unwrap_or("");
        let mut suggestions = Vec::new();
        let line_head = line.get(..word_end).unwrap_or("");
        suggestions.extend(correction(self, line_head, word, trailing));
        let spaced = trailing.ends_with([' ', '\t']);
        if spaced || trailing.ends_with([',', ';', ')', '"']) {
            // The words follow what was typed, so only the separator is added.
            let lead = if spaced { "" } else { " " };
            let next = next_words(&self.model, before, lead);
            suggestions.extend(next);
        }
        suggestions
    }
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
