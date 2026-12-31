use gpui::{Hsla, IntoElement, PathBuilder, Refineable as _, StyleRefinement, canvas, point};

use crate::prelude::*;

#[derive(Clone, Copy, PartialEq)]
enum DividerStyle {
    Solid,
    Dashed,
}

#[derive(Clone, Copy, PartialEq)]
enum DividerDirection {
    Horizontal,
    Vertical,
}

/// The color of a [`Divider`].
#[derive(Default)]
pub enum DividerColor {
    /// Shows on every surface, also on the frame of a light theme.
    #[default]
    Separator,
    Border,
    BorderFaded,
    BorderVariant,
}

impl DividerColor {
    pub fn hsla(self, cx: &mut App) -> Hsla {
        match self {
            DividerColor::Separator => crate::separator_color(cx),
            DividerColor::Border => cx.theme().colors().border,
            DividerColor::BorderFaded => cx.theme().colors().border.opacity(0.6),
            DividerColor::BorderVariant => cx.theme().colors().border_variant,
        }
    }
}

#[derive(IntoElement, RegisterComponent)]
pub struct Divider {
    line_style: DividerStyle,
    direction: DividerDirection,
    color: DividerColor,
    style: StyleRefinement,
}

impl Divider {
    pub fn horizontal() -> Self {
        Self {
            line_style: DividerStyle::Solid,
            direction: DividerDirection::Horizontal,
            color: DividerColor::default(),
            style: StyleRefinement::default(),
        }
    }

    pub fn vertical() -> Self {
        Self {
            line_style: DividerStyle::Solid,
            direction: DividerDirection::Vertical,
            color: DividerColor::default(),
            style: StyleRefinement::default(),
        }
    }

    pub fn horizontal_dashed() -> Self {
        Self {
            line_style: DividerStyle::Dashed,
            direction: DividerDirection::Horizontal,
            color: DividerColor::default(),
            style: StyleRefinement::default(),
        }
    }

    pub fn vertical_dashed() -> Self {
        Self {
            line_style: DividerStyle::Dashed,
            direction: DividerDirection::Vertical,
            color: DividerColor::default(),
            style: StyleRefinement::default(),
        }
    }

    pub fn color(mut self, color: DividerColor) -> Self {
        self.color = color;
        self
    }

    pub fn render_solid(self, base: Div, cx: &mut App) -> impl IntoElement {
        base.bg(self.color.hsla(cx))
    }

    pub fn render_dashed(self, base: Div) -> impl IntoElement {
        base.relative().child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| {
                    let mut builder = PathBuilder::stroke(px(1.)).dash_array(&[px(4.), px(2.)]);
                    let (start, end) = match self.direction {
                        DividerDirection::Horizontal => {
                            let x = bounds.origin.x;
                            let y = bounds.origin.y + px(0.5);
                            (point(x, y), point(x + bounds.size.width, y))
                        }
                        DividerDirection::Vertical => {
                            let x = bounds.origin.x + px(0.5);
                            let y = bounds.origin.y;
                            (point(x, y), point(x, y + bounds.size.height))
                        }
                    };
                    builder.move_to(start);
                    builder.line_to(end);
                    if let Ok(line) = builder.build() {
                        window.paint_path(line, self.color.hsla(cx));
                    }
                },
            )
            .absolute()
            .size_full(),
        )
    }
}

impl Styled for Divider {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Divider {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut base = match self.direction {
            DividerDirection::Horizontal => div()
                .min_w_0()
                .h(crate::utils::DIVIDER_HEIGHT)
                .max_h(crate::utils::DIVIDER_HEIGHT)
                .w_full(),
            DividerDirection::Vertical => div().min_w_0().w_px().h(px(16.)),
        };

        base.style().refine(&self.style);

        match self.line_style {
            DividerStyle::Solid => self.render_solid(base, cx).into_any_element(),
            DividerStyle::Dashed => self.render_dashed(base).into_any_element(),
        }
    }
}

impl Component for Divider {
    fn scope() -> ComponentScope {
        ComponentScope::Layout
    }

    fn description() -> &'static str {
        "Visual separator used to create divisions between groups of content \
        or sections in a layout."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let beside = |divider: Divider| {
            h_flex()
                .gap_2()
                .child(Label::new("Left"))
                .child(divider)
                .child(Label::new("Right"))
                .into_any_element()
        };
        let between = |divider: Divider| {
            v_flex()
                .w_full()
                .gap_2()
                .child(Label::new("Above"))
                .child(divider)
                .child(Label::new("Below"))
                .into_any_element()
        };
        let example = |name: &'static str, element| single_example(name, element).width(px(160.));
        v_flex()
            .children([
                example_group_with_title(
                    "Horizontal",
                    vec![
                        example("Line", between(Divider::horizontal())),
                        example("Dashed", between(Divider::horizontal_dashed())),
                    ],
                ),
                example_group_with_title(
                    "Vertical",
                    vec![
                        example("Line", beside(Divider::vertical())),
                        example("Dashed", beside(Divider::vertical_dashed())),
                    ],
                ),
            ])
            .into_any_element()
    }
}
