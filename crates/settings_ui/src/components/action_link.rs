use gpui::{AnyView, ClickEvent, ElementId, Role};
use ui::{ButtonLike, prelude::*};

use crate::components::LINK_ICON_GAP;

#[derive(IntoElement)]
pub struct SettingsActionLink {
    id: ElementId,
    label: SharedString,
    end_icon: Option<IconName>,
    tab_index: Option<isize>,
    aria_label: Option<SharedString>,
    tooltip: Option<Box<dyn Fn(&mut Window, &mut App) -> AnyView>>,
    on_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
}

impl SettingsActionLink {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            end_icon: None,
            tab_index: None,
            aria_label: None,
            tooltip: None,
            on_click: None,
        }
    }

    pub fn end_icon(mut self, icon: IconName) -> Self {
        self.end_icon = Some(icon);
        self
    }

    pub fn tab_index(mut self, tab_index: isize) -> Self {
        self.tab_index = Some(tab_index);
        self
    }

    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    pub fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.tooltip = Some(Box::new(tooltip));
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for SettingsActionLink {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut link = h_flex().flex_none().min_w_0().gap(LINK_ICON_GAP).child(
            Label::new(self.label.clone())
                .color(Color::Accent)
                .single_line()
                .truncate(),
        );
        if let Some(icon) = self.end_icon {
            link = link.child(Icon::new(icon).size(IconSize::Medium).color(Color::Accent));
        }

        let mut button = ButtonLike::new(self.id)
            .aria_role(Role::Link)
            .aria_label(self.aria_label.unwrap_or(self.label))
            .style(ButtonStyle::Transparent)
            .size(ButtonSize::None)
            .horizontal_padding(px(6.), px(6.))
            .height(px(32.).into())
            .child(link);
        if let Some(tab_index) = self.tab_index {
            button = button.tab_index(tab_index);
        }
        if let Some(on_click) = self.on_click {
            button = button.on_click(move |event, window, cx| on_click(event, window, cx));
        }
        if let Some(tooltip) = self.tooltip {
            button = button.tooltip(move |window, cx| tooltip(window, cx));
        }
        div()
            .mx(px(-6.))
            .my(px(-6.))
            .child(button)
            .into_any_element()
    }
}
