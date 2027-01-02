//! Data structures behind prefix-constrained ranking.
//!
//! Base word ids are lexicographic ranks, so "every word starting with
//! `prefix`" is one contiguous id range `[lo, hi)`. Range sums ([`Fenwick`]),
//! range top-k ([`MaxTree`]) and id-sorted follower lists ([`Followers`])
//! then answer prefix queries in O(log n) without per-prefix tables.

use std::hash::{BuildHasherDefault, Hasher};

/// Multiply-rotate hasher (`FxHash`) for small integer and string keys.
#[derive(Clone, Copy, Default)]
pub struct FxHasher {
    hash: u64,
}

const FX_SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

impl FxHasher {
    #[inline]
    const fn mix(&mut self, word: u64) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(FX_SEED);
    }
}

impl Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (chunks, rest) = bytes.as_chunks::<8>();
        for chunk in chunks {
            self.mix(u64::from_le_bytes(*chunk));
        }
        if !rest.is_empty() {
            let mut word = [0u8; 8];
            if let Some(dst) = word.get_mut(..rest.len()) {
                dst.copy_from_slice(rest);
            }
            self.mix(u64::from_le_bytes(word));
        }
    }

    #[inline]
    fn write_u8(&mut self, value: u8) {
        self.mix(u64::from(value));
    }

    #[inline]
    fn write_u32(&mut self, value: u32) {
        self.mix(u64::from(value));
    }

    #[inline]
    fn write_u64(&mut self, value: u64) {
        self.mix(value);
    }

    #[inline]
    fn write_usize(&mut self, value: usize) {
        self.mix(value as u64);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }
}

/// `HashMap` with [`FxHasher`].
pub type FastMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<FxHasher>>;

/// `FxHash` of a string (used by the vocabulary's open-addressing index).
#[inline]
pub fn hash_str(text: &str) -> u64 {
    let mut hasher = FxHasher::default();
    hasher.write(text.as_bytes());
    hasher.mix(text.len() as u64);
    hasher.finish()
}

/// Open-addressing hash table from `u64` keys to small `Copy` values
/// (linear probing, load ≤ 3/4, no deletion: rebuild to prune). 8 bytes of
/// key plus the value per slot instead of a boxed map entry.
#[derive(Clone)]
pub struct IdTable<V: Copy + Default> {
    keys: Vec<u64>,
    values: Vec<V>,
    shift: u32,
    len: usize,
    /// Scratch for a value reference when the table is empty; never stored.
    len_fallback: V,
}

const EMPTY_KEY: u64 = u64::MAX;

impl<V: Copy + Default> IdTable<V> {
    /// Table sized for about `capacity` entries.
    pub fn with_capacity(capacity: usize) -> Self {
        let mut slots = 16usize;
        while slots * 3 < capacity * 4 {
            slots <<= 1;
        }
        Self {
            keys: vec![EMPTY_KEY; slots],
            values: vec![V::default(); slots],
            shift: 64 - slots.trailing_zeros(),
            len: 0,
            len_fallback: V::default(),
        }
    }

    /// Number of stored keys.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Heap bytes held by the table.
    #[cfg(test)]
    pub const fn heap_bytes(&self) -> usize {
        self.keys.capacity() * 8 + self.values.capacity() * size_of::<V>()
    }

    #[inline]
    fn slot(&self, key: u64) -> Option<usize> {
        if self.keys.is_empty() {
            return None;
        }
        let mask = self.keys.len() - 1;
        let mut at = (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> self.shift) as usize & mask;
        loop {
            let stored = self.keys.get(at).copied()?;
            if stored == key || stored == EMPTY_KEY {
                return Some(at);
            }
            at = at.wrapping_add(1) & mask;
        }
    }

    /// Value stored at `key`.
    #[inline]
    pub fn get(&self, key: u64) -> Option<V> {
        let at = self.slot(key)?;
        (self.keys.get(at) == Some(&key)).then(|| self.values.get(at).copied())?
    }

