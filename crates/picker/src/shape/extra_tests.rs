use super::*;
use gpui::Rems;

#[test]
fn relative_width_viewport_has_no_rems() {
    assert_eq!(RelativeWidth::viewport(0.5).as_rems(), None);
}

#[test]
fn relative_height_viewport_has_no_rems() {
    assert_eq!(RelativeHeight::viewport(0.5).as_rems(), None);
}

#[test]
fn relative_width_full_is_viewport_relative_with_no_rems() {
    assert_eq!(RelativeWidth::FULL.as_rems(), None);
}

#[test]
fn relative_height_full_is_viewport_relative_with_no_rems() {
    assert_eq!(RelativeHeight::FULL.as_rems(), None);
}

#[test]
fn relative_width_rems_returns_rems() {
    assert_eq!(RelativeWidth::rems(Rems(2.0)).as_rems(), Some(Rems(2.0)));
}

#[test]
fn relative_height_rems_returns_rems() {
    assert_eq!(RelativeHeight::rems(Rems(3.0)).as_rems(), Some(Rems(3.0)));
}

#[test]
fn relative_width_from_rems_conversion() {
    let width: RelativeWidth = Rems(4.0).into();
    assert_eq!(width, RelativeWidth::rems(Rems(4.0)));
}

#[test]
fn relative_height_from_rems_conversion() {
    let height: RelativeHeight = Rems(5.0).into();
    assert_eq!(height, RelativeHeight::rems(Rems(5.0)));
}

#[test]
fn relative_width_multiply_scales_both_components() {
    let width = RelativeWidth::viewport(0.5) + RelativeWidth::rems(Rems(1.0));
    let doubled = width * 2.0;
    assert_eq!(doubled.viewport_fraction, 1.0);
    assert_eq!(doubled.rems, Rems(2.0));
}

#[test]
fn relative_height_divide_scales_both_components() {
    let height = RelativeHeight::viewport(0.8) + RelativeHeight::rems(Rems(4.0));
    let halved = height / 2.0;
    assert_eq!(halved.viewport_fraction, 0.4);
    assert_eq!(halved.rems, Rems(2.0));
}

#[test]
fn relative_width_add_combines_components() {
    let sum = RelativeWidth::viewport(0.25) + RelativeWidth::rems(Rems(2.0));
    assert_eq!(sum.viewport_fraction, 0.25);
    assert_eq!(sum.rems, Rems(2.0));
}

#[test]
fn relative_height_sub_combines_components() {
    let difference = RelativeHeight::viewport(0.75) - RelativeHeight::rems(Rems(1.0));
    assert_eq!(difference.viewport_fraction, 0.75);
    assert_eq!(difference.rems, Rems(-1.0));
}

#[test]
fn relative_width_sub_rems_only_affects_rems() {
    let width = RelativeWidth::FULL - Rems(3.0);
    assert_eq!(width.viewport_fraction, 1.0);
    assert_eq!(width.rems, Rems(-3.0));
}

#[test]
fn relative_height_sub_rems_only_affects_rems() {
    let height = RelativeHeight::viewport(0.5) - Rems(1.5);
    assert_eq!(height.viewport_fraction, 0.5);
    assert_eq!(height.rems, Rems(-1.5));
}

#[test]
fn relative_width_viewport_half_times_two_equals_full() {
    assert_eq!(RelativeWidth::viewport(0.5) * 2.0, RelativeWidth::FULL);
}

#[test]
fn relative_height_full_divided_by_two_equals_half() {
    assert_eq!(RelativeHeight::FULL / 2.0, RelativeHeight::viewport(0.5));
}

#[test]
fn viewport_fraction_zero_raw_value() {
    assert_eq!(ViewportFraction::ZERO.raw(), 0.0);
}

#[test]
fn viewport_fraction_raw_value_preserved() {
    assert_eq!(ViewportFraction::fraction(0.3).raw(), 0.3);
}

#[test]
fn viewport_fraction_mul_scales_raw_value() {
    assert_eq!((ViewportFraction::fraction(0.3) * 2.0).raw(), 0.6);
}

#[test]
fn position_and_shape_width_is_right_minus_left() {
    let position = PositionAndShape {
        left: gpui::px(10.0),
        right: gpui::px(110.0),
        top: gpui::px(0.0),
        bottom: gpui::px(50.0),
        preview: gpui::px(0.0),
    };
    assert_eq!(position.right - position.left, gpui::px(100.0));
}

#[test]
fn position_and_shape_width_zero_when_edges_equal() {
    let position = PositionAndShape {
        left: gpui::px(25.0),
        right: gpui::px(25.0),
        top: gpui::px(0.0),
        bottom: gpui::px(0.0),
        preview: gpui::px(0.0),
    };
    assert_eq!(position.right - position.left, gpui::px(0.0));
}

#[test]
fn centered_simple_uses_modal_defaults() {
    let centered = Centered::simple();
    assert_eq!(
        centered.width,
        RelativeWidth::rems(crate::DEFAULT_MODAL_WIDTH)
    );
    assert_eq!(
        centered.height,
        RelativeHeight::rems(crate::DEFAULT_MODAL_MAX_HEIGHT)
    );
    assert_eq!(centered.preview_size.raw(), 0.0);
}

