use super::wide_tables::show_table_answer;
use super::*;

/// The column in the narrowest window, the text's inset taken off.
const NARROWEST_ANSWER_WIDTH: Pixels = px(344.);

const PATH_TABLE: &str = "| File | What it does |\n| --- | --- |\n\
    | crates/agents_window/src/thread_view/timeline.rs | Draws every row of the conversation \
    and keeps the list in step with the thread, also while an answer is being written. |";

const FOUR_COLUMNS: &str = "| Setting | Default | Where | Meaning |\n| --- | --- | --- | --- |\n\
    | `agent.always_allow_tool_actions` | false | settings.json | Run every tool without asking |";

fn assert_columns_inside(cx: &mut TestAppContext, source: &str, columns: usize, width: Pixels) {
    let markdown = answer(cx, source);
    let view = show_table_answer(markdown, width, cx);
    let column = selector_bounds(view, "wide-table-column");
    for index in 0..columns {
        let cell = selector_bounds(view, &format!("markdown_table_cell_0_{index}"));
        assert!(
            cell.right() <= column.right() + px(1.),
            "column {index} is outside at {width:?}: {cell:?} in {column:?}"
        );
    }
}

#[gpui::test]
fn a_path_shares_the_width_with_the_other_columns(cx: &mut TestAppContext) {
    assert_columns_inside(cx, PATH_TABLE, 2, px(768.));
    let markdown = answer(cx, PATH_TABLE);
    let view = show_table_answer(markdown, px(768.), cx);
    let description = selector_bounds(view, "markdown_table_cell_0_1");
    assert!(
        description.size.width >= px(300.),
        "the description is not pressed aside: {description:?}"
    );
}

#[gpui::test]
fn up_to_four_columns_fit_the_narrowest_window(cx: &mut TestAppContext) {
    assert_columns_inside(cx, PATH_TABLE, 2, NARROWEST_ANSWER_WIDTH);
    assert_columns_inside(cx, FOUR_COLUMNS, 4, NARROWEST_ANSWER_WIDTH);
}

#[gpui::test]
fn cells_of_a_high_row_stand_at_its_top(cx: &mut TestAppContext) {
    let words = "many words ".repeat(20);
    let source = format!("| Short | Long |\n| --- | --- |\n| one | {words}|");
    let markdown = answer(cx, &source);
    let view = show_table_answer(markdown, px(420.), cx);
    let short = selector_bounds(view, "markdown_table_content_0_0");
    let long = selector_bounds(view, "markdown_table_content_0_1");
    assert_close(short.top(), long.top(), "the cells start on one line");
    assert!(
        short.size.height < long.size.height,
        "the short cell is not stretched over the row: {short:?} {long:?}"
    );
}
