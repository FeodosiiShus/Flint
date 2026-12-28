use gpui::{Axis, CursorStyle, Interactivity, Stateful};

use crate::prelude::*;

const GRAB_WIDTH: Pixels = px(6.);
const LINE_WIDTH: Pixels = px(2.);
const REST_LINE_WIDTH: Pixels = px(1.);
const END_INSET: Pixels = px(12.);

/// The edge between two parts that the user drags. It takes no room: place it in a `relative`
/// parent over the gap between the parts, as wide as [`ResizeHandle::GRAB_WIDTH`], and give it
/// its handlers (`on_drag`, `on_mouse_up` for the double click that resets it).
#[derive(IntoElement, RegisterComponent)]
pub struct ResizeHandle {
    base: Stateful<Div>,
    axis: Axis,
    group: SharedString,
    shows_line: bool,
    dragging: bool,
    full_length: bool,
}

impl ResizeHandle {
    pub const GRAB_WIDTH: Pixels = GRAB_WIDTH;

    /// Between parts that stand side by side, so it is dragged sideways.
    pub fn between_columns(id: &'static str) -> Self {
        Self::new(id, Axis::Horizontal)
    }

    /// Between parts that stand above each other.
    pub fn between_rows(id: &'static str) -> Self {
        Self::new(id, Axis::Vertical)
    }

    fn new(id: &'static str, axis: Axis) -> Self {
        Self {
            base: div().id(id),
            axis,
            group: id.into(),
            shows_line: false,
            dragging: false,
            full_length: false,
        }
    }

    /// Shows a thin line also at rest, for two parts that nothing else separates.
    pub fn line(mut self) -> Self {
        self.shows_line = true;
        self
    }

    pub fn dragging(mut self, dragging: bool) -> Self {
        self.dragging = dragging;
        self
    }

    pub fn full_length(mut self) -> Self {
        self.full_length = true;
        self
    }
}

impl InteractiveElement for ResizeHandle {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl StatefulInteractiveElement for ResizeHandle {}

impl RenderOnce for ResizeHandle {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let accent = cx.theme().colors().text_accent;
        let group = self.group;
        let dragging = self.dragging;
        let is_horizontal = self.axis == Axis::Horizontal;
        let end_inset = if self.full_length { px(0.) } else { END_INSET };
        let line = |width: Pixels| {
            let offset = (GRAB_WIDTH - width) / 2.;
            div().absolute().map(|this| {
                if is_horizontal {
                    this.top(end_inset).bottom(end_inset).left(offset).w(width)
                } else {
                    this.left(end_inset).right(end_inset).top(offset).h(width)
                }
            })
        };
        self.base
            .group(group.clone())
            .occlude()
            .map(|this| {
                if is_horizontal {
                    this.w(GRAB_WIDTH)
                        .h_full()
                        .cursor(CursorStyle::ResizeColumn)
                } else {
                    this.h(GRAB_WIDTH).w_full().cursor(CursorStyle::ResizeRow)
                }
            })
            .when(self.shows_line, |this| {
                this.child(line(REST_LINE_WIDTH).bg(crate::separator_color(cx)))
            })
            .child(
                line(LINE_WIDTH)
                    .id("line")
                    .rounded_full()
                    .when(dragging, move |this| this.bg(accent))
                    .group_hover(group.clone(), move |style| style.bg(accent))
                    .group_active(group, move |style| style.bg(accent)),
            )
    }
}

impl Component for ResizeHandle {
    fn scope() -> ComponentScope {
        ComponentScope::Layout
    }

    fn description() -> &'static str {
        "The edge between two parts that the user drags. A double click resets it."
    }

    fn preview(_: &mut Window, cx: &mut App) -> AnyElement {
        let part = || {
            div()
                .flex_1()
                .h_full()
                .rounded(crate::GLASS_RADIUS_MEDIUM)
                .bg(cx.theme().colors().editor_background)
        };
        let columns = |handle: ResizeHandle| {
            h_flex()
                .w(px(180.))
                .h(px(96.))
                .child(part())
                .child(handle)
                .child(part())
                .into_any_element()
        };
        let example = |name: &'static str, id: &'static str| {
            single_example(name, columns(ResizeHandle::between_columns(id)))
        };
        v_flex()
            .child(example_group_with_title(
                "Side by side",
                vec![
                    example("Rest", "rest"),
                    example("Mouse over it", "hovered").state(ExampleState::Hovered),
                    example("Dragged", "dragged").state(ExampleState::Pressed),
                ],
            ))
            .child(example_group_with_title(
                "Nothing else separates them",
                vec![
                    single_example(
                        "Rest, with a line",
                        columns(ResizeHandle::between_columns("line").line()),
                    ),
                    single_example(
                        "Full length",
                        columns(
                            ResizeHandle::between_columns("full-length")
                                .line()
                                .full_length(),
                        ),
                    ),
                ],
            ))
            .into_any_element()
    }
}
