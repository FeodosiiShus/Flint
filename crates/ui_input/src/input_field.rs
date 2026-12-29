use component::{example_group, single_example};

use gpui::{
    AnyElement, App, CursorStyle, FocusHandle, Focusable, Hsla, IntoElement, Length, Pixels, Window,
};
use std::{ops::RangeInclusive, sync::Arc};

use ui::prelude::*;
use ui::{
    CloseButton, CloseButtonSize, FIELD_HEIGHT, FIELD_LABEL_GAP, FIELD_LINE_HEIGHT,
    FIELD_PADDING_X, FIELD_PADDING_Y, GLASS_RADIUS_MEDIUM, KeyBinding, SEARCH_FIELD_HEIGHT,
    SurfaceMotion, Tooltip, danger_color, field, keyboard_focus_ring, light_fill, raised_card,
    raised_fill, strong_text,
};

use crate::{ErasedEditor, FieldTextStyle};

pub struct InputFieldStyle {
    text_color: Hsla,
    border_color: Hsla,
    error_border: Hsla,
    fill: Hsla,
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
    hint: Option<SharedString>,
    search: bool,
    end_slot: Option<Box<dyn Fn(&mut Window, &mut App) -> AnyElement>>,
    on_clear: Option<Box<dyn Fn(&mut Window, &mut App)>>,
    clearable: bool,
    key_hint: Option<KeyBinding>,
    disabled: bool,
    height: Option<Pixels>,
    radius: Option<Pixels>,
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
            hint: None,
            search: false,
            end_slot: None,
            on_clear: None,
            clearable: true,
            key_hint: None,
            disabled: false,
            height: None,
            radius: None,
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

    pub fn end_slot(
        mut self,
        end_slot: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.end_slot = Some(Box::new(end_slot));
        self
    }

    pub fn on_clear(mut self, on_clear: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_clear = Some(Box::new(on_clear));
        self
    }

    pub fn clearable(mut self, clearable: bool) -> Self {
        self.clearable = clearable;
        self
    }

