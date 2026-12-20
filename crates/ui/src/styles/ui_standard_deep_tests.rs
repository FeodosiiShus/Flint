use super::*;
use gpui::{px, size};

macro_rules! standard_field_case {
    ($name:ident, $kind:expr, $radius:expr, $border:expr, $inset:expr, $margin:expr, $material:expr, $elevation:expr) => {
        #[test]
        fn $name() {
            let standard = $kind.standard();
            assert_eq!(standard.corner_radius, px($radius));
            assert_eq!(standard.border_width, px($border));
            assert_eq!(standard.content_inset, px($inset));
            assert_eq!(standard.viewport_margin, px($margin));
            assert_eq!(standard.material, $material);
            assert_eq!(standard.elevation, $elevation);
        }
    };
}

standard_field_case!(
    popup_standard_matches_macos_context_menu_glass,
    SurfaceKind::Popup,
    12.,
    1.,
    8.,
    8.,
    SurfaceMaterial::Glass,
    ElevationIndex::ElevatedSurface
);
standard_field_case!(
    dialog_standard_matches_macos_window_glass,
    SurfaceKind::Dialog,
    16.,
    1.,
    12.,
    32.,
    SurfaceMaterial::Glass,
    ElevationIndex::ModalSurface
);
standard_field_case!(
    balloon_standard_matches_intellij_notification_glass,
    SurfaceKind::Balloon,
    12.,
    1.,
    8.,
    8.,
    SurfaceMaterial::Glass,
    ElevationIndex::ElevatedSurface
);
standard_field_case!(
    tooltip_standard_stays_opaque,
    SurfaceKind::Tooltip,
    6.,
    1.,
    12.,
    8.,
    SurfaceMaterial::Opaque,
    ElevationIndex::ElevatedSurface
);

macro_rules! selector_case {
    ($name:ident, $kind:expr, $selector:expr) => {
        #[test]
        fn $name() {
            assert_eq!($kind.debug_selector(), $selector);
        }
    };
}

selector_case!(popup_debug_selector, SurfaceKind::Popup, "SURFACE-Popup");
selector_case!(dialog_debug_selector, SurfaceKind::Dialog, "SURFACE-Dialog");
selector_case!(
    balloon_debug_selector,
    SurfaceKind::Balloon,
    "SURFACE-Balloon"
);
selector_case!(
    tooltip_debug_selector,
    SurfaceKind::Tooltip,
    "SURFACE-Tooltip"
);

macro_rules! fit_case {
    ($name:ident, $kind:expr, $pw:expr, $ph:expr, $vw:expr, $vh:expr, $ew:expr, $eh:expr) => {
        #[test]
        fn $name() {
            let fitted = $kind.fit_to_viewport(size(px($pw), px($ph)), size(px($vw), px($vh)));
            assert_eq!(fitted, size(px($ew), px($eh)));
        }
    };
}

fit_case!(
    popup_fits_inside_desktop_viewport,
    SurfaceKind::Popup,
    400.,
    300.,
    1440.,
    900.,
    400.,
    300.
);
fit_case!(
    popup_clamps_width_to_viewport_margin,
    SurfaceKind::Popup,
    2000.,
    300.,
    800.,
    600.,
    784.,
    300.
);
fit_case!(
    popup_clamps_height_to_viewport_margin,
    SurfaceKind::Popup,
    400.,
    2000.,
    800.,
    600.,
    400.,
    584.
);
fit_case!(
    popup_clamps_both_axes,
    SurfaceKind::Popup,
    2000.,
    2000.,
    800.,
    600.,
    784.,
    584.
);
fit_case!(
    popup_clamps_to_zero_on_tiny_width,
    SurfaceKind::Popup,
    400.,
    300.,
    10.,
    600.,
    0.,
    300.
);
fit_case!(
    popup_clamps_to_zero_on_tiny_height,
    SurfaceKind::Popup,
    400.,
    300.,
    800.,
    10.,
    400.,
    0.
);
fit_case!(
    popup_clamps_to_zero_on_both_tiny_axes,
    SurfaceKind::Popup,
    400.,
    300.,
    10.,
    10.,
    0.,
    0.
);
fit_case!(
    popup_rounds_fractional_preferred_size,
    SurfaceKind::Popup,
    400.4,
    300.6,
    2000.,
    2000.,
    400.,
    301.
);
fit_case!(
    popup_exact_margin_boundary_is_kept,
    SurfaceKind::Popup,
    784.,
    584.,
    800.,
    600.,
    784.,
    584.
);
fit_case!(
    popup_one_pixel_past_margin_shrinks,
    SurfaceKind::Popup,
    785.,
    585.,
    800.,
    600.,
    784.,
    584.
);

