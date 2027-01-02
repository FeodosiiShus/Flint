use std::rc::Rc;

use gpui::{App, ElementId, IntoElement, RenderOnce, SharedString};
use heck::ToTitleCase as _;
use ui::{ContextMenu, DropdownMenu, IconPosition};

#[derive(IntoElement)]
pub struct EnumVariantDropdown {
    id: ElementId,
    selected_index: usize,
    labels: &'static [&'static str],
    should_do_title_case: bool,
    tab_index: Option<isize>,
    aria_label: Option<SharedString>,
    aria_description: Option<SharedString>,
    on_change: Rc<dyn Fn(usize, &mut ui::Window, &mut App) + 'static>,
}

impl EnumVariantDropdown {
    pub fn new<T>(
        id: impl Into<ElementId>,
        current_value: T,
        on_change: impl Fn(T, &mut ui::Window, &mut App) + 'static,
    ) -> Self
    where
        T: strum::VariantArray + strum::VariantNames + Copy + PartialEq + Send + Sync + 'static,
    {
        let variants = <T as strum::VariantArray>::VARIANTS;
        let labels = <T as strum::VariantNames>::VARIANTS;
        let selected_index = variants
            .iter()
            .position(|v| *v == current_value)
            .unwrap_or(0);
        Self::new_indexed(id, selected_index, labels, move |index, window, cx| {
            if let Some(variant) = variants.get(index).copied() {
                on_change(variant, window, cx);
            } else {
                log::warn!("enum variant dropdown selection index {index} has no matching variant");
            }
        })
    }

    pub fn new_indexed(
        id: impl Into<ElementId>,
        selected_index: usize,
        labels: &'static [&'static str],
        on_change: impl Fn(usize, &mut ui::Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            selected_index,
            labels,
            should_do_title_case: true,
            tab_index: None,
            aria_label: None,
            aria_description: None,
            on_change: Rc::new(on_change),
        }
    }

    pub fn title_case(mut self, title_case: bool) -> Self {
        self.should_do_title_case = title_case;
        self
    }

    pub fn tab_index(mut self, tab_index: isize) -> Self {
        self.tab_index = Some(tab_index);
        self
    }

    /// Sets the label announced by assistive technology.
    /// Defaults to the currently selected value's label.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// Sets the supplementary description announced by assistive technology
    /// after the combobox's name, role, and value (e.g. a setting subtitle).
    pub fn aria_description(mut self, description: impl Into<SharedString>) -> Self {
        self.aria_description = Some(description.into());
        self
    }
}

impl RenderOnce for EnumVariantDropdown {
    fn render(self, window: &mut ui::Window, cx: &mut ui::App) -> impl gpui::IntoElement {
        let Some(current_value_label) = self.labels.get(self.selected_index).copied() else {
            log::error!("dropdown selection {} has no label", self.selected_index);
            return gpui::div().into_any_element();
        };
        let selected_index = self.selected_index;
        let labels = self.labels;
        let should_do_title_case = self.should_do_title_case;
        let on_change = self.on_change.clone();

        let menu_key = (
            self.id.clone(),
            SharedString::new_static(current_value_label),
        );
        let menu = window.use_keyed_state(menu_key, cx, move |window, cx| {
            ContextMenu::new(window, cx, move |mut menu, _, _| {
                for (index, &label) in labels.iter().enumerate() {
                    let on_change = on_change.clone();
                    menu = menu.toggleable_entry(
                        if should_do_title_case {
                            label.to_title_case()
                        } else {
                            label.to_string()
                        },
                        index == selected_index,
                        IconPosition::Start,
                        None,
                        move |window, cx| {
                            on_change(index, window, cx);
                        },
                    );
                }
                menu
            })
        });

        let current_label: SharedString = if self.should_do_title_case {
            current_value_label.to_title_case()
        } else {
            current_value_label.to_string()
        }
        .into();

        let mut dropdown = DropdownMenu::new(self.id, current_label, menu);
        if let Some(tab_index) = self.tab_index {
            dropdown = dropdown.tab_index(tab_index);
        }
        if let Some(aria_label) = self.aria_label {
            dropdown = dropdown.aria_label(aria_label);
        }
        if let Some(aria_description) = self.aria_description {
            dropdown = dropdown.aria_description(aria_description);
        }
        dropdown.into_any_element()
    }
}
