//! Predictive typing ("T9") in the prompt fields: the offered text behind the cursor, its
//! actions, and what is learned from sent prompts.
//!
//! The offer is painted over the field, not inlaid into its text: it then can't move a line,
//! grow the field, or end up in what is sent or copied.

use message_code_blocks as code_blocks;
mod engine;
mod field;
pub(crate) mod links;
mod spelling;

pub(crate) use engine::{init, learn};
pub(crate) use field::{field, field_for_editor, silence};

/// Pastes what a field treats in its own way: code into a block, and an address over words.
pub(crate) fn paste(
    editor: &gpui::Entity<editor::Editor>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> bool {
    code_blocks::paste(editor, window, cx) || links::paste(editor, window, cx)
}
#[cfg(test)]
pub(crate) use {
    engine::use_spell_checker,
    field::{PaintedSegment, painted, painted_lines},
};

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
