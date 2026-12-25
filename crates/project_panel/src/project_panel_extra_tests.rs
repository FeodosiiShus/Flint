use super::*;
use crate::project_panel_tests::init_test;
use collections::HashMap;
use git::status::TrackedSummary;
use gpui::{TestAppContext, VisualTestContext};
use project::{Entry, EntryKind, FakeFs, GitEntry, Project, ProjectEntryId};
use serde_json::{Value, json};
use settings::{ProjectPanelSortMode, ProjectPanelSortOrder, SettingsStore};
use std::cell::Cell;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use util::path;
use util::rel_path::{RelPath, rel_path};
use workspace::MultiWorkspace;

fn id(value: usize) -> ProjectEntryId {
    ProjectEntryId::from_usize(value)
}

fn folded(ids: &[usize], depth: usize) -> FoldedAncestors {
    FoldedAncestors {
        current_ancestor_depth: depth,
        ancestors: ids.iter().map(|value| id(*value)).collect(),
    }
}

macro_rules! active_ancestor_cases {
    ($($name:ident: $ids:expr, $depth:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(folded($ids, $depth).active_ancestor(), $expected);
            }
        )*
    };
}

active_ancestor_cases! {
    active_ancestor_none_for_empty_ancestors: &[], 0, None;
    active_ancestor_none_when_depth_exceeds_single_ancestor: &[7], 1, None;
    active_ancestor_returns_second_of_two_at_depth_one: &[7, 9], 1, Some(id(9));
    active_ancestor_none_for_two_ancestors_at_depth_two: &[7, 9], 2, None;
    active_ancestor_returns_first_at_depth_zero_is_none: &[11, 12], 0, None;
    active_ancestor_returns_middle_of_five: &[1, 2, 3, 4, 5], 2, Some(id(3));
    active_ancestor_returns_last_of_five: &[1, 2, 3, 4, 5], 4, Some(id(5));
    active_ancestor_none_for_five_ancestors_at_depth_five: &[1, 2, 3, 4, 5], 5, None;
    active_ancestor_none_for_depth_ten_on_small_stack: &[21, 22], 10, None;
    active_ancestor_single_large_id: &[99_001], 1, None;
    active_ancestor_three_ancestors_depth_one: &[100, 200, 300], 1, Some(id(200));
}

macro_rules! active_index_cases {
    ($($name:ident: $ids:expr, $depth:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(folded($ids, $depth).active_index(), $expected);
            }
        )*
    };
}

active_index_cases! {
    active_index_empty_stack_is_zero: &[], 0, 0;
    active_index_single_ancestor_is_zero: &[5], 0, 0;
    active_index_two_ancestors_at_depth_zero_is_one: &[5, 6], 0, 1;
    active_index_two_ancestors_at_depth_one_is_zero: &[5, 6], 1, 0;
    active_index_two_ancestors_at_depth_five_is_zero: &[5, 6], 5, 0;
    active_index_three_ancestors_depth_zero_is_two: &[5, 6, 7], 0, 2;
    active_index_three_ancestors_depth_one_is_one: &[5, 6, 7], 1, 1;
    active_index_three_ancestors_depth_two_is_zero: &[5, 6, 7], 2, 0;
    active_index_three_ancestors_depth_three_is_zero: &[5, 6, 7], 3, 0;
    active_index_four_ancestors_depth_zero_is_three: &[5, 6, 7, 8], 0, 3;
    active_index_four_ancestors_depth_two_is_one: &[5, 6, 7, 8], 2, 1;
    active_index_four_ancestors_depth_three_is_zero: &[5, 6, 7, 8], 3, 0;
    active_index_five_ancestors_depth_zero_is_four: &[1, 2, 3, 4, 5], 0, 4;
    active_index_five_ancestors_depth_two_is_two: &[1, 2, 3, 4, 5], 2, 2;
    active_index_extreme_depth_saturates: &[1, 2, 3], usize::MAX, 0;
}

macro_rules! set_active_index_cases {
    ($($name:ident: $ids:expr, $depth:expr, $index:expr, $expected_changed:expr, $expected_depth:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let mut value = folded($ids, $depth);
                let changed = value.set_active_index($index);
                assert_eq!(changed, $expected_changed);
                assert_eq!(value.current_ancestor_depth, $expected_depth);
            }
        )*
    };
}

set_active_index_cases! {
    set_active_index_deepens_from_first_to_second: &[1, 2, 3], 0, 0, true, 2;
    set_active_index_moves_from_first_to_middle: &[1, 2, 3], 0, 1, true, 1;
    set_active_index_at_shallowest_index_is_unchanged: &[1, 2, 3], 0, 2, false, 0;
    set_active_index_no_change_at_middle: &[1, 2, 3], 1, 1, false, 1;
    set_active_index_no_change_at_deepest: &[1, 2, 3], 2, 0, false, 2;
    set_active_index_overflow_clamps_to_shallowest: &[1, 2, 3], 2, 99, true, 0;
    set_active_index_empty_stack_stays_zero: &[], 0, 5, false, 0;
    set_active_index_single_ancestor_any_index_stays_zero: &[4], 0, 0, false, 0;
    set_active_index_two_ancestors_from_zero_to_one_stays: &[4, 5], 0, 1, false, 0;
    set_active_index_two_ancestors_from_one_to_zero_stays: &[4, 5], 1, 0, false, 1;
    set_active_index_five_ancestors_middle_index_two: &[1, 2, 3, 4, 5], 4, 2, true, 2;
    set_active_index_five_ancestors_unchanged_max_index: &[1, 2, 3, 4, 5], 0, 4, false, 0;
}

macro_rules! active_component_cases {
    ($($name:ident: $ids:expr, $depth:expr, $file_name:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(
                    folded($ids, $depth).active_component($file_name),
                    $expected
                );
            }
        )*
    };
}

active_component_cases! {
    active_component_two_components_depth_zero_returns_second: &[1, 2], 0, "dir/file", Some("file".to_string());
    active_component_two_components_depth_one_returns_first: &[1, 2], 1, "dir/file", Some("dir".to_string());
    active_component_three_components_depth_zero_returns_last: &[1, 2, 3], 0, "a/b/c", Some("c".to_string());
    active_component_three_components_depth_one_returns_middle: &[1, 2, 3], 1, "a/b/c", Some("b".to_string());
    active_component_three_components_depth_two_returns_first: &[1, 2, 3], 2, "a/b/c", Some("a".to_string());
    active_component_depth_beyond_stack_clamps_to_first: &[1, 2, 3], 9, "a/b/c", Some("a".to_string());
    active_component_single_component_returns_name: &[1], 0, "only", Some("only".to_string());
    active_component_single_component_missing_second: &[1, 2], 0, "only", None;
    active_component_empty_name_returns_none: &[1, 2], 0, "", None;
    active_component_only_slash_depth_zero_returns_root: &[1], 0, "/", Some("/".to_string());
    active_component_absolute_path_depth_zero_returns_last: &[1, 2, 3, 4], 0, "/usr/bin/env", Some("env".to_string());
    active_component_absolute_path_depth_two_returns_root: &[1, 2, 3], 2, "/usr/bin/env", Some("/".to_string());
    active_component_leading_dot_component_is_kept: &[1, 2], 0, "./file", Some("file".to_string());
    active_component_dotfile_is_kept: &[1, 2], 0, ".config/settings", Some("settings".to_string());
    active_component_double_slash_is_normalized: &[1, 2], 1, "a//b", Some("a".to_string());
    active_component_unicode_component: &[1, 2], 0, "日本/語", Some("語".to_string());
}

fn metrics_compact() -> TreeRowMetrics {
    TreeRowMetrics::for_density(UiDensity::Compact)
}

fn metrics_default() -> TreeRowMetrics {
    TreeRowMetrics::for_density(UiDensity::Default)
}

fn metrics_comfortable() -> TreeRowMetrics {
    TreeRowMetrics::for_density(UiDensity::Comfortable)
}

macro_rules! control_left_cases {
    ($($name:ident: $density:expr, $indent:expr, $depth:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let metrics = TreeRowMetrics::for_density($density);
                assert_eq!(metrics.control_left(px($indent), $depth), px($expected));
            }
        )*
    };
}

control_left_cases! {
    control_left_compact_depth_four_with_ten_px_indent: UiDensity::Compact, 10., 4, 48.;
    control_left_compact_depth_five_with_zero_indent: UiDensity::Compact, 0., 5, 8.;
    control_left_compact_depth_two_with_fractional_indent: UiDensity::Compact, 12.5, 2, 33.;
    control_left_default_depth_three_with_twelve_px_indent: UiDensity::Default, 12., 3, 48.;
    control_left_default_depth_four_with_twelve_px_indent: UiDensity::Default, 12., 4, 60.;
    control_left_default_depth_five_with_six_px_indent: UiDensity::Default, 6., 5, 42.;
    control_left_comfortable_depth_zero_with_eight_px_indent: UiDensity::Comfortable, 8., 0, 12.;
    control_left_comfortable_depth_one_with_eight_px_indent: UiDensity::Comfortable, 8., 1, 20.;
    control_left_comfortable_depth_two_with_eight_px_indent: UiDensity::Comfortable, 8., 2, 28.;
    control_left_comfortable_depth_three_with_sixteen_px_indent: UiDensity::Comfortable, 16., 3, 60.;
    control_left_default_depth_zero_with_zero_indent: UiDensity::Default, 0., 0, 12.;
    control_left_default_depth_one_with_zero_indent: UiDensity::Default, 0., 1, 12.;
    control_left_compact_depth_ten_with_ten_px_indent: UiDensity::Compact, 10., 10, 108.;
}

macro_rules! entry_height_cases {
    ($($name:ident: $density:expr, $spacing:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let metrics = TreeRowMetrics::for_density($density);
                assert_eq!(metrics.entry_height($spacing), px($expected));
            }
        )*
    };
}

entry_height_cases! {
    comfortable_density_comfortable_spacing_height_is_24: UiDensity::Comfortable, ProjectPanelEntrySpacing::Comfortable, 24.;
    comfortable_density_standard_spacing_height_is_22: UiDensity::Comfortable, ProjectPanelEntrySpacing::Standard, 22.;
    compact_density_comfortable_spacing_is_unreduced: UiDensity::Compact, ProjectPanelEntrySpacing::Comfortable, 22.;
    compact_density_standard_spacing_reduces_by_two: UiDensity::Compact, ProjectPanelEntrySpacing::Standard, 20.;
    default_density_comfortable_spacing_matches_row_height: UiDensity::Default, ProjectPanelEntrySpacing::Comfortable, 24.;
    default_density_standard_spacing_matches_22: UiDensity::Default, ProjectPanelEntrySpacing::Standard, 22.;
}

macro_rules! control_to_renderer_cases {
    ($($name:ident: $indent:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(TreeRowMetrics::control_to_renderer(px($indent)), px($expected));
            }
        )*
    };
}

control_to_renderer_cases! {
    renderer_clamps_negative_indent_to_minimum: -5., 18.;
    renderer_clamps_one_px_indent: 1., 18.;
    renderer_clamps_fractional_indent: 17.5, 18.;
    renderer_equals_minimum_at_eighteen: 18., 18.;
    renderer_keeps_nineteen: 19., 19.;
    renderer_keeps_twenty_four: 24., 24.;
    renderer_keeps_forty_eight: 48., 48.;
    renderer_keeps_hundred_eighty: 180., 180.;
}

macro_rules! control_to_content_gap_cases {
    ($($name:ident: $indent:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(
                    TreeRowMetrics::control_to_content_gap(px($indent)),
                    px($expected)
                );
            }
        )*
    };
}

control_to_content_gap_cases! {
    content_gap_clamps_negative_indent_to_five: -4., 5.;
    content_gap_at_four_px_indent_is_five: 4., 5.;
    content_gap_at_minimum_indent_is_five: 18., 5.;
    content_gap_at_twenty_px_indent_is_seven: 20., 7.;
    content_gap_at_twenty_four_px_indent_is_eleven: 24., 11.;
    content_gap_at_forty_eight_px_indent_is_thirty_five: 48., 35.;
}

macro_rules! selection_left_cases {
    ($($name:ident: $density:expr, $indent:expr, $depth:expr, $chevron:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let metrics = TreeRowMetrics::for_density($density);
                assert_eq!(
                    metrics.selection_left(px($indent), $depth, $chevron),
                    px($expected)
                );
            }
        )*
    };
}

selection_left_cases! {
    selection_left_compact_depth_zero_with_zero_indent_no_chevron: UiDensity::Compact, 0., 0, false, 8.;
    selection_left_compact_depth_zero_with_zero_indent_with_chevron: UiDensity::Compact, 0., 0, true, 12.;
    selection_left_compact_depth_one_with_four_px_indent_no_chevron: UiDensity::Compact, 4., 1, false, 12.;
    selection_left_compact_depth_two_with_two_px_indent_no_chevron: UiDensity::Compact, 2., 2, false, 12.;
    selection_left_compact_depth_two_with_two_px_indent_with_chevron: UiDensity::Compact, 2., 2, true, 12.;
    selection_left_compact_depth_one_with_eight_px_indent_no_chevron: UiDensity::Compact, 8., 1, false, 12.;
    selection_left_default_depth_zero_with_zero_indent_no_chevron: UiDensity::Default, 0., 0, false, 12.;
    selection_left_default_depth_zero_with_zero_indent_with_chevron: UiDensity::Default, 0., 0, true, 12.;
    selection_left_default_depth_one_with_four_px_indent_no_chevron: UiDensity::Default, 4., 1, false, 12.;
    selection_left_default_depth_one_with_four_px_indent_with_chevron: UiDensity::Default, 4., 1, true, 12.;
    selection_left_comfortable_depth_zero_with_zero_indent_no_chevron: UiDensity::Comfortable, 0., 0, false, 12.;
    selection_left_comfortable_depth_zero_with_zero_indent_with_chevron: UiDensity::Comfortable, 0., 0, true, 12.;
    selection_left_comfortable_depth_two_with_eight_px_indent_no_chevron: UiDensity::Comfortable, 8., 2, false, 12.;
    selection_left_comfortable_depth_three_with_negative_indent: UiDensity::Comfortable, -2., 3, true, 12.;
    selection_left_default_depth_ten_with_large_indent_clamps: UiDensity::Default, 40., 10, false, 12.;
    selection_left_compact_depth_five_with_zero_indent_chevron_clamps: UiDensity::Compact, 0., 5, true, 12.;
}

