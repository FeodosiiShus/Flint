//! The questions to the spell checker, set aside while the engine is locked and answered after.

use parking_lot::Mutex;
use predictive_text::SpellChecker;

/// A line and the word at its end.
type Question = Option<(String, String)>;

/// Stands in for the spell checker: notes what it is asked and says what was answered to that.
#[derive(Default)]
pub(super) struct Spelling {
    to_correct: Mutex<Question>,
    to_complete: Mutex<Question>,
    correction: Option<String>,
    completions: Vec<String>,
}

impl Spelling {
    /// Asks `spell` what was noted. Nothing when nothing was asked.
    pub(super) fn ask(&self, spell: &dyn SpellChecker) -> Option<Self> {
        let to_correct = self.to_correct.lock().clone();
        let to_complete = self.to_complete.lock().clone();
        if to_correct.is_none() && to_complete.is_none() {
            return None;
        }
        let correction = to_correct
            .as_ref()
            .and_then(|(line, word)| spell.correction(line, word));
        let completions = to_complete
            .as_ref()
            .map(|(line, prefix)| spell.completions(line, prefix))
            .unwrap_or_default();
        Some(Self {
            to_correct: Mutex::new(to_correct),
            to_complete: Mutex::new(to_complete),
            correction,
            completions,
        })
    }
}

/// Whether `asked` is the noted question; notes it when there is none yet.
fn is_noted(noted: &Mutex<Question>, line: &str, word: &str) -> bool {
    let mut noted = noted.lock();
    let (noted_line, noted_word) = noted.get_or_insert_with(|| (line.to_owned(), word.to_owned()));
    noted_line == line && noted_word == word
}

impl SpellChecker for Spelling {
    fn correction(&self, line: &str, word: &str) -> Option<String> {
        is_noted(&self.to_correct, line, word)
            .then(|| self.correction.clone())
            .flatten()
    }

    fn completions(&self, line: &str, prefix: &str) -> Vec<String> {
        if is_noted(&self.to_complete, line, prefix) {
            self.completions.clone()
        } else {
            Vec::new()
        }
    }
}
