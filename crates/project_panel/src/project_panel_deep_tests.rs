use super::*;
use git::status::TrackedSummary;
use gpui::hsla;
use settings::ProjectPanelEntrySpacing;
use theme::UiDensity;
use ui::Color;

fn tracked(added: usize, modified: usize, deleted: usize) -> TrackedSummary {
    TrackedSummary {
        added,
        modified,
        deleted,
    }
}

fn summary(
    index: TrackedSummary,
    worktree: TrackedSummary,
    conflict: usize,
    untracked: usize,
) -> GitSummary {
    GitSummary {
        index,
        worktree,
        conflict,
        untracked,
        count: 0,
    }
}

fn id(value: usize) -> ProjectEntryId {
    ProjectEntryId::from_usize(value)
}

fn folded(ids: &[usize], depth: usize) -> FoldedAncestors {
    FoldedAncestors {
        current_ancestor_depth: depth,
        ancestors: ids.iter().map(|value| id(*value)).collect(),
    }
}

#[test]
fn compact_content_metrics_are_four_four_two() {
    let metrics = ProjectPanelContentMetrics::for_density(UiDensity::Compact);
    assert_eq!(metrics.inset_x, px(4.));
    assert_eq!(metrics.inset_top, px(4.));
    assert_eq!(metrics.inset_bottom, px(2.));
}

#[test]
fn default_content_metrics_are_six_six_four() {
    let metrics = ProjectPanelContentMetrics::for_density(UiDensity::Default);
    assert_eq!(metrics.inset_x, px(6.));
    assert_eq!(metrics.inset_top, px(6.));
    assert_eq!(metrics.inset_bottom, px(4.));
}

#[test]
fn comfortable_content_metrics_match_default() {
    let comfortable = ProjectPanelContentMetrics::for_density(UiDensity::Comfortable);
    let default = ProjectPanelContentMetrics::for_density(UiDensity::Default);
    assert_eq!(comfortable, default);
    assert_eq!(comfortable.inset_x, px(6.));
    assert_eq!(comfortable.inset_top, px(6.));
    assert_eq!(comfortable.inset_bottom, px(4.));
}

#[test]
fn compact_content_metrics_are_never_larger_than_default() {
    let compact = ProjectPanelContentMetrics::for_density(UiDensity::Compact);
    let default = ProjectPanelContentMetrics::for_density(UiDensity::Default);
    assert!(compact.inset_x < default.inset_x);
    assert!(compact.inset_top < default.inset_top);
    assert!(compact.inset_bottom < default.inset_bottom);
}

#[test]
fn compact_content_metrics_keep_bottom_inset_half_of_side() {
    let metrics = ProjectPanelContentMetrics::for_density(UiDensity::Compact);
    assert_eq!(metrics.inset_bottom * 2., metrics.inset_top);
    assert_eq!(metrics.inset_top, metrics.inset_x);
}

#[test]
fn compact_tree_rows_are_22_with_tight_insets() {
    let metrics = TreeRowMetrics::for_density(UiDensity::Compact);
    assert_eq!(metrics.row_height, px(22.));
    assert_eq!(metrics.inset_left, px(8.));
    assert_eq!(metrics.inset_vertical, px(2.));
}

#[test]
fn default_tree_rows_are_24_with_standard_insets() {
    let metrics = TreeRowMetrics::for_density(UiDensity::Default);
    assert_eq!(metrics.row_height, px(24.));
    assert_eq!(metrics.inset_left, px(12.));
    assert_eq!(metrics.inset_vertical, px(4.));
}

#[test]
fn comfortable_tree_rows_match_default() {
    assert_eq!(
        TreeRowMetrics::for_density(UiDensity::Comfortable),
        TreeRowMetrics::for_density(UiDensity::Default)
    );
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
fn standard_entry_spacing_is_always_two_pixels_tighter() {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        let metrics = TreeRowMetrics::for_density(density);
        assert_eq!(
            metrics.entry_height(ProjectPanelEntrySpacing::Comfortable)
                - metrics.entry_height(ProjectPanelEntrySpacing::Standard),
            px(2.)
        );
    }
}

