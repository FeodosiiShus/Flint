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
    model::{CaseInput, Model, NONE, plain_suffix},
    structures::Followers,
    text::{Context, Slot, case_tail_into, context_before, lowercase_into},
    web::{LineLanguage, NO_SLOT, is_russian_only_letter, is_ukrainian_only_letter},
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

/// How much of a ranked list is worth handing out.
const MAX_RANKED: usize = 8;

pub const FINISHED_WORD_FACTOR: f64 = 3.0;

/// What candidate scoring needs about the query being ranked.
struct ScoreQuery<'a> {
    key: &'a str,
    typed: &'a str,
    mass: f64,
    active_language: Option<LineLanguage>,
    exact_id: Option<u32>,
}

/// One picked word and how it was typed.
struct PickQuery<'a> {
    pick: Pick,
    typed: &'a str,
    key: &'a str,
}

/// Prefix ranges of the vocabulary and the web prior for one query.
struct MergeRanges<'a> {
    key: &'a str,
    base: (usize, usize),
    web: (usize, usize),
}

/// What the final ranking pass needs about the query.
struct RankedList<'a> {
    key: &'a str,
    exact_id: Option<u32>,
    active_language: Option<LineLanguage>,
    case_mass: f64,
    norm: f64,
}

/// Context statistics of one query.
struct Ctx<'a> {
    followers: Option<&'a Followers>,
    cv: f64,
    tv: f64,
    pair: u32,
    cuv: f64,
    tuv: f64,
    web_slot: u32,
    web_s: f64,
}

/// One scored candidate.
#[derive(Clone, Copy, Default)]
struct Candidate {
    /// Vocabulary id, or `NONE` for a word seen only earlier in this prompt.
    id: u32,
    /// Window byte span of a cache-only word.
    span: (u32, u32),
    c2: f32,
    pw: f32,
    c3: f32,
    cache: f64,
    session: f64,
    /// Case-weighted chain score `s(w)`.
    score: f64,
}

/// The word a ranking picked.
#[derive(Clone, Copy)]
pub enum Pick {
    /// A vocabulary word.
    Word(u32),
    /// A word seen only earlier in this prompt: byte span of the cache window.
    Local(u32, u32),
}

/// Query-local state reused across the prefixes of one word.
pub struct QueryState {
    /// `before` the memo was built for.
    before: String,
    version: u64,
    /// Lowercased tail of `before` scanned by the prompt-local cache;
    /// byte offsets match `before[window_at..]`.
    window: String,
    window_at: usize,
    u: String,
    v: String,
    context: Context,
    language: Option<LineLanguage>,
    finished: bool,
    token: String,
    // Scratch.
    cands: Vec<Candidate>,
    stamp: Vec<u32>,
    slot: Vec<u32>,
    epoch: u32,
    heap: Vec<u32>,
    top: Vec<u32>,
    tail: String,
    key_buf: String,
    cu: String,
    cv: String,
}

impl Default for QueryState {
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
            cands: Vec::new(),
            stamp: Vec::new(),
            slot: Vec::new(),
            epoch: 0,
            heap: Vec::new(),
            top: Vec::new(),
            tail: String::new(),
            key_buf: String::new(),
            cu: String::new(),
            cv: String::new(),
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

#[inline]
fn is_word_code(c: char) -> bool {
    c == '\'' || is_letter(c)
}

impl QueryState {
    /// Heap bytes held by the query scratch.
    #[cfg(test)]
    pub const fn heap_bytes(&self) -> usize {
        self.before.capacity()
            + self.window.capacity()
            + self.token.capacity()
            + self.cands.capacity() * size_of::<Candidate>()
            + self.stamp.capacity() * 4
            + self.slot.capacity() * 4
    }

    pub fn language(&self) -> Option<LineLanguage> {
        self.language
    }

    pub fn finished(&self) -> bool {
        self.finished
    }

    /// Prepare the per-`before` state (context, cache window) unless the memo
    /// already holds it.
    fn load(&mut self, model: &Model, before: &str) {
        if self.version == model.meta.version && self.before == before {
            return;
        }
        self.before.clear();
        self.before.push_str(before);
        self.version = model.meta.version;
        self.context = context_before(before, before.len(), &mut self.u, &mut self.v);
        let at = before.ceil_char_boundary(before.len().saturating_sub(model.params.cache_window));
        self.window_at = at;
        if model.params.cache_weight > 0.0 {
            lowercase_aligned(&before[at..], &mut self.window);
        } else {
            self.window.clear();
        }
        let line_start = before.rfind('\n').map_or(0, |at| at + 1);
        self.language = detect_language(model, &before[line_start..], &mut self.token);
        if self.stamp.len() < model.vocab.len() {
            self.stamp.resize(model.vocab.len(), 0);
            self.slot.resize(model.vocab.len(), 0);
        }
    }

