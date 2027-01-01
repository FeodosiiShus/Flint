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

pub use super::case_tails::{CaseInput, plain_suffix};
pub use super::flags::FORGOTTEN;
pub use super::model_tables::Counts;
use super::{
    case_tails::{CaseProb, CaseTails, SuffixQuery},
    flags::{Flags, PROFANE, SHADOWED, TRUSTED},
    learn,
    model_tables::Trigrams,
    session::Session,
    structures::Followers,
    text::{BOS, Slot},
    vocab::Vocab,
    web::{NO_SLOT, WebPrior},
};
use crate::profanity;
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

/// No id / no slot.
pub const NONE: u32 = u32::MAX;
/// Words shorter than this (in characters) are never folded or shadowed.
pub(super) const HYGIENE_MIN_CHARS: usize = 5;
/// Overflow size that triggers folding new words into the sorted base.
pub(super) const COMPACT_AT: usize = 4096;

/// One counted trigram occurrence.
pub(super) struct PairEvent {
    pub(super) u: u32,
    pub(super) v: u32,
    pub(super) w: u32,
    pub(super) weight: f32,
}

/// Learning scratch and seen case tails, kept together off `Model`.
#[derive(Default)]
pub(super) struct LearnState {
    /// Non-plain case tails (`aPI`, `pRs`) per id with counts.
    pub(super) tails: CaseTails,
    pub(super) scratch: LearnScratch,
}