macro_rules! control_left_case {
    ($name:ident, $density:expr, $indent:expr, $depth:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                TreeRowMetrics::for_density($density).control_left(px($indent), $depth),
                px($expected)
            );
        }
    };
}

control_left_case!(control_left_compact_root, UiDensity::Compact, 16., 0, 8.);
control_left_case!(
    control_left_compact_depth_1,
    UiDensity::Compact,
    16.,
    1,
    24.
);
control_left_case!(
    control_left_compact_depth_2,
    UiDensity::Compact,
    16.,
    2,
    40.
);
control_left_case!(
    control_left_compact_depth_3,
    UiDensity::Compact,
    16.,
    3,
    56.
);
control_left_case!(
    control_left_compact_depth_4,
    UiDensity::Compact,
    16.,
    4,
    72.
);
control_left_case!(control_left_default_root, UiDensity::Default, 16., 0, 12.);
control_left_case!(
    control_left_default_depth_1,
    UiDensity::Default,
    16.,
    1,
    28.
);
control_left_case!(
    control_left_default_depth_2,
    UiDensity::Default,
    16.,
    2,
    44.
);
control_left_case!(
    control_left_default_depth_3,
    UiDensity::Default,
    16.,
    3,
    60.
);
control_left_case!(
    control_left_default_10px_root,
    UiDensity::Default,
    10.,
    0,
    12.
);
control_left_case!(
    control_left_default_10px_depth_1,
    UiDensity::Default,
    10.,
    1,
    22.
);
control_left_case!(
    control_left_default_10px_depth_2,
    UiDensity::Default,
    10.,
    2,
    32.
);
control_left_case!(
    control_left_default_10px_depth_3,
    UiDensity::Default,
    10.,
    3,
    42.
);
control_left_case!(
    control_left_default_10px_depth_4,
    UiDensity::Default,
    10.,
    4,
    52.
);
control_left_case!(
    control_left_default_22px_depth_2,
    UiDensity::Default,
    22.,
    2,
    56.
);
control_left_case!(
    control_left_default_22px_depth_3,
    UiDensity::Default,
    22.,
    3,
    78.
);
control_left_case!(
    control_left_comfortable_12px_depth_5,
    UiDensity::Comfortable,
    12.,
    5,
    72.
);
control_left_case!(
    control_left_compact_fractional_depth,
    UiDensity::Compact,
    7.5,
    3,
    30.5
);
control_left_case!(control_left_zero_indent, UiDensity::Default, 0., 5, 12.);
control_left_case!(control_left_deep_depth, UiDensity::Compact, 16., 10, 168.);

#[test]
fn control_left_advances_one_indent_per_depth() {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        let metrics = TreeRowMetrics::for_density(density);
        for indent in [5., 12., 16., 24.] {
            let base = metrics.control_left(px(indent), 0);
            for depth in 1..8 {
                assert_eq!(
                    metrics.control_left(px(indent), depth),
                    base + px(indent) * depth as f32
                );
            }
        }
    }
}

macro_rules! to_renderer_case {
    ($name:ident, $indent:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                TreeRowMetrics::control_to_renderer(px($indent)),
                px($expected)
            );
        }
    };
}

to_renderer_case!(renderer_clamps_negative, -10., 18.);
to_renderer_case!(renderer_clamps_zero, 0., 18.);
to_renderer_case!(renderer_clamps_five, 5., 18.);
to_renderer_case!(renderer_clamps_below, 17.999, 18.);
to_renderer_case!(renderer_keeps_minimum, 18., 18.);
to_renderer_case!(renderer_keeps_just_above, 18.001, 18.001);
to_renderer_case!(renderer_keeps_19, 19., 19.);
to_renderer_case!(renderer_keeps_20, 20., 20.);
to_renderer_case!(renderer_keeps_32, 32., 32.);
to_renderer_case!(renderer_keeps_fractional, 18.5, 18.5);
to_renderer_case!(renderer_keeps_100, 100., 100.);

