use super::{Checkbox, Switch, SwitchColor, SwitchLabelPosition, ToggleStyle};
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
fn switch_new_initializes_defaults() {
    let switch = Switch::new("sw", ToggleState::Selected);
    assert_eq!(switch.id, ElementId::from("sw"));
    assert_eq!(switch.toggle_state, ToggleState::Selected);
    assert!(!switch.disabled);
    assert!(switch.on_click.is_none());
    assert_eq!(switch.label, None);
    assert_eq!(switch.label_position, None);
    assert_eq!(switch.label_size, LabelSize::Small);
    assert_eq!(switch.label_color, Color::Default);
    assert!(!switch.full_width);
    assert!(switch.key_binding.is_none());
    assert_eq!(switch.color, SwitchColor::Accent);
    assert_eq!(switch.tab_index, None);
    assert_eq!(switch.aria_label, None);
    assert_eq!(switch.aria_description, None);
}

#[test]
fn switch_builder_sets_fields() {
    let color = hsla(0.5, 0.5, 0.5, 1.);
    let switch = Switch::new("sw", ToggleState::Unselected)
        .color(SwitchColor::Custom(color))
        .disabled(true)
        .label("Dark mode")
        .label_position(SwitchLabelPosition::Start)
        .label_size(LabelSize::Default)
        .label_color(Color::Accent)
        .full_width(true)
        .tab_index(2isize)
        .aria_label("Toggle dark mode")
        .aria_description("Switches the appearance");
    assert_eq!(switch.color, SwitchColor::Custom(color));
    assert!(switch.disabled);
    assert_eq!(switch.label, Some(SharedString::new_static("Dark mode")));
    assert_eq!(switch.label_position, Some(SwitchLabelPosition::Start));
    assert_eq!(switch.label_size, LabelSize::Default);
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
fn switch_color_converts_to_color() {
    assert_eq!(Color::from(SwitchColor::Accent), Color::Accent);
    assert_eq!(
        Color::from(SwitchColor::Custom(hsla(0.1, 0.2, 0.3, 1.))),
        Color::Default
    );
}

#[test]
fn switch_defaults_for_style_enums() {
    assert_eq!(SwitchColor::default(), SwitchColor::Accent);
    assert_eq!(SwitchLabelPosition::default(), SwitchLabelPosition::End);
    assert_eq!(ToggleStyle::default(), ToggleStyle::Ghost);
}

#[test]
fn switch_label_position_can_be_cleared() {
    let switch = Switch::new("sw", ToggleState::Unselected)
        .label_position(SwitchLabelPosition::Start)
        .label_position(None);
    assert_eq!(switch.label_position, None);
}

#[test]
fn toggle_style_custom_keeps_color() {
    let color = hsla(0.3, 0.6, 0.4, 1.);
    let style = ToggleStyle::Custom(color);
    assert_eq!(style, ToggleStyle::Custom(color));
    assert_ne!(style, ToggleStyle::Ghost);
}
