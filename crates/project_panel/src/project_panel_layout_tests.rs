use super::*;
use crate::project_panel_tests::init_test;
use git::status::TrackedSummary;
use gpui::{TestAppContext, VisualTestContext, point, size};
use project::FakeFs;
use serde_json::json;
use settings::SettingsStore;
use util::paths::PathStyle;
use workspace::MultiWorkspace;

macro_rules! content_metrics_tests {
    ($($name:ident: $density:expr, $x:expr, $top:expr, $bottom:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(
                    ProjectPanelContentMetrics::for_density($density),
                    ProjectPanelContentMetrics {
                        inset_x: px($x),
                        inset_top: px($top),
                        inset_bottom: px($bottom),
                    }
                );
            }
        )*
    };
}

content_metrics_tests! {
    compact_content_metrics_use_tight_insets: UiDensity::Compact, 4., 4., 2.;
    default_content_metrics_use_standard_insets: UiDensity::Default, 6., 6., 4.;
    comfortable_content_metrics_use_standard_insets: UiDensity::Comfortable, 6., 6., 4.;
}

#[test]
fn compact_content_metrics_are_tighter_than_default() {
    let compact = ProjectPanelContentMetrics::for_density(UiDensity::Compact);
    let default = ProjectPanelContentMetrics::for_density(UiDensity::Default);
    assert!(compact.inset_x <= default.inset_x);
    assert!(compact.inset_top <= default.inset_top);
    assert!(compact.inset_bottom <= default.inset_bottom);
    assert!(compact.inset_x < default.inset_x);
}

#[test]
fn content_metrics_keep_positive_padding_at_every_density() {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        let metrics = ProjectPanelContentMetrics::for_density(density);
        assert!(metrics.inset_x > Pixels::ZERO);
        assert!(metrics.inset_top > Pixels::ZERO);
        assert!(metrics.inset_bottom > Pixels::ZERO);
    }
}

macro_rules! row_metrics_tests {
    ($($name:ident: $density:expr, $row:expr, $left:expr, $vertical:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(
                    TreeRowMetrics::for_density($density),
                    TreeRowMetrics {
                        row_height: px($row),
                        inset_left: px($left),
                        inset_vertical: px($vertical),
                    }
                );
            }
        )*
    };
}

row_metrics_tests! {
    compact_row_metrics_are_short_and_tight: UiDensity::Compact, 22., 8., 2.;
    default_row_metrics_use_standard_spacing: UiDensity::Default, 24., 12., 4.;
    comfortable_row_metrics_use_standard_spacing: UiDensity::Comfortable, 24., 12., 4.;
}

#[test]
fn compact_rows_are_shorter_than_default_rows() {
    let compact = TreeRowMetrics::for_density(UiDensity::Compact);
    let default = TreeRowMetrics::for_density(UiDensity::Default);
    assert!(compact.row_height < default.row_height);
    assert!(compact.inset_left < default.inset_left);
    assert!(compact.inset_vertical < default.inset_vertical);
}

#[test]
fn compact_comfortable_entry_height_is_22() {
    let metrics = TreeRowMetrics::for_density(UiDensity::Compact);
    assert_eq!(
        metrics.entry_height(ProjectPanelEntrySpacing::Comfortable),
        px(22.)
    );
}

#[test]
fn compact_standard_entry_height_is_20() {
    let metrics = TreeRowMetrics::for_density(UiDensity::Compact);
    assert_eq!(
        metrics.entry_height(ProjectPanelEntrySpacing::Standard),
        px(20.)
    );
}

#[test]
fn default_comfortable_entry_height_is_24() {
    let metrics = TreeRowMetrics::for_density(UiDensity::Default);
    assert_eq!(
        metrics.entry_height(ProjectPanelEntrySpacing::Comfortable),
        px(24.)
    );
}

#[test]
fn default_standard_entry_height_is_22() {
    let metrics = TreeRowMetrics::for_density(UiDensity::Default);
    assert_eq!(
        metrics.entry_height(ProjectPanelEntrySpacing::Standard),
        px(22.)
    );
}

#[test]
fn comfortable_standard_entry_height_is_22() {
    let metrics = TreeRowMetrics::for_density(UiDensity::Comfortable);
    assert_eq!(
        metrics.entry_height(ProjectPanelEntrySpacing::Standard),
        px(22.)
    );
}

#[test]
fn standard_spacing_is_two_pixels_shorter_than_comfortable() {
    let metrics = TreeRowMetrics::for_density(UiDensity::Default);
    assert_eq!(
        metrics.entry_height(ProjectPanelEntrySpacing::Comfortable)
            - metrics.entry_height(ProjectPanelEntrySpacing::Standard),
        TREE_STANDARD_SPACING_REDUCTION
    );
}

macro_rules! control_left_tests {
    ($($name:ident: $density:expr, $indent:expr, $depth:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let metrics = TreeRowMetrics::for_density($density);
                assert_eq!(
                    metrics.control_left(px($indent), $depth),
                    px($expected)
                );
            }
        )*
    };
}

control_left_tests! {
    compact_control_left_at_root_with_16px_indent: UiDensity::Compact, 16., 0, 8.;
    compact_control_left_at_depth_1_with_16px_indent: UiDensity::Compact, 16., 1, 24.;
    compact_control_left_at_depth_2_with_16px_indent: UiDensity::Compact, 16., 2, 40.;
    compact_control_left_at_depth_3_with_16px_indent: UiDensity::Compact, 16., 3, 56.;
    default_control_left_at_root_with_16px_indent: UiDensity::Default, 16., 0, 12.;
    default_control_left_at_depth_1_with_16px_indent: UiDensity::Default, 16., 1, 28.;
    default_control_left_at_depth_2_with_22px_indent: UiDensity::Default, 22., 2, 56.;
    default_control_left_at_depth_3_with_22px_indent: UiDensity::Default, 22., 3, 78.;
}

#[test]
fn control_left_grows_linearly_with_depth() {
    let metrics = TreeRowMetrics::for_density(UiDensity::Default);
    let indent = px(19.);
    let root = metrics.control_left(indent, 0);
    let depth_1 = metrics.control_left(indent, 1);
    let depth_2 = metrics.control_left(indent, 2);
    assert_eq!(depth_1 - root, indent);
    assert_eq!(depth_2 - depth_1, indent);
}

macro_rules! control_to_renderer_tests {
    ($($name:ident: $indent:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(
                    TreeRowMetrics::control_to_renderer(px($indent)),
                    px($expected)
                );
            }
        )*
    };
}

control_to_renderer_tests! {
    renderer_offset_clamps_zero_indent: 0., 18.;
    renderer_offset_clamps_small_indent: 10., 18.;
    renderer_offset_clamps_indent_below_minimum: 17., 18.;
    renderer_offset_equals_minimum_at_18: 18., 18.;
    renderer_offset_keeps_larger_indent: 22., 22.;
    renderer_offset_keeps_32px_indent: 32., 32.;
    renderer_offset_keeps_100px_indent: 100., 100.;
}