macro_rules! gap_case {
    ($name:ident, $indent:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                TreeRowMetrics::control_to_content_gap(px($indent)),
                px($expected)
            );
        }
    };
}

gap_case!(gap_negative, -100., 5.);
gap_case!(gap_zero, 0., 5.);
gap_case!(gap_ten, 10., 5.);
gap_case!(gap_just_below_minimum, 17.99, 5.);
gap_case!(gap_minimum, 18., 5.);
gap_case!(gap_18_5, 18.5, 5.5);
gap_case!(gap_19, 19., 6.);
gap_case!(gap_20, 20., 7.);
gap_case!(gap_22, 22., 9.);
gap_case!(gap_30, 30., 17.);
gap_case!(gap_100, 100., 87.);

macro_rules! selection_left_case {
    ($name:ident, $density:expr, $indent:expr, $depth:expr, $chevron:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                TreeRowMetrics::for_density($density).selection_left(px($indent), $depth, $chevron),
                px($expected)
            );
        }
    };
}

selection_left_case!(
    selection_compact_root_plain,
    UiDensity::Compact,
    16.,
    0,
    false,
    8.
);
selection_left_case!(
    selection_compact_root_chevron,
    UiDensity::Compact,
    16.,
    0,
    true,
    12.
);
selection_left_case!(
    selection_compact_depth1_plain,
    UiDensity::Compact,
    16.,
    1,
    false,
    12.
);
selection_left_case!(
    selection_compact_depth1_chevron,
    UiDensity::Compact,
    16.,
    1,
    true,
    12.
);
selection_left_case!(
    selection_compact_depth2_plain,
    UiDensity::Compact,
    16.,
    2,
    false,
    12.
);
selection_left_case!(
    selection_compact_depth3_chevron,
    UiDensity::Compact,
    16.,
    3,
    true,
    12.
);
selection_left_case!(
    selection_compact_zero_indent_root_plain,
    UiDensity::Compact,
    0.,
    0,
    false,
    8.
);
selection_left_case!(
    selection_compact_zero_indent_root_chevron,
    UiDensity::Compact,
    0.,
    0,
    true,
    12.
);
selection_left_case!(
    selection_default_root_plain,
    UiDensity::Default,
    16.,
    0,
    false,
    12.
);
selection_left_case!(
    selection_default_root_chevron,
    UiDensity::Default,
    16.,
    0,
    true,
    12.
);
selection_left_case!(
    selection_default_depth1_plain,
    UiDensity::Default,
    16.,
    1,
    false,
    12.
);
selection_left_case!(
    selection_default_depth1_chevron,
    UiDensity::Default,
    16.,
    1,
    true,
    12.
);
selection_left_case!(
    selection_default_zero_indent,
    UiDensity::Default,
    0.,
    0,
    false,
    12.
);
selection_left_case!(
    selection_default_small_indent,
    UiDensity::Default,
    5.,
    0,
    false,
    12.
);
selection_left_case!(
    selection_comfortable_depth2_plain,
    UiDensity::Comfortable,
    16.,
    2,
    false,
    12.
);
selection_left_case!(
    selection_comfortable_depth2_chevron,
    UiDensity::Comfortable,
    16.,
    2,
    true,
    12.
);
selection_left_case!(
    selection_default_22px_depth2,
    UiDensity::Default,
    22.,
    2,
    false,
    12.
);
selection_left_case!(
    selection_compact_10px_depth1,
    UiDensity::Compact,
    10.,
    1,
    false,
    12.
);

#[test]
fn selection_left_never_exceeds_twelve_pixels_for_positive_indents() {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        let metrics = TreeRowMetrics::for_density(density);
        for indent in [0., 4., 8., 12., 16., 24., 40.] {
            for depth in 0..6 {
                for chevron in [false, true] {
                    let left = metrics.selection_left(px(indent), depth, chevron);
                    assert!(left <= px(12.));
                    assert!(left >= px(0.));
                }
            }
        }
    }
}