    pub fn key_hint(mut self, key_hint: KeyBinding) -> Self {
        self.key_hint = Some(key_hint);
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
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

    pub fn radius(mut self, radius: Pixels) -> Self {
        self.radius = Some(radius);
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

    pub fn set_lines(&mut self, lines: RangeInclusive<usize>, cx: &mut Context<Self>) {
        let range = Self::normalize_lines(&lines);
        if self.lines != Some(range) {
            self.lines = Some(range);
            cx.notify();
        }
    }

    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        if self.disabled != disabled {
            self.disabled = disabled;
            self.editor.set_read_only(disabled, cx);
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

    pub fn has_error(&self) -> bool {
        self.error.is_some()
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

    fn style(&self, cx: &App) -> InputFieldStyle {
        let theme = cx.theme();
        InputFieldStyle {
            text_color: if self.disabled {
                theme.colors().text_disabled
            } else {
                strong_text(cx)
            },
            border_color: gpui::transparent_black(),
            error_border: danger_color(cx).opacity(0.8),
            fill: if theme.appearance().is_light() {
                light_fill(0.05, cx)
            } else {
                raised_fill(cx)
            },
        }
    }

    fn focus_ring(corner_radius: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let ring = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .rounded(corner_radius)
            .shadow(vec![keyboard_focus_ring(
                cx.theme().colors().border_focused,
            )]);
        div()
            .absolute()
            .top(px(-1.))
            .right(px(-1.))
            .bottom(px(-1.))
            .left(px(-1.))
            .child(SurfaceMotion::FIELD_FOCUS.present(("input-focus", cx.entity_id()), ring, cx))
            .into_any_element()
    }

    fn error_outline(
        style: &InputFieldStyle,
        corner_radius: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let outline = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .rounded(corner_radius)
            .border_1()
            .border_color(style.error_border);
        div()
            .absolute()
            .top(px(-1.))
            .right(px(-1.))
            .bottom(px(-1.))
            .left(px(-1.))
            .child(SurfaceMotion::ROW.present(("input-error-outline", cx.entity_id()), outline, cx))
            .into_any_element()
    }

    fn trailing_parts(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl Iterator<Item = AnyElement> + use<> {
        let needs_text =
            (self.search && self.clearable && !self.disabled) || self.key_hint.is_some();
        let has_text = needs_text && self.editor.has_text(cx);
        let end_slot = self.end_slot.as_ref().map(|slot| slot(window, cx));
        let clear = (self.search && self.clearable && has_text && !self.disabled).then(|| {
            CloseButton::new("clear-search", CloseButtonSize::Inline)
                .aria_label("Clear")
                .tooltip(Tooltip::text("Clear"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.editor.clear(window, cx);
                    window.focus(&this.editor.focus_handle(cx), cx);
                    if let Some(on_clear) = this.on_clear.as_ref() {
                        on_clear(window, cx);
                    }
                    cx.notify();
                }))
                .into_any_element()
        });
        let key_hint = (!has_text)
            .then(|| self.key_hint.clone())
            .flatten()
            .map(|hint| hint.into_any_element());
        [end_slot, clear, key_hint].into_iter().flatten()
    }

    fn render_search_line(
        &self,
        focus_handle: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let focused = self.editor.focus_handle(cx).contains_focused(window, cx);
        let style = self.style(cx);
        let trailing = self.trailing_parts(window, cx);
        let corner_radius = self.radius.unwrap_or(GLASS_RADIUS_MEDIUM);

        field(cx)
            .debug_selector(|| "SEARCH_FIELD".into())
            .track_focus(focus_handle)
            .w_full()
            .min_w(self.min_width)
            .h(self.field_height())
            .rounded(corner_radius)
            .bg(style.fill)
            .border_color(style.border_color)
            .text_color(style.text_color)
            .when(self.disabled, |this| this.cursor(CursorStyle::Arrow))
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
            .children(trailing)
            .when(self.error.is_some(), |this| {
                this.child(Self::error_outline(&style, corner_radius, cx))
            })
            .when(focused && !self.disabled, |this| {
                this.child(Self::focus_ring(corner_radius, cx))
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
        let focused = self.editor.focus_handle(cx).contains_focused(window, cx);
        let style = self.style(cx);
        let trailing = self.trailing_parts(window, cx);
        let corner_radius = self.radius.unwrap_or(GLASS_RADIUS_MEDIUM);

        field(cx)
            .debug_selector(|| "INPUT_FIELD".into())
            .track_focus(focus_handle)
            .min_w(self.min_width)
            .w_full()
            .h(self.field_height())
            .rounded(corner_radius)
            .bg(style.fill)
            .border_color(style.border_color)
            .text_color(style.text_color)
            .when(self.disabled, |this| this.cursor(CursorStyle::Arrow))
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
            .children(trailing)
            .when(has_error, |this| {
                this.child(Self::error_outline(&style, corner_radius, cx))
            })
            .when(focused && !self.disabled, |this| {
                this.child(Self::focus_ring(corner_radius, cx))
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
        let focused = self.editor.focus_handle(cx).contains_focused(window, cx);
        let style = self.style(cx);
        let corner_radius = self.radius.unwrap_or(GLASS_RADIUS_MEDIUM);
        let min_height = FIELD_HEIGHT + FIELD_LINE_HEIGHT * (min_lines.saturating_sub(1) as f32);

        raised_card(corner_radius, cx)
            .debug_selector(|| "INPUT_FIELD".into())
            .bg(style.fill)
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
            .when(self.disabled, |this| this.cursor(CursorStyle::Arrow))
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
            .when(has_error, |this| {
                this.child(Self::error_outline(&style, corner_radius, cx))
            })
            .when(focused && !self.disabled, |this| {
                this.child(Self::focus_ring(corner_radius, cx))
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
        let tab_stop = self.tab_stop && !self.disabled;
        let configured_handle = if let Some(tab_index) = self.tab_index {
            focus_handle.tab_index(tab_index).tab_stop(tab_stop)
        } else if !tab_stop {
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
            .when_some(self.hint.clone(), |this, hint| {
                this.child(
                    div().debug_selector(|| "INPUT_FIELD_HINT".into()).child(
                        Label::new(hint)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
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
        let key_binding = |source: &str| {
            let keystrokes = gpui::Keystroke::parse(source)
                .ok()
                .map(gpui::KeybindingKeystroke::from_keystroke)
                .into_iter()
                .collect::<Vec<_>>();
            KeyBinding::from_keystrokes(keystrokes.into(), false)
        };

        let empty = cx.new(|cx| InputField::new(window, cx, "Branch name"));
        let filled = cx.new(|cx| {
            let field = InputField::new(window, cx, "Branch name");
            field.set_text("feature/css-modules", window, cx);
            field
        });
        let labelled = cx.new(|cx| {
            let field = InputField::new(window, cx, "Branch name").label("New branch name");
            field.set_text("feature/css-modules", window, cx);
            field
        });
        let error = cx.new(|cx| {
            let mut field = InputField::new(window, cx, "Branch name").label("New branch name");
            field.set_text("feature css", window, cx);
            field.set_error(Some("A branch name can't contain spaces."), cx);
            field
        });
        let hinted = cx.new(|cx| {
            InputField::new(window, cx, "Optional")
                .label("Name")
                .hint("Shown in the title row.")
        });
        let button = cx.new(|cx| {
            let field = InputField::new(window, cx, "Path").end_slot(|_, _| {
                IconButton::new("preview-end-slot", IconName::Settings).into_any_element()
            });
            field.set_text("~/projects/web-app", window, cx);
            field
        });
        let disabled = cx.new(|cx| {
            let mut field = InputField::new(window, cx, "Branch name");
            field.set_text("feature/css-modules", window, cx);
            field.set_disabled(true, cx);
            field
        });
        let password = cx.new(|cx| {
            let field = InputField::new(window, cx, "Password").masked(true);
            field.set_text("secret", window, cx);
            field
        });
        let long = cx.new(|cx| {
            let field = InputField::new(window, cx, "Branch name");
            field.set_text(
                "a-very-long-branch-name-that-does-not-fit-into-this-field",
                window,
                cx,
            );
            field
        });

        let search = cx.new(|cx| {
            InputField::new(window, cx, "Search…")
                .search()
                .key_hint(key_binding("cmd-f"))
        });
        let search_with_text = cx.new(|cx| {
            let field = InputField::new(window, cx, "Search…").search();
            field.set_text("pascal", window, cx);
            field
        });
        let search_with_options = cx.new(|cx| {
            let field = InputField::new(window, cx, "Filter commits…")
                .search()
                .end_slot(|_, _| {
                    IconButton::new("preview-search-options", IconName::Settings).into_any_element()
                });
            field.set_text("button", window, cx);
            field
        });
        let lines_empty = cx.new(|cx| InputField::new(window, cx, "Commit message").lines(1..=3));
        let lines_filled = cx.new(|cx| {
            let field = InputField::new(window, cx, "Commit message").lines(1..=3);
            field.set_text(
                "Fix the login form\nKeeps the caret visible on Safari.",
                window,
                cx,
            );
            field
        });

        v_flex()
            .gap(px(24.))
            .child(example_group(vec![
                single_example("Empty", div().child(empty).into_any_element()),
                single_example("Filled", div().child(filled).into_any_element()),
                single_example("Disabled", div().child(disabled).into_any_element()),
            ]))
            .child(example_group(vec![
                single_example("With a label", div().child(labelled).into_any_element()),
                single_example("With an error", div().child(error).into_any_element()),
                single_example("With a button", div().child(button).into_any_element()),
            ]))
            .child(example_group(vec![
                single_example("Password", div().child(password).into_any_element()),
                single_example("Long text", div().child(long).into_any_element()),
                single_example("With a hint", div().child(hinted).into_any_element()),
            ]))
            .child(example_group(vec![
                single_example("Search", div().child(search).into_any_element()),
                single_example(
                    "Search with text",
                    div().child(search_with_text).into_any_element(),
                ),
                single_example(
                    "Search with options",
                    div().child(search_with_options).into_any_element(),
                ),
            ]))
            .child(example_group(vec![
                single_example(
                    "Multiline empty",
                    div().child(lines_empty).into_any_element(),
                ),
                single_example(
                    "Multiline filled",
                    div().child(lines_filled).into_any_element(),
                ),
            ]))
            .into_any_element()
    }
}
