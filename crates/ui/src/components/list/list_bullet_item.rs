use crate::{ButtonLink, prelude::*};
use component::{Component, ComponentScope, example_group, single_example};
use gpui::{IntoElement, ParentElement, SharedString};

#[derive(IntoElement, RegisterComponent)]
pub struct ListBulletItem {
    label: SharedString,
    label_color: Option<Color>,
    children: Vec<AnyElement>,
}

impl ListBulletItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            label_color: None,
            children: Vec::new(),
        }
    }

    pub fn label_color(mut self, color: Color) -> Self {
        self.label_color = Some(color);
        self
    }
}

impl ParentElement for ListBulletItem {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl RenderOnce for ListBulletItem {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .w_full()
            .px(DynamicSpacing::Base06.rems(cx))
            .overflow_hidden()
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap(px(8.))
                    .items_start()
                    .child(
                        h_flex().h(px(20.)).justify_center().child(
                            div()
                                .size(px(4.))
                                .flex_none()
                                .rounded_full()
                                .bg(cx.theme().colors().text_placeholder),
                        ),
                    )
                    .map(|this| {
                        if !self.children.is_empty() {
                            this.child(h_flex().gap_0p5().flex_wrap().children(self.children))
                        } else {
                            this.child(
                                div().w_full().min_w_0().child(
                                    Label::new(self.label)
                                        .color(self.label_color.unwrap_or(Color::Muted)),
                                ),
                            )
                        }
                    }),
            )
            .into_any_element()
    }
}

impl Component for ListBulletItem {
    fn scope() -> ComponentScope {
        ComponentScope::DataDisplay
    }

    fn description() -> &'static str {
        "A list item with a dot indicator for unordered lists."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let basic_examples = vec![
            single_example(
                "Simple",
                ListBulletItem::new("First bullet item").into_any_element(),
            ),
            single_example(
                "Multiple Lines",
                v_flex()
                    .w(px(240.))
                    .child(ListBulletItem::new("First item"))
                    .child(ListBulletItem::new("Second item"))
                    .child(ListBulletItem::new("Third item"))
                    .into_any_element(),
            ),
            single_example(
                "Long Text",
                ListBulletItem::new(
                    "A longer bullet item that demonstrates text wrapping behavior",
                )
                .into_any_element(),
            ),
            single_example(
                "With Link",
                ListBulletItem::new("")
                    .child(Label::new("Create a Zed account by"))
                    .child(ButtonLink::new("visiting the website", "https://zed.dev"))
                    .into_any_element(),
            ),
        ];

        v_flex()
            .gap_6()
            .child(example_group(basic_examples).vertical())
            .into_any_element()
    }
}
