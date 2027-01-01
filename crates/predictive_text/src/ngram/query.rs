//! Completion: prefix-constrained ranking with the prompt-local and session
//! caches and the finished-word-aware posterior.
//!
//! For prefix `p` after context `(u, v)`, with `s(w) = p3(w|u,v)·P(case|w)`
//! and `M = Σ_{x ⊒ p} s(x)` (every word under the prefix, **including the
//! prefix itself** when it is a word):
//!
//! ```text
//! post(w)  = s(w) / M
//! final(w) = (post(w) + λ·cache(w) + σ·session(w)) / (1 + λ·C + σ·S)
//! ```
//!
//! `cache(w)` sums `exp(−distance/D)` over occurrences of `w` earlier in the
//! prompt (×(1 + b) after the same previous word) and `session(w)` counts
//! `w` in the last prompts; `C`/`S` are their totals under the prefix. The
//! confidence of the best word is `final(best)`.
//!
//! Every score is a ratio over the words under the prefix, so typing another
//! letter of the shown word (in the same case) removes competitors but never
//! reorders the ones that remain: a ghost stays put while the user types
//! through it.

#![allow(
    clippy::suboptimal_flops,
    reason = "`mul_add` is a slow libm call on x86-64 without FMA"
)]

use super::{
    model::{Model, NONE, plain_suffix},
    structures::Followers,
    text::{Context, ContextWords, case_tail_into, context_before, lowercase_into},
    web::{LineLanguage, NO_SLOT},
};

mod cache;
mod language;
mod scoring;

use scoring::{
    MergeStep, blocked_word, chain_score, covered_share, interp, pair_value, pair_value_i64,
    plain_request, subtract_blocked_mass, web_prob,
};

pub use language::opposite_exclusive_word;

/// A candidate and the language that may block it.
struct BlockedByLanguage<'c> {
    cand: &'c Candidate,
    language: Option<LineLanguage>,
    exact_id: Option<u32>,
}

/// Whether `cand`'s word is blocked by the line's language.
fn blocked_by_language(model: &Model, blocked: BlockedByLanguage<'_>) -> bool {
    blocked_word(
        model,
        BlockedWord {
            id: blocked.cand.id,
            cache: blocked.cand.cache,
            exact_id: blocked.exact_id,
            language: blocked.language,
        },
    )
}

/// One way to finish the typed prefix.
pub struct Completion {
    /// Characters to append to the prefix.
    pub suffix: String,
    /// Probability that `suffix` is exactly right.
    pub confidence: f64,
}

/// The prefix range of one query and what its followers add to it.
#[derive(Default)]
pub(super) struct FollowerMass {
    pub(super) disc2: f64,
    pub(super) sum_pw: f64,
    pub(super) disc3: f64,
}

/// How much of a ranked list is worth handing out.
const MAX_RANKED: usize = 8;

pub const FINISHED_WORD_FACTOR: f64 = 3.0;

/// What a candidate needs: its word and any follower counts already known.
pub(super) struct CandidateRequest<'c> {
    ctx: &'c Ctx<'c>,
    pub(super) id: u32,
    c2: Option<f32>,
    pw: Option<f32>,
}

/// Ranges and key of one follower merge.
struct MergeScan<'c> {
    ctx: &'c Ctx<'c>,
    key: &'c str,
    lo: usize,
    hi: usize,
    wlo: usize,
    whi: usize,
}

/// What a session scan needs.
struct SessionScan<'c> {
    ctx: &'c Ctx<'c>,
    key: &'c str,
    exact_id: Option<u32>,
    language: Option<LineLanguage>,
}

/// What scoring the candidates needs.
struct ScoreScan<'c> {
    ctx: &'c Ctx<'c>,
    key: &'c str,
    typed: &'c str,
    mass: f64,
    language: Option<LineLanguage>,
    exact_id: Option<u32>,
}

/// Candidates and language of one blocked-mass subtraction.
struct BlockedMass<'c> {
    pub(super) cands: &'c [Candidate],
    language: Option<LineLanguage>,
    exact_id: Option<u32>,
}

