//! Predictive typing ("T9") in the prompt fields: the offered text behind the cursor, its
//! actions, and what is learned from sent prompts.
//!
//! The offer is painted over the field, not inlaid into its text: it then can't move a line,
//! grow the field, or end up in what is sent or copied.

pub(crate) mod code_blocks;
pub(crate) mod links;
mod engine;
mod field;
mod spelling;

pub(crate) use engine::{init, learn};
pub(crate) use field::field;
#[cfg(test)]
pub(crate) use {engine::use_spell_checker, field::painted};

gpui::actions!(
    predictive_typing,
    [
        /// Puts the offered text into the prompt.
        AcceptPrediction,
        /// Puts only the first offered word into the prompt.
        AcceptNextWord,
        /// Offers another word or phrase.
        NextPrediction,
        /// Offers the word or phrase before this one.
        PreviousPrediction,
        /// Hides the offered text until the prompt changes.
        DismissPrediction,
        /// Removes the offered word, or the word before the cursor, from what was learned.
        ForgetWord,
        /// Forgets everything predictive typing has learned on this computer.
        ClearLearnedWords,
    ]
);
