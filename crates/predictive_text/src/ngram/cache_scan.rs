//! Prompt-local cache scan: words in the window that extend the key,
//! weighted by distance. Split out of `query.rs`, which the length limit
//! would otherwise overflow. Free functions over the query state, so
//! `QueryState` itself stays under the method limit.

use super::{
    model::{Model, NONE},
    query::{Candidate, CandidateQuery, Ctx, QueryState},
    text::{ContextWords, Slot, context_before},
};
use crate::prose::is_letter;

/// One cache-window hit: where in the window the key was found.
pub(super) struct CacheHit<'a> {
    pub(super) window: &'a str,
    pub(super) key: &'a str,
    pub(super) at: usize,
    pub(super) end_len: usize,
}

/// One recorded cache hit: the word in the window and its span.
struct CacheRecord<'a> {
    window: &'a str,
    word: &'a str,
    span: (usize, usize),
    key_len: usize,
    weight: f64,
}

/// Everything a cache-hit handling needs besides the query state.
pub(super) struct CacheWork<'a> {
    pub(super) model: &'a Model,
    pub(super) ctx: &'a Ctx<'a>,
    pub(super) hit: &'a CacheHit<'a>,
}

/// Everything a cache-record needs besides the query state.
struct RecordWork<'a> {
    model: &'a Model,
    ctx: &'a Ctx<'a>,
    record: &'a CacheRecord<'a>,
}

/// Everything a cache scan needs besides the query state.
pub(super) struct ScanWork<'a> {
    pub(super) model: &'a Model,
    pub(super) ctx: &'a Ctx<'a>,
    pub(super) key: &'a str,
}

fn is_word_code(c: char) -> bool {
    c == '\'' || is_letter(c)
}

/// Weight of one cache-window hit at `hit.at`, recording its candidate.
pub(super) fn cache_hit(state: &mut QueryState, work: &CacheWork<'_>) -> f64 {
    let model = work.model;
    let ctx = work.ctx;
    let hit = work.hit;
    let mut hit_mass = 0.0f64;
    let window = hit.window;
    let idx = hit.at;
    let key = hit.key;
    let n = hit.end_len;
    let rest = window.get(idx + key.len()..).unwrap_or("");
    let (mut end, next) = rest
        .char_indices()
        .find(|&(_, c)| !is_word_code(c))
        .map_or((n, ' '), |(at, c)| (idx + key.len() + at, c));
    // Skip identifiers (`foo_bar`, `v2`).
    let identifier = next == '_' || next.is_ascii_digit();
    while end > idx + key.len() && window.as_bytes().get(end - 1).copied() == Some(b'\'') {
        end -= 1;
    }
    if !identifier {
        let weight = hit_weight(state, model, hit);
        hit_mass += weight;
        let Some(word) = window.get(idx..end) else {
            return hit_mass;
        };
        if word.len() >= key.len() {
            cache_record(
                state,
                &RecordWork {
                    model,
                    ctx,
                    record: &CacheRecord {
                        window,
                        word,
                        span: (idx, end),
                        key_len: key.len(),
                        weight,
                    },
                },
            );
        }
    }
    hit_mass
}

/// Decay weight of a hit, boosted when the previous word matches.
fn hit_weight(state: &mut QueryState, model: &Model, hit: &CacheHit<'_>) -> f64 {
    let p = &model.params;
    let idx = hit.at;
    let n = hit.end_len;
    let mut weight = (-((n - idx) as f64) / p.cache_decay).exp();
    if p.cache_context_boost > 0.0 && state.memo.context.v != Slot::None {
        let seen = context_before(
            hit.window,
            idx,
            ContextWords {
                u: &mut state.scratch.cu,
                v: &mut state.scratch.cv,
            },
        );
        let same = seen.v == state.memo.context.v
            && (seen.v != Slot::Word || state.scratch.cv == state.memo.v);
        if same {
            weight *= 1.0 + p.cache_context_boost;
        }
    }
    weight
}

/// Record one cache hit's candidate (known word, seen span, or new span).
fn cache_record(state: &mut QueryState, work: &RecordWork<'_>) {
    let model = work.model;
    let ctx = work.ctx;
    let record = work.record;
    let CacheRecord {
        window,
        word,
        span,
        key_len,
        weight,
    } = *record;
    if let Some(id) = model.vocab.find(word) {
        let at = state.candidate(&CandidateQuery {
            model,
            ctx,
            id,
            c2: None,
            pw: None,
        });
        if let Some(cand) = state.scratch.cands.get_mut(at) {
            cand.cache += weight;
        }
    } else if word.len() > key_len
        && let Some(cand) = state.scratch.cands.iter_mut().find(|c| {
            window.get(c.span.0 as usize..c.span.1 as usize) == Some(word) && c.id == NONE
        })
    {
        cand.cache += weight;
    } else if word.len() > key_len {
        state.scratch.cands.push(Candidate {
            id: NONE,
            span: (span.0 as u32, span.1 as u32),
            cache: weight,
            ..Candidate::default()
        });
    }
}

pub(super) fn scan_cache(state: &mut QueryState, work: &ScanWork<'_>) -> f64 {
    let model = work.model;
    let ctx = work.ctx;
    let key = work.key;
    let window = std::mem::take(&mut state.memo.window);
    let n = window.len();
    let mut mass = 0.0f64;
    let mut limit = n;
    while let Some(idx) = window.get(..limit).unwrap_or("").rfind(key) {
        let boundary = window
            .get(..idx)
            .unwrap_or("")
            .chars()
            .next_back()
            .is_none_or(|c| !is_word_code(c));
        if boundary {
            mass += cache_hit(
                state,
                &CacheWork {
                    model,
                    ctx,
                    hit: &CacheHit {
                        window: &window,
                        key,
                        at: idx,
                        end_len: n,
                    },
                },
            );
        }
        if idx == 0 {
            break;
        }
        limit = window.floor_char_boundary(idx + key.len() - 1);
    }
    state.memo.window = window;
    mass
}
