use super::wide_tables::show_table_answer;
use super::*;

#[gpui::test]
fn a_task_box_stands_level_with_its_text(cx: &mut TestAppContext) {
    let markdown = answer(cx, "- [x] done");
    let view = show_table_answer(markdown, px(420.), cx);
    let line = view.update(|window, cx| {
        AgentText::Message
            .line_height(cx)
            .to_pixels(AgentText::Message.size(cx).into(), window.rem_size())
    });
    let column = selector_bounds(view, "wide-table-column");
    let marker = selector_bounds(view, "markdown-task-marker-0");
    assert_close(
        marker.center().y - column.top(),
        line / 2.,
        "the box is in the middle of its line",
    );
}