/// The four prefix sums blocked words are subtracted from.
#[derive(Default)]
pub(super) struct MassSums {
    pub(super) sum_c1: f64,
    pub(super) disc2: f64,
    pub(super) disc3: f64,
    pub(super) sum_pw: f64,
}

/// What finishing a ranking needs.
struct RankFinish<'k> {
    key: &'k str,
    norm: f64,
    case_mass: f64,
    language: Option<LineLanguage>,
    exact_id: Option<u32>,
}

/// What a suffix needs.
struct SuffixRequest<'t> {
    memo: &'t Memo,
    pick: Pick,
    typed: &'t str,
    key: &'t str,
}

/// A cache-only word's span and the typed prefix.
struct LocalSuffix<'t> {
    memo: &'t Memo,
    span: (u32, u32),
    typed: &'t str,
    key: &'t str,
}

/// One prompt-local cache occurrence.
pub(super) struct CacheHit<'a, 'w> {
    pub(super) window: &'w str,
    word: &'w str,
    pub(super) span: (usize, usize),
    weight: f64,
    extends: bool,
    ctx: &'a Ctx<'a>,
}

/// Context statistics of one query.
pub(super) struct Ctx<'a> {
    followers: Option<&'a Followers>,
    pub(super) cv: f64,
    pub(super) tv: f64,
    pair: u32,
    pub(super) cuv: f64,
    pub(super) tuv: f64,
    pub(super) web_slot: u32,
    pub(super) web_s: f64,
}

/// Confidence value of `cand` under `finish`.
fn candidate_value(model: &Model, cand: &Candidate, finish: &RankFinish<'_>) -> f64 {
    let post = if finish.case_mass > 0.0 {
        cand.score / finish.case_mass
    } else {
        0.0
    };
    let p = &model.params;
    (post + p.cache_weight * cand.cache + p.session_weight * cand.session) / finish.norm
}

struct AcceptCheck<'f> {
    cand: &'f Candidate,
    word: &'f str,
    finish: &'f RankFinish<'f>,
}

/// Whether `cand` may be offered, and as which pick.
fn accept_candidate(model: &Model, check: AcceptCheck<'_>) -> Option<Pick> {
    if is_exact_word(&check) {
        return Some(Pick::Word(NONE));
    }
    if is_blocked(model, &check) {
        return None;
    }
    Some(pick_of(check.cand))
}

fn is_exact_word(check: &AcceptCheck<'_>) -> bool {
    check.word.len() == check.finish.key.len()
}

fn is_blocked(model: &Model, check: &AcceptCheck<'_>) -> bool {
    let value = candidate_value(model, check.cand, check.finish);
    if blocked_by_language(
        model,
        BlockedByLanguage {
            cand: check.cand,
            language: check.finish.language,
            exact_id: check.finish.exact_id,
        },
    ) {
        return true;
    }
    if value <= 0.0 || model.forgotten.contains(check.word) {
        return true;
    }
    // Hygiene: misspellings and one-off junk are never offered unless
    // they were typed earlier in this prompt.
    check.cand.id != NONE && check.cand.cache == 0.0 && !model.eligible(check.cand.id)
}

fn pick_of(cand: &Candidate) -> Pick {
    if cand.id == NONE {
        Pick::Local(cand.span.0, cand.span.1)
    } else {
        Pick::Word(cand.id)
    }
}

/// One scored candidate.
#[derive(Clone, Copy, Default)]
pub(super) struct Candidate {
    /// Vocabulary id, or `NONE` for a word seen only earlier in this prompt.
    pub(super) id: u32,
    /// Window byte span of a cache-only word.
    pub(super) span: (u32, u32),
    pub(super) c2: f32,
    pub(super) pw: f32,
    pub(super) c3: f32,
    pub(super) cache: f64,
    pub(super) session: f64,
    /// Case-weighted chain score `s(w)`.
    pub(super) score: f64,
}

/// The word a ranking picked.
#[derive(Clone, Copy)]
pub enum Pick {
    /// A vocabulary word.
    Word(u32),
    /// A word seen only earlier in this prompt: byte span of the cache window.
    Local(u32, u32),
}