    /// Completions of `prefix` after `before`, best first, with their
    /// confidence.
    pub fn complete(&mut self, model: &Model, before: &str, prefix: &str) -> Vec<Completion> {
        lowercase_into(prefix, &mut self.key_buf);
        let k_total = prefix.chars().count();
        if k_total == 0 || self.key_buf.chars().count() != k_total {
            self.language = None;
            self.finished = false;
            return Vec::new();
        }
        self.load(model, before);
        let key = std::mem::take(&mut self.key_buf);
        let ranked = self.rank(model, &key, prefix);
        let out = ranked
            .into_iter()
            .filter_map(|(pick, confidence)| {
                let suffix = self.suffix(
                    model,
                    &PickQuery {
                        pick,
                        typed: prefix,
                        key: &key,
                    },
                );
                (!suffix.is_empty()).then_some(Completion { suffix, confidence })
            })
            .collect();
        self.key_buf = key;
        out
    }

    fn suffix(&mut self, model: &Model, query: &PickQuery<'_>) -> String {
        let (pick, typed, key) = (query.pick, query.typed, query.key);
        case_tail_into(typed, &mut self.tail);
        let k = typed.chars().count();
        match pick {
            Pick::Word(id) => super::read::suffix(
                model,
                &super::read::SuffixQuery {
                    id,
                    typed,
                    tail_prefix: &self.tail,
                },
            ),
            Pick::Local(start, end) => {
                // Prefer the casing the word had where it was typed.
                let (start, end) = (
                    start as usize + self.window_at,
                    end as usize + self.window_at,
                );
                let surface = &self.before[start..end];
                let mut form = String::new();
                case_tail_into(surface, &mut form);
                if form.starts_with(self.tail.as_str()) {
                    return form.chars().skip(k).collect();
                }
                let word = &self.window[start - self.window_at..end - self.window_at];
                plain_suffix(&word[key.len().min(word.len())..], typed, k)
            }
        }
    }

