use component::{example_group, single_example};

use gpui::{App, FocusHandle, Focusable, Hsla, Length, Pixels};
use std::{ops::RangeInclusive, sync::Arc};

use ui::prelude::*;
use ui::{
    CloseButton, CloseButtonSize, FIELD_HEIGHT, FIELD_LABEL_GAP, FIELD_LINE_HEIGHT,
    FIELD_PADDING_X, FIELD_PADDING_Y, GLASS_RADIUS_MEDIUM, SEARCH_FIELD_HEIGHT, SurfaceMotion,
    Tooltip, danger_color, field, keyboard_focus_ring, raised_card, strong_text,
};

use crate::{ErasedEditor, FieldTextStyle};

pub struct InputFieldStyle {
    text_color: Hsla,
    border_color: Hsla,
    error_border: Hsla,
}

/// An Input Field component that can be used to create text fields like search inputs, form fields, etc.
///
/// It wraps a single line [`Editor`] and allows for common field properties like labels, placeholders, icons, etc.
#[derive(RegisterComponent)]
pub struct InputField {
    /// An optional label for the text field.
    ///
    /// Its position is determined by the [`FieldLabelLayout`].
    label: Option<SharedString>,
    /// The size of the label text.
    label_size: LabelSize,
    /// The placeholder text for the text field.
    placeholder: SharedString,

    editor: Arc<dyn ErasedEditor>,
    /// An optional icon that is displayed at the start of the text field.
    ///
    /// For example, a magnifying glass icon in a search field.
    start_icon: Option<IconName>,
    /// The minimum width of for the input
    min_width: Length,
    /// The tab index for keyboard navigation order.
    tab_index: Option<isize>,
    /// Whether this field is a tab stop (can be focused via Tab key).
    tab_stop: bool,
    /// Whether the field content is masked (for sensitive fields like passwords or API keys).
    masked: Option<bool>,
    /// An optional validation error. When set, the field's border turns red
    /// and the message is shown as hint subtext below the field.
    error: Option<SharedString>,
    search: bool,
    height: Option<Pixels>,
    lines: Option<(usize, usize)>,
    text_style: FieldTextStyle,
    applied_max_lines: Option<Option<usize>>,
}

impl Focusable for InputField {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.focus_handle(cx)
    }
}

impl InputField {
    pub fn new(window: &mut Window, cx: &mut App, placeholder_text: &str) -> Self {
        let editor_factory = crate::ERASED_EDITOR_FACTORY
            .get()
            .expect("ErasedEditorFactory to be initialized");
        let editor = (editor_factory)(window, cx);
        Self::with_editor(editor, placeholder_text, window, cx)
    }

    pub fn with_editor(
        editor: Arc<dyn ErasedEditor>,
        placeholder_text: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        editor.set_placeholder_text(placeholder_text, window, cx);

        Self {
            label: None,
            label_size: LabelSize::Default,
            placeholder: SharedString::new(placeholder_text),
            editor,
            start_icon: None,
            min_width: px(192.).into(),
            tab_index: None,
            tab_stop: true,
            masked: None,
            error: None,
            search: false,
            height: None,
            lines: None,
            text_style: FieldTextStyle::default(),
            applied_max_lines: Some(None),
        }
    }

    pub fn start_icon(mut self, icon: IconName) -> Self {
        self.start_icon = Some(icon);
        self
    }

    /// A field to search or filter with: a magnifier, and a cross once there is text.
    pub fn search(mut self) -> Self {
        self.search = true;
        self.start_icon = Some(IconName::MagnifyingGlass);
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn label_size(mut self, size: LabelSize) -> Self {
        self.label_size = size;
        self
    }

    pub fn label_min_width(mut self, width: impl Into<Length>) -> Self {
        self.min_width = width.into();
        self
    }

    pub fn tab_index(mut self, index: isize) -> Self {
        self.tab_index = Some(index);
        self
    }

    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }

    /// Sets this field as a masked/sensitive input (e.g., for passwords or API keys).
    pub fn masked(mut self, masked: bool) -> Self {
        self.masked = Some(masked);
        self
    }

    pub fn height(mut self, height: Pixels) -> Self {
        self.height = Some(height);
        self
    }

    pub fn sidebar(mut self) -> Self {
        self.height = Some(SEARCH_FIELD_HEIGHT);
        self
    }

    pub fn lines(mut self, lines: RangeInclusive<usize>) -> Self {
        self.lines = Some(Self::normalize_lines(&lines));
        self
    }

    pub fn text_style(mut self, style: FieldTextStyle) -> Self {
        self.text_style = style;
        self
    }

    pub fn line_range(&self) -> Option<(usize, usize)> {
        self.lines
    }

    pub fn set_line_range(&mut self, lines: RangeInclusive<usize>, cx: &mut Context<Self>) {
        let range = Self::normalize_lines(&lines);
        if self.lines != Some(range) {
            self.lines = Some(range);
            cx.notify();
        }
    }

