//! Rewrites of the learned tables: compaction, trigram pruning and forgetting a
//! word.

use super::{
    model::{FORGOTTEN, Model, NONE},
    structures::{FastMap, Followers, IdTable},
};

/// Remap `old` through `remap`, or `None` when absent (a corrupt snapshot).
fn remapped(remap: &[u32], old: usize) -> Option<u32> {
    remap.get(old).copied()
}

impl Model {
    /// Fold overflow words into the sorted base and renumber every table.
    pub fn compact(&mut self) {
        let (vocab, remap) = self.vocab.compacted();
        let n = vocab.len();
        let permute = |values: &mut Vec<u32>, fill: u32| {
            let mut next = vec![fill; n];
            for (old, &value) in values.iter().enumerate() {
                let Some(new) = remapped(&remap, old) else {
                    continue;
                };
                if let Some(cell) = next.get_mut(new as usize) {
                    *cell = value;
                }
            }
            *values = next;
        };
        permute(&mut self.raw, 0);
        permute(&mut self.web_id, NONE);
        permute(&mut self.ctx_slot, NONE);
        let mut count = vec![0.0f32; n];
        let mut flags = vec![0u8; n];
        for (old, &value) in self.count.iter().enumerate() {
            let Some(new) = remapped(&remap, old) else {
                continue;
            };
            if let Some(cell) = count.get_mut(new as usize) {
                *cell = value;
            }
            if let Some(cell) = flags.get_mut(new as usize) {
                *cell = cell_or(&self.flags, old);
            }
        }
        self.count = count;
        self.flags = flags;
        compact_web_links(self, &remap);
        compact_followers(self, &remap);
        compact_pairs(self, &remap);
        compact_trigrams(self, &remap);
        self.tails = std::mem::take(&mut self.tails)
            .into_iter()
            .filter_map(|(id, forms)| remapped(&remap, id as usize).map(|id| (id, forms)))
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
            let Some(slot) = renumber.get_mut(pair) else {
                continue;
            };
            if *slot == NONE {
                *slot = totals.len() as u32;
                totals.push(cell_or(&self.pair_total, pair));
                types.push(cell_or(&self.pair_types, pair));
            }
            let renumbered = *slot;
            *tri.entry(u64::from(renumbered) << 32 | (key & 0xffff_ffff))
                .0 = count;
        }
        self.tri = tri;
        self.pair_total = totals;
        self.pair_types = types;
        let mut pairs = IdTable::with_capacity(self.pair_total.len());
        for (key, pair) in self.pairs.iter() {
            if let Some(new) = renumber.get(pair as usize).copied().filter(|&p| p != NONE) {
                *pairs.entry(key).0 = new;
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
        forget_word_row(self, id);
        self.tails.remove(&id);
        reset_followers(self, id);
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
            if let Some(id) = self.vocab.find(word)
                && let Some(cell) = self.flags.get_mut(id as usize)
            {
                *cell |= FORGOTTEN;
            }
        }
    }
}

/// Renumber the web links and the sentence-start id.
fn compact_web_links(model: &mut Model, remap: &[u32]) {
    for (w, id) in model.web_to_id.iter_mut().enumerate() {
        if *id != NONE {
            match remapped(remap, *id as usize) {
                Some(new) => *id = new,
                None => {
                    log::debug!("compact: web id {w} points outside the vocabulary");
                    *id = NONE;
                }
            }
        }
        debug_assert!(*id == NONE || model.web_id.get(*id as usize).copied() == Some(w as u32));
    }
    match remapped(remap, model.bos as usize) {
        Some(new) => model.bos = new,
        None => {
            log::debug!(
                "compact: sentence-start id {} left the vocabulary",
                model.bos
            );
            model.bos = NONE;
        }
    }
}

/// Renumber every follower id through `remap`, dropping corrupt ids.
fn compact_followers(model: &mut Model, remap: &[u32]) {
    let mut order = Vec::new();
    for list in &mut model.followers {
        order.clear();
        for (id, count) in list.ids.iter().zip(&list.counts) {
            if let Some(new) = remapped(remap, *id as usize) {
                order.push((new, *count));
            }
        }
        order.sort_unstable_by_key(|&(id, _)| id);
        list.ids.clear();
        list.counts.clear();
        for &(id, count) in &order {
            list.ids.push(id);
            list.counts.push(count);
        }
    }
}

/// Renumber both words of every pair key.
fn compact_pairs(model: &mut Model, remap: &[u32]) {
    let mut pairs = IdTable::with_capacity(model.pairs.len());
    for (key, pair) in model.pairs.iter() {
        let (u, v) = remap_pair(remap, key);
        if let (Some(u), Some(v)) = (u, v) {
            *pairs.entry(u64::from(u) << 32 | u64::from(v)).0 = pair;
        }
    }
    model.pairs = pairs;
}