macro_rules! control_to_content_gap_tests {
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

control_to_content_gap_tests! {
    content_gap_at_zero_indent_is_five: 0., 5.;
    content_gap_at_16px_indent_is_five: 16., 5.;
    content_gap_at_minimum_indent_is_five: 18., 5.;
    content_gap_at_22px_indent_is_nine: 22., 9.;
    content_gap_at_30px_indent_is_seventeen: 30., 17.;
}

macro_rules! selection_left_tests {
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

selection_left_tests! {
    compact_selection_left_at_root_without_chevron: UiDensity::Compact, 16., 0, false, 8.;
    compact_selection_left_at_root_with_chevron: UiDensity::Compact, 16., 0, true, 12.;
    default_selection_left_at_root_without_chevron: UiDensity::Default, 16., 0, false, 12.;
    default_selection_left_at_root_with_chevron: UiDensity::Default, 16., 0, true, 12.;
    compact_selection_left_at_depth_1_without_chevron: UiDensity::Compact, 16., 1, false, 12.;
    compact_selection_left_at_depth_1_with_chevron: UiDensity::Compact, 16., 1, true, 12.;
    default_selection_left_at_depth_1_without_chevron: UiDensity::Default, 16., 1, false, 12.;
    default_selection_left_at_depth_2_without_chevron: UiDensity::Default, 16., 2, false, 12.;
}

#[test]
fn selection_left_never_exceeds_the_selection_inset() {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        let metrics = TreeRowMetrics::for_density(density);
        for indent in [0., 8., 16., 18., 22., 30.] {
            for depth in 0..6 {
                for chevron in [false, true] {
                    assert!(
                        metrics.selection_left(px(indent), depth, chevron) <= TREE_SELECTION_INSET
                    );
                }
            }
        }
    }
}

#[test]
fn compact_guide_left_is_centered_on_the_icon() {
    let metrics = TreeRowMetrics::for_density(UiDensity::Compact);
    assert_eq!(metrics.guide_left(), px(16.));
    assert_eq!(
        metrics.guide_left(),
        metrics.control_left(px(0.), 0) + TREE_ICON_SIZE / 2.
    );
}

#[test]
fn default_guide_left_is_centered_on_the_icon() {
    let metrics = TreeRowMetrics::for_density(UiDensity::Default);
    assert_eq!(metrics.guide_left(), px(20.));
    assert_eq!(
        metrics.guide_left(),
        metrics.control_left(px(0.), 0) + TREE_ICON_SIZE / 2.
    );
}

#[test]
fn compact_end_slot_padding_doubles_for_tight_inset() {
    let metrics = TreeRowMetrics::for_density(UiDensity::Compact);
    assert_eq!(metrics.end_slot_padding(), px(8.));
}

#[test]
fn default_end_slot_padding_keeps_four_pixels() {
    let metrics = TreeRowMetrics::for_density(UiDensity::Default);
    assert_eq!(metrics.end_slot_padding(), px(4.));
}

#[test]
fn end_slot_padding_is_increased_by_the_missing_selection_inset() {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        let metrics = TreeRowMetrics::for_density(density);
        let expected =
            (TREE_SELECTION_INSET - metrics.inset_left).max(Pixels::ZERO) + TREE_END_SLOT_PADDING;
        assert_eq!(metrics.end_slot_padding(), expected);
    }
}

#[test]
fn icon_text_gap_is_small_and_positive() {
    assert!(TREE_ICON_TEXT_GAP > Pixels::ZERO);
    assert!(TREE_ICON_TEXT_GAP < TREE_ICON_SIZE);
}

fn ancestor_ids() -> Vec<ProjectEntryId> {
    vec![
        ProjectEntryId::from_usize(10),
        ProjectEntryId::from_usize(20),
        ProjectEntryId::from_usize(30),
    ]
}

fn folded_ancestors(depth: usize) -> FoldedAncestors {
    FoldedAncestors {
        current_ancestor_depth: depth,
        ancestors: ancestor_ids(),
    }
}

#[test]
fn folded_ancestors_max_depth_is_ancestor_count() {
    assert_eq!(FoldedAncestors::default().max_ancestor_depth(), 0);
    assert_eq!(folded_ancestors(0).max_ancestor_depth(), 3);
}

#[test]
fn folded_ancestors_active_ancestor_is_none_at_depth_zero() {
    assert_eq!(folded_ancestors(0).active_ancestor(), None);
}

#[test]
fn folded_ancestors_active_ancestor_returns_second_for_depth_one() {
    assert_eq!(
        folded_ancestors(1).active_ancestor(),
        Some(ProjectEntryId::from_usize(20))
    );
}

#[test]
fn folded_ancestors_active_ancestor_returns_last_for_depth_two() {
    assert_eq!(
        folded_ancestors(2).active_ancestor(),
        Some(ProjectEntryId::from_usize(30))
    );
}

#[test]
fn folded_ancestors_active_ancestor_is_none_past_the_last_ancestor() {
    assert_eq!(folded_ancestors(3).active_ancestor(), None);
}

#[test]
fn folded_ancestors_active_index_at_depth_zero_is_last() {
    assert_eq!(folded_ancestors(0).active_index(), 2);
}

#[test]
fn folded_ancestors_active_index_at_depth_one_is_middle() {
    assert_eq!(folded_ancestors(1).active_index(), 1);
}

#[test]
fn folded_ancestors_active_index_at_depth_two_is_first() {
    assert_eq!(folded_ancestors(2).active_index(), 0);
}

#[test]
fn folded_ancestors_active_index_saturates_for_deep_depth() {
    assert_eq!(folded_ancestors(10).active_index(), 0);
}

#[test]
fn folded_ancestors_set_active_index_zero_selects_deepest_depth() {
    let mut ancestors = folded_ancestors(0);
    assert!(ancestors.set_active_index(0));
    assert_eq!(ancestors.current_ancestor_depth, 2);
}

#[test]
fn folded_ancestors_set_active_index_one_selects_middle_depth() {
    let mut ancestors = folded_ancestors(2);
    assert!(ancestors.set_active_index(1));
    assert_eq!(ancestors.current_ancestor_depth, 1);
}

#[test]
fn folded_ancestors_set_active_index_two_selects_shallowest_depth() {
    let mut ancestors = folded_ancestors(2);
    assert!(ancestors.set_active_index(2));
    assert_eq!(ancestors.current_ancestor_depth, 0);
}

#[test]
fn folded_ancestors_set_active_index_returns_false_when_unchanged() {
    let mut ancestors = folded_ancestors(1);
    assert!(!ancestors.set_active_index(1));
    assert_eq!(ancestors.current_ancestor_depth, 1);
}

#[test]
fn folded_ancestors_set_active_index_clamps_overflowing_index() {
    let mut ancestors = folded_ancestors(2);
    assert!(ancestors.set_active_index(99));
    assert_eq!(ancestors.current_ancestor_depth, 0);
}

