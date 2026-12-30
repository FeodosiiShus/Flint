use std::sync::Arc;

use component::{
    Component, ComponentExample, ComponentScope, ExampleState, example_group_with_title,
    single_example,
};
use gpui::{
    AnyElement, AnyView, ClickEvent, FocusHandle, MouseButton, MouseDownEvent, Pixels, Role,
    Stateful, px,
};
use smallvec::SmallVec;

use crate::{
    DENSE_ROW_HEIGHT, Disclosure, LIST_ROW_HEIGHT, PRESSED_FILL_OPACITY, PopupRowMetrics,
    PopupRowStyle, SELECTED_ROW_RADIUS, TREE_INDENT, keyboard_focus_ring, light_fill, prelude::*,
    row_content, window_fills,
};

const CHEVRON_WIDTH: Pixels = px(16.);
const TOOLBAR_BUTTON_SIDE: Pixels = px(22.);
const EXAMPLE_WIDTH: Pixels = px(200.);
const LIST_ITEM_SIDE_PADDING: Pixels = px(8.);
const LIST_ITEM_GAP: Pixels = px(8.);
const SPARSE_ROW_HEIGHT: Pixels = px(44.);
pub const TALL_ROW_HEIGHT: Pixels = px(64.);

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy, Default)]
pub enum ListItemSpacing {
    /// 28 px.
    #[default]
    Dense,
    /// 24 px, for sidebars and for lists beside the text being written, such as completions.
    ExtraDense,
    /// 44 px, for content of two lines.
    Sparse,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum DockSide {
    Left,
    Right,
}

#[derive(Default)]
enum EndSlotVisibility {
    #[default]
    Always,
    OnHover,
    SwapOnHover(AnyElement),
}

#[derive(IntoElement, RegisterComponent)]
pub struct ListItem {
    id: ElementId,
    group_name: Option<SharedString>,
    disabled: bool,
    selected: bool,
    spacing: ListItemSpacing,
    indent_level: usize,
    indent_step_size: Pixels,
    /// A slot for content that appears before the children, like an icon or avatar.
    start_slot: Option<AnyElement>,
    /// A slot for content that appears after the children, usually on the other side of the header.
    /// This might be a button, a disclosure arrow, a face pile, etc.
    end_slot: Option<AnyElement>,
    end_slot_visibility: EndSlotVisibility,
    toggle: Option<bool>,
    leaf: bool,
    inset: bool,
    popup_row_style: PopupRowStyle,
    on_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
    on_hover: Option<Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>>,
    on_toggle: Option<Arc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
    tooltip: Option<Box<dyn Fn(&mut Window, &mut App) -> AnyView + 'static>>,
    on_secondary_mouse_down: Option<Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>>,
    children: SmallVec<[AnyElement; 2]>,
    selectable: bool,
    outlined: bool,
    rounded: bool,
    overflow_x: bool,
    focused: bool,
    tab_index: Option<isize>,
    focus_handle: Option<FocusHandle>,
    height: Option<DefiniteLength>,
    horizontal_padding: Option<(Pixels, Pixels)>,
    corner_radius: Option<Pixels>,
    content_gap: Option<Pixels>,
    aria_role: Option<Role>,
    aria_label: Option<SharedString>,
    aria_keyshortcuts: Option<SharedString>,
    aria_checked: Option<bool>,
    aria_level: Option<usize>,
    aria_expanded: Option<bool>,
    aria_active_descendant: bool,
}

impl ListItem {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            group_name: None,
            disabled: false,
            selected: false,
            spacing: ListItemSpacing::Dense,
            indent_level: 0,
            indent_step_size: TREE_INDENT,
            start_slot: None,
            end_slot: None,
            end_slot_visibility: EndSlotVisibility::default(),
            toggle: None,
            leaf: false,
            inset: false,
            popup_row_style: PopupRowStyle::default(),
            on_click: None,
            on_secondary_mouse_down: None,
            on_toggle: None,
            on_hover: None,
            tooltip: None,
            children: SmallVec::new(),
            selectable: true,
            outlined: false,
            rounded: false,
            overflow_x: false,
            focused: false,
            tab_index: None,
            focus_handle: None,
            height: None,
            horizontal_padding: None,
            corner_radius: None,
            content_gap: None,
            aria_role: None,
            aria_label: None,
            aria_keyshortcuts: None,
            aria_checked: None,
            aria_level: None,
            aria_expanded: None,
            aria_active_descendant: false,
        }
    }

    /// A row of 24 px for lists beside the text being written, such as completions.
    pub fn dense(id: impl Into<ElementId>) -> Self {
        Self::new(id)
            .inset(true)
            .spacing(ListItemSpacing::ExtraDense)
    }

    /// Sets the accessible role reported to assistive technology (e.g.
    /// [`Role::MenuItem`] when this item is part of a menu). When unset, the
    /// item is not reported as a distinct node, matching list defaults.
    pub fn aria_role(mut self, role: Role) -> Self {
        self.aria_role = Some(role);
        self
    }

    /// Sets the label announced by assistive technology. List items render
    /// arbitrary children, so this should be set when a meaningful textual
    /// label exists.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// Sets the keyboard shortcut announced by assistive technology for this
    /// item, e.g. a menu item's accelerator. Requires [`Self::aria_role`] to be
    /// set. Use a human-friendly display string (the accelerator shown to
    /// sighted users), e.g. `"Ctrl-S"`.
    pub fn aria_keyshortcuts(mut self, keyshortcuts: impl Into<SharedString>) -> Self {
        self.aria_keyshortcuts = Some(keyshortcuts.into());
        self
    }

    /// Sets the checked state reported to assistive technology, independent of
    /// the visual disclosure [`Self::toggle`]. Use this for checkable items
    /// such as a [`Role::MenuItemCheckBox`] entry so screen readers announce
    /// "checked"/"not checked" accurately.
    pub fn aria_checked(mut self, checked: bool) -> Self {
        self.aria_checked = Some(checked);
        self
    }

    pub fn aria_level(mut self, level: usize) -> Self {
        self.aria_level = Some(level);
        self
    }

    pub fn aria_expanded(mut self, expanded: bool) -> Self {
        self.aria_expanded = Some(expanded);
        self
    }

    /// Reports this item as the accessibility focus, overriding the element
    /// that holds real keyboard focus. Requires [`Self::aria_role`] to be set.
    ///
    /// Use this on the selected item of a composite widget (e.g. a menu) that
    /// keeps keyboard focus on its container. It is honored only while the
    /// container actually holds focus, so it is safe to set unconditionally on
    /// the selected item. See [`StatefulInteractiveElement::aria_active_descendant`].
    pub fn aria_active_descendant(mut self) -> Self {
        self.aria_active_descendant = true;
        self
    }

    pub fn group_name(mut self, group_name: impl Into<SharedString>) -> Self {
        self.group_name = Some(group_name.into());
        self
    }

    pub fn spacing(mut self, spacing: ListItemSpacing) -> Self {
        self.spacing = spacing;
        self
    }

    pub fn selectable(mut self, has_hover: bool) -> Self {
        self.selectable = has_hover;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    pub fn on_hover(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Box::new(handler));
        self
    }

    pub fn on_secondary_mouse_down(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_secondary_mouse_down = Some(Box::new(handler));
        self
    }

    pub fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.tooltip = Some(Box::new(tooltip));
        self
    }

    pub fn inset(mut self, inset: bool) -> Self {
        self.inset = inset;
        self
    }

    pub fn popup_row_style(mut self, popup_row_style: PopupRowStyle) -> Self {
        self.popup_row_style = popup_row_style;
        self
    }

    pub fn indent_level(mut self, indent_level: usize) -> Self {
        self.indent_level = indent_level;
        self
    }

    pub fn indent_step_size(mut self, indent_step_size: Pixels) -> Self {
        self.indent_step_size = indent_step_size;
        self
    }

    pub fn toggle(mut self, toggle: impl Into<Option<bool>>) -> Self {
        self.toggle = toggle.into();
        self
    }

    /// Marks a row of a tree that can't be opened, such as a file. It keeps the room of the
    /// chevron, so that it lines up with the rows that have one.
    pub fn leaf(mut self) -> Self {
        self.leaf = true;
        self
    }

    /// Lets the keyboard reach the row, in this place of the order. Give the row an
    /// [`Self::aria_role`] and an [`Self::aria_label`] too. The rows of a list that keeps the
    /// focus itself need no index.
    pub fn tab_index(mut self, tab_index: impl Into<isize>) -> Self {
        self.tab_index = Some(tab_index.into());
        self
    }

    /// Ties the focus of the row to this handle, so that code can move the focus to it.
    pub fn track_focus(mut self, focus_handle: &FocusHandle) -> Self {
        self.focus_handle = Some(focus_handle.clone());
        self
    }

    pub fn on_toggle(
        mut self,
        on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle = Some(Arc::new(on_toggle));
        self
    }

    pub fn start_slot<E: IntoElement>(mut self, start_slot: impl Into<Option<E>>) -> Self {
        self.start_slot = start_slot.into().map(IntoElement::into_any_element);
        self
    }

    pub fn end_slot<E: IntoElement>(mut self, end_slot: impl Into<Option<E>>) -> Self {
        self.end_slot = end_slot.into().map(IntoElement::into_any_element);
        self
    }

    pub fn end_slot_on_hover<E: IntoElement>(mut self, end_slot_on_hover: E) -> Self {
        self.end_slot_visibility =
            EndSlotVisibility::SwapOnHover(end_slot_on_hover.into_any_element());
        self
    }

    pub fn show_end_slot_on_hover(mut self) -> Self {
        self.end_slot_visibility = EndSlotVisibility::OnHover;
        self
    }

    pub fn outlined(mut self) -> Self {
        self.outlined = true;
        self
    }

    pub fn rounded(mut self) -> Self {
        self.rounded = true;
        self
    }

    pub fn overflow_x(mut self) -> Self {
        self.overflow_x = true;
        self
    }

    /// Shows the ring of the keyboard on a row whose list has the focus, not the row itself.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    pub fn height(mut self, height: impl Into<DefiniteLength>) -> Self {
        self.height = Some(height.into());
        self
    }

    pub fn horizontal_padding(mut self, left: Pixels, right: Pixels) -> Self {
        self.horizontal_padding = Some((left, right));
        self
    }

    pub fn corner_radius(mut self, radius: Pixels) -> Self {
        self.corner_radius = Some(radius);
        self
    }

    pub fn gap(mut self, gap: Pixels) -> Self {
        self.content_gap = Some(gap);
        self
    }
}

