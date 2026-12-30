//! The words likely to follow, from the user's own counts only.

use super::model::Model;

/// A follower has to be seen this often before it is predicted.
const MIN_SEEN: f32 = 2.0;
/// Longest chain of predicted words.
const MAX_WORDS: usize = 4;

/// The chain of words following `v` (itself after `u`), each with at least
/// `threshold` probability after the two words before it.
pub fn phrase(model: &Model, mut u: Option<u32>, mut v: u32, threshold: f32) -> Vec<String> {
    let mut words = Vec::new();
    while words.len() < MAX_WORDS {
        let Some(next) = follower(model, u, v, threshold) else {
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
fn follower(model: &Model, u: Option<u32>, v: u32, threshold: f32) -> Option<u32> {
    let followers = model.followers_of(v)?;
    let usable = |id: u32| id != v && model.eligible(id);
    let pair = u.and_then(|u| model.pairs.get(u64::from(u) << 32 | u64::from(v)));
    if let Some(pair) = pair {
        let total = model.pair_total[pair as usize];
        let best = followers
            .ids
            .iter()
            .filter_map(|&id| {
                let count = model.tri.get(u64::from(pair) << 32 | u64::from(id))?;
                usable(id).then_some((id, count))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((id, count)) = best
            && count >= MIN_SEEN
            && count >= threshold * total
        {
            return Some(id);
        }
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