#[test]
fn folded_ancestors_active_component_at_depth_zero_returns_last_component() {
    assert_eq!(
        folded_ancestors(0).active_component("one/two/three"),
        Some("three".to_string())
    );
}

#[test]
fn folded_ancestors_active_component_at_depth_one_returns_middle_component() {
    assert_eq!(
        folded_ancestors(1).active_component("one/two/three"),
        Some("two".to_string())
    );
}

#[test]
fn folded_ancestors_active_component_at_depth_two_returns_first_component() {
    assert_eq!(
        folded_ancestors(2).active_component("one/two/three"),
        Some("one".to_string())
    );
}

#[test]
fn folded_ancestors_active_component_returns_none_for_missing_component() {
    assert_eq!(folded_ancestors(0).active_component("one/two"), None);
}

#[test]
fn folded_ancestors_active_component_returns_none_for_empty_name() {
    assert_eq!(folded_ancestors(0).active_component(""), None);
}

#[test]
fn folded_ancestors_active_component_returns_none_for_single_component_at_depth_one() {
    assert_eq!(folded_ancestors(1).active_component("one"), None);
}

macro_rules! capped_count_tests {
    ($($name:ident: $count:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(DiagnosticCount::capped_count($count), $expected);
            }
        )*
    };
}

capped_count_tests! {
    capped_count_formats_zero: 0, "0";
    capped_count_formats_one: 1, "1";
    capped_count_formats_nine: 9, "9";
    capped_count_formats_ten: 10, "10";
    capped_count_formats_forty_nine: 49, "49";
    capped_count_formats_fifty: 50, "50";
    capped_count_formats_ninety_eight: 98, "98";
    capped_count_formats_ninety_nine: 99, "99";
    capped_count_formats_one_hundred_as_99_plus: 100, "99+";
    capped_count_formats_one_hundred_one_as_99_plus: 101, "99+";
    capped_count_formats_999_as_99_plus: 999, "99+";
    capped_count_formats_max_as_99_plus: usize::MAX, "99+";
}

#[test]
fn capped_error_count_formats_small_errors() {
    let count = DiagnosticCount {
        error_count: 5,
        warning_count: 0,
    };
    assert_eq!(count.capped_error_count(), "5");
}

#[test]
fn capped_error_count_caps_large_errors() {
    let count = DiagnosticCount {
        error_count: 150,
        warning_count: 0,
    };
    assert_eq!(count.capped_error_count(), "99+");
}

#[test]
fn capped_warning_count_formats_small_warnings() {
    let count = DiagnosticCount {
        error_count: 0,
        warning_count: 7,
    };
    assert_eq!(count.capped_warning_count(), "7");
}

#[test]
fn capped_warning_count_caps_large_warnings() {
    let count = DiagnosticCount {
        error_count: 0,
        warning_count: 250,
    };
    assert_eq!(count.capped_warning_count(), "99+");
}

#[test]
fn diagnostic_count_default_is_zeroed() {
    let count = DiagnosticCount::default();
    assert_eq!(count.error_count, 0);
    assert_eq!(count.warning_count, 0);
    assert_eq!(count.capped_error_count(), "0");
    assert_eq!(count.capped_warning_count(), "0");
}

#[test]
fn inactive_selection_uses_faded_grayscale_on_transparent_background() {
    let selection = hsla(0.6, 0.8, 0.5, 1.0);
    let panel = hsla(0.2, 0.3, 0.4, 1.0);
    let result = inactive_selection_color(hsla(0., 0., 0., 0.), panel, selection);
    assert_eq!(
        result,
        selection
            .grayscale()
            .opacity(INACTIVE_SELECTION_FALLBACK_OPACITY)
    );
}

#[test]
fn inactive_selection_uses_faded_grayscale_when_element_matches_panel() {
    let selection = hsla(0.6, 0.8, 0.5, 1.0);
    let panel = hsla(0.2, 0.3, 0.4, 1.0);
    let result = inactive_selection_color(panel, panel, selection);
    assert_eq!(
        result,
        selection
            .grayscale()
            .opacity(INACTIVE_SELECTION_FALLBACK_OPACITY)
    );
}

#[test]
fn inactive_selection_keeps_element_background_when_it_differs_from_panel() {
    let selection = hsla(0.6, 0.8, 0.5, 1.0);
    let panel = hsla(0.2, 0.3, 0.4, 1.0);
    let element = hsla(0.1, 0.2, 0.3, 1.0);
    assert_eq!(inactive_selection_color(element, panel, selection), element);
}

#[test]
fn inactive_selection_fallback_changes_the_selection_color() {
    let selection = hsla(0.6, 0.8, 0.5, 1.0);
    let panel = gpui::transparent_black();
    let result = inactive_selection_color(gpui::transparent_black(), panel, selection);
    assert_ne!(result, selection);
}

#[test]
fn inactive_selection_fallback_reduces_opacity() {
    let selection = hsla(0.6, 0.8, 0.5, 1.0);
    let result = inactive_selection_color(hsla(0., 0., 0., 0.), hsla(0., 0., 0., 1.), selection);
    assert_eq!(result.a, INACTIVE_SELECTION_FALLBACK_OPACITY);
}