impl Disableable for ListItem {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Toggleable for ListItem {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl ParentElement for ListItem {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl ListItem {
    fn is_interactive(&self) -> bool {
        self.selectable && !self.disabled
    }

    fn is_menu_row(&self) -> bool {
        self.inset && self.popup_row_style == PopupRowStyle::Menu
    }

    /// The height of a row whose caller gives none. Content of two lines makes it higher.
    fn min_height(&self) -> Option<Pixels> {
        if self.height.is_some() {
            None
        } else if self.is_menu_row() {
            Some(PopupRowMetrics::for_style(PopupRowStyle::Menu).pill_height)
        } else {
            Some(match self.spacing {
                ListItemSpacing::Dense => LIST_ROW_HEIGHT,
                ListItemSpacing::Sparse => SPARSE_ROW_HEIGHT,
                ListItemSpacing::ExtraDense => DENSE_ROW_HEIGHT,
            })
        }
    }

    fn with_accessibility(&self, row: Stateful<Div>) -> Stateful<Div> {
        let row = row
            .when_some(self.aria_level, |this, level| this.aria_level(level))
            .when_some(self.aria_expanded, |this, expanded| {
                this.aria_expanded(expanded)
            });
        let Some(role) = self.aria_role else {
            return row;
        };
        row.role(role)
            .when(self.aria_active_descendant, |this| {
                this.aria_active_descendant()
            })
            .aria_selected(self.selected)
            .when_some(self.aria_checked.or(self.toggle), |this, toggled| {
                this.aria_toggled(if toggled {
                    gpui::Toggled::True
                } else {
                    gpui::Toggled::False
                })
            })
    }

