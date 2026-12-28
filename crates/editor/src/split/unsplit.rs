use gpui::{Context, Focusable as _, Window};

use super::SplittableEditor;

impl SplittableEditor {
    pub(super) fn unsplit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lhs_had_focus = self.lhs.as_ref().is_some_and(|lhs| {
            lhs.editor
                .read(cx)
                .focus_handle(cx)
                .contains_focused(window, cx)
        });
        let Some(lhs) = self.lhs.take() else {
            return;
        };

        // Converting an anchor set by the other side relies on split state that the teardown below removes.
        Self::unshare_scroll_anchors(&lhs.editor, &self.rhs_editor, cx);

        lhs.editor.update(cx, |editor, _| {
            editor.set_on_local_selections_changed(None);
        });

        self.rhs_editor.update(cx, |rhs, cx| {
            rhs.set_on_local_selections_changed(None);
            rhs.set_delegate_expand_excerpts(false);
            rhs.buffer().update(cx, |buffer, cx| {
                buffer.set_show_deleted_hunks(true, cx);
                buffer.set_use_extended_diff_range(false, cx);
            });
            rhs.display_map.update(cx, |dm, cx| {
                dm.set_companion(None, cx);
            });
        });
        if lhs_had_focus {
            self.rhs_editor.read(cx).focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }
}
