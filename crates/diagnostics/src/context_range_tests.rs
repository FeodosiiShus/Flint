use super::*;
use gpui::{AppContext as _, TestAppContext};

fn snapshot(text: &str, cx: &mut TestAppContext) -> BufferSnapshot {
    let buffer = cx.update(|cx| cx.new(|cx| Buffer::local(text, cx)));
    buffer.read_with(cx, |buffer, _| buffer.snapshot())
}

#[gpui::test]
fn a_line_is_outside_a_block_when_blank_or_indented_less(cx: &mut TestAppContext) {
    let text = "    code\n  short\n\tindented\n\n   \n \tcode\n";
    let snapshot = snapshot(text, cx);
    let cases = [
        (0, 4, 4, false),
        (0, 4, 5, true),
        (2, 4, 4, false),
        (2, 2, 3, true),
        (3, 4, 100, true),
        (4, 4, 100, true),
        (5, 4, 5, false),
        (5, 4, 6, true),
    ];

    for (row, tab_size, indent_level, expected) in cases {
        assert_eq!(
            is_line_blank_or_indented_less(indent_level, row, tab_size, &snapshot),
            expected,
            "row {row}, tab size {tab_size}, level {indent_level}"
        );
    }
}

#[gpui::test]
async fn the_context_around_a_diagnostic_is_centered_and_stays_in_the_file(
    cx: &mut TestAppContext,
) {
    let ten_lines = "l0\nl1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9";
    let cases = [
        (ten_lines, (5, 1), (5, 1), 0, (5, 0), (5, 2)),
        (ten_lines, (5, 0), (5, 1), 2, (3, 0), (7, 2)),
        (ten_lines, (4, 0), (5, 2), 1, (3, 0), (5, 2)),
        (ten_lines, (4, 0), (6, 1), 1, (4, 0), (6, 2)),
        (ten_lines, (0, 0), (0, 0), 10, (0, 0), (9, 2)),
        (ten_lines, (9, 0), (9, 0), 2, (7, 0), (9, 2)),
        ("", (0, 0), (0, 0), 3, (0, 0), (0, 0)),
    ];

    for (text, start, end, context, expected_start, expected_end) in cases {
        let snapshot = snapshot(text, cx);
        let range = Point::new(start.0, start.1)..Point::new(end.0, end.1);
        let anchors =
            context_range_for_entry(range.clone(), context, snapshot.clone(), &mut cx.to_async())
                .await;

        assert_eq!(
            anchors.to_point(&snapshot),
            Point::new(expected_start.0, expected_start.1)
                ..Point::new(expected_end.0, expected_end.1),
            "{range:?} with {context} lines of context"
        );
    }
}

#[gpui::test]
fn the_toggle_for_warnings_beats_the_setting(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = settings::SettingsStore::test(cx);
        cx.set_global(settings);
        let from_setting = ProjectSettings::get_global(cx).diagnostics.include_warnings;
        assert_eq!(IncludeWarnings::current(cx), from_setting);

        cx.set_global(IncludeWarnings(!from_setting));
        assert_eq!(IncludeWarnings::current(cx), !from_setting);
    });
}
