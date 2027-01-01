//! Hygiene upkeep and counting one word into the model.

use super::{
    canon::{CanonQuery, CanonTables},
    hygiene::{for_each_neighbour, for_each_slip},
    model::{
        Counts, FORGOTTEN, LearnCtx, LearnEvent, LearnScratch, Model, NONE, PROFANE, PairEvent,
        SHADOWED, TRUSTED, WATCH, and_flag, or_flag,
    },
    structures::Followers,
    text::{Slot, case_tail_into, context_before, lowercase_into},
};
use crate::prose;

/// Words shorter than this (in characters) are never folded or shadowed.
const HYGIENE_MIN_CHARS: usize = 5;

/// The id to mark [`WATCH`] for a slip between `id` and `other`.
/// One possible [`WATCH`] marking from [`link_slips`].
struct SlipLink {
    trusted: bool,
    id: u32,
    other: u32,
}

fn watch_target(model: &Model, link: SlipLink) -> Option<u32> {
    if link.trusted {
        (!model.trusted(link.other)
            && model.vocab.word(link.other).chars().count() >= HYGIENE_MIN_CHARS)
            .then_some(link.id)
    } else {
        model.trusted(link.other).then_some(link.other)
    }
}

/// Maintain [`WATCH`] for a new word: a misspelling marks the real words
/// one slip away; a real word marks itself when a misspelling is.
pub(super) fn link_slips(model: &mut Model, id: u32) {
    let word_chars = model.vocab.word(id).chars().count();
    if word_chars + 1 < HYGIENE_MIN_CHARS {
        return;
    }
    let trusted = model.trusted(id);
    if !trusted && word_chars < HYGIENE_MIN_CHARS {
        return;
    }
    let mut found = std::mem::take(&mut model.meta.scratch.found);
    found.clear();
    collect_slips(model, id, &mut found);
    for &other in &found {
        if let Some(target) = watch_target(model, SlipLink { trusted, id, other }) {
            or_flag(&mut model.counts.flags, target, WATCH);
        }
    }
    model.meta.scratch.found = found;
}

/// Ids of the vocabulary words one slip away from `id`.
pub(super) fn collect_slips(model: &mut Model, id: u32, out: &mut Vec<u32>) {
    let LearnScratch {
        chars, buf, word, ..
    } = &mut model.meta.scratch;
    word.clear();
    word.push_str(model.vocab.word(id));
    let vocab = &model.vocab;
    for_each_slip(word, chars, buf, |candidate| {
        if let Some(other) = vocab.find(candidate)
            && !out.contains(&other)
        {
            out.push(other);
        }
    });
}

/// Recompute [`SHADOWED`] for the misspelling `id`: one slip away from a
/// real word the user types at least 3 times and at least a third as often.
pub(super) fn refresh_shadow(model: &mut Model, id: u32) {
    let mut found = std::mem::take(&mut model.meta.scratch.found);
    found.clear();
    collect_slips(model, id, &mut found);
    let own_raw = model.counts.raw.get(id as usize).copied().unwrap_or(0);
    let floor = (f64::from(own_raw) / 3.0).max(3.0);
    let hit = found.iter().any(|&other| {
        model.trusted(other)
            && f64::from(model.counts.raw.get(other as usize).copied().unwrap_or(0)) >= floor
    });
    for &other in &found {
        if model.trusted(other) {
            or_flag(&mut model.counts.flags, other, WATCH);
        }
    }
    model.meta.scratch.found = found;
    if hit {
        or_flag(&mut model.counts.flags, id, SHADOWED);
    } else {
        and_flag(&mut model.counts.flags, id, !SHADOWED);
    }
}

/// Untrusted, typed, long enough: a slip hygiene can act on.
pub(super) fn is_slip(model: &Model, id: u32) -> bool {
    !model.trusted(id)
        && model
            .counts
            .raw
            .get(id as usize)
            .is_some_and(|&raw| raw > 0)
        && model.vocab.word(id).chars().count() >= HYGIENE_MIN_CHARS
}

/// Hygiene upkeep after `id`'s typed count changed.
pub(super) fn touch_hygiene(model: &mut Model, id: u32) {
    if !model.params.canonicalize {
        return;
    }
    let Some(&flags) = model.counts.flags.get(id as usize) else {
        return;
    };
    if flags & TRUSTED == 0 {
        if model.vocab.word(id).chars().count() >= HYGIENE_MIN_CHARS {
            refresh_shadow(model, id);
        }
        return;
    }
    if flags & WATCH == 0 {
        return;
    }
    let mut found = std::mem::take(&mut model.meta.scratch.found);
    found.clear();
    collect_slips(model, id, &mut found);
    let neighbours: Vec<u32> = found
        .iter()
        .copied()
        .filter(|&other| is_slip(model, other))
        .collect();
    model.meta.scratch.found = found;
    for other in neighbours {
        refresh_shadow(model, other);
    }
}