#[test]
fn inactive_selection_fallback_is_grayscale() {
    let selection = hsla(0.6, 0.8, 0.5, 1.0);
    let result = inactive_selection_color(hsla(0., 0., 0., 0.), hsla(0., 0., 0., 1.), selection);
    assert_eq!(result.s, 0.);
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

#[test]
fn selection_pill_for_drag_target_uses_drop_target_colors() {
    let colors = sample_item_colors();
    let pill = selection_pill_colors(&colors, false, true, false, None);
    assert_eq!(pill.background, colors.drag_over);
    assert_eq!(pill.hover_background, colors.drag_over);
    assert_eq!(pill.border, gpui::transparent_black());
}

#[test]
fn selection_pill_for_unmarked_row_is_transparent_until_hovered() {
    let colors = sample_item_colors();
    let pill = selection_pill_colors(&colors, false, false, false, None);
    assert_eq!(pill.background, gpui::transparent_black());
    assert_eq!(pill.hover_background, colors.hover);
    assert_eq!(pill.border, gpui::transparent_black());
}

#[test]
fn selection_pill_for_unmarked_row_keeps_focused_border() {
    let colors = sample_item_colors();
    let pill = selection_pill_colors(&colors, false, false, false, Some(colors.focused));
    assert_eq!(pill.background, gpui::transparent_black());
    assert_eq!(pill.border, colors.focused);
}

#[test]
fn selection_pill_for_marked_focused_row_uses_marked_color() {
    let colors = sample_item_colors();
    let pill = selection_pill_colors(&colors, true, false, true, None);
    assert_eq!(pill.background, colors.marked);
    assert_eq!(pill.hover_background, colors.marked);
    assert_eq!(pill.border, gpui::transparent_black());
}

#[test]
fn selection_pill_for_marked_inactive_row_uses_inactive_color() {
    let colors = sample_item_colors();
    let pill = selection_pill_colors(&colors, true, false, false, None);
    assert_eq!(pill.background, colors.marked_inactive);
    assert_eq!(pill.hover_background, colors.marked_inactive);
    assert_eq!(pill.border, gpui::transparent_black());
}

#[test]
fn selection_pill_for_marked_focused_row_keeps_focused_border() {
    let colors = sample_item_colors();
    let pill = selection_pill_colors(&colors, true, false, true, Some(colors.focused));
    assert_eq!(pill.background, colors.marked);
    assert_eq!(pill.border, colors.focused);
}

#[test]
fn selection_pill_for_marked_inactive_row_keeps_focused_border() {
    let colors = sample_item_colors();
    let pill = selection_pill_colors(&colors, true, false, false, Some(colors.focused));
    assert_eq!(pill.background, colors.marked_inactive);
    assert_eq!(pill.border, colors.focused);
}

#[test]
fn selection_pill_for_drag_target_ignores_marked_and_focused_border() {
    let colors = sample_item_colors();
    let pill = selection_pill_colors(&colors, true, true, true, Some(colors.focused));
    assert_eq!(pill.background, colors.drag_over);
    assert_eq!(pill.hover_background, colors.drag_over);
    assert_eq!(pill.border, gpui::transparent_black());
}

#[test]
fn selection_pill_unmarked_hover_is_not_the_focused_border() {
    let colors = sample_item_colors();
    let pill = selection_pill_colors(&colors, false, false, false, Some(colors.focused));
    assert_ne!(pill.hover_background, colors.focused);
    assert_eq!(pill.hover_background, colors.hover);
}

#[test]
fn selection_pill_marked_backgrounds_are_distinct_from_the_cursor_border() {
    let colors = sample_item_colors();
    let focused = selection_pill_colors(&colors, true, false, true, Some(colors.focused));
    assert_ne!(focused.background, colors.focused);
    assert_eq!(focused.background, colors.marked);
}

fn exclusion_list() -> Vec<String> {
    vec!["target".to_string(), "node_modules".to_string()]
}

#[test]
fn excluding_a_new_directory_returns_false() {
    let mut directories = exclusion_list();
    assert!(!set_ide_directory_exclusion(&mut directories, "dist", true));
    assert_eq!(directories, vec!["target", "node_modules", "dist"]);
}

#[test]
fn excluding_an_already_excluded_directory_returns_true_without_duplicating() {
    let mut directories = exclusion_list();
    assert!(set_ide_directory_exclusion(
        &mut directories,
        "target",
        true
    ));
    assert_eq!(directories, vec!["node_modules", "target"]);
    assert_eq!(
        directories
            .iter()
            .filter(|entry| entry.as_str() == "target")
            .count(),
        1
    );
}

#[test]
fn canceling_an_excluded_directory_returns_true_and_removes_it() {
    let mut directories = exclusion_list();
    assert!(set_ide_directory_exclusion(
        &mut directories,
        "target",
        false
    ));
    assert_eq!(directories, vec!["node_modules"]);
}

#[test]
fn canceling_a_missing_exclusion_returns_false_and_keeps_list() {
    let mut directories = exclusion_list();
    assert!(!set_ide_directory_exclusion(
        &mut directories,
        "dist",
        false
    ));
    assert_eq!(directories, vec!["target", "node_modules"]);
}

#[test]
fn re_excluding_a_directory_appends_it_to_the_end() {
    let mut directories = exclusion_list();
    assert!(set_ide_directory_exclusion(
        &mut directories,
        "target",
        false
    ));
    assert!(!set_ide_directory_exclusion(
        &mut directories,
        "target",
        true
    ));
    assert_eq!(directories, vec!["node_modules", "target"]);
}

#[test]
fn excluding_a_directory_preserves_unrelated_entries() {
    let mut directories = vec!["one".to_string(), "two".to_string(), "three".to_string()];
    set_ide_directory_exclusion(&mut directories, "two", true);
    assert_eq!(directories, vec!["one", "three", "two"]);
}

#[test]
fn excluding_the_empty_directory_name_is_tracked() {
    let mut directories = Vec::new();
    assert!(!set_ide_directory_exclusion(&mut directories, "", true));
    assert_eq!(directories, vec![""]);
    assert!(set_ide_directory_exclusion(&mut directories, "", false));
    assert!(directories.is_empty());
}

#[test]
fn excluding_multiple_directories_keeps_each_independent() {
    let mut directories = Vec::new();
    set_ide_directory_exclusion(&mut directories, "a", true);
    set_ide_directory_exclusion(&mut directories, "b", true);
    set_ide_directory_exclusion(&mut directories, "a", false);
    assert_eq!(directories, vec!["b"]);
}

macro_rules! item_width_tests {
    ($($name:ident: $depth:expr, $chars:expr, $symlink:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(
                    item_width_estimate($depth, $chars, $symlink),
                    $expected
                );
            }
        )*
    };
}

item_width_tests! {
    item_width_at_root_is_text_length: 0, 5, false, 5;
    item_width_adds_two_per_depth: 1, 5, false, 7;
    item_width_at_depth_three_adds_six: 3, 5, false, 11;
    item_width_symlink_adds_two_at_root: 0, 5, true, 7;
    item_width_depth_and_symlink_add_together: 2, 4, true, 10;
    item_width_empty_text_at_root_is_zero: 0, 0, false, 0;
    item_width_empty_symlink_is_two: 0, 0, true, 2;
    item_width_ten_char_name_at_depth_four: 4, 10, false, 18;
}

#[test]
fn item_width_grows_with_depth() {
    assert!(item_width_estimate(2, 8, false) > item_width_estimate(1, 8, false));
    assert!(item_width_estimate(1, 8, false) > item_width_estimate(0, 8, false));
}

#[test]
fn item_width_grows_with_text_length() {
    assert!(item_width_estimate(2, 9, true) > item_width_estimate(2, 8, true));
}

fn selected_entry(worktree: usize, entry: usize) -> SelectedEntry {
    SelectedEntry {
        worktree_id: WorktreeId::from_usize(worktree),
        entry_id: ProjectEntryId::from_usize(entry),
    }
}

#[test]
fn copied_clipboard_entry_is_not_cut() {
    let entry = ClipboardEntry::Copied(BTreeSet::from([selected_entry(1, 2)]));
    assert!(!entry.is_cut());
}

#[test]
fn cut_clipboard_entry_is_cut() {
    let entry = ClipboardEntry::Cut(BTreeSet::from([selected_entry(1, 2)]));
    assert!(entry.is_cut());
}

#[test]
fn clipboard_entry_items_returns_copied_entries() {
    let items = BTreeSet::from([selected_entry(1, 2), selected_entry(1, 3)]);
    let entry = ClipboardEntry::Copied(items.clone());
    assert_eq!(entry.items(), &items);
}

#[test]
fn clipboard_entry_items_returns_cut_entries() {
    let items = BTreeSet::from([selected_entry(2, 4)]);
    let entry = ClipboardEntry::Cut(items.clone());
    assert_eq!(entry.items(), &items);
}