#[test]
fn guide_left_compact_is_sixteen() {
    assert_eq!(metrics_compact().guide_left(), px(16.));
}

#[test]
fn guide_left_default_is_twenty() {
    assert_eq!(metrics_default().guide_left(), px(20.));
}

#[test]
fn guide_left_comfortable_is_twenty() {
    assert_eq!(metrics_comfortable().guide_left(), px(20.));
}

#[test]
fn guide_left_matches_half_icon_past_inset_for_compact() {
    let metrics = metrics_compact();
    assert_eq!(
        metrics.guide_left(),
        metrics.inset_left + TREE_ICON_SIZE / 2.
    );
}

#[test]
fn guide_left_matches_half_icon_past_inset_for_default() {
    let metrics = metrics_default();
    assert_eq!(
        metrics.guide_left(),
        metrics.inset_left + TREE_ICON_SIZE / 2.
    );
}

#[test]
fn guide_left_matches_half_icon_past_inset_for_comfortable() {
    let metrics = metrics_comfortable();
    assert_eq!(
        metrics.guide_left(),
        metrics.inset_left + TREE_ICON_SIZE / 2.
    );
}

#[test]
fn end_slot_padding_compact_is_eight() {
    assert_eq!(metrics_compact().end_slot_padding(), px(8.));
}

#[test]
fn end_slot_padding_default_is_four() {
    assert_eq!(metrics_default().end_slot_padding(), px(4.));
}

#[test]
fn end_slot_padding_comfortable_is_four() {
    assert_eq!(metrics_comfortable().end_slot_padding(), px(4.));
}

#[test]
fn entry_height_for_standard_spacing_is_always_two_pixels_less_than_comfortable() {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        let metrics = TreeRowMetrics::for_density(density);
        let comfortable = metrics.entry_height(ProjectPanelEntrySpacing::Comfortable);
        let standard = metrics.entry_height(ProjectPanelEntrySpacing::Standard);
        assert_eq!(comfortable - standard, TREE_STANDARD_SPACING_REDUCTION);
    }
}

#[test]
fn selection_left_never_exceeds_selection_inset_for_negative_and_positive_indents() {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        let metrics = TreeRowMetrics::for_density(density);
        for indent in [-8., 0., 4., 16., 18., 24., 40.] {
            for depth in 0..5 {
                for chevron in [false, true] {
                    assert!(
                        metrics.selection_left(px(indent), depth, chevron) <= TREE_SELECTION_INSET
                    );
                }
            }
        }
    }
}

macro_rules! diagnostic_count_error_cases {
    ($($name:ident: $errors:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let count = DiagnosticCount {
                    error_count: $errors,
                    warning_count: 0,
                };
                assert_eq!(count.capped_error_count(), $expected);
            }
        )*
    };
}

diagnostic_count_error_cases! {
    diagnostic_error_count_two_formats_two: 2, "2";
    diagnostic_error_count_eleven_formats_eleven: 11, "11";
    diagnostic_error_count_twenty_formats_twenty: 20, "20";
    diagnostic_error_count_fifty_five_formats_fifty_five: 55, "55";
    diagnostic_error_count_seventy_three_formats_seventy_three: 73, "73";
    diagnostic_error_count_ninety_nine_formats_ninety_nine: 99, "99";
    diagnostic_error_count_ninety_nine_plus_one_formats_99_plus: 100, "99+";
    diagnostic_error_count_one_hundred_fifty_formats_99_plus: 150, "99+";
    diagnostic_error_count_thousand_formats_99_plus: 1000, "99+";
}

macro_rules! diagnostic_count_warning_cases {
    ($($name:ident: $warnings:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let count = DiagnosticCount {
                    error_count: 0,
                    warning_count: $warnings,
                };
                assert_eq!(count.capped_warning_count(), $expected);
            }
        )*
    };
}

diagnostic_count_warning_cases! {
    diagnostic_warning_count_three_formats_three: 3, "3";
    diagnostic_warning_count_twelve_formats_twelve: 12, "12";
    diagnostic_warning_count_twenty_five_formats_twenty_five: 25, "25";
    diagnostic_warning_count_sixty_formats_sixty: 60, "60";
    diagnostic_warning_count_eighty_eight_formats_eighty_eight: 88, "88";
    diagnostic_warning_count_ninety_nine_formats_ninety_nine: 99, "99";
    diagnostic_warning_count_hundred_formats_99_plus: 100, "99+";
    diagnostic_warning_count_two_hundred_formats_99_plus: 200, "99+";
}

#[test]
fn diagnostic_count_caps_error_and_warning_independently() {
    let count = DiagnosticCount {
        error_count: 120,
        warning_count: 42,
    };
    assert_eq!(count.capped_error_count(), "99+");
    assert_eq!(count.capped_warning_count(), "42");
}

#[test]
fn diagnostic_count_caps_warning_and_leaves_error_uncapped_digit() {
    let count = DiagnosticCount {
        error_count: 8,
        warning_count: 101,
    };
    assert_eq!(count.capped_error_count(), "8");
    assert_eq!(count.capped_warning_count(), "99+");
}

macro_rules! inactive_selection_cases {
    ($($name:ident: $element:expr, $panel:expr, $selection:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(
                    inactive_selection_color($element, $panel, $selection),
                    $expected
                );
            }
        )*
    };
}

inactive_selection_cases! {
    inactive_selection_transparent_zero_alpha_falls_back: hsla(0., 0., 0., 0.), hsla(0.2, 0.3, 0.4, 1.), hsla(0.6, 0.8, 0.5, 1.), hsla(0.6, 0.8, 0.5, 1.).grayscale().opacity(INACTIVE_SELECTION_FALLBACK_OPACITY);
    inactive_selection_matching_panel_falls_back: hsla(0.1, 0.2, 0.3, 1.), hsla(0.1, 0.2, 0.3, 1.), hsla(0.3, 0.4, 0.5, 0.8), hsla(0.3, 0.4, 0.5, 0.8).grayscale().opacity(INACTIVE_SELECTION_FALLBACK_OPACITY);
    inactive_selection_matching_panel_with_low_alpha_falls_back: hsla(0.4, 0.5, 0.6, 0.25), hsla(0.4, 0.5, 0.6, 0.25), hsla(0.8, 0.2, 0.2, 1.), hsla(0.8, 0.2, 0.2, 1.).grayscale().opacity(INACTIVE_SELECTION_FALLBACK_OPACITY);
    inactive_selection_different_element_keeps_element_color: hsla(0.15, 0.25, 0.35, 1.), hsla(0.2, 0.3, 0.4, 1.), hsla(0.6, 0.7, 0.8, 1.), hsla(0.15, 0.25, 0.35, 1.);
    inactive_selection_different_alpha_element_kept: hsla(0.2, 0.3, 0.4, 0.9), hsla(0.2, 0.3, 0.4, 1.), hsla(0.6, 0.7, 0.8, 1.), hsla(0.2, 0.3, 0.4, 0.9);
    inactive_selection_different_lightness_kept: hsla(0.2, 0.3, 0.5, 1.), hsla(0.2, 0.3, 0.4, 1.), hsla(0.6, 0.7, 0.8, 1.), hsla(0.2, 0.3, 0.5, 1.);
    inactive_selection_preserves_selection_when_element_opaque_and_distinct: hsla(0.9, 0.1, 0.1, 1.), hsla(0.1, 0.1, 0.1, 1.), hsla(0.5, 0.5, 0.5, 1.), hsla(0.9, 0.1, 0.1, 1.);
}

#[test]
fn inactive_selection_fallback_is_gray_and_faded() {
    let selection = hsla(0.55, 0.9, 0.65, 1.);
    let result = inactive_selection_color(
        gpui::transparent_black(),
        hsla(0.1, 0.1, 0.1, 1.),
        selection,
    );
    assert_eq!(result.s, 0.);
    assert_eq!(result.a, INACTIVE_SELECTION_FALLBACK_OPACITY);
}

#[test]
fn inactive_selection_fallback_preserves_lightness() {
    let selection = hsla(0.55, 0.9, 0.65, 1.);
    let result = inactive_selection_color(
        gpui::transparent_black(),
        hsla(0.1, 0.1, 0.1, 1.),
        selection,
    );
    assert_eq!(result.l, selection.l);
}

#[test]
fn inactive_selection_distinguishes_transparent_from_equal_panel() {
    let panel = hsla(0.2, 0.3, 0.4, 1.);
    let selection = hsla(0.6, 0.8, 0.5, 1.);
    let transparent = inactive_selection_color(gpui::transparent_black(), panel, selection);
    let matching = inactive_selection_color(panel, panel, selection);
    assert_eq!(transparent, matching);
}

fn sample_item_colors() -> ItemColors {
    ItemColors {
        default: hsla(0.01, 0.11, 0.21, 1.),
        hover: hsla(0.02, 0.12, 0.22, 1.),
        drag_over: hsla(0.03, 0.13, 0.23, 1.),
        marked: hsla(0.04, 0.14, 0.24, 1.),
        marked_inactive: hsla(0.05, 0.15, 0.25, 1.),
        focused: hsla(0.06, 0.16, 0.26, 1.),
    }
}

macro_rules! drag_pill_cases {
    ($($name:ident: $marked:expr, $focused:expr, $border:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let colors = sample_item_colors();
                let border = $border.then_some(colors.focused);
                let pill = selection_pill_colors(&colors, $marked, true, $focused, border);
                assert_eq!(pill.background, colors.drag_over);
                assert_eq!(pill.hover_background, colors.drag_over);
                assert_eq!(pill.border, gpui::transparent_black());
            }
        )*
    };
}

drag_pill_cases! {
    drag_pill_unmarked_unfocused_no_border: false, false, false;
    drag_pill_unmarked_unfocused_with_border: false, false, true;
    drag_pill_unmarked_focused_no_border: false, true, false;
    drag_pill_unmarked_focused_with_border: false, true, true;
    drag_pill_marked_unfocused_no_border: true, false, false;
    drag_pill_marked_unfocused_with_border: true, false, true;
    drag_pill_marked_focused_no_border: true, true, false;
    drag_pill_marked_focused_with_border: true, true, true;
}

macro_rules! unmarked_pill_cases {
    ($($name:ident: $focused:expr, $border:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let colors = sample_item_colors();
                let border = $border.then_some(colors.focused);
                let pill = selection_pill_colors(&colors, false, false, $focused, border);
                assert_eq!(pill.background, gpui::transparent_black());
                assert_eq!(pill.hover_background, colors.hover);
                assert_eq!(
                    pill.border,
                    if $border {
                        colors.focused
                    } else {
                        gpui::transparent_black()
                    }
                );
            }
        )*
    };
}

unmarked_pill_cases! {
    unmarked_pill_unfocused_without_border: false, false;
    unmarked_pill_unfocused_with_border: false, true;
    unmarked_pill_focused_without_border: true, false;
    unmarked_pill_focused_with_border: true, true;
}

macro_rules! marked_pill_cases {
    ($($name:ident: $focused:expr, $border:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let colors = sample_item_colors();
                let border = $border.then_some(colors.focused);
                let pill = selection_pill_colors(&colors, true, false, $focused, border);
                let expected_background = if $focused {
                    colors.marked
                } else {
                    colors.marked_inactive
                };
                assert_eq!(pill.background, expected_background);
                assert_eq!(pill.hover_background, expected_background);
                assert_eq!(
                    pill.border,
                    if $border {
                        colors.focused
                    } else {
                        gpui::transparent_black()
                    }
                );
            }
        )*
    };
}

marked_pill_cases! {
    marked_pill_unfocused_without_border: false, false;
    marked_pill_unfocused_with_border: false, true;
    marked_pill_focused_without_border: true, false;
    marked_pill_focused_with_border: true, true;
}

macro_rules! exclusion_cases {
    ($($name:ident: $initial:expr, $directory:expr, $excluded:expr, $expected_return:expr, $expected_list:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let mut directories: Vec<String> =
                    $initial.iter().map(|entry| entry.to_string()).collect();
                assert_eq!(
                    set_ide_directory_exclusion(&mut directories, $directory, $excluded),
                    $expected_return
                );
                let expected: Vec<String> =
                    $expected_list.iter().map(|entry| entry.to_string()).collect();
                assert_eq!(directories, expected);
            }
        )*
    };
}

exclusion_cases! {
    exclusion_add_to_empty_list: &[] as &[&str], "build", true, false, &["build"];
    exclusion_add_different_case_is_distinct: &["build"], "Build", true, false, &["build", "Build"];
    exclusion_add_same_twice_moves_single_copy_to_end: &["build", "target", "dist"], "build", true, true, &["target", "dist", "build"];
    exclusion_add_existing_entry_does_not_duplicate: &["build", "build", "target"], "build", true, true, &["target", "build"];
    exclusion_remove_first_keeps_remaining_order: &["one", "two", "three"], "one", false, true, &["two", "three"];
    exclusion_remove_middle_keeps_remaining_order: &["one", "two", "three"], "two", false, true, &["one", "three"];
    exclusion_remove_last_keeps_remaining_order: &["one", "two", "three"], "three", false, true, &["one", "two"];
    exclusion_remove_duplicate_entries_removes_all: &["one", "two", "one"], "one", false, true, &["two"];
    exclusion_remove_missing_entry_is_noop: &["one", "two"], "three", false, false, &["one", "two"];
    exclusion_remove_case_mismatch_is_noop: &["target"], "Target", false, false, &["target"];
    exclusion_empty_name_can_be_added_and_removed: &[] as &[&str], "", true, false, &[""];
    exclusion_unicode_directory_name_is_preserved: &["日本語"], "日本語", false, true, &[] as &[&str];
    exclusion_directory_path_with_slash_matches_exact: &["src/build"], "src/build", false, true, &[] as &[&str];
    exclusion_directory_name_with_trailing_space_kept: &[] as &[&str], "dist ", true, false, &["dist "];
}

