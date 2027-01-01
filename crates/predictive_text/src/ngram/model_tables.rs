//! The per-id count tables and the trigram tables of the model, grouped so
//! `Model` itself stays under the field and method limits. External code
//! reaches them through `Deref`/`DerefMut` on `Model` re-exporting the
//! tables' fields (historical `model.count`, `model.pairs`, … access).

use super::{
    flags::Flags,
    model::NONE,
    ranges::Ranges,
    structures::{Followers, IdTable},
};

/// Weighted history counts and the per-id rows hygiene and followers read.
#[derive(Clone, Default)]
pub struct Counts {
    /// Weighted history count per id.
    pub(crate) count: Vec<f32>,
    /// Occurrences of the spelling in typed prompts (hygiene).
    pub(crate) raw: Vec<u32>,
    /// Web id per id (`NONE` outside the web vocabulary).
    pub(crate) web_id: Vec<u32>,
    pub(super) flags: Flags,
    /// Follower-list index per context id (`NONE` = no followers).
    pub(crate) ctx_slot: Vec<u32>,
    pub(crate) followers: Vec<Followers>,
    /// Sum of weighted counts.
    pub(crate) total: f64,
    /// Vocabulary id per web id.
    pub(crate) web_to_id: Vec<u32>,
    pub(super) ranges: Ranges,
}

/// Trigram contexts and counts.
#[derive(Clone)]
pub(crate) struct Trigrams {
    /// Trigram contexts: `u << 32 | v` → pair index.
    pub(super) pairs: IdTable<u32>,
    pub(super) pair_total: Vec<f32>,
    pub(super) pair_types: Vec<u32>,
    /// Trigram counts keyed `pair << 32 | w`.
    pub(super) tri: IdTable<f32>,
}

impl Default for Trigrams {
    fn default() -> Self {
        Self {
            pairs: IdTable::with_capacity(1024),
            pair_total: Vec::new(),
            pair_types: Vec::new(),
            tri: IdTable::with_capacity(1024),
        }
    }
}

impl Counts {
    /// Rows for a fresh vocabulary of `n` base words.
    pub(super) fn new(n: usize, web_len: usize, flags: Flags) -> Self {
        Self {
            count: vec![0.0; n],
            raw: vec![0; n],
            web_id: vec![NONE; n],
            flags,
            ctx_slot: vec![NONE; n],
            followers: Vec::new(),
            total: 0.0,
            web_to_id: vec![NONE; web_len],
            ranges: Ranges::default(),
        }
    }

    /// Heap bytes of the rows (test accounting).
    #[cfg(test)]
    pub(super) fn heap_bytes(&self) -> usize {
        self.count.capacity() * 4
            + self.raw.capacity() * 4
            + self.web_id.capacity() * 4
            + self.flags.heap_bytes()
            + self.ctx_slot.capacity() * 4
            + self.web_to_id.capacity() * 4
            + self.ranges.heap_bytes()
    }
}

impl Trigrams {
    /// Heap bytes of the trigram tables (test accounting).
    #[cfg(test)]
    pub(super) fn heap_bytes(&self) -> usize {
        self.pairs.heap_bytes()
            + self.pair_total.capacity() * 4
            + self.pair_types.capacity() * 4
            + self.tri.heap_bytes()
    }
}
