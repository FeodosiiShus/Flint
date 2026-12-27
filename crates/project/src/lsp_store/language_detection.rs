use super::{LspStore, LspStoreEvent};
use futures::FutureExt as _;
use gpui::{Context, Entity};
use language::{Buffer, ModelineSettings};
use std::sync::Arc;

impl LspStore {
    pub(super) fn detect_language_for_buffer(
        &mut self,
        buffer_handle: &Entity<Buffer>,
        cx: &mut Context<Self>,
    ) {
        // If the buffer has a language, set it and start the language server if we haven't already.
        let buffer = buffer_handle.read(cx);
        let Some(file) = buffer.file() else {
            return;
        };
        let content = buffer.as_rope();
        let modeline_settings = buffer.modeline().map(Arc::as_ref);

        let available_language = if let Some(ModelineSettings {
            mode: Some(mode_name),
            ..
        }) = modeline_settings
        {
            self.languages
                .available_language_for_modeline_name(mode_name)
                .map(|language| language.id())
        } else {
            None
        };
        let available_language = available_language
            .or_else(|| self.languages.language_for_file(file, Some(content), cx));
        if let Some(language_id) = available_language {
            if let Some(Ok(Ok(new_language))) =
                self.languages.load_language(language_id).now_or_never()
            {
                buffer_handle.update(cx, |buffer, _| {
                    buffer.set_content_language_detection_enabled(false);
                    buffer.set_language_chosen_by_user(false);
                });
                self.set_language_for_buffer(buffer_handle, new_language, cx);
            }
        } else {
            cx.emit(LspStoreEvent::LanguageDetected {
                buffer: buffer_handle.clone(),
                new_language: None,
            });
        }
    }
}