fit_case!(
    dialog_fits_inside_desktop_viewport,
    SurfaceKind::Dialog,
    600.,
    500.,
    1440.,
    900.,
    600.,
    500.
);
fit_case!(
    dialog_clamps_width_to_viewport_margin,
    SurfaceKind::Dialog,
    2000.,
    500.,
    800.,
    600.,
    736.,
    500.
);
fit_case!(
    dialog_clamps_height_to_viewport_margin,
    SurfaceKind::Dialog,
    600.,
    2000.,
    800.,
    600.,
    600.,
    536.
);
fit_case!(
    dialog_clamps_both_axes,
    SurfaceKind::Dialog,
    2000.,
    2000.,
    800.,
    600.,
    736.,
    536.
);
fit_case!(
    dialog_clamps_to_zero_on_tiny_width,
    SurfaceKind::Dialog,
    600.,
    500.,
    40.,
    600.,
    0.,
    500.
);
fit_case!(
    dialog_clamps_to_zero_on_tiny_height,
    SurfaceKind::Dialog,
    600.,
    500.,
    800.,
    40.,
    600.,
    0.
);
fit_case!(
    dialog_clamps_to_zero_on_both_tiny_axes,
    SurfaceKind::Dialog,
    600.,
    500.,
    40.,
    40.,
    0.,
    0.
);
fit_case!(
    dialog_rounds_fractional_preferred_size,
    SurfaceKind::Dialog,
    600.49,
    500.51,
    2000.,
    2000.,
    600.,
    501.
);
fit_case!(
    dialog_exact_margin_boundary_is_kept,
    SurfaceKind::Dialog,
    736.,
    536.,
    800.,
    600.,
    736.,
    536.
);
fit_case!(
    dialog_one_pixel_past_margin_shrinks,
    SurfaceKind::Dialog,
    737.,
    537.,
    800.,
    600.,
    736.,
    536.
);

fit_case!(
    balloon_fits_inside_desktop_viewport,
    SurfaceKind::Balloon,
    360.,
    200.,
    1440.,
    900.,
    360.,
    200.
);
fit_case!(
    balloon_clamps_width_to_viewport_margin,
    SurfaceKind::Balloon,
    2000.,
    200.,
    800.,
    600.,
    784.,
    200.
);
fit_case!(
    balloon_clamps_height_to_viewport_margin,
    SurfaceKind::Balloon,
    360.,
    2000.,
    800.,
    600.,
    360.,
    584.
);
fit_case!(
    balloon_clamps_both_axes,
    SurfaceKind::Balloon,
    2000.,
    2000.,
    800.,
    600.,
    784.,
    584.
);
fit_case!(
    balloon_clamps_to_zero_on_tiny_width,
    SurfaceKind::Balloon,
    360.,
    200.,
    10.,
    600.,
    0.,
    200.
);
fit_case!(
    balloon_clamps_to_zero_on_tiny_height,
    SurfaceKind::Balloon,
    360.,
    200.,
    800.,
    10.,
    360.,
    0.
);
fit_case!(
    balloon_clamps_to_zero_on_both_tiny_axes,
    SurfaceKind::Balloon,
    360.,
    200.,
    10.,
    10.,
    0.,
    0.
);
fit_case!(
    balloon_rounds_fractional_preferred_size,
    SurfaceKind::Balloon,
    360.2,
    200.7,
    2000.,
    2000.,
    360.,
    201.
);
fit_case!(
    balloon_exact_margin_boundary_is_kept,
    SurfaceKind::Balloon,
    784.,
    584.,
    800.,
    600.,
    784.,
    584.
);
fit_case!(
    balloon_one_pixel_past_margin_shrinks,
    SurfaceKind::Balloon,
    785.,
    585.,
    800.,
    600.,
    784.,
    584.
);

