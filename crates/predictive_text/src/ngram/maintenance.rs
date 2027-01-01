//! Rewrites of the learned tables: compaction, trigram pruning and forgetting a
//! word. Free functions over `&mut Model` (called from `Model`'s few remaining
//! methods) so `Model` stays under the method limit.

use super::{
    flags::FORGOTTEN,
    learn,
    model::{Model, NONE},
    structures::{FastMap, Followers, IdTable},
};

/// Fold overflow words into the sorted base and renumber every table.
pub(super) fn compact_model(model: &mut Model) {
    let (vocab, remap) = model.vocab.compacted();
    compact_counts(model, &remap, vocab.len());
    compact_followers(model, &remap);
    compact_trigrams(model, &remap);
    let remapped_tails = model.learn_state.tails.take_remapped(&remap);
    model.learn_state.tails.restore(remapped_tails);
    model.vocab = vocab;
    let mut session = std::mem::take(&mut model.session);
    session.remap(&remap, &model.vocab);
    model.session = session;
    model.rebuild_ranges();
    model.version += 1;
}

/// Per-id rows renumbered into the new base, plus the web back-mapping.
fn compact_counts(model: &mut Model, remap: &[u32], n: usize) {
    permute_rows(&mut PermuteSpec {
        values: &mut model.counts.raw,
        remap,
        len: n,
        fill: 0,
    });
    permute_rows(&mut PermuteSpec {
        values: &mut model.counts.web_id,
        remap,
        len: n,
        fill: NONE,
    });
    permute_rows(&mut PermuteSpec {
        values: &mut model.counts.ctx_slot,
        remap,
        len: n,
        fill: NONE,
    });
    model.counts.count = remapped_values(&model.counts.count, remap, n);
    model.counts.flags = model.counts.flags.remapped(remap, n);
    for (w, id) in model.counts.web_to_id.iter_mut().enumerate() {
        let old = *id;
        if old != NONE {
            *id = remap.get(old as usize).copied().unwrap_or(NONE);
        }
        let _ = w;
    }
    if let Some(&bos) = remap.get(model.bos as usize) {
        model.bos = bos;
    }
}

/// Everything a row permutation needs.
struct PermuteSpec<'a, T> {
    values: &'a mut Vec<T>,
    remap: &'a [u32],
    len: usize,
    fill: T,
}

/// Move `values` to their remapped slots in a fresh vector of `len`.
fn permute_rows<T: Copy>(spec: &mut PermuteSpec<'_, T>) {
    let mut next = vec![spec.fill; spec.len];
    for (old, value) in spec.values.iter().enumerate() {
        if let Some(&new_id) = spec.remap.get(old)
            && let Some(slot) = next.get_mut(new_id as usize)
        {
            *slot = *value;
        }
    }
    *spec.values = next;
}

/// `values` renumbered into a fresh vector of `len` (owned input copy).
fn remapped_values(values: &[f32], remap: &[u32], len: usize) -> Vec<f32> {
    let mut next = vec![0.0f32; len];
    for (old, &new_id) in remap.iter().enumerate() {
        if let (Some(slot), Some(value)) = (next.get_mut(new_id as usize), values.get(old)) {
            *slot = *value;
        }
    }
    next
}

