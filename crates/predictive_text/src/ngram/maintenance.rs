//! Rewrites of the learned tables: compaction, trigram pruning and forgetting a
//! word.

use super::{
    model::{FORGOTTEN, Model, NONE},
    structures::{FastMap, Followers, IdTable},
};

impl Model {
    /// Fold overflow words into the sorted base and renumber every table.
    pub fn compact(&mut self) {
        compact(self);
    }

    /// Drop trigrams seen only in pastes (weighted count below 1) and the
    /// contexts left without trigrams; their `p3` is a constant multiple of
    /// `p2`, so posteriors keep their order. Surviving contexts keep their
    /// unpruned totals.
    pub fn prune_trigrams(&mut self) {
        prune_trigrams(self);
    }

    /// Remove everything learned about `word` (lowercase) and never offer it
    /// again.
    pub fn forget(&mut self, word: &str) {
        forget_word(self, word);
    }

    /// Words forgotten in an earlier run; their counts were already removed.
    pub fn restore_forgotten(&mut self, words: &[&str]) {
        restore_forgotten(self, words);
    }
}

/// Renumber one table through `remap` into fresh storage.
fn permuted<T: Copy>(values: &[T], remap: &[u32], fill: T) -> Vec<T> {
    let mut next = vec![fill; remap.len()];
    for (old, value) in values.iter().enumerate() {
        if let Some(&mapped) = remap.get(old)
            && let Some(slot) = next.get_mut(mapped as usize)
        {
            *slot = *value;
        }
    }
    next
}

/// Fold overflow words into the sorted base and renumber every table.
fn compact(model: &mut Model) {
    let (vocab, remap) = model.vocab.compacted();
    let counts = &mut model.counts;
    counts.raw = permuted(&counts.raw, &remap, 0);
    counts.web_id = permuted(&counts.web_id, &remap, NONE);
    counts.ctx.ctx_slot = permuted(&counts.ctx.ctx_slot, &remap, NONE);
    let old_count = std::mem::take(&mut counts.count);
    let old_flags = std::mem::take(&mut counts.flags);
    counts.count = permuted(&old_count, &remap, 0.0);
    counts.flags = permuted(&old_flags, &remap, 0);
    let web_ids = &counts.web_id;
    for (w, id) in model.meta.web_to_id.iter_mut().enumerate() {
        if *id != NONE {
            *id = remap.get(*id as usize).copied().unwrap_or(NONE);
        }
        debug_assert!(
            *id == NONE
                || web_ids
                    .get(*id as usize)
                    .is_some_and(|&wid| wid == w as u32)
        );
    }
    model.meta.bos = remap.get(model.meta.bos as usize).copied().unwrap_or(NONE);
    renumber_followers(&mut model.counts.ctx.followers, &remap);
    renumber_pairs(model, &remap);
    renumber_tails(model, &remap);
    model.vocab = vocab;
    let mut session = std::mem::take(&mut model.session);
    session.remap(&remap, &model.vocab);
    model.session = session;
    model.rebuild_ranges();
    model.meta.version += 1;
}

/// Renumber every follower id through `remap`, keeping lists sorted.
fn renumber_followers(followers: &mut [Followers], remap: &[u32]) {
    let mut order = Vec::new();
    for list in followers {
        order.clear();
        order.extend(
            list.ids
                .iter()
                .zip(&list.counts)
                .filter_map(|(&id, &count)| {
                    remap
                        .get(id as usize)
                        .copied()
                        .map(|mapped| (mapped, count))
                }),
        );
        order.sort_unstable_by_key(|&(id, _)| id);
        list.ids.clear();
        list.counts.clear();
        for &(id, count) in &order {
            list.ids.push(id);
            list.counts.push(count);
        }
    }
}

/// Renumber pair and trigram keys through `remap`.
fn renumber_pairs(model: &mut Model, remap: &[u32]) {
    let mut pairs = IdTable::with_capacity(model.pairs.len());
    for (key, pair) in model.pairs.iter() {
        let (u, v) = ((key >> 32) as usize, (key & 0xffff_ffff) as usize);
        let (Some(&mu), Some(&mv)) = (remap.get(u), remap.get(v)) else {
            continue;
        };
        *pairs.entry(u64::from(mu) << 32 | u64::from(mv)).0 = pair;
    }
    model.pairs = pairs;
    let mut tri = IdTable::with_capacity(model.tri.len());
    for (key, count) in model.counts.ctx.tri.iter() {
        let w = (key & 0xffff_ffff) as usize;
        let Some(&mw) = remap.get(w) else {
            continue;
        };
        *tri.entry(key & !0xffff_ffff | u64::from(mw)).0 = count;
    }
    model.counts.ctx.tri = tri;
}

/// Renumber case-tail ids through `remap`.
fn renumber_tails(model: &mut Model, remap: &[u32]) {
    model.counts.tails = std::mem::take(&mut model.counts.tails)
        .into_iter()
        .filter_map(|(id, forms)| {
            remap
                .get(id as usize)
                .copied()
                .map(|mapped| (mapped, forms))
        })
        .collect();
}

