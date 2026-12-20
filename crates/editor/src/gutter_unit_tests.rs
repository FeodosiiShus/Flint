use crate::element::gutter_geometry::{
    GutterAreas, GutterContent, GutterGaps, annotations_area_width, icon_area_width,
    line_number_font_size, line_numbers_area_width,
};
use gpui::{Pixels, px};
use settings::{GitGutterWidth, PixelSetting};
use theme::UiDensity;

const DIGIT_ADVANCE: Pixels = px(7.2);

fn gutter(density: UiDensity, digits: usize) -> GutterContent {
    GutterContent {
        gaps: GutterGaps::for_density(density),
        leading_area_width: None,
        line_numbers_width: Some(line_numbers_area_width(DIGIT_ADVANCE * digits)),
        icons: true,
        icon_area_width: icon_area_width(true),
        folds: true,
        vcs_markers: Some(GitGutterWidth::Default),
    }
}

#[test]
fn compact_gutter_gaps_differ_from_default() {
    assert_ne!(
        GutterGaps::for_density(UiDensity::Compact),
        GutterGaps::for_density(UiDensity::Default)
    );
}

#[test]
fn comfortable_gutter_gaps_match_default() {
    assert_eq!(
        GutterGaps::for_density(UiDensity::Comfortable),
        GutterGaps::for_density(UiDensity::Default)
    );
}

#[test]
fn compact_gutter_gaps_are_stable() {
    assert_eq!(
        GutterGaps::for_density(UiDensity::Compact),
        GutterGaps::for_density(UiDensity::Compact)
    );
}

#[test]
fn gutter_with_no_content_collapses_to_default_areas() {
    let areas = GutterContent {
        gaps: GutterGaps::for_density(UiDensity::Default),
        leading_area_width: None,
        line_numbers_width: None,
        icons: false,
        icon_area_width: Pixels::ZERO,
        folds: false,
        vcs_markers: None,
    }
    .layout();
    assert_eq!(areas, GutterAreas::default());
}

#[test]
fn gutter_areas_default_is_all_zero() {
    let areas = GutterAreas::default();
    assert_eq!(areas.line_numbers_x, Pixels::ZERO);
    assert_eq!(areas.line_numbers_end, Pixels::ZERO);
    assert_eq!(areas.icon_area_x, Pixels::ZERO);
    assert_eq!(areas.fold_area_x, Pixels::ZERO);
    assert_eq!(areas.vcs_marker_x, None);
    assert_eq!(areas.width, Pixels::ZERO);
    assert_eq!(areas.text_margin, None);
}

#[test]
fn compact_gutter_with_single_digit_numbers_matches_webstorm_columns() {
    let areas = gutter(UiDensity::Compact, 1).layout();
    assert_eq!(areas.line_numbers_x, px(2.));
    assert_eq!(areas.line_numbers_end, px(16.));
    assert_eq!(areas.icon_area_x, px(18.));
    assert_eq!(areas.fold_area_x, px(36.));
    assert_eq!(areas.vcs_marker_x, Some(px(50.)));
    assert_eq!(areas.width, px(54.));
    assert_eq!(areas.text_margin, Some(px(2.)));
}

#[test]
fn compact_gutter_with_four_digit_numbers_widens_columns() {
    let areas = gutter(UiDensity::Compact, 4).layout();
    assert_eq!(areas.line_numbers_x, px(2.));
    assert_eq!(areas.line_numbers_end, px(31.));
    assert_eq!(areas.icon_area_x, px(33.));
    assert_eq!(areas.fold_area_x, px(51.));
    assert_eq!(areas.vcs_marker_x, Some(px(65.)));
    assert_eq!(areas.width, px(69.));
}

#[test]
fn compact_gutter_with_five_digit_numbers_widens_further() {
    let areas = gutter(UiDensity::Compact, 5).layout();
    assert_eq!(areas.line_numbers_end, px(38.));
    assert_eq!(areas.fold_area_x, px(58.));
    assert_eq!(areas.width, px(76.));
}