macro_rules! guide_case {
    ($name:ident, $density:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                TreeRowMetrics::for_density($density).guide_left(),
                px($expected)
            );
        }
    };
}

guide_case!(guide_compact_is_16, UiDensity::Compact, 16.);
guide_case!(guide_default_is_20, UiDensity::Default, 20.);
guide_case!(guide_comfortable_is_20, UiDensity::Comfortable, 20.);

#[test]
fn guide_is_centered_on_the_icon_after_the_row_inset() {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        let metrics = TreeRowMetrics::for_density(density);
        assert_eq!(
            metrics.guide_left(),
            metrics.inset_left + TREE_ICON_SIZE / 2.
        );
    }
}

macro_rules! end_slot_case {
    ($name:ident, $density:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                TreeRowMetrics::for_density($density).end_slot_padding(),
                px($expected)
            );
        }
    };
}

end_slot_case!(end_slot_compact_is_8, UiDensity::Compact, 8.);
end_slot_case!(end_slot_default_is_4, UiDensity::Default, 4.);
end_slot_case!(end_slot_comfortable_is_4, UiDensity::Comfortable, 4.);

#[test]
fn end_slot_padding_is_never_less_than_four() {
    for density in [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ] {
        let metrics = TreeRowMetrics::for_density(density);
        assert!(metrics.end_slot_padding() >= TREE_END_SLOT_PADDING);
        assert_eq!(
            metrics.end_slot_padding(),
            (TREE_SELECTION_INSET - metrics.inset_left).max(Pixels::ZERO) + TREE_END_SLOT_PADDING
        );
    }
}

macro_rules! capped_case {
    ($name:ident, $count:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(DiagnosticCount::capped_count($count), $expected);
        }
    };
}

capped_case!(capped_zero, 0, "0");
capped_case!(capped_one, 1, "1");
capped_case!(capped_nine, 9, "9");
capped_case!(capped_ten, 10, "10");
capped_case!(capped_98, 98, "98");
capped_case!(capped_99, 99, "99");
capped_case!(capped_100, 100, "99+");
capped_case!(capped_101, 101, "99+");
capped_case!(capped_999, 999, "99+");
capped_case!(capped_max, usize::MAX, "99+");

#[test]
fn diagnostic_error_and_warning_caps_are_independent() {
    let count = DiagnosticCount {
        error_count: 100,
        warning_count: 3,
    };
    assert_eq!(count.capped_error_count(), "99+");
    assert_eq!(count.capped_warning_count(), "3");
    let count = DiagnosticCount {
        error_count: 3,
        warning_count: 100,
    };
    assert_eq!(count.capped_error_count(), "3");
    assert_eq!(count.capped_warning_count(), "99+");
}

#[test]
fn diagnostic_default_counts_are_zero() {
    let count = DiagnosticCount::default();
    assert_eq!(count.error_count, 0);
    assert_eq!(count.warning_count, 0);
    assert_eq!(count.capped_error_count(), "0");
    assert_eq!(count.capped_warning_count(), "0");
}

#[test]
fn folded_ancestors_empty_max_depth_is_zero() {
    assert_eq!(folded(&[], 0).max_ancestor_depth(), 0);
}

#[test]
fn folded_ancestors_max_depth_is_ancestor_count() {
    for count in 0..8 {
        let ids: Vec<usize> = (0..count).collect();
        assert_eq!(folded(&ids, 0).max_ancestor_depth(), count);
    }
}

#[test]
fn folded_ancestors_active_ancestor_none_at_zero_depth() {
    assert_eq!(folded(&[1, 2, 3], 0).active_ancestor(), None);
}

#[test]
fn folded_ancestors_active_ancestor_returns_second_at_depth_one() {
    assert_eq!(folded(&[10, 20, 30], 1).active_ancestor(), Some(id(20)));
}

