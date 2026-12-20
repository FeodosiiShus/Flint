use super::*;
use crate::preview;

macro_rules! layout_as_str_cases {
    ($($name:ident: $layout:expr => $text:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(layout_as_str($layout), $text);
            }
        )*
    };
}

layout_as_str_cases!(
    layout_as_str_none: None => "none",
    layout_as_str_hidden: Some(preview::Layout::Hidden) => "hidden",
    layout_as_str_below: Some(preview::Layout::Below) => "below",
    layout_as_str_right: Some(preview::Layout::Right) => "right",
);

#[test]
fn parse_layout_none_returns_none() {
    assert_eq!(parse_layout("none").unwrap(), None);
}

#[test]
fn parse_layout_hidden_returns_hidden() {
    assert_eq!(
        parse_layout("hidden").unwrap(),
        Some(preview::Layout::Hidden)
    );
}

#[test]
fn parse_layout_below_returns_below() {
    assert_eq!(parse_layout("below").unwrap(), Some(preview::Layout::Below));
}

#[test]
fn parse_layout_right_returns_right() {
    assert_eq!(parse_layout("right").unwrap(), Some(preview::Layout::Right));
}

#[test]
fn parse_layout_rejects_unknown_value() {
    let error = parse_layout("left").unwrap_err();
    assert_eq!(error.to_string(), "Unknown layout: `left`");
}

#[test]
fn parse_layout_rejects_empty_value() {
    let error = parse_layout("").unwrap_err();
    assert_eq!(error.to_string(), "Unknown layout: ``");
}

#[test]
fn parse_layout_rejects_uppercase_value() {
    assert!(parse_layout("Right").is_err());
}

#[test]
fn parse_layout_round_trips_every_layout() {
    for layout in [
        None,
        Some(preview::Layout::Hidden),
        Some(preview::Layout::Below),
        Some(preview::Layout::Right),
    ] {
        assert_eq!(parse_layout(layout_as_str(layout)).unwrap(), layout);
    }
}

macro_rules! shape_key_cases {
    ($($name:ident: $layout:expr => $key:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(shape_key("picker", $layout), $key);
            }
        )*
    };
}

shape_key_cases!(
    shape_key_none: None => "picker/none",
    shape_key_hidden: Some(preview::Layout::Hidden) => "picker/hidden",
    shape_key_below: Some(preview::Layout::Below) => "picker/below",
    shape_key_right: Some(preview::Layout::Right) => "picker/right",
);

#[test]
fn last_layout_key_format() {
    assert_eq!(
        last_layout_key("file_finder"),
        "file_finder/LAST_PREVIEW_LAYOUT"
    );
}

#[test]
fn last_layout_key_format_for_empty_delegate() {
    assert_eq!(last_layout_key(""), "/LAST_PREVIEW_LAYOUT");
}

#[test]
fn shape_key_keeps_delegate_name_verbatim() {
    assert_eq!(
        shape_key("text finder", Some(preview::Layout::Right)),
        "text finder/right"
    );
}

#[test]
fn picker_config_into_centered_preserves_valid_values() {
    let centered = PickerConfig {
        width: 0.5,
        height: 0.75,
        preview_size: 0.25,
    }
    .into_centered();
    assert_eq!(centered.width, RelativeWidth::viewport(0.5));
    assert_eq!(centered.height, RelativeHeight::viewport(0.75));
    assert_eq!(centered.preview_size.raw(), 0.25);
}

#[test]
fn picker_config_into_centered_clamps_width_above_one() {
    let centered = PickerConfig {
        width: 1.5,
        height: 0.5,
        preview_size: 0.5,
    }
    .into_centered();
    assert_eq!(centered.width, RelativeWidth::viewport(1.0));
}

#[test]
fn picker_config_into_centered_clamps_width_below_zero() {
    let centered = PickerConfig {
        width: -0.25,
        height: 0.5,
        preview_size: 0.5,
    }
    .into_centered();
    assert_eq!(centered.width, RelativeWidth::viewport(0.0));
}

