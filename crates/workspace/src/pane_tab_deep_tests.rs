use super::*;
use gpui::{Bounds, Pixels, point, px, size};

fn tab_at(left: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(left), px(0.)), size(px(80.), px(30.)))
}

fn hidden(viewport: Bounds<Pixels>, scroll_x: f32, lefts: &[f32]) -> Vec<usize> {
    hidden_tab_indices(
        viewport,
        point(px(scroll_x), px(0.)),
        lefts.iter().copied().map(tab_at),
    )
    .collect()
}

macro_rules! hidden_case {
    ($name:ident, $vx:expr, $vw:expr, $scroll:expr, $lefts:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let viewport = Bounds::new(point(px($vx), px(0.)), size(px($vw), px(30.)));
            let expected: Vec<usize> = $expected.to_vec();
            assert_eq!(hidden(viewport, $scroll, &$lefts), expected);
        }
    };
}

hidden_case!(hidden_no_tabs, 100., 200., 0., [], &[]);
hidden_case!(hidden_all_inside, 100., 200., 0., [110., 170., 220.], &[]);
hidden_case!(
    hidden_tabs_to_right,
    100.,
    200.,
    0.,
    [100., 180., 260., 340., 420.],
    &[2, 3, 4]
);
hidden_case!(
    hidden_scrolled_left,
    100.,
    200.,
    -120.,
    [100., 180., 260., 340., 420.],
    &[0, 1, 4]
);
hidden_case!(
    hidden_scroll_fraction_visible,
    100.,
    200.,
    -119.5,
    [100., 180., 260., 340., 420.],
    &[0, 1, 4]
);
hidden_case!(
    hidden_scroll_fraction_hidden,
    100.,
    200.,
    -120.5,
    [100., 180., 260., 340., 420.],
    &[0, 1, 4]
);
hidden_case!(
    hidden_shift_right_by_half,
    100.,
    200.,
    50.,
    [90., 180., 270., 360.],
    &[1, 2, 3]
);
hidden_case!(
    hidden_shift_left_by_half,
    100.,
    200.,
    -50.,
    [90., 180., 270., 360.],
    &[0, 3]
);
hidden_case!(
    hidden_unscrolled_shifted_tabs,
    100.,
    200.,
    0.,
    [90., 180., 270., 360.],
    &[0, 2, 3]
);
hidden_case!(
    hidden_left_tolerance_inside,
    100.,
    200.,
    0.,
    [99.5, 180., 270.],
    &[2]
);
hidden_case!(
    hidden_left_tolerance_crossed,
    100.,
    200.,
    0.,
    [98.5, 180., 220.],
    &[0]
);
hidden_case!(
    hidden_right_tolerance_inside,
    100.,
    200.,
    0.,
    [221., 220.],
    &[]
);
hidden_case!(
    hidden_right_tolerance_crossed,
    100.,
    200.,
    0.,
    [222., 250.],
    &[0, 1]
);
hidden_case!(hidden_right_tolerance_exact, 100., 200., 0., [221.], &[]);
hidden_case!(hidden_right_tolerance_past, 100., 200., 0., [222.], &[0]);
hidden_case!(
    hidden_left_scroll_tolerance_inside,
    100.,
    200.,
    0.5,
    [98.5],
    &[]
);
hidden_case!(
    hidden_left_scroll_tolerance_crossed,
    100.,
    200.,
    -0.5,
    [98.5],
    &[0]
);
hidden_case!(
    hidden_left_side_origin,
    0.,
    200.,
    0.,
    [-180., -100., 0., 100.],
    &[0, 1]
);
hidden_case!(
    hidden_nonzero_viewport_y,
    100.,
    200.,
    0.,
    [90., 180., 270., 360.],
    &[0, 2, 3]
);
hidden_case!(
    hidden_narrow_viewport,
    100.,
    100.,
    0.,
    [80., 100., 120., 170., 190., 220.],
    &[0, 3, 4, 5]
);
hidden_case!(
    hidden_wide_viewport,
    0.,
    800.,
    0.,
    [0., 100., 700., 790., 900.],
    &[3, 4]
);
hidden_case!(
    hidden_duplicate_lefts,
    100.,
    200.,
    0.,
    [90., 90., 180., 180.],
    &[0, 1]
);
hidden_case!(
    hidden_partially_left,
    100.,
    200.,
    0.,
    [-20., 30., 70., 95.],
    &[0, 1, 2, 3]
);
hidden_case!(
    hidden_all_to_left,
    100.,
    200.,
    0.,
    [-500., -300., -100.],
    &[0, 1, 2]
);
hidden_case!(
    hidden_all_to_right,
    100.,
    200.,
    0.,
    [500., 600., 700.],
    &[0, 1, 2]
);
hidden_case!(
    hidden_large_positive_scroll,
    100.,
    200.,
    400.,
    [90., 180., 270., 360.],
    &[0, 1, 2, 3]
);
hidden_case!(
    hidden_large_negative_scroll,
    100.,
    200.,
    -400.,
    [90., 180., 270., 360.],
    &[0, 1, 2, 3]
);
hidden_case!(hidden_single_tab_inside, 100., 200., 0., [150.], &[]);
hidden_case!(hidden_single_tab_outside, 100., 200., 0., [50.], &[0]);
hidden_case!(
    hidden_single_tab_right_outside,
    100.,
    200.,
    0.,
    [350.],
    &[0]
);
hidden_case!(
    hidden_mixed_inside_and_both_sides,
    100.,
    200.,
    0.,
    [10., 150., 350.],
    &[0, 2]
);
hidden_case!(hidden_zero_width_viewport, 100., 0., 0., [100.], &[0]);
hidden_case!(hidden_zero_width_viewport_left, 100., 0., 0., [99.], &[0]);
hidden_case!(hidden_zero_width_viewport_right, 100., 0., 0., [101.], &[0]);

