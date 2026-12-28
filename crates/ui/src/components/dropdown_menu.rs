use gpui::{AnyView, Entity, Role};

use crate::{ButtonLike, ContextMenu, IconName, IconSize, PopoverMenu, prelude::*};

use super::PopoverMenuHandle;

const TRIGGER_PADDING: Pixels = px(8.);
const TRIGGER_GAP: Pixels = px(8.);

fn dropdown_chevron(color: Color) -> impl IntoElement {
    h_flex()
        .flex_none()
        .debug_selector(|| format!("ICON-{:?}", IconName::ChevronUpDown))
        .child(
            Icon::new(IconName::ChevronUpDown)
                .size(IconSize::Medium)
                .color(color),
        )
}

fn dropdown_trigger_with(
    id: impl Into<ElementId>,
    label: impl IntoElement,
    chevron_color: Color,
) -> ButtonLike {
    ButtonLike::new(id)
        .style(ButtonStyle::Field)
        .size(ButtonSize::Medium)
        .horizontal_padding(TRIGGER_PADDING, TRIGGER_PADDING)
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .justify_between()
                .gap(TRIGGER_GAP)
                // A full-width button centres its text; the value stands at the left.
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_left()
                        .child(label),
                )
                .child(dropdown_chevron(chevron_color)),
        )
}

pub fn dropdown_trigger(id: impl Into<ElementId>, label: impl Into<SharedString>) -> ButtonLike {
    dropdown_trigger_with(id, Label::new(label.into()).truncate(), Color::Muted)
}

enum LabelKind {
    Text(SharedString),
    Element(AnyElement),
}

#[derive(IntoElement, RegisterComponent)]
pub struct DropdownMenu {
    id: ElementId,
    label: LabelKind,
    trigger_tooltip: Option<Box<dyn Fn(&mut Window, &mut App) -> AnyView + 'static>>,
    menu: Entity<ContextMenu>,
    full_width: bool,
    disabled: bool,
    handle: Option<PopoverMenuHandle<ContextMenu>>,
    tab_index: Option<isize>,
    aria_label: Option<SharedString>,
    aria_description: Option<SharedString>,
    aria_value: Option<SharedString>,
}

impl DropdownMenu {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        menu: Entity<ContextMenu>,
    ) -> Self {
        Self {
            id: id.into(),
            label: LabelKind::Text(label.into()),
            trigger_tooltip: None,
            menu,
            full_width: false,
            disabled: false,
            handle: None,
            tab_index: None,
            aria_label: None,
            aria_description: None,
            aria_value: None,
        }
    }

    pub fn new_with_element(
        id: impl Into<ElementId>,
        label: AnyElement,
        menu: Entity<ContextMenu>,
    ) -> Self {
        Self {
            id: id.into(),
            label: LabelKind::Element(label),
            trigger_tooltip: None,
            menu,
            full_width: false,
            disabled: false,
            handle: None,
            tab_index: None,
            aria_label: None,
            aria_description: None,
            aria_value: None,
        }
    }

    pub fn trigger_tooltip(
        mut self,
        tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        self.trigger_tooltip = Some(Box::new(tooltip));
        self
    }

    pub fn full_width(mut self, full_width: bool) -> Self {
        self.full_width = full_width;
        self
    }

    pub fn handle(mut self, handle: PopoverMenuHandle<ContextMenu>) -> Self {
        self.handle = Some(handle);
        self
    }

    pub fn tab_index(mut self, arg: isize) -> Self {
        self.tab_index = Some(arg);
        self
    }

    /// Sets the label announced by assistive technology.
    /// Defaults to the trigger's visible label (typically the current value).
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// Sets the supplementary description announced by assistive technology
    /// after the combobox's name, role, and value.
    pub fn aria_description(mut self, description: impl Into<SharedString>) -> Self {
        self.aria_description = Some(description.into());
        self
    }

    /// Sets the current value announced by assistive technology (the selected
    /// option). Defaults to the trigger's visible text label.
    pub fn aria_value(mut self, value: impl Into<SharedString>) -> Self {
        self.aria_value = Some(value.into());
        self
    }
}

