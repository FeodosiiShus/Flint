use super::cover_dimensions;

#[test]
fn cover_dimensions_keep_aspect_and_cover_target() {
    assert_eq!(
        cover_dimensions((5120, 2880), (2560, 1440)),
        Some((2560, 1440))
    );
    assert_eq!(
        cover_dimensions((4000, 3000), (1000, 1000)),
        Some((1334, 1000))
    );
    assert_eq!(
        cover_dimensions((3000, 4000), (1000, 1000)),
        Some((1000, 1334))
    );

    let cases = [
        ((5120, 2880), (3024, 1964)),
        ((6000, 4000), (2560, 1600)),
        ((1001, 501), (500, 250)),
        ((3, 2), (1, 1)),
        ((9999, 7), (3, 5)),
    ];
    for (source, target) in cases {
        let Some((width, height)) = cover_dimensions(source, target) else {
            panic!("{source:?} should shrink to cover {target:?}");
        };
        assert!(width >= target.0 && height >= target.1);
        assert!(width <= source.0 && height <= source.1);
        let tolerance = u64::from(source.0.max(source.1));
        assert!(
            (u64::from(width) * u64::from(source.1))
                .abs_diff(u64::from(height) * u64::from(source.0))
                <= tolerance,
            "{source:?} to {width}x{height} should keep the aspect ratio"
        );
    }
}

#[test]
fn test_background_image_cover_dimensions_round_up() {
    assert_eq!(cover_dimensions((1001, 501), (500, 250)), Some((500, 251)));
    assert_eq!(cover_dimensions((9999, 7), (3, 5)), Some((7143, 5)));
}

#[test]
fn test_background_image_cover_dimensions_never_upscale() {
    assert_eq!(cover_dimensions((100, 100), (200, 200)), None);
    assert_eq!(cover_dimensions((100, 100), (100, 100)), None);
    assert_eq!(cover_dimensions((4000, 500), (1000, 1000)), None);
    assert_eq!(cover_dimensions((500, 4000), (1000, 1000)), None);
    assert_eq!(cover_dimensions((0, 100), (50, 50)), None);
    assert_eq!(cover_dimensions((100, 100), (0, 50)), None);
}
