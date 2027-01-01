//! Word ↔ id interning with lexicographic base ids.
//!
//! Ids `< base_len()` are byte-order ranks, so a prefix is one contiguous id
//! range. Words interned later get appended "overflow" ids, kept in a sorted
//! side list so prefix lookups stay binary searches;
//! [`Vocab::compacted`] folds them back into the sorted base.

use super::structures::hash_str;

const NO_ID: u32 = u32::MAX;

/// Interned words with an open-addressing string index.
#[derive(Clone)]
pub struct Vocab {
    text: String,
    ends: Vec<u32>,
    base: usize,
    /// Overflow ids sorted by word.
    overflow: Vec<u32>,
    /// Hash slots holding ids (`NO_ID` = empty).
    index: Vec<u32>,
    shift: u32,
}

impl Vocab {
    /// Vocabulary whose base is `sorted` (byte order, deduplicated).
    pub fn from_sorted<'a>(sorted: impl IntoIterator<Item = &'a str>) -> Self {
        let mut vocab = Self {
            text: String::new(),
            ends: Vec::new(),
            base: 0,
            overflow: Vec::new(),
            index: vec![NO_ID; 16],
            shift: 60,
        };
        for word in sorted {
            debug_assert!(vocab.ends.is_empty() || vocab.word(vocab.ends.len() as u32 - 1) < word);
            vocab.push(word);
        }
        vocab.base = vocab.ends.len();
        vocab
    }

    fn push(&mut self, word: &str) -> u32 {
        let id = self.ends.len() as u32;
        self.text.push_str(word);
        self.ends.push(self.text.len() as u32);
        if (self.ends.len() + 1) * 4 > self.index.len() * 3 {
            self.rehash(self.index.len() * 2);
        } else {
            let slot = self.slot(word);
            if let Some(cell) = self.index.get_mut(slot) {
                *cell = id;
            }
        }
        id
    }

    fn rehash(&mut self, slots: usize) {
        self.index = vec![NO_ID; slots];
        self.shift = 64 - slots.trailing_zeros();
        for id in 0..self.ends.len() as u32 {
            let slot = self.slot(self.word(id));
            if let Some(cell) = self.index.get_mut(slot) {
                *cell = id;
            }
        }
    }

    /// Slot holding `word`, or the empty slot where it would go.
    #[inline]
    fn slot(&self, word: &str) -> usize {
        let mask = self.index.len().saturating_sub(1);
        let mut at = ((hash_str(word) >> self.shift) as usize) & mask;
        loop {
            let Some(&id) = self.index.get(at) else {
                return at;
            };
            if id == NO_ID || self.word(id) == word {
                return at;
            }
            at = (at + 1) & mask;
        }
    }

    /// Number of words.
    pub const fn len(&self) -> usize {
        self.ends.len()
    }

    /// Number of sorted base words.
    pub const fn base_len(&self) -> usize {
        self.base
    }

    /// Number of overflow words.
    pub const fn overflow_len(&self) -> usize {
        self.overflow.len()
    }

    /// Word of `id`.
    #[inline]
    pub fn word(&self, id: u32) -> &str {
        self.try_word(id).unwrap_or("")
    }

    /// Word of `id` when it is in range and its span is valid.
    pub(crate) fn try_word(&self, id: u32) -> Option<&str> {
        let end = self.end_of(id)?;
        let start = self.start_of(id)?;
        (start <= end).then(|| self.text.get(start..end)).flatten()
    }

    fn end_of(&self, id: u32) -> Option<usize> {
        let at = usize::try_from(id).ok()?;
        usize::try_from(*self.ends.get(at)?).ok()
    }

    fn start_of(&self, id: u32) -> Option<usize> {
        if id == 0 {
            Some(0)
        } else {
            self.end_of(id - 1)
        }
    }

    /// Id of `word`.
    #[inline]
    pub fn find(&self, word: &str) -> Option<u32> {
        let id = *self.index.get(self.slot(word))?;
        (id != NO_ID).then_some(id)
    }

    /// Id of `word`, appending it to the overflow region when new. The flag
    /// is true for a new word.
    pub fn intern(&mut self, word: &str) -> (u32, bool) {
        if let Some(id) = self.find(word) {
            return (id, false);
        }
        let id = self.push(word);
        let at = self
            .overflow
            .partition_point(|&other| self.word(other) < word);
        self.overflow.insert(at, id);
        (id, true)
    }

    /// Base id range `[lo, hi)` of the words starting with `prefix`.
    pub fn base_range(&self, prefix: &str) -> (usize, usize) {
        let (mut lo, mut hi) = (0, self.base);
        while lo < hi {
            let mid = usize::midpoint(lo, hi);
            if self.word(mid as u32) < prefix {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let (mut a, mut b) = (lo, self.base);
        while a < b {
            let mid = usize::midpoint(a, b);
            if self.word(mid as u32).starts_with(prefix) {
                a = mid + 1;
            } else {
                b = mid;
            }
        }
        (lo, a)
    }

    /// Overflow ids of the words starting with `prefix`.
    pub fn overflow_range(&self, prefix: &str) -> &[u32] {
        let lo = self.overflow.partition_point(|&id| self.word(id) < prefix);
        let Some(rest) = self.overflow.get(lo..) else {
            return &[];
        };
        let len = rest.partition_point(|&id| self.word(id).starts_with(prefix));
        rest.get(..len).unwrap_or(&[])
    }

    /// This vocabulary with every word in the sorted base, plus the
    /// old-id → new-id map.
    pub fn compacted(&self) -> (Self, Vec<u32>) {
        let base_len = self.base.min(self.len());
        let mut sorted: Vec<u32> = (0..base_len as u32)
            .chain(self.overflow.iter().copied())
            .collect();
        sorted.sort_unstable_by(|&a, &b| self.word(a).cmp(self.word(b)).then_with(|| a.cmp(&b)));
        let mut remap = vec![0u32; self.len()];
        let mut next = Self::from_sorted(std::iter::empty());
        next.text.reserve(self.text.len());
        next.ends.reserve(self.len());
        for (new_id, &old) in sorted.iter().enumerate() {
            if let Ok(at) = usize::try_from(old)
                && let Some(cell) = remap.get_mut(at)
            {
                *cell = new_id as u32;
            }
            next.text.push_str(self.word(old));
            next.ends.push(next.text.len() as u32);
        }
        next.base = next.ends.len();
        next.rehash((next.len() * 4 / 3 + 1).next_power_of_two().max(16));
        (next, remap)
    }

    /// Heap bytes held by the vocabulary.
    #[cfg(test)]
    pub const fn heap_bytes(&self) -> usize {
        self.text.capacity()
            + self.ends.capacity() * 4
            + self.overflow.capacity() * 4
            + self.index.capacity() * 4
    }
}
