//! The prompts of the conversation, which Up and Down bring back into the composer.

use gpui::{App, Context, Window};

use super::{
    Completes as _,
    attachments::without_marker_numbers,
    composer::{ComposerArea, ComposerDraft},
};
use crate::thread::{AgentThread, ThreadEntry};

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
    /// What the user had not sent, most recent first.
    pub(super) drafts: Vec<ComposerDraft>,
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
        let mut prompts = earlier_prompts(self.thread.read(cx));
        if self.recalled.is_none() {
            if direction == Recall::Later {
                if self.below_drafts.is_empty() {
                    return false;
                }
                let draft = self.below_drafts.remove(0);
                let mut rest = std::mem::take(&mut self.below_drafts);
                self.keep_unsent(&mut rest, cx);
                self.restore_draft(draft, window, cx);
                self.below_drafts = rest;
                return true;
            }
            let Some(index) = prompts.len().checked_sub(1) else {
                return false;
            };
            let mut drafts = vec![ComposerDraft {
                text: self.composer.read(cx).text(cx),
                images: self.pasted_images.clone(),
            }];
            drafts.append(&mut self.below_drafts);
            let text = prompts.swap_remove(index);
            self.restore_draft(text.clone().into(), window, cx);
            self.recalled = Some(RecalledPrompt {
                index,
                text,
                drafts,
            });
            return true;
        }
        let Some(mut recalled) = self.recalled.take() else {
            return false;
        };
        let is_changed = recalled.text != self.composer.read(cx).text(cx);
        match direction {
            Recall::Earlier => {
                if is_changed {
                    if prompts.is_empty() {
                        self.recalled = Some(recalled);
                        return false;
                    }
                    let mut drafts = vec![ComposerDraft {
                        text: self.composer.read(cx).text(cx),
                        images: self.pasted_images.clone(),
                    }];
                    drafts.extend(recalled.drafts);
                    let index = prompts.len() - 1;
                    let text = prompts.swap_remove(index);
                    self.restore_draft(text.clone().into(), window, cx);
                    self.recalled = Some(RecalledPrompt {
                        index,
                        text,
                        drafts,
                    });
                    return true;
                }
                let Some(index) = recalled.index.min(prompts.len()).checked_sub(1) else {
                    self.recalled = Some(recalled);
                    return false;
                };
                let text = prompts.swap_remove(index);
                self.restore_draft(text.clone().into(), window, cx);
                self.recalled = Some(RecalledPrompt {
                    index,
                    text,
                    drafts: recalled.drafts,
                });
                true
            }
            Recall::Later => {
                if is_changed {
                    self.keep_unsent(&mut recalled.drafts, cx);
                }
                let index = recalled.index.min(prompts.len()) + 1;
                if index < prompts.len() {
                    let text = prompts.swap_remove(index);
                    self.restore_draft(text.clone().into(), window, cx);
                    self.recalled = Some(RecalledPrompt {
                        index,
                        text,
                        drafts: recalled.drafts,
                    });
                    true
                } else {
                    if recalled.drafts.is_empty() {
                        self.recalled = Some(recalled);
                        return false;
                    }
                    let mut drafts = recalled.drafts;
                    let draft = drafts.remove(0);
                    self.restore_draft(draft, window, cx);
                    self.below_drafts = drafts;
                    true
                }
            }
        }
    }

    /// Puts what is in the composer behind the other `drafts`, so that Down comes back to it.
    fn keep_unsent(&self, drafts: &mut Vec<ComposerDraft>, cx: &App) {
        let draft = ComposerDraft {
            text: self.composer.read(cx).text(cx),
            images: self.pasted_images.clone(),
        };
        if !draft.is_empty() && !drafts.contains(&draft) {
            drafts.push(draft);
        }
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
            .filter(|_| self.shows_recalled_prompt(cx))
            .and_then(|recalled| recalled.drafts.first())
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
            let text = match thread.entries.user_image_numbers(index) {
                Some(numbers) => without_marker_numbers(text, numbers.iter().copied()),
                None => text.to_string(),
            };
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_string())
        })
        .collect::<Vec<_>>();
    prompts.dedup();
    prompts
}
