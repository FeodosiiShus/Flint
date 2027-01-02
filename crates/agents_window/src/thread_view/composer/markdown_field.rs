use editor::actions::Newline;
use gpui::{Context, Window};
use message_code_blocks as code_blocks;

use super::ComposerArea;

impl ComposerArea {
    pub(super) fn newline_in_message_field(
        &mut self,
        _: &Newline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composer.update(cx, |editor, cx| {
            code_blocks::new_line(editor, window, cx);
        });
        cx.stop_propagation();
    }
}
