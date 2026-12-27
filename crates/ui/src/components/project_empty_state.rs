use crate::{KeyBinding, exact_icon_size, prelude::*};
use gpui::{ClickEvent, FocusHandle};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct ProjectEmptyState {
    label: SharedString,
    focus_handle: FocusHandle,
    open_project_key_binding: KeyBinding,
    on_open_project: Option<ClickHandler>,
    on_clone_repo: Option<ClickHandler>,
}

impl ProjectEmptyState {
    pub fn new(
        label: impl Into<SharedString>,
        focus_handle: FocusHandle,
        open_project_key_binding: KeyBinding,
    ) -> Self {
        Self {
            label: label.into(),
            focus_handle,
            open_project_key_binding,
            on_open_project: None,
            on_clone_repo: None,
        }
    }

    pub fn on_open_project(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_open_project = Some(Box::new(handler));
        self
    }

    pub fn on_clone_repo(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_clone_repo = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for ProjectEmptyState {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let id = format!("empty-state-{}", self.label);
        let label = format!("Choose one of the options below to use the {}", self.label);

        v_flex()
            .id(id)
            .size_full()
            .p(px(16.))
            .items_center()
            .justify_center()
            .track_focus(&self.focus_handle)
            .child(
                v_flex()
                    .max_w(px(212.))
                    .items_center()
                    .gap(px(4.))
                    .child(
                        h_flex().flex_none().pb(px(8.)).child(
                            Icon::new(IconName::Folder)
                                .size(exact_icon_size(px(24.), window.rem_size()))
                                .color(Color::Placeholder),
                        ),
                    )
                    .child(div().w_full().text_center().child(Label::new(label)))
                    .child(
                        v_flex()
                            .w_full()
                            .items_center()
                            .gap(px(8.))
                            .pt(px(12.))
                            .child(
                                Button::new("open_project", "Open Project")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Secondary)
                                    .width(px(192.))
                                    .key_binding(self.open_project_key_binding)
                                    .when_some(self.on_open_project, |button, handler| {
                                        button.on_click(handler)
                                    }),
                            )
                            .child(
                                Button::new("clone_repo", "Clone Repository")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Secondary)
                                    .width(px(192.))
                                    .when_some(self.on_clone_repo, |button, handler| {
                                        button.on_click(handler)
                                    }),
                            ),
                    ),
            )
    }
}