    fn with_padding(&self, row: Stateful<Div>) -> Stateful<Div> {
        let indent = self.indent_level as f32 * self.indent_step_size;
        let popup_row = PopupRowMetrics::for_style(self.popup_row_style);
        match self.horizontal_padding {
            _ if self.inset => row
                .pl(popup_row.content_padding_x + indent)
                .pr(popup_row.content_padding_x),
            Some((left, right)) => row.ml(indent).pl(left).pr(right),
            None => row.ml(indent).px(LIST_ITEM_SIDE_PADDING),
        }
        .when_some(self.min_height(), |this, height| this.min_h(height))
        .when(self.inset && self.height.is_some(), |this| this.h_full())
        .when(
            self.spacing == ListItemSpacing::ExtraDense && self.is_menu_row(),
            |this| this.py_neg_px(),
        )
    }

    fn with_fills(&self, row: Stateful<Div>, cx: &App) -> Stateful<Div> {
        if !self.is_interactive() {
            return row;
        }
        let fills = window_fills(cx);
        let pressed = light_fill(PRESSED_FILL_OPACITY, cx);
        row.map(|this| match self.selected {
            true => this.bg(fills.open),
            false => this.hover(|style| style.bg(fills.hover)),
        })
        .active(|style| style.bg(pressed))
    }