#[test]
fn folded_ancestors_active_ancestor_returns_last_at_depth_two() {
    assert_eq!(folded(&[10, 20, 30], 2).active_ancestor(), Some(id(30)));
}

#[test]
fn folded_ancestors_active_ancestor_none_past_last() {
    assert_eq!(folded(&[10, 20, 30], 3).active_ancestor(), None);
    assert_eq!(folded(&[10, 20, 30], 100).active_ancestor(), None);
}

#[test]
fn folded_ancestors_active_ancestor_none_when_empty() {
    assert_eq!(folded(&[], 1).active_ancestor(), None);
}

macro_rules! active_index_case {
    ($name:ident, $ids:expr, $depth:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(folded(&$ids, $depth).active_index(), $expected);
        }
    };
}

active_index_case!(active_index_empty, [], 0, 0);
active_index_case!(active_index_empty_deep, [], 5, 0);
active_index_case!(active_index_three_at_zero, [10, 20, 30], 0, 2);
active_index_case!(active_index_three_at_one, [10, 20, 30], 1, 1);
active_index_case!(active_index_three_at_two, [10, 20, 30], 2, 0);
active_index_case!(active_index_three_at_three, [10, 20, 30], 3, 0);
active_index_case!(active_index_three_deep, [10, 20, 30], 99, 0);
active_index_case!(active_index_five_middle, [1, 2, 3, 4, 5], 2, 2);
active_index_case!(active_index_single_root, [1], 0, 0);
active_index_case!(active_index_single_past, [1], 1, 0);

#[test]
fn folded_ancestors_set_active_index_updates_depth() {
    let mut ancestors = folded(&[10, 20, 30], 0);
    assert!(ancestors.set_active_index(0));
    assert_eq!(ancestors.current_ancestor_depth, 2);
    assert!(ancestors.set_active_index(1));
    assert_eq!(ancestors.current_ancestor_depth, 1);
    assert!(ancestors.set_active_index(2));
    assert_eq!(ancestors.current_ancestor_depth, 0);
}

#[test]
fn folded_ancestors_set_active_index_returns_false_when_unchanged() {
    let mut ancestors = folded(&[10, 20, 30], 1);
    assert!(!ancestors.set_active_index(1));
    assert_eq!(ancestors.current_ancestor_depth, 1);
}

#[test]
fn folded_ancestors_set_active_index_clamps_overflow() {
    let mut ancestors = folded(&[10, 20, 30], 2);
    assert!(ancestors.set_active_index(99));
    assert_eq!(ancestors.current_ancestor_depth, 0);
}

#[test]
fn folded_ancestors_set_active_index_clamps_deep_change() {
    let mut ancestors = folded(&[10, 20, 30], 2);
    assert!(ancestors.set_active_index(usize::MAX));
    assert_eq!(ancestors.current_ancestor_depth, 0);
}

#[test]
fn folded_ancestors_set_active_index_on_empty_is_stable() {
    let mut ancestors = folded(&[], 0);
    assert!(!ancestors.set_active_index(0));
    assert_eq!(ancestors.current_ancestor_depth, 0);
    let mut ancestors = folded(&[], 5);
    assert!(ancestors.set_active_index(0));
    assert_eq!(ancestors.current_ancestor_depth, 0);
}

macro_rules! component_case {
    ($name:ident, $ids:expr, $depth:expr, $file:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                folded(&$ids, $depth).active_component($file),
                $expected.map(str::to_string)
            );
        }
    };
}

