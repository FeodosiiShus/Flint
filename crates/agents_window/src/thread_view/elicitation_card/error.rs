use gpui::{App, Context, SharedString};

use super::ElicitationCard;
use crate::thread::elicitation::FieldInput;

impl ElicitationCard {
    pub(super) fn submit_disabled(&self, cx: &App) -> bool {
        if self.attached.is_busy() {
            return true;
        }
        let [field] = self.elicitation.fields() else {
            return false;
        };
        matches!(
            field.input,
            FieldInput::Text { .. } | FieldInput::Number { .. }
        ) && !self.is_field_answered(0, cx)
    }

    fn field_of_error(&self, message: &str) -> Option<usize> {
        self.elicitation
            .fields()
            .iter()
            .enumerate()
            .find_map(|(index, field)| {
                let is_text_field = matches!(
                    field.input,
                    FieldInput::Text { .. } | FieldInput::Number { .. }
                );
                if !is_text_field {
                    return None;
                }
                message
                    .strip_prefix(field.title.as_ref())
                    .is_some_and(|rest| rest.starts_with(' '))
                    .then_some(index)
            })
    }

    fn clear_field_error(&mut self, cx: &mut Context<Self>) {
        if let Some(field_index) = self.error_field.take()
            && let Some(field) = self
                .text_fields
                .get(field_index)
                .and_then(Option::as_ref)
                .cloned()
        {
            field.update(cx, |field, cx| field.set_error(None::<SharedString>, cx));
        }
    }

    pub(super) fn clear_error(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.clear_field_error(cx);
    }

    pub(in crate::thread_view) fn set_error(
        &mut self,
        message: SharedString,
        cx: &mut Context<Self>,
    ) {
        self.clear_field_error(cx);
        let field = self.field_of_error(&message).and_then(|index| {
            self.text_fields
                .get(index)
                .and_then(Option::as_ref)
                .cloned()
                .map(|field| (index, field))
        });
        if let Some((field_index, field)) = field {
            field.update(cx, |field, cx| field.set_error(Some(message.clone()), cx));
            self.error_field = Some(field_index);
        }
        self.error = Some(message);
    }
}