    fn with_focus(&self, row: Stateful<Div>, cx: &App) -> Stateful<Div> {
        let ring = || keyboard_focus_ring(cx.theme().colors().border_focused);
        row.when_some(self.tab_index, |this, tab_index| {
            // A row that gets disabled while it has the focus keeps it.
            this.tab_index(tab_index).tab_stop(!self.disabled)
        })
        .when_some(self.focus_handle.as_ref(), |this, focus_handle| {
            this.track_focus(focus_handle)
        })
        .when(!self.disabled, |this| {
            this.when(
                self.tab_index.is_some() || self.focus_handle.is_some(),
                |this| this.focus_visible(|style| style.shadow(vec![ring()])),
            )
            .when(self.focused, |this| this.shadow(vec![ring()]))
        })
    }
}

fn render_chevron(
    toggle: Option<bool>,
    leaf: bool,
    on_toggle: Option<Arc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
) -> Option<Div> {
    (toggle.is_some() || leaf).then(|| {
        div()
            .flex_none()
            .w(CHEVRON_WIDTH)
            .children(toggle.map(|is_open| {
                // The button is wider than its icon, which is what lines up with other rows.
                div()
                    .flex()
                    .w(TOOLBAR_BUTTON_SIDE)
                    .ml((CHEVRON_WIDTH - TOOLBAR_BUTTON_SIDE) / 2.)
                    .child(Disclosure::new("toggle", is_open).on_toggle_expanded(on_toggle))
            }))
    })
}

fn render_end_slot(end_slot: Option<AnyElement>, visibility: EndSlotVisibility) -> Option<Div> {
    match visibility {
        EndSlotVisibility::Always => {
            end_slot.map(|end_slot| h_flex().flex_shrink_1().overflow_hidden().child(end_slot))
        }
        EndSlotVisibility::OnHover => end_slot.map(|end_slot| {
            h_flex()
                .flex_shrink_1()
                .overflow_hidden()
                .visible_on_hover("list_item")
                .child(end_slot)
        }),
        EndSlotVisibility::SwapOnHover(hover_slot) => Some(
            h_flex()
                .relative()
                .flex_shrink_1()
                .child(h_flex().visible_on_hover("list_item").child(hover_slot))
                .when_some(end_slot, |this, end_slot| {
                    this.child(
                        h_flex()
                            .absolute()
                            .inset_0()
                            .justify_end()
                            .overflow_hidden()
                            .group_hover("list_item", |this| this.invisible())
                            .child(end_slot),
                    )
                }),
        ),
    }
}

impl RenderOnce for ListItem {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let popup_row = PopupRowMetrics::for_style(self.popup_row_style);
        let radius = self.corner_radius.or(if self.inset {
            Some(popup_row.pill_radius)
        } else {
            (self.outlined || self.rounded).then_some(SELECTED_ROW_RADIUS)
        });
        let gap = self.content_gap.unwrap_or(LIST_ITEM_GAP);

