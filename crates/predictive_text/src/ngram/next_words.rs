//! The words likely to follow, from the user's own counts only.

use super::model::Model;

/// A follower has to be seen this often before it is predicted.
const MIN_SEEN: f32 = 2.0;
/// Longest chain of predicted words.
const MAX_WORDS: usize = 4;

/// The two words before a phrase: `u` before `v`.
pub struct PhraseStart {
    pub u: Option<u32>,
    pub v: u32,
}

/// The chain of words following `v` (itself after `u`), each with at least
/// `threshold` probability after the two words before it.
pub fn phrase(model: &Model, start: &PhraseStart, threshold: f32) -> Vec<String> {
    let (mut u, mut v) = (start.u, start.v);
    let mut words = Vec::new();
    while words.len() < MAX_WORDS {
        let next_query = FollowerQuery { u, v, threshold };
        let Some(next) = follower(model, &next_query) else {
            break;
        };
        words.push(surface(model, next));
        u = Some(v);
        v = next;
    }
    words
}

/// The likeliest follower: by trigram when the two words before are known,
/// else by bigram.
/// What the follower search needs about the two words before.
struct FollowerQuery {
    u: Option<u32>,
    v: u32,
    threshold: f32,
}

fn follower(model: &Model, query: &FollowerQuery) -> Option<u32> {
    let (u, v, threshold) = (query.u, query.v, query.threshold);
    let followers = super::read::followers_of(model, v)?;
    let usable = |id: u32| id != v && model.eligible(id);
    let pair = u.and_then(|u| model.pairs.get(u64::from(u) << 32 | u64::from(v)));
    let bar = TrigramBar {
        pair,
        threshold,
        usable: &usable,
    };
    if let Some(best) = trigram_best(model, &bar, followers) {
        return Some(best);
    }
    let (id, count) = followers
        .ids
        .iter()
        .copied()
        .zip(followers.counts.iter().copied())
        .filter(|&(id, _)| usable(id))
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    (count >= MIN_SEEN && f64::from(count) >= f64::from(threshold) * followers.total).then_some(id)
}

/// How the user writes the word in the middle of a sentence.
fn surface(model: &Model, id: u32) -> String {
    let form = super::read::suffix(
        model,
        &super::read::SuffixQuery {
            id,
            typed: "",
            tail_prefix: "",
        },
    );
    // A case tail has its first letter lowercased: `aPI` was typed as `API`.
    let acronym = form.chars().nth(1).is_some_and(char::is_uppercase);
    let pronoun = form == "i" || form.starts_with("i'");
    if !acronym && !pronoun {
        return form;
    }
    let mut chars = form.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The bar a trigram follower has to clear, with who may be offered.
struct TrigramBar<'a> {
    pair: Option<u32>,
    threshold: f32,
    usable: &'a dyn Fn(u32) -> bool,
}

/// Best trigram follower over its pair, when it clears the bar.
fn trigram_best(
    model: &Model,
    bar: &TrigramBar<'_>,
    followers: &super::structures::Followers,
) -> Option<u32> {
    let pair = bar.pair?;
    let total = model.pair_total.get(pair as usize).copied().unwrap_or(0.0);
    let (id, count) = followers
        .ids
        .iter()
        .filter_map(|&id| {
            let count = model.tri.get(u64::from(pair) << 32 | u64::from(id))?;
            (bar.usable)(id).then_some((id, count))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    (count >= MIN_SEEN && count >= bar.threshold * total).then_some(id)
}