/// Drop trigrams seen only in pastes (weighted count below 1) and the
/// contexts left without trigrams; their `p3` is a constant multiple of
/// `p2`, so posteriors keep their order. Surviving contexts keep their
/// unpruned totals.
fn prune_trigrams(model: &mut Model) {
    let mut renumber = vec![NONE; model.pair_total.len()];
    let (mut totals, mut types) = (Vec::new(), Vec::new());
    let kept = model.tri.iter().filter(|&(_, count)| count >= 1.0).count();
    let mut tri = IdTable::with_capacity(kept);
    for (key, count) in model.tri.iter().filter(|&(_, count)| count >= 1.0) {
        let pair = (key >> 32) as usize;
        let Some(slot) = renumber.get_mut(pair) else {
            continue;
        };
        if *slot == NONE {
            *slot = totals.len() as u32;
            totals.push(model.pair_total.get(pair).copied().unwrap_or(0.0));
            types.push(model.pair_types.get(pair).copied().unwrap_or(0));
        }
        let mapped = *slot;
        *tri.entry(u64::from(mapped) << 32 | (key & 0xffff_ffff)).0 = count;
    }
    model.tri = tri;
    model.pair_total = totals;
    model.pair_types = types;
    let mut pairs = IdTable::with_capacity(model.pair_total.len());
    for (key, pair) in model.pairs.iter() {
        if let Some(&mapped) = renumber.get(pair as usize)
            && mapped != NONE
        {
            *pairs.entry(key).0 = mapped;
        }
    }
    model.pairs = pairs;
    model.meta.version += 1;
}

/// Remove everything learned about `word` (lowercase) and never offer it
/// again.
fn forget_word(model: &mut Model, word: &str) {
    model.meta.forgotten.insert(word.to_owned());
    model.meta.version += 1;
    let Some(id) = model.vocab.find(word) else {
        return;
    };
    zero_word(model, id);
    for list in &mut model.followers {
        list.remove(id);
    }
    forget_trigrams(model, id);
    let prompts = model
        .session
        .prompts
        .iter()
        .map(|prompt| prompt.iter().copied().filter(|&w| w != id).collect())
        .collect();
    model.restore_session(prompts);
    model.rebuild_ranges();
    model.sweep_hygiene();
}

/// Zero one word's counts and drop its context list.
fn zero_word(model: &mut Model, id: u32) {
    let at = id as usize;
    if let Some(flag) = model.counts.flags.get_mut(at) {
        *flag |= FORGOTTEN;
    }
    if let Some(&count) = model.counts.count.get(at) {
        model.meta.total = (model.meta.total - f64::from(count)).max(0.0);
    }
    if let Some(slot) = model.counts.count.get_mut(at) {
        *slot = 0.0;
    }
    if let Some(slot) = model.counts.raw.get_mut(at) {
        *slot = 0;
    }
    model.counts.tails.remove(&id);
    if let Some(&slot) = model.counts.ctx.ctx_slot.get(at)
        && slot != NONE
        && let Some(list) = model.counts.ctx.followers.get_mut(slot as usize)
    {
        *list = Followers::default();
    }
}

/// Words forgotten in an earlier run; their counts were already removed.
fn restore_forgotten(model: &mut Model, words: &[&str]) {
    for &word in words {
        model.meta.forgotten.insert(word.to_owned());
        if let Some(id) = model.vocab.find(word)
            && let Some(flag) = model.counts.flags.get_mut(id as usize)
        {
            *flag |= FORGOTTEN;
        }
    }
}

/// One trigram row removed from a surviving pair's totals.
fn shrink_pair(model: &mut Model, at: usize, count: f32) {
    if let Some(total) = model.counts.ctx.pair_total.get_mut(at) {
        *total = (*total - count).max(0.0);
    }
    if let Some(types) = model.counts.ctx.pair_types.get_mut(at) {
        *types = types.saturating_sub(1);
    }
}

/// Zero the totals of pairs left without trigrams.
fn clear_pairs(model: &mut Model, doomed: &FastMap<u32, ()>) {
    for &pair in doomed.keys() {
        if let Some(total) = model.counts.ctx.pair_total.get_mut(pair as usize) {
            *total = 0.0;
        }
        if let Some(types) = model.counts.ctx.pair_types.get_mut(pair as usize) {
            *types = 0;
        }
    }
}

/// The table has no deletion, so it is rebuilt without the word's rows.
fn forget_trigrams(model: &mut Model, id: u32) {
    let doomed: FastMap<u32, ()> = model
        .pairs
        .iter()
        .filter(|&(key, _)| (key >> 32) as u32 == id || key as u32 == id)
        .map(|(_, pair)| (pair, ()))
        .collect();
    let mut tri = IdTable::with_capacity(model.counts.ctx.tri.len());
    let rows: Vec<(u64, f32)> = model.counts.ctx.tri.iter().collect();
    for (key, count) in rows {
        let pair = (key >> 32) as u32;
        let gone = key as u32 == id;
        if gone && !doomed.contains_key(&pair) {
            shrink_pair(model, pair as usize, count);
        }
        if !gone && !doomed.contains_key(&pair) {
            *tri.entry(key).0 = count;
        }
    }
    model.counts.ctx.tri = tri;
    clear_pairs(model, &doomed);
}
