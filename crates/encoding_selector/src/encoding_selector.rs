#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
use editor::Editor;
use encoding_rs::Encoding;
use fuzzy::{StringMatch, StringMatchCandidate, match_strings};
use gpui::{
    App, AppContext, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, ParentElement, Render, Task, WeakEntity, Window, actions,
};
use language::Buffer;
use picker::highlighted_match_with_paths::search_match_style;
use picker::{Picker, PickerDelegate};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use ui::{HighlightedLabel, ListItem, ListItemSpacing, PopupRowStyle, prelude::*};
use util::ResultExt;
use workspace::{
    ModalView, Workspace,
    notifications::{NotificationId, simple_message_notification::MessageNotification},
};

actions!(
    encoding_selector,
    [
        /// Toggles the encoding selector modal.
        Toggle
    ]
);

pub fn init(cx: &mut App) {
    cx.observe_new(EncodingSelector::register).detach();
}

pub struct EncodingSelector {
    picker: Entity<Picker<EncodingSelectorDelegate>>,
}

impl EncodingSelector {
    fn register(
        workspace: &mut Workspace,
        _window: Option<&mut Window>,
        _: &mut Context<Workspace>,
    ) {
        workspace.register_action(move |workspace, _: &Toggle, window, cx| {
            Self::toggle(workspace, window, cx);
        });
    }

    pub fn toggle(
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<()> {
        let buffer = workspace
            .active_item(cx)?
            .act_as::<Editor>(cx)?
            .read(cx)
            .active_buffer(cx)?;

        if workspace.project().read(cx).is_shared() {
            static NEXT_NOTIFICATION: AtomicU64 = AtomicU64::new(0);
            let id = NotificationId::composite::<EncodingSelector>((
                "note",
                NEXT_NOTIFICATION.fetch_add(1, Ordering::Relaxed),
            ));
            workspace.show_notification(id.clone(), cx, |cx| {
                cx.new(|cx| {
                    MessageNotification::new("Cannot change encoding during collaboration", cx)
                        .content_icon(IconName::Warning, Color::Warning)
                        .show_suppress_button(false)
                })
            });
            cx.spawn(async move |workspace, cx| {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                workspace
                    .update(cx, |workspace, cx| {
                        workspace.dismiss_notification(&id, cx);
                    })
                    .ok();
            })
            .detach();
            return Some(());
        }

        workspace.toggle_modal(window, cx, move |window, cx| {
            EncodingSelector::new(buffer, window, cx)
        });
        Some(())
    }

    fn new(buffer: Entity<Buffer>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let delegate = EncodingSelectorDelegate::new(cx.entity().downgrade(), buffer, cx);
        let picker = cx.new(|cx| Picker::uniform_list(delegate, window, cx));
        Self { picker }
    }
}

impl Render for EncodingSelector {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl gpui::IntoElement {
        v_flex()
            .key_context("EncodingSelector")
            .child(self.picker.clone())
    }
}

impl Focusable for EncodingSelector {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.picker.focus_handle(cx)
    }
}

impl EventEmitter<DismissEvent> for EncodingSelector {}
impl ModalView for EncodingSelector {}

pub struct EncodingSelectorDelegate {
    encoding_selector: WeakEntity<EncodingSelector>,
    buffer: Entity<Buffer>,
    encodings: Vec<&'static Encoding>,
    match_candidates: Arc<Vec<StringMatchCandidate>>,
    matches: Vec<StringMatch>,
    selected_index: usize,
}

impl EncodingSelectorDelegate {
    fn new(
        encoding_selector: WeakEntity<EncodingSelector>,
        buffer: Entity<Buffer>,
        cx: &App,
    ) -> Self {
        let mut encodings = available_encodings();
        let current_encoding = buffer.read(cx).encoding();
        if let Some(index) = encodings
            .iter()
            .position(|encoding| encoding.name() == current_encoding.name())
        {
            let current = encodings.remove(index);
            encodings.insert(0, current);
        }
        let match_candidates = encodings
            .iter()
            .enumerate()
            .map(|(id, enc)| StringMatchCandidate::new(id, enc.name()))
            .collect::<Vec<_>>();
        Self {
            encoding_selector,
            buffer,
            encodings,
            match_candidates: Arc::new(match_candidates),
            matches: vec![],
            selected_index: 0,
        }
    }
}