macro_rules! item_width_cases {
    ($($name:ident: $depth:expr, $chars:expr, $symlink:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(item_width_estimate($depth, $chars, $symlink), $expected);
            }
        )*
    };
}

item_width_cases! {
    item_width_single_char_at_root: 0, 1, false, 1;
    item_width_single_char_at_root_symlink: 0, 1, true, 3;
    item_width_two_chars_at_root: 0, 2, false, 2;
    item_width_empty_name_at_depth_one: 1, 0, false, 2;
    item_width_empty_name_at_depth_one_symlink: 1, 0, true, 4;
    item_width_empty_name_at_depth_two: 2, 0, false, 4;
    item_width_three_chars_at_depth_one: 1, 3, false, 5;
    item_width_three_chars_at_depth_one_symlink: 1, 3, true, 7;
    item_width_five_chars_at_depth_two: 2, 5, false, 9;
    item_width_five_chars_at_depth_two_symlink: 2, 5, true, 11;
    item_width_seven_chars_at_depth_three: 3, 7, false, 13;
    item_width_seven_chars_at_depth_three_symlink: 3, 7, true, 15;
    item_width_nine_chars_at_depth_four: 4, 9, false, 17;
    item_width_nine_chars_at_depth_four_symlink: 4, 9, true, 19;
    item_width_twelve_chars_at_depth_five: 5, 12, false, 22;
    item_width_twelve_chars_at_depth_five_symlink: 5, 12, true, 24;
}

#[test]
fn clipboard_copied_empty_set_is_not_cut() {
    assert!(!ClipboardEntry::Copied(BTreeSet::new()).is_cut());
}

#[test]
fn clipboard_cut_single_entry_is_cut() {
    let entry = ClipboardEntry::Cut(BTreeSet::from([SelectedEntry {
        worktree_id: WorktreeId::from_usize(2),
        entry_id: id(5),
    }]));
    assert!(entry.is_cut());
    assert_eq!(entry.items().len(), 1);
}

#[test]
fn clipboard_copied_into_copy_keeps_multiple_entries() {
    let items = BTreeSet::from([
        SelectedEntry {
            worktree_id: WorktreeId::from_usize(1),
            entry_id: id(1),
        },
        SelectedEntry {
            worktree_id: WorktreeId::from_usize(1),
            entry_id: id(2),
        },
    ]);
    let copied = ClipboardEntry::Copied(items.clone()).into_copy_entry();
    assert!(!copied.is_cut());
    assert_eq!(copied.items(), &items);
}

#[test]
fn clipboard_cut_into_copy_converts_flag_and_keeps_multiple_entries() {
    let items = BTreeSet::from([
        SelectedEntry {
            worktree_id: WorktreeId::from_usize(3),
            entry_id: id(7),
        },
        SelectedEntry {
            worktree_id: WorktreeId::from_usize(4),
            entry_id: id(8),
        },
    ]);
    let copied = ClipboardEntry::Cut(items.clone()).into_copy_entry();
    assert!(!copied.is_cut());
    assert_eq!(copied.items(), &items);
}

fn edit_state(leaf_entry_id: Option<ProjectEntryId>) -> EditState {
    EditState {
        worktree_id: WorktreeId::from_usize(1),
        entry_id: id(2),
        leaf_entry_id,
        is_dir: false,
        depth: 3,
        processing_filename: None,
        previously_focused: None,
        validation_state: ValidationState::None,
        temporarily_unfolded: None,
    }
}

#[test]
fn edit_state_without_leaf_is_new_even_for_directory() {
    let mut state = edit_state(None);
    state.is_dir = true;
    assert!(state.is_new_entry());
}

#[test]
fn edit_state_with_leaf_is_not_new_even_when_processing_filename_present() {
    let mut state = edit_state(Some(id(9)));
    state.processing_filename = Some(Arc::from(RelPath::from_unix_str("renamed.txt").unwrap()));
    assert!(!state.is_new_entry());
}

#[test]
fn edit_state_validation_warning_does_not_change_new_status() {
    let mut state = edit_state(None);
    state.validation_state = ValidationState::Warning("warn".to_string());
    assert!(state.is_new_entry());
}

#[test]
fn edit_state_validation_error_does_not_change_existing_status() {
    let mut state = edit_state(Some(id(3)));
    state.validation_state = ValidationState::Error("err".to_string());
    assert!(!state.is_new_entry());
}

fn state_with(
    unfolded: &[usize],
    expanded_dir_ids: HashMap<WorktreeId, Vec<ProjectEntryId>>,
    edit_state: Option<EditState>,
) -> State {
    let mut ancestors = HashMap::default();
    ancestors.insert(id(20), folded(&[1, 2], 1));
    State {
        last_worktree_root_id: Some(id(1)),
        ancestors,
        visible_entries: vec![VisibleEntriesForWorktree::new(
            WorktreeId::from_usize(1),
            Vec::new(),
        )],
        max_width_item_index: Some(4),
        edit_state,
        temporarily_unfolded_pending_state: Some(TemporaryUnfoldedPendingState {
            previously_focused_leaf_entry: SelectedEntry {
                worktree_id: WorktreeId::from_usize(1),
                entry_id: id(3),
            },
            temporarily_unfolded_active_entry_id: id(4),
        }),
        unfolded_dir_ids: unfolded.iter().map(|value| id(*value)).collect(),
        expanded_dir_ids,
    }
}

#[test]
fn state_is_unfolded_true_when_id_in_unfolded_dirs() {
    let state = state_with(&[10, 11], HashMap::default(), None);
    assert!(state.is_unfolded(&id(10)));
    assert!(state.is_unfolded(&id(11)));
}

#[test]
fn state_is_unfolded_false_for_missing_id() {
    let state = state_with(&[10], HashMap::default(), None);
    assert!(!state.is_unfolded(&id(12)));
}

#[test]
fn state_is_unfolded_true_when_matches_edit_temporary_unfold() {
    let mut edit = edit_state(None);
    edit.temporarily_unfolded = Some(id(30));
    let state = state_with(&[], HashMap::default(), Some(edit));
    assert!(state.is_unfolded(&id(30)));
}

#[test]
fn state_is_unfolded_false_for_other_edit_temporary_unfold() {
    let mut edit = edit_state(None);
    edit.temporarily_unfolded = Some(id(30));
    let state = state_with(&[], HashMap::default(), Some(edit));
    assert!(!state.is_unfolded(&id(31)));
}

#[test]
fn state_is_unfolded_combines_unfolded_ids_and_edit_temporary() {
    let mut edit = edit_state(None);
    edit.temporarily_unfolded = Some(id(30));
    let state = state_with(&[10], HashMap::default(), Some(edit));
    assert!(state.is_unfolded(&id(10)));
    assert!(state.is_unfolded(&id(30)));
    assert!(!state.is_unfolded(&id(40)));
}

#[test]
fn state_derive_resets_transient_visible_state() {
    let mut edit = edit_state(Some(id(3)));
    edit.entry_id = id(5);
    let mut expanded = HashMap::default();
    expanded.insert(WorktreeId::from_usize(1), vec![id(10), id(11)]);
    let old = state_with(&[10, 20], expanded, Some(edit));
    let derived = State::derive(&old);
    assert_eq!(derived.last_worktree_root_id, None);
    assert!(derived.ancestors.is_empty());
    assert!(derived.visible_entries.is_empty());
    assert_eq!(derived.max_width_item_index, None);
    assert!(derived.temporarily_unfolded_pending_state.is_none());
}

#[test]
fn state_derive_copies_unfolded_directory_ids() {
    let old = state_with(&[1, 2, 3], HashMap::default(), None);
    let derived = State::derive(&old);
    assert_eq!(derived.unfolded_dir_ids.len(), 3);
    assert!(derived.unfolded_dir_ids.contains(&id(1)));
    assert!(derived.unfolded_dir_ids.contains(&id(3)));
}

#[test]
fn state_derive_copies_expanded_directory_ids() {
    let mut expanded = HashMap::default();
    expanded.insert(WorktreeId::from_usize(2), vec![id(9), id(8)]);
    let old = state_with(&[], expanded, None);
    let derived = State::derive(&old);
    assert_eq!(
        derived.expanded_dir_ids.get(&WorktreeId::from_usize(2)),
        Some(&vec![id(9), id(8)])
    );
}

#[test]
fn state_derive_copies_edit_state_by_value_fields() {
    let mut edit = edit_state(Some(id(3)));
    edit.entry_id = id(5);
    edit.depth = 7;
    let old = state_with(&[], HashMap::default(), Some(edit));
    let derived = State::derive(&old);
    let copied = derived.edit_state.expect("edit state copied");
    assert_eq!(copied.entry_id, id(5));
    assert_eq!(copied.leaf_entry_id, Some(id(3)));
    assert_eq!(copied.depth, 7);
}

fn status_summary(
    untracked: usize,
    conflict: usize,
    worktree: TrackedSummary,
    index: TrackedSummary,
) -> GitSummary {
    GitSummary {
        index,
        worktree,
        conflict,
        untracked,
        count: untracked + conflict + worktree.added + worktree.modified + worktree.deleted,
    }
}

macro_rules! git_indicator_cases {
    ($($name:ident: $status:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(git_status_indicator($status), $expected);
            }
        )*
    };
}

git_indicator_cases! {
    git_indicator_empty_is_none: GitSummary::UNCHANGED, None;
    git_indicator_conflict_only: status_summary(0, 1, TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED), Some(("!", Color::Conflict));
    git_indicator_untracked_only: status_summary(1, 0, TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED), Some(("U", Color::Created));
    git_indicator_worktree_added_is_none: status_summary(0, 0, TrackedSummary::ADDED, TrackedSummary::UNCHANGED), None;
    git_indicator_worktree_modified: status_summary(0, 0, TrackedSummary::MODIFIED, TrackedSummary::UNCHANGED), Some(("M", Color::Modified));
    git_indicator_worktree_deleted: status_summary(0, 0, TrackedSummary::DELETED, TrackedSummary::UNCHANGED), Some(("D", Color::Deleted));
    git_indicator_index_added: status_summary(0, 0, TrackedSummary::UNCHANGED, TrackedSummary::ADDED), Some(("A", Color::Created));
    git_indicator_index_modified: status_summary(0, 0, TrackedSummary::UNCHANGED, TrackedSummary::MODIFIED), Some(("M", Color::Modified));
    git_indicator_index_deleted: status_summary(0, 0, TrackedSummary::UNCHANGED, TrackedSummary::DELETED), Some(("D", Color::Deleted));
    git_indicator_conflict_beats_untracked: status_summary(2, 2, TrackedSummary::MODIFIED, TrackedSummary::ADDED), Some(("!", Color::Conflict));
    git_indicator_untracked_beats_worktree_deleted: status_summary(1, 0, TrackedSummary::DELETED, TrackedSummary::ADDED), Some(("U", Color::Created));
    git_indicator_worktree_deleted_beats_modified: status_summary(0, 0, TrackedSummary { added: 1, modified: 3, deleted: 1 }, TrackedSummary::ADDED), Some(("D", Color::Deleted));
    git_indicator_worktree_modified_beats_index_deleted: status_summary(0, 0, TrackedSummary::MODIFIED, TrackedSummary::DELETED), Some(("M", Color::Modified));
    git_indicator_index_deleted_beats_index_modified: status_summary(0, 0, TrackedSummary::UNCHANGED, TrackedSummary { added: 1, modified: 2, deleted: 1 }), Some(("D", Color::Deleted));
    git_indicator_index_modified_beats_index_added: status_summary(0, 0, TrackedSummary::UNCHANGED, TrackedSummary { added: 3, modified: 1, deleted: 0 }), Some(("M", Color::Modified));
    git_indicator_worktree_deleted_ignores_index_added: status_summary(0, 0, TrackedSummary::DELETED, TrackedSummary::ADDED), Some(("D", Color::Deleted));
}

fn sort_entry(path: &str, kind: EntryKind) -> Entry {
    Entry {
        id: ProjectEntryId::from_usize(0),
        kind,
        path: Arc::from(RelPath::from_unix_str(path).unwrap()),
        inode: 0,
        mtime: None,
        canonical_path: None,
        is_ignored: false,
        is_hidden: false,
        is_always_included: false,
        is_external: false,
        is_private: false,
        size: 0,
        char_bag: Default::default(),
        is_fifo: false,
        read_error: None,
    }
}

fn sorted_paths(
    items: &[(&str, EntryKind)],
    mode: ProjectPanelSortMode,
    order: ProjectPanelSortOrder,
) -> Vec<String> {
    let mut entries: Vec<GitEntry> = items
        .iter()
        .map(|(path, kind)| GitEntry {
            entry: sort_entry(path, *kind),
            git_summary: Default::default(),
        })
        .collect();
    sort_worktree_entries(&mut entries, mode, order);
    entries
        .iter()
        .map(|entry| entry.path.as_unix_str().to_string())
        .collect()
}

macro_rules! compare_cases {
    ($($name:ident: $left:expr, $left_is_file:expr, $right:expr, $right_is_file:expr, $mode:expr, $order:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let left = sort_entry($left, if $left_is_file { EntryKind::File } else { EntryKind::Dir });
                let right = sort_entry($right, if $right_is_file { EntryKind::File } else { EntryKind::Dir });
                assert_eq!(
                    cmp_worktree_entries(&left, &right, &$mode, &$order),
                    $expected
                );
            }
        )*
    };
}

