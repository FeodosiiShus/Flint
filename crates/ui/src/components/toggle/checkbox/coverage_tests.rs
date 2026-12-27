use super::{Checkbox, ToggleStyle};
use crate::{Color, ElevationIndex, LabelSize, ToggleState};
use gpui::{ElementId, SharedString, hsla, px};

#[test]
fn checkbox_new_initializes_defaults() {
    let checkbox = Checkbox::new("check", ToggleState::Selected);
    assert_eq!(checkbox.id, ElementId::from("check"));
    assert_eq!(checkbox.toggle_state, ToggleState::Selected);
    assert_eq!(checkbox.style, ToggleStyle::Ghost);
    assert!(!checkbox.disabled);
    assert!(!checkbox.placeholder);
    assert!(!checkbox.filled);
    assert!(!checkbox.visualization);
    assert_eq!(checkbox.label, None);
    assert_eq!(checkbox.label_size, LabelSize::Default);
    assert_eq!(checkbox.label_color, Color::Muted);
    assert!(checkbox.tooltip.is_none());
    assert!(checkbox.on_click.is_none());
    assert_eq!(checkbox.tab_index, None);
}

#[test]
fn checkbox_builder_sets_simple_fields() {
    let checkbox = Checkbox::new("check", ToggleState::Unselected)
        .disabled(true)
        .placeholder(true)
        .fill()
        .visualization_only(true)
        .label("Enable feature")
        .label_size(LabelSize::Small)
        .label_color(Color::Accent)
        .tab_index(4isize);
    assert!(checkbox.disabled);
    assert!(checkbox.placeholder);
    assert!(checkbox.filled);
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
fn checkbox_style_sets_toggle_style() {
    let custom = hsla(0.2, 0.4, 0.6, 1.);
    let checkbox =
        Checkbox::new("check", ToggleState::Unselected).style(ToggleStyle::Custom(custom));
    assert_eq!(checkbox.style, ToggleStyle::Custom(custom));
}

#[test]
fn checkbox_elevation_sets_elevation_based_style() {
    let checkbox =
        Checkbox::new("check", ToggleState::Unselected).elevation(ElevationIndex::ElevatedSurface);
    assert_eq!(
        checkbox.style,
        ToggleStyle::ElevationBased(ElevationIndex::ElevatedSurface)
    );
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

#[test]
fn toggle_style_custom_keeps_color() {
    let color = hsla(0.3, 0.6, 0.4, 1.);
    let style = ToggleStyle::Custom(color);
    assert_eq!(style, ToggleStyle::Custom(color));
    assert_ne!(style, ToggleStyle::Ghost);
}