/// Recompute every hygiene flag (after a restore).
pub(super) fn sweep_hygiene(model: &mut Model) {
    for flag in &mut model.counts.flags {
        *flag &= TRUSTED | PROFANE | FORGOTTEN;
    }
    if !model.params.canonicalize {
        return;
    }
    for id in 0..model.vocab.len() as u32 {
        if is_slip(model, id) {
            refresh_shadow(model, id);
        }
    }
}

/// The real spelling a rare misspelling should count toward: a personal
/// word typed `canon_ratio`× as often (and trusted or typed ≥ 10×), or,
/// while the spelling is still rare, a trusted web word.
pub(super) fn foldable(model: &Model, id: u32) -> Option<u32> {
    if !model.params.canonicalize
        || model.trusted(id)
        || model.vocab.word(id).chars().count() < HYGIENE_MIN_CHARS
    {
        return None;
    }
    model.counts.raw.get(id as usize).copied()
}

pub(super) fn canonical(model: &mut Model, id: u32) -> u32 {
    let Some(own_raw) = foldable(model, id) else {
        return id;
    };
    let known_to_web = model
        .counts
        .web_id
        .get(id as usize)
        .is_some_and(|&wid| wid != NONE);
    let mut slips = Vec::new();
    if known_to_web {
        collect_slips(model, id, &mut slips);
    }
    let query = CanonQuery {
        raw: own_raw + 1,
        ratio: model.params.canon_ratio,
        allow_web: own_raw < model.params.canon_max_count,
        known_to_web,
        slips: &slips,
    };
    // A spelling the web knows is real more often than not (`refactor` is one
    // letter from `reactor`), so only an unmistakable slip folds into a word
    // the user never typed.
    let Model {
        counts,
        web,
        vocab: model_vocab,
        meta,
        ..
    } = model;
    let Counts {
        raw: raws,
        flags,
        web_id: web_ids,
        ..
    } = counts;
    let tables = CanonTables {
        raws,
        flags,
        web_ids,
        web,
    };
    let scratch = &mut meta.scratch;
    let mut word = std::mem::take(&mut scratch.word);
    word.clear();
    word.push_str(model_vocab.word(id));
    scratch.word = word;
    let LearnScratch {
        chars, buf, word, ..
    } = scratch;
    let vocab = model_vocab;
    let mut best = id;
    let mut best_score = 0.0f64;
    for_each_neighbour(word, chars, buf, |candidate| {
        let Some(other) = vocab.find(candidate) else {
            return;
        };
        if let Some(score) = tables.score(&query, other)
            && score > best_score
        {
            best_score = score;
            best = other;
        }
    });
    best
}

/// Count one prose word of a prompt, with its left context.
/// One word of a prompt plus where its learned id goes.
pub(super) struct LearnStep<'a> {
    pub(super) ctx: &'a LearnCtx<'a>,
    pub(super) word: &'a prose::ProseWord,
    pub(super) session: &'a mut Vec<u32>,
}

pub(super) fn learn_word(model: &mut Model, step: &mut LearnStep<'_>) {
    let ctx = step.ctx;
    let word = step.word;
    let session = &mut *step.session;
    let Some(surface) = ctx.safe.get(word.start..word.end) else {
        return;
    };
    let mut u = std::mem::take(&mut model.meta.scratch.u);
    let mut v = std::mem::take(&mut model.meta.scratch.v);
    let context = context_before(ctx.safe, word.start, &mut u, &mut v);
    let uid = event_context(model, context.u, &u);
    let vid = event_context(model, context.v, &v);
    model.meta.scratch.u = u;
    model.meta.scratch.v = v;

    let mut lower = std::mem::take(&mut model.meta.scratch.word);
    lowercase_into(surface, &mut lower);
    let original = model.intern(&lower);
    model.meta.scratch.word = lower;
    if model
        .counts
        .flags
        .get(original as usize)
        .is_some_and(|&flags| flags & FORGOTTEN != 0)
    {
        return;
    }
    let target = if ctx.learnable {
        canonical(model, original)
    } else {
        original
    };
    if target != original {
        model.meta.scratch.folds.push((original, target));
    }
    add(
        model,
        &LearnEvent {
            u: uid,
            v: vid,
            surface,
            w: target,
            weight: ctx.weight,
        },
    );
    if ctx.learnable {
        count_typed(
            model,
            &mut TypedCount {
                target,
                original,
                session,
            },
        );
    }
}