        // The accessible role and label live beside the click handler and the focus, so
        // assistive technology reports one actionable node rather than an inert container.
        let row = h_flex()
            .id("inner_list_item")
            .group("list_item")
            .w_full()
            .relative()
            .gap(gap);
        let row = self.with_accessibility(row);
        let row = self.with_padding(row);
        let row = self.with_focus(row, cx);
        let row = if self.inset {
            self.with_fills(row, cx)
        } else {
            row
        };

        let container = h_flex()
            .id(self.id.clone())
            .when_some(self.group_name.take(), |this, group| this.group(group))
            .w_full()
            .when_some(self.height, |this, height| this.h(height))
            .relative()
            .when_some(self.on_hover.take(), |this, on_hover| {
                this.on_hover(on_hover)
            });
        let container = if self.inset {
            container
                .px(popup_row.pill_inset_x)
                .py(popup_row.pill_inset_y)
        } else {
            self.with_fills(container, cx)
                .when_some(radius, |this, radius| this.rounded(radius))
        };

        container.child(
            row.when_some(radius, |this, radius| this.rounded(radius))
                .when(self.outlined, |this| {
                    this.border_1()
                        .border_color(cx.theme().colors().border)
                        .overflow_hidden()
                })
                .when_some(self.aria_label, |this, label| this.aria_label(label))
                .when_some(self.aria_keyshortcuts, |this, keyshortcuts| {
                    this.aria_keyshortcuts(keyshortcuts)
                })
                .when(self.disabled, |this| {
                    this.text_color(cx.theme().colors().text_disabled)
                })
                .when_some(
                    self.on_click.filter(|_| !self.disabled),
                    |this, on_click| this.cursor_pointer().on_click(on_click),
                )
                .when_some(self.on_secondary_mouse_down, |this, on_mouse_down| {
                    this.on_mouse_down(MouseButton::Right, on_mouse_down)
                })
                .when_some(self.tooltip, |this, tooltip| this.tooltip(tooltip))
                .children(render_chevron(self.toggle, self.leaf, self.on_toggle))
                .child(
                    h_flex()
                        .flex_grow_1()
                        .flex_shrink_0()
                        .flex_basis(relative(0.25))
                        .gap(gap)
                        .when(!self.overflow_x, |this| this.overflow_hidden())
                        .children(self.start_slot)
                        .children(
                            self.children
                                .into_iter()
                                .map(|child| row_content(self.selected, child)),
                        ),
                )
                .when(self.end_slot.is_some(), |this| this.justify_between())
                .children(render_end_slot(
                    self.end_slot.map(|slot| row_content(self.selected, slot)),
                    self.end_slot_visibility,
                )),
        )
    }
}

impl Component for ListItem {
    fn scope() -> ComponentScope {
        ComponentScope::DataDisplay
    }

    fn description() -> &'static str {
        "A row of a list or a tree. 28 px high, in a sidebar 24 px."
    }

    fn preview(_: &mut Window, _: &mut App) -> AnyElement {
        let example = |name: &'static str, row: ListItem| {
            single_example(name, row.into_any_element()).width(EXAMPLE_WIDTH)
        };
        v_flex()
            .children([
                example_group_with_title("Row", row_examples(example)),
                example_group_with_title("At the end", end_slot_examples(example)),
                example_group_with_title(
                    "Tree, in a sidebar",
                    vec![
                        single_example("16 px per level", tree_example())
                            .width(crate::SIDEBAR_WIDTH),
                    ],
                )
                .vertical(),
            ])
            .into_any_element()
    }
}

