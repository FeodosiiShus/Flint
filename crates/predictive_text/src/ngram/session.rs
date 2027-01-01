//! Recent-prompt word counts (a topic cache).

use super::{model::NONE, structures::FastMap, vocab::Vocab};

/// Recent-prompt word counts (a topic cache).
#[derive(Clone, Default)]
pub struct Session {
    /// Word ids of each recent prompt, oldest first.
    pub prompts: std::collections::VecDeque<Vec<u32>>,
    counts: FastMap<u32, u32>,
    /// `(id, count)` sorted by word.
    sorted: Vec<(u32, u32)>,
}

impl Session {
    pub(super) fn push(&mut self, words: Vec<u32>, capacity: usize, vocab: &Vocab) {
        if capacity == 0 {
            return;
        }
        // Ids restored from a snapshot fit the vocabulary they were saved
        // with; drop any that don't fit this one instead of keeping them
        // for the next lookup.
        let words: Vec<u32> = words
            .into_iter()
            .filter(|&id| (id as usize) < vocab.len())
            .collect();
        for &id in &words {
            *self.counts.entry(id).or_default() += 1;
        }
        self.prompts.push_back(words);
        while self.prompts.len() > capacity {
            if let Some(old) = self.prompts.pop_front() {
                for id in old {
                    if let Some(count) = self.counts.get_mut(&id) {
                        *count -= 1;
                        if *count == 0 {
                            self.counts.remove(&id);
                        }
                    }
                }
            }
        }
        self.resort(vocab);
    }

    fn resort(&mut self, vocab: &Vocab) {
        self.sorted.clear();
        self.sorted
            .extend(self.counts.iter().map(|(&id, &count)| (id, count)));
        self.sorted
            .sort_unstable_by(|a, b| vocab.word(a.0).cmp(vocab.word(b.0)));
    }

    /// `(id, count)` of the session words starting with `prefix`.
    pub fn range<'a>(&'a self, prefix: &str, vocab: &Vocab) -> &'a [(u32, u32)] {
        let lo = self
            .sorted
            .partition_point(|&(id, _)| vocab.word(id) < prefix);
        let suffix = self.sorted.get(lo..).unwrap_or(&[]);
        let len = suffix.partition_point(|&(id, _)| vocab.word(id).starts_with(prefix));
        suffix.get(..len).unwrap_or(&[])
    }

    pub(super) fn remap(&mut self, remap: &[u32], vocab: &Vocab) {
        for prompt in &mut self.prompts {
            for id in prompt.iter_mut() {
                *id = remap.get(*id as usize).copied().unwrap_or(NONE);
            }
        }
        self.counts = self
            .counts
            .iter()
            .filter_map(|(&id, &count)| {
                remap
                    .get(id as usize)
                    .copied()
                    .map(|mapped| (mapped, count))
            })
            .collect();
        self.resort(vocab);
    }
}
