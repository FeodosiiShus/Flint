use super::*;
use crate::{Color, IconSize, Indicator};
use gpui::SharedString;

#[test]
fn themed_image_light_keeps_svg_path() {
    let path = SharedString::new_static("images/file_icons/json.svg");
    assert_eq!(themed_embedded_image_path(&path, true), path);
}

#[test]
fn themed_image_dark_adds_suffix_to_svg() {
    let path = SharedString::new_static("images/file_icons/json.svg");
    assert_eq!(
        themed_embedded_image_path(&path, false),
        "images/file_icons/json_dark.svg"
    );
}

#[test]
fn themed_image_dark_keeps_non_svg_path() {
    let path = SharedString::new_static("images/file_icons/json.png");
    assert_eq!(themed_embedded_image_path(&path, false), path);
}

#[test]
fn themed_image_dark_keeps_uppercase_extension_path() {
    let path = SharedString::new_static("images/file_icons/json.SVG");
    assert_eq!(themed_embedded_image_path(&path, false), path);
}

#[test]
fn themed_image_dark_replaces_only_final_svg_suffix() {
    let path = SharedString::new_static("images/file_icons/a.svg.svg");
    assert_eq!(
        themed_embedded_image_path(&path, false),
        "images/file_icons/a.svg_dark.svg"
    );
}

#[test]
fn themed_image_dark_handles_bare_svg_name() {
    let path = SharedString::new_static(".svg");
    assert_eq!(themed_embedded_image_path(&path, false), "_dark.svg");
}

#[test]
fn themed_image_light_returns_bare_svg_name() {
    let path = SharedString::new_static(".svg");
    assert_eq!(themed_embedded_image_path(&path, true), path);
}

#[test]
fn from_path_icons_prefix_is_embedded() {
    let icon = Icon::from_path("icons/file_icons/chevron_right.svg");
    assert!(matches!(icon.source, IconSource::Embedded(_)));
}

#[test]
fn from_path_images_prefix_is_embedded_image() {
    let icon = Icon::from_path("images/file_icons/json.svg");
    assert!(matches!(icon.source, IconSource::EmbeddedImage(_)));
}

#[test]
fn from_path_absolute_path_is_external() {
    let icon = Icon::from_path("/extensions/theme/icons/json.svg");
    assert!(matches!(icon.source, IconSource::External(_)));
}

#[test]
fn from_path_relative_path_is_external() {
    let icon = Icon::from_path("assets/icons/json.svg");
    assert!(matches!(icon.source, IconSource::External(_)));
}

#[test]
fn from_path_bare_icons_is_external() {
    let icon = Icon::from_path("icons");
    assert!(matches!(icon.source, IconSource::External(_)));
}

#[test]
fn from_path_bare_images_is_external() {
    let icon = Icon::from_path("images");
    assert!(matches!(icon.source, IconSource::External(_)));
}

#[test]
fn from_external_svg_uses_external_svg_source() {
    let icon = Icon::from_external_svg(SharedString::new_static("<svg></svg>"));
    assert!(matches!(icon.source, IconSource::ExternalSvg(_)));
}

#[test]
fn icon_new_uses_icon_name_path() {
    let name = IconName::Check;
    let icon = Icon::new(name);
    match icon.source {
        IconSource::Embedded(path) => assert_eq!(path.as_ref(), name.path().as_ref()),
        _ => panic!("expected embedded icon source"),
    }
}

#[test]
fn icon_new_defaults_to_default_color_and_medium_size() {
    let icon = Icon::new(IconName::Check);
    assert_eq!(icon.color, Color::Default);
    assert_eq!(icon.size_rems(), IconSize::Medium.rems());
}

#[test]
fn icon_size_changes_stored_rems() {
    let icon = Icon::new(IconName::Check).size(IconSize::XLarge);
    assert_eq!(icon.size_rems(), IconSize::XLarge.rems());
}

#[test]
fn icon_custom_size_changes_stored_rems() {
    let icon = Icon::new(IconName::Check).custom_size(gpui::rems(2.5));
    assert_eq!(icon.size_rems(), gpui::rems(2.5));
}

#[test]
fn icon_color_changes_stored_color() {
    let icon = Icon::new(IconName::Check).color(Color::Error);
    assert_eq!(icon.color, Color::Error);
}

#[test]
fn icon_from_path_defaults_to_default_color_and_medium_size() {
    let icon = Icon::from_path("icons/check.svg");
    assert_eq!(icon.color, Color::Default);
    assert_eq!(icon.size_rems(), IconSize::Medium.rems());
}

#[test]
fn icon_with_indicator_replaces_indicator() {
    let icon = Icon::new(IconName::Check);
    let with = IconWithIndicator::new(icon.clone(), Some(Indicator::dot()));
    assert!(with.indicator.is_some());
    let with = with.indicator(None);
    assert!(with.indicator.is_none());

    let with = IconWithIndicator::new(icon, None).indicator(Some(Indicator::bar()));
    assert!(with.indicator.is_some());
}

#[test]
fn icon_with_indicator_color_updates_indicator() {
    let icon = Icon::new(IconName::Check);
    let with = IconWithIndicator::new(icon, Some(Indicator::dot())).indicator_color(Color::Error);
    assert_eq!(with.indicator.as_ref().unwrap().color, Color::Error);
}

#[test]
fn icon_with_indicator_color_without_indicator_does_nothing() {
    let icon = Icon::new(IconName::Check);
    let with = IconWithIndicator::new(icon, None).indicator_color(Color::Warning);
    assert!(with.indicator.is_none());
}

#[test]
fn icon_with_indicator_border_color_is_stored() {
    let icon = Icon::new(IconName::Check);
    let border = gpui::hsla(0.2, 0.3, 0.4, 1.);
    let with =
        IconWithIndicator::new(icon, Some(Indicator::dot())).indicator_border_color(Some(border));
    assert_eq!(with.indicator_border_color, Some(border));
}

#[test]
fn icon_with_indicator_indicator_color_also_sets_border_override_independently() {
    let icon = Icon::new(IconName::Check);
    let border = gpui::hsla(0.1, 0.2, 0.3, 1.);
    let with = IconWithIndicator::new(icon, Some(Indicator::bar()))
        .indicator_color(Color::Success)
        .indicator_border_color(Some(border));
    assert_eq!(with.indicator.as_ref().unwrap().color, Color::Success);
    assert_eq!(with.indicator_border_color, Some(border));
}
