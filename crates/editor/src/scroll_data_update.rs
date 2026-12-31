use std::time::Duration;

use gpui::{Context, Task, Window};

use crate::{Editor, inlays::inlay_hints::InlayHintRefreshReason};

impl Editor {
    pub(crate) fn update_data_on_scroll(
        &mut self,
        debounce: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if debounce {
            self.post_scroll_update = cx.spawn_in(window, async move |editor, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                editor
                    .update_in(cx, |editor, window, cx| {
                        editor.do_update_data_on_scroll(window, cx);
                    })
                    .ok();
            });
        } else {
            self.post_scroll_update = Task::ready(());
            self.do_update_data_on_scroll(window, cx);
        }
    }

    fn do_update_data_on_scroll(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.register_visible_buffers(cx);
        self.colorize_brackets(false, cx);
        self.refresh_inlay_hints(InlayHintRefreshReason::NewLinesShown, cx);
        self.resolve_visible_code_lenses(cx);

        if !self.buffer().read(cx).is_singleton() || self.needs_initial_data_update {
            self.needs_initial_data_update = false;
            self.update_lsp_data(None, window, cx);
        }
    }
}