/// Per-`before` memo: context, cache window and language.
#[derive(Default)]
pub(super) struct Memo {
    /// `before` the memo was built for.
    pub(super) before: String,
    pub(super) version: u64,
    /// Lowercased tail of `before` scanned by the prompt-local cache;
    /// byte offsets match `before[window_at..]`.
    pub(super) window: String,
    pub(super) window_at: usize,
    pub(super) u: String,
    pub(super) v: String,
    pub(super) context: Context,
    pub(super) language: Option<LineLanguage>,
    pub(super) finished: bool,
    pub(super) token: String,
}

/// Reused scratch buffers of candidate ranking.
#[derive(Default)]
pub(super) struct Scratch {
    pub(super) cands: Vec<Candidate>,
    stamp: Vec<u32>,
    slot: Vec<u32>,
    epoch: u32,
    heap: Vec<u32>,
    top: Vec<u32>,
    tail: String,
    key_buf: String,
    pub(super) cu: String,
    pub(super) cv: String,
}

/// Query-local state reused across the prefixes of one word.
pub struct QueryState {
    memo: Memo,
    pub(super) scratch: Scratch,
}

impl Default for QueryState {
    fn default() -> Self {
        Self {
            memo: Memo {
                version: u64::MAX,
                ..Memo::default()
            },
            scratch: Scratch::default(),
        }
    }
}

/// Lowercase `text` into `out` keeping byte offsets: characters whose
/// lowercase form has a different UTF-8 length are kept as typed.
fn lowercase_aligned(text: &str, out: &mut String) {
    out.clear();
    for c in text.chars() {
        let mut lower = c.to_lowercase();
        match (lower.next(), lower.next()) {
            (Some(l), None) if l.len_utf8() == c.len_utf8() => out.push(l),
            _ => out.push(c),
        }
    }
}

impl QueryState {
    /// Heap bytes held by the query scratch.
    #[cfg(test)]
    pub const fn heap_bytes(&self) -> usize {
        self.memo.before.capacity()
            + self.memo.window.capacity()
            + self.memo.token.capacity()
            + self.scratch.cands.capacity() * size_of::<Candidate>()
            + self.scratch.stamp.capacity() * 4
            + self.scratch.slot.capacity() * 4
    }

    pub fn language(&self) -> Option<LineLanguage> {
        self.memo.language
    }

    pub fn finished(&self) -> bool {
        self.memo.finished
    }

    /// Prepare the per-`before` state (context, cache window) unless the memo
    /// already holds it.
    fn load(&mut self, model: &Model, before: &str) {
        if self.memo.version == model.version && self.memo.before == before {
            return;
        }
        self.memo.before.clear();
        self.memo.before.push_str(before);
        self.memo.version = model.version;
        self.memo.context = context_before(
            before,
            before.len(),
            ContextWords {
                u: &mut self.memo.u,
                v: &mut self.memo.v,
            },
        );
        let at = before.ceil_char_boundary(before.len().saturating_sub(model.params.cache_window));
        self.memo.window_at = at;
        if model.params.cache_weight > 0.0 {
            lowercase_aligned(before.get(at..).unwrap_or(""), &mut self.memo.window);
        } else {
            self.memo.window.clear();
        }
        let line_start = before.rfind('\n').map_or(0, |at| at + 1);
        self.memo.language = language::detect_language(
            model,
            before.get(line_start..).unwrap_or(""),
            &mut self.memo.token,
        );
        if self.scratch.stamp.len() < model.vocab.len() {
            self.scratch.stamp.resize(model.vocab.len(), 0);
            self.scratch.slot.resize(model.vocab.len(), 0);
        }
    }

