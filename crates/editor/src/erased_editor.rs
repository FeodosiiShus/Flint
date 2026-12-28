//! The editor as `ui_input` sees it, which can't depend on this crate.
use super::*;

#[derive(Clone)]
pub(crate) struct ErasedEditorImpl(pub(crate) Entity<Editor>);

impl ui_input::ErasedEditor for ErasedEditorImpl {
    fn text(&self, cx: &App) -> String {
        self.0.read(cx).text(cx)
    }

    fn has_text(&self, cx: &App) -> bool {
        !self.0.read(cx).buffer().read(cx).read(cx).is_empty()
    }

    fn set_text(&self, text: &str, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |this, cx| {
            this.set_text(text, window, cx);
        })
    }

    fn clear(&self, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |this, cx| this.clear(window, cx));
    }

    fn set_placeholder_text(&self, text: &str, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |this, cx| {
            this.set_placeholder_text(text, window, cx);
        });
    }

    fn set_multiline(&self, max_lines: Option<usize>, _window: &mut Window, cx: &mut App) {
        self.0.update(cx, |this, cx| {
            if let Some(max_lines) = max_lines {
                this.set_mode(EditorMode::AutoHeight {
                    min_lines: 1,
                    max_lines: Some(max_lines),
                });
                this.set_soft_wrap_mode(language_settings::SoftWrap::EditorWidth, cx);
            } else {
                this.set_mode(EditorMode::SingleLine);
            }
            cx.notify();
        });
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus_handle(cx)
    }

    fn render(&self, window: &mut Window, cx: &App) -> AnyElement {
        self.render_with_style(
            cx.theme().colors().text,
            ui_input::FieldTextStyle::default(),
            window,
            cx,
        )
    }

    fn render_with_style(
        &self,
        text_color: Hsla,
        style: ui_input::FieldTextStyle,
        _: &mut Window,
        cx: &App,
    ) -> AnyElement {
        let settings = ThemeSettings::get_global(cx);
        let font_size = style
            .font_size
            .unwrap_or_else(|| ui::TextSize::Default.pixels(cx));
        let font = if style.code_font {
            &settings.buffer_font
        } else {
            &settings.ui_font
        };

        let text_style = TextStyle {
            font_family: font.family.clone(),
            font_features: font.features.clone(),
            font_fallbacks: font.fallbacks.clone(),
            font_size: font_size.into(),
            font_weight: font.weight,
            font_style: FontStyle::Normal,
            line_height: (font_size + px(7.)).max(ui::FIELD_LINE_HEIGHT).into(),
            color: text_color,
            ..Default::default()
        };
        let mut editor_style = EditorStyle {
            background: cx.theme().system().transparent,
            local_player: cx.theme().players().local(),
            text: text_style,
            placeholder_inset: px(2.),
            ..Default::default()
        };
        if style.syntax {
            editor_style.syntax = cx.theme().syntax().clone();
        }
        EditorElement::new(&self.0, editor_style).into_any()
    }

    fn as_any(&self) -> &dyn Any {
        &self.0
    }

    fn move_selection_to_end(&self, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |editor, cx| {
            let editor_offset = editor.buffer().read(cx).len(cx);
            editor.change_selections(
                SelectionEffects::scroll(Autoscroll::Next),
                window,
                cx,
                |s| s.select_ranges(Some(editor_offset..editor_offset)),
            );
        });
    }

    fn select_all(&self, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |editor, cx| {
            editor.select_all(&Default::default(), window, cx);
        });
    }

    fn subscribe(
        &self,
        mut callback: Box<dyn FnMut(ui_input::ErasedEditorEvent, &mut Window, &mut App) + 'static>,
        window: &mut Window,
        cx: &mut App,
    ) -> Subscription {
        window.subscribe(&self.0, cx, move |_, event: &EditorEvent, window, cx| {
            let event = match event {
                EditorEvent::BufferEdited => ui_input::ErasedEditorEvent::BufferEdited,
                EditorEvent::Blurred => ui_input::ErasedEditorEvent::Blurred,
                _ => return,
            };
            (callback)(event, window, cx);
        })
    }

    fn set_masked(&self, masked: bool, _window: &mut Window, cx: &mut App) {
        self.0.update(cx, |editor, cx| {
            editor.set_masked(masked, cx);
        });
    }

    fn set_read_only(&self, read_only: bool, cx: &mut App) {
        self.0.update(cx, |editor, cx| {
            editor.set_read_only(read_only);
            cx.notify();
        });
    }
}
