use super::*;
use parking_lot::Mutex;
use ui::{CloseButton, CloseButtonSize, IconButtonShape, utils::WithRemSize};
use util::ResultExt as _;

pub(super) struct PromptEditor {
    pub(super) prompt: Entity<Editor>,
    editor: WeakEntity<Editor>,
    confirm_callback: Option<PromptEditorCallback>,
    cancel_callback: Option<PromptEditorCallback>,
    block_ids: HashSet<CustomBlockId>,
    pub(super) block_height: Option<u32>,
    field_font: inline_input::FieldBetweenLinesFont,
    pub(super) editor_margins: Arc<Mutex<EditorMargins>>,
    _subscriptions: Vec<Subscription>,
}

impl PromptEditor {
    const MAX_LINES: u8 = 4;

    pub(super) fn new(
        editor: WeakEntity<Editor>,
        placeholder_text: &str,
        base_text: &str,
        field_font: inline_input::FieldBetweenLinesFont,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let buffer = cx.new(|cx| Buffer::local(base_text, cx));
        let buffer = cx.new(|cx| MultiBuffer::singleton(buffer, cx));

        let prompt = cx.new(|cx| {
            let mut prompt = Editor::new(
                EditorMode::AutoHeight {
                    min_lines: 1,
                    max_lines: Some(Self::MAX_LINES as usize),
                },
                buffer,
                None,
                window,
                cx,
            );
            prompt.set_soft_wrap_mode(language::language_settings::SoftWrap::EditorWidth, cx);
            prompt.set_show_cursor_when_unfocused(false, cx);
            prompt.set_placeholder_text(placeholder_text, window, cx);

            prompt
        });

        let subscriptions = vec![cx.subscribe_in(&prompt, window, Self::on_prompt_event)];
        Self {
            prompt,
            editor,
            confirm_callback: None,
            cancel_callback: None,
            block_height: None,
            field_font,
            editor_margins: Arc::new(Mutex::new(EditorMargins::default())),
            block_ids: Default::default(),
            _subscriptions: subscriptions,
        }
    }

    fn on_prompt_event(
        &mut self,
        prompt: &Entity<Editor>,
        event: &EditorEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(event, EditorEvent::BufferEdited) {
            return;
        }
        let prompt_lines =
            prompt.update(cx, |prompt, cx| prompt.max_point(cx).row().0 as usize + 1);
        let rem_size = window.rem_size();
        let Some(editor) = self.editor.upgrade() else {
            return;
        };
        let height = editor.update(cx, |editor, cx| {
            let line_height = editor.style(cx).text.line_height_in_pixels(rem_size);
            inline_input::field_between_lines_rows(prompt_lines, Pixels::ZERO, line_height)
        });
        if self.block_height != Some(height) {
            self.block_height = Some(height);
            let heights =
                HashMap::from_iter(self.block_ids.iter().map(|block_id| (*block_id, height)));
            editor.update(cx, |editor, cx| editor.resize_blocks(heights, None, cx));
        }
        cx.notify();
    }

    pub(super) fn on_confirm(mut self, confirm: PromptEditorCallback) -> Self {
        self.confirm_callback = Some(confirm);
        self
    }

    pub(super) fn on_cancel(mut self, cancel: PromptEditorCallback) -> Self {
        self.cancel_callback = Some(cancel);
        self
    }

    pub(super) fn add_block_ids(&mut self, block_ids: Vec<CustomBlockId>) {
        self.block_ids.extend(block_ids)
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor.upgrade() {
            let message = self
                .prompt
                .read(cx)
                .buffer
                .read(cx)
                .as_singleton()
                .expect("A multi buffer in prompt isn't possible")
                .read(cx)
                .as_rope()
                .to_string();

            editor.update(cx, |editor, cx| {
                if let Some(confirm) = self.confirm_callback.take() {
                    confirm(message, editor, cx);
                }

                editor.remove_blocks(self.block_ids.clone(), None, cx);
                cx.focus_self(window);
            });
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |editor, cx| {
                let message = self
                    .prompt
                    .read(cx)
                    .buffer
                    .read(cx)
                    .as_singleton()
                    .expect("A multi buffer in prompt isn't possible")
                    .read(cx)
                    .as_rope()
                    .to_string();

                if let Some(cancel) = self.cancel_callback.take() {
                    cancel(message, editor, cx);
                }

                editor.remove_blocks(self.block_ids.clone(), None, cx);
                window.focus(&editor.focus_handle, cx);
            })
            .log_err();
    }

    fn render_prompt_editor(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let text_color = if self.prompt.read(cx).read_only(cx) {
            cx.theme().colors().text_disabled
        } else {
            ui::strong_text(cx)
        };
        let editor_style = EditorStyle {
            local_player: cx.theme().players().local(),
            syntax: cx.theme().syntax().clone(),
            status: cx.theme().status().clone(),
            scrollbar_width: EditorElement::SCROLLBAR_WIDTH,
            ..Default::default()
        };
        let field_font = if self.prompt.read(cx).is_empty(cx) {
            inline_input::FieldBetweenLinesFont::Ui
        } else {
            self.field_font
        };
        EditorElement::new(
            &self.prompt,
            inline_input::field_between_lines_style(cx, &editor_style, text_color, field_font),
        )
    }

    fn render_close_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let focus_handle = self.prompt.focus_handle(cx);
        CloseButton::new("cancel", CloseButtonSize::Header)
            .tooltip(move |_window, cx| {
                Tooltip::for_action_in("Cancel", &menu::Cancel, &focus_handle, cx)
            })
            .on_click(cx.listener(|this, _, window, cx| {
                this.cancel(&menu::Cancel, window, cx);
            }))
    }

    fn render_confirm_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let focus_handle = self.prompt.focus_handle(cx);
        IconButton::new("confirm", IconName::Return)
            .icon_color(Color::Muted)
            .shape(IconButtonShape::Square)
            .tooltip(move |_window, cx| {
                Tooltip::for_action_in("Confirm", &menu::Confirm, &focus_handle, cx)
            })
            .on_click(cx.listener(|this, _, window, cx| {
                this.confirm(&menu::Confirm, window, cx);
            }))
    }
}

impl Render for PromptEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ui_font_size = ThemeSettings::get_global(cx).ui_font_size(cx);
        let editor_margins = *self.editor_margins.lock();
        let gutter_dimensions = editor_margins.gutter;
        let left_gutter_width = gutter_dimensions.full_width() + (gutter_dimensions.margin / 2.0);
        let right_padding = editor_margins.right + px(16.);
        let focused = self.prompt.focus_handle(cx).contains_focused(window, cx);
        let focus_ring = focused.then(|| {
            inline_input::field_between_lines_focus_ring(
                ("prompt-editor-focus", cx.entity_id()),
                cx,
            )
        });
        h_flex()
            .key_context("Editor")
            .w_full()
            .pl(left_gutter_width)
            .pr(right_padding)
            .py(px(6.))
            .gap(px(8.))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .child(
                inline_input::field_between_lines_card(cx)
                    .flex_1()
                    .min_w_0()
                    .when_some(focus_ring, |this, ring| this.child(ring))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .child(self.render_prompt_editor(cx)),
                    ),
            )
            .child(
                WithRemSize::new(ui_font_size)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(self.render_confirm_button(cx))
                    .child(self.render_close_button(cx)),
            )
    }
}

impl Focusable for PromptEditor {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.prompt.focus_handle(cx)
    }
}