compare_cases! {
    compare_directories_first_dir_before_file: "zdir", false, "afile", true, ProjectPanelSortMode::DirectoriesFirst, ProjectPanelSortOrder::Default, Ordering::Less;
    compare_directories_first_file_after_dir: "afile", true, "zdir", false, ProjectPanelSortMode::DirectoriesFirst, ProjectPanelSortOrder::Default, Ordering::Greater;
    compare_files_first_file_before_dir: "zfile", true, "adir", false, ProjectPanelSortMode::FilesFirst, ProjectPanelSortOrder::Default, Ordering::Less;
    compare_files_first_dir_after_file: "adir", false, "zfile", true, ProjectPanelSortMode::FilesFirst, ProjectPanelSortOrder::Default, Ordering::Greater;
    compare_mixed_dir_before_same_named_file: "name", false, "name", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Default, Ordering::Less;
    compare_mixed_file_after_same_named_dir: "name", true, "name", false, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Default, Ordering::Greater;
    compare_default_case_insensitive_name_order: "alpha", true, "Beta", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Default, Ordering::Less;
    compare_default_prefers_lowercase_on_tie: "alpha", true, "Alpha", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Default, Ordering::Less;
    compare_default_prefers_uppercase_after_lowercase: "Alpha", true, "alpha", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Default, Ordering::Greater;
    compare_default_natural_numbers_2_before_10: "file2", true, "file10", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Default, Ordering::Less;
    compare_unicode_number_10_before_2: "file10", true, "file2", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Unicode, Ordering::Less;
    compare_upper_groups_uppercase_before_lowercase: "Zed", true, "apple", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Upper, Ordering::Less;
    compare_upper_groups_lowercase_after_uppercase: "apple", true, "Zed", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Upper, Ordering::Greater;
    compare_lower_groups_lowercase_before_uppercase: "apple", true, "Zed", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Lower, Ordering::Less;
    compare_lower_groups_uppercase_after_lowercase: "Zed", true, "apple", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Lower, Ordering::Greater;
    compare_upper_dotfile_sorts_before_uppercase: ".hidden", true, "Alpha", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Upper, Ordering::Less;
    compare_lower_dotfile_sorts_before_lowercase: ".hidden", true, "alpha", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Lower, Ordering::Less;
    compare_unicode_uppercase_ascii_before_lowercase: "Z", true, "a", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Unicode, Ordering::Less;
    compare_unicode_accented_after_ascii: "é", true, "z", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Unicode, Ordering::Greater;
    compare_default_extension_ignored_case_shortcut_same_stem: "a.txt", true, "a.rs", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Default, Ordering::Greater;
    compare_unicode_extension_compared_after_equal_stem: "a.rs", true, "a.txt", true, ProjectPanelSortMode::Mixed, ProjectPanelSortOrder::Unicode, Ordering::Less;
}

#[test]
fn sort_directories_first_default_groups_dirs_then_files() {
    let result = sorted_paths(
        &[
            ("z.txt", EntryKind::File),
            ("beta", EntryKind::Dir),
            ("alpha", EntryKind::Dir),
            ("a.txt", EntryKind::File),
        ],
        ProjectPanelSortMode::DirectoriesFirst,
        ProjectPanelSortOrder::Default,
    );
    assert_eq!(result, vec!["alpha", "beta", "a.txt", "z.txt"]);
}

#[test]
fn sort_files_first_default_groups_files_then_dirs() {
    let result = sorted_paths(
        &[
            ("z.txt", EntryKind::File),
            ("beta", EntryKind::Dir),
            ("alpha", EntryKind::Dir),
            ("a.txt", EntryKind::File),
        ],
        ProjectPanelSortMode::FilesFirst,
        ProjectPanelSortOrder::Default,
    );
    assert_eq!(result, vec!["a.txt", "z.txt", "alpha", "beta"]);
}

#[test]
fn sort_mixed_default_interleaves_dirs_and_files_by_name() {
    let result = sorted_paths(
        &[
            ("z.txt", EntryKind::File),
            ("beta", EntryKind::Dir),
            ("alpha", EntryKind::Dir),
            ("a.txt", EntryKind::File),
        ],
        ProjectPanelSortMode::Mixed,
        ProjectPanelSortOrder::Default,
    );
    assert_eq!(result, vec!["a.txt", "alpha", "beta", "z.txt"]);
}

#[test]
fn sort_mixed_mixed_case_orders_by_group_in_default() {
    let result = sorted_paths(
        &[
            ("b", EntryKind::File),
            ("A", EntryKind::File),
            ("a", EntryKind::File),
            ("B", EntryKind::File),
        ],
        ProjectPanelSortMode::Mixed,
        ProjectPanelSortOrder::Default,
    );
    assert_eq!(result, vec!["a", "A", "b", "B"]);
}

#[test]
fn sort_mixed_upper_groups_uppercase_before_lowercase() {
    let result = sorted_paths(
        &[
            ("b", EntryKind::File),
            ("A", EntryKind::File),
            ("a", EntryKind::File),
            ("B", EntryKind::File),
        ],
        ProjectPanelSortMode::Mixed,
        ProjectPanelSortOrder::Upper,
    );
    assert_eq!(result, vec!["A", "B", "a", "b"]);
}

#[test]
fn sort_mixed_lower_groups_lowercase_before_uppercase() {
    let result = sorted_paths(
        &[
            ("b", EntryKind::File),
            ("A", EntryKind::File),
            ("a", EntryKind::File),
            ("B", EntryKind::File),
        ],
        ProjectPanelSortMode::Mixed,
        ProjectPanelSortOrder::Lower,
    );
    assert_eq!(result, vec!["a", "b", "A", "B"]);
}

#[test]
fn sort_mixed_unicode_orders_uppercase_ascii_first() {
    let result = sorted_paths(
        &[
            ("b", EntryKind::File),
            ("A", EntryKind::File),
            ("a", EntryKind::File),
            ("B", EntryKind::File),
        ],
        ProjectPanelSortMode::Mixed,
        ProjectPanelSortOrder::Unicode,
    );
    assert_eq!(result, vec!["A", "B", "a", "b"]);
}

#[test]
fn sort_default_numbers_by_numeric_value() {
    let result = sorted_paths(
        &[
            ("file10", EntryKind::File),
            ("file2", EntryKind::File),
            ("file1", EntryKind::File),
            ("file20", EntryKind::File),
        ],
        ProjectPanelSortMode::Mixed,
        ProjectPanelSortOrder::Default,
    );
    assert_eq!(result, vec!["file1", "file2", "file10", "file20"]);
}

#[test]
fn sort_unicode_numbers_lexicographically() {
    let result = sorted_paths(
        &[
            ("file2", EntryKind::File),
            ("file10", EntryKind::File),
            ("file1", EntryKind::File),
        ],
        ProjectPanelSortMode::Mixed,
        ProjectPanelSortOrder::Unicode,
    );
    assert_eq!(result, vec!["file1", "file10", "file2"]);
}

#[test]
fn sort_upper_places_dotfiles_before_both_case_groups() {
    let result = sorted_paths(
        &[
            ("alpha", EntryKind::File),
            (".gitignore", EntryKind::File),
            ("Beta", EntryKind::File),
        ],
        ProjectPanelSortMode::Mixed,
        ProjectPanelSortOrder::Upper,
    );
    assert_eq!(result, vec![".gitignore", "Beta", "alpha"]);
}

#[test]
fn sort_lower_places_dotfiles_before_both_case_groups() {
    let result = sorted_paths(
        &[
            ("Alpha", EntryKind::File),
            (".env", EntryKind::File),
            ("beta", EntryKind::File),
        ],
        ProjectPanelSortMode::Mixed,
        ProjectPanelSortOrder::Lower,
    );
    assert_eq!(result, vec![".env", "beta", "Alpha"]);
}

#[test]
fn sort_directories_first_prefers_directory_before_file_even_with_z_name() {
    let result = sorted_paths(
        &[("a_file", EntryKind::File), ("z_dir", EntryKind::Dir)],
        ProjectPanelSortMode::DirectoriesFirst,
        ProjectPanelSortOrder::Unicode,
    );
    assert_eq!(result, vec!["z_dir", "a_file"]);
}

#[test]
fn sort_files_first_prefers_file_before_directory_even_with_z_name() {
    let result = sorted_paths(
        &[("a_dir", EntryKind::Dir), ("z_file", EntryKind::File)],
        ProjectPanelSortMode::FilesFirst,
        ProjectPanelSortOrder::Unicode,
    );
    assert_eq!(result, vec!["z_file", "a_dir"]);
}

#[test]
fn sort_treats_unloaded_and_pending_dirs_as_directories() {
    let result = sorted_paths(
        &[
            ("a_file", EntryKind::File),
            ("b_loaded", EntryKind::Dir),
            ("c_pending", EntryKind::PendingDir),
            ("d_unloaded", EntryKind::UnloadedDir),
        ],
        ProjectPanelSortMode::DirectoriesFirst,
        ProjectPanelSortOrder::Default,
    );
    assert_eq!(
        result,
        vec!["b_loaded", "c_pending", "d_unloaded", "a_file"]
    );
}

#[test]
fn sort_same_directory_name_ties_match_keyword_order() {
    let left = sort_entry("alpha", EntryKind::Dir);
    let right = sort_entry("alpha", EntryKind::Dir);
    assert_eq!(
        cmp_worktree_entries(
            &left,
            &right,
            &ProjectPanelSortMode::Mixed,
            &ProjectPanelSortOrder::Default
        ),
        Ordering::Equal
    );
}

fn prompt_message(kind: RemovalKind, names: &[&str], dirty: usize) -> RemovalPrompt {
    ProjectPanel::build_removal_prompt(kind, names, dirty)
}

#[test]
fn removal_prompt_single_trash_message_and_metadata() {
    let prompt = prompt_message(RemovalKind::Trash, &["notes.txt"], 0);
    assert_eq!(prompt.message, "Do you want to trash `notes.txt`?");
    assert_eq!(prompt.detail, None);
    assert_eq!(prompt.confirmation_label, "Trash");
}

#[test]
fn removal_prompt_single_delete_message_and_metadata() {
    let prompt = prompt_message(RemovalKind::Delete, &["notes.txt"], 0);
    assert_eq!(
        prompt.message,
        "Are you sure you want to permanently delete `notes.txt`?"
    );
    assert_eq!(prompt.detail, Some("This cannot be undone."));
    assert_eq!(prompt.confirmation_label, "Delete");
}

#[test]
fn removal_prompt_two_files_lists_both() {
    let prompt = prompt_message(RemovalKind::Delete, &["a.txt", "b.txt"], 0);
    assert_eq!(
        prompt.message,
        "Are you sure you want to permanently delete the following 2 files?\n`a.txt`\n`b.txt`"
    );
    assert_eq!(prompt.confirmation_label, "Delete");
}

#[test]
fn removal_prompt_ten_files_does_not_truncate() {
    let names = [
        "f1.txt", "f2.txt", "f3.txt", "f4.txt", "f5.txt", "f6.txt", "f7.txt", "f8.txt", "f9.txt",
        "f10.txt",
    ];
    let prompt = prompt_message(RemovalKind::Trash, &names, 0);
    assert!(prompt.message.contains("`f10.txt`"));
    assert!(!prompt.message.contains("file not shown"));
    assert!(!prompt.message.contains("files not shown"));
}

#[test]
fn removal_prompt_eleven_files_truncates_one() {
    let names = [
        "f1.txt", "f2.txt", "f3.txt", "f4.txt", "f5.txt", "f6.txt", "f7.txt", "f8.txt", "f9.txt",
        "f10.txt", "f11.txt",
    ];
    let prompt = prompt_message(RemovalKind::Trash, &names, 0);
    assert!(prompt.message.ends_with(".. 1 file not shown"));
    assert!(!prompt.message.contains("`f11.txt`"));
}

#[test]
fn removal_prompt_twelve_files_truncates_multiple() {
    let names = [
        "f1.txt", "f2.txt", "f3.txt", "f4.txt", "f5.txt", "f6.txt", "f7.txt", "f8.txt", "f9.txt",
        "f10.txt", "f11.txt", "f12.txt",
    ];
    let prompt = prompt_message(RemovalKind::Delete, &names, 0);
    assert!(prompt.message.ends_with(".. 2 files not shown"));
    assert!(prompt.message.contains("the following 12 files?"));
}

#[test]
fn removal_prompt_single_dirty_file_explains_lost_changes() {
    let prompt = prompt_message(RemovalKind::Trash, &["dirty.rs"], 1);
    assert_eq!(
        prompt.message,
        "Do you want to trash `dirty.rs`?\n\nIt has unsaved changes, which will be lost."
    );
}

#[test]
fn removal_prompt_multiple_files_one_dirty_uses_plural_wording() {
    let prompt = prompt_message(RemovalKind::Trash, &["a.rs", "b.rs"], 1);
    assert!(
        prompt
            .message
            .ends_with("\n\n1 of these has unsaved changes, which will be lost.")
    );
}

#[test]
fn removal_prompt_multiple_files_many_dirty_counts_them() {
    let prompt = prompt_message(RemovalKind::Trash, &["a.rs", "b.rs", "c.rs"], 3);
    assert!(
        prompt
            .message
            .ends_with("\n\n3 of these have unsaved changes, which will be lost.")
    );
}

#[test]
fn removal_prompt_single_file_with_two_dirty_count_uses_generic_wording() {
    let prompt = prompt_message(RemovalKind::Trash, &["a.rs"], 2);
    assert!(
        prompt
            .message
            .ends_with("\n\n2 of these have unsaved changes, which will be lost.")
    );
}

#[test]
fn removal_prompt_single_name_preserves_multiple_spaces_in_code() {
    let prompt = prompt_message(RemovalKind::Trash, &["two  words.txt"], 0);
    assert_eq!(prompt.message, "Do you want to trash `two  words.txt`?");
}

#[test]
fn removal_prompt_delete_keeps_detail_even_with_multiple_files() {
    let prompt = prompt_message(RemovalKind::Delete, &["a", "b", "c"], 2);
    assert_eq!(prompt.detail, Some("This cannot be undone."));
    assert_eq!(prompt.confirmation_label, "Delete");
    assert!(prompt.message.contains("2 of these have unsaved changes"));
}