fn available_encodings() -> Vec<&'static Encoding> {
    let mut encodings = vec![
        // Unicode
        encoding_rs::UTF_8,
        encoding_rs::UTF_16LE,
        encoding_rs::UTF_16BE,
        // Japanese
        encoding_rs::SHIFT_JIS,
        encoding_rs::EUC_JP,
        encoding_rs::ISO_2022_JP,
        // Chinese
        encoding_rs::GBK,
        encoding_rs::GB18030,
        encoding_rs::BIG5,
        // Korean
        encoding_rs::EUC_KR,
        // Windows / Single Byte Series
        encoding_rs::WINDOWS_1252, // Western (ISO-8859-1 unified)
        encoding_rs::WINDOWS_1250, // Central European
        encoding_rs::WINDOWS_1251, // Cyrillic
        encoding_rs::WINDOWS_1253, // Greek
        encoding_rs::WINDOWS_1254, // Turkish (ISO-8859-9 unified)
        encoding_rs::WINDOWS_1255, // Hebrew
        encoding_rs::WINDOWS_1256, // Arabic
        encoding_rs::WINDOWS_1257, // Baltic
        encoding_rs::WINDOWS_1258, // Vietnamese
        encoding_rs::WINDOWS_874,  // Thai
        // ISO-8859 Series (others)
        encoding_rs::ISO_8859_2,
        encoding_rs::ISO_8859_3,
        encoding_rs::ISO_8859_4,
        encoding_rs::ISO_8859_5,
        encoding_rs::ISO_8859_6,
        encoding_rs::ISO_8859_7,
        encoding_rs::ISO_8859_8,
        encoding_rs::ISO_8859_8_I, // Logical Hebrew
        encoding_rs::ISO_8859_10,
        encoding_rs::ISO_8859_13,
        encoding_rs::ISO_8859_14,
        encoding_rs::ISO_8859_15,
        encoding_rs::ISO_8859_16,
        // Cyrillic / Legacy Misc
        encoding_rs::KOI8_R,
        encoding_rs::KOI8_U,
        encoding_rs::IBM866,
        encoding_rs::MACINTOSH,
        encoding_rs::X_MAC_CYRILLIC,
        // NOTE: The following encodings are intentionally excluded from the list:
        //
        // 1. encoding_rs::REPLACEMENT
        //    Used internally for decoding errors. Not suitable for user selection.
        //
        // 2. encoding_rs::X_USER_DEFINED
        //    Used for binary data emulation (legacy web behavior). Not for general text editing.
    ];

    encodings.sort_by_key(|enc| enc.name());

    encodings
}

impl PickerDelegate for EncodingSelectorDelegate {
    type ListItem = ListItem;