component_case!(component_three_depth_zero, [1, 2, 3], 0, "a/b/c", Some("c"));
component_case!(component_three_depth_one, [1, 2, 3], 1, "a/b/c", Some("b"));
component_case!(component_three_depth_two, [1, 2, 3], 2, "a/b/c", Some("a"));
component_case!(
    component_three_depth_three,
    [1, 2, 3],
    3,
    "a/b/c",
    Some("a")
);
component_case!(component_three_deep, [1, 2, 3], 99, "a/b/c", Some("a"));
component_case!(component_single_name, [1], 0, "file.rs", Some("file.rs"));
component_case!(
    component_single_name_depth1,
    [1],
    1,
    "file.rs",
    Some("file.rs")
);
component_case!(
    component_single_name_depth2_missing,
    [1, 2, 3],
    0,
    "file.rs",
    None
);
component_case!(component_empty_ancestors, [], 0, "a/b/c", Some("a"));
component_case!(component_missing_deep, [], 2, "a/b/c", Some("a"));
component_case!(
    component_unicode,
    [1, 2],
    1,
    "проект/файл.rs",
    Some("проект")
);
component_case!(component_emoji, [1, 2], 0, "dir/🚀.rs", Some("🚀.rs"));

fn item_colors() -> ItemColors {
    ItemColors {
        default: hsla(0.1, 0.2, 0.3, 1.),
        hover: hsla(0.2, 0.3, 0.4, 1.),
        drag_over: hsla(0.3, 0.4, 0.5, 1.),
        marked: hsla(0.4, 0.5, 0.6, 1.),
        marked_inactive: hsla(0.5, 0.6, 0.7, 1.),
        focused: hsla(0.6, 0.7, 0.8, 1.),
    }
}

#[test]
fn selection_pill_drag_target_uses_drag_over_fill() {
    let items = item_colors();
    let pill = selection_pill_colors(&items, false, true, false, None);
    assert_eq!(pill.background, items.drag_over);
    assert_eq!(pill.hover_background, items.drag_over);
    assert_eq!(pill.border, gpui::transparent_black());
}

#[test]
fn selection_pill_drag_target_ignores_marked_and_focus() {
    let items = item_colors();
    let pill = selection_pill_colors(&items, true, true, true, Some(items.focused));
    assert_eq!(pill.background, items.drag_over);
    assert_eq!(pill.hover_background, items.drag_over);
    assert_eq!(pill.border, gpui::transparent_black());
}

#[test]
fn selection_pill_unmarked_has_no_background() {
    let items = item_colors();
    let pill = selection_pill_colors(&items, false, false, false, None);
    assert_eq!(pill.background, gpui::transparent_black());
    assert_eq!(pill.hover_background, items.hover);
    assert_eq!(pill.border, gpui::transparent_black());
}

#[test]
fn selection_pill_unmarked_keeps_focused_border() {
    let items = item_colors();
    let pill = selection_pill_colors(&items, false, false, false, Some(items.focused));
    assert_eq!(pill.background, gpui::transparent_black());
    assert_eq!(pill.hover_background, items.hover);
    assert_eq!(pill.border, items.focused);
}

#[test]
fn selection_pill_marked_focused_uses_marked_fill() {
    let items = item_colors();
    let pill = selection_pill_colors(&items, true, false, true, Some(items.focused));
    assert_eq!(pill.background, items.marked);
    assert_eq!(pill.hover_background, items.marked);
    assert_eq!(pill.border, items.focused);
}

#[test]
fn selection_pill_marked_unfocused_uses_marked_inactive_fill() {
    let items = item_colors();
    let pill = selection_pill_colors(&items, true, false, false, None);
    assert_eq!(pill.background, items.marked_inactive);
    assert_eq!(pill.hover_background, items.marked_inactive);
    assert_eq!(pill.border, gpui::transparent_black());
}

#[test]
fn inactive_selection_keeps_distinct_element_background() {
    let element = hsla(0.2, 0.4, 0.6, 1.);
    let panel = hsla(0.3, 0.5, 0.7, 1.);
    let selection = hsla(0.4, 0.6, 0.8, 1.);
    assert_eq!(inactive_selection_color(element, panel, selection), element);
}