fit_case!(
    tooltip_fits_inside_desktop_viewport,
    SurfaceKind::Tooltip,
    250.,
    40.,
    1440.,
    900.,
    250.,
    40.
);
fit_case!(
    tooltip_clamps_width_to_viewport_margin,
    SurfaceKind::Tooltip,
    2000.,
    40.,
    800.,
    600.,
    784.,
    40.
);
fit_case!(
    tooltip_clamps_height_to_viewport_margin,
    SurfaceKind::Tooltip,
    250.,
    2000.,
    800.,
    600.,
    250.,
    584.
);
fit_case!(
    tooltip_clamps_both_axes,
    SurfaceKind::Tooltip,
    2000.,
    2000.,
    800.,
    600.,
    784.,
    584.
);
fit_case!(
    tooltip_clamps_to_zero_on_tiny_width,
    SurfaceKind::Tooltip,
    250.,
    40.,
    10.,
    600.,
    0.,
    40.
);
fit_case!(
    tooltip_clamps_to_zero_on_tiny_height,
    SurfaceKind::Tooltip,
    250.,
    40.,
    800.,
    10.,
    250.,
    0.
);
fit_case!(
    tooltip_clamps_to_zero_on_both_tiny_axes,
    SurfaceKind::Tooltip,
    250.,
    40.,
    10.,
    10.,
    0.,
    0.
);
fit_case!(
    tooltip_rounds_fractional_preferred_size,
    SurfaceKind::Tooltip,
    250.4,
    40.5,
    2000.,
    2000.,
    250.,
    41.
);
fit_case!(
    tooltip_exact_margin_boundary_is_kept,
    SurfaceKind::Tooltip,
    784.,
    584.,
    800.,
    600.,
    784.,
    584.
);
fit_case!(
    tooltip_one_pixel_past_margin_shrinks,
    SurfaceKind::Tooltip,
    785.,
    585.,
    800.,
    600.,
    784.,
    584.
);

macro_rules! concentric_case {
    ($name:ident, $outer:expr, $inset:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(concentric_radius(px($outer), px($inset)), px($expected));
        }
    };
}

concentric_case!(concentric_zero_radius_zero_inset, 0., 0., 0.);
concentric_case!(concentric_zero_radius_positive_inset, 0., 4., 0.);
concentric_case!(concentric_negative_inset_adds_radius, 8., -4., 12.);
concentric_case!(concentric_equal_radius_and_inset, 8., 8., 0.);
concentric_case!(concentric_inset_larger_than_radius, 8., 12., 0.);
concentric_case!(concentric_four_by_four, 4., 1., 3.);
concentric_case!(concentric_six_by_two, 6., 2., 4.);
concentric_case!(concentric_eight_by_four, 8., 4., 4.);
concentric_case!(concentric_ten_by_three, 10., 3., 7.);
concentric_case!(concentric_twelve_by_six, 12., 6., 6.);
concentric_case!(concentric_twelve_by_seven, 12., 7., 5.);
concentric_case!(concentric_twelve_by_eight, 12., 8., 4.);
concentric_case!(concentric_sixteen_by_twelve, 16., 12., 4.);
concentric_case!(concentric_sixteen_by_ten, 16., 10., 6.);
concentric_case!(concentric_eighteen_by_fourteen, 18., 14., 4.);
concentric_case!(concentric_twenty_four_by_sixteen, 24., 16., 8.);
concentric_case!(concentric_twenty_four_by_twenty, 24., 20., 4.);
concentric_case!(concentric_fractional_radius, 12.5, 3.25, 9.25);
concentric_case!(concentric_fractional_result_rounds_never, 7.5, 2.25, 5.25);
concentric_case!(concentric_large_radius_small_inset, 100., 1., 99.);

macro_rules! dialog_width_pixels_case {
    ($name:ident, $width:expr, $rem:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!($width.pixels(px($rem)), px($expected));
        }
    };
}