#[test]
fn removal_prompt_trash_has_no_detail_for_many_files() {
    let prompt = prompt_message(RemovalKind::Trash, &["a", "b", "c", "d"], 0);
    assert_eq!(prompt.detail, None);
    assert_eq!(prompt.confirmation_label, "Trash");
}

#[test]
fn removal_prompt_zero_names_lists_empty_group() {
    let prompt = prompt_message(RemovalKind::Trash, &[] as &[&str], 0);
    assert_eq!(
        prompt.message,
        "Do you want to trash the following 0 files?\n"
    );
}

async fn open_panel_with_tree(
    tree: Value,
    cx: &mut TestAppContext,
) -> (Entity<ProjectPanel>, Arc<FakeFs>, &mut VisualTestContext) {
    ensure_initialized(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/root"), tree).await;
    let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace = cx.read(|cx| multi_workspace.read(cx).workspace().clone());
    let panel = workspace.update_in(cx, |workspace, window, cx| {
        let panel = ProjectPanel::new(workspace, window, cx);
        workspace.add_panel(panel.clone(), window, cx);
        workspace.open_panel::<ProjectPanel>(window, cx);
        panel
    });
    cx.run_until_parked();
    (panel, fs, cx)
}

fn simple_tree() -> Value {
    json!({
        "a.txt": "",
        "b": {
            "c.txt": ""
        },
        "d": {
            "e.txt": ""
        },
        "f.txt": ""
    })
}

fn shown_paths(panel: &Entity<ProjectPanel>, cx: &mut VisualTestContext) -> Vec<String> {
    panel.read_with(cx, |panel, _| {
        panel.state.visible_entries[0]
            .entries
            .iter()
            .map(|entry| entry.path.as_unix_str().to_string())
            .collect()
    })
}

#[gpui::test]
async fn writing_to_existing_files_does_not_build_the_tree_again(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let built_tree = |panel: &Entity<ProjectPanel>, cx: &mut VisualTestContext| {
        panel.read_with(cx, |panel, _| {
            assert!(!panel.update_visible_entries_task.is_running);
            panel.state.visible_entries[0].entries.as_ptr()
        })
    };
    let tree_before = built_tree(&panel, cx);

    for (path, content) in [
        (path!("/root/a.txt"), "shown"),
        (path!("/root/b/c.txt"), "in a collapsed folder"),
    ] {
        // `insert_file` would put another file in its place.
        fs.write(path.as_ref(), content.as_bytes()).await.unwrap();
    }
    cx.run_until_parked();
    assert_eq!(built_tree(&panel, cx), tree_before);

    fs.insert_file(path!("/root/new.txt"), Vec::new()).await;
    cx.run_until_parked();
    assert_eq!(
        shown_paths(&panel, cx),
        ["", "b", "d", "a.txt", "f.txt", "new.txt"]
    );
}

#[gpui::test]
async fn files_that_stop_being_ignored_appear_in_the_tree(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(
        json!({ ".git": {}, ".gitignore": "", "a.log": "", "b.txt": "" }),
        cx,
    )
    .await;
    cx.update(|_, cx| {
        let settings = *ProjectPanelSettings::get_global(cx);
        ProjectPanelSettings::override_global(
            ProjectPanelSettings {
                hide_gitignore: true,
                ..settings
            },
            cx,
        );
    });
    cx.run_until_parked();

    for (gitignore, is_shown) in [("*.log", false), ("", true), ("*.log", false)] {
        fs.insert_file(path!("/root/.gitignore"), gitignore.into())
            .await;
        cx.run_until_parked();
        let paths = shown_paths(&panel, cx);
        assert_eq!(paths.iter().any(|path| path == "a.log"), is_shown);
        assert!(paths.iter().any(|path| path == "b.txt"));
    }
}

#[gpui::test]
async fn a_new_file_draws_the_tree_once(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let draws = Rc::new(Cell::new(0));
    cx.update(|_, cx| {
        let draws = draws.clone();
        cx.observe(&panel, move |_, _| draws.set(draws.get() + 1))
            .detach();
    });

    fs.insert_file(path!("/root/new.txt"), Vec::new()).await;
    cx.run_until_parked();

    assert!(shown_paths(&panel, cx).contains(&"new.txt".to_string()));
    assert_eq!(draws.get(), 1);
}

/// Runs what is needed for the panel to start building its entries, but not the building.
fn run_until_tree_is_being_built(panel: &Entity<ProjectPanel>, cx: &mut VisualTestContext) {
    while !panel.read_with(cx, |panel, _| panel.update_visible_entries_task.is_running) {
        assert!(cx.executor().tick(), "the tree was never built again");
    }
}

#[gpui::test(iterations = 10)]
async fn the_panel_reacts_while_the_tree_is_being_built(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let draws = Rc::new(Cell::new(0));
    cx.update(|_, cx| {
        let draws = draws.clone();
        cx.observe(&panel, move |_, _| draws.set(draws.get() + 1))
            .detach();
    });
    let folder_id = panel.read_with(cx, |panel, _| {
        panel.state.visible_entries[0]
            .entries
            .iter()
            .find(|entry| entry.path.as_unix_str() == "b")
            .unwrap()
            .id
    });

    fs.insert_file(path!("/root/new_1.txt"), Vec::new()).await;
    run_until_tree_is_being_built(&panel, cx);
    draws.set(0);
    panel.update_in(cx, |panel, window, cx| {
        panel.select_first(&SelectFirst, window, cx);
        panel.select_next(&SelectNext, window, cx);
    });
    assert_eq!(selected_path(&panel, cx).as_deref(), Some("b"));
    assert!(draws.get() > 0, "the selection is drawn at once");

    draws.set(0);
    panel.update_in(cx, |panel, window, cx| {
        panel.toggle_expanded(folder_id, window, cx);
    });
    assert!(draws.get() > 0, "the folder opens at once");
    cx.run_until_parked();
    let paths = shown_paths(&panel, cx);
    for path in ["b/c.txt", "new_1.txt"] {
        assert!(paths.iter().any(|shown| shown == path), "{path}: {paths:?}");
    }
    assert_eq!(selected_path(&panel, cx).as_deref(), Some("b"));

    fs.insert_file(path!("/root/new_2.txt"), Vec::new()).await;
    run_until_tree_is_being_built(&panel, cx);
    draws.set(0);
    panel.update_in(cx, |panel, window, cx| {
        panel.rename(&Rename, window, cx);
    });
    assert!(draws.get() > 0, "the name can be edited at once");
    cx.run_until_parked();

    fs.insert_file(path!("/root/new_3.txt"), Vec::new()).await;
    run_until_tree_is_being_built(&panel, cx);
    panel.update_in(cx, |panel, window, cx| {
        panel
            .filename_editor
            .update(cx, |editor, cx| editor.set_text("d", window, cx));
    });
    cx.run_until_parked();
    assert!(shown_paths(&panel, cx).contains(&"new_3.txt".to_string()));
    panel.read_with(cx, |panel, _| {
        let edit_state = panel.state.edit_state.as_ref().expect("still editing");
        assert!(
            matches!(edit_state.validation_state, ValidationState::Error(_)),
            "the folder `d` exists already"
        );
    });
}

#[gpui::test(iterations = 10)]
async fn the_tree_is_updated_while_files_change_without_a_pause(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let (worktree_id, root_id, project) = panel.read_with(cx, |panel, _| {
        let visible = &panel.state.visible_entries[0];
        (
            visible.worktree_id,
            visible.entries[0].id,
            panel.project.clone(),
        )
    });
    fs.insert_file(path!("/root/new.txt"), Vec::new()).await;

    let is_shown = (0..2_000).any(|_| {
        project.update(cx, |_, cx| {
            cx.emit(project::Event::WorktreeUpdatedEntries(
                worktree_id,
                Arc::new([(
                    rel_path("").into(),
                    root_id,
                    project::PathChange::AddedOrUpdated,
                )]),
            ));
        });
        cx.executor().tick();
        shown_paths(&panel, cx).contains(&"new.txt".to_string())
    });
    assert!(
        is_shown,
        "a change before the tree is built must not start it over"
    );
}

/// Each file is replaced in a batch of events of its own, so that the tree can't be built again
/// because of another one.
#[gpui::test]
async fn files_that_become_something_else_are_shown_as_such(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(
        json!({
            ".git": {},
            ".gitignore": "",
            "folded": { "inner": { "x.txt": "" } },
            "ignored.log": "",
            "to_folder": "",
            "to_link.txt": "",
            "to_upper.txt": "",
            "target.txt": "",
        }),
        cx,
    )
    .await;
    cx.update(|_, cx| {
        let settings = *ProjectPanelSettings::get_global(cx);
        ProjectPanelSettings::override_global(
            ProjectPanelSettings {
                auto_fold_dirs: true,
                ..settings
            },
            cx,
        );
    });
    panel.update_in(cx, |panel, window, cx| {
        panel.update_visible_entries(None, false, false, window, cx);
    });
    cx.run_until_parked();
    let shown = |path: &str, cx: &mut VisualTestContext| {
        panel.read_with(cx, |panel, _| {
            panel.state.visible_entries[0]
                .entries
                .iter()
                .find(|entry| entry.path.as_unix_str() == path)
                .map(|entry| entry.entry.clone())
        })
    };
    assert!(shown("folded/inner", cx).is_some());

    fs.pause_events();
    fs.remove_file(path!("/root/to_link.txt").as_ref(), Default::default())
        .await
        .unwrap();
    fs.insert_symlink(
        path!("/root/to_link.txt"),
        PathBuf::from(path!("/root/target.txt")),
    )
    .await;
    fs.unpause_events_and_flush();
    cx.run_until_parked();
    let link = shown("to_link.txt", cx).unwrap();
    assert_eq!(
        link.canonical_path.as_deref(),
        Some(Path::new(path!("/root/target.txt")))
    );

    fs.pause_events();
    fs.remove_file(path!("/root/to_folder").as_ref(), Default::default())
        .await
        .unwrap();
    fs.create_dir(path!("/root/to_folder").as_ref())
        .await
        .unwrap();
    fs.unpause_events_and_flush();
    cx.run_until_parked();
    assert!(shown("to_folder", cx).unwrap().is_dir());

    fs.rename(
        path!("/root/to_upper.txt").as_ref(),
        path!("/root/TO_UPPER.txt").as_ref(),
        Default::default(),
    )
    .await
    .unwrap();
    cx.run_until_parked();
    assert!(shown("to_upper.txt", cx).is_none());
    assert!(shown("TO_UPPER.txt", cx).is_some());

    assert!(!shown("ignored.log", cx).unwrap().is_ignored);
    fs.insert_file(path!("/root/.gitignore"), "*.log".into())
        .await;
    cx.run_until_parked();
    assert!(shown("ignored.log", cx).unwrap().is_ignored);

    fs.pause_events();
    fs.remove_dir(
        path!("/root/folded/inner").as_ref(),
        project::RemoveOptions {
            recursive: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    fs.insert_file(path!("/root/folded/inner"), Vec::new())
        .await;
    fs.unpause_events_and_flush();
    cx.run_until_parked();
    assert!(shown("folded/inner", cx).is_none());
    assert!(shown("folded", cx).unwrap().is_dir());
}

fn selected_path(panel: &Entity<ProjectPanel>, cx: &mut VisualTestContext) -> Option<String> {
    panel.read_with(cx, |panel, cx| {
        let (_, entry) = panel.selected_entry(cx)?;
        Some(entry.path.as_unix_str().to_string())
    })
}

fn visible_names(panel: &Entity<ProjectPanel>, cx: &mut VisualTestContext) -> Vec<(String, usize)> {
    let mut names = Vec::new();
    panel.update_in(cx, |panel, window, cx| {
        panel.for_each_visible_entry(0..1000, window, cx, &mut |_, details, _, _| {
            names.push((details.filename, details.depth));
        });
    });
    names
}

#[derive(Copy, Clone)]
enum Step {
    First,
    Last,
    Next,
    Previous,
    Parent,
    NextDirectory,
    PreviousDirectory,
    Expand,
    Collapse,
    ExpandAndChildren,
    CollapseAndChildren,
    ExpandAll,
    CollapseAll,
}

fn perform_step(panel: &Entity<ProjectPanel>, step: Step, cx: &mut VisualTestContext) {
    panel.update_in(cx, |panel, window, cx| match step {
        Step::First => panel.select_first(&SelectFirst {}, window, cx),
        Step::Last => panel.select_last(&SelectLast {}, window, cx),
        Step::Next => panel.select_next(&SelectNext {}, window, cx),
        Step::Previous => panel.select_previous(&SelectPrevious {}, window, cx),
        Step::Parent => panel.select_parent(&SelectParent {}, window, cx),
        Step::NextDirectory => panel.select_next_directory(&SelectNextDirectory {}, window, cx),
        Step::PreviousDirectory => panel.select_prev_directory(&SelectPrevDirectory {}, window, cx),
        Step::Expand => panel.expand_selected_entry(&ExpandSelectedEntry, window, cx),
        Step::Collapse => panel.collapse_selected_entry(&CollapseSelectedEntry, window, cx),
        Step::ExpandAndChildren => {
            panel.expand_selected_entry_and_children(&ExpandSelectedEntryAndChildren, window, cx)
        }
        Step::CollapseAndChildren => panel.collapse_selected_entry_and_children(
            &CollapseSelectedEntryAndChildren,
            window,
            cx,
        ),
        Step::ExpandAll => panel.expand_all_entries(&ExpandAllEntries, window, cx),
        Step::CollapseAll => panel.collapse_all_entries(&CollapseAllEntries, window, cx),
    });
    cx.run_until_parked();
}

macro_rules! selection_cases {
    ($($name:ident: $steps:expr, $expected:expr;)*) => {
        $(
            #[gpui::test]
            async fn $name(cx: &mut TestAppContext) {
                let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
                for &step in ($steps) {
                    perform_step(&panel, step, cx);
                }
                assert_eq!(selected_path(&panel, cx), Some($expected.to_string()));
            }
        )*
    };
}

selection_cases! {
    selection_first_selects_worktree_root: &[Step::First], "";
    selection_last_selects_last_visible_file: &[Step::Last], "f.txt";
    selection_next_from_root_moves_to_first_directory: &[Step::First, Step::Next], "b";
    selection_two_next_from_root_moves_to_second_directory: &[Step::First, Step::Next, Step::Next], "d";
    selection_three_next_from_root_moves_to_first_file: &[Step::First, Step::Next, Step::Next, Step::Next], "a.txt";
    selection_next_at_last_file_stays: &[Step::Last, Step::Next], "f.txt";
    selection_previous_at_root_stays: &[Step::First, Step::Previous], "";
    selection_previous_from_last_moves_to_first_file: &[Step::Last, Step::Previous], "a.txt";
    selection_previous_twice_from_last_moves_to_second_directory: &[Step::Last, Step::Previous, Step::Previous], "d";
    selection_parent_from_root_stays_at_root: &[Step::First, Step::Parent], "";
    selection_parent_from_file_moves_to_directory: &[Step::First, Step::Next, Step::Expand, Step::Next, Step::Parent], "b";
    selection_parent_from_directory_moves_to_root: &[Step::First, Step::Next, Step::Parent], "";
    selection_parent_without_selection_selects_root: &[Step::Parent], "";
    selection_expand_directory_keeps_directory_selected: &[Step::First, Step::Next, Step::Expand], "b";
    selection_expand_then_next_enters_child: &[Step::First, Step::Next, Step::Expand, Step::Next], "b/c.txt";
    selection_expand_and_next_again_goes_to_sibling_directory: &[Step::First, Step::Next, Step::Expand, Step::Next, Step::Next], "d";
    selection_collapse_expanded_child_selects_parent: &[Step::First, Step::Next, Step::Expand, Step::Next, Step::Collapse], "b";
    selection_collapse_on_collapsed_directory_collapses_parent_and_selects_root: &[Step::First, Step::Next, Step::Collapse], "";
    selection_next_directory_from_root_selects_b: &[Step::First, Step::NextDirectory], "b";
    selection_next_directory_twice_selects_d: &[Step::First, Step::NextDirectory, Step::NextDirectory], "d";
    selection_next_directory_wraps_to_root_after_last_directory: &[Step::First, Step::NextDirectory, Step::NextDirectory, Step::NextDirectory], "";
    selection_previous_directory_from_root_wraps_to_last_directory: &[Step::First, Step::PreviousDirectory], "d";
    selection_previous_directory_from_b_selects_root: &[Step::First, Step::Next, Step::PreviousDirectory], "";
    selection_next_directory_without_selection_selects_root: &[Step::NextDirectory], "";
    selection_expand_all_from_root_keeps_root_selected: &[Step::First, Step::ExpandAll], "";
    selection_collapse_all_from_root_keeps_root_selected: &[Step::First, Step::ExpandAll, Step::CollapseAll], "";
    selection_expand_children_of_directory_selects_same_directory: &[Step::First, Step::Next, Step::ExpandAndChildren], "b";
    selection_collapse_children_of_expanded_directory_selects_directory: &[Step::First, Step::ExpandAll, Step::Next, Step::CollapseAndChildren], "b";
    selection_previous_from_first_child_goes_to_directory: &[Step::First, Step::Next, Step::Expand, Step::Next, Step::Previous], "b";
    selection_last_after_expanding_child_lands_on_last_file: &[Step::First, Step::Next, Step::Expand, Step::Last], "f.txt";
}

macro_rules! visible_cases {
    ($($name:ident: $steps:expr, $expected:expr;)*) => {
        $(
            #[gpui::test]
            async fn $name(cx: &mut TestAppContext) {
                let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
                for &step in ($steps) {
                    perform_step(&panel, step, cx);
                }
                let expected: Vec<(String, usize)> = ($expected)
                    .iter()
                    .map(|&(name, depth)| (name.to_string(), depth as usize))
                    .collect();
                assert_eq!(visible_names(&panel, cx), expected);
            }
        )*
    };
}

visible_cases! {
    visible_entries_initial_tree_lists_root_directories_then_files: &[] as &[Step], &[("root", 0), ("b", 1), ("d", 1), ("a.txt", 1), ("f.txt", 1)];
    visible_entries_expand_first_directory_nests_child: &[Step::First, Step::Next, Step::Expand], &[("root", 0), ("b", 1), ("c.txt", 2), ("d", 1), ("a.txt", 1), ("f.txt", 1)];
    visible_entries_collapse_expanded_directory_removes_child: &[Step::First, Step::Next, Step::Expand, Step::Next, Step::Collapse], &[("root", 0), ("b", 1), ("d", 1), ("a.txt", 1), ("f.txt", 1)];
    visible_entries_expand_all_reveals_nested_children: &[Step::ExpandAll], &[("root", 0), ("b", 1), ("c.txt", 2), ("d", 1), ("e.txt", 2), ("a.txt", 1), ("f.txt", 1)];
    visible_entries_collapse_all_collapses_subdirectories: &[Step::ExpandAll, Step::CollapseAll], &[("root", 0), ("b", 1), ("d", 1), ("a.txt", 1), ("f.txt", 1)];
    visible_entries_expand_and_children_on_child_directory: &[Step::First, Step::Next, Step::Expand, Step::Next, Step::Next, Step::ExpandAndChildren], &[("root", 0), ("b", 1), ("c.txt", 2), ("d", 1), ("e.txt", 2), ("a.txt", 1), ("f.txt", 1)];
}

#[gpui::test]
async fn panel_creation_adds_expected_tree_files(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    assert!(fs.is_file(Path::new("/root/a.txt")).await);
    assert!(fs.is_file(Path::new("/root/b/c.txt")).await);
    assert_eq!(selected_path(&panel, cx), None);
}

#[gpui::test]
async fn panel_second_worktree_visible_entries_are_listed_in_order(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/root1"), json!({"one.txt": ""}))
        .await;
    fs.insert_tree(path!("/root2"), json!({"two.txt": ""}))
        .await;
    let project = Project::test(
        fs.clone(),
        [path!("/root1").as_ref(), path!("/root2").as_ref()],
        cx,
    )
    .await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace = cx.read(|cx| multi_workspace.read(cx).workspace().clone());
    let panel = workspace.update_in(cx, |workspace, window, cx| {
        let panel = ProjectPanel::new(workspace, window, cx);
        workspace.add_panel(panel.clone(), window, cx);
        panel
    });
    cx.run_until_parked();
    assert_eq!(
        visible_names(&panel, cx),
        vec![
            ("root1".to_string(), 0),
            ("one.txt".to_string(), 1),
            ("root2".to_string(), 0),
            ("two.txt".to_string(), 1),
        ]
    );
}

#[gpui::test]
async fn panel_selecting_entry_marks_it_for_follow_up_action(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    perform_step(&panel, Step::First, cx);
    let selected = panel.read_with(cx, |panel, _| panel.selection);
    assert!(selected.is_some());
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.effective_entries().len()),
        1
    );
}

#[gpui::test]
async fn panel_marked_entries_survive_selection_navigation(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    panel.update_in(cx, |panel, window, cx| {
        panel.select_first(&SelectFirst {}, window, cx);
        let root = panel.selection.expect("root selected");
        panel.marked_entries.push(root);
        panel.select_next(&SelectNext {}, window, cx);
    });
    cx.run_until_parked();
    panel.read_with(cx, |panel, _| {
        assert_eq!(panel.marked_entries.len(), 1);
        assert_ne!(
            panel.selection.expect("selected").entry_id,
            panel.marked_entries[0].entry_id
        );
    });
}

#[gpui::test]
async fn panel_toggle_expanded_on_directory_updates_state_set(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let entry_id = selected_for(&panel, "b", cx).entry_id;
    panel.update_in(cx, |panel, window, cx| {
        panel.toggle_expanded(entry_id, window, cx);
    });
    cx.run_until_parked();
    assert!(
        visible_names(&panel, cx)
            .iter()
            .any(|(name, _)| name == "c.txt")
    );
    panel.update_in(cx, |panel, window, cx| {
        panel.toggle_expanded(entry_id, window, cx);
    });
    cx.run_until_parked();
    assert!(
        !visible_names(&panel, cx)
            .iter()
            .any(|(name, _)| name == "c.txt")
    );
}

#[gpui::test]
async fn panel_find_active_indent_guide_returns_none_without_selection(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let result = panel.read_with(cx, |panel, cx| panel.find_active_indent_guide(&[], cx));
    assert_eq!(result, None);
}

#[gpui::test]
async fn panel_entry_row_height_none_without_visible_entries(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    panel.update(cx, |panel, _| panel.state.visible_entries.clear());
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.entry_row_height()),
        None
    );
}

