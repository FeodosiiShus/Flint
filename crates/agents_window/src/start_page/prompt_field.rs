use editor::actions::Newline;
use gpui::{Context, Window};

use crate::AgentsWindow;

impl AgentsWindow {
    pub(super) fn newline_in_prompt(
        &mut self,
        action: &Newline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prompt_editor.update(cx, |editor, cx| {
            editor.newline(action, window, cx);
            editor.clear_indent_after_closing_fence(window, cx);
        });
        cx.stop_propagation();
    }
}
