use crate::{CommonAnimationExt as _, prelude::*};

/// Says that something works and nobody knows how long it takes.
#[derive(IntoElement, RegisterComponent)]
pub struct Spinner {
    id: ElementId,
    color: Color,
    size: IconSize,
}

impl Spinner {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            color: Color::Muted,
            size: IconSize::Small,
        }
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// For a spinner in place of an icon that grows with its toolbar.
    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for Spinner {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        Icon::new(IconName::LoadCircle)
            .size(self.size)
            .color(self.color)
            .with_keyed_rotate_animation(self.id, 2)
    }
}

impl Component for Spinner {
    fn scope() -> ComponentScope {
        ComponentScope::Status
    }

    fn description() -> &'static str {
        "Something works, with no end in sight. Beside content that loads again, show it through \
        a LoadingGate, so that it doesn't flash."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        v_flex()
            .child(
                example_group_with_title(
                    "On its own",
                    vec![single_example(
                        "Works",
                        Spinner::new("alone").into_any_element(),
                    )],
                )
                .description("One turn per second. With Reduce Motion it stands still."),
            )
            .child(example_group_with_title(
                "Beside text",
                vec![
                    single_example(
                        "Muted",
                        h_flex()
                            .gap_1p5()
                            .child(Spinner::new("muted"))
                            .child(Label::new("Running tests").color(Color::Muted))
                            .into_any_element(),
                    ),
                    single_example(
                        "In the colour of its text",
                        h_flex()
                            .gap_1p5()
                            .child(Spinner::new("default").color(Color::Default))
                            .child(Label::new("Read the open files"))
                            .into_any_element(),
                    ),
                ],
            ))
            .into_any_element()
    }
}