dialog_width_pixels_case!(dialog_small_at_ten_rem, DialogWidth::Small, 10., 300.);
dialog_width_pixels_case!(dialog_medium_at_10_rem, DialogWidth::Medium, 10., 360.);
dialog_width_pixels_case!(dialog_large_at_10_rem, DialogWidth::Large, 10., 480.);
dialog_width_pixels_case!(dialog_small_at_12_rem, DialogWidth::Small, 12., 360.);
dialog_width_pixels_case!(dialog_medium_at_12_rem, DialogWidth::Medium, 12., 432.);
dialog_width_pixels_case!(dialog_large_at_12_rem, DialogWidth::Large, 12., 576.);
dialog_width_pixels_case!(dialog_small_at_13_rem, DialogWidth::Small, 13., 390.);
dialog_width_pixels_case!(dialog_medium_at_13_rem, DialogWidth::Medium, 13., 468.);
dialog_width_pixels_case!(dialog_large_at_13_rem, DialogWidth::Large, 13., 624.);
dialog_width_pixels_case!(dialog_small_at_14_rem, DialogWidth::Small, 14., 420.);
dialog_width_pixels_case!(dialog_medium_at_14_rem, DialogWidth::Medium, 14., 504.);
dialog_width_pixels_case!(dialog_large_at_14_rem, DialogWidth::Large, 14., 672.);
dialog_width_pixels_case!(dialog_small_at_15_rem, DialogWidth::Small, 15., 450.);
dialog_width_pixels_case!(dialog_medium_at_15_rem, DialogWidth::Medium, 15., 540.);
dialog_width_pixels_case!(dialog_large_at_15_rem, DialogWidth::Large, 15., 720.);
dialog_width_pixels_case!(dialog_small_at_16_rem, DialogWidth::Small, 16., 480.);
dialog_width_pixels_case!(dialog_medium_at_16_rem, DialogWidth::Medium, 16., 576.);
dialog_width_pixels_case!(dialog_large_at_16_rem, DialogWidth::Large, 16., 768.);
dialog_width_pixels_case!(dialog_small_at_18_rem, DialogWidth::Small, 18., 540.);
dialog_width_pixels_case!(dialog_medium_at_18_rem, DialogWidth::Medium, 18., 648.);
dialog_width_pixels_case!(dialog_large_at_18_rem, DialogWidth::Large, 18., 864.);
dialog_width_pixels_case!(dialog_small_at_20_rem, DialogWidth::Small, 20., 600.);
dialog_width_pixels_case!(dialog_medium_at_20_rem, DialogWidth::Medium, 20., 720.);
dialog_width_pixels_case!(dialog_large_at_20_rem, DialogWidth::Large, 20., 960.);
dialog_width_pixels_case!(dialog_small_at_24_rem, DialogWidth::Small, 24., 720.);
dialog_width_pixels_case!(dialog_medium_at_24_rem, DialogWidth::Medium, 24., 864.);
dialog_width_pixels_case!(dialog_large_at_24_rem, DialogWidth::Large, 24., 1152.);
dialog_width_pixels_case!(
    dialog_small_at_13_5_rem_rounds,
    DialogWidth::Small,
    13.5,
    405.
);
dialog_width_pixels_case!(
    dialog_medium_at_13_5_rem_rounds,
    DialogWidth::Medium,
    13.5,
    486.
);
dialog_width_pixels_case!(
    dialog_large_at_13_5_rem_rounds,
    DialogWidth::Large,
    13.5,
    648.
);
dialog_width_pixels_case!(
    dialog_small_at_15_5_rem_rounds,
    DialogWidth::Small,
    15.5,
    465.
);
dialog_width_pixels_case!(
    dialog_medium_at_15_5_rem_rounds,
    DialogWidth::Medium,
    15.5,
    558.
);
dialog_width_pixels_case!(
    dialog_large_at_15_5_rem_rounds,
    DialogWidth::Large,
    15.5,
    744.
);

#[test]
fn dialog_widths_are_ordered_small_medium_large() {
    assert!(DialogWidth::Small.pixels(px(15.)) < DialogWidth::Medium.pixels(px(15.)));
    assert!(DialogWidth::Medium.pixels(px(15.)) < DialogWidth::Large.pixels(px(15.)));
}

#[test]
fn dialog_widths_scale_monotonically_with_rem_size() {
    for width in [DialogWidth::Small, DialogWidth::Medium, DialogWidth::Large] {
        let mut previous = px(0.);
        for rem in [
            8., 10., 11., 12., 13., 14., 15., 16., 17., 18., 20., 24., 32.,
        ] {
            let pixels = width.pixels(px(rem));
            assert!(pixels > previous, "{width:?} at {rem}");
            previous = pixels;
        }
    }
}

macro_rules! close_metrics_case {
    ($name:ident, $size:expr, $box_side:expr, $icon:expr, $hover:expr) => {
        #[test]
        fn $name() {
            let metrics = $size.metrics();
            assert_eq!(metrics.box_side, px($box_side));
            assert_eq!(metrics.icon_side, px($icon));
            assert_eq!(metrics.hover_radius, px($hover));
            assert_eq!(metrics.hover_radius * 2., metrics.box_side);
        }
    };
}

close_metrics_case!(
    header_close_button_metrics,
    CloseButtonSize::Header,
    20.,
    16.,
    10.
);
close_metrics_case!(
    inline_close_button_metrics,
    CloseButtonSize::Inline,
    16.,
    16.,
    8.
);