    /// Completions of `prefix` after `before`, best first, with their
    /// confidence.
    pub fn complete(&mut self, model: &Model, before: &str, prefix: &str) -> Vec<Completion> {
        lowercase_into(prefix, &mut self.scratch.key_buf);
        let k_total = prefix.chars().count();
        if k_total == 0 || self.scratch.key_buf.chars().count() != k_total {
            self.memo.language = None;
            self.memo.finished = false;
            return Vec::new();
        }
        self.load(model, before);
        let key = std::mem::take(&mut self.scratch.key_buf);
        let ranked = self.rank(model, &key, prefix);
        let out = ranked
            .into_iter()
            .filter_map(|(pick, confidence)| {
                let suffix = self.scratch.suffix(
                    model,
                    SuffixRequest {
                        memo: &self.memo,
                        pick,
                        typed: prefix,
                        key: &key,
                    },
                );
                (!suffix.is_empty()).then_some(Completion { suffix, confidence })
            })
            .collect();
        self.scratch.key_buf = key;
        out
    }

    /// Rank the completions of lowercase `key` (typed as `typed`): picks with
    /// their confidence, best first.
    fn rank(&mut self, model: &Model, key: &str, typed: &str) -> Vec<(Pick, f64)> {
        let p = &model.params;
        self.scratch.next_epoch();
        self.memo.finished = false;
        let ctx = context_stats(&self.memo, model);
        let (lo, hi) = model.vocab.base_range(key);
        let (wlo, whi) = model.web.words.range(key);
        let blocked_p0 = self
            .memo
            .language
            .map_or(0.0, |language| model.web.blocked_p0(wlo, whi, language));
        let exact_id = model.vocab.find(key).filter(|&id| model.eligible(id));
        if let Some(id) = exact_id {
            let _ = self.scratch.candidate(model, plain_request(&ctx, id));
        }

        let FollowerMass {
            disc2,
            sum_pw,
            disc3,
        } = self.merge_followers(
            model,
            MergeScan {
                ctx: &ctx,
                key,
                lo,
                hi,
                wlo,
                whi,
            },
        );
        let (disc2, sum_pw, disc3) = (disc2, sum_pw, disc3);
        // Unigram candidates: range top-k over base ids plus every overflow
        // match.
        self.scratch.top.clear();
        let top_k = if blocked_p0 > 0.0 {
            p.top_k * 4
        } else {
            p.top_k
        };
        let top = std::mem::take(&mut self.scratch.top);
        model.top_k(lo, hi, top_k, &mut self.scratch.heap, &mut self.scratch.top);
        for at in 0..self.scratch.top.len() {
            let Some(&id) = self.scratch.top.get(at) else {
                continue;
            };
            let _ = self.scratch.candidate(model, plain_request(&ctx, id));
        }
        self.scratch.top = top;
        let mut sum_c1 = model.count_sum(lo, hi);
        for &id in model.vocab.overflow_range(key) {
            sum_c1 += f64::from(
                usize::try_from(id)
                    .ok()
                    .and_then(|at| model.count.get(at))
                    .copied()
                    .unwrap_or(0.0),
            );
            let _ = self.scratch.candidate(model, plain_request(&ctx, id));
        }
        // Prompt-local cache and session cache.
        let cache_mass = if p.cache_weight > 0.0 {
            self.scan_cache(model, &ctx, key)
        } else {
            0.0
        };
        let active_language = if blocked_p0 > 0.0 {
            self.memo.language
        } else {
            None
        };
        let session_mass = self.scan_session(
            model,
            SessionScan {
                ctx: &ctx,
                key,
                exact_id,
                language: active_language,
            },
        );
        let mut sums = MassSums {
            sum_c1,
            disc2,
            disc3,
            sum_pw,
        };
        subtract_blocked_mass(
            model,
            BlockedMass {
                cands: &self.scratch.cands,
                language: active_language,
                exact_id,
            },
            &mut sums,
        );
        let MassSums {
            sum_c1,
            disc2,
            disc3,
            sum_pw,
        } = sums;
        let hi_mass = model.web.p0_cum.get(whi).copied().unwrap_or(0.0);
        let lo_mass = model.web.p0_cum.get(wlo).copied().unwrap_or(0.0);
        let sum_p0 = (hi_mass - lo_mass - blocked_p0).max(0.0);
        let mass = interp(
            model,
            &ctx,
            scoring::ChainCounts {
                c1: sum_c1,
                p0: sum_p0,
                pw: sum_pw,
                disc2,
                disc3,
            },
        );

        let case_mass = self.score_candidates(
            model,
            ScoreScan {
                ctx: &ctx,
                key,
                typed,
                mass,
                language: active_language,
                exact_id,
            },
        );
        let norm = 1.0 + p.cache_weight * cache_mass + p.session_weight * session_mass;
        self.finish_ranking(
            model,
            RankFinish {
                key,
                norm,
                case_mass,
                language: active_language,
                exact_id,
            },
        )
    }

