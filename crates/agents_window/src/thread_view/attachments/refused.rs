//! A pasted picture for an agent that takes none: it stays in the message field with a note, and
//! the message waits until it is removed.

use super::*;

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
