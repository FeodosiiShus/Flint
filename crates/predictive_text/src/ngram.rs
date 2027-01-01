//! Personal word n-gram model over the user's prompts, backed by a static web
//! prior. A port of omp's `ngram` engine (MIT, see `LICENSE-OMP`).
//!
//! - **Counts** (`model.rs`): prose words only (the gates of `prose.rs`), with
//!   their previous one or two prose words as context. Prompts that look typed
//!   count 1, pastes and logs count `Params::paste_weight`.
//! - **Ranking** (`query.rs`): word ids are lexicographic ranks, so a prefix is
//!   one id range; a Fenwick tree gives its unigram mass, a max segment tree
//!   its unigram top-k, id-sorted follower lists and the web CSR its bigram
//!   evidence, and an open-addressing table the trigram counts.
//! - **Confidence**: posterior of a word among every word under the prefix,
//!   including the prefix itself (`the|re` shows only when *there* clearly
//!   beats stopping at *the*), mixed with the prompt-local and session caches.
//! - **Next words** (`next_words.rs`): from the user's own counts only.
//! - **Hygiene**: words outside the web vocabulary and the dictionary need
//!   `Params::min_count` typed occurrences; rare misspellings fold into an
//!   edit-distance-1 real word at learn time; habitual slips of a word the user
//!   also types are never offered; pastes never make a word suggestible.

mod cache_scan;
mod canon;
mod case_tails;
mod flags;
mod hygiene;
#[cfg(test)]
mod hygiene_tests;
mod learn;
mod maintenance;
pub mod model;
mod model_tables;
pub mod next_words;
pub mod query;
mod query_helpers;
mod ranges;
mod session;
pub mod snapshot;
mod structures;
pub mod text;
mod vocab;
pub mod web;
