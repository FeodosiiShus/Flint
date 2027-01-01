//! The words likely to follow, from the user's own counts only.

use super::{model::Model, structures::Followers};

/// A follower has to be seen this often before it is predicted.
const MIN_SEEN: f32 = 2.0;
/// Longest chain of predicted words.
const MAX_WORDS: usize = 4;

/// Where a chain of next words starts.
pub struct Start<'a> {
    /// The model holding the learned counts.
    pub model: &'a Model,
    /// The word before `v`, when known.
    pub u: Option<u32>,
    /// The word right before the cursor.
    pub v: u32,
    /// Minimum trigram share for a follower to be suggested.
    pub threshold: f32,
}

/// The chain of words following `v` (itself after `u`), each with at least
/// `threshold` probability after the two words before it.
pub fn phrase(start: Start<'_>) -> Vec<String> {
    let model = start.model;
    let mut chain = Chain {
        model: start.model,
        u: start.u,
        v: start.v,
        threshold: start.threshold,
    };
    let mut words = Vec::new();
    while words.len() < MAX_WORDS {
        let Some(next) = chain.next() else {
            break;
        };
        words.push(surface(model, next));
        chain.advance(next);
    }
    words
}

/// State of one prediction chain: the model and the last two words.
struct Chain<'a> {
    model: &'a Model,
    u: Option<u32>,
    v: u32,
    threshold: f32,
}

impl Chain<'_> {
    /// Move the chain on by one word.
    fn advance(&mut self, next: u32) {
        self.u = Some(self.v);
        self.v = next;
    }

    /// The likeliest follower: by trigram when the two words before are known,
    /// else by bigram.
    fn next(&self) -> Option<u32> {
        let followers = self.model.followers_of(self.v)?;
        self.by_trigram(followers)
            .or_else(|| self.by_bigram(followers))
    }

    /// Best trigram follower after `u, v`, when it clears the threshold.
    fn by_trigram(&self, followers: &Followers) -> Option<u32> {
        let pair = self.pair()?;
        let &total = self.model.pair_total.get(pair as usize)?;
        let (id, count) = best_trigram(self, pair, followers)?;
        (count >= MIN_SEEN && count >= self.threshold * total).then_some(id)
    }

    /// Best bigram follower, when it clears the threshold.
    fn by_bigram(&self, followers: &Followers) -> Option<u32> {
        let (id, count) = best_bigram(self, followers)?;
        let seen = count >= MIN_SEEN;
        let likely = f64::from(count) >= f64::from(self.threshold) * followers.total;
        (seen && likely).then_some(id)
    }

    /// Trigram pair index for `u, v`.
    fn pair(&self) -> Option<u32> {
        let u = self.u?;
        self.model.pairs.get(u64::from(u) << 32 | u64::from(self.v))
    }
}

/// Most frequent usable trigram follower of the chain's pair.
fn best_trigram(chain: &Chain<'_>, pair: u32, followers: &Followers) -> Option<(u32, f32)> {
    followers
        .ids
        .iter()
        .filter_map(|&id| {
            let count = chain.model.tri.get(u64::from(pair) << 32 | u64::from(id))?;
            (id != chain.v && chain.model.eligible(id)).then_some((id, count))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// Most frequent usable bigram follower of the chain's last word.
fn best_bigram(chain: &Chain<'_>, followers: &Followers) -> Option<(u32, f32)> {
    followers
        .ids
        .iter()
        .copied()
        .zip(followers.counts.iter().copied())
        .filter(|&(id, _)| id != chain.v && chain.model.eligible(id))
        .max_by(|a, b| a.1.total_cmp(&b.1))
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
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => form,
    }
}
