use super::{Switch, SwitchLabelPosition};
use crate::{Color, LabelSize, ToggleState};
use gpui::{ElementId, SharedString};

#[test]
fn switch_new_initializes_defaults() {
    let switch = Switch::new("sw", ToggleState::Selected);
    assert_eq!(switch.id, ElementId::from("sw"));
    assert_eq!(switch.toggle_state, ToggleState::Selected);
    assert!(!switch.disabled);
    assert!(switch.on_click.is_none());
    assert_eq!(switch.label, None);
    assert_eq!(switch.label_position, None);
    assert_eq!(switch.label_size, LabelSize::Default);
    assert_eq!(switch.label_color, Color::Default);
    assert!(!switch.full_width);
    assert!(switch.key_binding.is_none());
    assert_eq!(switch.tab_index, None);
    assert_eq!(switch.aria_label, None);
    assert_eq!(switch.aria_description, None);
}

#[test]
fn switch_builder_sets_fields() {
    let switch = Switch::new("sw", ToggleState::Unselected)
        .disabled(true)
        .label("Dark mode")
        .label_position(SwitchLabelPosition::Start)
        .label_size(LabelSize::Small)
        .label_color(Color::Accent)
        .full_width(true)
        .tab_index(2isize)
        .aria_label("Toggle dark mode")
        .aria_description("Switches the appearance");
    assert!(switch.disabled);
    assert_eq!(switch.label, Some(SharedString::new_static("Dark mode")));
    assert_eq!(switch.label_position, Some(SwitchLabelPosition::Start));
    assert_eq!(switch.label_size, LabelSize::Small);
    assert_eq!(switch.label_color, Color::Accent);
    assert!(switch.full_width);
    assert_eq!(switch.tab_index, Some(2));
    assert_eq!(
        switch.aria_label,
        Some(SharedString::new_static("Toggle dark mode"))
    );
    assert_eq!(
        switch.aria_description,
        Some(SharedString::new_static("Switches the appearance"))
    );
}

#[test]
fn switch_on_click_stores_handler() {
    let switch = Switch::new("sw", ToggleState::Unselected).on_click(|_, _, _| {});
    assert!(switch.on_click.is_some());
}

#[test]
fn switch_defaults_for_style_enums() {
    assert_eq!(SwitchLabelPosition::default(), SwitchLabelPosition::End);
}

#[test]
fn switch_label_position_can_be_cleared() {
    let switch = Switch::new("sw", ToggleState::Unselected)
        .label_position(SwitchLabelPosition::Start)
        .label_position(None);
    assert_eq!(switch.label_position, None);
}
