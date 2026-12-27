//! A pasted picture for an agent that takes none: it stays in the message field with a note, and
//! the message waits until it is removed.

use super::*;
use crate::thread_view::elicitation_card::ElicitationCard;
use gpui::PromptLevel;

fn holds_marked(images: &[PastedImage], editor: &Entity<Editor>, cx: &App) -> bool {
    let text = editor.read(cx).text(cx);
    images
        .iter()
        .any(|pasted| text.contains(&image_marker(pasted.number)))
}

fn note(selector: &'static str, what_to_do: &str) -> Div {
    div().debug_selector(move || selector.into()).child(
        Label::new(format!("This agent takes no pictures. {what_to_do}"))
            .size(LabelSize::Small)
            .color(Color::Error),
    )
}

impl ComposerArea {
    pub(in crate::thread_view) fn holds_refused_pictures(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        // A picture in the answer to a question goes as a file, which every agent can read.
        let answers_question =
            !thread.message_refuses_request() && thread.message_text_question().is_some();
        if thread.may_accept_images() || answers_question {
            return false;
        }
        holds_marked(&self.pasted_images, &self.composer, cx)
    }

    fn holds_refused_queued_pictures(&self, cx: &App) -> bool {
        !self.thread.read(cx).may_accept_images()
            && self
                .queued_edit
                .as_ref()
                .is_some_and(|(editor, _)| holds_marked(&self.queued_edit_images, editor, cx))
    }

    pub(in crate::thread_view) fn refused_queued_pictures_note(&self, cx: &App) -> Option<Div> {
        self.holds_refused_queued_pictures(cx)
            .then(|| note("queued-pictures-not-taken", "Remove the picture to save."))
    }

    pub(in crate::thread_view) fn save_queued_edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.holds_refused_queued_pictures(cx) {
            return;
        }
        if let Some(changed) = self.changed_message(cx) {
            self.queued_edit = None;
            self.finish_queued_edit(Some(changed), window, cx);
        }
    }

    pub(in crate::thread_view) fn refused_pictures_note(&self, cx: &App) -> Option<Div> {
        self.holds_refused_pictures(cx).then(|| {
            note("pictures-not-taken", "Remove the picture to send.")
                .pt(px(12.))
                .px(px(15.))
        })
    }

    /// Keeps the text of an open box in its message, as the box goes with this view. A picture
    /// that the agent does not take can't wait with it, and the user is told.
    pub(crate) fn suspend_queued_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let refused = self.holds_refused_queued_pictures(cx);
        let Some(mut changed) = self.changed_message(cx) else {
            return;
        };
        if refused {
            changed.text = without_markers(&changed.text, &self.queued_edit_images).into();
            changed.images.clear();
            // Nothing to wait for: the one button only closes it.
            drop(window.prompt(
                PromptLevel::Warning,
                "The waiting message was kept without its picture",
                Some("This agent takes no pictures."),
                &["OK"],
                cx,
            ));
        }
        self.queued_edit = None;
        self.thread
            .update(cx, |thread, cx| thread.suspend_queued_edit(changed, cx));
    }

    /// Puts an answer whose pictures could not be saved back into the message field.
    pub(in crate::thread_view) fn take_back_answer(
        &mut self,
        card: &Entity<ElicitationCard>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((text, images)) = card.update(cx, |card, _| card.take_unsaved_message()) else {
            return;
        };
        let written_since = self.composer.read(cx).text(cx);
        let text = if written_since.is_empty() {
            text
        } else {
            format!("{text}\n{written_since}")
        };
        self.pasted_images.extend(images);
        self.composer.update(cx, |editor, cx| {
            editor.set_text(text, window, cx);
            editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
        });
        hide_image_markers(&self.composer, &self.pasted_images, window, cx);
    }

    /// Answers a question with the message and its pictures. `None` for a message without
    /// pictures, else whether the answer was taken.
    pub(in crate::thread_view) fn answer_with_pictures(
        &mut self,
        request_id: &serde_json::Value,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let has_pictures = self
            .pasted_images
            .iter()
            .any(|pasted| text.contains(&image_marker(pasted.number)));
        let card = self
            .elicitation_cards
            .iter()
            .find(|card| card.read(cx).request_id() == request_id)?
            .clone();
        // What waits in the card goes with an answer from the message field too.
        if !has_pictures && !card.read(cx).holds_attachments(cx) {
            return None;
        }
        let images = self.pasted_images.clone();
        card.update(cx, |card, cx| card.answer_from_message(text, images, cx))
    }
}