    pub fn set_text_style(&mut self, style: FieldTextStyle, cx: &mut Context<Self>) {
        if self.text_style != style {
            self.text_style = style;
            cx.notify();
        }
    }

    fn normalize_lines(lines: &RangeInclusive<usize>) -> (usize, usize) {
        let min_lines = (*lines.start()).max(1);
        (min_lines, (*lines.end()).max(min_lines))
    }

    /// Sets a validation error message, turning the field's border red and
    /// showing the message as hint subtext below the field. Pass `None` to
    /// clear the error.
    pub fn set_error(&mut self, error: Option<impl Into<SharedString>>, cx: &mut Context<Self>) {
        self.error = error.map(Into::into);
        cx.notify();
    }

    pub fn is_empty(&self, cx: &App) -> bool {
        self.editor().text(cx).trim().is_empty()
    }

    pub fn editor(&self) -> &Arc<dyn ErasedEditor> {
        &self.editor
    }

    pub fn text(&self, cx: &App) -> String {
        self.editor().text(cx)
    }

    pub fn clear(&self, window: &mut Window, cx: &mut App) {
        self.editor().clear(window, cx)
    }

    pub fn set_text(&self, text: &str, window: &mut Window, cx: &mut App) {
        self.editor().set_text(text, window, cx)
    }

    pub fn set_masked(&self, masked: bool, window: &mut Window, cx: &mut App) {
        self.editor().set_masked(masked, window, cx)
    }
}

impl InputField {
    fn field_height(&self) -> Pixels {
        self.height.unwrap_or(FIELD_HEIGHT)
    }

    fn style(cx: &App) -> InputFieldStyle {
        InputFieldStyle {
            text_color: strong_text(cx),
            border_color: gpui::transparent_black(),
            error_border: danger_color(cx).opacity(0.8),
        }
    }

    fn render_search_line(
        &self,
        focus_handle: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let focus_ring = keyboard_focus_ring(cx.theme().colors().border_focused);
        let style = Self::style(cx);

        field(cx)
            .debug_selector(|| "SEARCH_FIELD".into())
            .track_focus(focus_handle)
            .w_full()
            .min_w(self.min_width)
            .h(self.field_height())
            .border_color(style.border_color)
            .text_color(style.text_color)
            .when(self.error.is_some(), |this| {
                this.border_color(style.error_border)
            })
            .focus_visible(|focused| focused.shadow(vec![focus_ring]))
            .when_some(self.start_icon, |this, icon| {
                this.child(
                    div()
                        .debug_selector(|| "SEARCH_ICON".into())
                        .flex_none()
                        .child(
                            Icon::new(icon)
                                .size(IconSize::Medium)
                                .color(Color::Placeholder),
                        ),
                )
            })
            .child(
                div()
                    .debug_selector(|| "SEARCH_TEXT".into())
                    .flex_1()
                    .min_w_0()
                    .child(self.editor.render_with_style(
                        style.text_color,
                        self.text_style,
                        window,
                        cx,
                    )),
            )
            .when(self.editor.has_text(cx), |this| {
                this.child(
                    CloseButton::new("clear-search", CloseButtonSize::Inline)
                        .aria_label("Clear")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.editor.clear(window, cx);
                            window.focus(&this.editor.focus_handle(cx), cx);
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }

    fn render_single_line(
        &self,
        focus_handle: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let has_error = self.error.is_some();
        let style = Self::style(cx);

        field(cx)
            .debug_selector(|| "INPUT_FIELD".into())
            .track_focus(focus_handle)
            .min_w(self.min_width)
            .w_full()
            .h(self.field_height())
            .border_color(style.border_color)
            .text_color(style.text_color)
            .when(has_error, |this| this.border_color(style.error_border))
            .when_some(self.start_icon, |this, icon| {
                this.child(Icon::new(icon).size(IconSize::Medium).color(Color::Muted))
            })
            .child(
                div()
                    .debug_selector(|| "INPUT_FIELD_TEXT".into())
                    .flex_1()
                    .min_w_0()
                    .child(self.editor.render_with_style(
                        style.text_color,
                        self.text_style,
                        window,
                        cx,
                    )),
            )
            .when_some(self.masked, |this, is_masked| {
                this.child(
                    IconButton::new(
                        "toggle-masked",
                        if is_masked {
                            IconName::Eye
                        } else {
                            IconName::EyeOff
                        },
                    )
                    .icon_size(IconSize::Medium)
                    .icon_color(Color::Muted)
                    .tooltip(Tooltip::text(if is_masked { "Show" } else { "Hide" }))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let Some(masked) = &mut this.masked {
                            *masked = !*masked;
                            this.editor.set_masked(*masked, window, cx);
                            cx.notify();
                        }
                    })),
                )
            })
            .when(!has_error, |this| {
                let focus_ring = keyboard_focus_ring(cx.theme().colors().border_focused);
                this.focus_visible(move |focused| focused.shadow(vec![focus_ring]))
            })
            .into_any_element()
    }

