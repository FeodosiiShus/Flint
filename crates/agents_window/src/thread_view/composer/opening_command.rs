use gpui::{Context, Window};

use super::{ComposerArea, ComposerEvent};

impl ComposerArea {
    pub(super) fn run_opening_view_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self
            .thread
            .update(cx, |thread, _| thread.take_opening_view_command())
        else {
            return;
        };
        let text = prompt.text.to_string();
        let chooser = self.run_chooser_command(&text, window, cx);
        let consumed = chooser
            || self.run_kiro_view_command(&text, window, cx)
            || self.run_flint_command(&text, window, cx);
        if !consumed {
            self.thread
                .update(cx, |thread, _| thread.restore_opening_prompt(prompt));
            return;
        }
        self.thread
            .update(cx, |thread, cx| thread.finish_opening_view_command(cx));
        if !chooser {
            cx.emit(ComposerEvent::Sent);
        }
    }
}