#[test]
fn centered_default_values() {
    let centered = Centered::default();
    assert_eq!(centered.width, RelativeWidth::pixels(gpui::px(958.)));
    assert_eq!(centered.height, RelativeHeight::pixels(gpui::px(418.)));
    assert_eq!(centered.preview_size, PreviewSize::Pixels(gpui::px(519.)));
}

#[test]
fn centered_below_has_design_width_and_preview_fraction() {
    let centered = Centered::below();
    assert_eq!(centered.width, RelativeWidth::pixels(gpui::px(538.)));
    assert_eq!(
        centered.preview_size,
        PreviewSize::Pixels(gpui::px(538.) * 0.4)
    );
}

#[test]
fn shape_default_is_horizontally_centered() {
    match Shape::default() {
        Shape::HorizontallyCentered(centered) => {
            assert_eq!(centered.width, RelativeWidth::pixels(gpui::px(958.)));
            assert_eq!(centered.height, RelativeHeight::pixels(gpui::px(418.)));
            assert_eq!(centered.preview_size, PreviewSize::Pixels(gpui::px(519.)));
        }
        Shape::Resizing(_) => panic!("default shape should be centered"),
    }
}

#[test]
fn size_bounds_default_max_width_is_95_percent_viewport() {
    let bounds = SizeBounds::default();
    assert_eq!(bounds.max_width, RelativeWidth::viewport(0.95));
}

#[test]
fn size_bounds_default_max_height_uses_margin_and_factor() {
    let bounds = SizeBounds::default();
    assert_eq!(
        bounds.max_height,
        (RelativeHeight::FULL - Rems(10.0)) * 0.95
    );
}

#[test]
fn size_bounds_default_minimums_use_pixel_constants() {
    let bounds = SizeBounds::default();
    assert_eq!(
        bounds.min_results.width,
        RelativeWidth::pixels(gpui::px(280.))
    );
    assert_eq!(
        bounds.min_results.height,
        RelativeHeight::pixels(gpui::px(320.))
    );
    assert_eq!(
        bounds.min_preview.width,
        RelativeWidth::pixels(gpui::px(128.))
    );
    assert_eq!(
        bounds.min_preview.height,
        RelativeHeight::pixels(gpui::px(96.))
    );
}

#[test]
fn shape_set_initial_width_updates_centered_shape() {
    let mut shape = Shape::default();
    shape.set_initial_width(RelativeWidth::viewport(0.8));
    match shape {
        Shape::HorizontallyCentered(centered) => {
            assert_eq!(centered.width, RelativeWidth::viewport(0.8));
        }
        Shape::Resizing(_) => panic!("expected centered shape"),
    }
}

#[test]
fn shape_set_initial_height_updates_centered_shape() {
    let mut shape = Shape::default();
    shape.set_initial_height(RelativeHeight::viewport(0.5));
    match shape {
        Shape::HorizontallyCentered(centered) => {
            assert_eq!(centered.height, RelativeHeight::viewport(0.5));
        }
        Shape::Resizing(_) => panic!("expected centered shape"),
    }
}

#[test]
fn shape_reset_width_restores_default_width() {
    let mut shape = Shape::default();
    let default = Centered::default();
    shape.set_initial_width(RelativeWidth::viewport(0.2));
    shape.reset_width(&default);
    match shape {
        Shape::HorizontallyCentered(centered) => {
            assert_eq!(centered.width, default.width);
        }
        Shape::Resizing(_) => panic!("expected centered shape"),
    }
}

#[test]
fn shape_reset_height_restores_default_height() {
    let mut shape = Shape::default();
    let default = Centered::default();
    shape.set_initial_height(RelativeHeight::viewport(0.2));
    shape.reset_height(&default);
    match shape {
        Shape::HorizontallyCentered(centered) => {
            assert_eq!(centered.height, default.height);
        }
        Shape::Resizing(_) => panic!("expected centered shape"),
    }
}

#[test]
fn shape_setters_do_not_change_resizing_shape() {
    let mut shape = Shape::Resizing(PositionAndShape {
        left: gpui::px(1.0),
        right: gpui::px(2.0),
        top: gpui::px(3.0),
        bottom: gpui::px(4.0),
        preview: gpui::px(0.5),
    });
    shape.set_initial_width(RelativeWidth::viewport(0.9));
    shape.set_initial_height(RelativeHeight::viewport(0.9));
    match shape {
        Shape::Resizing(position) => {
            assert_eq!(position.left, gpui::px(1.0));
            assert_eq!(position.right, gpui::px(2.0));
            assert_eq!(position.top, gpui::px(3.0));
            assert_eq!(position.bottom, gpui::px(4.0));
        }
        Shape::HorizontallyCentered(_) => panic!("expected resizing shape"),
    }
}

#[test]
fn shape_reset_does_not_change_resizing_shape() {
    let mut shape = Shape::Resizing(PositionAndShape {
        left: gpui::px(5.0),
        right: gpui::px(6.0),
        top: gpui::px(7.0),
        bottom: gpui::px(8.0),
        preview: gpui::px(1.0),
    });
    let default = Centered::default();
    shape.reset_width(&default);
    shape.reset_height(&default);
    match shape {
        Shape::Resizing(position) => {
            assert_eq!(position.right - position.left, gpui::px(1.0));
            assert_eq!(position.bottom - position.top, gpui::px(1.0));
        }
        Shape::HorizontallyCentered(_) => panic!("expected resizing shape"),
    }
}