#[test]
fn close_button_default_size_is_header() {
    assert_eq!(CloseButtonSize::default(), CloseButtonSize::Header);
}

#[test]
fn popup_rows_are_whole_pixels_inside_the_popup() {
    for style in [PopupRowStyle::List, PopupRowStyle::Menu] {
        let row = PopupRowMetrics::for_style(style);
        assert_eq!(row.pill_height, row.pill_height.round());
        assert_eq!(row.pill_inset_x, row.pill_inset_x.round());
        assert_eq!(row.pill_inset_y, row.pill_inset_y.round());
        assert_eq!(row.pill_radius, row.pill_radius.round());
        assert_eq!(row.content_padding_x, row.content_padding_x.round());
    }
}

#[test]
fn popup_row_heights_add_both_vertical_insets() {
    for style in [PopupRowStyle::List, PopupRowStyle::Menu] {
        let row = PopupRowMetrics::for_style(style);
        assert_eq!(row.row_height(), row.pill_height + row.pill_inset_y * 2.);
    }
}

#[test]
fn dialog_metrics_keep_content_inset_consistent_with_the_border() {
    let dialog = SurfaceKind::Dialog.standard();
    assert_eq!(
        DIALOG_METRICS.padding_x + dialog.border_width,
        dialog.content_inset
    );
    assert_eq!(
        DIALOG_METRICS.header_padding_top + dialog.border_width,
        dialog.content_inset
    );
    assert_eq!(
        DIALOG_METRICS.header_padding_bottom + dialog.border_width,
        px(9.)
    );
    assert_eq!(DIALOG_METRICS.footer_padding_top, px(12.));
    assert_eq!(
        DIALOG_METRICS.footer_padding_bottom + dialog.border_width,
        dialog.content_inset
    );
}

#[test]
fn dialog_metrics_spacing_is_positive_and_ordered() {
    assert!(DIALOG_METRICS.button_gap > px(0.));
    assert!(DIALOG_METRICS.button_group_gap > DIALOG_METRICS.button_gap);
    assert!(DIALOG_METRICS.section_gap > px(0.));
    assert!(DIALOG_METRICS.title_icon_gap > px(0.));
}

#[test]
fn popup_content_width_is_wider_than_most_desktop_dialogs() {
    assert_eq!(POPUP_MAX_CONTENT_WIDTH, px(560.));
    assert!(POPUP_MAX_CONTENT_WIDTH > DialogWidth::Small.pixels(px(15.)));
}

#[test]
fn tooltip_cursor_offset_keeps_space_between_pointer_and_tooltip() {
    assert_eq!(TOOLTIP_CURSOR_OFFSET, px(17.));
    assert!(TOOLTIP_CURSOR_OFFSET > SurfaceKind::Tooltip.standard().border_width);
}

#[test]
fn tooltip_surface_radius_matches_the_tooltip_metrics() {
    assert_eq!(
        SurfaceKind::Tooltip.standard().corner_radius,
        TOOLTIP_METRICS.corner_radius
    );
    assert_eq!(
        SurfaceKind::Tooltip.standard().content_inset,
        TOOLTIP_METRICS.padding_x
    );
}

#[test]
fn balloon_surface_radius_matches_the_balloon_metrics() {
    assert_eq!(
        SurfaceKind::Balloon.standard().corner_radius,
        BALLOON_METRICS.corner_radius
    );
    assert_eq!(
        SurfaceKind::Balloon.standard().border_width,
        BALLOON_METRICS.border_stroke_width
    );
    assert_eq!(
        SurfaceKind::Balloon.standard().content_inset,
        BALLOON_METRICS.window_inset
    );
}

#[test]
fn popup_surface_content_inset_matches_the_list_pill_inset() {
    assert_eq!(
        SurfaceKind::Popup.standard().content_inset,
        PopupRowMetrics::for_style(PopupRowStyle::List).pill_inset_x
    );
}

#[test]
fn every_surface_kind_has_a_distinct_debug_selector() {
    let mut selectors: Vec<&str> = SurfaceKind::ALL
        .into_iter()
        .map(|kind| kind.debug_selector())
        .collect();
    selectors.sort_unstable();
    selectors.dedup();
    assert_eq!(selectors.len(), SurfaceKind::ALL.len());
}

