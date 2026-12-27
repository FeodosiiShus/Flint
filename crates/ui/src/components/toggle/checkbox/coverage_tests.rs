use super::Checkbox;
use crate::{Color, LabelSize, ToggleState};
use gpui::{ElementId, SharedString, px};

#[test]
fn checkbox_new_initializes_defaults() {
    let checkbox = Checkbox::new("check", ToggleState::Selected);
    assert_eq!(checkbox.id, ElementId::from("check"));
    assert_eq!(checkbox.toggle_state, ToggleState::Selected);
    assert!(!checkbox.disabled);
    assert!(!checkbox.placeholder);
    assert!(!checkbox.visualization);
    assert_eq!(checkbox.label, None);
    assert_eq!(checkbox.label_size, LabelSize::Default);
    assert_eq!(checkbox.label_color, Color::Default);
    assert!(checkbox.tooltip.is_none());
    assert!(checkbox.on_click.is_none());
    assert_eq!(checkbox.tab_index, None);
}

#[test]
fn checkbox_builder_sets_simple_fields() {
    let checkbox = Checkbox::new("check", ToggleState::Unselected)
        .disabled(true)
        .placeholder(true)
        .visualization_only(true)
        .label("Enable feature")
        .label_size(LabelSize::Small)
        .label_color(Color::Accent)
        .tab_index(4isize);
    assert!(checkbox.disabled);
    assert!(checkbox.placeholder);
    assert!(checkbox.visualization);
    assert_eq!(
        checkbox.label,
        Some(SharedString::new_static("Enable feature"))
    );
    assert_eq!(checkbox.label_size, LabelSize::Small);
    assert_eq!(checkbox.label_color, Color::Accent);
    assert_eq!(checkbox.tab_index, Some(4));
}

#[test]
fn checkbox_click_handlers_are_stored() {
    let checkbox = Checkbox::new("check", ToggleState::Unselected).on_click(|_, _, _| {});
    assert!(checkbox.on_click.is_some());
    let checkbox = Checkbox::new("check", ToggleState::Unselected).on_click_ext(|_, _, _, _| {});
    assert!(checkbox.on_click.is_some());
}

#[test]
fn checkbox_is_checked_when_selected() {
    let checkbox = Checkbox::new("check", ToggleState::Selected);
    assert!(checkbox.is_checked());
}

#[test]
fn checkbox_placeholder_selected_is_not_checked() {
    let checkbox = Checkbox::new("check", ToggleState::Selected).placeholder(true);
    assert!(!checkbox.is_checked());
}

#[test]
fn checkbox_indeterminate_is_checked() {
    assert!(Checkbox::new("check", ToggleState::Indeterminate).is_checked());
}

#[test]
fn checkbox_indeterminate_placeholder_is_checked() {
    assert!(
        Checkbox::new("check", ToggleState::Indeterminate)
            .placeholder(true)
            .is_checked()
    );
}

#[test]
fn checkbox_unselected_is_not_checked() {
    assert!(!Checkbox::new("check", ToggleState::Unselected).is_checked());
}

#[test]
fn checkbox_unselected_placeholder_is_not_checked() {
    assert!(
        !Checkbox::new("check", ToggleState::Unselected)
            .placeholder(true)
            .is_checked()
    );
}

#[test]
fn checkbox_container_size_is_twenty_pixels() {
    assert_eq!(Checkbox::container_size(), px(20.));
}
