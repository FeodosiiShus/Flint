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

pub use super::query_helpers::opposite_exclusive_word;
use super::query_helpers::{
    BlockedBy, blocked_by_language, blocked_word, chain_score, detect_language, interp,
    subtract_blocked_mass, web_prob,
};
use super::{
    model::{CaseInput, Model, NONE, plain_suffix},
    structures::Followers,
    text::{Context, ContextWords, Slot, case_tail_into, context_before, lowercase_into},
    web::{LineLanguage, NO_SLOT},
};
use crate::prose::is_letter;

/// One way to finish the typed prefix.
pub struct Completion {
    /// Characters to append to the prefix.
    pub suffix: String,
    /// Probability that `suffix` is exactly right.
    pub confidence: f64,
}

/// The prefix range of one query and what its followers add to it.
#[derive(Default)]
struct FollowerMass {
    disc2: f64,
    sum_pw: f64,
    disc3: f64,
}

/// The final ranking pass needs about a query: its key, the exact word,
/// the active language, and the normalizers.
struct RankedList<'a> {
    key: &'a str,
    exact_id: Option<u32>,
    active_language: Option<LineLanguage>,
    case_mass: f64,
    norm: f64,
}

/// What candidate scoring needs about the query being ranked.
struct ScoreQuery<'a> {
    key: &'a str,
    typed: &'a str,
    mass: f64,
    active_language: Option<LineLanguage>,
    exact_id: Option<u32>,
}

/// Prefix masses fed into one chain level.
pub(super) struct ChainMass {
    pub(super) c1: f64,
    pub(super) p0: f64,
    pub(super) pw: f64,
    pub(super) disc2: f64,
    pub(super) disc3: f64,
}

/// How much of a ranked list is worth handing out.
const MAX_RANKED: usize = 8;

pub const FINISHED_WORD_FACTOR: f64 = 3.0;

/// Context statistics of one query.
pub(super) struct Ctx<'a> {
    pub(super) followers: Option<&'a Followers>,
    pub(super) cv: f64,
    pub(super) tv: f64,
    pub(super) pair: u32,
    pub(super) cuv: f64,
    pub(super) tuv: f64,
    pub(super) web_slot: u32,
    pub(super) web_s: f64,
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

/// Per-`before` memo: the text, its context words and language.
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

impl Default for Memo {
    fn default() -> Self {
        Self {
            before: String::new(),
            version: u64::MAX,
            window: String::new(),
            window_at: 0,
            u: String::new(),
            v: String::new(),
            context: Context {
                u: Slot::None,
                v: Slot::None,
            },
            language: None,
            finished: false,
            token: String::new(),
        }
    }
}

/// Ranking scratch reused across completions.
#[derive(Default)]
pub(super) struct Scratch {
    pub(super) cands: Vec<Candidate>,
    pub(super) stamp: Vec<u32>,
    pub(super) slot: Vec<u32>,
    pub(super) epoch: u32,
    pub(super) heap: Vec<u32>,
    pub(super) top: Vec<u32>,
    pub(super) tail: String,
    pub(super) key_buf: String,
    pub(super) cu: String,
    pub(super) cv: String,
}

/// Query-local state reused across the prefixes of one word.
#[derive(Default)]
pub struct QueryState {
    pub(super) memo: Memo,
    pub(super) scratch: Scratch,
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

#[inline]
pub(super) fn is_word_code(c: char) -> bool {
    c == '\'' || is_letter(c)
}

/// Everything a follower merge needs besides the query state.
struct MergeQuery<'a> {
    ctx: &'a Ctx<'a>,
    key: &'a str,
    range: (usize, usize),
    web_range: (usize, usize),
}

/// Everything a session scan needs besides the query state.
struct SessionQuery<'a> {
    ctx: &'a Ctx<'a>,
    key: &'a str,
    exact_id: Option<u32>,
    language: Option<LineLanguage>,
}

/// Everything a suffix rendering needs besides the query state.
struct SuffixWork<'a> {
    model: &'a Model,
    pick: Pick,
    typed: &'a str,
    key: &'a str,
}

