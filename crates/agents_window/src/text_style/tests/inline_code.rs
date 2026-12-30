use super::wide_tables::show_table_answer;
use super::*;

fn chip_quads(cx: &mut VisualTestContext) -> Vec<Bounds<Pixels>> {
    let fill = answer_style(cx)
        .inline_code
        .background_color
        .expect("the inline code fill is set");
    cx.update(|window, _| {
        let scale = window.scale_factor();
        window
            .painted_quads()
            .into_iter()
            .filter(|quad| quad.background == Background::from(fill))
            .map(|quad| unscaled_bounds(quad.bounds, scale))
            .collect()
    })
}

#[gpui::test]
fn short_inline_code_moves_as_a_whole_without_leaving_a_stub(cx: &mut TestAppContext) {
    let source = (0..40)
        .map(|count| format!("{} `git diff` tail", "a ".repeat(count)))
        .collect::<Vec<_>>()
        .join("\n\n");
    let markdown = answer(cx, &source);
    let (_, cx) = cx.add_window_view(answer_view(markdown));
    cx.simulate_resize(size(px(900.), px(3000.)));
    cx.run_until_parked();
    let quads = chip_quads(cx);
    assert_eq!(
        quads.len(),
        40,
        "a short chip was broken in two or left a stub: {quads:?}"
    );
}

#[gpui::test]
fn wrapped_inline_code_in_a_table_cell_lines_up(cx: &mut TestAppContext) {
    let source = "| A | B |\n| --- | --- |\n| `cargo build release candidate quietly` | x |\n";
    let markdown = answer(cx, source);
    let cx = show_table_answer(markdown, px(420.), cx);
    let cell = selector_bounds(cx, "markdown_table_cell_0_0");
    let quads: Vec<_> = chip_quads(cx)
        .into_iter()
        .filter(|quad| cell.intersects(quad))
        .collect();
    assert!(
        quads.len() >= 2,
        "the chip did not wrap in the cell: {quads:?}"
    );
    let first_left = quads[0].left();
    for quad in &quads {
        assert_close(quad.left(), first_left, "wrapped chip lines line up");
    }
}
