use super::*;
use gpui::px;

macro_rules! inner_radius_case {
    ($name:ident, $radius:expr, $border:expr, $padding:expr, $self_border:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                inner_corner_radius(px($radius), px($border), px($padding), px($self_border)),
                px($expected)
            );
        }
    };
}

inner_radius_case!(inner_radius_zero_everything, 0., 0., 0., 0., 0.);
inner_radius_case!(inner_radius_equal_to_border, 4., 4., 0., 0., 0.);
inner_radius_case!(inner_radius_equal_to_border_and_padding, 8., 4., 4., 0., 0.);
inner_radius_case!(inner_radius_self_border_restores_one, 8., 4., 4., 1., 1.);
inner_radius_case!(inner_radius_self_border_restores_two, 8., 3., 2., 2., 5.);
inner_radius_case!(inner_radius_border_only, 10., 2., 0., 0., 8.);
inner_radius_case!(inner_radius_padding_only, 10., 0., 3., 0., 7.);
inner_radius_case!(inner_radius_border_and_padding, 12., 1., 3., 0., 8.);
inner_radius_case!(inner_radius_self_border_exceeds_inset, 12., 1., 3., 5., 13.);
inner_radius_case!(inner_radius_negative_result_clamps, 6., 4., 4., 0., 0.);
inner_radius_case!(
    inner_radius_negative_result_with_self_border,
    6.,
    4.,
    4.,
    1.,
    0.
);
inner_radius_case!(inner_radius_fractional_values, 7.5, 0.5, 1.25, 0.25, 6.);
inner_radius_case!(inner_radius_large_values, 100., 2., 8., 0., 90.);
inner_radius_case!(inner_radius_large_border, 100., 20., 8., 0., 72.);
inner_radius_case!(inner_radius_large_padding, 100., 2., 30., 0., 68.);
inner_radius_case!(
    inner_radius_negative_border_increases_radius,
    10.,
    -2.,
    0.,
    0.,
    12.
);
inner_radius_case!(
    inner_radius_negative_padding_increases_radius,
    10.,
    0.,
    -2.,
    0.,
    12.
);
inner_radius_case!(inner_radius_tiny_fraction, 1.5, 0.25, 0.25, 0., 1.);
inner_radius_case!(inner_radius_quarter_pixels, 4.25, 0.25, 0.5, 0.25, 3.75);
inner_radius_case!(
    inner_radius_self_border_zero_when_child_borderless,
    16.,
    1.,
    12.,
    0.,
    3.
);

macro_rules! solver_root_case {
    ($name:ident, $radius:expr, $border:expr, $padding:expr, $level:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let solver = CornerSolver::new(px($radius), px($border), px($padding));
            assert_eq!(solver.corner_radius($level), px($expected));
        }
    };
}

solver_root_case!(solver_root_zero_insets, 8., 0., 0., 0, 8.);
solver_root_case!(solver_root_border_only, 8., 2., 0., 0, 6.);
solver_root_case!(solver_root_padding_only, 8., 0., 2., 0, 6.);
solver_root_case!(solver_root_border_and_padding, 8., 2., 2., 0, 4.);
solver_root_case!(solver_root_clamps_overflow, 8., 6., 6., 0, 0.);
solver_root_case!(solver_root_fractional, 7.5, 1.5, 2., 0, 4.);
solver_root_case!(solver_root_no_children_level_one, 8., 2., 2., 1, 0.);
solver_root_case!(solver_root_no_children_level_ten, 8., 2., 2., 10, 0.);

#[test]
fn solver_root_matches_inner_corner_radius() {
    for radius in [4., 8., 12., 16., 24.] {
        for border in [0., 1., 2.] {
            for padding in [0., 2., 4., 8.] {
                let solver = CornerSolver::new(px(radius), px(border), px(padding));
                assert_eq!(
                    solver.corner_radius(0),
                    inner_corner_radius(px(radius), px(border), px(padding), px(0.))
                );
            }
        }
    }
}

macro_rules! solver_level_case {
    ($name:ident, $radius:expr, $border:expr, $padding:expr, $children:expr, $level:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let mut solver = CornerSolver::new(px($radius), px($border), px($padding));
            for (child_border, child_padding) in $children {
                solver = solver.add_child(px(child_border), px(child_padding));
            }
            assert_eq!(solver.corner_radius($level), px($expected));
        }
    };
}

