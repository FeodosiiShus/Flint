use crate::prelude::*;

/// A number beside an icon, with the placeholder colour and no fill.
///
/// The count is capped at 99 and displayed as "99+" beyond that.
#[derive(IntoElement, RegisterComponent)]
pub struct CountBadge {
    count: usize,
}

impl CountBadge {
    pub fn new(count: usize) -> Self {
        Self { count }
    }
}

impl RenderOnce for CountBadge {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let label = if self.count > 99 {
            "99+".to_string()
        } else {
            self.count.to_string()
        };

        Label::new(label)
            .size(LabelSize::Small)
            .color(Color::Placeholder)
    }
}

impl Component for CountBadge {
    fn scope() -> ComponentScope {
        ComponentScope::Status
    }

    fn description() -> &'static str {
        "A number shown beside an icon, without a fill."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let with_icon = |count: usize| {
            h_flex()
                .gap(px(6.))
                .items_center()
                .child(Icon::new(IconName::Bell).color(Color::Muted))
                .child(CountBadge::new(count))
                .into_any_element()
        };

        v_flex()
            .gap_6()
            .child(example_group_with_title(
                "With a number",
                vec![
                    single_example("Count", with_icon(3)),
                    single_example("Capped", with_icon(150)),
                ],
            ))
            .into_any_element()
    }
}