#[test]
fn into_copy_entry_turns_cut_into_copied_preserving_items() {
    let items = BTreeSet::from([selected_entry(3, 5)]);
    let copied = ClipboardEntry::Cut(items.clone()).into_copy_entry();
    assert!(!copied.is_cut());
    assert_eq!(copied.items(), &items);
}

#[test]
fn into_copy_entry_keeps_copied_entry_unchanged() {
    let items = BTreeSet::from([selected_entry(4, 6)]);
    let copied = ClipboardEntry::Copied(items.clone()).into_copy_entry();
    assert!(!copied.is_cut());
    assert_eq!(copied.items(), &items);
}

fn edit_state_with_leaf(leaf_entry_id: Option<ProjectEntryId>) -> EditState {
    EditState {
        worktree_id: WorktreeId::from_usize(1),
        entry_id: ProjectEntryId::from_usize(1),
        leaf_entry_id,
        is_dir: false,
        depth: 0,
        processing_filename: None,
        previously_focused: None,
        validation_state: ValidationState::None,
        temporarily_unfolded: None,
    }
}

#[test]
fn edit_state_without_leaf_is_a_new_entry() {
    assert!(edit_state_with_leaf(None).is_new_entry());
}

#[test]
fn edit_state_with_leaf_is_not_a_new_entry() {
    assert!(!edit_state_with_leaf(Some(ProjectEntryId::from_usize(9))).is_new_entry());
}

#[test]
fn edit_state_new_entry_flag_ignores_processing_filename() {
    let mut state = edit_state_with_leaf(None);
    state.processing_filename = Some(Arc::from(util::rel_path::rel_path("new.txt")));
    assert!(state.is_new_entry());
}

fn worktree_summary(added: usize, modified: usize, deleted: usize) -> GitSummary {
    GitSummary {
        worktree: TrackedSummary {
            added,
            modified,
            deleted,
        },
        ..Default::default()
    }
}

fn index_summary(added: usize, modified: usize, deleted: usize) -> GitSummary {
    GitSummary {
        index: TrackedSummary {
            added,
            modified,
            deleted,
        },
        ..Default::default()
    }
}

#[test]
fn git_status_indicator_reports_conflict_first() {
    let mut status = GitSummary::CONFLICT;
    status.untracked = 2;
    status.worktree = TrackedSummary::MODIFIED;
    status.index = TrackedSummary::DELETED;
    assert_eq!(git_status_indicator(status), Some(("!", Color::Conflict)));
}

#[test]
fn git_status_indicator_reports_untracked_second() {
    let mut status = GitSummary::UNTRACKED;
    status.worktree = TrackedSummary::MODIFIED;
    status.index = TrackedSummary::DELETED;
    assert_eq!(git_status_indicator(status), Some(("U", Color::Created)));
}

#[test]
fn git_status_indicator_reports_worktree_deleted() {
    let status = worktree_summary(0, 0, 1);
    assert_eq!(git_status_indicator(status), Some(("D", Color::Deleted)));
}

#[test]
fn git_status_indicator_reports_worktree_modified() {
    let status = worktree_summary(0, 1, 0);
    assert_eq!(git_status_indicator(status), Some(("M", Color::Modified)));
}

#[test]
fn git_status_indicator_reports_index_deleted() {
    let status = index_summary(0, 0, 1);
    assert_eq!(git_status_indicator(status), Some(("D", Color::Deleted)));
}

#[test]
fn git_status_indicator_reports_index_modified() {
    let status = index_summary(0, 1, 0);
    assert_eq!(git_status_indicator(status), Some(("M", Color::Modified)));
}

#[test]
fn git_status_indicator_reports_index_added() {
    let status = index_summary(1, 0, 0);
    assert_eq!(git_status_indicator(status), Some(("A", Color::Created)));
}

#[test]
fn git_status_indicator_returns_none_for_clean_entry() {
    assert_eq!(git_status_indicator(GitSummary::UNCHANGED), None);
}

#[test]
fn git_status_indicator_worktree_deleted_beats_worktree_modified() {
    let status = worktree_summary(1, 1, 1);
    assert_eq!(git_status_indicator(status), Some(("D", Color::Deleted)));
}

#[test]
fn git_status_indicator_worktree_modified_beats_index_added() {
    let mut status = index_summary(1, 0, 0);
    status.worktree = TrackedSummary::MODIFIED;
    assert_eq!(git_status_indicator(status), Some(("M", Color::Modified)));
}

#[test]
fn git_status_indicator_index_deleted_beats_index_modified() {
    let status = index_summary(1, 1, 1);
    assert_eq!(git_status_indicator(status), Some(("D", Color::Deleted)));
}

#[test]
fn git_status_indicator_index_modified_beats_index_added() {
    let status = index_summary(1, 1, 0);
    assert_eq!(git_status_indicator(status), Some(("M", Color::Modified)));
}

#[test]
fn project_panel_persistent_name_is_human_readable() {
    assert_eq!(<ProjectPanel as Panel>::persistent_name(), "Project Panel");
}

#[test]
fn project_panel_key_matches_storage_key() {
    assert_eq!(<ProjectPanel as Panel>::panel_key(), PROJECT_PANEL_KEY);
    assert_eq!(PROJECT_PANEL_KEY, "ProjectPanel");
}

#[test]
fn copy_modifier_uses_alt_on_macos() {
    let alt = Modifiers {
        alt: true,
        ..Default::default()
    };
    assert_eq!(
        ProjectPanel::is_copy_modifier_set(&alt),
        cfg!(target_os = "macos")
    );
}

#[test]
fn copy_modifier_uses_control_off_macos() {
    let control = Modifiers {
        control: true,
        ..Default::default()
    };
    assert_eq!(
        ProjectPanel::is_copy_modifier_set(&control),
        cfg!(not(target_os = "macos"))
    );
}

#[test]
fn copy_modifier_is_false_without_modifiers() {
    assert!(!ProjectPanel::is_copy_modifier_set(&Modifiers::none()));
}

#[test]
fn copy_modifier_ignores_shift_only() {
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    assert!(!ProjectPanel::is_copy_modifier_set(&shift));
}

async fn panel_workspace(
    cx: &mut TestAppContext,
) -> (
    Entity<ProjectPanel>,
    Entity<Workspace>,
    &mut VisualTestContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        "/root",
        json!({
            "a.txt": "",
            "empty": {},
            "src": {
                "main.rs": ""
            }
        }),
    )
    .await;
    let project = Project::test(fs, ["/root".as_ref()], cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let panel = workspace.update_in(cx, ProjectPanel::new);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_panel(panel.clone(), window, cx);
    });
    cx.run_until_parked();
    (panel, workspace, cx)
}

fn visible_selections(panel: &ProjectPanel) -> Vec<SelectedEntry> {
    let mut selections = Vec::new();
    for visible in &panel.state.visible_entries {
        for entry in visible.entries.iter() {
            selections.push(SelectedEntry {
                worktree_id: visible.worktree_id,
                entry_id: entry.id,
            });
        }
    }
    selections
}