/// Bump the typed counts of a learned word (and its fold source) and
/// keep the hygiene flags fresh.
/// The typed counts of one learned word and its fold source.
struct TypedCount<'a> {
    target: u32,
    original: u32,
    session: &'a mut Vec<u32>,
}

fn count_typed(model: &mut Model, count: &mut TypedCount<'_>) {
    let target = count.target;
    let original = count.original;
    let session = &mut *count.session;
    if let Some(raw) = model.counts.raw.get_mut(target as usize) {
        *raw += 1;
    }
    touch_hygiene(model, target);
    if target != original {
        if let Some(raw) = model.counts.raw.get_mut(original as usize) {
            *raw += 1;
        }
        touch_hygiene(model, original);
    }
    session.push(target);
}

/// Context id for a learning event; words folded earlier in this prompt
/// map to their canonical spelling.
pub(super) fn event_context(model: &mut Model, slot: Slot, word: &str) -> Option<u32> {
    match slot {
        Slot::None => None,
        Slot::Bos => Some(model.meta.bos),
        Slot::Word => {
            let id = model.intern(word);
            Some(
                model
                    .meta
                    .scratch
                    .folds
                    .iter()
                    .find(|&&(from, _)| from == id)
                    .map_or(id, |&(_, to)| to),
            )
        }
    }
}

/// Follower-list slot of context `v`, creating the list when absent.
pub(super) fn follower_slot(model: &mut Model, v: u32) -> Option<u32> {
    let slot = model.counts.ctx.ctx_slot.get_mut(v as usize)?;
    if *slot == NONE {
        *slot = model.counts.ctx.followers.len() as u32;
        model.counts.ctx.followers.push(Followers::default());
    }
    Some(*slot)
}

/// Count one word with its left context.
pub(super) fn add(model: &mut Model, event: &LearnEvent<'_>) {
    if let Some(count) = model.counts.count.get_mut(event.w as usize) {
        *count += event.weight;
    }
    model.meta.total += f64::from(event.weight);
    if (event.w as usize) < model.vocab.base_len() {
        model
            .counts
            .ctx
            .ranges
            .fen
            .add(event.w as usize, f64::from(event.weight));
        let count = model
            .counts
            .count
            .get(event.w as usize)
            .copied()
            .unwrap_or(0.0);
        let score = f64::from(count) + model.params.mu1 * model.p0(event.w);
        model
            .counts
            .ctx
            .ranges
            .tree
            .set(event.w as usize, score as f32);
    }
    add_tail(model, event);
    let Some(v) = event.v else { return };
    let Some(slot) = follower_slot(model, v) else {
        return;
    };
    if let Some(list) = model.counts.ctx.followers.get_mut(slot as usize) {
        list.add(event.w, event.weight);
    }
    let Some(u) = event.u else { return };
    add_pair_count(
        model,
        &PairEvent {
            u,
            v,
            w: event.w,
            weight: event.weight,
        },
    );
}

/// Count one trigram event under its `(u, v)` pair.
pub(super) fn add_pair_count(model: &mut Model, event: &PairEvent) {
    let (pair_slot, fresh) = model
        .counts
        .ctx
        .pairs
        .entry(u64::from(event.u) << 32 | u64::from(event.v));
    if fresh {
        *pair_slot = model.counts.ctx.pair_total.len() as u32;
        model.counts.ctx.pair_total.push(0.0);
        model.counts.ctx.pair_types.push(0);
    }
    let pair = *pair_slot as usize;
    let (count, fresh) = model
        .counts
        .ctx
        .tri
        .entry((pair as u64) << 32 | u64::from(event.w));
    *count += event.weight;
    if fresh && let Some(types) = model.counts.ctx.pair_types.get_mut(pair) {
        *types += 1;
    }
    if let Some(total) = model.counts.ctx.pair_total.get_mut(pair) {
        *total += event.weight;
    }
}

/// Record the casing of `surface` when it is a non-plain form of `w`.
pub(super) fn add_tail(model: &mut Model, event: &LearnEvent<'_>) {
    let mut tail = std::mem::take(&mut model.meta.scratch.tail);
    case_tail_into(event.surface, &mut tail);
    let word = model.vocab.word(event.w);
    if tail != word && tail.chars().count() == word.chars().count() && tail.to_lowercase() == word {
        let tails = model.counts.tails.entry(event.w).or_default();
        if let Some(entry) = tails.iter_mut().find(|(form, _)| **form == *tail) {
            entry.1 += event.weight;
        } else {
            tails.push((tail.as_str().into(), event.weight));
        }
    }
    model.meta.scratch.tail = tail;
}