macro_rules! separators_case {
    ($name:ident, $hidden:expr, $actions:expr, $entry:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(tab_actions_separators($hidden, $actions, $entry), $expected);
        }
    };
}

separators_case!(separators_all_false, false, false, false, (false, false));
separators_case!(
    separators_only_hidden_tabs,
    true,
    false,
    false,
    (false, false)
);
separators_case!(separators_only_actions, false, true, false, (false, false));
separators_case!(
    separators_only_entry_point,
    false,
    false,
    true,
    (false, false)
);
separators_case!(
    separators_hidden_and_actions,
    true,
    true,
    false,
    (false, false)
);
separators_case!(
    separators_hidden_and_entry_point,
    true,
    false,
    true,
    (false, false)
);
separators_case!(
    separators_actions_and_entry_point,
    false,
    true,
    true,
    (false, true)
);
separators_case!(separators_all_three, true, true, true, (true, true));

#[test]
fn separators_require_both_actions_and_entry_point() {
    for hidden in [false, true] {
        for actions in [false, true] {
            for entry_point in [false, true] {
                let (leading, trailing) = tab_actions_separators(hidden, actions, entry_point);
                let separated = actions && entry_point;
                assert_eq!(leading, separated && hidden);
                assert_eq!(trailing, separated);
                assert!(leading <= trailing);
            }
        }
    }
}

macro_rules! test_file_case {
    ($name:ident, $path:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                is_test_file_path(util::rel_path::rel_path($path)),
                $expected,
                "{path}",
                path = $path
            );
        }
    };
}

test_file_case!(test_file_spec_ts, "a.spec.ts", true);
test_file_case!(test_file_test_ts, "a.test.ts", true);
test_file_case!(test_file_e2e_test_tsx, "a.e2e.test.tsx", true);
test_file_case!(test_file_spec_js, "a.spec.js", true);
test_file_case!(test_file_spec_jsx, "a.spec.jsx", true);
test_file_case!(test_file_spec_tsx, "a.spec.tsx", true);
test_file_case!(test_file_test_jsx, "a.test.jsx", true);
test_file_case!(test_file_spec_snap_ts, "a.spec.snap.ts", true);
test_file_case!(test_file_spec_d_ts, "a.spec.d.ts", true);
test_file_case!(test_file_multi_dot_spec, "foo.bar.spec.ts", true);
test_file_case!(test_file_dot_prefix_test, ".test.ts", true);
test_file_case!(test_file_dot_prefix_spec, ".spec.ts", true);
test_file_case!(test_file_spec_suffix, "src/a.spec.ts", true);
test_file_case!(test_file_deep_test, "src/components/deep/a.test.js", true);
test_file_case!(test_file_under_tests_dir_root, "__tests__/a.ts", true);
test_file_case!(
    test_file_under_tests_dir_nested,
    "src/__tests__/deep/b.tsx",
    true
);
test_file_case!(
    test_file_under_tests_dir_no_extension,
    "src/__tests__/a",
    true
);
test_file_case!(
    test_file_twice_under_tests_dir,
    "__tests__/__tests__/a.ts",
    true
);
test_file_case!(test_file_tests_dir_is_not_test, "tests/a.ts", false);
test_file_case!(test_file_tests_nested_is_not_test, "src/tests/a.ts", false);
test_file_case!(
    test_file_tests_dir_t_with_suffix,
    "src/__tests__x/a.ts",
    false
);
test_file_case!(test_file_vitest_config, "vitest.config.ts", false);
test_file_case!(test_file_test_only, "test.ts", false);
test_file_case!(test_file_spec_only, "spec.ts", false);
test_file_case!(test_file_spec_no_extension, "a.spec", false);
test_file_case!(test_file_test_no_extension, "a.test", false);
test_file_case!(test_file_latest, "latest.ts", false);
test_file_case!(test_file_specs_plural, "a.specs.ts", false);
test_file_case!(test_file_dash_test, "a-test.ts", false);
test_file_case!(test_file_testfile, "a.testfile.ts", false);
test_file_case!(test_file_mytest, "mytest.ts", false);
test_file_case!(test_file_dir_named_spec, "src.spec/a.ts", false);
test_file_case!(test_file_dir_named_test, "src.test/a.ts", false);
test_file_case!(test_file_named_tests_dir, "a/__tests__", false);
test_file_case!(test_file_named_tests_file, "__tests__", false);
test_file_case!(
    test_file_marker_before_last_extension_only,
    "a.spec.test.ts",
    true
);
test_file_case!(test_file_marker_in_middle_segment, "a.test.spec.foo", true);
test_file_case!(test_file_spec_no_dot_prefix, "spec.tsx", false);
test_file_case!(test_file_test_prefix, "test.spec.ts", true);
test_file_case!(test_file_spec_prefix, "spec.test.ts", true);