#[test]
fn picker_config_into_centered_clamps_height_above_one() {
    let centered = PickerConfig {
        width: 0.5,
        height: 2.0,
        preview_size: 0.5,
    }
    .into_centered();
    assert_eq!(centered.height, RelativeHeight::viewport(1.0));
}

#[test]
fn picker_config_into_centered_clamps_height_below_zero() {
    let centered = PickerConfig {
        width: 0.5,
        height: -3.0,
        preview_size: 0.5,
    }
    .into_centered();
    assert_eq!(centered.height, RelativeHeight::viewport(0.0));
}

#[test]
fn picker_config_into_centered_clamps_preview_above_one() {
    let centered = PickerConfig {
        width: 0.5,
        height: 0.5,
        preview_size: 4.0,
    }
    .into_centered();
    assert_eq!(centered.preview_size.raw(), 1.0);
}

#[test]
fn picker_config_into_centered_clamps_preview_below_zero() {
    let centered = PickerConfig {
        width: 0.5,
        height: 0.5,
        preview_size: -0.5,
    }
    .into_centered();
    assert_eq!(centered.preview_size.raw(), 0.0);
}

#[test]
fn picker_config_serializes_expected_fields() {
    let config = PickerConfig {
        width: 0.4,
        height: 0.5,
        preview_size: 0.3,
    };
    let json = serde_json::to_string(&config).unwrap();
    assert_eq!(json, r#"{"width":0.4,"height":0.5,"preview_size":0.3}"#);
}

#[test]
fn picker_config_deserializes_valid_json() {
    let config: PickerConfig =
        serde_json::from_str(r#"{"width":0.4,"height":0.5,"preview_size":0.3}"#).unwrap();
    let centered = config.into_centered();
    assert_eq!(centered.width, RelativeWidth::viewport(0.4));
    assert_eq!(centered.height, RelativeHeight::viewport(0.5));
    assert_eq!(centered.preview_size.raw(), 0.3);
}

#[test]
fn parse_shape_valid_json() {
    let centered = parse_shape(r#"{"width":0.5,"height":0.8,"preview_size":0.2}"#).unwrap();
    assert_eq!(centered.width, RelativeWidth::viewport(0.5));
    assert_eq!(centered.height, RelativeHeight::viewport(0.8));
    assert_eq!(centered.preview_size.raw(), 0.2);
}

#[test]
fn parse_shape_invalid_json_errors() {
    let error = parse_shape("not json").unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Could not deserialize loaded picker shape")
    );
}

#[test]
fn parse_shape_missing_field_errors() {
    let error = parse_shape(r#"{"width":0.5,"height":0.8}"#).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Could not deserialize loaded picker shape")
    );
}

#[test]
fn parse_shape_clamps_out_of_range_values() {
    let centered = parse_shape(r#"{"width":5.0,"height":-1.0,"preview_size":2.0}"#).unwrap();
    assert_eq!(centered.width, RelativeWidth::viewport(1.0));
    assert_eq!(centered.height, RelativeHeight::viewport(0.0));
    assert_eq!(centered.preview_size.raw(), 1.0);
}

#[test]
fn parse_shape_ignores_unknown_fields() {
    let centered =
        parse_shape(r#"{"width":0.5,"height":0.5,"preview_size":0.25,"unknown":true}"#).unwrap();
    assert_eq!(centered.width, RelativeWidth::viewport(0.5));
}

#[test]
fn parse_shape_zero_values_are_valid() {
    let centered = parse_shape(r#"{"width":0.0,"height":0.0,"preview_size":0.0}"#).unwrap();
    assert_eq!(centered.width, RelativeWidth::viewport(0.0));
    assert_eq!(centered.height, RelativeHeight::viewport(0.0));
    assert_eq!(centered.preview_size.raw(), 0.0);
}