#[test]
fn inactive_selection_falls_back_for_transparent_element_background() {
    let panel = hsla(0.3, 0.5, 0.7, 1.);
    let selection = hsla(0.4, 0.6, 0.8, 1.);
    let result = inactive_selection_color(gpui::transparent_black(), panel, selection);
    assert_eq!(result.s, 0.);
    assert!((result.a - INACTIVE_SELECTION_FALLBACK_OPACITY).abs() < 1e-6);
}

#[test]
fn inactive_selection_falls_back_when_element_matches_panel() {
    let panel = hsla(0.3, 0.5, 0.7, 1.);
    let selection = hsla(0.4, 0.6, 0.8, 1.);
    let result = inactive_selection_color(panel, panel, selection);
    assert_eq!(
        result,
        selection
            .grayscale()
            .opacity(INACTIVE_SELECTION_FALLBACK_OPACITY)
    );
}

#[test]
fn inactive_selection_fallback_preserves_lightness() {
    let panel = hsla(0.3, 0.5, 0.7, 1.);
    let selection = hsla(0.4, 0.6, 0.8, 1.);
    let result = inactive_selection_color(gpui::transparent_black(), panel, selection);
    assert!((result.l - selection.l).abs() < 1e-6);
    assert!((result.h - selection.h).abs() < 1e-6);
}

#[test]
fn inactive_selection_fallback_uses_half_opacity_constant() {
    assert_eq!(INACTIVE_SELECTION_FALLBACK_OPACITY, 0.5);
}

#[test]
fn inactive_selection_equal_panel_comparison_uses_full_hsla() {
    let panel = hsla(0.3, 0.5, 0.7, 1.);
    let selection = hsla(0.4, 0.6, 0.8, 1.);
    let same_rgb_different_alpha = hsla(0.3, 0.5, 0.7, 0.5);
    assert_eq!(
        inactive_selection_color(same_rgb_different_alpha, panel, selection),
        same_rgb_different_alpha
    );
}

#[test]
fn adding_a_new_exclusion_returns_false_and_appends() {
    let mut directories = vec!["/a".to_string(), "/b".to_string()];
    assert!(!set_ide_directory_exclusion(&mut directories, "/c", true));
    assert_eq!(directories, vec!["/a", "/b", "/c"]);
}

#[test]
fn adding_an_existing_exclusion_returns_true_without_duplicate() {
    let mut directories = vec!["/a".to_string(), "/b".to_string()];
    assert!(set_ide_directory_exclusion(&mut directories, "/b", true));
    assert_eq!(directories, vec!["/a", "/b"]);
}

#[test]
fn adding_an_exclusion_normalizes_duplicates_to_one_at_end() {
    let mut directories = vec!["/a".to_string(), "/b".to_string(), "/a".to_string()];
    assert!(set_ide_directory_exclusion(&mut directories, "/a", true));
    assert_eq!(directories, vec!["/b", "/a"]);
}

#[test]
fn removing_an_existing_exclusion_returns_true() {
    let mut directories = vec!["/a".to_string(), "/b".to_string(), "/c".to_string()];
    assert!(set_ide_directory_exclusion(&mut directories, "/b", false));
    assert_eq!(directories, vec!["/a", "/c"]);
}

#[test]
fn removing_a_missing_exclusion_returns_false() {
    let mut directories = vec!["/a".to_string(), "/b".to_string()];
    assert!(!set_ide_directory_exclusion(&mut directories, "/c", false));
    assert_eq!(directories, vec!["/a", "/b"]);
}

#[test]
fn removing_an_exclusion_drops_all_duplicates() {
    let mut directories = vec!["/a".to_string(), "/b".to_string(), "/a".to_string()];
    assert!(set_ide_directory_exclusion(&mut directories, "/a", false));
    assert_eq!(directories, vec!["/b"]);
}

#[test]
fn excluding_empty_directory_name_is_possible() {
    let mut directories = Vec::new();
    assert!(!set_ide_directory_exclusion(&mut directories, "", true));
    assert_eq!(directories, vec![""]);
    assert!(set_ide_directory_exclusion(&mut directories, "", true));
    assert_eq!(directories, vec![""]);
}