    /// Picks with their confidence from the scored candidates, best first.
    fn finish_ranking(&mut self, model: &Model, finish: RankFinish<'_>) -> Vec<(Pick, f64)> {
        let (mut ranked, exact_value) = self.rank_candidates(model, &finish);
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        self.memo.finished = exact_value > 0.0
            && ranked
                .first()
                .is_none_or(|(_, best)| *best <= exact_value * FINISHED_WORD_FACTOR);
        if self.memo.finished {
            return Vec::new();
        }
        ranked.truncate(MAX_RANKED);
        ranked
    }

    fn rank_candidates(&self, model: &Model, finish: &RankFinish<'_>) -> (Vec<(Pick, f64)>, f64) {
        let mut ranked = Vec::new();
        let mut exact_value = 0.0;
        for cand in &self.scratch.cands {
            let value = candidate_value(model, cand, finish);
            let word = candidate_word(&self.memo, model, cand);
            let pick = accept_candidate(model, AcceptCheck { cand, word, finish });
            if word.len() == finish.key.len() {
                if finish.exact_id == Some(cand.id)
                    && !opposite_exclusive_word(model, cand.id, self.memo.language)
                {
                    exact_value = value;
                }
                continue;
            }
            if let Some(pick) = pick {
                ranked.push((pick, value));
            }
        }
        (ranked, exact_value)
    }

    /// Merge-join the history and web followers of `v` inside the prefix
    /// ranges of the vocabulary and the web prior.
    fn merge_followers(&mut self, model: &Model, scan: MergeScan<'_>) -> FollowerMass {
        let MergeScan {
            ctx,
            key,
            lo,
            hi,
            wlo,
            whi,
        } = scan;
        let (mut disc2, mut sum_pw, mut disc3) = (0.0f64, 0.0f64, 0.0f64);
        let (mut a, a_end) = ctx.followers.map_or((0, 0), |f| {
            (f.lower_bound(lo as u32), f.lower_bound(hi as u32))
        });
        let (mut b, b_end) = if ctx.web_slot == NO_SLOT {
            (0, 0)
        } else {
            (
                model.web.lower_row(ctx.web_slot, wlo as u32),
                model.web.lower_row(ctx.web_slot, whi as u32),
            )
        };
        while a < a_end || b < b_end {
            let step = self.scratch.merge_step(
                model,
                MergeStep {
                    ctx,
                    a: &mut a,
                    a_end,
                    b: &mut b,
                    b_end,
                },
            );
            disc2 += step.disc2;
            sum_pw += step.sum_pw;
            disc3 += step.disc3;
        }
        let overflow = self.merge_overflow(model, ctx, key);
        disc2 += overflow.disc2;
        disc3 += overflow.disc3;
        FollowerMass {
            disc2,
            sum_pw,
            disc3,
        }
    }

    /// Overflow followers (not in id order): filter by text.
    fn merge_overflow(&mut self, model: &Model, ctx: &Ctx<'_>, key: &str) -> FollowerMass {
        let mut mass = FollowerMass::default();
        let Some(f) = ctx.followers else {
            return mass;
        };
        let base = model.vocab.base_len() as u32;
        for (at, &id) in f.ids.iter().enumerate().skip(f.lower_bound(base)) {
            if !model.vocab.word(id).starts_with(key) {
                continue;
            }
            let Some(&c2) = f.counts.get(at) else {
                continue;
            };
            let Some(slot) = self.scratch.candidate(
                model,
                CandidateRequest {
                    ctx,
                    id,
                    c2: Some(c2),
                    pw: Some(0.0),
                },
            ) else {
                continue;
            };
            let c3 = self
                .scratch
                .cands
                .get(slot)
                .map_or(0.0, |cand| f64::from(cand.c3));
            mass.disc2 += (f64::from(c2) - model.params.d2).max(0.0);
            mass.disc3 += (c3 - model.params.d3).max(0.0);
        }
        mass
    }

