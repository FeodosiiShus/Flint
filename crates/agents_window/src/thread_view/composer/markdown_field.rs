use editor::actions::Newline;
use gpui::{Context, Window};

use super::ComposerArea;
use crate::typing::code_blocks;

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
