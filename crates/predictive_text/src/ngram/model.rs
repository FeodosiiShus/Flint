//! Counts, the interpolated chain, hygiene state, and learning.
//!
//! Probability chain (interpolated absolute discounting; `mu` adds a
//! Dirichlet-style floor so tiny contexts don't trust one observation):
//!
//! ```text
//! p0(w)      = web unigram share                                  (static)
//! p1(w)      = (c(w) + mu1·p0(w)) / (N + mu1)                      personal unigram, web prior
//! q2(w|v)    = λw·pw(w|v) + (1 − λw·S(v))·p1(w)                    web bigram prior, S = covered mass
//! p2(w|v)    = (max(c(vw) − d2, 0) + (d2·T(v) + mu2)·q2) / (c(v) + mu2)
//! p3(w|u,v)  = (max(c(uvw) − d3, 0) + (d3·T(uv) + mu3)·p2) / (c(uv) + mu3)
//! ```
//!
//! Every level is linear in its lower level, so the mass of all words under a
//! prefix follows the same recursion from range sums, and the posterior of the
//! best candidate among every prefix match is exact up to the case channel.
#![allow(
    clippy::suboptimal_flops,
    reason = "`mul_add` is a slow libm call on x86-64 without FMA"
)]

pub use super::session::Session;

use super::{
    structures::{FastMap, Fenwick, Followers, IdTable, MaxTree},
    text::{BOS, Slot},
    vocab::Vocab,
    web::WebPrior,
};
use crate::{profanity, prose};
use std::collections::BTreeSet;

/// Tuning knobs of the n-gram engine. [`Params::default`] is the operating
/// point tuned on the research `dev` split.
#[derive(Clone, Debug)]
pub struct Params {
    /// Weight of prompts that don't look typed (pastes, logs, long dumps).
    pub paste_weight: f32,
    /// Dirichlet strength of the web unigram prior (in history tokens).
    pub mu1: f64,
    /// Bigram discount.
    pub d2: f64,
    /// Bigram floor.
    pub mu2: f64,
    /// Trigram discount.
    pub d3: f64,
    /// Trigram floor.
    pub mu3: f64,
    /// Weight of the web bigram prior (0 disables it).
    pub web_bigram: f64,
    /// Unigram candidates pulled from the range top-k tree.
    pub top_k: usize,
    /// Occurrences in typed prompts before a word outside the web vocabulary
    /// and the dictionary is suggested.
    pub min_count: u32,
    /// Fold rare misspellings into a real edit-distance-1 neighbour.
    pub canonicalize: bool,
    /// Below this many occurrences a misspelling may fold into a web word.
    pub canon_max_count: u32,
    /// A personal neighbour must be typed this many times as often to absorb a
    /// spelling.
    pub canon_ratio: u32,
    /// Prior that a word is typed with plain (lowercase) casing.
    pub case_prior: f64,
    /// Pseudo-count of the case prior.
    pub case_strength: f64,
    /// Prompt-local cache weight λ (0 disables it).
    pub cache_weight: f64,
    /// Distance (bytes) at which a prompt-local occurrence weighs 1/e.
    pub cache_decay: f64,
    /// Extra cache weight (×(1 + boost)) after the same previous word.
    pub cache_context_boost: f64,
    /// Bytes of the text before the cursor the prompt-local cache scans.
    pub cache_window: usize,
    /// Session cache weight σ per occurrence (0 disables it).
    pub session_weight: f64,
    /// Recent prompts in the session cache.
    pub session_prompts: usize,
    /// Show threshold τ: the minimum confidence of a ghost, at every prefix
    /// length.
    pub show_threshold: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            paste_weight: 0.25,
            mu1: 10_000.0,
            d2: 0.9,
            mu2: 2.0,
            d3: 0.9,
            mu3: 2.0,
            web_bigram: 1.0,
            top_k: 6,
            min_count: 2,
            canonicalize: true,
            canon_max_count: 3,
            canon_ratio: 3,
            case_prior: 0.97,
            case_strength: 2.0,
            cache_weight: 0.5,
            cache_decay: 500.0,
            cache_context_boost: 4.0,
            cache_window: 4000,
            session_weight: 0.02,
            session_prompts: 20,
            show_threshold: 0.15,
        }
    }
}

