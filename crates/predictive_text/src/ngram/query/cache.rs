//! The prompt-local cache: words typed earlier in this prompt.

use super::{CacheHit, Candidate, CandidateRequest, Ctx, QueryState};
use crate::ngram::{
    model::{Model, NONE},
    text::{Slot, context_before},
};

/// Whether `c` is a word character in the cache window.
fn is_word_code(c: char) -> bool {
    c == '\'' || crate::prose::is_letter(c)
}

/// Whether the word at `idx` starts a word (not glued to one before it).
fn at_word_start(window: &str, idx: usize) -> bool {
    window
        .get(..idx)
        .and_then(|head| head.chars().next_back())
        .is_none_or(|c| !is_word_code(c))
}

/// End of the word starting at `idx + key_len`, and the character after it.
fn word_end(window: &str, start: usize) -> (usize, char) {
    let Some(rest) = window.get(start..) else {
        return (window.len(), ' ');
    };
    rest.char_indices()
        .find(|&(_, c)| !is_word_code(c))
        .map_or((window.len(), ' '), |(at, c)| (start + at, c))
}

/// `end` trimmed of trailing apostrophes, not into the key.
fn trimmed_end(window: &str, end: usize, min: usize) -> usize {
    let mut end = end;
    while end > min && window.as_bytes().get(end - 1) == Some(&b'\'') {
        end -= 1;
    }
    end
}

/// Decay and context boost of the cache.
struct CacheWeight {
    decay: f64,
    boost: f64,
}

impl QueryState {
    /// Prompt-local cache: words in the window that extend `key` (or equal
    /// it), weighted `exp(−distance / D)`, ×(1 + boost) after the same
    /// previous word as the query. Returns the total weight.
    pub(super) fn scan_cache(&mut self, model: &Model, ctx: &Ctx<'_>, key: &str) -> f64 {
        let window = std::mem::take(&mut self.memo.window);
        let mass = self.scan_window(
            model,
            CacheScan {
                ctx,
                window: &window,
                key,
            },
        );
        self.memo.window = window;
        mass
    }

    fn scan_window(&mut self, model: &Model, scan: CacheScan<'_, '_>) -> f64 {
        let CacheScan { ctx, window, key } = scan;
        let mut mass = 0.0f64;
        let mut limit = window.len();
        while let Some(idx) = window.get(..limit).and_then(|head| head.rfind(key)) {
            if at_word_start(window, idx) {
                mass += self.cache_occurrence(
                    model,
                    CacheOccurrence {
                        ctx,
                        window,
                        idx,
                        key,
                    },
                );
            }
            if idx == 0 {
                break;
            }
            limit = window.floor_char_boundary(idx + key.len() - 1);
        }
        mass
    }

    fn cache_occurrence(&mut self, model: &Model, occurrence: CacheOccurrence<'_, '_>) -> f64 {
        let CacheOccurrence {
            ctx,
            window,
            idx,
            key,
        } = occurrence;
        let (end, next) = word_end(window, idx + key.len());
        let identifier = next == '_' || next.is_ascii_digit();
        let end = trimmed_end(window, end, idx + key.len());
        if identifier {
            return 0.0;
        }
        let weight = self.occurrence_weight(
            window,
            idx,
            CacheWeight {
                decay: model.params.cache_decay,
                boost: model.params.cache_context_boost,
            },
        );
        let Some(word) = window.get(idx..end) else {
            return weight;
        };
        if word.len() >= key.len() {
            self.add_cache_word(
                model,
                CacheHit {
                    window,
                    word,
                    span: (idx, end),
                    weight,
                    extends: word.len() > key.len(),
                    ctx,
                },
            );
        }
        weight
    }

    fn occurrence_weight(&mut self, window: &str, idx: usize, params: CacheWeight) -> f64 {
        let mut weight = (-((window.len() - idx) as f64) / params.decay).exp();
        if params.boost > 0.0 && self.memo.context.v != Slot::None {
            let seen = context_before(
                window,
                idx,
                crate::ngram::text::ContextWords {
                    u: &mut self.scratch.cu,
                    v: &mut self.scratch.cv,
                },
            );
            let same = seen.v == self.memo.context.v
                && (seen.v != Slot::Word || self.scratch.cv == self.memo.v);
            if same {
                weight *= 1.0 + params.boost;
            }
        }
        weight
    }

    /// Add one cache occurrence of `hit` (a known word, or a local one).
    fn add_cache_word(&mut self, model: &Model, hit: CacheHit<'_, '_>) {
        let CacheHit {
            window,
            word,
            span,
            weight,
            extends,
            ctx,
        } = hit;
        if let Some(id) = model.vocab.find(word) {
            let at = self.scratch.candidate(
                model,
                CandidateRequest {
                    ctx,
                    id,
                    c2: None,
                    pw: None,
                },
            );
            if let Some(cand) = at.and_then(|at| self.scratch.cands.get_mut(at)) {
                cand.cache += weight;
            }
            return;
        }
        if !extends {
            return;
        }
        if let Some(cand) = self.scratch.cands.iter_mut().find(|c| {
            c.id == NONE
                && window
                    .get(
                        usize::try_from(c.span.0).unwrap_or(usize::MAX)
                            ..usize::try_from(c.span.1).unwrap_or(usize::MAX),
                    )
                    .is_some_and(|span| span == word)
        }) {
            cand.cache += weight;
        } else {
            let span = (span.0 as u32, span.1 as u32);
            self.scratch.cands.push(Candidate {
                id: NONE,
                span,
                cache: weight,
                ..Candidate::default()
            });
        }
    }
}

/// What a cache-window scan needs.
struct CacheScan<'c, 'w> {
    ctx: &'c Ctx<'c>,
    window: &'w str,
    key: &'w str,
}

/// One occurrence of the key in the cache window.
struct CacheOccurrence<'c, 'w> {
    ctx: &'c Ctx<'c>,
    window: &'w str,
    idx: usize,
    key: &'w str,
}
