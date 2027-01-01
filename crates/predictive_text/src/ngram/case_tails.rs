//! Non-plain case tails per word id: which casing a word was typed in
//! (`aPI`, `pRs`) and how often. Split out of `model.rs`.

use super::structures::FastMap;

/// What a case query asks about one word. `prior` is the matching entry of
/// `Params::case_prior` (or its complement); `plain` says the typed tail
/// is the lowercase key itself.
pub struct CaseInput<'a> {
    pub tail_prefix: &'a str,
    pub plain: bool,
    pub prior: f64,
}

/// A case-probability query: everything about the word besides the typed tail.
pub(super) struct CaseProb<'a> {
    pub(super) id: u32,
    pub(super) count: f32,
    pub(super) strength: f64,
    pub(super) input: &'a CaseInput<'a>,
}

/// Everything a suffix query asks about one word.
pub(super) struct SuffixQuery<'a> {
    pub(super) word: &'a str,
    pub(super) id: u32,
    pub(super) typed: &'a str,
    pub(super) tail_prefix: &'a str,
    pub(super) count: f32,
}

/// What the best case form of a word is chosen against.
struct BestTail<'a> {
    tail_prefix: &'a str,
    plain_best: Option<&'a str>,
    plain_count: f64,
}

/// Seen case tails: word id → (form, weighted count).
#[derive(Clone, Default)]
pub(super) struct CaseTails {
    forms: FastMap<u32, Vec<(Box<str>, f32)>>,
}

impl CaseTails {
    /// Iterate the seen forms (snapshot encoding).
    pub(super) fn iter(&self) -> impl Iterator<Item = (&u32, &Vec<(Box<str>, f32)>)> {
        self.forms.iter()
    }

    /// Word ids with seen forms (snapshot `keep` marks).
    pub(super) fn ids(&self) -> impl Iterator<Item = &u32> {
        self.forms.keys()
    }

    /// Number of words with seen forms.
    pub(super) fn len(&self) -> usize {
        self.forms.len()
    }

    /// Seen forms of `id`, in insertion order.
    pub(super) fn of(&self, id: u32) -> Option<&Vec<(Box<str>, f32)>> {
        self.forms.get(&id)
    }

    /// Record one occurrence of `tail` as a casing of `id`.
    pub(super) fn record(&mut self, id: u32, tail: &str, weight: f32) {
        let forms = self.forms.entry(id).or_default();
        if let Some(entry) = forms.iter_mut().find(|(form, _)| **form == *tail) {
            entry.1 += weight;
        } else {
            forms.push((tail.into(), weight));
        }
    }

    /// Drop every seen form of `id` (word forgotten).
    pub(super) fn remove(&mut self, id: u32) {
        self.forms.remove(&id);
    }

    /// Insert forms restored from a snapshot.
    pub(super) fn insert(&mut self, id: u32, forms: Vec<(Box<str>, f32)>) {
        self.forms.insert(id, forms);
    }

    /// Take the forms out, mapped through `remap`.
    pub(super) fn take_remapped(&mut self, remap: &[u32]) -> FastMap<u32, Vec<(Box<str>, f32)>> {
        std::mem::take(&mut self.forms)
            .into_iter()
            .filter_map(|(id, forms)| remap.get(id as usize).map(|&new| (new, forms)))
            .collect()
    }

    /// Put forms back after a remap, replacing any present.
    pub(super) fn restore(&mut self, forms: FastMap<u32, Vec<(Box<str>, f32)>>) {
        self.forms = forms;
    }

    /// P(typed case tail | word): share of the word's occurrences whose tail
    /// is compatible with how the prefix was typed, smoothed toward `prior`.
    pub(super) fn prob(&self, query: &CaseProb<'_>) -> f64 {
        let count = f64::from(query.count);
        let id = query.id;
        let input = query.input;
        let strength = query.strength;
        let mut other = 0.0f64;
        let mut compatible = 0.0f64;
        if let Some(tails) = self.of(id) {
            for (tail, n) in tails {
                other += f64::from(*n);
                if tail.starts_with(input.tail_prefix) {
                    compatible += f64::from(*n);
                }
            }
        }
        if input.plain {
            compatible += count - other;
        }
        (compatible + strength * input.prior) / (count + strength)
    }

    /// Surface suffix of `word` after `typed`: the most frequent seen form
    /// compatible with the typed case, else the lowercase rest (uppercased
    /// when the prefix is ALLCAPS). `count` is the word's weighted count.
    pub(super) fn suffix(&self, query: &SuffixQuery<'_>) -> String {
        let word = query.word;
        let id = query.id;
        let typed = query.typed;
        let tail_prefix = query.tail_prefix;
        let count = query.count;
        let k = typed.chars().count();
        let word_head_end = word.char_indices().nth(k).map_or(word.len(), |(at, _)| at);
        let head = word.get(..word_head_end).unwrap_or(word);
        let plain_best = (tail_prefix == head).then_some(word);
        let plain_count = self.plain_count(id, count, plain_best.is_some());
        let best = self.best_tail(
            id,
            &BestTail {
                tail_prefix,
                plain_best,
                plain_count,
            },
        );
        match best {
            Some(form) => form.chars().skip(k).collect(),
            None => plain_suffix(word.get(word_head_end..).unwrap_or(word), typed, k),
        }
    }

    /// Occurrences of `id` typed in plain case, when the plain form is a
    /// candidate at all.
    fn plain_count(&self, id: u32, count: f32, has_plain: bool) -> f64 {
        if !has_plain {
            return 0.0;
        }
        let tailed: f64 = self
            .of(id)
            .map_or(0.0, |tails| tails.iter().map(|(_, n)| f64::from(*n)).sum());
        f64::from(count) - tailed
    }

    /// Most frequent seen case form of `id` compatible with the typed
    /// prefix, beating the plain form's count when there is one.
    fn best_tail<'a>(&'a self, id: u32, query: &BestTail<'a>) -> Option<&'a str> {
        let mut best = query.plain_best;
        let mut best_count = query.plain_count;
        if let Some(tails) = self.of(id) {
            for (tail, n) in tails {
                if f64::from(*n) > best_count && tail.starts_with(query.tail_prefix) {
                    best = Some(tail.as_ref());
                    best_count = f64::from(*n);
                }
            }
        }
        best
    }

    /// Heap bytes held by the forms.
    #[cfg(test)]
    pub(super) fn heap_bytes(&self) -> usize {
        self.forms
            .values()
            .map(|forms| forms.iter().map(|(f, _)| f.len() + 24).sum::<usize>() + 48)
            .sum()
    }
}

/// Lowercase remainder `rest` of a word after `typed` (`k` characters),
/// uppercased when the typed prefix is ALLCAPS.
pub fn plain_suffix(rest: &str, typed: &str, k: usize) -> String {
    if k >= 2 && typed.chars().any(char::is_alphabetic) && !typed.chars().any(char::is_lowercase) {
        rest.to_uppercase()
    } else {
        rest.to_owned()
    }
}
