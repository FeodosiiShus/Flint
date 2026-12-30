use super::*;
use gpui::{ScrollDelta, ScrollWheelEvent, TouchPhase};

const WIDE_ANSWER_WIDTH: Pixels = px(768.);
const NARROW_ANSWER_WIDTH: Pixels = px(420.);
const HEADER_WORDS: [&str; 10] = [
    "Consideration",
    "Numberedness",
    "Unassignedness",
    "Pathfindingly",
    "Behaviouristic",
    "Coverageability",
    "Riskinessfully",
    "Ownerships",
    "Noteworthy",
    "Nextstepping",
];
const CELL_WORDS: [&str; 10] = [
    "crategraphing",
    "numberingness",
    "unassignedness",
    "valueholderish",
    "seventeenthly",
    "widgetryworks",
    "mediumness",
    "Clintonshire",
    "remarksable",
    "verification",
];

fn ten_column_table() -> String {
    let header = HEADER_WORDS.join(" | ");
    let rules = ["---"; 10].join(" | ");
    let cells = CELL_WORDS.join(" | ");
    format!("| {header} |\n| {rules} |\n| {cells} |\n\nAfter the table.")
}

pub(super) struct TableAnswerView {
    markdown: Entity<Markdown>,
    width: Pixels,
    _subscription: Subscription,
}

impl TableAnswerView {
    fn new(markdown: Entity<Markdown>, width: Pixels, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&markdown, |_, _, cx| cx.notify());
        Self {
            markdown,
            width,
            _subscription: subscription,
        }
    }
}

impl Render for TableAnswerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(15.));
        let style = markdown_style(AgentText::Message, window, cx);
        div().w(self.width).flex_none().px(ANSWER_INSET).child(
            div()
                .debug_selector(|| "wide-table-column".into())
                .w_full()
                .min_w_0()
                .child(MarkdownElement::new(self.markdown.clone(), style)),
        )
    }
}

fn table_answer_view(
    markdown: Entity<Markdown>,
    width: Pixels,
) -> impl FnOnce(&mut Window, &mut Context<TableAnswerView>) -> TableAnswerView {
    move |_, cx| TableAnswerView::new(markdown, width, cx)
}

pub(super) fn show_table_answer(
    markdown: Entity<Markdown>,
    width: Pixels,
    cx: &mut TestAppContext,
) -> &mut VisualTestContext {
    let (_, cx) = cx.add_window_view(table_answer_view(markdown, width));
    cx.simulate_resize(size(px(900.), px(1200.)));
    cx.run_until_parked();
    cx
}

fn check_ten_column_table(cx: &mut TestAppContext, width: Pixels) {
    let markdown = answer(cx, &ten_column_table());
    let view = show_table_answer(markdown, width, cx);

    let column = selector_bounds(view, "wide-table-column");
    let header = selector_bounds(view, "markdown_table_header_cell_0");
    let row = selector_bounds(view, "markdown_table_cell_0_0");
    let last_header = selector_bounds(view, "markdown_table_header_cell_9");
    let last_row = selector_bounds(view, "markdown_table_cell_0_9");

    assert_close(header.size.height, px(32.), "the header stays on one line");
    assert_close(row.size.height, px(35.), "the row stays on one line");
    assert!(
        last_header.right() > column.right() + px(1.),
        "the header columns keep their words and extend past the conversation column: {last_header:?} in {column:?}"
    );
    assert!(
        last_row.right() > column.right() + px(1.),
        "the value columns keep their words and extend past the conversation column: {last_row:?} in {column:?}"
    );

    let table = selector_bounds(view, "markdown_table");
    let first_before = header;
    let last_before = last_header;
    view.simulate_event(ScrollWheelEvent {
        position: first_before.center(),
        delta: ScrollDelta::Pixels(point(px(-2000.), px(0.))),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
    });
    view.run_until_parked();

    let first_after = selector_bounds(view, "markdown_table_header_cell_0");
    let last_after = selector_bounds(view, "markdown_table_header_cell_9");
    let travel = first_before.left() - first_after.left();
    assert!(
        travel > px(20.),
        "the table scrolls sideways by {travel:?} when the wheel turns"
    );
    assert_close(first_after.top(), first_before.top(), "the row stays put");
    assert!(
        last_after.left() < last_before.left(),
        "the last column moves left with the scroll"
    );
    assert!(
        last_after.left() < table.right(),
        "the last column scrolls into view: {last_after:?} in {table:?}"
    );
}