impl Disableable for DropdownMenu {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for DropdownMenu {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let full_width = self.full_width;
        let disabled = self.disabled;
        let chevron_color = if disabled {
            Color::Disabled
        } else {
            Color::Muted
        };
        let handle = self.handle.unwrap_or_default();
        let expanded = handle.is_deployed();
        let aria_value = self.aria_value.clone().or_else(|| match &self.label {
            LabelKind::Text(text) => Some(text.clone()),
            LabelKind::Element(_) => None,
        });
        let aria_description = self.aria_description.clone();
        let label = match self.label {
            LabelKind::Text(text) => Label::new(text)
                .when(disabled, |this| this.color(Color::Disabled))
                .truncate()
                .into_any_element(),
            LabelKind::Element(element) => element,
        };
        let show_handle = handle.clone();
        let hide_handle = handle.clone();
        let trigger = dropdown_trigger_with(self.id.clone(), label, chevron_color)
            .aria_role(Role::ComboBox)
            .when_some(self.aria_label, |this, label| this.aria_label(label))
            .when_some(aria_description, |this, description| {
                this.aria_description(description)
            })
            .when_some(aria_value, |this, value| this.aria_value(value))
            .aria_expanded(expanded)
            .when(full_width, |this| this.full_width())
            .when_some(self.tab_index, |this, tab_index| this.tab_index(tab_index))
            .disabled(disabled)
            .on_a11y_action(gpui::accesskit::Action::Expand, move |_, window, cx| {
                show_handle.show(window, cx);
            })
            .on_a11y_action(gpui::accesskit::Action::Collapse, move |_, _window, cx| {
                hide_handle.hide(cx);
            });

        // When the menu opens, move the selection to the current value (or the
        // first item) so assistive technology announces a meaningful item
        // immediately, instead of focusing the bare menu container and
        // announcing only "menu". See the ARIA menu button pattern.
        let menu_for_open = self.menu.clone();
        let mut popover = PopoverMenu::new((self.id.clone(), "popover"))
            .full_width(self.full_width)
            .fits_trigger()
            .with_handle(handle)
            .on_open(std::rc::Rc::new(move |window, cx| {
                menu_for_open.update(cx, |menu, cx| {
                    menu.select_toggled_or_first(window, cx);
                });
            }))
            .menu(move |_window, _cx| Some(self.menu.clone()));

        if let Some(tooltip) = self.trigger_tooltip {
            popover = popover.trigger_with_tooltip(trigger, tooltip);
        } else {
            popover = popover.trigger(trigger);
        }

        popover.attach(gpui::Anchor::BottomLeft)
    }
}

impl Component for DropdownMenu {
    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn name() -> &'static str {
        "DropdownMenu"
    }

    fn description() -> &'static str {
        "A dropdown menu displays a list of actions or options. \
        A dropdown menu is always activated by clicking a trigger (or via a keybinding)."
    }

    fn preview(window: &mut Window, cx: &mut App) -> AnyElement {
        let menu = ContextMenu::build(window, cx, |this, _, _| {
            this.entry("Option 1", None, |_, _| {})
                .entry("Option 2", None, |_, _| {})
                .entry("Option 3", None, |_, _| {})
                .separator()
                .entry("Option 4", None, |_, _| {})
        });

        let menu_with_submenu = ContextMenu::build(window, cx, |this, _, _| {
            this.entry("Toggle All Docks", None, |_, _| {})
                .submenu("Editor Layout", |menu, _, _| {
                    menu.entry("Split Up", None, |_, _| {})
                        .entry("Split Down", None, |_, _| {})
                        .separator()
                        .entry("Split Side", None, |_, _| {})
                })
                .separator()
                .entry("Project Panel", None, |_, _| {})
                .entry("Outline Panel", None, |_, _| {})
                .separator()
                .submenu("Autofill", |menu, _, _| {
                    menu.entry("Contact…", None, |_, _| {})
                        .entry("Passwords…", None, |_, _| {})
                })
                .submenu_with_icon("Predict", IconName::ZedPredict, |menu, _, _| {
                    menu.entry("Everywhere", None, |_, _| {})
                        .entry("At Cursor", None, |_, _| {})
                        .entry("Over Here", None, |_, _| {})
                        .entry("Over There", None, |_, _| {})
                })
        });

        v_flex()
            .gap_6()
            .children(vec![
                example_group_with_title(
                    "Basic Usage",
                    vec![
                        single_example(
                            "Default",
                            DropdownMenu::new("default", "Select an option", menu.clone())
                                .into_any_element(),
                        ),
                        single_example(
                            "Full Width",
                            DropdownMenu::new("full-width", "Full Width Dropdown", menu.clone())
                                .full_width(true)
                                .into_any_element(),
                        )
                        .width(px(320.)),
                    ],
                ),
                example_group_with_title(
                    "Submenus",
                    vec![single_example(
                        "With Submenus",
                        DropdownMenu::new("submenu", "Submenu", menu_with_submenu)
                            .into_any_element(),
                    )],
                ),
                example_group_with_title(
                    "States",
                    vec![single_example(
                        "Disabled",
                        DropdownMenu::new("disabled", "Disabled Dropdown", menu)
                            .disabled(true)
                            .into_any_element(),
                    )],
                ),
            ])
            .into_any_element()
    }
}
