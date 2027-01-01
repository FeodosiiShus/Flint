//! Model questions that read the learned tables without changing them.

use super::{
    model::{Model, NONE, plain_suffix},
    structures::Followers,
    web::NO_SLOT,
};

/// Unigram prefix sum over base ids `[lo, hi)`.
#[inline]
pub fn count_sum(model: &Model, lo: usize, hi: usize) -> f64 {
    model.fen.prefix(hi) - model.fen.prefix(lo)
}

/// Arguments of one range top-k.
pub struct TopKRange<'a> {
    pub lo: usize,
    pub hi: usize,
    pub k: usize,
    pub heap: &'a mut Vec<u32>,
    pub out: &'a mut Vec<u32>,
}

/// Top-`k` base ids of `[lo, hi)` by `count + mu1·p0`.
pub fn top_k(model: &Model, range: &mut TopKRange<'_>) {
    model
        .tree
        .top_k(range.lo, range.hi, range.k, range.heap, range.out);
}

/// What a suffix query asks about one word.
pub struct SuffixQuery<'a> {
    pub id: u32,
    pub typed: &'a str,
    pub tail_prefix: &'a str,
}

/// Surface suffix of `id` after `typed`: the most frequent seen form
/// compatible with the typed case, else the lowercase rest (uppercased
/// when the prefix is ALLCAPS).
pub fn suffix(model: &Model, query: &SuffixQuery<'_>) -> String {
    let (id, typed, tail_prefix) = (query.id, query.typed, query.tail_prefix);
    let word = model.vocab.word(id);
    let k = typed.chars().count();
    let word_head_end = word.char_indices().nth(k).map_or(word.len(), |(at, _)| at);
    let head = word.get(..word_head_end).unwrap_or(word);
    let mut best: Option<&str> = (tail_prefix == head).then_some(word);
    let count_of_id = model.count.get(id as usize).copied().map_or(0.0, f64::from);
    let mut best_count = if best.is_some() { count_of_id } else { 0.0 };
    if let Some(tails) = model.tails.get(&id) {
        if best.is_some() {
            best_count -= tails.iter().map(|(_, n)| f64::from(*n)).sum::<f64>();
        }
        for (tail, n) in tails {
            if f64::from(*n) > best_count && tail.starts_with(tail_prefix) {
                best = Some(tail);
                best_count = f64::from(*n);
            }
        }
    }
    if let Some(form) = best {
        return form.chars().skip(k).collect();
    }
    plain_suffix(word.get(word_head_end..).unwrap_or(word), typed, k)
}

/// Heap bytes held by the model (static web prior excluded).
#[cfg(test)]
pub fn heap_bytes(model: &Model) -> usize {
    let per_id = model.count.capacity() * 4
        + model.raw.capacity() * 4
        + model.web_id.capacity() * 4
        + model.flags.capacity()
        + model.ctx_slot.capacity() * 4
        + model.meta.web_to_id.capacity() * 4;
    let followers: usize = model
        .followers
        .iter()
        .map(|f| f.heap_bytes() + size_of::<Followers>())
        .sum();
    let tails: usize = model
        .tails
        .values()
        .map(|forms| forms.iter().map(|(f, _)| f.len() + 24).sum::<usize>() + 48)
        .sum();
    per_id
        + model.vocab.heap_bytes()
        + followers
        + model.fen.heap_bytes()
        + model.tree.heap_bytes()
        + model.pairs.heap_bytes()
        + model.pair_total.capacity() * 4
        + model.pair_types.capacity() * 4
        + model.tri.heap_bytes()
        + tails
}

/// Follower list of context `v`.
#[inline]
pub fn followers_of(model: &Model, v: u32) -> Option<&Followers> {
    let slot = model.ctx_slot.get(v as usize).copied()?;
    (slot != NONE)
        .then(|| model.followers.get(slot as usize))
        .flatten()
}

/// Web bigram slot of context `v`.
#[inline]
pub fn web_slot_of(model: &Model, v: u32) -> u32 {
    if v == model.meta.bos {
        return model.web.slot(model.web.len());
    }
    let Some(&wid) = model.web_id.get(v as usize) else {
        return NO_SLOT;
    };
    if wid == NONE || (wid as usize) >= model.web.len() {
        NO_SLOT
    } else {
        model.web.slot(wid as usize)
    }
}
