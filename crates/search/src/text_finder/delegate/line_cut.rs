use gpui::{Pixels, TextStyle, WindowTextSystem};

pub(super) fn cut_before_match(
    line: &str,
    match_start: usize,
    match_end: usize,
    available_width: Pixels,
    text_style: &TextStyle,
    font_size: Pixels,
    text_system: &WindowTextSystem,
) -> usize {
    if match_start == 0 || available_width <= Pixels::ZERO || line.get(..match_start).is_none() {
        return 0;
    }
    let layout = text_system.layout_line(line, font_size, &[text_style.to_run(line.len())], None);
    if layout.width <= available_width {
        return 0;
    }
    let ellipsis = "…";
    let ellipsis_width = text_system
        .layout_line(
            ellipsis,
            font_size,
            &[text_style.to_run(ellipsis.len())],
            None,
        )
        .width;
    let budget = available_width - ellipsis_width * 2.;
    if budget <= Pixels::ZERO {
        return match_start;
    }
    let match_end = match_end.clamp(match_start, line.len());
    let required_x = layout.x_for_index(match_end) - budget;
    if required_x <= Pixels::ZERO {
        return 0;
    }
    layout
        .runs
        .iter()
        .flat_map(|run| run.glyphs.iter())
        .find_map(|glyph| {
            (glyph.position.x >= required_x && line.is_char_boundary(glyph.index))
                .then_some(glyph.index)
        })
        .unwrap_or(match_start)
        .min(match_start)
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, TextStyle, WindowTextSystem, px};

    use super::cut_before_match;

    const LINE: &str =
        "return this.lines.reduce((sum, item) => sum + item.product.price * item.quantity, 0);";

    fn cut(
        line: &str,
        match_start: usize,
        match_end: usize,
        width: f32,
        cx: &TestAppContext,
    ) -> usize {
        let text_system = WindowTextSystem::new(cx.text_system().clone());
        cut_before_match(
            line,
            match_start,
            match_end,
            px(width),
            &TextStyle::default(),
            px(10.),
            &text_system,
        )
    }

    #[gpui::test]
    fn a_far_match_stays_whole_when_the_line_fits(cx: &mut TestAppContext) {
        let start = LINE.find("price").expect("the word is in the line");
        assert_eq!(cut(LINE, start, start + "price".len(), 600., cx), 0);
    }

    #[gpui::test]
    fn a_far_match_in_a_narrow_row_keeps_enough_room_for_the_match(cx: &mut TestAppContext) {
        let start = LINE.find("price").expect("the word is in the line");
        let end = start + "price".len();
        let cut = cut(LINE, start, end, 240., cx);
        assert!(cut > 0);
        assert!(cut <= start);
        assert!(end - cut <= 38);
        assert!(LINE[cut..end].ends_with("price"));
    }

    #[gpui::test]
    fn a_match_near_the_beginning_keeps_the_line_whole(cx: &mut TestAppContext) {
        let line = "const total = price * item.quantity;";
        let start = line.find("price").expect("the word is in the line");
        assert_eq!(cut(line, start, start + "price".len(), 240., cx), 0);
    }
}
