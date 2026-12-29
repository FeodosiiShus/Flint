use editor::actions::Newline;
use gpui::{Context, Window};

use super::ComposerArea;

impl ComposerArea {
    pub(super) fn newline_in_message_field(
        &mut self,
        action: &Newline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composer.update(cx, |editor, cx| {
            editor.newline(action, window, cx);
            editor.clear_indent_after_closing_fence(window, cx);
        });
        cx.stop_propagation();
    }
}