    fn context_stats<'m>(&self, model: &'m Model) -> Ctx<'m> {
        let vid = model.resolve(self.context.v, &self.v);
        let followers = vid.and_then(|v| super::read::followers_of(model, v));
        let pair = match (vid, model.resolve(self.context.u, &self.u)) {
            (Some(v), Some(u)) => model
                .pairs
                .get(u64::from(u) << 32 | u64::from(v))
                .unwrap_or(NONE),
            _ => NONE,
        };
        let web_slot = match vid {
            Some(v) if model.params.web_bigram > 0.0 => super::read::web_slot_of(model, v),
            _ => NO_SLOT,
        };
        Ctx {
            followers,
            cv: followers.map_or(0.0, |f| f.total),
            tv: followers.map_or(0.0, |f| f.types() as f64),
            pair,
            cuv: if pair == NONE {
                0.0
            } else {
                f64::from(model.pair_total[pair as usize])
            },
            tuv: if pair == NONE {
                0.0
            } else {
                f64::from(model.pair_types[pair as usize])
            },
            web_slot,
            web_s: if web_slot == NO_SLOT {
                0.0
            } else {
                f64::from(model.web.covered[web_slot as usize]) * model.params.web_bigram
            },
        }
    }

    /// Push (or find) the candidate for vocabulary word `id`.
    fn candidate(
        &mut self,
        model: &Model,
        ctx: &Ctx<'_>,
        id: u32,
        c2: Option<f32>,
        pw: Option<f32>,
    ) -> usize {
        let i = id as usize;
        if self.stamp[i] == self.epoch {
            return self.slot[i] as usize;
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
        self.stamp[i] = self.epoch;
        self.slot[i] = self.cands.len() as u32;
        self.cands.push(Candidate {
            id,
            c2,
            pw,
            c3,
            ..Candidate::default()
        });
        self.cands.len() - 1
    }

    fn next_epoch(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 {
            self.stamp.fill(0);
            self.epoch = 1;
        }
        self.cands.clear();
    }

    /// Rank the completions of lowercase `key` (typed as `typed`): picks with
    /// their confidence, best first.
    fn rank(&mut self, model: &Model, key: &str, typed: &str) -> Vec<(Pick, f64)> {
        let p = &model.params;
        self.next_epoch();
        self.finished = false;
        let ctx = self.context_stats(model);
        let (lo, hi) = model.vocab.base_range(key);
        let (wlo, whi) = model.web.words.range(key);
        let blocked_p0 = self
            .language
            .map_or(0.0, |language| model.web.blocked_p0(wlo, whi, language));
        let exact_id = model.vocab.find(key).filter(|&id| model.eligible(id));
        if let Some(id) = exact_id {
            self.candidate(model, &ctx, id, None, None);
        }

        let FollowerMass {
            disc2,
            sum_pw,
            disc3,
        } = self.merge_followers(
            model,
            &ctx,
            &MergeRanges {
                key,
                base: (lo, hi),
                web: (wlo, whi),
            },
        );
        let (mut disc2, mut sum_pw, mut disc3) = (disc2, sum_pw, disc3);
        // Unigram candidates: range top-k over base ids plus every overflow
        // match.
        self.top.clear();
        let top_k = if blocked_p0 > 0.0 {
            p.top_k * 4
        } else {
            p.top_k
        };
        super::read::top_k(
            model,
            &mut super::read::TopKRange {
                lo,
                hi,
                k: top_k,
                heap: &mut self.heap,
                out: &mut self.top,
            },
        );
        for at in 0..self.top.len() {
            let id = self.top[at];
            self.candidate(model, &ctx, id, None, None);
        }
        let mut sum_c1 = super::read::count_sum(model, lo, hi);
        for &id in model.vocab.overflow_range(key) {
            sum_c1 += f64::from(model.count[id as usize]);
            self.candidate(model, &ctx, id, None, None);
        }
        // Prompt-local cache and session cache.
        let cache_mass = if p.cache_weight > 0.0 {
            self.scan_cache(model, &ctx, key)
        } else {
            0.0
        };
        let active_language = if blocked_p0 > 0.0 {
            self.language
        } else {
            None
        };
        let session_mass = self.scan_session(model, &ctx, key, exact_id, active_language);
        subtract_blocked_mass(
            model,
            &self.cands,
            active_language,
            exact_id,
            &mut sum_c1,
            &mut disc2,
            &mut disc3,
            &mut sum_pw,
        );
        let sum_p0 = (model.web.p0_cum[whi] - model.web.p0_cum[wlo] - blocked_p0).max(0.0);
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

    /// Score every candidate into a ranked list, watching the exact word.
    fn ranked_list(&mut self, model: &Model, list: &RankedList<'_>) -> Vec<(Pick, f64)> {
        let mut ranked = Vec::new();
        let exact_value = self.exact_value(model, list);
        for cand in &self.cands {
            if let Some((pick, value)) = self.candidate_value(model, cand, list) {
                ranked.push((pick, value));
            }
        }
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        self.finished = exact_value > 0.0
            && ranked
                .first()
                .is_none_or(|(_, best)| *best <= exact_value * FINISHED_WORD_FACTOR);
        if self.finished {
            return Vec::new();
        }
        ranked.truncate(MAX_RANKED);
        ranked
    }

    /// Value of one candidate for the ranked list, with its pick; `None`
    /// when it is filtered out.
    fn candidate_value(
        &self,
        model: &Model,
        cand: &Candidate,
        list: &RankedList<'_>,
    ) -> Option<(Pick, f64)> {
        let post = (list.case_mass > 0.0)
            .then_some(cand.score / list.case_mass)
            .unwrap_or(0.0);
        let value = (post
            + model.params.cache_weight * cand.cache
            + model.params.session_weight * cand.session)
            / list.norm;
        let word = match cand.id {
            NONE => self
                .window
                .get(cand.span.0 as usize..cand.span.1 as usize)
                .unwrap_or(""),
            id => model.vocab.word(id),
        };
        if word.len() == list.key.len()
            || blocked_by_language(model, cand, list.active_language, list.exact_id)
            || value <= 0.0
            || model.meta.forgotten.contains(word)
            || !offerable(model, cand)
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

    /// Value of the exact word among the candidates, if any.
    fn exact_value(&self, model: &Model, list: &RankedList<'_>) -> f64 {
        for cand in &self.cands {
            if list.exact_id == Some(cand.id)
                && !opposite_exclusive_word(model, cand.id, self.language)
            {
                let post = (list.case_mass > 0.0)
                    .then_some(cand.score / list.case_mass)
                    .unwrap_or(0.0);
                return (post
                    + model.params.cache_weight * cand.cache
                    + model.params.session_weight * cand.session)
                    / list.norm;
            }
        }
        0.0
    }

    /// Merge-join the history and web followers of `v` inside the prefix
    /// ranges of the vocabulary and the web prior.
    fn merge_followers(
        &mut self,
        model: &Model,
        ctx: &Ctx<'_>,
        ranges: &MergeRanges<'_>,
    ) -> FollowerMass {
        let key = ranges.key;
        let (lo, hi) = ranges.base;
        let (wlo, whi) = ranges.web;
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
                ctx.followers.map_or(u32::MAX, |f| f.ids[a])
            } else {
                u32::MAX
            };
            let idb = if b < b_end {
                model
                    .meta
                    .web_to_id
                    .get(model.web.follower.get(b).copied().unwrap_or(NONE) as usize)
                    .copied()
                    .unwrap_or(NONE)
            } else {
                u32::MAX
            };
            let id = ida.min(idb);
            let c2 = if ida == id {
                a += 1;
                ctx.followers.map_or(0.0, |f| f.counts[a - 1])
            } else {
                0.0
            };
            let pw = if idb == id {
                b += 1;
                model.web.prob[b - 1]
            } else {
                0.0
            };
            let at = self.candidate(model, ctx, id, Some(c2), Some(pw));
            let cand = self.cands[at];
            disc2 += (f64::from(c2) - p.d2).max(0.0);
            sum_pw += f64::from(pw);
            disc3 += (f64::from(cand.c3) - p.d3).max(0.0);
        }
        let (od2, od3) = self.overflow_followers(model, ctx, key);
        disc2 += od2;
        disc3 += od3;
        FollowerMass {
            disc2,
            sum_pw,
            disc3,
        }
    }

    /// Overflow followers are not in lexicographic id order: filter by text.
    fn overflow_followers(&mut self, model: &Model, ctx: &Ctx<'_>, key: &str) -> (f64, f64) {
        let p = &model.params;
        let (mut disc2, mut disc3) = (0.0f64, 0.0f64);
        if let Some(f) = ctx.followers {
            let base = model.vocab.base_len() as u32;
            for at in f.lower_bound(base)..f.ids.len() {
                let id = f.ids[at];
                if !model.vocab.word(id).starts_with(key) {
                    continue;
                }
                let c2 = f.counts[at];
                let slot = self.candidate(model, ctx, id, Some(c2), Some(0.0));
                disc2 += (f64::from(c2) - p.d2).max(0.0);
                disc3 += (f64::from(self.cands[slot].c3) - p.d3).max(0.0);
            }
        }
        (disc2, disc3)
    }

    fn score_candidates(&mut self, model: &Model, ctx: &Ctx<'_>, query: &ScoreQuery<'_>) -> f64 {
        case_tail_into(query.typed, &mut self.tail);
        let plain = self.tail == query.key;
        let prior = if plain {
            model.params.case_prior
        } else {
            1.0 - model.params.case_prior
        };
        let mut case_mass = prior * query.mass;
        let mut score_sum = 0.0f64;
        for cand in &mut self.cands {
            if cand.id == NONE
                || blocked_by_language(model, cand, query.active_language, query.exact_id)
            {
                continue;
            }
            let raw = chain_score(model, ctx, cand);
            let case_p = model.case_prob(
                cand.id,
                &CaseInput {
                    tail_prefix: &self.tail,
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

    fn scan_session(
        &mut self,
        model: &Model,
        ctx: &Ctx<'_>,
        key: &str,
        exact_id: Option<u32>,
        language: Option<LineLanguage>,
    ) -> f64 {
        let mut session_mass = 0.0f64;
        if model.params.session_weight > 0.0 {
            for &(id, count) in model.session.range(key, &model.vocab) {
                let known = self.stamp[id as usize] == self.epoch;
                let cache = if known {
                    self.cands[self.slot[id as usize] as usize].cache
                } else {
                    0.0
                };
                if blocked_word(model, id, cache, exact_id, language) {
                    continue;
                }
                session_mass += f64::from(count);
                if known || (model.eligible(id) && model.vocab.word(id) != key) {
                    let at = self.candidate(model, ctx, id, None, None);
                    self.cands[at].session = f64::from(count);
                }
            }
        }
        session_mass
    }

    /// Prompt-local cache: words in the window that extend `key` (or equal
    /// it), weighted `exp(−distance / D)`, ×(1 + boost) after the same
    /// previous word as the query. Returns the total weight.
    fn scan_cache(&mut self, model: &Model, ctx: &Ctx<'_>, key: &str) -> f64 {
        let p = &model.params;
        let window = std::mem::take(&mut self.window);
        let n = window.len();
        let mut mass = 0.0f64;
        let mut limit = n;
        while let Some(idx) = window[..limit].rfind(key) {
            let boundary = window[..idx]
                .chars()
                .next_back()
                .is_none_or(|c| !is_word_code(c));
            if boundary {
                let rest = &window[idx + key.len()..];
                let (mut end, next) = rest
                    .char_indices()
                    .find(|&(_, c)| !is_word_code(c))
                    .map_or((n, ' '), |(at, c)| (idx + key.len() + at, c));
                // Skip identifiers (`foo_bar`, `v2`).
                let identifier = next == '_' || next.is_ascii_digit();
                while end > idx + key.len() && window.as_bytes()[end - 1] == b'\'' {
                    end -= 1;
                }
                if !identifier {
                    let mut weight = (-((n - idx) as f64) / p.cache_decay).exp();
                    if p.cache_context_boost > 0.0 && self.context.v != Slot::None {
                        let seen = context_before(&window, idx, &mut self.cu, &mut self.cv);
                        let same =
                            seen.v == self.context.v && (seen.v != Slot::Word || self.cv == self.v);
                        if same {
                            weight *= 1.0 + p.cache_context_boost;
                        }
                    }
                    mass += weight;
                    let word = &window[idx..end];
                    if word.len() >= key.len() {
                        if let Some(id) = model.vocab.find(word) {
                            let at = self.candidate(model, ctx, id, None, None);
                            self.cands[at].cache += weight;
                        } else if word.len() > key.len() {
                            if let Some(cand) = self.cands.iter_mut().find(|c| {
                                c.id == NONE
                                    && &window[c.span.0 as usize..c.span.1 as usize] == word
                            }) {
                                cand.cache += weight;
                            } else {
                                let span = (idx as u32, end as u32);
                                self.cands.push(Candidate {
                                    id: NONE,
                                    span,
                                    cache: weight,
                                    ..Candidate::default()
                                });
                            }
                        }
                    }
                }
            }
            if idx == 0 {
                break;
            }
            limit = window.floor_char_boundary(idx + key.len() - 1);
        }
        self.window = window;
        mass
    }
}

/// `P_web(id | slot)` for vocabulary id `id`.
fn web_prob(model: &Model, slot: u32, id: u32) -> f32 {
    let wid = model.web_id[id as usize];
    if wid == NONE {
        0.0
    } else {
        model.web.prob_of(slot, wid)
    }
}

/// The chain, fed either one word's counts or prefix sums of them.
/// Prefix masses fed into one chain level.
struct ChainMass {
    c1: f64,
    p0: f64,
    pw: f64,
    disc2: f64,
    disc3: f64,
}

fn interp(model: &Model, ctx: &Ctx<'_>, mass: &ChainMass) -> f64 {
    let (c1, p0, pw, disc2, disc3) = (mass.c1, mass.p0, mass.pw, mass.disc2, mass.disc3);
    let p = &model.params;
    let p1 = (c1 + p.mu1 * p0) / (model.meta.total + p.mu1);
    let q2 = if ctx.web_slot == NO_SLOT {
        p1
    } else {
        p.web_bigram * pw + (1.0 - ctx.web_s) * p1
    };
    let p2 = if ctx.cv > 0.0 {
        (disc2 + (p.d2 * ctx.tv + p.mu2) * q2) / (ctx.cv + p.mu2)
    } else {
        q2
    };
    if ctx.cuv > 0.0 {
        (disc3 + (p.d3 * ctx.tuv + p.mu3) * p2) / (ctx.cuv + p.mu3)
    } else {
        p2
    }
}

fn detect_language(model: &Model, line: &str, token: &mut String) -> Option<LineLanguage> {
    let (mut russian, mut ukrainian) = (0usize, 0usize);
    let mut start = None;
    let (mut token_russian_letter, mut token_ukrainian_letter) = (false, false);
    for (at, letter) in line
        .char_indices()
        .chain(std::iter::once((line.len(), ' ')))
    {
        if is_word_code(letter) {
            if start.is_none() {
                start = Some(at);
                token_russian_letter = false;
                token_ukrainian_letter = false;
            }
            if is_russian_only_letter(letter) {
                token_russian_letter = true;
            } else if is_ukrainian_only_letter(letter) {
                token_ukrainian_letter = true;
            }
            continue;
        }
        let Some(word_start) = start.take() else {
            continue;
        };
        let word = line[word_start..at].trim_matches('\'');
        if word.is_empty() {
            continue;
        }
        match (token_russian_letter, token_ukrainian_letter) {
            (true, false) => russian += 2,
            (false, true) => ukrainian += 2,
            (true, true) => {}
            (false, false) => {
                lowercase_into(word, token);
                if let Some(id) = model.vocab.find(token) {
                    let web_id = model.web_id[id as usize];
                    if web_id != NONE && model.web.is_ukrainian_only(web_id as usize) {
                        ukrainian += 2;
                    } else if web_id != NONE && model.web.is_russian_only(web_id as usize) {
                        russian += 1;
                    }
                }
            }
        }
    }
    if russian > ukrainian {
        Some(LineLanguage::Russian)
    } else if ukrainian > russian {
        Some(LineLanguage::Ukrainian)
    } else {
        None
    }
}

pub fn opposite_exclusive_word(model: &Model, id: u32, language: Option<LineLanguage>) -> bool {
    let Some(language) = language else {
        return false;
    };
    let web_id = model.web_id[id as usize];
    if web_id != NONE {
        return match language {
            LineLanguage::Russian => model.web.is_ukrainian_only(web_id as usize),
            LineLanguage::Ukrainian => model.web.is_russian_only(web_id as usize),
        };
    }
    let word = model.vocab.word(id);
    match language {
        LineLanguage::Russian => word.chars().any(is_ukrainian_only_letter),
        LineLanguage::Ukrainian => word.chars().any(is_russian_only_letter),
    }
}

fn blocked_word(
    model: &Model,
    id: u32,
    cache: f64,
    exact_id: Option<u32>,
    language: Option<LineLanguage>,
) -> bool {
    if id == NONE || cache > 0.0 || Some(id) == exact_id {
        return false;
    }
    opposite_exclusive_word(model, id, language)
}

/// Hygiene: misspellings and one-off junk are never offered unless
/// they were typed earlier in this prompt.
fn offerable(model: &Model, cand: &Candidate) -> bool {
    cand.id == NONE || cand.cache != 0.0 || model.eligible(cand.id)
}

fn blocked_by_language(
    model: &Model,
    cand: &Candidate,
    language: Option<LineLanguage>,
    exact_id: Option<u32>,
) -> bool {
    blocked_word(model, cand.id, cand.cache, exact_id, language)
}

fn subtract_blocked_mass(
    model: &Model,
    cands: &[Candidate],
    language: Option<LineLanguage>,
    exact_id: Option<u32>,
    sum_c1: &mut f64,
    disc2: &mut f64,
    disc3: &mut f64,
    sum_pw: &mut f64,
) {
    if language.is_none() {
        return;
    }
    for cand in cands {
        if blocked_by_language(model, cand, language, exact_id) {
            *sum_c1 -= f64::from(model.count[cand.id as usize]);
            *disc2 -= (f64::from(cand.c2) - model.params.d2).max(0.0);
            *disc3 -= (f64::from(cand.c3) - model.params.d3).max(0.0);
            *sum_pw -= f64::from(cand.pw);
        }
    }
    *sum_c1 = sum_c1.max(0.0);
    *disc2 = disc2.max(0.0);
    *disc3 = disc3.max(0.0);
    *sum_pw = sum_pw.max(0.0);
}

fn chain_score(model: &Model, ctx: &Ctx<'_>, cand: &Candidate) -> f64 {
    let p = &model.params;
    interp(
        model,
        ctx,
        &ChainMass {
            c1: f64::from(
                model
                    .counts
                    .count
                    .get(cand.id as usize)
                    .copied()
                    .unwrap_or(0.0),
            ),
            p0: model.p0(cand.id),
            pw: f64::from(cand.pw),
            disc2: (f64::from(cand.c2) - p.d2).max(0.0),
            disc3: (f64::from(cand.c3) - p.d3).max(0.0),
        },
    )
}
