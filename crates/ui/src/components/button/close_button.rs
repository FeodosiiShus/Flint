use gpui::{AnyView, ClickEvent, CursorStyle, svg};

use crate::{
    ButtonLike, ButtonSize, CLOSE_BUTTON_HOVER_ALPHA, CloseButtonSize, IconName,
    STRONG_PRESSED_FILL_OPACITY, light_fill, prelude::*, strong_text,
};

/// The one close (×) button of the UI: IntelliJ's `closeSmall` glyph on a circular hover fill.
///
/// Tabs, chips and fields use [`CloseButtonSize::Inline`]; dialog, popup and balloon headers use
/// [`CloseButtonSize::Header`].
#[derive(IntoElement)]
pub struct CloseButton {
    id: ElementId,
    size: CloseButtonSize,
    scale: f32,
    icon_color: Color,
    disabled: bool,
    cursor_style: CursorStyle,
    visible_on_hover: Option<SharedString>,
    aria_label: SharedString,
    on_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
    tooltip: Option<Box<dyn Fn(&mut Window, &mut App) -> AnyView + 'static>>,
}

impl CloseButton {
    pub fn new(id: impl Into<ElementId>, size: CloseButtonSize) -> Self {
        Self {
            id: id.into(),
            size,
            scale: 1.,
            icon_color: Color::Muted,
            disabled: false,
            cursor_style: CursorStyle::PointingHand,
            visible_on_hover: None,
            aria_label: SharedString::new_static("Close"),
            on_click: None,
            tooltip: None,
        }
    }

    /// Scales the button with a configured chrome icon size (see [`crate::chrome_icon_scale`]).
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    pub fn icon_color(mut self, color: Color) -> Self {
        self.icon_color = color;
        self
    }

    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = label.into();
        self
    }

    pub fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.tooltip = Some(Box::new(tooltip));
        self
    }

    pub fn debug_selector_for(id: &ElementId) -> String {
        format!("CLOSE_BUTTON-{id}")
    }
}

impl Clickable for CloseButton {
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    fn cursor_style(mut self, cursor_style: CursorStyle) -> Self {
        self.cursor_style = cursor_style;
        self
    }
}

impl Disableable for CloseButton {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl VisibleOnHover for CloseButton {
    fn visible_on_hover(mut self, group_name: impl Into<SharedString>) -> Self {
        self.visible_on_hover = Some(group_name.into());
        self
    }
}

impl RenderOnce for CloseButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let metrics = self.size.metrics();
        let side = metrics.box_side * self.scale;
        let icon_side = (metrics.icon_side * self.scale).round();
        let hover_fill = light_fill(CLOSE_BUTTON_HOVER_ALPHA, cx);
        let pressed_fill = light_fill(STRONG_PRESSED_FILL_OPACITY, cx);
        let rest_color = if self.disabled {
            cx.theme().colors().icon_disabled
        } else {
            self.icon_color.color(cx)
        };
        let hover_color = if self.disabled {
            rest_color
        } else if self.icon_color == Color::Muted {
            strong_text(cx)
        } else {
            rest_color
        };
        let selector = Self::debug_selector_for(&self.id);

        let mut button = ButtonLike::new(self.id)
            .size(ButtonSize::None)
            .corner_radius(side / 2.)
            .hover_background(hover_fill)
            .open_background(pressed_fill)
            .aria_label(self.aria_label)
            .disabled(self.disabled)
            .cursor_style(self.cursor_style)
            .when_some(self.visible_on_hover, |button, group| {
                button.visible_on_hover(group)
            })
            .when_some(self.tooltip, |button, tooltip| {
                button.tooltip(move |window, cx| tooltip(window, cx))
            })
            .when_some(self.on_click, |button, on_click| {
                button.on_click(move |event, window, cx| on_click(event, window, cx))
            });
        button.base = button.base.debug_selector(move || selector);
        button.fixed_side = Some(side);
        button.child(
            svg()
                .path(IconName::Close.path())
                .flex_none()
                .size(icon_side)
                .text_color(rest_color)
                .group_hover("", move |style| style.text_color(hover_color)),
        )
    }
}
