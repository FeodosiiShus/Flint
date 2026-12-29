use gpui::Rems;

use super::*;

#[test]
fn a_relative_size_keeps_its_viewport_and_rem_parts_apart() {
    let width = RelativeWidth::viewport(0.5) + RelativeWidth::rems(Rems(1.0));
    let height = RelativeHeight::viewport(0.75) - RelativeHeight::rems(Rems(1.0));
    for (name, fraction, rems, expected) in [
        ("sum", width.viewport_fraction, width.rems, (0.5, 1.0)),
        (
            "difference",
            height.viewport_fraction,
            height.rems,
            (0.75, -1.0),
        ),
    ] {
        assert_eq!((fraction, rems), (expected.0, Rems(expected.1)), "{name}");
    }
    let doubled = width * 2.0;
    assert_eq!((doubled.viewport_fraction, doubled.rems), (1.0, Rems(2.0)));
    let halved = height / 2.0;
    assert_eq!((halved.viewport_fraction, halved.rems), (0.375, Rems(-0.5)));
    let shortened = RelativeHeight::FULL - Rems(3.0);
    assert_eq!(
        (shortened.viewport_fraction, shortened.rems),
        (1.0, Rems(-3.0))
    );
}

#[test]
fn only_a_size_without_a_viewport_part_is_a_length_in_rems() {
    assert_eq!(RelativeWidth::rems(Rems(2.0)).as_rems(), Some(Rems(2.0)));
    assert_eq!(RelativeHeight::rems(Rems(3.0)).as_rems(), Some(Rems(3.0)));
    assert_eq!(RelativeWidth::viewport(0.5).as_rems(), None);
    assert_eq!(RelativeHeight::FULL.as_rems(), None);
}

#[test]
fn a_reset_takes_back_a_new_size_and_a_resize_in_progress_ignores_both() {
    let default = Centered::default();
    let mut shape = Shape::default();
    shape.set_initial_width(RelativeWidth::viewport(0.2));
    shape.set_initial_height(RelativeHeight::viewport(0.3));
    let size = |shape: &Shape| match shape {
        Shape::HorizontallyCentered(centered) => Some((centered.width, centered.height)),
        Shape::Resizing(_) => None,
    };
    assert_eq!(
        size(&shape),
        Some((RelativeWidth::viewport(0.2), RelativeHeight::viewport(0.3)))
    );
    shape.reset_width(&default);
    shape.reset_height(&default);
    assert_eq!(size(&shape), Some((default.width, default.height)));

    let mut resizing = Shape::Resizing(PositionAndShape {
        left: gpui::px(1.0),
        right: gpui::px(2.0),
        top: gpui::px(3.0),
        bottom: gpui::px(4.0),
        preview: gpui::px(0.5),
    });
    resizing.set_initial_width(RelativeWidth::viewport(0.9));
    resizing.reset_height(&default);
    assert_eq!(size(&resizing), None);
}
