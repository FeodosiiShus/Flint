use gpui::{Div, ElementId, StyledText, TextStyle};
use language::HighlightId;
use theme_settings::ThemeSettings;
use ui::{
    CloseButton, CloseButtonSize, FIELD_HEIGHT, FIELD_LINE_HEIGHT, FIELD_PADDING_X,
    FIELD_PADDING_Y, GLASS_RADIUS_MEDIUM, IconButton, IconButtonShape, IconName, TextSize, Tooltip,
    field_focus_ring, raised_card, utils::WithRemSize,
};

use super::*;

pub struct InlineInputState {
    pub editor: Entity<Editor>,
    block_id: CustomBlockId,
    position: Anchor,
    confirm_task: Option<Task<()>>,
    preview_task: Option<Task<()>>,
    pub(crate) preview: Option<InlineInputPreview>,
    preview_language: Option<Arc<Language>>,
    block_height: u32,
    line_height: Pixels,
    history: Vec<SharedString>,
    history_ix: Option<usize>,
    draft: String,
    _subscription: Subscription,
    on_confirm:
        Rc<dyn Fn(&mut Editor, String, &mut Window, &mut Context<Editor>) -> Option<Task<()>>>,
}

impl InlineInputState {
    pub(crate) fn take_confirm_task(&mut self) -> Option<Task<()>> {
        self.confirm_task.take()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum InlineInputPreview {
    Text(String),
    Error(String),
}

#[derive(Clone, Copy)]
pub(crate) enum InlineInputHistoryDirection {
    Older,
    Newer,
}

const INLINE_INPUT_PREVIEW_MIN_LINES: usize = 8;
const INLINE_INPUT_MAX_LINES: usize = 4;
const INLINE_INPUT_VERTICAL_PADDING: Pixels = px(6.);
const INLINE_INPUT_RIGHT_PADDING: Pixels = px(16.);
const INLINE_INPUT_CONTROL_GAP: Pixels = px(8.);
const INLINE_INPUT_PREVIEW_LEFT_PADDING: Pixels = px(8.);
const INLINE_INPUT_PREVIEW_BOTTOM_PADDING: Pixels = px(6.);

fn field_between_lines_height(lines: usize) -> Pixels {
    let lines = lines.clamp(1, INLINE_INPUT_MAX_LINES) as f32;
    FIELD_HEIGHT + FIELD_LINE_HEIGHT * (lines - 1.)
}

pub(crate) fn field_between_lines_rows(
    lines: usize,
    extra_height: Pixels,
    line_height: Pixels,
) -> u32 {
    let height =
        INLINE_INPUT_VERTICAL_PADDING * 2. + field_between_lines_height(lines) + extra_height;
    ((f32::from(height) / f32::from(line_height)).ceil() as u32).max(1)
}

pub(crate) fn field_between_lines_card(cx: &App) -> Div {
    raised_card(GLASS_RADIUS_MEDIUM, cx)
        .border_color(gpui::transparent_black())
        .v_flex()
        .flex_none()
        .min_w_0()
        .min_h(FIELD_HEIGHT)
        .px(FIELD_PADDING_X)
        .py(FIELD_PADDING_Y)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldBetweenLinesFont {
    Ui,
    Code,
}

fn field_between_lines_text_style(
    cx: &App,
    font: FieldBetweenLinesFont,
    font_size: Pixels,
    line_height: Pixels,
    color: Hsla,
) -> TextStyle {
    let settings = ThemeSettings::get_global(cx);
    let font = match font {
        FieldBetweenLinesFont::Ui => &settings.ui_font,
        FieldBetweenLinesFont::Code => &settings.buffer_font,
    };
    TextStyle {
        font_family: font.family.clone(),
        font_features: font.features.clone(),
        font_fallbacks: font.fallbacks.clone(),
        font_size: font_size.into(),
        font_weight: font.weight,
        font_style: FontStyle::Normal,
        line_height: line_height.into(),
        color,
        ..Default::default()
    }
}

pub(crate) fn field_between_lines_style(
    cx: &App,
    editor_style: &EditorStyle,
    text_color: Hsla,
    font: FieldBetweenLinesFont,
) -> EditorStyle {
    let font_size = TextSize::Default.pixels(cx);
    EditorStyle {
        background: cx.theme().system().transparent,
        local_player: editor_style.local_player,
        text: field_between_lines_text_style(cx, font, font_size, font_size + px(7.), text_color),
        syntax: editor_style.syntax.clone(),
        status: editor_style.status.clone(),
        scrollbar_width: editor_style.scrollbar_width,
        placeholder_inset: px(2.),
        ..Default::default()
    }
}

pub(crate) fn field_between_lines_focus_ring(id: impl Into<ElementId>, cx: &App) -> Div {
    field_focus_ring(id, GLASS_RADIUS_MEDIUM, cx.theme().system().transparent, cx)
}

impl InlineInputPreview {
    fn display_text(&self, max_lines: usize) -> (String, u32) {
        let text = match self {
            InlineInputPreview::Text(text) => text,
            InlineInputPreview::Error(message) => message,
        };
        let line_count = text.lines().count().max(1);
        if line_count <= max_lines {
            return (text.to_string(), line_count as u32);
        }
        let hidden_lines = line_count - max_lines;
        let noun = if hidden_lines == 1 { "line" } else { "lines" };
        let shown = text.lines().take(max_lines).collect::<Vec<_>>().join("\n");
        (
            format!("{shown}\n… +{hidden_lines} more {noun}"),
            max_lines as u32 + 1,
        )
    }

    fn is_error(&self) -> bool {
        matches!(self, InlineInputPreview::Error(_))
    }
}

struct RenderedPreview {
    text: SharedString,
    highlights: Vec<(Range<usize>, HighlightId)>,
    height_in_lines: u32,
    is_error: bool,
}

impl RenderedPreview {
    fn new(
        preview: &InlineInputPreview,
        language: Option<&Arc<Language>>,
        max_lines: usize,
    ) -> Self {
        let (text, height_in_lines) = preview.display_text(max_lines);
        let highlights = match (preview, language) {
            (InlineInputPreview::Text(_), Some(language)) => {
                language.highlight_text(&Rope::from(text.as_str()), 0..text.len())
            }
            _ => Vec::new(),
        };
        Self {
            text: SharedString::from(text),
            highlights,
            height_in_lines,
            is_error: preview.is_error(),
        }
    }
}

impl Editor {
    pub fn pending_inline_input(&self) -> Option<&InlineInputState> {
        self.pending_inline_input.as_ref()
    }

    pub fn confirm_inline_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.pending_inline_input.as_ref() else {
            return;
        };
        let text = state.editor.read(cx).text(cx);
        let on_confirm = state.on_confirm.clone();
        if let Some(task) = on_confirm(self, text, window, cx)
            && let Some(state) = self.pending_inline_input.as_mut()
        {
            state.confirm_task = Some(task);
        }
    }

    pub(crate) fn show_inline_input(
        &mut self,
        placeholder: &str,
        position: Anchor,
        preview_language: Option<Arc<Language>>,
        history: Vec<SharedString>,
        on_confirm: impl Fn(&mut Editor, String, &mut Window, &mut Context<Editor>) -> Option<Task<()>>
        + 'static,
        on_change: impl Fn(&mut Editor, String, &mut Window, &mut Context<Editor>) -> Option<Task<()>>
        + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take_inline_input(window, cx);

        let input = cx.new(|cx| {
            let mut input = Editor::auto_height(1, INLINE_INPUT_MAX_LINES, window, cx);
            input.set_soft_wrap_mode(language::language_settings::SoftWrap::EditorWidth, cx);
            input.set_placeholder_text(placeholder, window, cx);
            if let Some(newest) = history.first() {
                input.set_text(newest.clone(), window, cx);
                input.select_all(&SelectAll, window, cx);
            }
            input
        });
        input.update(cx, |input, _| input.is_inline_input = true);
        let subscription = cx.subscribe_in(
            &input,
            window,
            move |editor, input, event: &EditorEvent, window, cx| match event {
                EditorEvent::Focused => cx.emit(EditorEvent::FocusedIn),
                EditorEvent::BufferEdited => {
                    let Some(state) = editor.pending_inline_input.as_mut() else {
                        return;
                    };
                    let text = input.read(cx).text(cx);
                    if state.history_ix.is_some_and(|ix| {
                        state.history.get(ix).map(SharedString::as_ref) != Some(text.as_str())
                    }) {
                        state.history_ix = None;
                    }
                    let task = on_change(editor, text, window, cx);
                    if let Some(state) = editor.pending_inline_input.as_mut() {
                        state.preview_task = task;
                    }
                }
                _ => {}
            },
        );
        let line_height = self.style(cx).text.line_height_in_pixels(window.rem_size());
        let field_lines = field_between_lines_rows(1, Pixels::ZERO, line_height);
        let block_ids = self.insert_blocks(
            [BlockProperties {
                style: BlockStyle::Flex,
                placement: BlockPlacement::Below(position),
                height: Some(field_lines),
                render: render_inline_input_block(input.clone(), cx.entity().downgrade(), None),
                priority: 0,
            }],
            Some(reveal_block_below(
                position,
                &self.buffer().read(cx).snapshot(cx),
            )),
            cx,
        );
        let Some(&block_id) = block_ids.first() else {
            return;
        };

        let input_focus_handle = input.focus_handle(cx);
        window.focus(&input_focus_handle, cx);
        self.pending_inline_input = Some(InlineInputState {
            editor: input,
            block_id,
            position,
            confirm_task: None,
            preview_task: None,
            preview: None,
            preview_language,
            block_height: field_lines,
            line_height,
            history_ix: (!history.is_empty()).then_some(0),
            history,
            draft: String::new(),
            _subscription: subscription,
            on_confirm: Rc::new(on_confirm),
        });
    }

    pub(crate) fn set_inline_input_preview(
        &mut self,
        preview: Option<InlineInputPreview>,
        cx: &mut Context<Self>,
    ) {
        let max_lines = self.inline_input_preview_max_lines();
        let Some(state) = self.pending_inline_input.as_mut() else {
            return;
        };
        let block_id = state.block_id;
        let position = state.position;
        let input = state.editor.clone();
        let line_height = state.line_height;
        let rendered = preview.as_ref().map(|preview| {
            RenderedPreview::new(preview, state.preview_language.as_ref(), max_lines)
        });
        let field_line_count =
            input.update(cx, |input, cx| input.max_point(cx).row().0 as usize + 1);
        let preview_height = rendered.as_ref().map_or(Pixels::ZERO, |rendered| {
            let preview_line_height = if rendered.is_error {
                px(18.)
            } else {
                line_height
            };
            rendered.height_in_lines as f32 * preview_line_height
                + INLINE_INPUT_PREVIEW_BOTTOM_PADDING
        });
        let height = field_between_lines_rows(field_line_count, preview_height, line_height);
        state.preview = preview;
        let resized = height != state.block_height;
        state.block_height = height;
        let autoscroll =
            resized.then(|| reveal_block_below(position, &self.buffer().read(cx).snapshot(cx)));
        self.replace_blocks(
            HashMap::from_iter([(
                block_id,
                render_inline_input_block(input, cx.entity().downgrade(), rendered),
            )]),
            None,
            cx,
        );
        self.resize_blocks(HashMap::from_iter([(block_id, height)]), autoscroll, cx);
    }

    pub(crate) fn cycle_inline_input_history(
        &mut self,
        direction: InlineInputHistoryDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(state) = self.pending_inline_input.as_mut() else {
            return false;
        };
        let next_ix = match (direction, state.history_ix) {
            (InlineInputHistoryDirection::Older, None) => {
                if state.history.is_empty() {
                    return true;
                }
                state.draft = state.editor.read(cx).text(cx);
                Some(0)
            }
            (InlineInputHistoryDirection::Older, Some(ix)) => {
                if ix + 1 >= state.history.len() {
                    return true;
                }
                Some(ix + 1)
            }
            (InlineInputHistoryDirection::Newer, None) => return true,
            (InlineInputHistoryDirection::Newer, Some(0)) => None,
            (InlineInputHistoryDirection::Newer, Some(ix)) => Some(ix - 1),
        };
        state.history_ix = next_ix;
        let text = match next_ix {
            Some(ix) => state.history.get(ix).cloned().unwrap_or_default(),
            None => SharedString::from(mem::take(&mut state.draft)),
        };
        let input = state.editor.clone();
        input.update(cx, |input, cx| {
            input.set_text(text, window, cx);
            input.select_all(&SelectAll, window, cx);
        });
        true
    }

    pub(crate) fn take_inline_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<InlineInputState> {
        let state = self.pending_inline_input.take()?;
        if state.editor.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }
        self.remove_blocks(
            HashSet::from_iter([state.block_id]),
            Some(Autoscroll::fit()),
            cx,
        );
        Some(state)
    }

    fn inline_input_preview_max_lines(&self) -> usize {
        let half_viewport = (self.visible_line_count().unwrap_or(0.) / 2.).floor() as usize;
        half_viewport.max(INLINE_INPUT_PREVIEW_MIN_LINES)
    }
}

fn reveal_block_below(position: Anchor, snapshot: &MultiBufferSnapshot) -> Autoscroll {
    let row_below = position.to_point(snapshot).row + 1;
    if row_below > snapshot.max_point().row {
        return Autoscroll::center().for_anchor(position);
    }
    Autoscroll::fit().for_anchor(snapshot.anchor_before(Point::new(row_below, 0)))
}

fn render_inline_input_block(
    input: Entity<Editor>,
    editor: WeakEntity<Editor>,
    preview: Option<RenderedPreview>,
) -> RenderBlock {
    Arc::new(move |cx: &mut BlockContext| {
        let focused = input
            .read(cx.app)
            .focus_handle(cx.app)
            .contains_focused(cx.window, cx.app);
        let focus_ring =
            focused.then(|| field_between_lines_focus_ring("inline-input-focus", cx.app));
        let input_focus_handle = input.read(cx.app).focus_handle(cx.app);
        let field_font = if input.read(cx.app).is_empty(cx.app) {
            FieldBetweenLinesFont::Ui
        } else {
            FieldBetweenLinesFont::Code
        };
        let confirm_focus_handle = input_focus_handle.clone();
        let cancel_focus_handle = input_focus_handle;
        let confirm_editor = editor.clone();
        let cancel_editor = editor.clone();
        let ui_font_size = ThemeSettings::get_global(cx.app).ui_font_size(cx.app);
        let text_color = ui::strong_text(cx.app);
        let input_style =
            field_between_lines_style(cx.app, cx.editor_style, text_color, field_font);
        let field = field_between_lines_card(cx.app)
            .flex_1()
            .min_w_0()
            .when_some(focus_ring, |this, ring| this.child(ring))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .child(EditorElement::new(&input, input_style)),
            );
        let confirm_button = IconButton::new("inline-input-confirm", IconName::Return)
            .icon_color(Color::Muted)
            .shape(IconButtonShape::Square)
            .tooltip(move |_window, cx| {
                Tooltip::for_action_in("Confirm", &menu::Confirm, &confirm_focus_handle, cx)
            })
            .on_click(move |_, window, cx| {
                confirm_editor
                    .update(cx, |editor, cx| editor.confirm_inline_input(window, cx))
                    .ok();
            });
        let close_button = CloseButton::new("inline-input-cancel", CloseButtonSize::Header)
            .tooltip(move |_window, cx| {
                Tooltip::for_action_in("Cancel", &menu::Cancel, &cancel_focus_handle, cx)
            })
            .on_click(move |_, window, cx| {
                cancel_editor
                    .update(cx, |editor, cx| {
                        editor.take_inline_input(window, cx);
                    })
                    .ok();
            });
        v_flex()
            .block_mouse_except_scroll()
            .w_full()
            .pl(cx.anchor_x)
            .pr(INLINE_INPUT_RIGHT_PADDING)
            .child(
                h_flex()
                    .w_full()
                    .py(INLINE_INPUT_VERTICAL_PADDING)
                    .gap(INLINE_INPUT_CONTROL_GAP)
                    .child(field)
                    .child(
                        WithRemSize::new(ui_font_size)
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(INLINE_INPUT_CONTROL_GAP)
                            .child(confirm_button)
                            .child(close_button),
                    ),
            )
            .when_some(preview.as_ref(), |this, preview| {
                let mut text_style = if preview.is_error {
                    field_between_lines_text_style(
                        cx.app,
                        FieldBetweenLinesFont::Ui,
                        TextSize::Small.pixels(cx.app),
                        px(18.),
                        ui::danger_color(cx.app),
                    )
                } else {
                    cx.editor_style.text.clone()
                };
                text_style.color = if preview.is_error {
                    ui::danger_color(cx.app)
                } else {
                    cx.theme().colors().text_muted
                };
                let syntax = cx.theme().syntax();
                let highlights = preview
                    .highlights
                    .iter()
                    .filter_map(|(range, highlight_id)| {
                        Some((range.clone(), *syntax.get(*highlight_id)?))
                    });
                this.child(
                    div()
                        .ml(INLINE_INPUT_PREVIEW_LEFT_PADDING)
                        .pb(INLINE_INPUT_PREVIEW_BOTTOM_PADDING)
                        .child(
                            StyledText::new(preview.text.clone())
                                .with_default_highlights(&text_style, highlights),
                        ),
                )
            })
            .into_any_element()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_preview_truncation_reports_hidden_lines() {
        let text = (1..=12)
            .map(|ix| format!("line{ix}"))
            .collect::<Vec<_>>()
            .join("\n");
        let preview = InlineInputPreview::Text(text.clone());
        let (shown, height) = preview.display_text(8);
        assert_eq!(height, 9);
        assert_eq!(
            shown,
            format!(
                "{}\n… +4 more lines",
                text.lines().take(8).collect::<Vec<_>>().join("\n")
            )
        );
        let (shown, height) = preview.display_text(11);
        assert_eq!(height, 12);
        assert_eq!(shown.lines().last(), Some("… +1 more line"));
        assert_eq!(preview.display_text(12), (text, 12));
    }
}