    fn name() -> &'static str {
        "encoding selector"
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        "Reopen with encoding...".into()
    }

    fn match_count(&self) -> usize {
        self.matches.len()
    }

    fn selected_index(&self) -> usize {
        self.selected_index
    }

    fn set_selected_index(
        &mut self,
        ix: usize,
        _window: &mut Window,
        _: &mut Context<Picker<Self>>,
    ) {
        self.selected_index = ix;
    }

    fn update_matches(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        let background = cx.background_executor().clone();
        let candidates = self.match_candidates.clone();

        cx.spawn_in(window, async move |this, cx| {
            let matches = if query.is_empty() {
                candidates
                    .iter()
                    .enumerate()
                    .map(|(index, candidate)| StringMatch {
                        candidate_id: index,
                        string: candidate.string.clone(),
                        positions: Vec::new(),
                        score: 0.0,
                    })
                    .collect()
            } else {
                match_strings(
                    &candidates,
                    &query,
                    false,
                    true,
                    100,
                    &Default::default(),
                    background,
                )
                .await
            };

            this.update(cx, |this, cx| {
                let delegate = &mut this.delegate;
                delegate.matches = matches;
                delegate.selected_index = delegate
                    .selected_index
                    .min(delegate.matches.len().saturating_sub(1));
                cx.notify();
            })
            .log_err();
        })
    }

    fn confirm(&mut self, _: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        if let Some(mat) = self.matches.get(self.selected_index) {
            let selected_encoding = self.encodings[mat.candidate_id];

            self.buffer.update(cx, |buffer, cx| {
                if buffer.file().is_some() && !buffer.is_dirty() {
                    let _ = buffer.reload_with_encoding(selected_encoding, cx);
                } else if selected_encoding != buffer.encoding() {
                    buffer.set_encoding(selected_encoding);
                    buffer.set_has_bom(
                        selected_encoding == encoding_rs::UTF_16LE
                            || selected_encoding == encoding_rs::UTF_16BE,
                    );
                }
            });
        }
        self.dismissed(window, cx);
    }

    fn dismissed(&mut self, _: &mut Window, cx: &mut Context<Picker<Self>>) {
        self.encoding_selector
            .update(cx, |_, cx| cx.emit(DismissEvent))
            .ok();
    }

    fn render_match(
        &self,
        ix: usize,
        selected: bool,
        _: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        let mat = &self.matches.get(ix)?;
        let candidate_encoding = self.encodings[mat.candidate_id];
        let is_current = candidate_encoding.name() == self.buffer.read(cx).encoding().name();

        Some(
            ListItem::new(ix)
                .inset(true)
                .popup_row_style(PopupRowStyle::Picker)
                .spacing(ListItemSpacing::Dense)
                .toggle_state(selected)
                .child(
                    h_flex()
                        .min_w_0()
                        .gap(px(6.))
                        .child(
                            HighlightedLabel::new(
                                candidate_encoding.name().to_string(),
                                mat.positions.clone(),
                            )
                            .color(if selected {
                                Color::Custom(ui::strong_text(cx))
                            } else {
                                Color::Default
                            })
                            .highlight_style(search_match_style(cx)),
                        )
                        .when(is_current, |this| {
                            this.child(
                                Label::new("(current)")
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder),
                            )
                        }),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use project::Project;
    use std::path::Path;
    use workspace::AppState;

    fn choose_encoding(
        buffer: &Entity<Buffer>,
        encoding: &'static Encoding,
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            AppState::test(cx);
            editor::init(cx);
        });
        let (picker, cx) = cx.add_window_view(|window, cx| {
            let delegate =
                EncodingSelectorDelegate::new(WeakEntity::new_invalid(), buffer.clone(), cx);
            Picker::uniform_list(delegate, window, cx)
        });
        cx.run_until_parked();
        picker.update_in(cx, |picker, window, cx| {
            picker.delegate.selected_index = picker
                .delegate
                .matches
                .iter()
                .position(|mat| picker.delegate.encodings[mat.candidate_id] == encoding)
                .unwrap();
            picker.delegate.confirm(false, window, cx);
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn test_choosing_an_encoding_for_an_empty_untitled_buffer(cx: &mut TestAppContext) {
        let buffer = cx.new(|cx| Buffer::local("", cx));

        choose_encoding(&buffer, encoding_rs::WINDOWS_1251, cx);

        assert_eq!(
            buffer.read_with(cx, |buffer, _| buffer.encoding().name()),
            "windows-1251"
        );
    }

    #[gpui::test]
    fn test_converting_from_utf_16_to_utf_8_drops_the_byte_order_mark(cx: &mut TestAppContext) {
        let buffer = cx.new(|cx| Buffer::local("", cx));
        buffer.update(cx, |buffer, cx| {
            buffer.set_encoding(encoding_rs::UTF_16LE);
            buffer.set_has_bom(true);
            buffer.edit([(0..0, "text")], None, cx);
        });

        choose_encoding(&buffer, encoding_rs::UTF_8, cx);

        buffer.read_with(cx, |buffer, _| {
            assert_eq!(buffer.encoding(), encoding_rs::UTF_8);
            assert!(!buffer.has_bom());
        });
    }

    #[gpui::test]
    fn test_converting_to_utf_16_adds_the_byte_order_mark(cx: &mut TestAppContext) {
        for encoding in [encoding_rs::UTF_16LE, encoding_rs::UTF_16BE] {
            let buffer = cx.new(|cx| Buffer::local("text", cx));

            choose_encoding(&buffer, encoding, cx);

            buffer.read_with(cx, |buffer, _| {
                assert_eq!(buffer.encoding(), encoding);
                assert!(buffer.has_bom());
            });
        }
    }

    #[gpui::test]
    async fn test_a_file_is_only_read_again_without_unsaved_changes(cx: &mut TestAppContext) {
        let app_state = cx.update(AppState::test);
        let (bytes, _, _) = encoding_rs::WINDOWS_1251.encode("привет");
        app_state
            .fs
            .create_dir(Path::new("/folder"))
            .await
            .expect("the folder is created");
        app_state
            .fs
            .as_fake()
            .insert_file("/folder/a.txt", bytes.into_owned())
            .await;
        let project = Project::test(app_state.fs.clone(), [Path::new("/folder")], cx).await;
        let buffer = project
            .update(cx, |project, cx| {
                project.open_local_buffer("/folder/a.txt", cx)
            })
            .await
            .expect("the file opens");

        choose_encoding(&buffer, encoding_rs::WINDOWS_1251, cx);
        buffer.read_with(cx, |buffer, _| {
            assert_eq!(buffer.text(), "привет");
            assert_eq!(buffer.encoding(), encoding_rs::WINDOWS_1251);
        });

        buffer.update(cx, |buffer, cx| buffer.edit([(0..0, "new ")], None, cx));
        choose_encoding(&buffer, encoding_rs::KOI8_R, cx);
        buffer.read_with(cx, |buffer, _| {
            assert_eq!(buffer.text(), "new привет");
            assert_eq!(buffer.encoding(), encoding_rs::KOI8_R);
            assert!(buffer.is_dirty());
        });
    }
}