/// Follower lists with every id renumbered, re-sorted per list.
fn compact_followers(model: &mut Model, remap: &[u32]) {
    let mut order = Vec::new();
    for list in &mut model.counts.followers {
        order.clear();
        order.extend(
            list.ids
                .iter()
                .zip(&list.counts)
                .filter_map(|(&id, &count)| remap.get(id as usize).map(|&new| (new, count))),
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

/// Pair and trigram keys with every id renumbered.
fn compact_trigrams(model: &mut Model, remap: &[u32]) {
    let mut pairs = IdTable::with_capacity(model.trigrams.pairs.len());
    for (key, pair) in model.trigrams.pairs.iter() {
        let (u, v) = ((key >> 32) as usize, (key & 0xffff_ffff) as usize);
        let (Some(&new_u), Some(&new_v)) = (remap.get(u), remap.get(v)) else {
            continue;
        };
        *pairs.entry(u64::from(new_u) << 32 | u64::from(new_v)).0 = pair;
    }
    model.trigrams.pairs = pairs;
    let mut tri = IdTable::with_capacity(model.trigrams.tri.len());
    for (key, count) in model.trigrams.tri.iter() {
        let w = (key & 0xffff_ffff) as usize;
        let Some(&new_w) = remap.get(w) else { continue };
        *tri.entry(key & !0xffff_ffff | u64::from(new_w)).0 = count;
    }
    model.trigrams.tri = tri;
}

/// Drop trigrams seen only in pastes (weighted count below 1) and the
/// contexts left without trigrams; their `p3` is a constant multiple of
/// `p2`, so posteriors keep their order. Surviving contexts keep their
/// unpruned totals.
pub(super) fn prune_trigrams_model(model: &mut Model) {
    let (tri, totals, types, renumber) = pruned_trigrams(model);
    model.trigrams.tri = tri;
    model.trigrams.pair_total = totals;
    model.trigrams.pair_types = types;
    rebuild_pairs(model, &renumber);
    model.version += 1;
}

/// Kept trigrams renumbered, with their pairs' totals and the renumbering.
fn pruned_trigrams(model: &Model) -> (IdTable<f32>, Vec<f32>, Vec<u32>, Vec<u32>) {
    let mut renumber = vec![NONE; model.trigrams.pair_total.len()];
    let (mut totals, mut types) = (Vec::new(), Vec::new());
    let kept = model
        .trigrams
        .tri
        .iter()
        .filter(|&(_, count)| count >= 1.0)
        .count();
    let mut tri = IdTable::with_capacity(kept);
    for (key, count) in model.trigrams.tri.iter().filter(|&(_, count)| count >= 1.0) {
        let pair = (key >> 32) as usize;
        let Some(slot) = renumber.get_mut(pair) else {
            continue;
        };
        if *slot == NONE {
            *slot = totals.len() as u32;
            totals.push(model.trigrams.pair_total.get(pair).copied().unwrap_or(0.0));
            types.push(model.trigrams.pair_types.get(pair).copied().unwrap_or(0));
        }
        *tri.entry(u64::from(*slot) << 32 | (key & 0xffff_ffff)).0 = count;
    }
    (tri, totals, types, renumber)
}

/// Pair table rebuilt from a renumbering (pairs that vanished are dropped).
fn rebuild_pairs(model: &mut Model, renumber: &[u32]) {
    let mut pairs = IdTable::with_capacity(model.trigrams.pair_total.len());
    for (key, pair) in model.trigrams.pairs.iter() {
        if let Some(&new_pair) = renumber.get(pair as usize)
            && new_pair != NONE
        {
            *pairs.entry(key).0 = new_pair;
        }
    }
    model.trigrams.pairs = pairs;
}

/// Remove everything learned about `word` (lowercase) and never offer it
/// again.
pub(super) fn forget_model(model: &mut Model, word: &str) {
    model.forgotten.insert(word.to_owned());
    model.version += 1;
    let Some(id) = model.vocab.find(word) else {
        return;
    };
    forget_row(model, id);
    forget_trigrams(model, id);
    let prompts = model
        .session
        .prompts
        .iter()
        .map(|prompt| prompt.iter().copied().filter(|&w| w != id).collect())
        .collect();
    model.restore_session(prompts);
    model.rebuild_ranges();
    learn::sweep_hygiene_inner(model);
}

/// Zero one word's counts and drop it from followers and case tails.
fn forget_row(model: &mut Model, id: u32) {
    model.counts.flags.or(id, FORGOTTEN);
    let at = id as usize;
    let count = model.counts.count.get(at).copied().unwrap_or(0.0);
    model.counts.total = (model.counts.total - f64::from(count)).max(0.0);
    if let Some(row) = model.counts.count.get_mut(at) {
        *row = 0.0;
    }
    if let Some(row) = model.counts.raw.get_mut(at) {
        *row = 0;
    }
    model.learn_state.tails.remove(id);
    let slot = model.counts.ctx_slot.get(at).copied().unwrap_or(NONE);
    if slot != NONE
        && let Some(list) = model.counts.followers.get_mut(slot as usize)
    {
        *list = Followers::default();
    }
    for list in &mut model.counts.followers {
        list.remove(id);
    }
}

/// Words forgotten in an earlier run; their counts were already removed.
pub(super) fn restore_forgotten_model(model: &mut Model, words: &[&str]) {
    for &word in words {
        model.forgotten.insert(word.to_owned());
        if let Some(id) = model.vocab.find(word) {
            model.counts.flags.or(id, FORGOTTEN);
        }
    }
}

/// The table has no deletion, so it is rebuilt without the word's rows.
fn forget_trigrams(model: &mut Model, id: u32) {
    let doomed: FastMap<u32, ()> = model
        .trigrams
        .pairs
        .iter()
        .filter(|&(key, _)| (key >> 32) as u32 == id || key as u32 == id)
        .map(|(_, pair)| (pair, ()))
        .collect();
    let mut tri = IdTable::with_capacity(model.trigrams.tri.len());
    let entries: Vec<(u64, f32)> = model.trigrams.tri.iter().collect();
    for (key, count) in entries {
        let pair = (key >> 32) as u32;
        let gone = key as u32 == id;
        if gone && !doomed.contains_key(&pair) {
            adjust_pair(model, pair, count);
        }
        if !gone && !doomed.contains_key(&pair) {
            *tri.entry(key).0 = count;
        }
    }
    model.trigrams.tri = tri;
    zero_pairs(model, &doomed);
}

/// Zero the totals of pairs removed with their word.
fn zero_pairs(model: &mut Model, doomed: &FastMap<u32, ()>) {
    for &pair in doomed.keys() {
        if let Some(total) = model.trigrams.pair_total.get_mut(pair as usize) {
            *total = 0.0;
        }
        if let Some(types) = model.trigrams.pair_types.get_mut(pair as usize) {
            *types = 0;
        }
    }
}

/// Subtract one removed trigram from its pair's totals.
fn adjust_pair(model: &mut Model, pair: u32, count: f32) {
    let at = pair as usize;
    if let Some(total) = model.trigrams.pair_total.get_mut(at) {
        *total = (*total - count).max(0.0);
    }
    if let Some(types) = model.trigrams.pair_types.get_mut(at) {
        *types = types.saturating_sub(1);
    }
}
