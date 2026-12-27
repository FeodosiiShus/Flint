use gpui::{AnyElement, App, ClickEvent, ElementId, Hsla, Rgba, Window, transparent_black};
use std::rc::Rc;

use crate::components::button::{DISABLED_FILL_OPACITY, focus_ring_color};
use crate::{
    ButtonStyle, HOVER_FILL_OPACITY, PRESSED_FILL_OPACITY, TOGGLE_MARK_SIDE, TOGGLE_MARK_SLOT,
    danger_color, keyboard_focus_ring, light_fill, prelude::*, separator_color, toggle_motion,
};

/// The group of a control and its label: pointing at the label lights the control too.
pub(crate) const TOGGLE_GROUP: SharedString = SharedString::new_static("toggle");

pub(super) type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The fills of a control that is on or off, in its states.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ToggleFills {
    pub rest: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
}

impl ToggleFills {
    pub fn on(cx: &App) -> Self {
        let fills = ButtonStyle::Primary.fills(cx);
        Self {
            rest: fills.rest,
            hover: fills.hover,
            pressed: fills.pressed,
        }
    }

    pub fn disabled(cx: &App) -> Self {
        let fill = light_fill(DISABLED_FILL_OPACITY, cx);
        Self {
            rest: fill,
            hover: fill,
            pressed: fill,
        }
    }

    /// The fills `position` of the way from `off` to `on`.
    pub fn between(off: Self, on: Self, position: f32) -> Self {
        Self {
            rest: mix(off.rest, on.rest, position),
            hover: mix(off.hover, on.hover, position),
            pressed: mix(off.pressed, on.pressed, position),
        }
    }
}

/// The box of a checkbox or the circle of a radio.
pub(crate) struct ToggleMark {
    id: ElementId,
    corner_radius: Pixels,
    on: bool,
    content: Option<AnyElement>,
    disabled: bool,
    invalid: bool,
    follows_mouse: bool,
    keyboard: Option<(isize, Option<ClickHandler>)>,
}

