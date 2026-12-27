use crate::prelude::*;
use crate::{POPOVER_CONTENT_PADDING, POPOVER_VERTICAL_PADDING, v_flex};
use gpui::{AnyElement, App, Element, IntoElement, ParentElement, RenderOnce, Styled, Window, div};
use smallvec::SmallVec;

/// A popover is used to display a menu or show some options.
///
/// Clicking the element that launches the popover should not change the current view,
/// and the popover should be statically positioned relative to that element (not the
/// user's mouse.)
///
/// Example: A "new" menu with options like "new file", "new folder", etc,
/// Linear's "Display" menu, a profile menu that appears when you click your avatar.
///
/// Related elements:
///
/// [`ContextMenu`](crate::ContextMenu):
///
/// Used to display a popover menu that only contains a list of items. Context menus are always
/// launched by secondary clicking on an element. The menu is positioned relative to the user's cursor.
///
/// Example: Right clicking a file in the file tree to get a list of actions, right clicking
/// a tab to in the tab bar to get a list of actions.
///
/// `Dropdown`:
///
/// Used to display a list of options when the user clicks an element. The menu is
/// positioned relative the element that was clicked, and clicking an item in the
/// dropdown should change the value of the element that was clicked.
///
/// Example: A theme select control. Displays "One Dark", clicking it opens a list of themes.
/// When one is selected, the theme select control displays the selected theme.
#[derive(IntoElement, RegisterComponent)]
pub struct Popover {
    children: SmallVec<[AnyElement; 2]>,
    holds_list: bool,
    aside: Option<AnyElement>,
}

impl RenderOnce for Popover {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let holds_list = self.holds_list;
        let surface = |cx: &App| {
            v_flex()
                .popup_surface(cx)
                .when(!holds_list, |this| this.p(POPOVER_CONTENT_PADDING))
        };
        div()
            .flex()
            .gap_1()
            .child(
                surface(cx)
                    .when(holds_list, |this| this.py(POPOVER_VERTICAL_PADDING))
                    .child(div().children(self.children)),
            )
            .when_some(self.aside, |this, aside| {
                this.child(
                    surface(cx)
                        .when(holds_list, |this| this.px_1())
                        .child(aside),
                )
            })
    }
}

impl Default for Popover {
    fn default() -> Self {
        Self::new()
    }
}

impl Popover {
    pub fn new() -> Self {
        Self {
            children: SmallVec::new(),
            holds_list: false,
            aside: None,
        }
    }

    /// For a list whose rows are as wide as the popover. It has room only above and below it,
    /// [`POPOVER_Y_PADDING`](crate::POPOVER_Y_PADDING) in all.
    pub fn for_list() -> Self {
        Self {
            holds_list: true,
            ..Self::new()
        }
    }

    pub fn aside(mut self, aside: impl IntoElement) -> Self
    where
        Self: Sized,
    {
        self.aside = Some(aside.into_element().into_any());
        self
    }
}

impl ParentElement for Popover {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl Component for Popover {
    fn scope() -> ComponentScope {
        ComponentScope::Overlays
    }

    fn name() -> &'static str {
        "Popover"
    }

    fn description() -> &'static str {
        "Free content beside the control that opened it."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let content = || {
            v_flex()
                .items_start()
                .gap_2()
                .child(Label::new("Indexing"))
                .child(Label::new("1,204 of 3,310 files are ready.").color(Color::Muted))
                .child(
                    Button::new("pause", "Pause")
                        .style(ButtonStyle::Secondary)
                        .size(ButtonSize::Medium),
                )
        };
        let row = |name: &'static str| div().px_2().child(Label::new(name));
        v_flex()
            .child(
                example_group_with_title(
                    "Content",
                    vec![
                        single_example(
                            "Beside a control",
                            Popover::new().child(content()).into_any_element(),
                        ),
                        single_example(
                            "With an explanation",
                            Popover::new()
                                .child(content())
                                .aside(Label::new("Search finds more when it is done."))
                                .into_any_element(),
                        ),
                    ],
                )
                .description("12 px inside."),
            )
            .child(example_group_with_title(
                "List",
                vec![single_example(
                    "Rows reach its edges",
                    Popover::for_list()
                        .child(row("button.tsx"))
                        .child(row("button.module.css"))
                        .into_any_element(),
                )],
            ))
            .into_any_element()
    }
}