/// Flag: a real spelling (dictionary or frequent web word).
pub(super) const TRUSTED: u8 = 1;
/// Flag: a habitual slip of a real word the user types; never suggested.
pub(super) const SHADOWED: u8 = 2;
/// Flag: some misspelling in the vocabulary is one slip away from this word.
pub(super) const WATCH: u8 = 4;
/// Flag: the user asked never to be offered this word.
pub const FORGOTTEN: u8 = 8;
/// Flag: an obscenity; only offered once the user has typed it.
pub(super) const PROFANE: u8 = 16;

/// No id / no slot.
pub const NONE: u32 = u32::MAX;

/// Set `flag` in the row for `id`, when the row exists.
pub(super) fn or_flag(flags: &mut [u8], id: u32, flag: u8) {
    if let Some(row) = flags.get_mut(id as usize) {
        *row |= flag;
    }
}

/// Clear `flag` in the row for `id`, when the row exists.
pub(super) fn and_flag(flags: &mut [u8], id: u32, flag: u8) {
    if let Some(row) = flags.get_mut(id as usize) {
        *row &= flag;
    }
}

/// One counted word occurrence while learning.
pub(super) struct LearnEvent<'a> {
    pub(super) u: Option<u32>,
    pub(super) v: Option<u32>,
    pub(super) surface: &'a str,
    pub(super) w: u32,
    pub(super) weight: f32,
}
/// Words shorter than this (in characters) are never folded or shadowed.
/// Overflow size that triggers folding new words into the sorted base.
const COMPACT_AT: usize = 4096;

/// Per-id rows that grow together: counts, typed occurrences, flags,
/// web ids, and seen case tails, plus the context tables they index.
pub struct Counts {
    /// Weighted history count per id.
    pub count: Vec<f32>,
    /// Occurrences of the spelling in typed prompts (hygiene).
    pub raw: Vec<u32>,
    /// Web id per id (`NONE` outside the web vocabulary).
    pub web_id: Vec<u32>,
    pub(super) flags: Vec<u8>,
    /// Non-plain case tails (`aPI`, `pRs`) per id with counts.
    pub tails: FastMap<u32, Vec<(Box<str>, f32)>>,
    pub(super) ctx: Contexts,
}

impl Counts {
    fn new(n: usize, web_id: Vec<u32>, flags: Vec<u8>) -> Self {
        Self {
            count: vec![0.0; n],
            raw: vec![0; n],
            web_id,
            flags,
            tails: FastMap::default(),
            ctx: Contexts::new(n),
        }
    }
}

impl std::ops::Deref for Counts {
    type Target = Contexts;

    fn deref(&self) -> &Contexts {
        &self.ctx
    }
}

impl std::ops::DerefMut for Counts {
    fn deref_mut(&mut self) -> &mut Contexts {
        &mut self.ctx
    }
}

/// Bigram followers and trigram tables: what per-context learning adds.
pub struct Contexts {
    /// Follower-list index per context id (`NONE` = no followers).
    pub ctx_slot: Vec<u32>,
    pub followers: Vec<Followers>,
    /// Trigram contexts: `u << 32 | v` → pair index.
    pub pairs: IdTable<u32>,
    pub pair_total: Vec<f32>,
    pub pair_types: Vec<u32>,
    /// Trigram counts keyed `pair << 32 | w`.
    pub tri: IdTable<f32>,
    pub(super) ranges: Ranges,
}

impl Contexts {
    fn new(n: usize) -> Self {
        Self {
            ctx_slot: vec![NONE; n],
            followers: Vec::new(),
            pairs: IdTable::with_capacity(1024),
            pair_total: Vec::new(),
            pair_types: Vec::new(),
            tri: IdTable::with_capacity(1024),
            ranges: Ranges {
                fen: Fenwick::default(),
                tree: MaxTree::default(),
            },
        }
    }
}