#[gpui::test]
async fn panel_scroll_selection_into_view_none_without_selection(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    panel.update(cx, |panel, _| panel.selection = None);
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.scroll_selection_into_view()),
        None
    );
}

fn selected_for(
    panel: &Entity<ProjectPanel>,
    path: &str,
    cx: &mut VisualTestContext,
) -> SelectedEntry {
    let path = rel_path(path);
    panel.read_with(cx, |panel, cx| {
        let worktree = panel
            .project
            .read(cx)
            .worktrees(cx)
            .next()
            .expect("worktree");
        let worktree = worktree.read(cx);
        let entry = worktree.entry_for_path(path).expect("entry");
        SelectedEntry {
            worktree_id: worktree.id(),
            entry_id: entry.id,
        }
    })
}

fn select_entry(panel: &Entity<ProjectPanel>, path: &str, cx: &mut VisualTestContext) {
    let selection = selected_for(panel, path, cx);
    panel.update(cx, |panel, cx| {
        panel.selection = Some(selection);
        cx.notify();
    });
    cx.run_until_parked();
}

fn select_and_mark_entry(panel: &Entity<ProjectPanel>, path: &str, cx: &mut VisualTestContext) {
    let selection = selected_for(panel, path, cx);
    panel.update(cx, |panel, cx| {
        panel.selection = Some(selection);
        panel.marked_entries.clear();
        panel.marked_entries.push(selection);
        cx.notify();
    });
    cx.run_until_parked();
}

async fn create_entry(
    panel: &Entity<ProjectPanel>,
    is_dir: bool,
    name: &str,
    cx: &mut VisualTestContext,
) {
    panel.update_in(cx, |panel, window, cx| {
        if is_dir {
            panel.new_directory(&NewDirectory, window, cx);
        } else {
            panel.new_file(&NewFile, window, cx);
        }
    });
    cx.run_until_parked();
    panel
        .update_in(cx, |panel, window, cx| {
            panel.filename_editor.update(cx, |editor, cx| {
                editor.set_text(name, window, cx);
            });
            panel.confirm_edit(true, window, cx).expect("confirm edit")
        })
        .await
        .expect("create entry");
    cx.run_until_parked();
}

async fn rename_selected(panel: &Entity<ProjectPanel>, name: &str, cx: &mut VisualTestContext) {
    panel.update_in(cx, |panel, window, cx| {
        panel.rename(&Rename, window, cx);
    });
    cx.run_until_parked();
    panel
        .update_in(cx, |panel, window, cx| {
            panel.filename_editor.update(cx, |editor, cx| {
                editor.set_text(name, window, cx);
            });
            panel
                .confirm_edit(true, window, cx)
                .expect("confirm rename")
        })
        .await
        .expect("rename entry");
    cx.run_until_parked();
}

fn all_details(panel: &Entity<ProjectPanel>, cx: &mut VisualTestContext) -> Vec<EntryDetails> {
    let mut details = Vec::new();
    panel.update_in(cx, |panel, window, cx| {
        panel.for_each_visible_entry(0..1000, window, cx, &mut |_, entry, _, _| {
            details.push(entry);
        });
    });
    details
}

fn details_for_path(
    panel: &Entity<ProjectPanel>,
    path: &str,
    cx: &mut VisualTestContext,
) -> EntryDetails {
    all_details(panel, cx)
        .into_iter()
        .find(|details| details.path.as_unix_str() == path)
        .unwrap_or_else(|| panic!("no details for {path}"))
}

fn clipboard_text(cx: &mut VisualTestContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

macro_rules! panel_file_creation_cases {
    ($($name:ident: $is_dir:expr, $name_value:expr, $path:expr;)*) => {
        $(
            #[gpui::test]
            async fn $name(cx: &mut TestAppContext) {
                let (panel, fs, cx) = open_panel_with_tree(json!({}), cx).await;
                perform_step(&panel, Step::First, cx);
                create_entry(&panel, $is_dir, $name_value, cx).await;
                if $is_dir {
                    assert!(fs.is_dir(Path::new($path)).await);
                } else {
                    assert!(fs.is_file(Path::new($path)).await);
                }
                assert_eq!(selected_path(&panel, cx), Some($name_value.to_string()));
            }
        )*
    };
}

panel_file_creation_cases! {
    create_file_at_root_writes_file: false, "new.txt", "/root/new.txt";
    create_directory_at_root_writes_directory: true, "src", "/root/src";
    create_dotfile_at_root_writes_file: false, ".env", "/root/.env";
    create_directory_with_extension_like_name: true, "folder.test", "/root/folder.test";
    create_file_with_spaces_in_name: false, "my file.txt", "/root/my file.txt";
}

#[gpui::test]
async fn create_file_inside_selected_directory_nests_file(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(json!({"dir": {}}), cx).await;
    select_entry(&panel, "dir", cx);
    create_entry(&panel, false, "inner.txt", cx).await;
    assert!(fs.is_file(Path::new("/root/dir/inner.txt")).await);
    assert_eq!(selected_path(&panel, cx), Some("dir/inner.txt".to_string()));
}

#[gpui::test]
async fn create_directory_inside_selected_directory_nests_directory(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(json!({"dir": {}}), cx).await;
    select_entry(&panel, "dir", cx);
    create_entry(&panel, true, "nested", cx).await;
    assert!(fs.is_dir(Path::new("/root/dir/nested")).await);
    assert_eq!(selected_path(&panel, cx), Some("dir/nested".to_string()));
}

#[gpui::test]
async fn create_file_cancel_leaves_directory_unchanged(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(json!({}), cx).await;
    perform_step(&panel, Step::First, cx);
    panel.update_in(cx, |panel, window, cx| panel.new_file(&NewFile, window, cx));
    cx.run_until_parked();
    panel.update_in(cx, |panel, window, cx| {
        panel.filename_editor.update(cx, |editor, cx| {
            editor.set_text("cancelled.txt", window, cx);
        });
        panel.cancel(&menu::Cancel, window, cx);
    });
    cx.run_until_parked();
    assert!(!fs.is_file(Path::new("/root/cancelled.txt")).await);
    panel.read_with(cx, |panel, _| assert!(panel.state.edit_state.is_none()));
}

#[gpui::test]
async fn create_file_with_extension_preserves_extension_in_details(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "b", cx);
    create_entry(&panel, false, "script.sh", cx).await;
    let details = details_for_path(&panel, "b/script.sh", cx);
    assert_eq!(details.filename, "script.sh");
    assert_eq!(details.depth, 2);
    assert!(details.is_selected);
}

