//! The words likely to follow, from the user's own counts only.

use super::model::Model;

/// A follower has to be seen this often before it is predicted.
const MIN_SEEN: f32 = 2.0;
/// Longest chain of predicted words.
const MAX_WORDS: usize = 4;

/// One step of the follower chain: the two previous words and the bar.
struct FollowerQuery {
    u: Option<u32>,
    v: u32,
    threshold: f32,
}

/// Where a predicted phrase starts.
pub struct PhraseStart {
    pub u: Option<u32>,
    pub v: u32,
    pub threshold: f32,
}

/// The chain of words following `v` (itself after `u`), each with at least
/// `threshold` probability after the two words before it.
pub fn phrase(model: &Model, start: &PhraseStart) -> Vec<String> {
    let (mut u, mut v, threshold) = (start.u, start.v, start.threshold);
    let mut words = Vec::new();
    while words.len() < MAX_WORDS {
        let query = FollowerQuery { u, v, threshold };
        let Some(next) = follower(model, &query) else {
            break;
        };
        words.push(surface(model, next));
        u = Some(v);
        v = next;
    }
    words
}

/// Best trigram follower under `pair` among `followers` ids, when usable.
fn trigram_best(model: &Model, query: &TrigramQuery<'_>) -> Option<(u32, f32)> {
    query
        .followers
        .ids
        .iter()
        .filter_map(|&id| {
            let count = model
                .trigrams
                .tri
                .get(u64::from(query.pair) << 32 | u64::from(id))?;
            (query.usable)(id).then_some((id, count))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// Everything a trigram-best lookup needs besides the model.
struct TrigramQuery<'a> {
    pair: u32,
    followers: &'a super::structures::Followers,
    usable: &'a dyn Fn(u32) -> bool,
}

/// The likeliest follower: by trigram when the two words before are known,
/// else by bigram.
fn follower(model: &Model, query: &FollowerQuery) -> Option<u32> {
    let FollowerQuery { u, v, threshold } = *query;
    let followers = model.followers_of(v)?;
    let usable = |id: u32| id != v && model.eligible(id);
    let pair = u.and_then(|u| model.trigrams.pairs.get(u64::from(u) << 32 | u64::from(v)));
    if let Some(pair) = pair
        && let Some((id, count)) = trigram_best(
            model,
            &TrigramQuery {
                pair,
                followers,
                usable: &usable,
            },
        )
    {
        let total = model
            .trigrams
            .pair_total
            .get(pair as usize)
            .copied()
            .unwrap_or(0.0);
        if count >= MIN_SEEN && count >= threshold * total {
            return Some(id);
        }
    }
    bigram_best(followers, &usable, threshold)
}

/// Best bigram follower clearing `MIN_SEEN` and the threshold share.
fn bigram_best(
    followers: &super::structures::Followers,
    usable: &dyn Fn(u32) -> bool,
    threshold: f32,
) -> Option<u32> {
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
    let form = model.suffix(id, "", "");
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