impl std::ops::Deref for Contexts {
    type Target = Ranges;

    fn deref(&self) -> &Ranges {
        &self.ranges
    }
}

impl std::ops::DerefMut for Contexts {
    fn deref_mut(&mut self) -> &mut Ranges {
        &mut self.ranges
    }
}

/// The two range indexes over the sorted base: prefix sums and top-k.
pub struct Ranges {
    pub(super) fen: Fenwick,
    pub(super) tree: MaxTree,
}

impl std::ops::Deref for Model {
    type Target = Counts;

    fn deref(&self) -> &Counts {
        &self.counts
    }
}

impl std::ops::DerefMut for Model {
    fn deref_mut(&mut self) -> &mut Counts {
        &mut self.counts
    }
}

/// The learned model plus its static web prior.
pub struct Model {
    pub params: Params,
    pub web: &'static WebPrior,
    pub vocab: Vocab,
    pub(super) counts: Counts,
    pub session: Session,
    pub meta: Meta,
}

/// Scalar model state that is not per-id.
pub struct Meta {
    /// Sum of weighted counts.
    pub total: f64,
    /// Vocabulary id per web id.
    pub web_to_id: Vec<u32>,
    /// Id of the sentence-start pseudo-word.
    pub bos: u32,
    /// Lowercase words the user removed.
    pub forgotten: BTreeSet<String>,
    /// Bumped by every learned-state change (invalidates query memos).
    pub version: u64,
    pub(super) scratch: LearnScratch,
}
#[derive(Default)]
pub(super) struct LearnScratch {
    pub(super) chars: Vec<char>,
    pub(super) buf: String,
    pub(super) found: Vec<u32>,
    pub(super) u: String,
    pub(super) v: String,
    pub(super) word: String,
    pub(super) tail: String,
    /// Spellings folded in the current prompt: original id → canonical id.
    pub(super) folds: Vec<(u32, u32)>,
}

/// What every word of one prompt shares while learning.
pub(super) struct LearnCtx<'a> {
    pub(super) safe: &'a str,
    pub(super) learnable: bool,
    pub(super) weight: f32,
}

/// What a case query asks about one word. `prior` is the matching entry of
/// [`Params::case_prior`] (or its complement); `plain` says the typed tail
/// is the lowercase key itself.
pub struct CaseInput<'a> {
    pub tail_prefix: &'a str,
    pub plain: bool,
    pub prior: f64,
}

/// One counted trigram occurrence.
pub(super) struct PairEvent {
    pub(super) u: u32,
    pub(super) v: u32,
    pub(super) w: u32,
    pub(super) weight: f32,
}

/// Merge the web words with `extra` into the sorted base.
fn merged_vocab(web: &'static WebPrior, mut extra: Vec<&str>) -> Vocab {
    extra.push(BOS);
    extra.retain(|word| web.words.find(word).is_none());
    extra.sort_unstable();
    extra.dedup();
    let mut web_words = (0..web.len()).map(|i| web.words.get(i)).peekable();
    let mut extra_words = extra.into_iter().peekable();
    let merged = std::iter::from_fn(|| match (web_words.peek(), extra_words.peek()) {
        (Some(a), Some(b)) if b < a => extra_words.next(),
        (Some(_), _) => web_words.next(),
        (None, _) => extra_words.next(),
    });
    Vocab::from_sorted(merged)
}

/// What [`mark_flags`] needs about the base being built.
struct FlagMark<'a> {
    vocab: &'a Vocab,
    web: &'a WebPrior,
    web_id: &'a [u32],
}

/// Hygiene flags per base id: trusted spellings and obscenities.
fn mark_flags(mark: &FlagMark<'_>, flags: &mut [u8]) {
    for ((id, &wid), flag) in (0u32..).zip(mark.web_id.iter()).zip(flags.iter_mut()) {
        let word = mark.vocab.word(id);
        let web_ref = (wid != NONE).then_some(wid as usize);
        if mark.web.trusted(word, web_ref) {
            *flag = TRUSTED;
        }
        if profanity::is_profane(word) {
            *flag |= PROFANE;
        }
    }
}