#[test]
fn default_gutter_with_single_digit_numbers_uses_default_gaps() {
    let areas = gutter(UiDensity::Default, 1).layout();
    assert_eq!(areas.line_numbers_x, px(8.));
    assert_eq!(areas.line_numbers_end, px(22.));
    assert_eq!(areas.icon_area_x, px(26.));
    assert_eq!(areas.fold_area_x, px(46.));
    assert_eq!(areas.vcs_marker_x, Some(px(60.)));
    assert_eq!(areas.width, px(64.));
}

#[test]
fn default_gutter_with_two_digit_numbers_matches_single_digit_width() {
    assert_eq!(
        gutter(UiDensity::Default, 2).layout(),
        gutter(UiDensity::Default, 1).layout()
    );
}

#[test]
fn default_gutter_with_four_digit_numbers_widens_columns() {
    let areas = gutter(UiDensity::Default, 4).layout();
    assert_eq!(areas.line_numbers_end, px(37.));
    assert_eq!(areas.icon_area_x, px(41.));
    assert_eq!(areas.fold_area_x, px(61.));
    assert_eq!(areas.vcs_marker_x, Some(px(75.)));
    assert_eq!(areas.width, px(79.));
}

#[test]
fn comfortable_density_lays_out_like_default_density() {
    assert_eq!(
        gutter(UiDensity::Comfortable, 3).layout(),
        gutter(UiDensity::Default, 3).layout()
    );
}

#[test]
fn compact_gutter_without_line_numbers_starts_at_the_icon_area() {
    let areas = GutterContent {
        line_numbers_width: None,
        ..gutter(UiDensity::Compact, 3)
    }
    .layout();
    assert_eq!(areas.line_numbers_x, Pixels::ZERO);
    assert_eq!(areas.line_numbers_end, Pixels::ZERO);
    assert_eq!(areas.icon_area_x, Pixels::ZERO);
    assert_eq!(areas.fold_area_x, px(18.));
    assert_eq!(areas.vcs_marker_x, Some(px(32.)));
    assert_eq!(areas.width, px(36.));
}

#[test]
fn default_gutter_without_line_numbers_starts_at_the_empty_annotation_area() {
    let areas = GutterContent {
        line_numbers_width: None,
        ..gutter(UiDensity::Default, 2)
    }
    .layout();
    assert_eq!(areas.line_numbers_x, px(4.));
    assert_eq!(areas.line_numbers_end, px(4.));
    assert_eq!(areas.icon_area_x, px(4.));
    assert_eq!(areas.fold_area_x, px(24.));
    assert_eq!(areas.vcs_marker_x, Some(px(38.)));
    assert_eq!(areas.width, px(42.));
}

#[test]
fn compact_gutter_with_only_line_numbers_ends_with_separator() {
    let areas = GutterContent {
        gaps: GutterGaps::for_density(UiDensity::Compact),
        leading_area_width: None,
        line_numbers_width: Some(line_numbers_area_width(DIGIT_ADVANCE * 2.0)),
        icons: false,
        icon_area_width: icon_area_width(false),
        folds: false,
        vcs_markers: None,
    }
    .layout();
    assert_eq!(areas.line_numbers_x, px(2.));
    assert_eq!(areas.line_numbers_end, px(16.));
    assert_eq!(areas.icon_area_x, px(18.));
    assert_eq!(areas.fold_area_x, px(18.));
    assert_eq!(areas.vcs_marker_x, None);
    assert_eq!(areas.width, px(19.));
}

#[test]
fn default_gutter_with_only_line_numbers_ends_with_separator() {
    let areas = GutterContent {
        gaps: GutterGaps::for_density(UiDensity::Default),
        leading_area_width: None,
        line_numbers_width: Some(line_numbers_area_width(DIGIT_ADVANCE * 2.0)),
        icons: false,
        icon_area_width: icon_area_width(false),
        folds: false,
        vcs_markers: None,
    }
    .layout();
    assert_eq!(areas.line_numbers_x, px(8.));
    assert_eq!(areas.line_numbers_end, px(22.));
    assert_eq!(areas.icon_area_x, px(26.));
    assert_eq!(areas.fold_area_x, px(26.));
    assert_eq!(areas.width, px(27.));
}