    /// Mutable value at `key`, inserting `V::default()` first when absent.
    /// The flag is true when the key was inserted.
    pub fn entry(&mut self, key: u64) -> (&mut V, bool) {
        debug_assert_ne!(key, EMPTY_KEY);
        self.grow_if_needed(key);
        let Some(at) = self.slot(key) else {
            // Only an empty table reaches this: there is nowhere to insert.
            return (&mut self.len_fallback, true);
        };
        let fresh = self.keys.get(at).copied() != Some(key);
        if fresh
            && let (Some(key_slot), Some(value_slot)) =
                (self.keys.get_mut(at), self.values.get_mut(at))
        {
            *key_slot = key;
            *value_slot = V::default();
            self.len += 1;
        }
        match self.values.get_mut(at) {
            Some(value) => (value, fresh),
            None => (&mut self.len_fallback, fresh),
        }
    }

    /// Every `(key, value)` pair, in slot order.
    pub fn iter(&self) -> impl Iterator<Item = (u64, V)> + '_ {
        self.keys
            .iter()
            .zip(&self.values)
            .filter(|&(&key, _)| key != EMPTY_KEY)
            .map(|(&key, &value)| (key, value))
    }

    fn grow(&mut self) {
        let keys = std::mem::take(&mut self.keys);
        let values = std::mem::take(&mut self.values);
        let slots = keys.len().saturating_mul(2).max(16);
        self.keys = vec![EMPTY_KEY; slots];
        self.values = vec![V::default(); slots];
        self.shift = 64 - slots.trailing_zeros();
        for (key, value) in keys.into_iter().zip(values) {
            if key != EMPTY_KEY
                && let Some(at) = self.slot(key)
            {
                if let Some(slot) = self.keys.get_mut(at) {
                    *slot = key;
                }
                if let Some(slot) = self.values.get_mut(at) {
                    *slot = value;
                }
            }
        }
    }

    fn grow_if_needed(&mut self, key: u64) -> bool {
        if self.keys.is_empty() {
            self.grow();
            return true;
        }
        if self.len.saturating_add(1).saturating_mul(4) > self.keys.len().saturating_mul(3)
            && self.keys.get(self.slot(key).unwrap_or(usize::MAX)) != Some(&key)
        {
            self.grow();
            return true;
        }
        false
    }
}

/// Fenwick tree of float counts over base ids (prefix sums with point updates).
#[derive(Clone, Default)]
pub struct Fenwick {
    tree: Vec<f64>,
}

/// The lowest set bit, the step of a Fenwick tree, of an `index` above zero.
const fn lowest_bit(index: usize) -> usize {
    1 << index.trailing_zeros()
}

impl Fenwick {
    /// Build over `values` in O(n).
    pub fn new(values: impl ExactSizeIterator<Item = f64>) -> Self {
        let mut tree = Vec::with_capacity(values.len() + 1);
        tree.push(0.0);
        tree.extend(values);
        let n = tree.len() - 1;
        for i in 1..=n {
            let parent = i + lowest_bit(i);
            let Some(value) = tree.get(i).copied() else {
                continue;
            };
            if parent <= n
                && let Some(slot) = tree.get_mut(parent)
            {
                *slot += value;
            }
        }
        Self { tree }
    }

    /// Add `delta` at index `i`.
    pub fn add(&mut self, i: usize, delta: f64) {
        let mut j = i.wrapping_add(1);
        while j < self.tree.len() {
            if let Some(slot) = self.tree.get_mut(j) {
                *slot += delta;
            }
            let step = lowest_bit(j);
            if step == 0 {
                break;
            }
            j = j.wrapping_add(step);
        }
    }

    /// Sum over `[0, end)`.
    pub fn prefix(&self, end: usize) -> f64 {
        let mut sum = 0.0;
        let mut j = end;
        while j > 0 {
            sum += self.tree.get(j).copied().unwrap_or(0.0);
            let step = lowest_bit(j);
            if step == 0 {
                break;
            }
            j -= step;
        }
        sum
    }

    /// Heap bytes held by the tree.
    #[cfg(test)]
    pub const fn heap_bytes(&self) -> usize {
        self.tree.capacity() * 8
    }
}

