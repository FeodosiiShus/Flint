use gpui::{Context, Window};

use super::{ComposerArea, ComposerEvent};

fn open_chooser_after_redraw(text: String, window: &mut Window, cx: &mut Context<ComposerArea>) {
    cx.on_next_frame(window, move |_, window, cx| {
        cx.on_next_frame(window, move |this, window, cx| {
            this.run_chooser_command(&text, window, cx);
        });
    });
}

impl ComposerArea {
    pub(super) fn run_opening_view_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self
            .thread
            .update(cx, |thread, _| thread.take_opening_view_command())
        else {
            return;
        };
        let text = prompt.text.to_string();
        let chooser = self.thread.read(cx).runs_chooser_command(&text);
        if chooser {
            open_chooser_after_redraw(text, window, cx);
        } else if !self.run_kiro_view_command(&text, window, cx)
            && !self.run_flint_command(&text, window, cx)
        {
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