fn file_row(id: &'static str) -> ListItem {
    ListItem::new(id)
        .inset(true)
        .tab_index(0isize)
        .on_click(|_, _, _| {})
        .start_slot(Icon::new(IconName::File).color(Color::Muted))
        .child(Label::new("button.rs"))
}

fn row_examples(
    example: impl Fn(&'static str, ListItem) -> ComponentExample,
) -> Vec<ComponentExample> {
    vec![
        example("At rest", file_row("rest")),
        example("Mouse over it", file_row("hovered")).state(ExampleState::Hovered),
        example("Pressed", file_row("pressed")).state(ExampleState::Pressed),
        example("Selected", file_row("selected").toggle_state(true)),
        example("Keyboard focus", file_row("focused")).state(ExampleState::Focused),
        example(
            "Can't be used",
            ListItem::new("disabled")
                .inset(true)
                .disabled(true)
                .start_slot(Icon::new(IconName::File).color(Color::Disabled))
                .child(Label::new("button.rs").color(Color::Disabled)),
        ),
        example(
            "In a sidebar",
            file_row("sidebar").spacing(ListItemSpacing::ExtraDense),
        ),
        example(
            "Two lines",
            ListItem::new("two-lines")
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .child(
                    v_flex().child(Label::new("web-app")).child(
                        Label::new("~/projects/web-app")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
                ),
        ),
        example(
            "With a detail and a number",
            ListItem::new("detail")
                .inset(true)
                .start_slot(Icon::new(IconName::File).color(Color::Muted))
                .child(Label::new("button.tsx"))
                .child(
                    Label::new("packages/ui/src")
                        .size(LabelSize::Small)
                        .color(Color::Placeholder)
                        .truncate(),
                )
                .end_slot(
                    Label::new("3")
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                ),
        ),
        example(
            "Long name",
            ListItem::new("long-name")
                .inset(true)
                .start_slot(Icon::new(IconName::File).color(Color::Muted))
                .child(Label::new("use-shared-configuration-for-everything.ts").truncate())
                .end_slot(
                    Label::new("12")
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                ),
        ),
    ]
}

fn end_slot_examples(
    example: impl Fn(&'static str, ListItem) -> ComponentExample,
) -> Vec<ComponentExample> {
    let count = || Label::new("3").size(LabelSize::Small).color(Color::Muted);
    let remove = || IconButton::new("remove", IconName::Trash).icon_color(Color::Muted);
    vec![
        example("Always", file_row("count").end_slot(count())),
        example(
            "Under the mouse, at rest",
            file_row("on-hover")
                .end_slot(remove())
                .show_end_slot_on_hover(),
        ),
        example(
            "Under the mouse",
            file_row("on-hover-hovered")
                .end_slot(remove())
                .show_end_slot_on_hover(),
        )
        .state(ExampleState::Hovered),
    ]
}

fn tree_example() -> AnyElement {
    let row = |id: &'static str, level, icon, name: &'static str| {
        ListItem::new(id)
            .inset(true)
            .spacing(ListItemSpacing::ExtraDense)
            .indent_level(level)
            .start_slot(Icon::new(icon).color(Color::Muted))
            .child(Label::new(name))
    };
    v_flex()
        .w_full()
        .child(row("src", 0, IconName::FolderOpen, "src").toggle(true))
        .child(row("components", 1, IconName::FolderOpen, "components").toggle(true))
        .child(
            row("button", 2, IconName::File, "button.rs")
                .leaf()
                .toggle_state(true),
        )
        .child(row("styles", 1, IconName::Folder, "styles").toggle(false))
        .child(row("readme", 0, IconName::File, "README.md").leaf())
        .into_any_element()
}