const NO_LEAF: u32 = u32::MAX;

/// Max segment tree over base ids: point updates and top-k inside a range.
#[derive(Clone, Default)]
pub struct MaxTree {
    values: Vec<f32>,
    size: usize,
    /// Leaf id holding each subtree's max (`NO_LEAF` when empty).
    best: Vec<u32>,
}

impl MaxTree {
    /// Build over `values` in O(n).
    pub fn new(values: Vec<f32>) -> Self {
        let size = values.len().next_power_of_two().max(1);
        let mut best = vec![NO_LEAF; 2 * size];
        for i in 0..values.len() {
            if let Some(slot) = size.checked_add(i)
                && let Some(cell) = best.get_mut(slot)
            {
                *cell = i as u32;
            }
        }
        let mut tree = Self { values, size, best };
        for node in (1..size).rev() {
            tree.refresh(node);
        }
        tree
    }

    #[inline]
    fn pick(&self, a: u32, b: u32) -> u32 {
        if a == NO_LEAF {
            return b;
        }
        if b == NO_LEAF {
            return a;
        }
        let vb = self
            .values
            .get(b as usize)
            .copied()
            .unwrap_or(f32::NEG_INFINITY);
        let va = self
            .values
            .get(a as usize)
            .copied()
            .unwrap_or(f32::NEG_INFINITY);
        if vb > va { b } else { a }
    }

    fn refresh(&mut self, node: usize) {
        let (Some(&left), Some(&right)) = (
            self.best.get(node.saturating_mul(2)),
            self.best.get(node.saturating_mul(2).saturating_add(1)),
        ) else {
            return;
        };
        let picked = self.pick(left, right);
        if let Some(slot) = self.best.get_mut(node) {
            *slot = picked;
        }
    }

    /// Set leaf `i` to `value`.
    pub fn set(&mut self, i: usize, value: f32) {
        if let Some(slot) = self.values.get_mut(i) {
            *slot = value;
        } else {
            return;
        }
        if self.size == 0 {
            return;
        }
        let mut node = i.saturating_add(self.size);
        while node >= 1 {
            let current = node;
            self.refresh(current);
            if current == 1 {
                break;
            }
            node >>= 1;
        }
    }

    #[inline]
    fn key(&self, node: u32) -> f32 {
        let leaf = self.best.get(node as usize).copied().unwrap_or(NO_LEAF);
        self.values
            .get(leaf as usize)
            .copied()
            .unwrap_or(f32::NEG_INFINITY)
    }

    /// Append up to `k` ids of `[lo, hi)` to `out`, best first: best-first
    /// expansion from the O(log n) canonical nodes covering the range.
    pub fn top_k(&self, lo: usize, hi: usize, k: usize, heap: &mut Vec<u32>, out: &mut Vec<u32>) {
        if lo >= hi || k == 0 {
            return;
        }
        heap.clear();
        let (mut l, mut r) = (lo + self.size, hi + self.size);
        while l < r {
            if l & 1 == 1 {
                self.push(heap, l as u32);
                l += 1;
            }
            if r & 1 == 1 {
                r -= 1;
                self.push(heap, r as u32);
            }
            l >>= 1;
            r >>= 1;
        }
        let mut emitted = 0;
        while emitted < k {
            let Some(node) = self.pop(heap) else { break };
            if node as usize >= self.size {
                out.push(node - self.size as u32);
                emitted += 1;
            } else {
                self.push(heap, 2 * node);
                self.push(heap, 2 * node + 1);
            }
        }
    }

    fn push(&self, heap: &mut Vec<u32>, node: u32) {
        if self.best.get(node as usize).copied().unwrap_or(NO_LEAF) == NO_LEAF {
            return;
        }
        let value = self.key(node);
        let mut i = heap.len();
        heap.push(node);
        while i > 0 {
            let parent = (i - 1) / 2;
            let parent_key = heap
                .get(parent)
                .copied()
                .map_or(f32::NEG_INFINITY, |n| self.key(n));
            if parent_key >= value {
                break;
            }
            let Some(&parent_node) = heap.get(parent) else {
                break;
            };
            if let Some(slot) = heap.get_mut(i) {
                *slot = parent_node;
            }
            i = parent;
        }
        if let Some(slot) = heap.get_mut(i) {
            *slot = node;
        }
    }