impl Model {
    /// Fresh model: the web vocabulary plus the sentence-start word.
    pub fn new(params: Params, web: &'static WebPrior) -> Self {
        Self::with_words(params, web, Vec::new())
    }

    /// Model with no learned state whose sorted base holds the web
    /// vocabulary, the sentence-start word, and `extra` (any order, repeats
    /// allowed).
    pub fn with_words(params: Params, web: &'static WebPrior, extra: Vec<&str>) -> Self {
        let vocab = merged_vocab(web, extra);
        let n = vocab.len();
        let mut web_id = vec![NONE; n];
        let mut web_to_id = vec![NONE; web.len()];
        let mut flags = vec![0u8; n];
        for (w, slot) in web_to_id.iter_mut().enumerate() {
            if let Some(id) = vocab.find(web.words.get(w)) {
                *slot = id;
                if let Some(row) = web_id.get_mut(id as usize) {
                    *row = w as u32;
                }
            }
        }
        mark_flags(
            &FlagMark {
                vocab: &vocab,
                web,
                web_id: &web_id,
            },
            &mut flags,
        );
        let bos = vocab.find(BOS).unwrap_or(NONE);
        let mut model = Self {
            params,
            web,
            vocab,
            counts: Counts::new(n, web_id, flags),
            session: Session::default(),
            meta: Meta {
                total: 0.0,
                web_to_id,
                bos,
                forgotten: BTreeSet::new(),
                version: 0,
                scratch: LearnScratch::default(),
            },
        };
        model.rebuild_ranges();
        model
    }

    /// Web unigram share of `id`.
    #[inline]
    pub fn p0(&self, id: u32) -> f64 {
        let Some(&wid) = self.web_id.get(id as usize) else {
            return 0.0;
        };
        if wid == NONE {
            0.0
        } else {
            self.web
                .p0
                .get(wid as usize)
                .copied()
                .map_or(0.0, f64::from)
        }
    }

    /// Rebuild the Fenwick and max trees over the sorted base.
    pub fn rebuild_ranges(&mut self) {
        let base = self.vocab.base_len();
        self.fen = Fenwick::new(self.count.iter().take(base).copied().map(f64::from));
        let mu1 = self.params.mu1;
        let scores = self
            .count
            .iter()
            .take(base)
            .enumerate()
            .map(|(i, &count)| (f64::from(count) + mu1 * self.p0(i as u32)) as f32)
            .collect();
        self.tree = MaxTree::new(scores);
    }

    #[inline]
    pub fn trusted(&self, id: u32) -> bool {
        self.flags
            .get(id as usize)
            .is_some_and(|&flags| flags & TRUSTED != 0)
    }

    /// May `id` be suggested? Real spellings always; habitual slips never;
    /// words unknown to the web need `min_count` typed occurrences.
    #[inline]
    pub fn eligible(&self, id: u32) -> bool {
        let Some(&flags) = self.flags.get(id as usize) else {
            return false;
        };
        let raw = self.raw.get(id as usize).copied().unwrap_or(0);
        if flags & FORGOTTEN != 0 || (flags & PROFANE != 0 && raw == 0) {
            return false;
        }
        flags & TRUSTED != 0
            || (flags & SHADOWED == 0
                && (self.web_id.get(id as usize).is_some_and(|&wid| wid != NONE)
                    || raw >= self.params.min_count))
    }

    /// Resolve a context slot to an id (words must already be known).
    pub fn resolve(&self, slot: Slot, word: &str) -> Option<u32> {
        match slot {
            Slot::None => None,
            Slot::Bos => Some(self.meta.bos),
            Slot::Word => self.vocab.find(word),
        }
    }

