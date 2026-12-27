//! The examples of [`ContextMenu`]. The pictures of the design are drawn from them.

use gpui::{AnyElement, Context, Entity, Window};

use super::{ContextMenu, ContextMenuEntry, DocumentationAside, DocumentationSide};
use crate::prelude::*;

const EXAMPLE_WIDTH: Pixels = px(240.);
const LONG_LABEL_WIDTH: Pixels = px(200.);
const ASIDE_WIDTH: Pixels = px(220.);

/// A menu that stays the same entity from frame to frame, as in the app.
fn menu(
    name: &'static str,
    window: &mut Window,
    cx: &mut App,
    build: impl FnOnce(ContextMenu, &mut Window, &mut Context<ContextMenu>) -> ContextMenu,
) -> Entity<ContextMenu> {
    window.use_keyed_state(example_id("menu", name), cx, |window, cx| {
        ContextMenu::new(window, cx, |menu, window, cx| {
            build(menu.fixed_width(EXAMPLE_WIDTH.into()), window, cx)
        })
    })
}

/// The mouse goes to the middle of an example, so to the second of the three rows.
fn three_rows(menu: ContextMenu) -> ContextMenu {
    menu.entry("Open", None, |_, _| {})
        .entry("Rename…", None, |_, _| {})
        .entry("Duplicate", None, |_, _| {})
}

fn all_parts(menu: ContextMenu) -> ContextMenu {
    menu.header("button.tsx")
        .item(
            ContextMenuEntry::new("Open")
                .icon(IconName::File)
                .action(Box::new(menu::SelectFirst)),
        )
        .item(
            ContextMenuEntry::new("Close")
                .icon(IconName::Close)
                .action(Box::new(menu::SelectLast)),
        )
        .item(
            ContextMenuEntry::new("Restore")
                .icon(IconName::Undo)
                .action(Box::new(menu::SecondaryConfirm))
                .disabled(true),
        )
        .separator()
        .toggleable_entry("Wrap lines", true, IconPosition::Start, None, |_, _| {})
        .toggleable_entry("Show folds", false, IconPosition::Start, None, |_, _| {})
        .separator()
        .submenu("Copy as", |menu, _, _| menu)
        .label("3 files are selected")
}

fn with_aside(mut menu: ContextMenu) -> ContextMenu {
    let explain = |_: &mut App| {
        div()
            .w(ASIDE_WIDTH)
            .child(Label::new(
                "Keeps the tabs of this project when the window closes.",
            ))
            .into_any_element()
    };
    menu = menu
        .entry("Close window", None, |_, _| {})
        .item(
            ContextMenuEntry::new("Keep tabs")
                .documentation_aside(DocumentationSide::Right, explain),
        )
        .entry("Quit", None, |_, _| {});
    menu.selected_index = Some(1);
    menu.documentation_aside = Some((
        1,
        DocumentationAside::new(DocumentationSide::Right, std::rc::Rc::new(explain)),
    ));
    menu
}

impl Component for ContextMenu {
    fn scope() -> ComponentScope {
        ComponentScope::Overlays
    }

    fn name() -> &'static str {
        "ContextMenu"
    }

    fn description() -> &'static str {
        "A menu that opens from a button or under the mouse."
    }

    fn preview(window: &mut Window, cx: &mut App) -> AnyElement {
        let parts = menu("parts", window, cx, |menu, _, _| all_parts(menu));
        let rest = menu("rest", window, cx, |menu, _, _| three_rows(menu));
        let hovered = menu("hovered", window, cx, |menu, _, _| three_rows(menu));
        let pressed = menu("pressed", window, cx, |menu, _, _| three_rows(menu));
        let selected = menu("selected", window, cx, |menu, _, _| {
            let mut menu = three_rows(menu);
            menu.selected_index = Some(1);
            menu
        });
        let empty = menu("empty", window, cx, |menu, _, _| menu);
        let long = menu("long", window, cx, |menu, _, _| {
            menu.fixed_width(LONG_LABEL_WIDTH.into())
                .entry("Compare with the branch of last week", None, |_, _| {})
                .submenu("Everything about the branch of last week", |menu, _, _| {
                    menu
                })
        });
        let aside = menu("aside", window, cx, |menu, _, _| with_aside(menu));
        let second_text = menu("second-text", window, cx, |menu, _, _| {
            menu.item(
                ContextMenuEntry::new("Opus 5.6")
                    .detail("Max")
                    .handler(|_, _| {}),
            )
            .item(
                ContextMenuEntry::new("Fable 5.2")
                    .detail("High")
                    .handler(|_, _| {}),
            )
            .separator()
            .item(ContextMenuEntry::new("Delete…").danger().handler(|_, _| {}))
        });
        v_flex()
            .child(
                example_group_with_title(
                    "Parts",
                    vec![single_example(
                        "Heading, icons, keys, can't be used, on and off, submenu, note",
                        parts.into_any_element(),
                    )],
                )
                .description("Rows of 28 px, 6 px to the edges, keys at the right."),
            )
            .child(example_group_with_title(
                "States of a row",
                vec![
                    single_example("Rest", rest.into_any_element()),
                    single_example("Mouse over it", hovered.into_any_element())
                        .state(ExampleState::Hovered),
                    single_example("Pressed", pressed.into_any_element())
                        .state(ExampleState::Pressed),
                    single_example("Chosen with the keyboard", selected.into_any_element()),
                ],
            ))
            .child(example_group_with_title(
                "Content",
                vec![
                    single_example("Too long: the end is cut off", long.into_any_element()),
                    single_example("Nothing to choose", empty.into_any_element()),
                ],
            ))
            .child(example_group_with_title(
                "Explanation beside a row",
                vec![single_example(
                    "Shows while the row is chosen",
                    aside.into_any_element(),
                )],
            ))
            .child(example_group_with_title(
                "A second text and a danger act",
                vec![single_example(
                    "Detail behind a label",
                    second_text.into_any_element(),
                )],
            ))
            .into_any_element()
    }
}