/// The learned model plus its static web prior.
pub struct Model {
    pub params: Params,
    pub web: &'static WebPrior,
    pub vocab: Vocab,
    pub counts: Counts,
    pub(super) trigrams: Trigrams,
    pub(super) learn_state: LearnState,
    pub session: Session,
    /// Id of the sentence-start pseudo-word.
    pub bos: u32,
    /// Lowercase words the user removed.
    pub forgotten: BTreeSet<String>,
    /// Bumped by every learned-state change (invalidates query memos).
    pub version: u64,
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
        let mut counts = Counts::new(n, web.len(), Flags::new(flags));
        counts.web_id = web_id;
        counts.web_to_id = web_to_id;
        let mut model = Self {
            params,
            web,
            vocab,
            counts,
            trigrams: Trigrams::default(),
            learn_state: LearnState::default(),
            session: Session::default(),
            bos,
            forgotten: BTreeSet::new(),
            version: 0,
        };
        model.rebuild_ranges();
        model
    }

    /// Web unigram share of `id`.
    #[inline]
    pub fn p0(&self, id: u32) -> f64 {
        let Some(&wid) = self.counts.web_id.get(id as usize) else {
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

    /// Rebuild the range trees over the sorted base.
    pub fn rebuild_ranges(&mut self) {
        let base = self.vocab.base_len();
        let mu1 = self.params.mu1;
        let scores = self
            .counts
            .count
            .iter()
            .take(base)
            .enumerate()
            .map(|(i, &count)| (f64::from(count) + mu1 * self.p0(i as u32)) as f32)
            .collect();
        let Model { counts, .. } = self;
        let Counts { count, ranges, .. } = counts;
        ranges.rebuild(count, scores);
    }

    #[cfg(test)]
    #[inline]
    pub fn trusted(&self, id: u32) -> bool {
        self.counts.flags.has(id, TRUSTED)
    }

    /// May `id` be suggested? Real spellings always; habitual slips never;
    /// words unknown to the web need `min_count` typed occurrences.
    #[inline]
    pub fn eligible(&self, id: u32) -> bool {
        let Some(flags) = self.counts.flags.get(id) else {
            return false;
        };
        let raw = self.counts.raw.get(id as usize).copied().unwrap_or(0);
        if flags & FORGOTTEN != 0 || (flags & PROFANE != 0 && raw == 0) {
            return false;
        }
        flags & TRUSTED != 0
            || (flags & SHADOWED == 0
                && (self
                    .counts
                    .web_id
                    .get(id as usize)
                    .is_some_and(|&wid| wid != NONE)
                    || raw >= self.params.min_count))
    }

    /// Resolve a context slot to an id (words must already be known).
    pub fn resolve(&self, slot: Slot, word: &str) -> Option<u32> {
        match slot {
            Slot::None => None,
            Slot::Bos => Some(self.bos),
            Slot::Word => self.vocab.find(word),
        }
    }

    /// Refill the session cache from restored prompts (oldest first).
    pub fn restore_session(&mut self, prompts: Vec<Vec<u32>>) {
        let mut session = Session::default();
        for prompt in prompts {
            session.push(prompt, self.params.session_prompts, &self.vocab);
        }
        self.session = session;
    }

    /// Learn one submitted prompt. `safe` is `prompt` with everything that
    /// must not be stored blanked out, byte for byte (see `secrets::redact`).
    pub fn learn(&mut self, prompt: &str, safe: &str) {
        learn::learn_inner(self, prompt, safe);
    }

    /// Recompute every hygiene flag (after a restore).
    pub fn sweep_hygiene(&mut self) {
        learn::sweep_hygiene_inner(self);
    }

    /// Remove everything learned about `word` (lowercase) and never offer it
    /// again.
    pub fn forget(&mut self, word: &str) {
        super::maintenance::forget_model(self, word);
    }

    /// Words forgotten in an earlier run; their counts were already removed.
    pub fn restore_forgotten(&mut self, words: &[&str]) {
        super::maintenance::restore_forgotten_model(self, words);
    }

    /// Drop trigrams seen only in pastes (weighted count below 1).
    pub fn prune_trigrams(&mut self) {
        super::maintenance::prune_trigrams_model(self);
    }

    /// P(typed case tail | word): share of the word's occurrences whose tail
    /// is compatible with how the prefix was typed, smoothed toward `prior`.
    pub fn case_prob(&self, id: u32, input: &CaseInput<'_>) -> f64 {
        let count = self.counts.count.get(id as usize).copied().unwrap_or(0.0);
        self.learn_state.tails.prob(&CaseProb {
            id,
            count,
            strength: self.params.case_strength,
            input,
        })
    }

    /// Surface suffix of `id` after `typed`: the most frequent seen form
    /// compatible with the typed case, else the lowercase rest (uppercased
    /// when the prefix is ALLCAPS).
    pub fn suffix(&self, id: u32, typed: &str, tail_prefix: &str) -> String {
        // An unknown id has no surface to finish.
        if (id as usize) >= self.vocab.len() {
            return String::new();
        }
        let word = self.vocab.word(id);
        let count = self.counts.count.get(id as usize).copied().unwrap_or(0.0);
        self.learn_state.tails.suffix(&SuffixQuery {
            word,
            id,
            typed,
            tail_prefix,
            count,
        })
    }

    /// Nothing has been learned yet.
    pub fn is_empty(&self) -> bool {
        self.counts.total <= 0.0
    }

    /// Whether the user's own use or a dictionary makes `word` (lowercase) a
    /// word that needs no correction.
    pub fn knows(&self, word: &str) -> bool {
        let typed = self.vocab.find(word).is_some_and(|id| {
            !self.counts.flags.has(id, SHADOWED)
                && self
                    .counts
                    .raw
                    .get(id as usize)
                    .is_some_and(|&raw| raw >= self.params.min_count)
        });
        typed || self.web.is_dictionary(word)
    }

    /// Heap bytes held by the model (static web prior excluded).
    #[cfg(test)]
    pub fn heap_bytes(&self) -> usize {
        let followers: usize = self
            .counts
            .followers
            .iter()
            .map(|f| f.heap_bytes() + size_of::<Followers>())
            .sum();
        self.counts.heap_bytes()
            + self.vocab.heap_bytes()
            + followers
            + self.trigrams.heap_bytes()
            + self.learn_state.tails.heap_bytes()
    }
}

/// Resolve the static context stats of a context id for `rank`.
impl Model {
    /// Follower list of context `v`.
    #[inline]
    pub fn followers_of(&self, v: u32) -> Option<&Followers> {
        let slot = self.counts.ctx_slot.get(v as usize).copied()?;
        (slot != NONE)
            .then(|| self.counts.followers.get(slot as usize))
            .flatten()
    }

    /// Web bigram slot of context `v`.
    #[inline]
    pub fn web_slot_of(&self, v: u32) -> u32 {
        if v == self.bos {
            return self.web.slot(self.web.len());
        }
        let Some(&wid) = self.counts.web_id.get(v as usize) else {
            return NO_SLOT;
        };
        if wid == NONE || (wid as usize) >= self.web.len() {
            NO_SLOT
        } else {
            self.web.slot(wid as usize)
        }
    }
}
