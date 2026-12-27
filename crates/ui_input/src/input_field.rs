use component::{example_group, single_example};

use gpui::{App, FocusHandle, Focusable, Hsla, Length};
use std::sync::Arc;

use ui::prelude::*;
use ui::{
    CloseButton, CloseButtonSize, SurfaceMotion, Tooltip, component_corner_radii, field,
    field_focus_ring, keyboard_focus_ring,
};

use crate::ErasedEditor;

pub struct InputFieldStyle {
    text_color: Hsla,
    background_color: Hsla,
    border_color: Hsla,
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
        editor.set_placeholder_text(placeholder_text, window, cx);

        Self {
            label: None,
            label_size: LabelSize::Small,
            placeholder: SharedString::new(placeholder_text),
            editor,
            start_icon: None,
            min_width: px(192.).into(),
            tab_index: None,
            tab_stop: true,
            masked: None,
            error: None,
            search: false,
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
    fn render_search_line(
        &self,
        focus_handle: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let focused = self.editor.focus_handle(cx).contains_focused(window, cx);
        let focus_color = cx.theme().colors().border_focused;
        let error_border = cx.theme().status().error_border;

        field(cx)
            .debug_selector(|| "SEARCH_FIELD".into())
            .track_focus(focus_handle)
            .w_full()
            .min_w(self.min_width)
            .when(self.error.is_some(), |this| this.border_color(error_border))
            .when(focused, |this| {
                this.shadow(vec![keyboard_focus_ring(focus_color)])
            })
            .children(
                self.start_icon
                    .map(|icon| Icon::new(icon).size(IconSize::Small).color(Color::Muted)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.editor.render(window, cx)),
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
}

impl Render for InputField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = self.editor.clone();

        if let Some(masked) = self.masked {
            self.editor.set_masked(masked, window, cx);
        }

        let corner_radius = component_corner_radii(cx).input;
        let theme_color = cx.theme().colors();

        let style = InputFieldStyle {
            text_color: theme_color.text,
            background_color: theme_color.editor_background,
            border_color: theme_color.border_variant,
        };

        let focus_handle = self.editor.focus_handle(cx);

        let has_error = self.error.is_some();
        let error_border = cx.theme().status().error_border;

        let configured_handle = if let Some(tab_index) = self.tab_index {
            focus_handle.tab_index(tab_index).tab_stop(self.tab_stop)
        } else if !self.tab_stop {
            focus_handle.tab_stop(false)
        } else {
            focus_handle
        };

        v_flex()
            .id(self.placeholder.clone())
            .w_full()
            .gap_1()
            .when_some(self.label.clone(), |this, label| {
                this.child(Label::new(label).size(self.label_size))
            })
            .map(|this| {
                if self.search {
                    return this.child(self.render_search_line(&configured_handle, window, cx));
                }
                this.child(
                    h_flex()
                        .track_focus(&configured_handle)
                        .min_w(self.min_width)
                        .min_h_8()
                        .w_full()
                        .px_2()
                        .py_1p5()
                        .flex_grow_1()
                        .text_color(style.text_color)
                        .rounded(corner_radius)
                        .bg(style.background_color)
                        .border_1()
                        .border_color(style.border_color)
                        .relative()
                        .when(has_error, |this| this.border_color(error_border))
                        .when_some(self.start_icon, |this, icon| {
                            this.gap_1()
                                .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
                        })
                        .child(self.editor.render(window, cx))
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
                                .icon_size(IconSize::Small)
                                .icon_color(Color::Muted)
                                .tooltip(Tooltip::text(if is_masked { "Show" } else { "Hide" }))
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        if let Some(ref mut masked) = this.masked {
                                            *masked = !*masked;
                                            this.editor.set_masked(*masked, window, cx);
                                            cx.notify();
                                        }
                                    },
                                )),
                            )
                        })
                        .when(
                            !has_error && editor.focus_handle(cx).contains_focused(window, cx),
                            |this| {
                                this.border_color(gpui::transparent_black()).child(
                                    field_focus_ring(
                                        ("input-focus", cx.entity_id()),
                                        corner_radius,
                                        style.border_color,
                                        cx,
                                    ),
                                )
                            },
                        ),
                )
            })
            .when_some(self.error.clone(), |this, error| {
                this.child(SurfaceMotion::ROW.present(
                    ("input-error", cx.entity_id()),
                    Label::new(error).size(LabelSize::Small).color(Color::Error),
                    cx,
                ))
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
        let input_small =
            cx.new(|cx| InputField::new(window, cx, "placeholder").label("Small Label"));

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
            .gap_6()
            .child(example_group(vec![
                single_example("Search", div().child(search).into_any_element()),
                single_example("Search with Text", div().child(filled).into_any_element()),
            ]))
            .children(vec![example_group(vec![
                single_example(
                    "Small Label (Default)",
                    div().child(input_small).into_any_element(),
                ),
                single_example(
                    "Regular Label",
                    div().child(input_regular).into_any_element(),
                ),
            ])])
            .into_any_element()
    }
}
