use super::*;
use crate::{DisplayRow, EditorElement, element::gutter_geometry::painted_line_number_bounds};
use gpui::{px, size};
use multi_buffer::MultiBufferRow;

async fn single_excerpt_editor(
    cx: &mut TestAppContext,
    first_line: u32,
    last_line: u32,
) -> EditorTestContext {
    init_test(cx, |_| {});
    let mut marked_text = String::new();
    for line in 1..=250 {
        if line == first_line {
            marked_text.push('«');
        }
        if line == last_line {
            marked_text.push('»');
        }
        marked_text.push_str(&format!("line {line}\n"));
    }
    let mut cx = EditorTestContext::new_multibuffer(cx, [marked_text.as_str()]);
    cx.cx.simulate_resize(size(px(900.), px(900.)));
    cx.cx.run_until_parked();
    cx.cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx
}

fn assert_expand_arrows_leave_line_numbers_readable(
    cx: &mut EditorTestContext,
    expected_lines: [u32; 2],
) {
    cx.cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    let arrows = cx.cx.debug_bounds_with_prefix("ICON-Expand");
    assert_eq!(
        arrows.len(),
        2,
        "the first and last line of the excerpt draw expand arrows: {arrows:?}"
    );

    let style = cx.update_editor(|editor, _, cx| editor.style(cx).clone());
    let editor = cx.editor.clone();
    let (_, layout) = cx
        .cx
        .draw(Default::default(), size(px(900.), px(900.)), |_, _| {
            EditorElement::new(&editor, style)
        });
    let gutter_dimensions = cx.update_editor(|editor, _, _| editor.gutter_dimensions);
    let position_map = cx.update_editor(|editor, _, _| {
        editor
            .last_position_map
            .clone()
            .expect("the editor was laid out")
    });
    let line_height = position_map.line_height;
    let gutter_top = position_map.gutter_hitbox.top();
    let scroll_y = position_map.scroll_position.y;
    let mut arrow_lines = Vec::new();
    for (selector, arrow) in &arrows {
        let display_row = ((((arrow.center().y - gutter_top) / line_height) as f64 + scroll_y)
            .floor()
            .max(0.)) as u32;
        let row_info = position_map
            .snapshot
            .row_infos(DisplayRow(0))
            .nth(display_row as usize)
            .expect("the expand arrow is on a visible row");
        let Some(row) = row_info.multibuffer_row else {
            continue;
        };
        if row_info.expand_info.is_none() {
            continue;
        }
        let line_number = row_info
            .buffer_row
            .expect("an excerpt row has a buffer line")
            + 1;
        for bounds in painted_line_number_bounds(&layout, row, gutter_dimensions.right_padding) {
            assert!(
                !arrow.intersects(&bounds),
                "{selector} at {arrow:?} covers line {line_number} at {bounds:?}"
            );
        }
        arrow_lines.push(line_number);
    }
    arrow_lines.sort_unstable();
    assert_eq!(arrow_lines, expected_lines.to_vec());
    assert!(
        !painted_line_number_bounds(&layout, MultiBufferRow(1), gutter_dimensions.right_padding)
            .is_empty(),
        "the line after the first keeps its line number"
    );
}

#[gpui::test]
async fn expand_arrows_leave_two_digit_section_edge_numbers_readable(cx: &mut TestAppContext) {
    let mut cx = single_excerpt_editor(cx, 31, 58).await;
    assert_expand_arrows_leave_line_numbers_readable(&mut cx, [31, 58]);
}

#[gpui::test]
async fn expand_arrows_leave_three_digit_section_edge_numbers_readable(cx: &mut TestAppContext) {
    let mut cx = single_excerpt_editor(cx, 198, 203).await;
    assert_expand_arrows_leave_line_numbers_readable(&mut cx, [198, 203]);
}

#[gpui::test]
async fn disabled_expand_arrows_keep_section_edge_line_numbers(cx: &mut TestAppContext) {
    let mut cx = single_excerpt_editor(cx, 198, 203).await;
    cx.update_editor(|editor, _, cx| {
        editor.disable_expand_excerpt_buttons(cx);
    });
    let style = cx.update_editor(|editor, _, cx| editor.style(cx).clone());
    let editor = cx.editor.clone();
    let (_, layout) = cx
        .cx
        .draw(Default::default(), size(px(900.), px(900.)), |_, _| {
            EditorElement::new(&editor, style)
        });
    let gutter_dimensions = cx.update_editor(|editor, _, _| editor.gutter_dimensions);
    for row in [MultiBufferRow(0), MultiBufferRow(5)] {
        assert!(
            !painted_line_number_bounds(&layout, row, gutter_dimensions.right_padding).is_empty(),
            "with the expand buttons disabled, {row:?} keeps its line number"
        );
    }
}
