use super::Button;
use crate::prelude::*;
use crate::{KeybindingPosition, LabelSize};
use gpui::{ElementId, SharedString};

fn button() -> Button {
    Button::new("save", "Save")
}

#[test]
fn button_new_initializes_defaults() {
    let button = button();
    assert_eq!(button.label, SharedString::new_static("Save"));
    assert_eq!(button.label_color, None);
    assert_eq!(button.label_size, None);
    assert_eq!(button.selected_label, None);
    assert_eq!(button.selected_label_color, None);
    assert!(button.start_icon.is_none());
    assert!(button.end_icon.is_none());
    assert!(button.key_binding.is_none());
    assert_eq!(button.key_binding_position, KeybindingPosition::End);
    assert_eq!(button.alpha, None);
    assert!(!button.truncate);
    assert!(!button.loading);
    assert!(!button.spread_content);
    assert_eq!(button.base.id(), &ElementId::from("save"));
    assert_eq!(button.base.style, ButtonStyle::Subtle);
    assert!(button.base.size == ButtonSize::Default);
    assert!(!button.base.disabled);
    assert!(!button.base.selected);
    assert_eq!(button.base.selected_style, None);
    assert_eq!(button.base.aria_label, None);
    assert_eq!(button.base.aria_value, None);
}

#[test]
fn button_color_sets_and_clears_label_color() {
    let button = button().color(Color::Error);
    assert_eq!(button.label_color, Some(Color::Error));
    let button = button.color(None);
    assert_eq!(button.label_color, None);
}

#[test]
fn button_label_size_sets_and_clears_size() {
    let button = button().label_size(LabelSize::Large);
    assert_eq!(button.label_size, Some(LabelSize::Large));
    let button = button.label_size(None::<LabelSize>);
    assert_eq!(button.label_size, None);
}

#[test]
fn button_selected_label_sets_and_clears_text() {
    let button = button().selected_label("Saved");
    assert_eq!(
        button.selected_label,
        Some(SharedString::new_static("Saved"))
    );
    let button = button.selected_label("Selected");
    assert_eq!(
        button.selected_label,
        Some(SharedString::new_static("Selected"))
    );
    let button = button.selected_label::<SharedString>(None);
    assert_eq!(button.selected_label, None);
}

#[test]
fn button_selected_label_color_sets_and_clears_color() {
    let button = button().selected_label_color(Color::Success);
    assert_eq!(button.selected_label_color, Some(Color::Success));
    let button = button.selected_label_color(None);
    assert_eq!(button.selected_label_color, None);
}

#[test]
fn button_start_icon_sets_and_clears_icon() {
    let button = button().start_icon(Icon::new(IconName::Check));
    assert!(button.start_icon.is_some());
    let button = button.start_icon(None);
    assert!(button.start_icon.is_none());
}

#[test]
fn button_end_icon_sets_and_clears_icon() {
    let button = button().end_icon(Icon::new(IconName::ChevronDown));
    assert!(button.end_icon.is_some());
    let button = button.end_icon(None);
    assert!(button.end_icon.is_none());
}

#[test]
fn button_key_binding_position_can_be_set_to_start() {
    let button = button().key_binding_position(KeybindingPosition::Start);
    assert_eq!(button.key_binding_position, KeybindingPosition::Start);
    let button = button.key_binding_position(KeybindingPosition::End);
    assert_eq!(button.key_binding_position, KeybindingPosition::End);
}

#[test]
fn button_alpha_sets_value() {
    let button = button().alpha(0.5);
    assert_eq!(button.alpha, Some(0.5));
    let button = button.alpha(1.0);
    assert_eq!(button.alpha, Some(1.0));
}

#[test]
fn button_truncate_sets_flag() {
    assert!(button().truncate(true).truncate);
    assert!(!button().truncate(true).truncate(false).truncate);
}

#[test]
fn button_loading_sets_flag() {
    assert!(button().loading(true).loading);
    assert!(!button().loading(true).loading(false).loading);
}

#[test]
fn button_spread_content_sets_flag() {
    assert!(button().spread_content(true).spread_content);
    assert!(!button().spread_content(false).spread_content);
}

#[test]
fn button_aria_label_and_value_update_base() {
    let button = button().aria_label("Save file").aria_value("unsaved");
    assert_eq!(
        button.base.aria_label,
        Some(SharedString::new_static("Save file"))
    );
    assert_eq!(
        button.base.aria_value,
        Some(SharedString::new_static("unsaved"))
    );
}

#[test]
fn button_chrome_region_updates_base() {
    let button = button().chrome_region(crate::ChromeRegion::TitleBar);
    assert_eq!(
        button.base.chrome_region,
        Some(crate::ChromeRegion::TitleBar)
    );
}

#[test]
fn button_style_and_size_update_base() {
    let button = button().style(ButtonStyle::Filled).size(ButtonSize::Medium);
    assert_eq!(button.base.style, ButtonStyle::Filled);
    assert!(button.base.size == ButtonSize::Medium);
}

#[test]
fn button_toggle_state_updates_base_selected() {
    let button = button().toggle_state(true);
    assert!(button.base.selected);
    let button = button.toggle_state(false);
    assert!(!button.base.selected);
}

#[test]
fn button_selected_style_updates_base() {
    let button = button().selected_style(ButtonStyle::Tinted(crate::TintColor::Accent));
    assert_eq!(
        button.base.selected_style,
        Some(ButtonStyle::Tinted(crate::TintColor::Accent))
    );
}

#[test]
fn button_disabled_updates_base() {
    let button = button().disabled(true);
    assert!(button.base.disabled);
    let button = button.disabled(false);
    assert!(!button.base.disabled);
}

#[test]
fn button_builder_preserves_label() {
    let button = Button::new("id", "Label")
        .color(Color::Accent)
        .alpha(0.75)
        .truncate(true)
        .loading(true);
    assert_eq!(button.label, SharedString::new_static("Label"));
    assert_eq!(button.label_color, Some(Color::Accent));
    assert_eq!(button.alpha, Some(0.75));
    assert!(button.truncate);
    assert!(button.loading);
}
