//! Learning one submitted prompt into the model: interning, canonical
//! folding, hygiene upkeep, and the count tables. Split out of `model.rs`
//! so `Model` itself stays under the method limit: these are free functions
//! over `&mut Model`, not more methods on it.

use super::canon::{CanonQuery, CanonTables};
use super::{
    flags::{PROFANE, SHADOWED, TRUSTED, WATCH},
    hygiene::{Edits, for_each_neighbour, for_each_slip},
    model::{HYGIENE_MIN_CHARS, LearnScratch, Model, NONE, PairEvent},
    ranges::RangeAdd,
    structures::Followers,
    text::{ContextWords, Slot, case_tail_into, context_before, lowercase_into},
};
use crate::{profanity, prose};

/// One counted word occurrence while learning.
pub(super) struct LearnEvent<'a> {
    pub(super) u: Option<u32>,
    pub(super) v: Option<u32>,
    pub(super) surface: &'a str,
    pub(super) w: u32,
    pub(super) weight: f32,
}

/// One word of a prompt plus where its learned id goes.
pub(super) struct LearnStep<'a> {
    pub(super) safe: &'a str,
    pub(super) learnable: bool,
    pub(super) weight: f32,
    pub(super) surface: &'a str,
    pub(super) start: usize,
    pub(super) session: &'a mut Vec<u32>,
}

/// Words one slip away from `word`, borrowed vocab and scratch.
struct SlipCollector<'a> {
    vocab: &'a super::vocab::Vocab,
    scratch: &'a mut LearnScratch,
}

/// One possible [`WATCH`] marking from [`Model::link_slips`].
pub(super) struct SlipTarget {
    pub(super) trusted: bool,
    pub(super) id: u32,
    pub(super) other: u32,
}

/// The id to mark [`WATCH`] for a slip between `target.id` and `target.other`.
fn watch_target(model: &Model, target: &SlipTarget) -> Option<u32> {
    if target.trusted {
        (!model.counts.flags.has(target.other, TRUSTED)
            && model.vocab.word(target.other).chars().count() >= HYGIENE_MIN_CHARS)
            .then_some(target.id)
    } else {
        model
            .counts
            .flags
            .has(target.other, TRUSTED)
            .then_some(target.other)
    }
}

pub(super) fn intern(model: &mut Model, word: &str) -> u32 {
    let (id, fresh) = model.vocab.intern(word);
    if fresh {
        let trusted = model.web.trusted(word, None);
        let mut flags = if trusted { TRUSTED } else { 0 };
        if profanity::is_profane(word) {
            flags |= PROFANE;
        }
        if model.forgotten.contains(word) {
            flags |= super::flags::FORGOTTEN;
        }
        model.counts.count.push(0.0);
        model.counts.raw.push(0);
        model.counts.web_id.push(NONE);
        model.counts.flags.push(flags);
        model.counts.ctx_slot.push(NONE);
        link_slips(model, id);
    }
    id
}

/// Maintain [`WATCH`] for a new word: a misspelling marks the real words
/// one slip away; a real word marks itself when a misspelling is.
fn link_slips(model: &mut Model, id: u32) {
    let word_chars = model.vocab.word(id).chars().count();
    if word_chars + 1 < HYGIENE_MIN_CHARS {
        return;
    }
    let trusted = model.counts.flags.has(id, TRUSTED);
    if !trusted && word_chars < HYGIENE_MIN_CHARS {
        return;
    }
    let mut found = std::mem::take(&mut model.learn_state.scratch.found);
    found.clear();
    collect_slips(model, id, &mut found);
    for &other in &found {
        let target = SlipTarget { trusted, id, other };
        if let Some(mark) = watch_target(model, &target) {
            model.counts.flags.or(mark, WATCH);
        }
    }
    model.learn_state.scratch.found = found;
}

/// Ids of the vocabulary words one slip away from `id`.
pub(super) fn collect_slips(model: &mut Model, id: u32, out: &mut Vec<u32>) {
    let mut collector = SlipCollector {
        vocab: &model.vocab,
        scratch: &mut model.learn_state.scratch,
    };
    collector.collect(id, out);
}

/// Recompute `SHADOWED` for the misspelling `id`: one slip away from a
/// real word the user types at least 3 times and at least a third as often.
pub(super) fn refresh_shadow(model: &mut Model, id: u32) {
    let mut found = std::mem::take(&mut model.learn_state.scratch.found);
    found.clear();
    collect_slips(model, id, &mut found);
    let own_raw = model.counts.raw.get(id as usize).copied().unwrap_or(0);
    let floor = (f64::from(own_raw) / 3.0).max(3.0);
    let hit = found.iter().any(|&other| {
        model.counts.flags.has(other, TRUSTED)
            && f64::from(model.counts.raw.get(other as usize).copied().unwrap_or(0)) >= floor
    });
    for &other in &found {
        if model.counts.flags.has(other, TRUSTED) {
            model.counts.flags.or(other, WATCH);
        }
    }
    model.learn_state.scratch.found = found;
    if hit {
        model.counts.flags.or(id, SHADOWED);
    } else {
        model.counts.flags.clear(id, SHADOWED);
    }
}