#[test]
fn surface_kinds_all_lists_every_variant() {
    assert_eq!(SurfaceKind::ALL.len(), 4);
    assert_eq!(
        SurfaceKind::ALL,
        [
            SurfaceKind::Popup,
            SurfaceKind::Dialog,
            SurfaceKind::Balloon,
            SurfaceKind::Tooltip,
        ]
    );
}

#[test]
fn only_glass_surfaces_are_affected_by_surface_material() {
    for kind in SurfaceKind::ALL {
        let material = kind.standard().material;
        assert_eq!(
            material == SurfaceMaterial::Opaque,
            kind == SurfaceKind::Tooltip
        );
    }
}

#[test]
fn dotted_popup_constants_are_whole_pixels() {
    assert_eq!(POPUP_RADIUS, px(12.));
    assert_eq!(DIALOG_RADIUS, px(16.));
    assert_eq!(DIALOG_CONTENT_INSET, px(12.));
    assert_eq!(POPUP_VIEWPORT_MARGIN, px(8.));
    assert_eq!(DIALOG_VIEWPORT_MARGIN, px(32.));
    assert_eq!(SURFACE_BORDER_WIDTH, px(1.));
    assert_eq!(CLOSE_ICON_SIDE, px(16.));
    assert_eq!(DIALOG_EDGE_PADDING, px(11.));
}

#[test]
fn dialog_viewport_margin_is_four_times_the_popup_margin() {
    assert_eq!(DIALOG_VIEWPORT_MARGIN, POPUP_VIEWPORT_MARGIN * 4.);
}

#[test]
fn fit_to_viewport_never_grows_a_preferred_size() {
    for kind in SurfaceKind::ALL {
        for (pw, ph) in [(100., 100.), (250.5, 40.25), (1000., 1000.), (30., 800.)] {
            let fitted = kind.fit_to_viewport(size(px(pw), px(ph)), size(px(4000.), px(3000.)));
            assert!(fitted.width <= px(pw).round(), "{kind:?}");
            assert!(fitted.height <= px(ph).round(), "{kind:?}");
        }
    }
}

#[test]
fn fit_to_viewport_keeps_each_axis_independent() {
    for kind in SurfaceKind::ALL {
        let narrow = kind.fit_to_viewport(size(px(2000.), px(100.)), size(px(500.), px(1000.)));
        let short = kind.fit_to_viewport(size(px(100.), px(2000.)), size(px(1000.), px(500.)));
        assert_eq!(narrow.height, px(100.));
        assert_eq!(short.width, px(100.));

        let wide_viewport = kind.fit_to_viewport(size(px(200.), px(100.)), size(px(1000.), px(0.)));
        let tall_viewport = kind.fit_to_viewport(size(px(200.), px(100.)), size(px(0.), px(1000.)));
        assert_eq!(wide_viewport.width, px(200.));
        assert_eq!(wide_viewport.height, px(0.));
        assert_eq!(tall_viewport.width, px(0.));
        assert_eq!(tall_viewport.height, px(100.));
    }
}

#[test]
fn fit_to_viewport_handles_negative_viewport_as_zero() {
    for kind in SurfaceKind::ALL {
        let fitted = kind.fit_to_viewport(size(px(300.), px(200.)), size(px(-100.), px(-50.)));
        assert_eq!(fitted, size(px(0.), px(0.)));
    }
}

#[test]
fn fit_to_viewport_rounds_half_pixels() {
    for kind in SurfaceKind::ALL {
        let fitted = kind.fit_to_viewport(size(px(200.49), px(200.5)), size(px(5000.), px(5000.)));
        assert_eq!(fitted.width, px(200.));
        assert_eq!(fitted.height, px(201.));
    }
}

#[test]
fn every_surface_keeps_at_least_an_eight_pixel_window_margin() {
    for kind in SurfaceKind::ALL {
        assert!(kind.standard().viewport_margin >= px(8.), "{kind:?}");
    }
}

#[test]
fn dialog_is_the_only_surface_with_a_modal_elevation() {
    for kind in SurfaceKind::ALL {
        assert_eq!(
            kind.standard().elevation == ElevationIndex::ModalSurface,
            kind == SurfaceKind::Dialog
        );
    }
}

#[test]
fn glass_surface_radii_are_at_least_six_pixels() {
    for kind in SurfaceKind::ALL {
        if kind.standard().material == SurfaceMaterial::Glass {
            assert!(kind.standard().corner_radius >= px(6.), "{kind:?}");
        }
    }
}