#[test]
fn exclusion_matching_is_exact_and_case_sensitive() {
    let mut directories = vec!["/Src".to_string()];
    assert!(!set_ide_directory_exclusion(&mut directories, "/src", true));
    assert_eq!(directories, vec!["/Src", "/src"]);
}

#[test]
fn excluding_multiple_directories_preserves_unrelated_order() {
    let mut directories = vec!["/b".to_string(), "/d".to_string()];
    assert!(!set_ide_directory_exclusion(&mut directories, "/a", true));
    assert!(!set_ide_directory_exclusion(&mut directories, "/c", true));
    assert_eq!(directories, vec!["/b", "/d", "/a", "/c"]);
}

#[test]
fn excluding_from_empty_vector_returns_false() {
    let mut directories = Vec::new();
    assert!(!set_ide_directory_exclusion(
        &mut directories,
        "target",
        true
    ));
    assert_eq!(directories, vec!["target"]);
}

macro_rules! git_indicator_case {
    ($name:ident, $summary:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(git_status_indicator($summary), $expected);
        }
    };
}

git_indicator_case!(
    git_indicator_clean,
    summary(TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED, 0, 0),
    None
);
git_indicator_case!(
    git_indicator_conflict,
    summary(TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED, 1, 0),
    Some(("!", Color::Conflict))
);
git_indicator_case!(
    git_indicator_conflict_wins,
    summary(tracked(1, 1, 1), tracked(1, 1, 1), 1, 1),
    Some(("!", Color::Conflict))
);
git_indicator_case!(
    git_indicator_untracked,
    summary(TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED, 0, 1),
    Some(("U", Color::Created))
);
git_indicator_case!(
    git_indicator_untracked_wins_over_deleted,
    summary(TrackedSummary::UNCHANGED, tracked(0, 0, 1), 0, 1),
    Some(("U", Color::Created))
);
git_indicator_case!(
    git_indicator_worktree_deleted,
    summary(TrackedSummary::UNCHANGED, tracked(0, 0, 1), 0, 0),
    Some(("D", Color::Deleted))
);
git_indicator_case!(
    git_indicator_worktree_modified,
    summary(TrackedSummary::UNCHANGED, tracked(0, 1, 0), 0, 0),
    Some(("M", Color::Modified))
);
git_indicator_case!(
    git_indicator_worktree_deleted_wins_over_modified,
    summary(TrackedSummary::UNCHANGED, tracked(0, 1, 1), 0, 0),
    Some(("D", Color::Deleted))
);
git_indicator_case!(
    git_indicator_worktree_modified_wins_over_index_deleted,
    summary(tracked(0, 0, 1), tracked(0, 1, 0), 0, 0),
    Some(("M", Color::Modified))
);
git_indicator_case!(
    git_indicator_index_deleted,
    summary(tracked(0, 0, 1), TrackedSummary::UNCHANGED, 0, 0),
    Some(("D", Color::Deleted))
);
git_indicator_case!(
    git_indicator_index_modified,
    summary(tracked(0, 1, 0), TrackedSummary::UNCHANGED, 0, 0),
    Some(("M", Color::Modified))
);
git_indicator_case!(
    git_indicator_index_deleted_wins_over_modified,
    summary(tracked(0, 1, 1), TrackedSummary::UNCHANGED, 0, 0),
    Some(("D", Color::Deleted))
);
git_indicator_case!(
    git_indicator_index_added,
    summary(tracked(1, 0, 0), TrackedSummary::UNCHANGED, 0, 0),
    Some(("A", Color::Created))
);
git_indicator_case!(
    git_indicator_index_modified_wins_over_added,
    summary(tracked(1, 1, 0), TrackedSummary::UNCHANGED, 0, 0),
    Some(("M", Color::Modified))
);
git_indicator_case!(
    git_indicator_worktree_added_not_reported,
    summary(TrackedSummary::UNCHANGED, tracked(1, 0, 0), 0, 0),
    None
);