#[test]
fn gutter_leading_area_only_occupies_leading_width_plus_separator() {
    let areas = GutterContent {
        gaps: GutterGaps::for_density(UiDensity::Compact),
        leading_area_width: Some(px(40.)),
        line_numbers_width: None,
        icons: false,
        icon_area_width: Pixels::ZERO,
        folds: false,
        vcs_markers: None,
    }
    .layout();
    assert_eq!(areas.line_numbers_x, px(40.));
    assert_eq!(areas.line_numbers_end, px(40.));
    assert_eq!(areas.icon_area_x, px(40.));
    assert_eq!(areas.fold_area_x, px(40.));
    assert_eq!(areas.width, px(41.));
}

#[test]
fn gutter_leading_area_plus_line_numbers_offsets_number_column() {
    let areas = GutterContent {
        gaps: GutterGaps::for_density(UiDensity::Compact),
        leading_area_width: Some(px(40.)),
        line_numbers_width: Some(line_numbers_area_width(DIGIT_ADVANCE * 2.0)),
        icons: false,
        icon_area_width: icon_area_width(false),
        folds: false,
        vcs_markers: None,
    }
    .layout();
    assert_eq!(areas.line_numbers_x, px(42.));
    assert_eq!(areas.line_numbers_end, px(56.));
    assert_eq!(areas.icon_area_x, px(58.));
    assert_eq!(areas.fold_area_x, px(58.));
    assert_eq!(areas.width, px(59.));
}

#[test]
fn gutter_with_only_folds_advances_by_fold_area_width() {
    let areas = GutterContent {
        gaps: GutterGaps::for_density(UiDensity::Default),
        leading_area_width: None,
        line_numbers_width: None,
        icons: false,
        icon_area_width: icon_area_width(false),
        folds: true,
        vcs_markers: None,
    }
    .layout();
    assert_eq!(areas.icon_area_x, px(4.));
    assert_eq!(areas.fold_area_x, px(4.));
    assert_eq!(areas.width, px(16.));
}

#[test]
fn gutter_with_only_icons_advances_by_icon_area_and_gap() {
    let areas = GutterContent {
        gaps: GutterGaps::for_density(UiDensity::Default),
        leading_area_width: None,
        line_numbers_width: None,
        icons: true,
        icon_area_width: icon_area_width(true),
        folds: false,
        vcs_markers: None,
    }
    .layout();
    assert_eq!(areas.icon_area_x, px(4.));
    assert_eq!(areas.fold_area_x, px(24.));
    assert_eq!(areas.width, px(25.));
}

#[test]
fn gutter_with_only_vcs_markers_places_marker_after_leading_area() {
    let areas = GutterContent {
        gaps: GutterGaps::for_density(UiDensity::Default),
        leading_area_width: None,
        line_numbers_width: None,
        icons: false,
        icon_area_width: Pixels::ZERO,
        folds: false,
        vcs_markers: Some(GitGutterWidth::Default),
    }
    .layout();
    assert_eq!(areas.fold_area_x, px(4.));
    assert_eq!(areas.vcs_marker_x, Some(px(7.)));
    assert_eq!(areas.width, px(11.));
}

#[test]
fn gutter_wide_custom_vcs_marker_skips_extra_inset() {
    let areas = GutterContent {
        vcs_markers: Some(GitGutterWidth::Custom(PixelSetting(5.0))),
        ..gutter(UiDensity::Compact, 2)
    }
    .layout();
    assert_eq!(areas.vcs_marker_x, Some(px(48.)));
    assert_eq!(areas.width, px(54.));
}

#[test]
fn gutter_narrow_custom_vcs_marker_gets_extra_inset() {
    let areas = GutterContent {
        vcs_markers: Some(GitGutterWidth::Custom(PixelSetting(4.0))),
        ..gutter(UiDensity::Compact, 2)
    }
    .layout();
    assert_eq!(areas.vcs_marker_x, Some(px(50.)));
    assert_eq!(areas.width, px(54.));
    assert_eq!(areas, gutter(UiDensity::Compact, 2).layout());
}

