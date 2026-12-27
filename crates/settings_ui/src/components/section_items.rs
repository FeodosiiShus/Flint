use gpui::{FontWeight, IntoElement, ParentElement, Role, Styled};
use ui::{prelude::*, strong_text};

const SECTION_HEADER_HEIGHT: Pixels = px(28.);
const SECTION_HEADER_TOP_GAP: Pixels = px(24.);

#[derive(IntoElement)]
pub struct SettingsSectionHeader {
    label: SharedString,
    first: bool,
}

impl SettingsSectionHeader {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            first: false,
        }
    }

    pub fn first(mut self, first: bool) -> Self {
        self.first = first;
        self
    }
}

impl RenderOnce for SettingsSectionHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        v_flex()
            .w_full()
            .min_w_0()
            .when(!self.first, |this| this.pt(SECTION_HEADER_TOP_GAP))
            .child(
                h_flex()
                    .id(self.label.clone())
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(self.label.clone())
                    .w_full()
                    .min_w_0()
                    .h(SECTION_HEADER_HEIGHT)
                    .child(
                        Label::new(self.label)
                            .size(LabelSize::Large)
                            .weight(FontWeight::SEMIBOLD)
                            .color(Color::Custom(strong_text(cx)))
                            .single_line()
                            .truncate(),
                    ),
            )
    }
}