/// One session-cache row to record.
struct SessionRow<'a> {
    query: &'a SessionQuery<'a>,
    id: u32,
    count: u32,
}

/// One candidate push: the word, its context, and its known evidences.
pub(super) struct CandidateQuery<'a> {
    pub(super) model: &'a Model,
    pub(super) ctx: &'a Ctx<'a>,
    pub(super) id: u32,
    pub(super) c2: Option<f32>,
    pub(super) pw: Option<f32>,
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
        self.memo.language = detect_language(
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
                let suffix = self.suffix(&SuffixWork {
                    model,
                    pick,
                    typed: prefix,
                    key: &key,
                });
                (!suffix.is_empty()).then_some(Completion { suffix, confidence })
            })
            .collect();
        self.scratch.key_buf = key;
        out
    }

    fn suffix(&mut self, work: &SuffixWork<'_>) -> String {
        let model = work.model;
        let pick = work.pick;
        let typed = work.typed;
        let key = work.key;
        case_tail_into(typed, &mut self.scratch.tail);
        let k = typed.chars().count();
        match pick {
            Pick::Word(id) => model.suffix(id, typed, &self.scratch.tail),
            Pick::Local(start, end) => {
                // Prefer the casing the word had where it was typed.
                let (start, end) = (
                    start as usize + self.memo.window_at,
                    end as usize + self.memo.window_at,
                );
                let surface = self.memo.before.get(start..end).unwrap_or("");
                let mut form = String::new();
                case_tail_into(surface, &mut form);
                if form.starts_with(self.scratch.tail.as_str()) {
                    return form.chars().skip(k).collect();
                }
                let word = self
                    .memo
                    .window
                    .get(start - self.memo.window_at..end - self.memo.window_at)
                    .unwrap_or("");
                plain_suffix(
                    word.get(key.len().min(word.len())..).unwrap_or(""),
                    typed,
                    k,
                )
            }
        }
    }

    fn context_stats<'m>(&self, model: &'m Model) -> Ctx<'m> {
        let vid = model.resolve(self.memo.context.v, &self.memo.v);
        let followers = vid.and_then(|v| model.followers_of(v));
        let pair = match (vid, model.resolve(self.memo.context.u, &self.memo.u)) {
            (Some(v), Some(u)) => model
                .trigrams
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
            cuv: model
                .trigrams
                .pair_total
                .get(pair as usize)
                .copied()
                .map_or(0.0, f64::from),
            tuv: model
                .trigrams
                .pair_types
                .get(pair as usize)
                .copied()
                .map_or(0.0, f64::from),
            web_slot,
            web_s: if web_slot == NO_SLOT {
                0.0
            } else {
                f64::from(
                    model
                        .web
                        .covered
                        .get(web_slot as usize)
                        .copied()
                        .unwrap_or(0.0),
                ) * model.params.web_bigram
            },
        }
    }

    /// Push (or find) the candidate for vocabulary word `id`.
    pub(super) fn candidate(&mut self, query: &CandidateQuery<'_>) -> usize {
        let model = query.model;
        let ctx = query.ctx;
        let id = query.id;
        let i = id as usize;
        if self.scratch.stamp.get(i).copied() == Some(self.scratch.epoch) {
            return self.scratch.slot.get(i).copied().unwrap_or(0) as usize;
        }
        let c2 = query
            .c2
            .unwrap_or_else(|| ctx.followers.map_or(0.0, |f| f.count(id)));
        let pw = query.pw.unwrap_or_else(|| {
            if ctx.web_slot == NO_SLOT {
                0.0
            } else {
                web_prob(model, ctx.web_slot, id)
            }
        });
        let c3 = if ctx.pair != NONE && c2 > 0.0 {
            model
                .trigrams
                .tri
                .get(u64::from(ctx.pair) << 32 | u64::from(id))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        if let Some(row) = self.scratch.stamp.get_mut(i) {
            *row = self.scratch.epoch;
        }
        if let Some(row) = self.scratch.slot.get_mut(i) {
            *row = self.scratch.cands.len() as u32;
        }
        self.scratch.cands.push(Candidate {
            id,
            c2,
            pw,
            c3,
            ..Candidate::default()
        });
        self.scratch.cands.len() - 1
    }

    fn next_epoch(&mut self) {
        self.scratch.epoch = self.scratch.epoch.wrapping_add(1);
        if self.scratch.epoch == 0 {
            self.scratch.stamp.fill(0);
            self.scratch.epoch = 1;
        }
        self.scratch.cands.clear();
    }

    /// Rank the completions of lowercase `key` (typed as `typed`): picks with
    /// their confidence, best first.
    fn rank(&mut self, model: &Model, key: &str, typed: &str) -> Vec<(Pick, f64)> {
        let p = &model.params;
        self.next_epoch();
        self.memo.finished = false;
        let ctx = self.context_stats(model);
        let (lo, hi) = model.vocab.base_range(key);
        let (wlo, whi) = model.web.words.range(key);
        let blocked_p0 = self
            .memo
            .language
            .map_or(0.0, |language| model.web.blocked_p0(wlo, whi, language));
        let exact_id = model.vocab.find(key).filter(|&id| model.eligible(id));
        if let Some(id) = exact_id {
            self.candidate(&CandidateQuery {
                model,
                ctx: &ctx,
                id,
                c2: None,
                pw: None,
            });
        }

        let FollowerMass {
            disc2,
            sum_pw,
            disc3,
        } = self.merge_followers(
            model,
            &MergeQuery {
                ctx: &ctx,
                key,
                range: (lo, hi),
                web_range: (wlo, whi),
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
        model.counts.ranges.top_k(
            &super::ranges::TopKQuery { lo, hi, k: top_k },
            &mut self.scratch.heap,
            &mut self.scratch.top,
        );
        for &id in &self.scratch.top.clone() {
            self.candidate(&CandidateQuery {
                model,
                ctx: &ctx,
                id,
                c2: None,
                pw: None,
            });
        }
        let mut sum_c1 = model.counts.ranges.count_sum(lo, hi);
        for &id in model.vocab.overflow_range(key) {
            sum_c1 += f64::from(model.counts.count.get(id as usize).copied().unwrap_or(0.0));
            self.candidate(&CandidateQuery {
                model,
                ctx: &ctx,
                id,
                c2: None,
                pw: None,
            });
        }
        // Prompt-local cache and session cache.
        let cache_mass = if p.cache_weight > 0.0 {
            super::cache_scan::scan_cache(
                self,
                &super::cache_scan::ScanWork {
                    model,
                    ctx: &ctx,
                    key,
                },
            )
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
            &SessionQuery {
                ctx: &ctx,
                key,
                exact_id,
                language: active_language,
            },
        );
        let mut work = super::query_helpers::MassWork {
            language: active_language,
            exact_id,
            sum_c1,
            disc2,
            disc3,
            sum_pw,
        };
        subtract_blocked_mass(model, &self.scratch.cands, &mut work);
        let (sum_c1, disc2, disc3, sum_pw) = (work.sum_c1, work.disc2, work.disc3, work.sum_pw);
        let hi_mass = model.web.p0_cum.get(whi).copied().unwrap_or(0.0);
        let lo_mass = model.web.p0_cum.get(wlo).copied().unwrap_or(0.0);
        let sum_p0 = (hi_mass - lo_mass - blocked_p0).max(0.0);
        let mass = interp(
            model,
            &ctx,
            &ChainMass {
                c1: sum_c1,
                p0: sum_p0,
                pw: sum_pw,
                disc2,
                disc3,
            },
        );

        let case_mass = self.score_candidates(
            model,
            &ctx,
            &ScoreQuery {
                key,
                typed,
                mass,
                active_language,
                exact_id,
            },
        );
        let norm = 1.0 + p.cache_weight * cache_mass + p.session_weight * session_mass;
        self.ranked_list(
            model,
            &RankedList {
                key,
                exact_id,
                active_language,
                case_mass,
                norm,
            },
        )
    }

    /// The ranked list of scored candidates, watching the exact word.
    fn ranked_list(&mut self, model: &Model, list: &RankedList<'_>) -> Vec<(Pick, f64)> {
        let mut ranked = Vec::new();
        let mut exact_value = 0.0;
        for cand in &self.scratch.cands {
            if let Some((pick, value)) = self.candidate_value(model, cand, list) {
                ranked.push((pick, value));
            } else if list.exact_id == Some(cand.id)
                && self.cand_word(model, cand).len() == list.key.len()
                && !opposite_exclusive_word(model, cand.id, self.memo.language)
            {
                exact_value = self.candidate_score(model, cand, list);
            }
        }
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

    /// The word of a candidate: its window span for a local-only word,
    /// otherwise its vocabulary word.
    fn cand_word<'a>(&'a self, model: &'a Model, cand: &Candidate) -> &'a str {
        if cand.id == NONE {
            self.memo
                .window
                .get(cand.span.0 as usize..cand.span.1 as usize)
                .unwrap_or("")
        } else {
            model.vocab.word(cand.id)
        }
    }

    /// Final value of one candidate before the finished-word adjustment.
    fn candidate_score(&self, model: &Model, cand: &Candidate, list: &RankedList<'_>) -> f64 {
        let post = (list.case_mass > 0.0)
            .then_some(cand.score / list.case_mass)
            .unwrap_or(0.0);
        (post + model.params.cache_weight * cand.cache + model.params.session_weight * cand.session)
            / list.norm
    }

    /// Hygiene: misspellings and one-off junk are never offered unless
    /// they were typed earlier in this prompt.
    fn offerable(&self, model: &Model, cand: &Candidate) -> bool {
        cand.id == NONE || cand.cache != 0.0 || model.eligible(cand.id)
    }

    /// A candidate's pick and value, or `None` when it is not offerable.
    fn candidate_value(
        &self,
        model: &Model,
        cand: &Candidate,
        list: &RankedList<'_>,
    ) -> Option<(Pick, f64)> {
        let value = self.candidate_score(model, cand, list);
        let word = self.cand_word(model, cand);
        if word.len() == list.key.len()
            || blocked_by_language(
                model,
                &BlockedBy {
                    cand,
                    exact_id: list.exact_id,
                    language: list.active_language,
                },
            )
            || value <= 0.0
            || model.forgotten.contains(word)
            || !self.offerable(model, cand)
        {
            return None;
        }
        let pick = if cand.id == NONE {
            Pick::Local(cand.span.0, cand.span.1)
        } else {
            Pick::Word(cand.id)
        };
        Some((pick, value))
    }

    /// Merge-join the history and web followers of `v` inside the prefix
    /// ranges of the vocabulary and the web prior.
    fn merge_followers(&mut self, model: &Model, query: &MergeQuery<'_>) -> FollowerMass {
        let ctx = query.ctx;
        let key = query.key;
        let (lo, hi) = query.range;
        let (wlo, whi) = query.web_range;
        let p = &model.params;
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
            let ida = if a < a_end {
                ctx.followers
                    .and_then(|f| f.ids.get(a).copied())
                    .unwrap_or(u32::MAX)
            } else {
                u32::MAX
            };
            let idb = if b < b_end {
                model
                    .web
                    .follower
                    .get(b)
                    .and_then(|&wid| model.counts.web_to_id.get(wid as usize).copied())
                    .unwrap_or(u32::MAX)
            } else {
                u32::MAX
            };
            let id = ida.min(idb);
            let c2 = if ida == id {
                a += 1;
                ctx.followers
                    .and_then(|f| f.counts.get(a - 1).copied())
                    .unwrap_or(0.0)
            } else {
                0.0
            };
            let pw = if idb == id {
                b += 1;
                model.web.prob.get(b - 1).copied().unwrap_or(0.0)
            } else {
                0.0
            };
            let at = self.candidate(&CandidateQuery {
                model,
                ctx,
                id,
                c2: Some(c2),
                pw: Some(pw),
            });
            let cand = self.scratch.cands.get(at).copied().unwrap_or_default();
            disc2 += (f64::from(c2) - p.d2).max(0.0);
            sum_pw += f64::from(pw);
            disc3 += (f64::from(cand.c3) - p.d3).max(0.0);
        }
        let (od2, od3) = self.merge_overflow(model, ctx, key);
        disc2 += od2;
        disc3 += od3;
        FollowerMass {
            disc2,
            sum_pw,
            disc3,
        }
    }

    /// Overflow followers are not in lexicographic id order: filter by text.
    fn merge_overflow(&mut self, model: &Model, ctx: &Ctx<'_>, key: &str) -> (f64, f64) {
        let p = &model.params;
        let (mut disc2, mut disc3) = (0.0f64, 0.0f64);
        if let Some(f) = ctx.followers {
            let base = model.vocab.base_len() as u32;
            for (&id, &c2) in f.ids.iter().zip(f.counts.iter()).skip(f.lower_bound(base)) {
                if !model.vocab.word(id).starts_with(key) {
                    continue;
                }
                let slot = self.candidate(&CandidateQuery {
                    model,
                    ctx,
                    id,
                    c2: Some(c2),
                    pw: Some(0.0),
                });
                disc2 += (f64::from(c2) - p.d2).max(0.0);
                let c3 = self
                    .scratch
                    .cands
                    .get(slot)
                    .map_or(0.0, |c| f64::from(c.c3));
                disc3 += (c3 - p.d3).max(0.0);
            }
        }
        (disc2, disc3)
    }

    fn score_candidates(&mut self, model: &Model, ctx: &Ctx<'_>, query: &ScoreQuery<'_>) -> f64 {
        case_tail_into(query.typed, &mut self.scratch.tail);
        let plain = self.scratch.tail == query.key;
        let prior = if plain {
            model.params.case_prior
        } else {
            1.0 - model.params.case_prior
        };
        let mut case_mass = prior * query.mass;
        let mut score_sum = 0.0f64;
        for cand in &mut self.scratch.cands {
            if cand.id == NONE
                || blocked_by_language(
                    model,
                    &BlockedBy {
                        cand,
                        exact_id: query.exact_id,
                        language: query.active_language,
                    },
                )
            {
                continue;
            }
            let raw = chain_score(model, ctx, cand);
            let case_p = model.case_prob(
                cand.id,
                &CaseInput {
                    tail_prefix: &self.scratch.tail,
                    plain,
                    prior,
                },
            );
            case_mass += raw * (case_p - prior);
            cand.score = raw * case_p;
            score_sum += cand.score;
        }
        case_mass.max(score_sum)
    }

    fn scan_session(&mut self, model: &Model, query: &SessionQuery<'_>) -> f64 {
        if model.params.session_weight <= 0.0 {
            return 0.0;
        }
        let mut session_mass = 0.0f64;
        for &(id, count) in model.session.range(query.key, &model.vocab) {
            session_mass += self.session_row(model, &SessionRow { query, id, count });
        }
        session_mass
    }

    /// One session row: its mass unless language-blocked, recording it.
    fn session_row(&mut self, model: &Model, row: &SessionRow<'_>) -> f64 {
        let query = row.query;
        let id = row.id;
        let count = row.count;
        let known = self.scratch.stamp.get(id as usize).copied() == Some(self.scratch.epoch);
        let cache = if known {
            self.scratch
                .slot
                .get(id as usize)
                .and_then(|&slot| self.scratch.cands.get(slot as usize))
                .map_or(0.0, |c| c.cache)
        } else {
            0.0
        };
        if blocked_word(
            model,
            &super::query_helpers::BlockedQuery {
                id,
                cache,
                exact_id: query.exact_id,
                language: query.language,
            },
        ) {
            return 0.0;
        }
        if known || (model.eligible(id) && model.vocab.word(id) != query.key) {
            let at = self.candidate(&CandidateQuery {
                model,
                ctx: query.ctx,
                id,
                c2: None,
                pw: None,
            });
            if let Some(cand) = self.scratch.cands.get_mut(at) {
                cand.session = f64::from(count);
            }
        }
        f64::from(count)
    }
}