    pub(super) fn intern(&mut self, word: &str) -> u32 {
        let (id, fresh) = self.vocab.intern(word);
        if fresh {
            let trusted = self.web.trusted(word, None);
            let mut flags = if trusted { TRUSTED } else { 0 };
            if profanity::is_profane(word) {
                flags |= PROFANE;
            }
            if self.meta.forgotten.contains(word) {
                flags |= FORGOTTEN;
            }
            self.count.push(0.0);
            self.raw.push(0);
            self.web_id.push(NONE);
            self.flags.push(flags);
            self.ctx_slot.push(NONE);
            super::learn::link_slips(self, id);
        }
        id
    }

    /// Refill the session cache from restored prompts (oldest first).
    pub fn restore_session(&mut self, prompts: Vec<Vec<u32>>) {
        let mut session = Session::default();
        for prompt in prompts {
            session.push(prompt, self.params.session_prompts, &self.vocab);
        }
        self.session = session;
    }

    /// Recompute every hygiene flag (after a restore).
    pub fn sweep_hygiene(&mut self) {
        super::learn::sweep_hygiene(self);
    }

    /// Learn one submitted prompt. `safe` is `prompt` with everything that
    /// must not be stored blanked out, byte for byte (see `secrets::redact`).
    pub fn learn(&mut self, prompt: &str, safe: &str) {
        self.meta.version += 1;
        let words = prose::prose_words(safe);
        if words.is_empty() {
            return;
        }
        let typed = prose::is_typed_like(prompt);
        let learnable = typed || prose::is_learnable(prompt);
        let weight = if typed { 1.0 } else { self.params.paste_weight };
        if weight <= 0.0 {
            return;
        }
        self.meta.scratch.folds.clear();
        let ctx = LearnCtx {
            safe,
            learnable,
            weight,
        };
        let mut session = Vec::new();
        for word in &words {
            super::learn::learn_word(
                self,
                &mut super::learn::LearnStep {
                    ctx: &ctx,
                    word,
                    session: &mut session,
                },
            );
        }
        if learnable {
            let capacity = self.params.session_prompts;
            let mut current = std::mem::take(&mut self.session);
            current.push(session, capacity, &self.vocab);
            self.session = current;
        }
        if self.vocab.overflow_len() >= COMPACT_AT {
            self.compact();
        }
    }

    /// P(typed case tail | word): share of the word's occurrences whose tail
    /// is compatible with how the prefix was typed, smoothed toward `prior`.
    pub fn case_prob(&self, id: u32, input: &CaseInput<'_>) -> f64 {
        let count = self.count.get(id as usize).copied().map_or(0.0, f64::from);
        let mut other = 0.0f64;
        let mut compatible = 0.0f64;
        if let Some(tails) = self.tails.get(&id) {
            for (tail, n) in tails {
                other += f64::from(*n);
                if tail.starts_with(input.tail_prefix) {
                    compatible += f64::from(*n);
                }
            }
        }
        if input.plain {
            compatible += count - other;
        }
        let a = self.params.case_strength;
        (compatible + a * input.prior) / (count + a)
    }

    /// Nothing has been learned yet.
    pub fn is_empty(&self) -> bool {
        self.meta.total <= 0.0
    }

    /// Whether the user's own use or a dictionary makes `word` (lowercase) a
    /// word that needs no correction.
    pub fn knows(&self, word: &str) -> bool {
        let typed = self.vocab.find(word).is_some_and(|id| {
            self.flags
                .get(id as usize)
                .is_some_and(|&flags| flags & SHADOWED == 0)
                && self
                    .raw
                    .get(id as usize)
                    .is_some_and(|&raw| raw >= self.params.min_count)
        });
        typed || self.web.is_dictionary(word)
    }
}

/// Lowercase remainder `rest` of a word after `typed` (`k` characters),
/// uppercased when the typed prefix is ALLCAPS.
pub fn plain_suffix(rest: &str, typed: &str, k: usize) -> String {
    if k >= 2 && typed.chars().any(char::is_alphabetic) && !typed.chars().any(char::is_lowercase) {
        rest.to_uppercase()
    } else {
        rest.to_owned()
    }
}