fn entry_id_for_path(panel: &ProjectPanel, cx: &App, path: &str) -> (WorktreeId, ProjectEntryId) {
    let worktree_id = panel
        .state
        .visible_entries
        .first()
        .expect("a visible worktree")
        .worktree_id;
    let worktree = panel
        .project
        .read(cx)
        .worktree_for_id(worktree_id, cx)
        .expect("worktree exists");
    let entry = worktree
        .read(cx)
        .entry_for_path(util::rel_path::rel_path(path))
        .expect("entry exists");
    (worktree_id, entry.id)
}

fn selection_path(panel: &ProjectPanel, selection: SelectedEntry, cx: &App) -> String {
    let worktree = panel
        .project
        .read(cx)
        .worktree_for_id(selection.worktree_id, cx)
        .expect("worktree exists");
    let worktree = worktree.read(cx);
    let entry = worktree
        .entry_for_id(selection.entry_id)
        .expect("entry exists");
    entry.path.display(PathStyle::local()).into_owned()
}

#[gpui::test]
async fn project_panel_default_position_is_left(cx: &mut TestAppContext) {
    let (panel, _workspace, cx) = panel_workspace(cx).await;
    _workspace.update_in(cx, |_workspace, window, cx| {
        assert_eq!(panel.read(cx).position(window, cx), DockPosition::Left);
    });
}

#[gpui::test]
async fn project_panel_position_is_valid_left_and_right_only(cx: &mut TestAppContext) {
    let (panel, _workspace, cx) = panel_workspace(cx).await;
    panel.read_with(cx, |panel, _| {
        assert!(panel.position_is_valid(DockPosition::Left));
        assert!(panel.position_is_valid(DockPosition::Right));
        assert!(!panel.position_is_valid(DockPosition::Bottom));
    });
}

#[gpui::test]
async fn project_panel_default_size_comes_from_settings(cx: &mut TestAppContext) {
    let (panel, _workspace, cx) = panel_workspace(cx).await;
    let expected = cx.update(|_, cx| ProjectPanelSettings::get_global(cx).default_width);
    _workspace.update_in(cx, |_workspace, window, cx| {
        assert_eq!(panel.read(cx).default_size(window, cx), expected);
    });
}

#[gpui::test]
async fn project_panel_default_size_is_300_pixels(cx: &mut TestAppContext) {
    let (panel, _workspace, cx) = panel_workspace(cx).await;
    _workspace.update_in(cx, |_workspace, window, cx| {
        assert_eq!(panel.read(cx).default_size(window, cx), px(300.));
    });
}

#[gpui::test]
async fn new_project_panel_opens_300_pixels_wide(cx: &mut TestAppContext) {
    let (_panel, workspace, cx) = panel_workspace(cx).await;
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_panel::<ProjectPanel>(window, cx);
    });
    cx.run_until_parked();

    let island = cx
        .debug_bounds("tool_window_left")
        .expect("the project panel is open in the left dock");
    let column_gap = cx.update(|_, cx| ui::IslandMetrics::current(cx).half_column_gap() * 2.);
    assert_eq!(island.size.width + column_gap, px(300.));
}

#[gpui::test]
async fn project_panel_icon_is_file_tree_when_button_is_enabled(cx: &mut TestAppContext) {
    let (panel, _workspace, cx) = panel_workspace(cx).await;
    _workspace.update_in(cx, |_workspace, window, cx| {
        assert_eq!(panel.read(cx).icon(window, cx), Some(IconName::FileTree));
    });
}

#[gpui::test]
async fn project_panel_icon_disappears_when_button_is_disabled(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.project_panel.get_or_insert_default().button = Some(false);
        });
    });
    cx.run_until_parked();
    workspace.update_in(cx, |_workspace, window, cx| {
        assert_eq!(panel.read(cx).icon(window, cx), None);
    });
}

#[gpui::test]
async fn project_panel_icon_tooltip_is_stable(cx: &mut TestAppContext) {
    let (panel, _workspace, cx) = panel_workspace(cx).await;
    _workspace.update_in(cx, |_workspace, window, cx| {
        assert_eq!(
            panel.read(cx).icon_tooltip(window, cx),
            Some("Project Panel")
        );
    });
}

#[gpui::test]
async fn project_panel_activation_priority_is_one(cx: &mut TestAppContext) {
    let (panel, _workspace, cx) = panel_workspace(cx).await;
    panel.read_with(cx, |panel, _| {
        assert_eq!(panel.activation_priority(), 1);
    });
}

#[gpui::test]
async fn project_panel_toggle_action_is_toggle_focus(cx: &mut TestAppContext) {
    let (panel, _workspace, cx) = panel_workspace(cx).await;
    panel.read_with(cx, |panel, _| {
        assert!(
            panel
                .toggle_action()
                .partial_eq(&zed_actions::project_panel::ToggleFocus)
        );
    });
}

#[gpui::test]
async fn project_panel_exposes_hide_button_setting(cx: &mut TestAppContext) {
    let (panel, _workspace, cx) = panel_workspace(cx).await;
    panel.read_with(cx, |panel, cx| {
        assert!(panel.hide_button_setting(cx).is_some());
    });
}

#[gpui::test]
async fn project_panel_starts_open_when_setting_enabled_and_worktree_has_root(
    cx: &mut TestAppContext,
) {
    let (panel, _workspace, cx) = panel_workspace(cx).await;
    _workspace.update_in(cx, |_workspace, window, cx| {
        assert!(panel.read(cx).starts_open(window, cx));
    });
}

#[gpui::test]
async fn project_panel_does_not_start_open_when_setting_disabled(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.project_panel.get_or_insert_default().starts_open = Some(false);
        });
    });
    cx.run_until_parked();
    workspace.update_in(cx, |_workspace, window, cx| {
        assert!(!panel.read(cx).starts_open(window, cx));
    });
}

#[gpui::test]
async fn project_panel_position_follows_dock_setting(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.project_panel.get_or_insert_default().dock = Some(DockSide::Right);
        });
    });
    cx.run_until_parked();
    workspace.update_in(cx, |_workspace, window, cx| {
        assert_eq!(panel.read(cx).position(window, cx), DockPosition::Right);
    });
}

#[gpui::test]
async fn project_panel_header_actions_include_select_opened_file_by_default(
    cx: &mut TestAppContext,
) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    workspace.update_in(cx, |_workspace, window, cx| {
        let ids = panel
            .read(cx)
            .header_actions(window, cx)
            .into_iter()
            .map(|action| action.id)
            .collect::<Vec<_>>();
        assert_eq!(
            ids,
            vec!["select-opened-file", "expand-all", "collapse-all"]
        );
    });
}

