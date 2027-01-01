//! Recent-prompt word counts (a topic cache), split out of `model.rs`.

use super::structures::FastMap;
use super::vocab::Vocab;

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
        let rest = self.sorted.get(lo..).unwrap_or(&[]);
        let len = rest.partition_point(|&(id, _)| vocab.word(id).starts_with(prefix));
        rest.get(..len).unwrap_or(&[])
    }

    pub(super) fn remap(&mut self, remap: &[u32], vocab: &Vocab) {
        for prompt in &mut self.prompts {
            for id in prompt.iter_mut() {
                if let Some(new) = remap.get(*id as usize).copied() {
                    *id = new;
                }
            }
        }
        self.counts = self
            .counts
            .iter()
            .filter_map(|(&id, &count)| remap.get(id as usize).copied().map(|new| (new, count)))
            .collect();
        self.resort(vocab);
    }
}