/// Hygiene upkeep after `id`'s typed count changed.
pub(super) fn touch_hygiene(model: &mut Model, id: u32) {
    if !model.params.canonicalize {
        return;
    }
    let Some(flags) = model.counts.flags.get(id) else {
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
    let mut found = std::mem::take(&mut model.learn_state.scratch.found);
    found.clear();
    collect_slips(model, id, &mut found);
    let neighbours: Vec<u32> = found
        .iter()
        .copied()
        .filter(|&o| is_slip(model, o))
        .collect();
    model.learn_state.scratch.found = found;
    for other in neighbours {
        refresh_shadow(model, other);
    }
}

/// Untrusted, typed, long enough: a slip hygiene can act on.
pub(super) fn is_slip(model: &Model, id: u32) -> bool {
    !model.counts.flags.has(id, TRUSTED)
        && model
            .counts
            .raw
            .get(id as usize)
            .is_some_and(|&raw| raw > 0)
        && model.vocab.word(id).chars().count() >= HYGIENE_MIN_CHARS
}

/// Recompute every hygiene flag (after a restore).
pub(super) fn sweep_hygiene_inner(model: &mut Model) {
    model.counts.flags.reset_hygiene();
    if !model.params.canonicalize {
        return;
    }
    for id in 0..model.vocab.len() as u32 {
        if is_slip(model, id) {
            refresh_shadow(model, id);
        }
    }
}

/// Typed occurrences of `id` when it may fold into a real spelling,
/// else `None`: canonicalizing off, trusted, short, or unknown.
fn foldable(model: &Model, id: u32) -> Option<u32> {
    if !model.params.canonicalize
        || model.counts.flags.has(id, TRUSTED)
        || model.vocab.word(id).chars().count() < HYGIENE_MIN_CHARS
    {
        return None;
    }
    model.counts.raw.get(id as usize).copied()
}

/// The real spelling a rare misspelling should count toward: a personal
/// word typed `canon_ratio`× as often (and trusted or typed ≥ 10×), or,
/// while the spelling is still rare, a trusted web word.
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
    let tables = CanonTables {
        raws: &model.counts.raw,
        flags: &model.counts.flags,
        web_ids: &model.counts.web_id,
        web: model.web,
    };
    let vocab = &model.vocab;
    let scratch = &mut model.learn_state.scratch;
    let LearnScratch {
        chars, buf, word, ..
    } = scratch;
    word.clear();
    word.push_str(vocab.word(id));
    let mut best = id;
    let mut best_score = 0.0f64;
    for_each_neighbour(Edits { word, chars, buf }, |candidate| {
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

/// Learn one submitted prompt. `safe` is `prompt` with everything that
/// must not be stored blanked out, byte for byte (see `secrets::redact`).
pub(super) fn learn_inner(model: &mut Model, prompt: &str, safe: &str) {
    model.version += 1;
    let words = prose::prose_words(safe);
    if words.is_empty() {
        return;
    }
    let typed = prose::is_typed_like(prompt);
    let learnable = typed || prose::is_learnable(prompt);
    let weight = if typed {
        1.0
    } else {
        model.params.paste_weight
    };
    if weight <= 0.0 {
        return;
    }
    model.learn_state.scratch.folds.clear();
    let mut session = Vec::new();
    for word in &words {
        let Some(surface) = safe.get(word.start..word.end) else {
            continue;
        };
        learn_word(
            model,
            &mut LearnStep {
                safe,
                learnable,
                weight,
                surface,
                start: word.start,
                session: &mut session,
            },
        );
    }
    finish_prompt(model, learnable, session);
}

/// Store the finished prompt in the session cache and fold overflow
/// words into the base once there are enough of them.
fn finish_prompt(model: &mut Model, learnable: bool, session: Vec<u32>) {
    if learnable {
        let capacity = model.params.session_prompts;
        let mut current = std::mem::take(&mut model.session);
        current.push(session, capacity, &model.vocab);
        model.session = current;
    }
    if model.vocab.overflow_len() >= super::model::COMPACT_AT {
        super::maintenance::compact_model(model);
    }
}

/// Count one prose word of a prompt, with its left context.
fn learn_word(model: &mut Model, step: &mut LearnStep<'_>) {
    let mut u = std::mem::take(&mut model.learn_state.scratch.u);
    let mut v = std::mem::take(&mut model.learn_state.scratch.v);
    let context = context_before(
        step.safe,
        step.start,
        ContextWords {
            u: &mut u,
            v: &mut v,
        },
    );
    let uid = event_context(model, context.u, &u);
    let vid = event_context(model, context.v, &v);
    model.learn_state.scratch.u = u;
    model.learn_state.scratch.v = v;

    let mut lower = std::mem::take(&mut model.learn_state.scratch.word);
    lowercase_into(step.surface, &mut lower);
    let original = intern(model, &lower);
    model.learn_state.scratch.word = lower;
    if model.counts.flags.has(original, super::flags::FORGOTTEN) {
        return;
    }
    let target = if step.learnable {
        canonical(model, original)
    } else {
        original
    };
    if target != original {
        model.learn_state.scratch.folds.push((original, target));
    }
    add_learn(
        model,
        &LearnEvent {
            u: uid,
            v: vid,
            surface: step.surface,
            w: target,
            weight: step.weight,
        },
    );
    if step.learnable {
        bump_raw(model, target);
        touch_hygiene(model, target);
        if target != original {
            bump_raw(model, original);
            touch_hygiene(model, original);
        }
        step.session.push(target);
    }
}

/// Bump the typed count of `id`, when the row exists.
fn bump_raw(model: &mut Model, id: u32) {
    if let Some(raw) = model.counts.raw.get_mut(id as usize) {
        *raw += 1;
    }
}

/// Context id for a learning event; words folded earlier in this prompt
/// map to their canonical spelling.
fn event_context(model: &mut Model, slot: Slot, word: &str) -> Option<u32> {
    match slot {
        Slot::None => None,
        Slot::Bos => Some(model.bos),
        Slot::Word => {
            let id = intern(model, word);
            Some(
                model
                    .learn_state
                    .scratch
                    .folds
                    .iter()
                    .find(|&&(from, _)| from == id)
                    .map_or(id, |&(_, to)| to),
            )
        }
    }
}

/// Count one word with its left context.
fn add_learn(model: &mut Model, event: &LearnEvent<'_>) {
    if let Some(count) = model.counts.count.get_mut(event.w as usize) {
        *count += event.weight;
    }
    model.counts.total += f64::from(event.weight);
    if (event.w as usize) < model.vocab.base_len() {
        let count = model
            .counts
            .count
            .get(event.w as usize)
            .copied()
            .unwrap_or(0.0);
        let score = f64::from(count) + model.params.mu1 * model.p0(event.w);
        let base = model.vocab.base_len();
        model.counts.ranges.add(&RangeAdd {
            id: event.w as usize,
            delta: event.weight,
            score: score as f32,
            base,
        });
    }
    add_tail(model, event);
    let Some(v) = event.v else { return };
    let Some(slot) = follower_slot(model, v) else {
        return;
    };
    if let Some(list) = model.counts.followers.get_mut(slot as usize) {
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

/// Follower-list slot of context `v`, creating the list when absent.
fn follower_slot(model: &mut Model, v: u32) -> Option<u32> {
    let existing = model.counts.ctx_slot.get(v as usize).copied()?;
    if existing != NONE {
        return Some(existing);
    }
    let slot = model.counts.followers.len() as u32;
    if let Some(row) = model.counts.ctx_slot.get_mut(v as usize) {
        *row = slot;
    }
    model.counts.followers.push(Followers::default());
    Some(slot)
}

/// Count one trigram event under its `(u, v)` pair.
fn add_pair_count(model: &mut Model, event: &PairEvent) {
    let (pair_slot, fresh) = model
        .trigrams
        .pairs
        .entry(u64::from(event.u) << 32 | u64::from(event.v));
    if fresh {
        *pair_slot = model.trigrams.pair_total.len() as u32;
        model.trigrams.pair_total.push(0.0);
        model.trigrams.pair_types.push(0);
    }
    let pair = *pair_slot as usize;
    let (count, fresh) = model
        .trigrams
        .tri
        .entry((pair as u64) << 32 | u64::from(event.w));
    *count += event.weight;
    if fresh && let Some(types) = model.trigrams.pair_types.get_mut(pair) {
        *types += 1;
    }
    if let Some(total) = model.trigrams.pair_total.get_mut(pair) {
        *total += event.weight;
    }
}

/// Record the casing of `surface` when it is a non-plain form of `w`.
fn add_tail(model: &mut Model, event: &LearnEvent<'_>) {
    let mut tail = std::mem::take(&mut model.learn_state.scratch.tail);
    case_tail_into(event.surface, &mut tail);
    let word = model.vocab.word(event.w);
    if tail != word && tail.chars().count() == word.chars().count() && tail.to_lowercase() == word {
        model.learn_state.tails.record(event.w, &tail, event.weight);
    }
    model.learn_state.scratch.tail = tail;
}

impl<'a> SlipCollector<'a> {
    fn collect(&mut self, id: u32, out: &mut Vec<u32>) {
        let SlipCollector { vocab, scratch } = self;
        let LearnScratch {
            chars, buf, word, ..
        } = &mut **scratch;
        word.clear();
        word.push_str(vocab.word(id));
        for_each_slip(Edits { word, chars, buf }, |candidate| {
            if let Some(other) = vocab.find(candidate)
                && !out.contains(&other)
            {
                out.push(other);
            }
        });
    }
}