#[gpui::test]
fn wide_table_keeps_whole_words_and_scrolls_sideways(cx: &mut TestAppContext) {
    check_ten_column_table(cx, WIDE_ANSWER_WIDTH);
}

#[gpui::test]
fn narrow_table_keeps_whole_words_and_scrolls_sideways(cx: &mut TestAppContext) {
    check_ten_column_table(cx, NARROW_ANSWER_WIDTH);
}

#[gpui::test]
fn short_columns_follow_their_content(cx: &mut TestAppContext) {
    let source = "| File | Description |\n| --- | --- |\n| main.rs | A longer description of what the file does |\n";
    let markdown = answer(cx, source);
    let view = show_table_answer(markdown, WIDE_ANSWER_WIDTH, cx);

    let first = selector_bounds(view, "markdown_table_header_cell_0");
    let second = selector_bounds(view, "markdown_table_header_cell_1");
    assert!(
        second.size.width > first.size.width + px(1.),
        "the description column follows its content and is wider than the short file column: {first:?} vs {second:?}"
    );
}

#[gpui::test]
fn narrow_prose_table_wraps_into_the_column(cx: &mut TestAppContext) {
    let source = "| Code | Description |\n\
                  | --- | --- |\n\
                  | `add` | Adds two numbers together and returns the sum of them |\n\
                  | `subtract` | Takes one number away from another and returns what remains |\n\n\
                  After the table.";
    let markdown = answer(cx, source);
    let view = show_table_answer(markdown, NARROW_ANSWER_WIDTH, cx);

    let column = selector_bounds(view, "wide-table-column");
    let table = selector_bounds(view, "markdown_table");
    let last_header = selector_bounds(view, "markdown_table_header_cell_1");
    let last_row = selector_bounds(view, "markdown_table_cell_0_1");

    assert!(
        table.right() <= column.right() + px(1.),
        "the table fits the narrow column: {table:?} in {column:?}"
    );
    assert!(
        last_header.right() <= column.right() + px(1.),
        "the last header column is visible: {last_header:?} in {column:?}"
    );
    assert!(
        last_row.right() <= column.right() + px(1.),
        "the last column is visible: {last_row:?} in {column:?}"
    );
    assert!(
        last_row.size.height > px(35.),
        "the description wraps instead of being cut off: {last_row:?}"
    );
}

#[gpui::test]
fn a_long_identifier_wraps_only_where_the_column_is_too_narrow(cx: &mut TestAppContext) {
    let source = "| Code | Description |\n\
                  | --- | --- |\n\
                  | `calculate_the_total_value_of_the_customer_account` | Computes it |\n\n\
                  After the table.";
    for (width, on_one_line) in [(WIDE_ANSWER_WIDTH, true), (NARROW_ANSWER_WIDTH, false)] {
        let markdown = answer(cx, source);
        let view = show_table_answer(markdown, width, cx);

        let column = selector_bounds(view, "wide-table-column");
        let row = selector_bounds(view, "markdown_table_cell_0_0");
        let last = selector_bounds(view, "markdown_table_cell_0_1");
        assert_eq!(row.size.height < px(50.), on_one_line, "{width:?}: {row:?}");
        assert!(
            last.right() <= column.right() + px(1.),
            "{width:?}: {last:?}"
        );
    }
}
