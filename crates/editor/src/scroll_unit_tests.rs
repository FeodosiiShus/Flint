use crate::Anchor;
use crate::scroll::scroll_amount::ScrollDirection;
use crate::scroll::{
    ActiveScrollbarState, Autoscroll, AutoscrollStrategy, ScrollAmount, ScrollbarThumbState,
};
use gpui::{Axis, px};

#[test]
fn line_amount_scrolls_lines_positive() {
    assert_eq!(ScrollAmount::Line(3.0).lines(10.0), 3.0);
}

#[test]
fn line_amount_scrolls_lines_negative() {
    assert_eq!(ScrollAmount::Line(-2.5).lines(10.0), -2.5);
}

#[test]
fn line_amount_ignores_visible_line_count() {
    assert_eq!(ScrollAmount::Line(4.0).lines(0.0), 4.0);
    assert_eq!(ScrollAmount::Line(4.0).lines(100.0), 4.0);
}

#[test]
fn page_amount_leaves_one_line_for_full_page() {
    assert_eq!(ScrollAmount::Page(1.0).lines(10.0), 9.0);
}

#[test]
fn negative_full_page_leaves_one_line() {
    assert_eq!(ScrollAmount::Page(-1.0).lines(10.0), -9.0);
}

#[test]
fn page_amount_multiples_visible_line_count() {
    assert_eq!(ScrollAmount::Page(2.0).lines(10.0), 20.0);
}

#[test]
fn half_page_amount_uses_half_visible_line_count() {
    assert_eq!(ScrollAmount::Page(0.5).lines(10.0), 5.0);
}

#[test]
fn fractional_page_amount_truncates() {
    assert_eq!(ScrollAmount::Page(0.5).lines(11.0), 5.0);
}

#[test]
fn zero_page_amount_scrolls_zero_lines() {
    assert_eq!(ScrollAmount::Page(0.0).lines(10.0), 0.0);
}

#[test]
fn column_amount_scrolls_zero_lines() {
    assert_eq!(ScrollAmount::Column(5.0).lines(10.0), 0.0);
}

#[test]
fn page_width_amount_scrolls_zero_lines() {
    assert_eq!(ScrollAmount::PageWidth(2.0).lines(10.0), 0.0);
}

#[test]
fn line_amount_scrolls_zero_columns() {
    assert_eq!(ScrollAmount::Line(5.0).columns(80.0), 0.0);
}

#[test]
fn page_amount_scrolls_zero_columns() {
    assert_eq!(ScrollAmount::Page(1.0).columns(80.0), 0.0);
}

#[test]
fn column_amount_scrolls_columns() {
    assert_eq!(ScrollAmount::Column(4.0).columns(80.0), 4.0);
}

#[test]
fn column_amount_ignores_visible_columns() {
    assert_eq!(ScrollAmount::Column(4.5).columns(100.0), 4.5);
}

#[test]
fn negative_column_amount_scrolls_left() {
    assert_eq!(ScrollAmount::Column(-3.0).columns(80.0), -3.0);
}

#[test]
fn page_width_amount_multiplies_visible_columns_and_truncates() {
    assert_eq!(ScrollAmount::PageWidth(2.0).columns(10.5), 21.0);
}

#[test]
fn negative_page_width_amount_scrolls_left() {
    assert_eq!(ScrollAmount::PageWidth(-0.5).columns(10.0), -5.0);
}

#[test]
fn full_page_width_amount_leaves_truncated_columns() {
    assert_eq!(ScrollAmount::PageWidth(1.0).columns(7.9), 7.0);
}

#[test]
fn zero_page_width_amount_scrolls_zero_columns() {
    assert_eq!(ScrollAmount::PageWidth(0.0).columns(80.0), 0.0);
}

#[test]
fn line_amount_pixels_scale_by_line_height() {
    assert_eq!(
        ScrollAmount::Line(3.0).pixels(px(20.0), px(500.0)),
        px(60.0)
    );
}

#[test]
fn negative_line_amount_pixels_are_negative() {
    assert_eq!(
        ScrollAmount::Line(-2.0).pixels(px(15.0), px(500.0)),
        px(-30.0)
    );
}

#[test]
fn page_amount_pixels_scale_by_height() {
    assert_eq!(
        ScrollAmount::Page(1.0).pixels(px(20.0), px(500.0)),
        px(500.0)
    );
}

