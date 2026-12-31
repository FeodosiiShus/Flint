use gpui::Context;
use text::BufferId;

use crate::Editor;

impl Editor {
    pub(crate) fn register_visible_buffers(&mut self, cx: &mut Context<Self>) {
        if !self.lsp_data_enabled() || !self.register_buffers_with_lsp {
            return;
        }
        let visible_buffers: Vec<_> = self
            .visible_buffers(cx)
            .into_iter()
            .filter(|buffer| self.is_lsp_relevant(buffer.read(cx).file(), cx))
            .collect();
        for visible_buffer in visible_buffers {
            self.register_buffer(visible_buffer.read(cx).remote_id(), cx);
        }
    }

    pub(crate) fn register_buffer(&mut self, buffer_id: BufferId, cx: &mut Context<Self>) {
        if !self.lsp_data_enabled() || !self.register_buffers_with_lsp {
            return;
        }

        if !self.registered_buffers.contains_key(&buffer_id)
            && let Some(project) = self.project.as_ref()
        {
            if let Some(buffer) = self.buffer.read(cx).buffer(buffer_id) {
                project.update(cx, |project, cx| {
                    self.registered_buffers.insert(
                        buffer_id,
                        project.register_buffer_with_language_servers(&buffer, cx),
                    );
                });
            } else {
                self.registered_buffers.remove(&buffer_id);
            }
        }
    }
}
