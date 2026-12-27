//! The examples of [`Modal`]. The pictures of the design are drawn from them.

use gpui::{AnyElement, App, Window};

use super::{Modal, ModalFooter, ModalHeader, Section};
use crate::{Checkbox, DialogWidth, ToggleState, prelude::*};

fn on_surface(modal: Modal, window: &Window, cx: &App) -> AnyElement {
    div()
        .dialog_surface(DialogWidth::Small, window, cx)
        .child(modal)
        .into_any_element()
}

fn button(label: &'static str, style: ButtonStyle) -> Button {
    Button::new(label, label)
        .style(style)
        .size(ButtonSize::Medium)
}

fn buttons(main: &'static str, style: ButtonStyle) -> ModalFooter {
    ModalFooter::new()
        .end_button(button("Cancel", ButtonStyle::Secondary))
        .end_button(button(main, style))
}

impl Component for Modal {
    fn scope() -> ComponentScope {
        ComponentScope::Overlays
    }

    fn name() -> &'static str {
        "Modal"
    }

    fn description() -> &'static str {
        "The parts of a dialog: its title, its content and its buttons."
    }

    fn preview(window: &mut Window, cx: &mut App) -> AnyElement {
        let simple = Modal::new("simple", None)
            .header(ModalHeader::new().headline("Rename branch"))
            .section(Section::new().child(Label::new("The branch keeps its 3 commits.")))
            .footer(buttons("Rename", ButtonStyle::Primary));
        let full = Modal::new("full", None)
            .header(
                ModalHeader::new()
                    .icon(Icon::new(IconName::GitBranch).color(Color::Muted))
                    .headline("Push feature/css-modules")
                    .description("To origin")
                    .show_dismiss_button(true),
            )
            .section(Section::new().child(Label::new("2 commits will be pushed.")))
            .footer(
                buttons("Push", ButtonStyle::Primary)
                    .start_slot(Checkbox::new("tags", ToggleState::Selected).label("Push tags")),
            );
        let second_step = Modal::new("second-step", None)
            .header(
                ModalHeader::new()
                    .headline(
                        "A title that is much too long for one line of this dialog ends with an ellipsis",
                    )
                    .show_back_button(true)
                    .show_dismiss_button(true),
            )
            .section(
                Section::new()
                    .header("Remote".into())
                    .child(Label::new("origin")),
            )
            .section(
                Section::new()
                    .meta("Where the new branch starts")
                    .child(Label::new("main")),
            )
            .footer(buttons("Create", ButtonStyle::Primary));
        let danger = Modal::new("danger", None)
            .header(ModalHeader::new().headline("Discard changes"))
            .section(Section::new().child(Label::new("4 files go back to the last commit.")))
            .footer(buttons("Discard", ButtonStyle::Danger));
        v_flex()
            .child(
                example_group_with_title(
                    "Parts",
                    vec![
                        single_example("Title, text, buttons", on_surface(simple, window, cx)),
                        single_example(
                            "Icon, description, close, a choice at the left",
                            on_surface(full, window, cx),
                        ),
                        single_example(
                            "Back, long title, sections",
                            on_surface(second_step, window, cx),
                        ),
                    ],
                )
                .description("Title 13 px semibold, 12 px inside, the main button last."),
            )
            .child(example_group_with_title(
                "Deletes something",
                vec![single_example(
                    "The main button is red",
                    on_surface(danger, window, cx),
                )],
            ))
            .into_any_element()
    }
}