#[test]
fn half_page_amount_pixels_use_half_height() {
    assert_eq!(
        ScrollAmount::Page(0.5).pixels(px(20.0), px(500.0)),
        px(250.0)
    );
}

#[test]
fn column_amount_pixels_are_zero() {
    assert_eq!(
        ScrollAmount::Column(10.0).pixels(px(20.0), px(500.0)),
        px(0.0)
    );
}

#[test]
fn page_width_amount_pixels_are_zero() {
    assert_eq!(
        ScrollAmount::PageWidth(10.0).pixels(px(20.0), px(500.0)),
        px(0.0)
    );
}

#[test]
fn zero_line_amount_pixels_are_zero() {
    assert_eq!(ScrollAmount::Line(0.0).pixels(px(20.0), px(500.0)), px(0.0));
}

#[test]
fn positive_single_page_is_full_page() {
    assert!(ScrollAmount::Page(1.0).is_full_page());
}

#[test]
fn negative_single_page_is_full_page() {
    assert!(ScrollAmount::Page(-1.0).is_full_page());
}

#[test]
fn multiple_page_is_not_full_page() {
    assert!(!ScrollAmount::Page(2.0).is_full_page());
}

#[test]
fn fractional_page_is_not_full_page() {
    assert!(!ScrollAmount::Page(0.5).is_full_page());
}

#[test]
fn zero_page_is_not_full_page() {
    assert!(!ScrollAmount::Page(0.0).is_full_page());
}

#[test]
fn line_amount_is_not_full_page() {
    assert!(!ScrollAmount::Line(1.0).is_full_page());
}

#[test]
fn column_amount_is_not_full_page() {
    assert!(!ScrollAmount::Column(1.0).is_full_page());
}

#[test]
fn page_width_amount_is_not_full_page() {
    assert!(!ScrollAmount::PageWidth(1.0).is_full_page());
}

#[test]
fn positive_line_direction_is_downwards() {
    let direction = ScrollAmount::Line(1.0).direction();
    assert!(!direction.is_upwards());
    assert!(matches!(direction, ScrollDirection::Downwards));
}

#[test]
fn zero_line_direction_is_downwards() {
    assert!(matches!(
        ScrollAmount::Line(0.0).direction(),
        ScrollDirection::Downwards
    ));
}

#[test]
fn negative_line_direction_is_upwards() {
    let direction = ScrollAmount::Line(-1.0).direction();
    assert!(direction.is_upwards());
    assert!(matches!(direction, ScrollDirection::Upwards));
}

#[test]
fn positive_page_direction_is_downwards() {
    assert!(matches!(
        ScrollAmount::Page(1.0).direction(),
        ScrollDirection::Downwards
    ));
}

#[test]
fn zero_page_direction_is_downwards() {
    assert!(matches!(
        ScrollAmount::Page(0.0).direction(),
        ScrollDirection::Downwards
    ));
}

#[test]
fn negative_page_direction_is_upwards() {
    assert!(matches!(
        ScrollAmount::Page(-1.0).direction(),
        ScrollDirection::Upwards
    ));
}

#[test]
fn positive_column_direction_is_rightwards() {
    let direction = ScrollAmount::Column(1.0).direction();
    assert!(!direction.is_upwards());
    assert!(matches!(direction, ScrollDirection::Rightwards));
}

#[test]
fn zero_column_direction_is_rightwards() {
    assert!(matches!(
        ScrollAmount::Column(0.0).direction(),
        ScrollDirection::Rightwards
    ));
}

#[test]
fn negative_column_direction_is_leftwards() {
    let direction = ScrollAmount::Column(-1.0).direction();
    assert!(!direction.is_upwards());
    assert!(matches!(direction, ScrollDirection::Leftwards));
}

#[test]
fn negative_zero_column_direction_is_leftwards() {
    assert!(matches!(
        ScrollAmount::Column(-0.0).direction(),
        ScrollDirection::Leftwards
    ));
}

#[test]
fn positive_page_width_direction_falls_back_to_upwards() {
    assert!(matches!(
        ScrollAmount::PageWidth(1.0).direction(),
        ScrollDirection::Upwards
    ));
}

#[test]
fn negative_page_width_direction_falls_back_to_upwards() {
    assert!(matches!(
        ScrollAmount::PageWidth(-1.0).direction(),
        ScrollDirection::Upwards
    ));
}

#[test]
fn autoscroll_fit_uses_fit_strategy() {
    assert_eq!(
        Autoscroll::fit(),
        Autoscroll::Strategy(AutoscrollStrategy::Fit, None)
    );
}

