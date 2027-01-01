//! Typing help for prompt fields: word completion, next words from what the user
//! wrote before, and spelling corrections. No UI.
//!
//! The model is a port of omp's n-gram engine (MIT, see `LICENSE-OMP`); the
//! built-in word lists are described in `data/README.md`.

#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

mod apostrophes;
#[cfg(test)]
mod model_safety_tests;
mod ngram;
mod predictor;
mod profanity;
mod prose;
mod secrets;
#[cfg(target_os = "macos")]
mod spelling;
mod suggest;
#[cfg(test)]
mod tests;

use std::sync::Arc;

pub use predictor::Predictor;

/// The spelling service of the system.
pub trait SpellChecker: Send + Sync {
    /// The word to offer instead of the misspelled `word`, which ends `line`.
    fn correction(&self, line: &str, word: &str) -> Option<String>;
    /// Dictionary words that start with `prefix`.
    fn completions(&self, line: &str, prefix: &str) -> Vec<String>;
}

/// `NSSpellChecker` on macOS, nothing elsewhere.
pub fn system_spell_checker() -> Option<Arc<dyn SpellChecker>> {
    #[cfg(target_os = "macos")]
    {
        spelling::system()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Something to show behind the cursor and put there on accepting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// Bytes right before the cursor that accepting replaces: 0 for
    /// completions and next words, the misspelled word plus what follows it for
    /// a correction.
    pub replace: usize,
    /// What accepting puts there. For a correction, the corrected word plus the
    /// same trailing characters.
    pub insert: String,
    /// What to show behind the cursor is `insert` for a completion or next
    /// words, and only the corrected word (`first_word`) for a correction.
    pub kind: SuggestionKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionKind {
    Completion,
    NextWords,
    Correction,
}

impl Suggestion {
    /// The part of `insert` up to the end of its first word.
    pub fn first_word(&self) -> &str {
        let is_word =
            |c: char| prose::is_word_char(c) || matches!(c, '\u{2019}' | '\u{02BC}' | '-');
        let Some(start) = self.insert.find(is_word) else {
            return &self.insert;
        };
        let end = self
            .insert
            .get(start..)
            .and_then(|s| s.find(|c| !is_word(c)).map(|length| start + length))
            .unwrap_or(self.insert.len());
        self.insert.get(..end).unwrap_or(&self.insert)
    }
}