    fn score_candidates(&mut self, model: &Model, scan: ScoreScan<'_>) -> f64 {
        let ScoreScan {
            ctx,
            key,
            typed,
            mass,
            language: active_language,
            exact_id,
        } = scan;
        case_tail_into(typed, &mut self.scratch.tail);
        let plain = self.scratch.tail == key;
        let prior = if plain {
            model.params.case_prior
        } else {
            1.0 - model.params.case_prior
        };
        let mut case_mass = prior * mass;
        let mut score_sum = 0.0f64;
        for cand in &mut self.scratch.cands {
            if cand.id == NONE
                || blocked_by_language(
                    model,
                    BlockedByLanguage {
                        cand,
                        language: active_language,
                        exact_id,
                    },
                )
            {
                continue;
            }
            let raw = chain_score(model, ctx, cand);
            let case_p = model.case_prob(cand.id, &self.scratch.tail, plain, prior);
            case_mass += raw * (case_p - prior);
            cand.score = raw * case_p;
            score_sum += cand.score;
        }
        case_mass.max(score_sum)
    }

    fn scan_session(&mut self, model: &Model, scan: SessionScan<'_>) -> f64 {
        let SessionScan {
            ctx,
            key,
            exact_id,
            language,
        } = scan;
        let mut session_mass = 0.0f64;
        if model.params.session_weight > 0.0 {
            for &(id, count) in model.session.range(key, &model.vocab) {
                let known = self.scratch.known_slot(id);
                let cache = known
                    .and_then(|at| self.scratch.cands.get(at))
                    .map_or(0.0, |cand| cand.cache);
                if blocked_word(
                    model,
                    BlockedWord {
                        id,
                        cache,
                        exact_id,
                        language,
                    },
                ) {
                    continue;
                }
                session_mass += f64::from(count);
                if known.is_some() || (model.eligible(id) && model.vocab.word(id) != key) {
                    let at = self.scratch.candidate(model, plain_request(ctx, id));
                    if let Some(cand) = at.and_then(|at| self.scratch.cands.get_mut(at)) {
                        cand.session = f64::from(count);
                    }
                }
            }
        }
        session_mass
    }
}

impl Scratch {
    /// Slot of `id` in this epoch's candidates, when it has one.
    fn known_slot(&self, id: u32) -> Option<usize> {
        let at = usize::try_from(id).ok()?;
        (self.stamp.get(at).copied() == Some(self.epoch))
            .then(|| usize::try_from(self.slot.get(at).copied()?).ok())
            .flatten()
    }
    /// Push (or find) the candidate described by `request`.
    pub(super) fn candidate(
        &mut self,
        model: &Model,
        request: CandidateRequest<'_>,
    ) -> Option<usize> {
        let CandidateRequest { ctx, id, c2, pw } = request;
        if let Some(at) = self.known_slot(id) {
            return Some(at);
        }
        // An id outside the stamp/slot tables can never be remembered, so
        // pushing it would duplicate it on every lookup: skip it instead.
        if !self.has_tables(id) {
            return None;
        }
        let c2 = c2.unwrap_or_else(|| ctx.followers.map_or(0.0, |f| f.count(id)));
        let pw = pw.unwrap_or_else(|| {
            if ctx.web_slot == NO_SLOT {
                0.0
            } else {
                web_prob(model, ctx.web_slot, id)
            }
        });
        let c3 = if ctx.pair != NONE && c2 > 0.0 {
            model
                .tri
                .get(u64::from(ctx.pair) << 32 | u64::from(id))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        self.remember(id);
        self.cands.push(Candidate {
            id,
            c2,
            pw,
            c3,
            ..Candidate::default()
        });
        Some(self.cands.len() - 1)
    }
    /// Whether `id` has stamp and slot cells to be remembered in.
    fn has_tables(&self, id: u32) -> bool {
        let Some(at) = usize::try_from(id).ok() else {
            return false;
        };
        self.stamp.get(at).is_some() && self.slot.get(at).is_some()
    }
    /// Remember `id`'s candidate slot for this epoch.
    fn remember(&mut self, id: u32) {
        let Some(at) = usize::try_from(id).ok() else {
            return;
        };
        if let Some(stamp) = self.stamp.get_mut(at) {
            *stamp = self.epoch;
        }
        if let Some(slot) = self.slot.get_mut(at) {
            *slot = self.cands.len() as u32;
        }
    }
    fn next_epoch(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 {
            self.stamp.fill(0);
            self.epoch = 1;
        }
        self.cands.clear();
    }
}

impl Scratch {
    fn suffix(&mut self, model: &Model, request: SuffixRequest<'_>) -> String {
        case_tail_into(request.typed, &mut self.tail);
        match request.pick {
            Pick::Word(id) => model.suffix(id, request.typed, &self.tail),
            Pick::Local(start, end) => self.local_suffix(LocalSuffix {
                memo: request.memo,
                span: (start, end),
                typed: request.typed,
                key: request.key,
            }),
        }
    }

