use gpui::{App, Context, FocusHandle, Focusable as _, Window};

use super::ElicitationCard;

pub(super) struct OptionFocus {
    pub(super) handle: FocusHandle,
    pub(super) value: String,
}

impl ElicitationCard {
    pub(super) fn option_focus(
        &self,
        field_index: usize,
        option_index: usize,
    ) -> Option<&FocusHandle> {
        self.option_focuses
            .get(field_index)
            .and_then(|options| options.get(option_index))
            .map(|option| &option.handle)
    }

    pub(super) fn focused_option(&self, window: &Window) -> Option<(usize, String)> {
        self.option_focuses
            .iter()
            .enumerate()
            .find_map(|(field_index, options)| {
                options
                    .iter()
                    .find(|option| option.handle.is_focused(window))
                    .map(|option| (field_index, option.value.clone()))
            })
    }

    pub(super) fn focus_option(
        &self,
        field_index: usize,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let option = self
            .option_focuses
            .get(field_index)
            .and_then(|options| options.iter().find(|option| option.value == value));
        if let Some(option) = option {
            window.focus(&option.handle, cx);
        }
    }

    fn focus_targets(&self, cx: &App) -> Vec<FocusHandle> {
        let mut targets = Vec::new();
        for field_index in 0..self.elicitation.fields().len() {
            if let Some(options) = self.option_focuses.get(field_index) {
                targets.extend(options.iter().map(|option| option.handle.clone()));
            }
            if let Some(editor) = self.text_editors.get(field_index).and_then(Option::as_ref) {
                targets.push(editor.focus_handle(cx));
            }
            if let Some(editor) = self.other_editors.get(field_index).and_then(Option::as_ref) {
                targets.push(editor.focus_handle(cx));
            }
        }
        targets
    }

    pub(super) fn go_to_field(
        &mut self,
        field_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.current_field = field_index;
        let handle = self
            .option_focuses
            .get(field_index)
            .and_then(|options| options.first())
            .map(|option| option.handle.clone())
            .or_else(|| {
                self.text_editors
                    .get(field_index)
                    .and_then(Option::as_ref)
                    .map(|editor| editor.focus_handle(cx))
            })
            .or_else(|| {
                self.other_editors
                    .get(field_index)
                    .and_then(Option::as_ref)
                    .map(|editor| editor.focus_handle(cx))
            })
            .unwrap_or_else(|| self.focus_handle.clone());
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Moves to the next or previous option or field, around the ends.
    pub(super) fn move_focus(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let targets = self.focus_targets(cx);
        let Some(last) = targets.len().checked_sub(1) else {
            return;
        };
        let focused = targets.iter().position(|handle| handle.is_focused(window));
        let next = match (focused, forward) {
            (Some(index), true) if index < last => index + 1,
            (Some(_) | None, true) => 0,
            (Some(index), false) if index > 0 => index - 1,
            (Some(_) | None, false) => last,
        };
        if let Some(handle) = targets.get(next) {
            window.focus(handle, cx);
        }
    }
}