    fn render_multiline(
        &self,
        focus_handle: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let min_lines = self.lines.map_or(1, |(min_lines, _)| min_lines);
        let has_error = self.error.is_some();
        let style = Self::style(cx);
        let corner_radius = GLASS_RADIUS_MEDIUM;
        let min_height = FIELD_HEIGHT + FIELD_LINE_HEIGHT * (min_lines.saturating_sub(1) as f32);

        raised_card(corner_radius, cx)
            .debug_selector(|| "INPUT_FIELD".into())
            .border_color(style.border_color)
            .v_flex()
            .flex_none()
            .w_full()
            .min_w(self.min_width)
            .min_h(min_height)
            .px(FIELD_PADDING_X)
            .py(FIELD_PADDING_Y)
            .track_focus(focus_handle)
            .text_color(style.text_color)
            .when(has_error, |this| this.border_color(style.error_border))
            .child(
                div()
                    .debug_selector(|| "INPUT_FIELD_TEXT".into())
                    .w_full()
                    .min_w_0()
                    .child(self.editor.render_with_style(
                        style.text_color,
                        self.text_style,
                        window,
                        cx,
                    )),
            )
            .when(!has_error, |this| {
                let focus_ring = keyboard_focus_ring(cx.theme().colors().border_focused);
                this.focus_visible(move |focused| focused.shadow(vec![focus_ring]))
            })
            .into_any_element()
    }
}

impl Render for InputField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(masked) = self.masked {
            self.editor.set_masked(masked, window, cx);
        }

        let desired_max_lines = self.lines.map(|(_, max_lines)| max_lines);
        if self.applied_max_lines != Some(desired_max_lines) {
            self.editor.set_multiline(desired_max_lines, window, cx);
            self.applied_max_lines = Some(desired_max_lines);
        }

        let focus_handle = self.editor.focus_handle(cx);
        let configured_handle = if let Some(tab_index) = self.tab_index {
            focus_handle.tab_index(tab_index).tab_stop(self.tab_stop)
        } else if !self.tab_stop {
            focus_handle.tab_stop(false)
        } else {
            focus_handle
        };
        let error_color = danger_color(cx);

        v_flex()
            .id(self.placeholder.clone())
            .w_full()
            .gap(FIELD_LABEL_GAP)
            .when_some(self.label.clone(), |this, label| {
                this.child(
                    div()
                        .debug_selector(|| "INPUT_FIELD_LABEL".into())
                        .child(Label::new(label).size(self.label_size)),
                )
            })
            .map(|this| {
                if self.search {
                    this.child(self.render_search_line(&configured_handle, window, cx))
                } else if self.lines.is_some() {
                    this.child(self.render_multiline(&configured_handle, window, cx))
                } else {
                    this.child(self.render_single_line(&configured_handle, window, cx))
                }
            })
            .when_some(self.error.clone(), |this, error| {
                this.child(
                    SurfaceMotion::ROW.present(
                        ("input-error", cx.entity_id()),
                        div().debug_selector(|| "INPUT_FIELD_ERROR".into()).child(
                            Label::new(error)
                                .size(LabelSize::Small)
                                .color(Color::Custom(error_color)),
                        ),
                        cx,
                    ),
                )
            })
    }
}

impl Component for InputField {
    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn description() -> &'static str {
        "A single-line text field used for search inputs, \
        form fields, and similar inputs, supporting labels, placeholders, \
        leading icons, and masked content."
    }

    fn preview(window: &mut Window, cx: &mut App) -> AnyElement {
        let input_small = cx.new(|cx| {
            InputField::new(window, cx, "placeholder")
                .label("Small Label")
                .label_size(LabelSize::Small)
        });

        let input_regular = cx.new(|cx| {
            InputField::new(window, cx, "placeholder")
                .label("Regular Label")
                .label_size(LabelSize::Default)
        });

        let search = cx.new(|cx| InputField::new(window, cx, "Search…").search());
        let filled = cx.new(|cx| {
            let field = InputField::new(window, cx, "Search…").search();
            field.set_text("pascal", window, cx);
            field
        });

        v_flex()
            .gap(px(24.))
            .child(example_group(vec![
                single_example("Search", div().child(search).into_any_element()),
                single_example("Search with Text", div().child(filled).into_any_element()),
            ]))
            .children(vec![example_group(vec![
                single_example("Small Label", div().child(input_small).into_any_element()),
                single_example(
                    "Default Label",
                    div().child(input_regular).into_any_element(),
                ),
            ])])
            .into_any_element()
    }
}
