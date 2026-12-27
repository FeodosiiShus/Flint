use crate::component_prelude::*;
use crate::prelude::*;
use crate::{
    Checkbox, DIALOG_METRICS, DialogWidth, ListBulletItem, ModalFooter, ModalHeader, ToggleState,
};
use gpui::Action;
use gpui::FocusHandle;
use gpui::IntoElement;
use gpui::Stateful;
use smallvec::{SmallVec, smallvec};

type ActionHandler = Box<dyn FnOnce(Stateful<Div>) -> Stateful<Div>>;

#[derive(IntoElement, RegisterComponent)]
pub struct AlertModal {
    id: ElementId,
    header: Option<AnyElement>,
    children: SmallVec<[AnyElement; 2]>,
    footer: Option<AnyElement>,
    icon: Option<Icon>,
    title: Option<SharedString>,
    primary_action: Option<SharedString>,
    dismiss_label: Option<SharedString>,
    width: DialogWidth,
    key_context: Option<String>,
    action_handlers: Vec<ActionHandler>,
    focus_handle: Option<FocusHandle>,
}

impl AlertModal {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            header: None,
            children: smallvec![],
            footer: None,
            icon: None,
            title: None,
            primary_action: None,
            dismiss_label: None,
            width: DialogWidth::Small,
            key_context: None,
            action_handlers: Vec::new(),
            focus_handle: None,
        }
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Shown beside the title. A [`Self::header`] of its own replaces both.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn header(mut self, header: impl IntoElement) -> Self {
        self.header = Some(header.into_any_element());
        self
    }

    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }

    pub fn primary_action(mut self, primary_action: impl Into<SharedString>) -> Self {
        self.primary_action = Some(primary_action.into());
        self
    }

    pub fn dismiss_label(mut self, dismiss_label: impl Into<SharedString>) -> Self {
        self.dismiss_label = Some(dismiss_label.into());
        self
    }

    pub fn width(mut self, width: DialogWidth) -> Self {
        self.width = width;
        self
    }

    pub fn key_context(mut self, key_context: impl Into<String>) -> Self {
        self.key_context = Some(key_context.into());
        self
    }

    pub fn on_action<A: Action>(
        mut self,
        listener: impl Fn(&A, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.action_handlers
            .push(Box::new(move |div| div.on_action(listener)));
        self
    }

    pub fn track_focus(mut self, focus_handle: &gpui::FocusHandle) -> Self {
        self.focus_handle = Some(focus_handle.clone());
        self
    }
}

impl RenderOnce for AlertModal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let has_body = !self.children.is_empty();
        let has_default_footer = self.primary_action.is_some() || self.dismiss_label.is_some();

        let mut modal = v_flex()
            .when_some(self.key_context, |this, key_context| {
                this.key_context(key_context.as_str())
            })
            .when_some(self.focus_handle, |this, focus_handle| {
                this.track_focus(&focus_handle)
            })
            .id(self.id)
            .dialog_surface(self.width, window, cx);

        for handler in self.action_handlers {
            modal = handler(modal);
        }

        if let Some(header) = self.header {
            modal = modal.child(header);
        } else if let Some(title) = self.title {
            let mut header = ModalHeader::new().headline(title).body_below(has_body);
            if let Some(icon) = self.icon {
                header = header.icon(icon);
            }
            modal = modal.child(header);
        }

        if has_body {
            modal = modal.child(
                v_flex()
                    .px(DIALOG_METRICS.padding_x)
                    .text_ui(cx)
                    .text_color(Color::Muted.color(cx))
                    .gap(px(12.))
                    .children(self.children),
            );
        }

        if let Some(footer) = self.footer {
            modal = modal.child(footer);
        } else if has_default_footer {
            let primary_action = self
                .primary_action
                .unwrap_or_else(|| SharedString::new_static("OK"));
            let dismiss_label = self
                .dismiss_label
                .unwrap_or_else(|| SharedString::new_static("Cancel"));

            modal = modal.child(
                ModalFooter::new()
                    .button_gap(px(8.))
                    .end_button(
                        Button::new(dismiss_label.clone(), dismiss_label)
                            .style(ButtonStyle::Secondary)
                            .size(ButtonSize::Medium),
                    )
                    .end_button(
                        Button::new(primary_action.clone(), primary_action)
                            .style(ButtonStyle::Primary)
                            .size(ButtonSize::Medium),
                    ),
            );
        }

        modal
    }
}

impl ParentElement for AlertModal {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl Component for AlertModal {
    fn scope() -> ComponentScope {
        ComponentScope::Notification
    }

    fn status() -> ComponentStatus {
        ComponentStatus::WorkInProgress
    }

    fn description() -> &'static str {
        "A question with two or three answers."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let text = AlertModal::new("text")
            .title("Do you want to leave the current call?")
            .child("The window closes, and the others can't see your projects any more.")
            .primary_action("Leave call")
            .dismiss_label("Stay");
        let icon = AlertModal::new("icon")
            .icon(Icon::new(IconName::Warning).color(Color::Warning))
            .title("Unknown folder")
            .child("Projects you don't know can run commands when they open.")
            .child(ListBulletItem::new("Settings of the project"))
            .child(ListBulletItem::new("Language servers"))
            .primary_action("Trust")
            .dismiss_label("Open without them");
        let button = |label: &'static str, style| {
            Button::new(label, label)
                .style(style)
                .size(ButtonSize::Medium)
        };
        let three_answers = AlertModal::new("three-answers")
            .icon(Icon::new(IconName::Warning).color(Color::Warning))
            .title("Save the changes to button.tsx?")
            .child("They are lost if you don't save them.")
            .footer(
                ModalFooter::new()
                    .button_gap(px(8.))
                    .start_slot(button("Don't save", ButtonStyle::Danger))
                    .end_button(button("Cancel", ButtonStyle::Secondary))
                    .end_button(button("Save", ButtonStyle::Primary)),
            );
        let checkbox = AlertModal::new("checkbox").title("Close 12 tabs?").footer(
            ModalFooter::new()
                .button_gap(px(8.))
                .start_slot(Checkbox::new("ask", ToggleState::Unselected).label("Don't ask again"))
                .end_button(button("Cancel", ButtonStyle::Secondary))
                .end_button(button("Close tabs", ButtonStyle::Primary)),
        );
        let long_labels = AlertModal::new("long-labels")
            .icon(Icon::new(IconName::Warning).color(Color::Warning))
            .title("Unrecognized project")
            .child("Projects you don't know can run commands when they open.")
            .footer(
                ModalFooter::new()
                    .button_gap(px(8.))
                    .start_slot(
                        Checkbox::new("trust-parent", ToggleState::Unselected)
                            .label("Trust all projects in the parent folder"),
                    )
                    .end_button(button("Stay in Restricted Mode", ButtonStyle::Secondary))
                    .end_button(button("Trust and Continue", ButtonStyle::Primary)),
            );
        v_flex()
            .child(
                example_group_with_title(
                    "Two answers",
                    vec![
                        single_example("Title and text", text.into_any_element()),
                        single_example("Icon and a list", icon.into_any_element()),
                    ],
                )
                .description("480 px wide, the icon beside the title."),
            )
            .child(example_group_with_title(
                "Three answers",
                vec![single_example(
                    "The one that loses something stands apart",
                    three_answers.into_any_element(),
                )],
            ))
            .child(example_group_with_title(
                "With a choice",
                vec![
                    single_example("Only a title", checkbox.into_any_element()),
                    single_example(
                        "Too long for one line: the buttons get their own",
                        long_labels.into_any_element(),
                    ),
                ],
            ))
            .into_any_element()
    }
}
