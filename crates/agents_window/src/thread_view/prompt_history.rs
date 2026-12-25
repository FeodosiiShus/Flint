//! The prompts of the conversation, which Up and Down bring back into the composer.

use gpui::{App, Context, Window};

use super::{
    attachments::{numbered_images, without_markers},
    composer::{ComposerArea, ComposerDraft},
};
use crate::thread::{AgentThread, ThreadEntry, message_queue::UserMessage};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Recall {
    Earlier,
    Later,
}

/// An earlier prompt that is shown in place of what the user has not sent.
pub(super) struct RecalledPrompt {
    /// Its place among the [`earlier_prompts`].
    index: usize,
    text: String,
    draft: ComposerDraft,
}

impl ComposerArea {
    /// Shows the prompt before or after the one shown, and after the last one what the user had
    /// not sent. False when the key moves the cursor instead.
    pub(super) fn recall_prompt(
        &mut self,
        direction: Recall,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_searching_files(cx) || !self.is_cursor_at_edge(direction, cx) {
            return false;
        }
        if !self.shows_recalled_prompt(cx) {
            // One that was changed is a draft of its own.
            self.recalled = None;
        }
        let mut prompts = earlier_prompts(self.thread.read(cx));
        let shown = self
            .recalled
            .as_ref()
            .map(|recalled| recalled.index.min(prompts.len()));
        let index = match direction {
            Recall::Earlier => shown.unwrap_or(prompts.len()).checked_sub(1),
            Recall::Later => shown.map(|index| index + 1),
        };
        let Some(index) = index else {
            return false;
        };
        let draft = match self.recalled.take() {
            Some(recalled) => recalled.draft,
            None => self.draft(cx),
        };
        if index < prompts.len() {
            let text = prompts.swap_remove(index);
            self.restore_draft(text.clone().into(), window, cx);
            self.recalled = Some(RecalledPrompt { index, text, draft });
        } else {
            self.restore_draft(draft, window, cx);
        }
        true
    }

    /// Whether the composer holds an earlier prompt that was not changed.
    pub(super) fn shows_recalled_prompt(&self, cx: &App) -> bool {
        self.recalled
            .as_ref()
            .is_some_and(|recalled| recalled.text == self.composer.read(cx).text(cx))
    }

    /// What the user has not sent, while an earlier prompt is shown in its place.
    pub(super) fn draft_behind_recalled_prompt<'a>(
        &'a self,
        cx: &App,
    ) -> Option<&'a ComposerDraft> {
        self.recalled
            .as_ref()
            .filter(|recalled| {
                !recalled.draft.text.trim().is_empty() && self.shows_recalled_prompt(cx)
            })
            .map(|recalled| &recalled.draft)
    }

    /// Whether there is no line to go to in `direction`, counting the rows of wrapped lines.
    fn is_cursor_at_edge(&self, direction: Recall, cx: &mut App) -> bool {
        self.composer.update(cx, |editor, cx| {
            let snapshot = editor.display_snapshot(cx);
            let selection = editor.selections.newest_display(&snapshot);
            let row = selection.head().row();
            selection.is_empty()
                && match direction {
                    Recall::Earlier => row.0 == 0,
                    Recall::Later => row == snapshot.max_point().row(),
                }
        })
    }
}

/// The prompts of the conversation, the first one first. One sent twice in a row is there once,
/// and their images are left out.
fn earlier_prompts(thread: &AgentThread) -> Vec<String> {
    let mut prompts = thread
        .entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let ThreadEntry::User { text } = entry else {
                return None;
            };
            let message = UserMessage {
                text: text.clone(),
                images: thread
                    .entries
                    .user_images(index)
                    .map(<[_]>::to_vec)
                    .unwrap_or_default(),
            };
            let text = without_markers(text, &numbered_images(&message));
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_string())
        })
        .collect::<Vec<_>>();
    prompts.dedup();
    prompts
}
