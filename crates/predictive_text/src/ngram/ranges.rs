//! Range aggregates over the sorted base: unigram prefix sums and top-k.
//! Split out of `model.rs` so the model stays under the method limit.

use super::structures::{Fenwick, MaxTree};

/// The two range trees over the base ids (`score` per id built by the caller).
#[derive(Clone, Default)]
pub(super) struct Ranges {
    fen: Fenwick,
    tree: MaxTree,
}

/// One counted word to fold into the trees.
pub(super) struct RangeAdd {
    pub(super) id: usize,
    pub(super) delta: f32,
    pub(super) score: f32,
    pub(super) base: usize,
}

/// A top-k query over `[lo, hi)`.
pub(super) struct TopKQuery {
    pub(super) lo: usize,
    pub(super) hi: usize,
    pub(super) k: usize,
}

impl Ranges {
    /// Rebuild both trees: prefix sums over `counts` and top-k over `scores`
    /// (one score per base id).
    pub(super) fn rebuild(&mut self, counts: &[f32], scores: Vec<f32>) {
        let base = scores.len();
        self.fen = Fenwick::new(counts.iter().take(base).copied().map(f64::from));
        self.tree = MaxTree::new(scores);
    }

    /// Unigram prefix sum over base ids `[lo, hi)`.
    #[inline]
    pub(super) fn count_sum(&self, lo: usize, hi: usize) -> f64 {
        self.fen.prefix(hi) - self.fen.prefix(lo)
    }

    /// Top-`k` base ids of `[lo, hi)` by score.
    #[inline]
    pub(super) fn top_k(&self, query: &TopKQuery, heap: &mut Vec<u32>, out: &mut Vec<u32>) {
        self.tree.top_k(query.lo, query.hi, query.k, heap, out);
    }

    /// Fold one counted base word into both trees.
    pub(super) fn add(&mut self, add: &RangeAdd) {
        if add.id < add.base {
            self.fen.add(add.id, f64::from(add.delta));
            self.tree.set(add.id, add.score);
        }
    }

    /// Heap bytes held by the trees.
    #[cfg(test)]
    pub(super) fn heap_bytes(&self) -> usize {
        self.fen.heap_bytes() + self.tree.heap_bytes()
    }
}
