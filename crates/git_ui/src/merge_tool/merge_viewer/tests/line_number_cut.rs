use gpui::TestAppContext;

use super::{BASE, settled_viewer};
use crate::merge_tool::{
    merge_gutter::{
        geometry::{gutter_layout, icons_area_width, line_number_left},
        line_number_text_width,
    },
    merge_ribbons::DIVIDER_WIDTH,
};

const LEFT_CONFLICT: &str = "a\nL\nc\n";
const RIGHT_CONFLICT: &str = "a\nR\nc\n";
const LINE_COUNT: u32 = 4;

#[gpui::test]
async fn merge_tool_viewer_line_numbers_are_not_cut_by_the_pane_dividers(cx: &mut TestAppContext) {
    let (_viewer, cx) = settled_viewer(cx, LEFT_CONFLICT, BASE, RIGHT_CONFLICT);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let left_accept = cx
        .debug_bounds("merge-gutter-icon-left-0")
        .expect("the left pane gutter draws its Accept icon");
    let left_ignore = cx
        .debug_bounds("merge-gutter-icon-left-1")
        .expect("the left pane gutter draws its Ignore icon");
    let right_accept = cx
        .debug_bounds("merge-gutter-icon-right-0")
        .expect("the right pane gutter draws its Accept icon");

    let (line_width, left_layout, middle_layout, right_layout) = cx.update(|window, cx| {
        let line_width = line_number_text_width(window, cx, LINE_COUNT);
        (
            line_width,
            gutter_layout(line_width, icons_area_width(2), true, true, false),
            gutter_layout(line_width, icons_area_width(0), true, false, true),
            gutter_layout(line_width, icons_area_width(2), true, false, false),
        )
    });

    let divider_left = left_accept.right().as_f32();
    let middle_gutter_left = divider_left + DIVIDER_WIDTH;
    let middle_number_right =
        middle_gutter_left + line_number_left(&middle_layout, false, line_width) + line_width;
    let middle_gutter_divider = middle_gutter_left + middle_layout.separator;
    assert!(
        middle_number_right <= middle_gutter_divider,
        "the result pane's line number ends at {middle_number_right} past its gutter divider at {middle_gutter_divider}"
    );

    let right_gutter_left = right_accept.left().as_f32();
    let right_number_right =
        right_gutter_left + line_number_left(&right_layout, false, line_width) + line_width;
    let right_gutter_divider = right_gutter_left + right_layout.separator;
    assert!(
        right_number_right <= right_gutter_divider,
        "the right pane's line number ends at {right_number_right} past its gutter divider at {right_gutter_divider}"
    );

    let left_gutter_left = divider_left - left_layout.width;
    let left_icons_start = left_ignore.left().as_f32();
    let left_number_left = left_gutter_left + line_number_left(&left_layout, true, line_width);
    let left_number_right = left_number_left + line_width;
    let wider_number_right = left_gutter_left
        + line_number_left(&left_layout, true, line_width * 2.0)
        + line_width * 2.0;
    assert!(
        left_number_right <= left_icons_start,
        "the left pane's line number ends at {left_number_right} under the divider icons at {left_icons_start}"
    );
    assert!(
        (wider_number_right - left_number_right).abs() < 0.001,
        "the left pane's line numbers are not right-aligned: a wider number ends at {wider_number_right}, a narrower one at {left_number_right}"
    );
}
