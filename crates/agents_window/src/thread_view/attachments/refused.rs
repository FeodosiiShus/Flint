//! A pasted picture for an agent that takes none: it stays in the message field with a note, and
//! the message waits until it is removed.

use super::*;

impl ComposerArea {
    pub(in crate::thread_view) fn holds_refused_pictures(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        // A picture in the answer to a question goes as a file, which every agent can read.
        let answers_question =
            !thread.message_refuses_request() && thread.message_text_question().is_some();
        if thread.may_accept_images() || answers_question {
            return false;
        }
        let text = self.composer.read(cx).text(cx);
        self.pasted_images
            .iter()
            .any(|pasted| text.contains(&image_marker(pasted.number)))
    }

    pub(in crate::thread_view) fn refused_pictures_note(&self, cx: &App) -> Option<Div> {
        self.holds_refused_pictures(cx).then(|| {
            div()
                .debug_selector(|| "pictures-not-taken".into())
                .pt(px(12.))
                .px(px(15.))
                .child(
                    Label::new("This agent takes no pictures. Remove the picture to send.")
                        .size(LabelSize::Small)
                        .color(Color::Error),
                )
        })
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
        if !has_pictures {
            return None;
        }
        let card = self
            .elicitation_cards
            .iter()
            .find(|card| card.read(cx).request_id() == request_id)?
            .clone();
        let images = self.pasted_images.clone();
        card.update(cx, |card, cx| card.answer_from_message(text, images, cx))
    }
}