#[gpui::test]
async fn rename_selected_file_changes_name_on_disk_and_panel(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_and_mark_entry(&panel, "a.txt", cx);
    rename_selected(&panel, "renamed.txt", cx).await;
    assert!(!fs.is_file(Path::new("/root/a.txt")).await);
    assert!(fs.is_file(Path::new("/root/renamed.txt")).await);
    assert_eq!(selected_path(&panel, cx), Some("renamed.txt".to_string()));
}

#[gpui::test]
async fn rename_selected_directory_updates_child_path(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_and_mark_entry(&panel, "b", cx);
    rename_selected(&panel, "nested", cx).await;
    assert!(!fs.is_dir(Path::new("/root/b")).await);
    assert!(fs.is_file(Path::new("/root/nested/c.txt")).await);
    assert_eq!(selected_path(&panel, cx), Some("nested".to_string()));
}

#[gpui::test]
async fn rename_cancel_keeps_original_file_and_selection(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "a.txt", cx);
    panel.update_in(cx, |panel, window, cx| panel.rename(&Rename, window, cx));
    cx.run_until_parked();
    panel.update_in(cx, |panel, window, cx| {
        panel.filename_editor.update(cx, |editor, cx| {
            editor.set_text("discarded.txt", window, cx);
        });
        panel.cancel(&menu::Cancel, window, cx);
    });
    cx.run_until_parked();
    assert!(fs.is_file(Path::new("/root/a.txt")).await);
    assert!(!fs.is_file(Path::new("/root/discarded.txt")).await);
    panel.read_with(cx, |panel, _| assert!(panel.state.edit_state.is_none()));
}

#[gpui::test]
async fn copy_file_and_paste_into_directory_creates_copy(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "a.txt", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.copy(&Copy, window, cx);
    });
    select_entry(&panel, "b", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.paste(&Paste, window, cx);
    });
    cx.executor().run_until_parked();
    assert!(fs.is_file(Path::new("/root/a.txt")).await);
    assert!(fs.is_file(Path::new("/root/b/a.txt")).await);
}

#[gpui::test]
async fn cut_file_and_paste_into_directory_moves_file(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "a.txt", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.cut(&Cut, window, cx);
    });
    select_entry(&panel, "d", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.paste(&Paste, window, cx);
    });
    cx.executor().run_until_parked();
    assert!(!fs.is_file(Path::new("/root/a.txt")).await);
    assert!(fs.is_file(Path::new("/root/d/a.txt")).await);
}

#[gpui::test]
async fn cut_paste_second_time_copies_instead_of_moving(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "a.txt", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.cut(&Cut, window, cx);
    });
    select_entry(&panel, "b", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.paste(&Paste, window, cx);
    });
    cx.executor().run_until_parked();
    select_entry(&panel, "d", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.paste(&Paste, window, cx);
    });
    cx.executor().run_until_parked();
    assert!(fs.is_file(Path::new("/root/b/a.txt")).await);
    assert!(fs.is_file(Path::new("/root/d/a.txt")).await);
}

#[gpui::test]
async fn copy_directory_and_paste_into_other_directory_copies_children(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "b", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.copy(&Copy, window, cx);
    });
    select_entry(&panel, "d", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.paste(&Paste, window, cx);
    });
    cx.executor().run_until_parked();
    assert!(fs.is_file(Path::new("/root/d/b/c.txt")).await);
}

#[gpui::test]
async fn delete_selected_file_removes_it_from_disk(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "a.txt", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.delete(&Delete { skip_prompt: true }, window, cx);
    });
    cx.run_until_parked();
    assert!(!fs.is_file(Path::new("/root/a.txt")).await);
    assert!(
        visible_names(&panel, cx)
            .iter()
            .all(|(name, _)| name != "a.txt")
    );
}

#[gpui::test]
async fn delete_selected_directory_removes_its_children(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "b", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.delete(&Delete { skip_prompt: true }, window, cx);
    });
    cx.run_until_parked();
    assert!(!fs.is_dir(Path::new("/root/b")).await);
    assert!(!fs.is_file(Path::new("/root/b/c.txt")).await);
}

#[gpui::test]
async fn trash_selected_file_removes_it_from_visible_entries(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "a.txt", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.trash(&Trash { skip_prompt: true }, window, cx);
    });
    cx.executor().run_until_parked();
    assert!(
        visible_names(&panel, cx)
            .iter()
            .all(|(name, _)| name != "a.txt")
    );
}

#[gpui::test]
async fn duplicate_selected_file_starts_rename_for_copy(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "a.txt", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.duplicate(&Duplicate, window, cx);
    });
    cx.executor().run_until_parked();
    panel.update_in(cx, |panel, window, cx| {
        let filename = panel.filename_editor.read(cx).text(cx);
        assert_eq!(filename, "a copy.txt");
        panel.cancel(&menu::Cancel, window, cx);
    });
}

#[gpui::test]
async fn copy_path_writes_absolute_path_to_system_clipboard(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "b/c.txt", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.copy_path(&zed_actions::workspace::CopyPath, window, cx);
    });
    assert_eq!(clipboard_text(cx), Some("/root/b/c.txt".to_string()));
}

#[gpui::test]
async fn copy_relative_path_writes_relative_path_to_system_clipboard(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "b/c.txt", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.copy_relative_path(&zed_actions::workspace::CopyRelativePath, window, cx);
    });
    assert_eq!(clipboard_text(cx), Some("b/c.txt".to_string()));
}

#[gpui::test]
async fn copy_path_without_selection_leaves_no_clipboard_text(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    panel.update(cx, |panel, _| {
        panel.selection = None;
        panel.marked_entries.clear();
    });
    panel.update_in(cx, |panel, window, cx| {
        panel.copy_path(&zed_actions::workspace::CopyPath, window, cx);
    });
    assert_eq!(clipboard_text(cx), None);
}

#[gpui::test]
async fn reveal_in_file_manager_path_uses_selected_file(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "b/c.txt", cx);
    let path = panel.read_with(cx, |panel, cx| panel.reveal_in_file_manager_path(cx));
    assert_eq!(path, Some(PathBuf::from("/root/b/c.txt")));
}

#[gpui::test]
async fn reveal_in_file_manager_path_falls_back_to_worktree_root(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    panel.update(cx, |panel, _| panel.selection = None);
    let path = panel.read_with(cx, |panel, cx| panel.reveal_in_file_manager_path(cx));
    assert_eq!(
        path.map(|path| path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())),
        Some(Some("root".to_string()))
    );
}

#[gpui::test]
async fn selected_file_project_path_is_none_for_directory(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "b", cx);
    assert_eq!(
        panel.read_with(cx, |panel, cx| panel.selected_file_project_path(cx)),
        None
    );
}

#[gpui::test]
async fn selected_file_project_path_returns_selected_file_path(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "b/c.txt", cx);
    let project_path = panel
        .read_with(cx, |panel, cx| panel.selected_file_project_path(cx))
        .expect("file path");
    assert_eq!(project_path.path.as_unix_str(), "b/c.txt");
}

#[gpui::test]
async fn effective_entries_with_no_selection_or_marks_is_empty(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    panel.update(cx, |panel, _| {
        panel.selection = None;
        panel.marked_entries.clear();
    });
    assert!(panel.read_with(cx, |panel, _| panel.effective_entries().is_empty()));
}

#[gpui::test]
async fn effective_entries_uses_selection_by_default(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let selection = selected_for(&panel, "b", cx);
    panel.update(cx, |panel, _| {
        panel.selection = Some(selection);
        panel.marked_entries.clear();
    });
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.effective_entries()),
        BTreeSet::from([selection])
    );
}

#[gpui::test]
async fn effective_entries_prefers_selection_when_single_mark_differs(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let selection = selected_for(&panel, "b", cx);
    let mark = selected_for(&panel, "a.txt", cx);
    panel.update(cx, |panel, _| {
        panel.selection = Some(selection);
        panel.marked_entries.clear();
        panel.marked_entries.push(mark);
    });
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.effective_entries()),
        BTreeSet::from([selection])
    );
}

#[gpui::test]
async fn effective_entries_uses_all_marks_when_multiple_marked(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let selection = selected_for(&panel, "b", cx);
    let first_mark = selected_for(&panel, "a.txt", cx);
    let second_mark = selected_for(&panel, "f.txt", cx);
    panel.update(cx, |panel, _| {
        panel.selection = Some(selection);
        panel.marked_entries.clear();
        panel.marked_entries.push(first_mark);
        panel.marked_entries.push(second_mark);
    });
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.effective_entries()),
        BTreeSet::from([first_mark, second_mark])
    );
}

#[gpui::test]
async fn disjoint_entries_drops_children_of_selected_directory(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let dir = selected_for(&panel, "b", cx);
    let child = selected_for(&panel, "b/c.txt", cx);
    let sibling = selected_for(&panel, "a.txt", cx);
    let entries = panel.read_with(cx, |panel, cx| {
        panel.disjoint_entries(BTreeSet::from([dir, child, sibling]), cx)
    });
    assert_eq!(entries, BTreeSet::from([dir, sibling]));
}

#[gpui::test]
async fn disjoint_entries_keeps_sibling_files_inside_selected_directory(cx: &mut TestAppContext) {
    let (panel, _fs, cx) =
        open_panel_with_tree(json!({"dir": {"first.txt": "", "second.txt": ""}}), cx).await;
    let dir = selected_for(&panel, "dir", cx);
    let first = selected_for(&panel, "dir/first.txt", cx);
    let second = selected_for(&panel, "dir/second.txt", cx);
    let entries = panel.read_with(cx, |panel, cx| {
        panel.disjoint_entries(BTreeSet::from([first, second]), cx)
    });
    assert_eq!(entries, BTreeSet::from([first, second]));
    assert!(!entries.contains(&dir));
}

#[gpui::test]
async fn resolve_entry_returns_input_without_folded_ancestors(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let leaf = selected_for(&panel, "b/c.txt", cx);
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.resolve_entry(leaf.entry_id)),
        leaf.entry_id
    );
}

#[gpui::test]
async fn resolve_entry_returns_active_folded_ancestor(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let leaf = selected_for(&panel, "b/c.txt", cx);
    let dir = selected_for(&panel, "b", cx);
    panel.update(cx, |panel, _| {
        panel.state.ancestors.insert(
            leaf.entry_id,
            folded(&[leaf.entry_id.to_usize(), dir.entry_id.to_usize()], 1),
        );
    });
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.resolve_entry(leaf.entry_id)),
        dir.entry_id
    );
}

#[gpui::test]
async fn marked_neighbours_reports_marked_entries_around_entry(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let previous = selected_for(&panel, "", cx);
    let entry = selected_for(&panel, "b", cx);
    panel.update(cx, |panel, _| {
        panel.marked_entries.clear();
        panel.marked_entries.push(previous);
    });
    let neighbors = panel.read_with(cx, |panel, _| {
        panel.marked_neighbours(entry.entry_id, entry.worktree_id)
    });
    assert!(neighbors.0);
    assert!(!neighbors.1);
}

#[gpui::test]
async fn marked_neighbours_false_for_unknown_entry(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let entry = selected_for(&panel, "b", cx);
    let neighbors = panel.read_with(cx, |panel, _| {
        panel.marked_neighbours(NEW_ENTRY_ID, entry.worktree_id)
    });
    assert_eq!(neighbors, (false, false));
}

#[gpui::test]
async fn entry_at_index_returns_first_visible_entry(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let first = panel.read_with(cx, |panel, _| {
        panel
            .entry_at_index(0)
            .map(|(worktree_id, entry)| (worktree_id, entry.path.as_unix_str().to_string()))
    });
    assert_eq!(first.map(|(_, path)| path), Some("".to_string()));
}

#[gpui::test]
async fn entry_at_index_out_of_bounds_is_none(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    panel.read_with(cx, |panel, _| {
        assert!(panel.entry_at_index(999).is_none());
    });
}

#[gpui::test]
async fn details_root_is_directory_at_depth_zero(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let details = details_for_path(&panel, "", cx);
    assert_eq!(details.filename, "root");
    assert_eq!(details.depth, 0);
    assert_eq!(details.kind, EntryKind::Dir);
    assert!(details.is_expanded);
}

#[gpui::test]
async fn details_file_has_file_kind_and_parent_depth(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let details = details_for_path(&panel, "a.txt", cx);
    assert_eq!(details.filename, "a.txt");
    assert_eq!(details.depth, 1);
    assert_eq!(details.kind, EntryKind::File);
    assert!(!details.is_expanded);
}

#[gpui::test]
async fn details_reflect_selection_and_mark_flags(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_and_mark_entry(&panel, "a.txt", cx);
    let details = details_for_path(&panel, "a.txt", cx);
    assert!(details.is_selected);
    assert!(details.is_marked);
    let other = details_for_path(&panel, "f.txt", cx);
    assert!(!other.is_selected);
    assert!(!other.is_marked);
}