    /// Suffix of a cache-only word: prefer the casing where it was typed.
    fn local_suffix(&self, local: LocalSuffix<'_>) -> String {
        let memo = local.memo;
        let (raw_start, raw_end) = local.span;
        let typed = local.typed;
        let key = local.key;
        let k = typed.chars().count();
        let (Some(start), Some(end)) = (
            usize::try_from(raw_start)
                .ok()
                .and_then(|s| s.checked_add(memo.window_at)),
            usize::try_from(raw_end)
                .ok()
                .and_then(|e| e.checked_add(memo.window_at)),
        ) else {
            return String::new();
        };
        let Some(surface) = memo.before.get(start..end) else {
            return String::new();
        };
        let mut form = String::new();
        case_tail_into(surface, &mut form);
        if form.starts_with(self.tail.as_str()) {
            return form.chars().skip(k).collect();
        }
        let (Some(rel_start), Some(rel_end)) = (
            start.checked_sub(memo.window_at),
            end.checked_sub(memo.window_at),
        ) else {
            return String::new();
        };
        let Some(word) = memo.window.get(rel_start..rel_end) else {
            return String::new();
        };
        let cut = key.len().min(word.len());
        plain_suffix(word.get(cut..).unwrap_or(""), typed, k)
    }
}

/// Text of one candidate (its cache-window span for local words).
fn candidate_word<'a>(memo: &'a Memo, model: &'a Model, cand: &Candidate) -> &'a str {
    match cand.id {
        NONE => memo
            .window
            .get(
                usize::try_from(cand.span.0).unwrap_or(usize::MAX)
                    ..usize::try_from(cand.span.1).unwrap_or(usize::MAX),
            )
            .unwrap_or(""),
        id => model.vocab.word(id),
    }
}

fn context_stats<'m>(memo: &Memo, model: &'m Model) -> Ctx<'m> {
    let vid = model.resolve(memo.context.v, &memo.v);
    let followers = vid.and_then(|v| model.followers_of(v));
    let pair = match (vid, model.resolve(memo.context.u, &memo.u)) {
        (Some(v), Some(u)) => model
            .pairs
            .get(u64::from(u) << 32 | u64::from(v))
            .unwrap_or(NONE),
        _ => NONE,
    };
    let web_slot = match vid {
        Some(v) if model.params.web_bigram > 0.0 => model.web_slot_of(v),
        _ => NO_SLOT,
    };
    Ctx {
        followers,
        cv: followers.map_or(0.0, |f| f.total),
        tv: followers.map_or(0.0, |f| f.types() as f64),
        pair,
        cuv: pair_value(&model.pair_total, pair),
        tuv: pair_value_i64(&model.pair_types, pair),
        web_slot,
        web_s: covered_share(model, web_slot),
    }
}

pub(super) struct BlockedWord {
    pub(super) id: u32,
    pub(super) cache: f64,
    pub(super) exact_id: Option<u32>,
    pub(super) language: Option<LineLanguage>,
}
