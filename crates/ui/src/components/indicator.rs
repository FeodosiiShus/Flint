use super::AnyIcon;
use crate::{INDICATOR_DOT_SIZE, prelude::*};

#[derive(Default)]
enum IndicatorKind {
    #[default]
    Dot,
    Bar,
    Icon(AnyIcon),
}

#[derive(IntoElement, RegisterComponent)]
pub struct Indicator {
    kind: IndicatorKind,
    border_color: Option<Color>,
    pub color: Color,
}

impl Indicator {
    pub fn dot() -> Self {
        Self {
            kind: IndicatorKind::Dot,
            border_color: None,
            color: Color::Default,
        }
    }

    pub fn bar() -> Self {
        Self {
            kind: IndicatorKind::Bar,
            border_color: None,

            color: Color::Default,
        }
    }

    pub fn icon(icon: impl Into<AnyIcon>) -> Self {
        Self {
            kind: IndicatorKind::Icon(icon.into()),
            border_color: None,

            color: Color::Default,
        }
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    pub fn border_color(mut self, color: Color) -> Self {
        self.border_color = Some(color);
        self
    }
}

impl RenderOnce for Indicator {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let container = div().flex_none();
        let container = if let Some(border_color) = self.border_color {
            if matches!(self.kind, IndicatorKind::Dot | IndicatorKind::Bar) {
                container.border_1().border_color(border_color.color(cx))
            } else {
                container
            }
        } else {
            container
        };

        match self.kind {
            IndicatorKind::Icon(icon) => container
                .child(icon.map(|icon| icon.custom_size(rems_from_px(8_f32)).color(self.color))),
            IndicatorKind::Dot => container
                .size(INDICATOR_DOT_SIZE)
                .rounded_full()
                .bg(self.color.color(cx)),
            IndicatorKind::Bar => container
                .w_full()
                .h_1p5()
                .rounded_t_sm()
                .bg(self.color.color(cx)),
        }
    }
}

impl Component for Indicator {
    fn scope() -> ComponentScope {
        ComponentScope::Status
    }

    fn description() -> &'static str {
        "Visual indicators used to represent status, notifications, \
        or draw attention to specific elements."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        v_flex()
            .gap_6()
            .children(vec![
                example_group_with_title(
                    "Dot Indicators",
                    vec![
                        single_example("Default", Indicator::dot().into_any_element()),
                        single_example(
                            "Success",
                            Indicator::dot().color(Color::Success).into_any_element(),
                        ),
                        single_example(
                            "Warning",
                            Indicator::dot().color(Color::Warning).into_any_element(),
                        ),
                        single_example(
                            "Error",
                            Indicator::dot().color(Color::Error).into_any_element(),
                        ),
                        single_example(
                            "With Border",
                            Indicator::dot()
                                .color(Color::Accent)
                                .border_color(Color::Default)
                                .into_any_element(),
                        ),
                    ],
                ),
                example_group_with_title(
                    "Bar Indicators",
                    vec![
                        single_example("Default", Indicator::bar().into_any_element()),
                        single_example(
                            "Success",
                            Indicator::bar().color(Color::Success).into_any_element(),
                        ),
                        single_example(
                            "Warning",
                            Indicator::bar().color(Color::Warning).into_any_element(),
                        ),
                        single_example(
                            "Error",
                            Indicator::bar().color(Color::Error).into_any_element(),
                        ),
                    ],
                ),
                example_group_with_title(
                    "Icon Indicators",
                    vec![
                        single_example(
                            "Default",
                            Indicator::icon(Icon::new(IconName::Circle)).into_any_element(),
                        ),
                        single_example(
                            "Success",
                            Indicator::icon(Icon::new(IconName::Check))
                                .color(Color::Success)
                                .into_any_element(),
                        ),
                        single_example(
                            "Warning",
                            Indicator::icon(Icon::new(IconName::Warning))
                                .color(Color::Warning)
                                .into_any_element(),
                        ),
                        single_example(
                            "Error",
                            Indicator::icon(Icon::new(IconName::Close))
                                .color(Color::Error)
                                .into_any_element(),
                        ),
                    ],
                ),
            ])
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    struct Dot;

    impl Render for Dot {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            h_flex().size_full().items_start().child(
                div()
                    .debug_selector(|| "DOT".into())
                    .flex_none()
                    .child(Indicator::dot()),
            )
        }
    }

    #[gpui::test]
    fn a_dot_is_6_px_at_any_font_size_of_the_app(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings = settings::SettingsStore::test(cx);
            cx.set_global(settings);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        let (_, cx) = cx.add_window_view(|_, _| Dot);
        for rem in [13., 15., 20.] {
            cx.update(|window, cx| {
                window.set_rem_size(px(rem));
                window.draw(cx).clear(cx);
            });
            let dot = cx.debug_bounds("DOT").expect("the dot is drawn");
            assert_eq!(dot.size, gpui::size(px(6.), px(6.)), "at {rem} px");
        }
    }
}