#[gpui::test]
async fn project_panel_header_actions_drop_select_opened_file_when_auto_reveal_enabled(
    cx: &mut TestAppContext,
) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings
                .project_panel
                .get_or_insert_default()
                .auto_reveal_entries = Some(true);
        });
    });
    cx.run_until_parked();
    workspace.update_in(cx, |_workspace, window, cx| {
        let ids = panel
            .read(cx)
            .header_actions(window, cx)
            .into_iter()
            .map(|action| action.id)
            .collect::<Vec<_>>();
        assert_eq!(ids, vec!["expand-all", "collapse-all"]);
    });
}

#[gpui::test]
async fn project_panel_select_first_selects_the_root_entry(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.select_first(&SelectFirst {}, window, cx);
        });
    });
    let expected = panel.read_with(cx, |panel, _| visible_selections(panel)[0]);
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.selection),
        Some(expected)
    );
}

#[gpui::test]
async fn project_panel_select_last_selects_the_last_visible_entry(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.select_last(&SelectLast {}, window, cx);
        });
    });
    let expected = panel.read_with(cx, |panel, _| {
        visible_selections(panel)
            .last()
            .copied()
            .expect("visible entry")
    });
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.selection),
        Some(expected)
    );
}

#[gpui::test]
async fn project_panel_select_next_moves_to_the_next_entry(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let visible = panel.read_with(cx, |panel, _| visible_selections(panel));
    assert!(visible.len() >= 2);
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.select_first(&SelectFirst {}, window, cx);
            panel.select_next(&SelectNext {}, window, cx);
        });
    });
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.selection),
        Some(visible[1])
    );
}

#[gpui::test]
async fn project_panel_select_previous_moves_back_to_the_first_entry(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let visible = panel.read_with(cx, |panel, _| visible_selections(panel));
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.select_first(&SelectFirst {}, window, cx);
            panel.select_next(&SelectNext {}, window, cx);
            panel.select_previous(&SelectPrevious {}, window, cx);
        });
    });
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.selection),
        Some(visible[0])
    );
}

#[gpui::test]
async fn project_panel_select_next_at_last_entry_keeps_selection(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let visible = panel.read_with(cx, |panel, _| visible_selections(panel));
    let last = *visible.last().expect("visible entry");
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.select_last(&SelectLast {}, window, cx);
            panel.select_next(&SelectNext {}, window, cx);
        });
    });
    assert_eq!(panel.read_with(cx, |panel, _| panel.selection), Some(last));
}

#[gpui::test]
async fn project_panel_select_previous_at_first_entry_keeps_selection(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let first = panel.read_with(cx, |panel, _| visible_selections(panel)[0]);
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.select_first(&SelectFirst {}, window, cx);
            panel.select_previous(&SelectPrevious {}, window, cx);
        });
    });
    assert_eq!(panel.read_with(cx, |panel, _| panel.selection), Some(first));
}

#[gpui::test]
async fn project_panel_select_parent_moves_to_the_parent_directory(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let visible = panel.read_with(cx, |panel, _| visible_selections(panel));
    let child = visible[1];
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.selection = Some(child);
            panel.select_parent(&SelectParent {}, window, cx);
        });
    });
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.selection),
        Some(visible[0])
    );
}

#[gpui::test]
async fn project_panel_select_next_directory_skips_files(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.select_first(&SelectFirst {}, window, cx);
            panel.select_next_directory(&SelectNextDirectory {}, window, cx);
        });
        let selection = panel.read(cx).selection.expect("directory selected");
        let path = selection_path(panel.read(cx), selection, cx);
        assert_eq!(path, "empty");
    });
}

#[gpui::test]
async fn project_panel_select_previous_directory_skips_files(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let (worktree_id, src_id) = {
        let (_, src_id) = panel.read_with(cx, |panel, cx| entry_id_for_path(panel, cx, "src"));
        let worktree_id =
            panel.read_with(cx, |panel, _| panel.state.visible_entries[0].worktree_id);
        (worktree_id, src_id)
    };
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.selection = Some(SelectedEntry {
                worktree_id,
                entry_id: src_id,
            });
            panel.select_prev_directory(&SelectPrevDirectory {}, window, cx);
        });
        let selection = panel.read(cx).selection.expect("directory selected");
        assert_eq!(selection_path(panel.read(cx), selection, cx), "empty");
    });
}

#[gpui::test]
async fn project_panel_expand_selected_entry_shows_child_entries(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let (worktree_id, src_id) =
        panel.read_with(cx, |panel, cx| entry_id_for_path(panel, cx, "src"));
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.selection = Some(SelectedEntry {
                worktree_id,
                entry_id: src_id,
            });
            panel.expand_selected_entry(&ExpandSelectedEntry, window, cx);
        });
    });
    cx.run_until_parked();
    assert!(panel.read_with(cx, |panel, _| {
        visible_selections(panel)
            .into_iter()
            .any(|selection| selection.entry_id == src_id)
    }));
    assert!(panel.read_with(cx, |panel, cx| {
        visible_selections(panel)
            .into_iter()
            .any(|selection| selection_path(panel, selection, cx) == "src/main.rs")
    }));
}

#[gpui::test]
async fn project_panel_collapse_selected_entry_hides_child_entries(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let (worktree_id, src_id) =
        panel.read_with(cx, |panel, cx| entry_id_for_path(panel, cx, "src"));
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.selection = Some(SelectedEntry {
                worktree_id,
                entry_id: src_id,
            });
            panel.expand_selected_entry(&ExpandSelectedEntry, window, cx);
        });
    });
    cx.run_until_parked();
    assert!(panel.read_with(cx, |panel, cx| {
        visible_selections(panel)
            .into_iter()
            .any(|selection| selection_path(panel, selection, cx) == "src/main.rs")
    }));
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.selection = Some(SelectedEntry {
                worktree_id,
                entry_id: src_id,
            });
            panel.collapse_selected_entry(&CollapseSelectedEntry, window, cx);
        });
    });
    cx.run_until_parked();
    assert!(!panel.read_with(cx, |panel, cx| {
        visible_selections(panel)
            .into_iter()
            .any(|selection| selection_path(panel, selection, cx) == "src/main.rs")
    }));
}

#[gpui::test]
async fn project_panel_expand_selected_entry_and_children_expands_subtree(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let (worktree_id, root_id) = panel.read_with(cx, |panel, cx| entry_id_for_path(panel, cx, ""));
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.selection = Some(SelectedEntry {
                worktree_id,
                entry_id: root_id,
            });
            panel.expand_selected_entry_and_children(&ExpandSelectedEntryAndChildren, window, cx);
        });
    });
    cx.run_until_parked();
    assert!(panel.read_with(cx, |panel, cx| {
        visible_selections(panel)
            .into_iter()
            .any(|selection| selection_path(panel, selection, cx) == "src/main.rs")
    }));
}

#[gpui::test]
async fn project_panel_collapse_all_entries_hides_nested_children(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let (worktree_id, src_id) =
        panel.read_with(cx, |panel, cx| entry_id_for_path(panel, cx, "src"));
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.selection = Some(SelectedEntry {
                worktree_id,
                entry_id: src_id,
            });
            panel.expand_selected_entry(&ExpandSelectedEntry, window, cx);
        });
    });
    cx.run_until_parked();
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.collapse_all_entries(&CollapseAllEntries, window, cx);
        });
    });
    cx.run_until_parked();
    assert!(!panel.read_with(cx, |panel, cx| {
        visible_selections(panel)
            .into_iter()
            .any(|selection| selection_path(panel, selection, cx) == "src/main.rs")
    }));
}