#[gpui::test]
async fn details_expanded_directory_reports_expanded_state(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    assert!(!details_for_path(&panel, "b", cx).is_expanded);
    let entry_id = selected_for(&panel, "b", cx).entry_id;
    panel.update_in(cx, |panel, window, cx| {
        panel.toggle_expanded(entry_id, window, cx)
    });
    cx.run_until_parked();
    assert!(details_for_path(&panel, "b", cx).is_expanded);
}

#[gpui::test]
async fn details_nested_file_after_expand_has_depth_two(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let entry_id = selected_for(&panel, "b", cx).entry_id;
    panel.update_in(cx, |panel, window, cx| {
        panel.toggle_expanded(entry_id, window, cx)
    });
    cx.run_until_parked();
    let details = details_for_path(&panel, "b/c.txt", cx);
    assert_eq!(details.filename, "c.txt");
    assert_eq!(details.depth, 2);
    assert_eq!(details.kind, EntryKind::File);
}

#[gpui::test]
async fn details_use_marked_cut_style_after_cut(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "a.txt", cx);
    panel.update_in(cx, |panel, window, cx| panel.cut(&Cut, window, cx));
    let details = details_for_path(&panel, "a.txt", cx);
    assert!(details.is_cut);
    let other = details_for_path(&panel, "f.txt", cx);
    assert!(!other.is_cut);
}

#[gpui::test]
async fn details_copy_does_not_mark_entries_as_cut(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "a.txt", cx);
    panel.update_in(cx, |panel, window, cx| panel.copy(&Copy, window, cx));
    assert!(!details_for_path(&panel, "a.txt", cx).is_cut);
}

fn ensure_initialized(cx: &mut TestAppContext) {
    let initialized = cx.update(|cx| cx.has_global::<SettingsStore>());
    if !initialized {
        init_test(cx);
    }
}

#[gpui::test]
async fn sort_order_upper_setting_orders_uppercase_before_lowercase(cx: &mut TestAppContext) {
    init_panel_sort_order(ProjectPanelSortOrder::Upper, cx);
    let (panel, _fs, cx) = open_panel_with_tree(
        json!({"a.txt": "", "A.txt": "", "b.txt": "", "B.txt": ""}),
        cx,
    )
    .await;
    let names: Vec<String> = visible_names(&panel, cx)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, vec!["root", "A.txt", "B.txt", "a.txt", "b.txt"]);
}

#[gpui::test]
async fn sort_order_lower_setting_orders_lowercase_before_uppercase(cx: &mut TestAppContext) {
    init_panel_sort_order(ProjectPanelSortOrder::Lower, cx);
    let (panel, _fs, cx) = open_panel_with_tree(
        json!({"a.txt": "", "A.txt": "", "b.txt": "", "B.txt": ""}),
        cx,
    )
    .await;
    let names: Vec<String> = visible_names(&panel, cx)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, vec!["root", "a.txt", "b.txt", "A.txt", "B.txt"]);
}

#[gpui::test]
async fn sort_order_unicode_setting_orders_by_codepoint(cx: &mut TestAppContext) {
    init_panel_sort_order(ProjectPanelSortOrder::Unicode, cx);
    let (panel, _fs, cx) = open_panel_with_tree(
        json!({"a.txt": "", "A.txt": "", "b.txt": "", "B.txt": ""}),
        cx,
    )
    .await;
    let names: Vec<String> = visible_names(&panel, cx)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, vec!["root", "A.txt", "B.txt", "a.txt", "b.txt"]);
}

#[gpui::test]
async fn sort_mode_setting_mixed_interleaves_directories_and_files(cx: &mut TestAppContext) {
    init_panel_sort_mode(ProjectPanelSortMode::Mixed, cx);
    let (panel, _fs, cx) = open_panel_with_tree(
        json!({"z.txt": "", "alpha": {}, "a.txt": "", "beta": {}}),
        cx,
    )
    .await;
    let names: Vec<String> = visible_names(&panel, cx)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, vec!["root", "a.txt", "alpha", "beta", "z.txt"]);
}

#[gpui::test]
async fn sort_mode_setting_files_first_puts_files_before_directories(cx: &mut TestAppContext) {
    init_panel_sort_mode(ProjectPanelSortMode::FilesFirst, cx);
    let (panel, _fs, cx) = open_panel_with_tree(
        json!({"z.txt": "", "alpha": {}, "a.txt": "", "beta": {}}),
        cx,
    )
    .await;
    let names: Vec<String> = visible_names(&panel, cx)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, vec!["root", "a.txt", "z.txt", "alpha", "beta"]);
}

#[gpui::test]
async fn sort_mode_setting_directories_first_puts_directories_before_files(
    cx: &mut TestAppContext,
) {
    init_panel_sort_mode(ProjectPanelSortMode::DirectoriesFirst, cx);
    let (panel, _fs, cx) = open_panel_with_tree(
        json!({"z.txt": "", "alpha": {}, "a.txt": "", "beta": {}}),
        cx,
    )
    .await;
    let names: Vec<String> = visible_names(&panel, cx)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, vec!["root", "alpha", "beta", "a.txt", "z.txt"]);
}

#[gpui::test]
async fn hide_hidden_setting_hides_dotfiles(cx: &mut TestAppContext) {
    init_panel_hidden(true, cx);
    let (panel, _fs, cx) = open_panel_with_tree(
        json!({".hidden": "", "visible.txt": "", ".dir": {"inside.txt": ""}}),
        cx,
    )
    .await;
    let names: Vec<String> = visible_names(&panel, cx)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, vec!["root", "visible.txt"]);
}

#[gpui::test]
async fn hide_hidden_setting_off_shows_dotfiles(cx: &mut TestAppContext) {
    init_panel_hidden(false, cx);
    let (panel, _fs, cx) = open_panel_with_tree(
        json!({".hidden": "", "visible.txt": "", ".dir": {"inside.txt": ""}}),
        cx,
    )
    .await;
    let names: Vec<String> = visible_names(&panel, cx)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, vec!["root", ".dir", ".hidden", "visible.txt"]);
}

#[gpui::test]
async fn hide_gitignore_setting_hides_gitignored_file(cx: &mut TestAppContext) {
    init_test(cx);
    cx.update(|cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings
                    .project_panel
                    .get_or_insert_default()
                    .hide_gitignore = Some(false);
                settings.project_panel.get_or_insert_default().hide_hidden = Some(false);
            });
        });
    });
    let (panel, _fs, cx) = open_panel_with_tree(
        json!({".gitignore": "ignored.txt\n", "ignored.txt": "", "kept.txt": ""}),
        cx,
    )
    .await;
    let names: Vec<String> = visible_names(&panel, cx)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert!(names.contains(&"ignored.txt".to_string()));
    assert!(names.contains(&"kept.txt".to_string()));
}

fn init_panel_sort_order(order: ProjectPanelSortOrder, cx: &mut TestAppContext) {
    ensure_initialized(cx);
    cx.update(|cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.project_panel.get_or_insert_default().sort_order = Some(order);
            });
        });
    });
}

fn init_panel_sort_mode(mode: ProjectPanelSortMode, cx: &mut TestAppContext) {
    ensure_initialized(cx);
    cx.update(|cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.project_panel.get_or_insert_default().sort_mode = Some(mode);
            });
        });
    });
}

fn init_panel_hidden(hidden: bool, cx: &mut TestAppContext) {
    ensure_initialized(cx);
    cx.update(|cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.project_panel.get_or_insert_default().hide_hidden = Some(hidden);
            });
        });
    });
}

#[gpui::test]
async fn context_menu_deploys_at_mouse_position_without_anchor(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let entry_id = selected_for(&panel, "a.txt", cx).entry_id;
    let mouse = point(px(42.), px(17.));
    panel.update_in(cx, |panel, window, cx| {
        panel.deploy_context_menu(ContextMenuPlacement::AtMouse(mouse), entry_id, window, cx);
    });
    panel.read_with(cx, |panel, _| {
        let menu = panel.context_menu.as_ref().expect("context menu");
        assert_eq!(menu.position, mouse);
        assert_eq!(menu.anchor, None);
    });
}

#[gpui::test]
async fn context_menu_for_entry_selects_entry_and_anchors_to_corner(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let target = selected_for(&panel, "a.txt", cx);
    panel.update(cx, |panel, _| panel.selection = None);
    panel.update_in(cx, |panel, window, cx| {
        panel.deploy_context_menu(ContextMenuPlacement::AtEntry, target.entry_id, window, cx);
    });
    panel.read_with(cx, |panel, _| {
        assert_eq!(panel.selection, Some(target));
        let menu = panel.context_menu.as_ref().expect("context menu");
        assert!(menu.anchor.is_some());
    });
}

#[gpui::test]
async fn context_menu_is_some_when_opened_with_selection(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    perform_step(&panel, Step::First, cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.open_context_menu(&OpenContextMenu, window, cx);
    });
    cx.run_until_parked();
    assert!(panel.read_with(cx, |panel, _| panel.context_menu.is_some()));
}

#[gpui::test]
async fn context_menu_open_without_selection_uses_worktree_root(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let root = selected_for(&panel, "", cx);
    panel.update(cx, |panel, _| panel.selection = None);
    panel.update_in(cx, |panel, window, cx| {
        panel.open_context_menu(&OpenContextMenu, window, cx);
    });
    cx.run_until_parked();
    panel.read_with(cx, |panel, _| {
        assert_eq!(panel.selection, Some(root));
        assert!(panel.context_menu.is_some());
    });
}

#[gpui::test]
async fn panel_dispatch_context_is_editing_when_filename_editor_focused(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    perform_step(&panel, Step::First, cx);
    panel.update_in(cx, |panel, window, cx| panel.new_file(&NewFile, window, cx));
    cx.run_until_parked();
    let context = panel.update_in(cx, |panel, window, cx| panel.dispatch_context(window, cx));
    assert!(context.contains("editing"));
    assert!(!context.contains("not_editing"));
}

#[gpui::test]
async fn panel_dispatch_context_is_not_editing_when_panel_focused(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    perform_step(&panel, Step::First, cx);
    let context = panel.update_in(cx, |panel, window, cx| panel.dispatch_context(window, cx));
    assert!(context.contains("not_editing"));
    assert!(!context.contains("editing"));
}

#[gpui::test]
async fn panel_open_on_directory_toggles_expansion(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "b", cx);
    panel.update_in(cx, |panel, window, cx| panel.open(&Open, window, cx));
    cx.run_until_parked();
    assert!(
        visible_names(&panel, cx)
            .iter()
            .any(|(name, _)| name == "c.txt")
    );
    panel.update_in(cx, |panel, window, cx| panel.open(&Open, window, cx));
    cx.run_until_parked();
    assert!(
        !visible_names(&panel, cx)
            .iter()
            .any(|(name, _)| name == "c.txt")
    );
}

#[gpui::test]
async fn panel_open_permanent_on_directory_toggles_expansion(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "d", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.open_permanent(&OpenPermanent, window, cx)
    });
    cx.run_until_parked();
    assert!(
        visible_names(&panel, cx)
            .iter()
            .any(|(name, _)| name == "e.txt")
    );
}

#[gpui::test]
async fn panel_select_first_when_list_empty_keeps_no_selection(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    panel.update(cx, |panel, _| {
        panel.state.visible_entries.clear();
        panel.selection = None;
    });
    perform_step(&panel, Step::First, cx);
    assert_eq!(panel.read_with(cx, |panel, _| panel.selection), None);
}

#[gpui::test]
async fn cut_and_paste_in_the_same_directory_keeps_the_file(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    select_entry(&panel, "b/c.txt", cx);
    panel.update_in(cx, |panel, window, cx| panel.cut(&Cut, window, cx));
    panel.update_in(cx, |panel, window, cx| panel.paste(&Paste, window, cx));
    cx.executor().run_until_parked();

    assert!(fs.is_file(Path::new(path!("/root/b/c.txt"))).await);
    assert!(!fs.is_file(Path::new(path!("/root/b/c copy.txt"))).await);
}

#[gpui::test]
async fn pasting_two_same_named_files_keeps_both(cx: &mut TestAppContext) {
    let (panel, fs, cx) = open_panel_with_tree(
        json!({
            "a": { "notes.txt": "from a" },
            "b": { "notes.txt": "from b" },
            "c": {},
        }),
        cx,
    )
    .await;
    for directory in ["a", "b"] {
        let entry_id = selected_for(&panel, directory, cx).entry_id;
        panel.update_in(cx, |panel, window, cx| {
            panel.toggle_expanded(entry_id, window, cx)
        });
        cx.run_until_parked();
    }
    let first = selected_for(&panel, "a/notes.txt", cx);
    let second = selected_for(&panel, "b/notes.txt", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.selection = Some(second);
        panel.marked_entries = vec![first, second];
        panel.copy(&Copy, window, cx);
        panel.marked_entries.clear();
    });
    select_entry(&panel, "c", cx);
    panel.update_in(cx, |panel, window, cx| panel.paste(&Paste, window, cx));
    cx.executor().run_until_parked();

    let mut contents = Vec::new();
    for name in [path!("/root/c/notes.txt"), path!("/root/c/notes copy.txt")] {
        contents.push(fs.load(Path::new(name)).await.ok());
    }
    contents.sort();
    assert_eq!(
        contents,
        [Some("from a".to_string()), Some("from b".to_string())]
    );
}

#[gpui::test]
async fn deleting_a_folder_warns_about_unsaved_files_inside_it(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let project = panel.read_with(cx, |panel, _| panel.project.clone());
    let worktree_id = selected_for(&panel, "b", cx).worktree_id;
    let buffer = project
        .update(cx, |project, cx| {
            project.open_buffer((worktree_id, rel_path("b/c.txt")), cx)
        })
        .await
        .expect("open the buffer");
    buffer.update(cx, |buffer, cx| buffer.edit([(0..0, "unsaved")], None, cx));
    cx.run_until_parked();

    select_entry(&panel, "b", cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.delete(&Delete { skip_prompt: false }, window, cx)
    });
    let (message, _) = cx.pending_prompt().expect("delete prompt");
    assert_eq!(
        message,
        "Are you sure you want to permanently delete `b`?\n\n\
         It has unsaved changes, which will be lost."
    );
}
