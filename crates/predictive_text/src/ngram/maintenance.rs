//! Rewrites of the learned tables: compaction, trigram pruning and forgetting a
//! word.

use super::{
    model::{FORGOTTEN, Model, NONE},
    structures::{FastMap, Followers, IdTable},
};

impl Model {
    /// Fold overflow words into the sorted base and renumber every table.
    pub fn compact(&mut self) {
        let (vocab, remap) = self.vocab.compacted();
        let n = vocab.len();
        let permute = |values: &mut Vec<_>, fill| {
            let mut next = vec![fill; n];
            for (old, value) in values.iter().enumerate() {
                next[remap[old] as usize] = *value;
            }
            *values = next;
        };
        permute(&mut self.raw, 0);
        permute(&mut self.web_id, NONE);
        permute(&mut self.ctx_slot, NONE);
        let mut count = vec![0.0f32; n];
        let mut flags = vec![0u8; n];
        for old in 0..remap.len() {
            count[remap[old] as usize] = self.count[old];
            flags[remap[old] as usize] = self.flags[old];
        }
        self.count = count;
        self.flags = flags;
        for (w, id) in self.web_to_id.iter_mut().enumerate() {
            if *id != NONE {
                *id = remap[*id as usize];
            }
            debug_assert!(*id == NONE || self.web_id[*id as usize] == w as u32);
        }
        self.bos = remap[self.bos as usize];
        let mut order = Vec::new();
        for list in &mut self.followers {
            order.clear();
            order.extend(
                list.ids
                    .iter()
                    .zip(&list.counts)
                    .map(|(&id, &count)| (remap[id as usize], count)),
            );
            order.sort_unstable_by_key(|&(id, _)| id);
            list.ids.clear();
            list.counts.clear();
            for &(id, count) in &order {
                list.ids.push(id);
                list.counts.push(count);
            }
        }
        let mut pairs = IdTable::with_capacity(self.pairs.len());
        for (key, pair) in self.pairs.iter() {
            let (u, v) = ((key >> 32) as usize, (key & 0xffff_ffff) as usize);
            *pairs
                .entry(u64::from(remap[u]) << 32 | u64::from(remap[v]))
                .0 = pair;
        }
        self.pairs = pairs;
        let mut tri = IdTable::with_capacity(self.tri.len());
        for (key, count) in self.tri.iter() {
            let w = (key & 0xffff_ffff) as usize;
            *tri.entry(key & !0xffff_ffff | u64::from(remap[w])).0 = count;
        }
        self.tri = tri;
        self.tails = std::mem::take(&mut self.tails)
            .into_iter()
            .map(|(id, forms)| (remap[id as usize], forms))
            .collect();
        self.vocab = vocab;
        let mut session = std::mem::take(&mut self.session);
        session.remap(&remap, &self.vocab);
        self.session = session;
        self.rebuild_ranges();
        self.version += 1;
    }

    /// Drop trigrams seen only in pastes (weighted count below 1) and the
    /// contexts left without trigrams; their `p3` is a constant multiple of
    /// `p2`, so posteriors keep their order. Surviving contexts keep their
    /// unpruned totals.
    pub fn prune_trigrams(&mut self) {
        let mut renumber = vec![NONE; self.pair_total.len()];
        let (mut totals, mut types) = (Vec::new(), Vec::new());
        let kept = self.tri.iter().filter(|&(_, count)| count >= 1.0).count();
        let mut tri = IdTable::with_capacity(kept);
        for (key, count) in self.tri.iter().filter(|&(_, count)| count >= 1.0) {
            let pair = (key >> 32) as usize;
            if renumber[pair] == NONE {
                renumber[pair] = totals.len() as u32;
                totals.push(self.pair_total[pair]);
                types.push(self.pair_types[pair]);
            }
            *tri.entry(u64::from(renumber[pair]) << 32 | (key & 0xffff_ffff))
                .0 = count;
        }
        self.tri = tri;
        self.pair_total = totals;
        self.pair_types = types;
        let mut pairs = IdTable::with_capacity(self.pair_total.len());
        for (key, pair) in self.pairs.iter() {
            if renumber[pair as usize] != NONE {
                *pairs.entry(key).0 = renumber[pair as usize];
            }
        }
        self.pairs = pairs;
        self.version += 1;
    }

    /// Remove everything learned about `word` (lowercase) and never offer it
    /// again.
    pub fn forget(&mut self, word: &str) {
        self.forgotten.insert(word.to_owned());
        self.version += 1;
        let Some(id) = self.vocab.find(word) else {
            return;
        };
        let at = id as usize;
        self.flags[at] |= FORGOTTEN;
        self.total = (self.total - f64::from(self.count[at])).max(0.0);
        self.count[at] = 0.0;
        self.raw[at] = 0;
        self.tails.remove(&id);
        if self.ctx_slot[at] != NONE {
            self.followers[self.ctx_slot[at] as usize] = Followers::default();
        }
        for list in &mut self.followers {
            list.remove(id);
        }
        self.forget_trigrams(id);
        let prompts = self
            .session
            .prompts
            .iter()
            .map(|prompt| prompt.iter().copied().filter(|&w| w != id).collect())
            .collect();
        self.restore_session(prompts);
        self.rebuild_ranges();
        self.sweep_hygiene();
    }

    /// Words forgotten in an earlier run; their counts were already removed.
    pub fn restore_forgotten(&mut self, words: &[&str]) {
        for &word in words {
            self.forgotten.insert(word.to_owned());
            if let Some(id) = self.vocab.find(word) {
                self.flags[id as usize] |= FORGOTTEN;
            }
        }
    }

    /// The table has no deletion, so it is rebuilt without the word's rows.
    fn forget_trigrams(&mut self, id: u32) {
        let doomed: FastMap<u32, ()> = self
            .pairs
            .iter()
            .filter(|&(key, _)| (key >> 32) as u32 == id || key as u32 == id)
            .map(|(_, pair)| (pair, ()))
            .collect();
        let mut tri = IdTable::with_capacity(self.tri.len());
        for (key, count) in self.tri.iter() {
            let pair = (key >> 32) as u32;
            let gone = key as u32 == id;
            if gone && !doomed.contains_key(&pair) {
                let at = pair as usize;
                self.pair_total[at] = (self.pair_total[at] - count).max(0.0);
                self.pair_types[at] = self.pair_types[at].saturating_sub(1);
            }
            if !gone && !doomed.contains_key(&pair) {
                *tri.entry(key).0 = count;
            }
        }
        self.tri = tri;
        for &pair in doomed.keys() {
            self.pair_total[pair as usize] = 0.0;
            self.pair_types[pair as usize] = 0;
        }
    }
}