#[test]
fn autoscroll_newest_uses_newest_strategy() {
    assert_eq!(
        Autoscroll::newest(),
        Autoscroll::Strategy(AutoscrollStrategy::Newest, None)
    );
}

#[test]
fn autoscroll_center_uses_center_strategy() {
    assert_eq!(
        Autoscroll::center(),
        Autoscroll::Strategy(AutoscrollStrategy::Center, None)
    );
}

#[test]
fn autoscroll_focused_uses_focused_strategy() {
    assert_eq!(
        Autoscroll::focused(),
        Autoscroll::Strategy(AutoscrollStrategy::Focused, None)
    );
}

#[test]
fn autoscroll_top_uses_top_strategy() {
    assert_eq!(
        Autoscroll::top(),
        Autoscroll::Strategy(AutoscrollStrategy::Top, None)
    );
}

#[test]
fn autoscroll_bottom_uses_bottom_strategy() {
    assert_eq!(
        Autoscroll::bottom(),
        Autoscroll::Strategy(AutoscrollStrategy::Bottom, None)
    );
}

#[test]
fn autoscroll_top_relative_uses_offset_strategy() {
    assert_eq!(
        Autoscroll::top_relative(5.0),
        Autoscroll::Strategy(AutoscrollStrategy::TopRelative(5.0), None)
    );
}

#[test]
fn autoscroll_bottom_relative_uses_offset_strategy() {
    assert_eq!(
        Autoscroll::bottom_relative(3.0),
        Autoscroll::Strategy(AutoscrollStrategy::BottomRelative(3.0), None)
    );
}

#[test]
fn autoscroll_for_anchor_attaches_anchor_to_strategy() {
    assert_eq!(
        Autoscroll::center().for_anchor(Anchor::Min),
        Autoscroll::Strategy(AutoscrollStrategy::Center, Some(Anchor::Min))
    );
}

#[test]
fn autoscroll_for_anchor_preserves_relative_strategy() {
    assert_eq!(
        Autoscroll::top_relative(2.0).for_anchor(Anchor::Min),
        Autoscroll::Strategy(AutoscrollStrategy::TopRelative(2.0), Some(Anchor::Min))
    );
}

#[test]
fn autoscroll_for_anchor_leaves_next_untouched() {
    assert_eq!(Autoscroll::Next.for_anchor(Anchor::Min), Autoscroll::Next);
}

#[test]
fn autoscroll_strategy_default_is_center() {
    assert_eq!(AutoscrollStrategy::default(), AutoscrollStrategy::Center);
}

#[test]
fn autoscroll_strategy_variants_compare() {
    assert_ne!(AutoscrollStrategy::Fit, AutoscrollStrategy::Newest);
    assert_ne!(AutoscrollStrategy::Top, AutoscrollStrategy::Bottom);
    assert_ne!(
        AutoscrollStrategy::TopRelative(1.0),
        AutoscrollStrategy::TopRelative(2.0)
    );
    assert_eq!(
        AutoscrollStrategy::BottomRelative(4.0),
        AutoscrollStrategy::BottomRelative(4.0)
    );
}

#[test]
fn active_scrollbar_reports_horizontal_thumb_state() {
    let state = ActiveScrollbarState::new(Axis::Horizontal, ScrollbarThumbState::Hovered);
    assert!(matches!(
        state.thumb_state_for_axis(Axis::Horizontal),
        Some(ScrollbarThumbState::Hovered)
    ));
    assert!(state.thumb_state_for_axis(Axis::Vertical).is_none());
}

#[test]
fn active_scrollbar_reports_vertical_thumb_state() {
    let state = ActiveScrollbarState::new(Axis::Vertical, ScrollbarThumbState::Dragging);
    assert!(matches!(
        state.thumb_state_for_axis(Axis::Vertical),
        Some(ScrollbarThumbState::Dragging)
    ));
    assert!(state.thumb_state_for_axis(Axis::Horizontal).is_none());
}

#[test]
fn scrollbar_thumb_state_defaults_to_idle() {
    assert!(ScrollbarThumbState::default() == ScrollbarThumbState::Idle);
}

#[test]
fn scrollbar_thumb_states_are_distinct() {
    assert!(ScrollbarThumbState::Idle != ScrollbarThumbState::Hovered);
    assert!(ScrollbarThumbState::Hovered != ScrollbarThumbState::Dragging);
}