/// Renumber the follower word of every trigram key.
fn compact_trigrams(model: &mut Model, remap: &[u32]) {
    let mut tri = IdTable::with_capacity(model.tri.len());
    for (key, count) in model.tri.iter() {
        let w = (key & 0xffff_ffff) as usize;
        if let Some(new) = remapped(remap, w) {
            *tri.entry(key & !0xffff_ffff | u64::from(new)).0 = count;
        }
    }
    model.tri = tri;
}

/// Mark `id` forgotten and zero its counts.
fn forget_word_row(model: &mut Model, id: u32) {
    let at = id as usize;
    if let Some(flag) = model.flags.get_mut(at) {
        *flag |= FORGOTTEN;
    }
    if let Some(&count) = model.count.get(at) {
        model.total = (model.total - f64::from(count)).max(0.0);
    }
    if let Some(cell) = model.count.get_mut(at) {
        *cell = 0.0;
    }
    if let Some(cell) = model.raw.get_mut(at) {
        *cell = 0;
    }
}

/// Empty the follower list of `id`, when it has one.
fn reset_followers(model: &mut Model, id: u32) {
    let at = id as usize;
    let Some(&ctx) = model.ctx_slot.get(at) else {
        return;
    };
    if ctx == NONE {
        return;
    }
    if let Some(cell) = model.followers.get_mut(ctx as usize) {
        *cell = Followers::default();
    }
}

impl Model {
    /// The table has no deletion, so it is rebuilt without the word's rows.
    fn forget_trigrams(&mut self, id: u32) {
        let doomed: FastMap<u32, ()> = self
            .pairs
            .iter()
            .filter(|&(key, _)| (key >> 32) as u32 == id || key as u32 == id)
            .map(|(_, pair)| (pair, ()))
            .collect();
        let mut tri = IdTable::with_capacity(self.tri.len());
        let rows: Vec<(u64, f32)> = self.tri.iter().collect();
        for (key, count) in rows {
            forget_trigram_row(
                self,
                TrigramRow {
                    id,
                    doomed: &doomed,
                    key,
                    count,
                },
                &mut tri,
            );
        }
        self.tri = tri;
        zero_doomed_pairs(self, &doomed);
    }
}

/// Drop the trigram row for `id`, rebating its pair totals when the pair
/// itself survives; keep every other surviving row.
fn forget_trigram_row(model: &mut Model, row: TrigramRow<'_>, tri: &mut IdTable<f32>) {
    let pair = (row.key >> 32) as u32;
    let gone = row.key as u32 == row.id;
    if gone && !row.doomed.contains_key(&pair) {
        rebate_pair(model, pair, row.count);
    }
    if !gone && !row.doomed.contains_key(&pair) {
        *tri.entry(row.key).0 = row.count;
    }
}

/// Subtract one dropped trigram from its pair totals.
fn rebate_pair(model: &mut Model, pair: u32, count: f32) {
    let at = pair as usize;
    if let Some(cell) = model.pair_total.get_mut(at) {
        *cell = (*cell - count).max(0.0);
    }
    if let Some(cell) = model.pair_types.get_mut(at) {
        *cell = cell.saturating_sub(1);
    }
}

/// Zero the totals of every doomed pair.
fn zero_doomed_pairs(model: &mut Model, doomed: &FastMap<u32, ()>) {
    for &pair in doomed.keys() {
        if let Some(cell) = model.pair_total.get_mut(pair as usize) {
            *cell = 0.0;
        }
        if let Some(cell) = model.pair_types.get_mut(pair as usize) {
            *cell = 0;
        }
    }
}

/// One trigram row to rebuild around a forgotten word.
struct TrigramRow<'a> {
    id: u32,
    doomed: &'a FastMap<u32, ()>,
    key: u64,
    count: f32,
}

/// Value of `values[old]`; an absent row is a corrupt table, logged and
/// read as the default.
fn cell_or<T: Copy + Default>(values: &[T], old: usize) -> T {
    match values.get(old) {
        Some(&value) => value,
        None => {
            log::debug!("maintenance: row {old} is missing from a table");
            T::default()
        }
    }
}

/// Both halves of a pair key, each remapped (either may be absent).
fn remap_pair(remap: &[u32], key: u64) -> (Option<u32>, Option<u32>) {
    (
        remapped(remap, (key >> 32) as usize),
        remapped(remap, (key & 0xffff_ffff) as usize),
    )
}
