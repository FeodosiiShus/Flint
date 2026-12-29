use super::*;

const LAYOUTS: [Option<preview::Layout>; 4] = [
    None,
    Some(preview::Layout::Hidden),
    Some(preview::Layout::Below),
    Some(preview::Layout::Right),
];

#[test]
fn the_stored_keys_and_layout_names_stay_readable_by_later_versions() {
    for (layout, name) in LAYOUTS
        .into_iter()
        .zip(["none", "hidden", "below", "right"])
    {
        assert_eq!(layout_as_str(layout), name);
        assert_eq!(parse_layout(name).unwrap(), layout);
        assert_eq!(
            shape_key("text finder", layout),
            format!("text finder/{name}")
        );
    }
    assert_eq!(
        last_layout_key("file_finder"),
        "file_finder/LAST_PREVIEW_LAYOUT"
    );
    for unknown in ["left", "", "Right"] {
        assert!(parse_layout(unknown).is_err(), "{unknown:?}");
    }
}

#[test]
fn a_stored_shape_is_read_back_within_the_viewport() {
    for (json, expected) in [
        (
            r#"{"width":0.5,"height":0.8,"preview_size":0.2}"#,
            (0.5, 0.8, 0.2),
        ),
        (
            r#"{"width":5.0,"height":-1.0,"preview_size":2.0}"#,
            (1.0, 0.0, 1.0),
        ),
        (
            r#"{"width":-0.2,"height":2.0,"preview_size":-0.5,"unknown":true}"#,
            (0.0, 1.0, 0.0),
        ),
    ] {
        let centered = parse_shape(json).unwrap();
        assert_eq!(
            centered.width,
            RelativeWidth::viewport(expected.0),
            "{json}"
        );
        assert_eq!(
            centered.height,
            RelativeHeight::viewport(expected.1),
            "{json}"
        );
        assert_eq!(centered.preview_size.raw(), expected.2, "{json}");
    }
    let stored = serde_json::to_string(&PickerConfig {
        width: 0.4,
        height: 0.5,
        preview_size: 0.3,
    })
    .unwrap();
    assert_eq!(stored, r#"{"width":0.4,"height":0.5,"preview_size":0.3}"#);
    for broken in ["not json", r#"{"width":0.5,"height":0.8}"#] {
        let error = parse_shape(broken).unwrap_err().to_string();
        assert!(
            error.contains("Could not deserialize loaded picker shape"),
            "{broken}: {error}"
        );
    }
}