impl ToggleMark {
    /// `content` is drawn in the middle, and fades in as the mark turns on.
    pub fn new(
        id: impl Into<ElementId>,
        corner_radius: Pixels,
        on: bool,
        content: Option<AnyElement>,
    ) -> Self {
        Self {
            id: id.into(),
            corner_radius,
            on,
            content,
            disabled: false,
            invalid: false,
            follows_mouse: false,
            keyboard: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Gets lighter while the mouse is over [`TOGGLE_GROUP`].
    pub fn follows_mouse(mut self, follows_mouse: bool) -> Self {
        self.follows_mouse = follows_mouse;
        self
    }

    /// Lets the keyboard reach the mark itself.
    pub fn keyboard(mut self, tab_index: Option<isize>, on_click: Option<ClickHandler>) -> Self {
        self.keyboard = tab_index.map(|tab_index| (tab_index, on_click));
        self
    }

    fn draw(self, cx: &App) -> AnyElement {
        let outline = if self.invalid {
            danger_color(cx)
        } else if self.disabled {
            separator_color(cx)
        } else {
            light_fill(EMPTY_OUTLINE_OPACITY, cx)
        };
        let (off, on, on_outline) = if self.disabled {
            let off = ToggleFills {
                rest: transparent_black(),
                hover: transparent_black(),
                pressed: transparent_black(),
            };
            (off, ToggleFills::disabled(cx), transparent_black())
        } else {
            let off = ToggleFills {
                rest: transparent_black(),
                hover: light_fill(HOVER_FILL_OPACITY, cx),
                pressed: light_fill(PRESSED_FILL_OPACITY, cx),
            };
            let on = ToggleFills::on(cx);
            let on_outline = if self.invalid {
                outline
            } else {
                transparent_black()
            };
            (off, on, on_outline)
        };
        let ring_color = toggle_focus_color(self.on, cx);
        let focus_ring = keyboard_focus_ring(ring_color);
        // The outline would show as a second line around the ring.
        let focused_outline = if self.on { on_outline } else { ring_color };
        let follows_mouse = self.follows_mouse;
        let content = self.content;
        let turned_on = self.on;

        let mark = div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .justify_center()
            .items_center()
            .size(TOGGLE_MARK_SIDE)
            .rounded(self.corner_radius)
            .border_1()
            .when_some(self.keyboard, |this, (tab_index, on_click)| {
                this.tab_index(tab_index)
                    .focus_visible(move |style| {
                        style.border_color(focused_outline).shadow(vec![focus_ring])
                    })
                    .when_some(on_click, |this, on_click| {
                        this.on_click(move |click, window, cx| {
                            cx.stop_propagation();
                            on_click(click, window, cx)
                        })
                    })
            });
        toggle_motion(
            (self.id, "check-motion"),
            self.on,
            mark,
            move |this, position| {
                let fills = ToggleFills::between(off, on, position);
                this.bg(fills.rest)
                    .border_color(mix(outline, on_outline, position))
                    .when(follows_mouse, |this| {
                        this.group_hover(TOGGLE_GROUP, move |style| style.bg(fills.hover))
                            .group_active(TOGGLE_GROUP, move |style| style.bg(fills.pressed))
                    })
                    .children(content.map(|content| {
                        let opacity = if turned_on { position } else { 1. };
                        div().flex_none().opacity(opacity).child(content)
                    }))
            },
            cx,
        )
    }

    pub fn render(self, cx: &App) -> AnyElement {
        div()
            .flex()
            .flex_none()
            .justify_center()
            .items_center()
            .size(TOGGLE_MARK_SLOT)
            .child(self.draw(cx))
            .into_any_element()
    }

    fn render_bare(self, cx: &App) -> AnyElement {
        self.draw(cx)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleMarkKind {
    Checkbox,
    Radio,
}

pub fn toggle_mark(
    id: impl Into<ElementId>,
    kind: ToggleMarkKind,
    selected: bool,
    cx: &App,
) -> AnyElement {
    let mark = match kind {
        ToggleMarkKind::Checkbox => super::checkbox::checkbox_mark(id, selected, false),
        ToggleMarkKind::Radio => super::radio::radio_mark(id, selected, false, cx),
    };
    mark.render_bare(cx)
}

/// Strong enough to be seen without the fill, which the surfaces almost swallow.
const EMPTY_OUTLINE_OPACITY: f32 = 0.3;

/// Blue on blue would not show.
pub(super) fn toggle_focus_color(on: bool, cx: &App) -> Hsla {
    if on {
        focus_ring_color(ButtonStyle::Primary, cx)
    } else {
        focus_ring_color(ButtonStyle::Ghost, cx)
    }
}

/// The color `position` of the way from `off` to `on`.
fn mix(off: Hsla, on: Hsla, position: f32) -> Hsla {
    if position <= 0. {
        return off;
    }
    if position >= 1. {
        return on;
    }
    let (from, to) = (Rgba::from(off), Rgba::from(on));
    let alpha = from.a + (to.a - from.a) * position;
    let channel = |from_channel: f32, to_channel: f32| {
        if alpha <= 0. {
            return to_channel;
        }
        (from_channel * from.a * (1. - position) + to_channel * to.a * position) / alpha
    };
    Hsla::from(Rgba {
        r: channel(from.r, to.r),
        g: channel(from.g, to.g),
        b: channel(from.b, to.b),
        a: alpha,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::calculate_contrast_ratio;

    fn assert_stands_out(fill: Hsla, surfaces: [u32; 3]) {
        for surface in surfaces {
            let surface: Hsla = gpui::rgb(surface).into();
            let hovered_card = surface.blend(fill.opacity(HOVER_FILL_OPACITY));
            for behind in [surface, hovered_card] {
                let outline = behind.blend(fill.opacity(EMPTY_OUTLINE_OPACITY));
                let ratio = calculate_contrast_ratio(outline, behind);
                assert!(ratio >= 2., "{ratio} on {behind:?}");
            }
        }
    }

    #[test]
    fn the_outline_of_an_empty_mark_stands_out_in_light_themes() {
        assert_stands_out(gpui::black(), [0xffffff, 0xfafafa, 0xdcdcdc]);
    }

    #[test]
    fn the_outline_of_an_empty_mark_stands_out_in_dark_themes() {
        assert_stands_out(gpui::white(), [0x1b1c1e, 0x27282c, 0x3b414d]);
    }
}