#[test]
fn gutter_very_wide_custom_vcs_marker_expands_gutter_width() {
    let areas = GutterContent {
        vcs_markers: Some(GitGutterWidth::Custom(PixelSetting(50.0))),
        ..gutter(UiDensity::Compact, 2)
    }
    .layout();
    assert_eq!(areas.vcs_marker_x, Some(px(48.)));
    assert_eq!(areas.width, px(98.));
}

#[test]
fn gutter_zero_width_custom_vcs_marker_matches_no_markers() {
    let zero = GutterContent {
        vcs_markers: Some(GitGutterWidth::Custom(PixelSetting(0.0))),
        ..gutter(UiDensity::Compact, 2)
    }
    .layout();
    let none = GutterContent {
        vcs_markers: None,
        ..gutter(UiDensity::Compact, 2)
    }
    .layout();
    assert_eq!(zero.vcs_marker_x, None);
    assert_eq!(zero, none);
    assert_eq!(zero.width, px(48.));
}

#[test]
fn gutter_negative_custom_vcs_marker_is_hidden() {
    let areas = GutterContent {
        vcs_markers: Some(GitGutterWidth::Custom(PixelSetting(-4.0))),
        ..gutter(UiDensity::Compact, 2)
    }
    .layout();
    assert_eq!(areas.vcs_marker_x, None);
    assert_eq!(areas.width, px(48.));
}

#[test]
fn gutter_icons_enabled_with_zero_icon_width_still_adds_gap() {
    let areas = GutterContent {
        icon_area_width: Pixels::ZERO,
        ..gutter(UiDensity::Compact, 2)
    }
    .layout();
    assert_eq!(areas.icon_area_x, px(18.));
    assert_eq!(areas.fold_area_x, px(20.));
}

#[test]
fn gutter_zero_width_line_numbers_still_add_surrounding_gaps() {
    let areas = GutterContent {
        line_numbers_width: Some(Pixels::ZERO),
        ..gutter(UiDensity::Compact, 2)
    }
    .layout();
    assert_eq!(areas.line_numbers_x, px(2.));
    assert_eq!(areas.line_numbers_end, px(2.));
    assert_eq!(areas.icon_area_x, px(4.));
}

#[test]
fn line_number_font_size_is_one_pixel_smaller_than_buffer_font() {
    assert_eq!(line_number_font_size(px(14.0)), px(13.0));
    assert_eq!(line_number_font_size(px(24.0)), px(23.0));
}

#[test]
fn line_number_font_size_clamps_to_one_pixel() {
    assert_eq!(line_number_font_size(px(2.0)), px(1.0));
    assert_eq!(line_number_font_size(px(1.0)), px(1.0));
    assert_eq!(line_number_font_size(px(0.0)), px(1.0));
    assert_eq!(line_number_font_size(px(-12.0)), px(1.0));
}

#[test]
fn line_numbers_area_width_rounds_widest_number() {
    assert_eq!(line_numbers_area_width(px(21.6)), px(22.0));
    assert_eq!(line_numbers_area_width(px(28.8)), px(29.0));
    assert_eq!(line_numbers_area_width(px(35.0)), px(35.0));
}

#[test]
fn line_numbers_area_width_keeps_breakpoint_minimum() {
    assert_eq!(line_numbers_area_width(px(0.0)), px(14.0));
    assert_eq!(line_numbers_area_width(px(7.2)), px(14.0));
    assert_eq!(line_numbers_area_width(px(13.4)), px(14.0));
    assert_eq!(line_numbers_area_width(px(13.5)), px(14.0));
    assert_eq!(line_numbers_area_width(px(14.4)), px(14.0));
}

#[test]
fn annotations_area_width_adds_five_pixel_gap() {
    assert_eq!(annotations_area_width(px(0.0)), px(5.0));
    assert_eq!(annotations_area_width(px(40.0)), px(45.0));
    assert_eq!(annotations_area_width(px(100.5)), px(105.5));
}

#[test]
fn icon_area_width_is_sixteen_pixels_when_present() {
    assert_eq!(icon_area_width(true), px(16.0));
}

#[test]
fn icon_area_width_is_zero_when_absent() {
    assert_eq!(icon_area_width(false), px(0.0));
}