#[gpui::test]
async fn project_panel_expand_all_entries_shows_nested_children(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.expand_all_entries(&ExpandAllEntries, window, cx);
        });
    });
    cx.run_until_parked();
    assert!(panel.read_with(cx, |panel, cx| {
        visible_selections(panel)
            .into_iter()
            .any(|selection| selection_path(panel, selection, cx) == "src/main.rs")
    }));
}

#[gpui::test]
async fn project_panel_select_path_for_test_updates_selection(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let (worktree_id, src_id) =
        panel.read_with(cx, |panel, cx| entry_id_for_path(panel, cx, "src"));
    let project_path = ProjectPath {
        worktree_id,
        path: util::rel_path::rel_path("src").into(),
    };
    workspace.update_in(cx, |_workspace, _window, cx| {
        panel.update(cx, |panel, cx| {
            panel.select_path_for_test(project_path, cx);
        });
    });
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.selection),
        Some(SelectedEntry {
            worktree_id,
            entry_id: src_id
        })
    );
}

#[gpui::test]
async fn project_panel_open_context_menu_deploys_menu_for_selection(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let first = panel.read_with(cx, |panel, _| visible_selections(panel)[0]);
    workspace.update_in(cx, |_workspace, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.selection = Some(first);
            panel.open_context_menu(&OpenContextMenu, window, cx);
            assert!(panel.context_menu.is_some());
        });
    });
}

#[gpui::test]
async fn project_panel_contains_focus_is_false_without_context_menu(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    workspace.update_in(cx, |_workspace, window, cx| {
        assert!(!panel.read(cx).contains_focus(window, cx));
    });
}

#[gpui::test]
async fn project_panel_highlight_entry_for_external_drag_uses_directory_itself(
    cx: &mut TestAppContext,
) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let (worktree_id, src_id) =
        panel.read_with(cx, |panel, cx| entry_id_for_path(panel, cx, "src"));
    workspace.update_in(cx, |_workspace, _window, cx| {
        let panel = panel.read(cx);
        let project = panel.project.read(cx);
        let worktree = project
            .worktree_for_id(worktree_id, cx)
            .expect("worktree exists");
        let worktree = worktree.read(cx);
        let entry = worktree.entry_for_id(src_id).expect("src exists");
        assert_eq!(
            panel.highlight_entry_for_external_drag(entry, worktree),
            Some(src_id)
        );
    });
}

#[gpui::test]
async fn project_panel_highlight_entry_for_external_drag_uses_parent_for_file(
    cx: &mut TestAppContext,
) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let (worktree_id, file_id) =
        panel.read_with(cx, |panel, cx| entry_id_for_path(panel, cx, "a.txt"));
    let (_, root_id) = panel.read_with(cx, |panel, cx| entry_id_for_path(panel, cx, ""));
    workspace.update_in(cx, |_workspace, _window, cx| {
        let panel = panel.read(cx);
        let project = panel.project.read(cx);
        let worktree = project
            .worktree_for_id(worktree_id, cx)
            .expect("worktree exists");
        let worktree = worktree.read(cx);
        let entry = worktree.entry_for_id(file_id).expect("file exists");
        assert_eq!(
            panel.highlight_entry_for_external_drag(entry, worktree),
            Some(root_id)
        );
    });
}

#[gpui::test]
async fn project_panel_entry_details_report_depth_and_relative_path(cx: &mut TestAppContext) {
    let (panel, workspace, cx) = panel_workspace(cx).await;
    let (worktree_id, file_id) =
        panel.read_with(cx, |panel, cx| entry_id_for_path(panel, cx, "a.txt"));
    workspace.update_in(cx, |_workspace, _window, cx| {
        let panel = panel.read(cx);
        let project = panel.project.read(cx);
        let worktree = project
            .worktree_for_id(worktree_id, cx)
            .expect("worktree exists");
        let worktree = worktree.read(cx);
        let entry = worktree.entry_for_id(file_id).expect("file exists");
        let visible_paths = HashMap::default();
        let (depth, difference) =
            ProjectPanel::calculate_depth_and_difference(entry, &visible_paths);
        assert_eq!(depth, 0);
        assert_eq!(difference, 1);
    });
}

#[gpui::test]
async fn project_panel_context_menu_places_downwards_above_the_window_center(
    cx: &mut TestAppContext,
) {
    let (_panel, workspace, cx) = panel_workspace(cx).await;
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.project_panel.get_or_insert_default().dock = Some(DockSide::Left);
        });
    });
    cx.run_until_parked();
    workspace.update_in(cx, |_workspace, window, cx| {
        let viewport = window.viewport_size();
        let entry_bounds = Bounds::new(point(px(20.), px(10.)), size(px(120.), px(20.)));
        let (position, anchor) =
            ProjectPanel::context_menu_placement_for_entry(entry_bounds, window, cx);
        assert_eq!(position, entry_bounds.bottom_left());
        assert_eq!(anchor, Anchor::TopLeft);
        assert!(entry_bounds.center().y <= viewport.center().y);
    });
}

#[gpui::test]
async fn project_panel_context_menu_places_upwards_below_the_window_center(
    cx: &mut TestAppContext,
) {
    let (_panel, workspace, cx) = panel_workspace(cx).await;
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.project_panel.get_or_insert_default().dock = Some(DockSide::Left);
        });
    });
    cx.run_until_parked();
    workspace.update_in(cx, |_workspace, window, cx| {
        let viewport = window.viewport_size();
        let entry_bounds = Bounds::new(
            point(px(20.), viewport.height - px(40.)),
            size(px(120.), px(20.)),
        );
        let (position, anchor) =
            ProjectPanel::context_menu_placement_for_entry(entry_bounds, window, cx);
        assert_eq!(position, entry_bounds.origin);
        assert_eq!(anchor, Anchor::BottomLeft);
        assert!(entry_bounds.center().y > viewport.center().y);
    });
}

#[gpui::test]
async fn project_panel_context_menu_on_right_dock_opens_towards_the_center(
    cx: &mut TestAppContext,
) {
    let (_panel, workspace, cx) = panel_workspace(cx).await;
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.project_panel.get_or_insert_default().dock = Some(DockSide::Right);
        });
    });
    cx.run_until_parked();
    workspace.update_in(cx, |_workspace, window, cx| {
        let entry_bounds = Bounds::new(point(px(20.), px(10.)), size(px(120.), px(20.)));
        let (position, anchor) =
            ProjectPanel::context_menu_placement_for_entry(entry_bounds, window, cx);
        assert_eq!(position, entry_bounds.bottom_right());
        assert_eq!(anchor, Anchor::TopRight);
    });
}