solver_level_case!(solver_one_child_level_one, 16., 1., 2., [(0., 0.)], 1, 13.);
solver_level_case!(solver_one_child_with_insets, 16., 1., 2., [(2., 3.)], 1, 8.);
solver_level_case!(solver_one_child_clamps, 8., 1., 2., [(10., 10.)], 1, 0.);
solver_level_case!(
    solver_two_children_level_one,
    20.,
    0.,
    2.,
    [(2., 2.), (4., 4.)],
    1,
    14.
);
solver_level_case!(
    solver_two_children_level_two,
    20.,
    0.,
    2.,
    [(2., 2.), (4., 4.)],
    2,
    6.
);
solver_level_case!(
    solver_three_children_middle,
    30.,
    1.,
    1.,
    [(2., 3.), (4., 5.), (6., 7.)],
    2,
    14.
);
solver_level_case!(
    solver_three_children_last,
    30.,
    1.,
    1.,
    [(2., 3.), (4., 5.), (6., 7.)],
    3,
    1.
);
solver_level_case!(
    solver_three_children_beyond,
    30.,
    1.,
    1.,
    [(2., 3.), (4., 5.), (6., 7.)],
    4,
    0.
);
solver_level_case!(
    solver_two_children_second_border_only,
    20.,
    0.,
    0.,
    [(0., 0.), (3., 0.)],
    2,
    17.
);
solver_level_case!(
    solver_two_children_second_padding_only,
    20.,
    0.,
    0.,
    [(0., 0.), (0., 3.)],
    2,
    17.
);
solver_level_case!(
    solver_fractional_chain,
    12.,
    0.5,
    1.5,
    [(1., 1.), (0.5, 0.25)],
    2,
    7.25
);
solver_level_case!(
    solver_zero_root_clamps_children,
    0.,
    1.,
    1.,
    [(0., 0.), (0., 0.)],
    2,
    0.
);
solver_level_case!(
    solver_negative_child_values_grow,
    10.,
    0.,
    0.,
    [(-1., -2.)],
    1,
    13.
);
solver_level_case!(
    solver_unsorted_values_accumulate,
    16.,
    1.,
    1.,
    [(1., 2.), (4., 5.), (0., 0.)],
    2,
    2.
);

macro_rules! solver_level_after_case {
    ($name:ident, $children:expr, $level:expr, $expected_three:expr, $expected_four:expr) => {
        #[test]
        fn $name() {
            let mut solver = CornerSolver::new(px(12.), px(1.), px(1.));
            for (child_border, child_padding) in $children {
                solver = solver.add_child(px(child_border), px(child_padding));
            }
            assert_eq!(solver.corner_radius(3), px($expected_three));
            assert_eq!(solver.corner_radius(4), px($expected_four));
        }
    };
}

solver_level_after_case!(
    solver_chain_three_levels,
    [(1., 1.), (1., 1.), (1., 1.)],
    3,
    4.,
    0.
);
solver_level_after_case!(
    solver_chain_three_levels_clamped,
    [(2., 2.), (2., 2.), (2., 2.)],
    3,
    0.,
    0.
);
solver_level_after_case!(
    solver_chain_two_levels_third_missing,
    [(1., 1.), (1., 1.)],
    3,
    0.,
    0.
);

#[test]
fn solver_levels_never_grow_when_insets_are_non_negative() {
    for radius in [0., 4., 8., 16., 32.] {
        let mut solver = CornerSolver::new(px(radius), px(1.), px(1.));
        for (border, padding) in [(1., 1.), (2., 2.), (0.5, 0.5), (3., 4.)] {
            solver = solver.add_child(px(border), px(padding));
        }
        let mut previous = solver.corner_radius(0);
        for level in 1..=5 {
            let current = solver.corner_radius(level);
            assert!(
                current <= previous,
                "level {level} grew from {previous:?} to {current:?}"
            );
            previous = current;
        }
    }
}

#[test]
fn solver_more_children_do_not_change_existing_shallow_levels() {
    let base = CornerSolver::new(px(20.), px(1.), px(2.)).add_child(px(2.), px(3.));
    let extra = CornerSolver::new(px(20.), px(1.), px(2.))
        .add_child(px(2.), px(3.))
        .add_child(px(5.), px(6.))
        .add_child(px(7.), px(8.));
    for level in [0, 1] {
        assert_eq!(base.corner_radius(level), extra.corner_radius(level));
    }
}

#[test]
fn solver_child_ordering_changes_deep_levels() {
    let first = CornerSolver::new(px(20.), px(0.), px(0.))
        .add_child(px(5.), px(5.))
        .add_child(px(1.), px(1.));
    let second = CornerSolver::new(px(20.), px(0.), px(0.))
        .add_child(px(1.), px(1.))
        .add_child(px(5.), px(5.));
    assert_eq!(first.corner_radius(2), px(8.));
    assert_eq!(second.corner_radius(2), px(8.));
    assert_eq!(first.corner_radius(1), px(10.));
    assert_eq!(second.corner_radius(1), px(18.));
}

#[test]
fn solver_level_far_past_children_is_zero() {
    let solver = CornerSolver::new(px(100.), px(0.), px(0.))
        .add_child(px(1.), px(1.))
        .add_child(px(1.), px(1.));
    for level in [3, 4, 10, 1000] {
        assert_eq!(solver.corner_radius(level), px(0.));
    }
}

#[test]
fn solver_clamps_inner_radius_for_every_nested_level() {
    let solver = CornerSolver::new(px(6.), px(4.), px(4.))
        .add_child(px(4.), px(4.))
        .add_child(px(4.), px(4.))
        .add_child(px(4.), px(4.));
    for level in 0..=5 {
        assert!(solver.corner_radius(level) >= px(0.));
    }
}