    fn pop(&self, heap: &mut Vec<u32>) -> Option<u32> {
        let top = heap.first().copied()?;
        let last = heap.pop()?;
        if heap.is_empty() {
            return Some(top);
        }
        let at = self.sift_down(heap, last);
        if let Some(slot) = heap.get_mut(at) {
            *slot = last;
        }
        Some(top)
    }

    fn sift_down(&self, heap: &mut [u32], last: u32) -> usize {
        let value = self.key(last);
        let mut i: usize = 0;
        loop {
            let mut child = i.saturating_mul(2).saturating_add(1);
            if child >= heap.len() {
                break;
            }
            if child + 1 < heap.len()
                && heap.get(child + 1).copied().is_some_and(|n| {
                    self.key(n)
                        > heap
                            .get(child)
                            .copied()
                            .map_or(f32::NEG_INFINITY, |c| self.key(c))
                })
            {
                child += 1;
            }
            let child_key = heap
                .get(child)
                .copied()
                .map_or(f32::NEG_INFINITY, |n| self.key(n));
            if child_key <= value {
                break;
            }
            let Some(&child_node) = heap.get(child) else {
                break;
            };
            if let Some(slot) = heap.get_mut(i) {
                *slot = child_node;
            }
            i = child;
        }
        i
    }

    /// Heap bytes held by the tree.
    #[cfg(test)]
    pub const fn heap_bytes(&self) -> usize {
        self.values.capacity() * 4 + self.best.capacity() * 4
    }
}

/// Growable follower list of one context word, sorted by word id so a
/// prefix maps to a contiguous slice.
#[derive(Clone, Default)]
pub struct Followers {
    /// Follower word ids, ascending.
    pub ids: Vec<u32>,
    /// Weighted counts, parallel to `ids`.
    pub counts: Vec<f32>,
    /// Sum of `counts`.
    pub total: f64,
}

impl Followers {
    /// First index whose id is `>= id`.
    #[inline]
    pub fn lower_bound(&self, id: u32) -> usize {
        self.ids.partition_point(|&x| x < id)
    }

    /// Restore the parallel rows after a corrupt restore dropped counts.
    fn rebalanced(&mut self) {
        if self.counts.len() < self.ids.len() {
            self.counts.resize(self.ids.len(), 0.0);
            self.total = self.counts.iter().map(|&c| f64::from(c)).sum();
        }
    }

    /// Add `weight` to `id`; true when `id` is a new follower.
    pub fn add(&mut self, id: u32, weight: f32) -> bool {
        self.rebalanced();
        let at = self.lower_bound(id);
        self.total += f64::from(weight);
        if self.ids.get(at) == Some(&id) {
            if let Some(slot) = self.counts.get_mut(at) {
                *slot += weight;
            }
            false
        } else {
            self.ids.insert(at, id);
            self.counts.insert(at, weight);
            true
        }
    }

    /// Count of `id` (0 when absent).
    #[inline]
    pub fn count(&self, id: u32) -> f32 {
        let at = self.lower_bound(id);
        if self.ids.get(at) == Some(&id) {
            self.counts.get(at).copied().unwrap_or(0.0)
        } else {
            0.0
        }
    }

    /// Drop `id` from the list.
    pub fn remove(&mut self, id: u32) {
        self.rebalanced();
        let at = self.lower_bound(id);
        if self.ids.get(at) == Some(&id) {
            self.ids.remove(at);
            if at < self.counts.len() {
                let count = self.counts.remove(at);
                self.total -= f64::from(count);
            }
        }
    }

    /// Number of distinct followers.
    pub const fn types(&self) -> usize {
        self.ids.len()
    }

    /// Heap bytes held by the list.
    #[cfg(test)]
    pub const fn heap_bytes(&self) -> usize {
        self.ids.capacity() * 4 + self.counts.capacity() * 4
    }
}
