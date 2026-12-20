use super::*;
use gpui::{AppContext as _, TestAppContext, UpdateGlobal as _};
use settings::SettingsStore;

fn init_settings(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
    });
}

fn snapshot(text: &str, cx: &mut TestAppContext) -> BufferSnapshot {
    let buffer = cx.update(|cx| cx.new(|cx| Buffer::local(text, cx)));
    buffer.read_with(cx, |buffer, _| buffer.snapshot())
}

macro_rules! indent_line_cases {
    ($($name:ident: $text:expr, $tab:expr, $level:expr, $row:expr, $expected:expr;)*) => {
        $(
            #[gpui::test]
            fn $name(cx: &mut TestAppContext) {
                let snapshot = snapshot($text, cx);
                assert_eq!(
                    is_line_blank_or_indented_less($level, $row, $tab, &snapshot),
                    $expected
                );
            }
        )*
    };
}

const INDENT_TEXT: &str = "    code\n  short\n\tindented\n\n   \ncode";

indent_line_cases! {
    indent_four_spaces_is_not_less_than_zero: INDENT_TEXT, 4, 0, 0, false;
    indent_four_spaces_is_not_less_than_four: INDENT_TEXT, 4, 4, 0, false;
    indent_four_spaces_is_less_than_five: INDENT_TEXT, 4, 5, 0, true;
    indent_two_spaces_is_not_less_than_two: INDENT_TEXT, 4, 2, 1, false;
    indent_two_spaces_is_less_than_three: INDENT_TEXT, 4, 3, 1, true;
    indent_tab_counts_four_spaces: INDENT_TEXT, 4, 4, 2, false;
    indent_tab_is_less_than_five: INDENT_TEXT, 4, 5, 2, true;
    indent_tab_counts_two_at_tab_size_two: INDENT_TEXT, 2, 2, 2, false;
    indent_tab_is_less_than_three_at_tab_size_two: INDENT_TEXT, 2, 3, 2, true;
    indent_empty_line_is_always_blank: INDENT_TEXT, 4, 100, 3, true;
    indent_spaces_only_line_is_blank: INDENT_TEXT, 4, 100, 4, true;
    indent_unindented_line_is_not_less_than_zero: INDENT_TEXT, 4, 0, 5, false;
    indent_unindented_line_is_less_than_one: INDENT_TEXT, 4, 1, 5, true;
    indent_empty_file_row_is_blank: "", 4, 8, 0, true;
}

const MIXED_INDENT_TEXT: &str = " \tcode\n\t  code\n   \tcode\n\t\tcode\n        code";

indent_line_cases! {
    mixed_indent_is_five_at_tab_size_four: MIXED_INDENT_TEXT, 4, 5, 0, false;
    mixed_indent_is_less_than_six: MIXED_INDENT_TEXT, 4, 6, 0, true;
    mixed_indent_is_three_at_tab_size_two: MIXED_INDENT_TEXT, 2, 3, 0, false;
    mixed_indent_is_less_than_four_at_tab_size_two: MIXED_INDENT_TEXT, 2, 4, 0, true;
    tab_spaces_is_six_at_tab_size_four: MIXED_INDENT_TEXT, 4, 6, 1, false;
    tab_spaces_is_less_than_seven: MIXED_INDENT_TEXT, 4, 7, 1, true;
    spaces_tab_is_seven_at_tab_size_four: MIXED_INDENT_TEXT, 4, 7, 2, false;
    spaces_tab_is_less_than_eight: MIXED_INDENT_TEXT, 4, 8, 2, true;
    two_tabs_is_eight_at_tab_size_four: MIXED_INDENT_TEXT, 4, 8, 3, false;
    two_tabs_is_less_than_nine: MIXED_INDENT_TEXT, 4, 9, 3, true;
    eight_spaces_is_not_less_than_eight: MIXED_INDENT_TEXT, 4, 8, 4, false;
    eight_spaces_is_less_than_nine: MIXED_INDENT_TEXT, 4, 9, 4, true;
}

const TEN_LINES: &str = "l0\nl1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9";

async fn context_points(
    text: &str,
    start: (u32, u32),
    end: (u32, u32),
    context: u32,
    cx: &mut TestAppContext,
) -> ((u32, u32), (u32, u32)) {
    let snapshot = snapshot(text, cx);
    let mut async_cx = cx.to_async();
    let anchors = context_range_for_entry(
        Point::new(start.0, start.1)..Point::new(end.0, end.1),
        context,
        snapshot.clone(),
        &mut async_cx,
    )
    .await;
    let points = anchors.to_point(&snapshot);
    (
        (points.start.row, points.start.column),
        (points.end.row, points.end.column),
    )
}

macro_rules! context_range_cases {
    ($($name:ident: $text:expr, $start:expr, $end:expr, $context:expr, $expected:expr;)*) => {
        $(
            #[gpui::test]
            async fn $name(cx: &mut TestAppContext) {
                assert_eq!(
                    context_points($text, $start, $end, $context, cx).await,
                    $expected
                );
            }
        )*
    };
}

context_range_cases! {
    context_range_single_row_zero_context: TEN_LINES, (5, 0), (5, 1), 0, ((5, 0), (5, 2));
    context_range_single_row_one_context: TEN_LINES, (5, 0), (5, 1), 1, ((4, 0), (6, 2));
    context_range_single_row_two_context: TEN_LINES, (5, 0), (5, 1), 2, ((3, 0), (7, 2));
    context_range_two_rows_zero_context: TEN_LINES, (4, 0), (5, 2), 0, ((4, 0), (5, 2));
    context_range_two_rows_one_context: TEN_LINES, (4, 0), (5, 2), 1, ((3, 0), (5, 2));
    context_range_two_rows_two_context: TEN_LINES, (4, 0), (5, 2), 2, ((2, 0), (6, 2));
    context_range_three_rows_zero_context: TEN_LINES, (4, 0), (6, 1), 0, ((4, 0), (6, 2));
    context_range_three_rows_one_context: TEN_LINES, (4, 0), (6, 1), 1, ((4, 0), (6, 2));
    context_range_three_rows_two_context: TEN_LINES, (4, 0), (6, 1), 2, ((3, 0), (7, 2));
    context_range_start_at_first_row_two_context: TEN_LINES, (0, 0), (0, 0), 2, ((0, 0), (2, 2));
    context_range_start_at_first_row_ten_context: TEN_LINES, (0, 0), (0, 0), 10, ((0, 0), (9, 2));
    context_range_end_at_last_row_two_context: TEN_LINES, (9, 0), (9, 0), 2, ((7, 0), (9, 2));
    context_range_end_at_last_row_zero_context: TEN_LINES, (9, 0), (9, 0), 0, ((9, 0), (9, 2));
    context_range_ignores_start_column: TEN_LINES, (5, 1), (5, 1), 0, ((5, 0), (5, 2));
    context_range_ignores_end_column: TEN_LINES, (5, 1), (5, 2), 0, ((5, 0), (5, 2));
    context_range_mid_row_one_context: TEN_LINES, (2, 0), (2, 0), 1, ((1, 0), (3, 2));
    context_range_mid_row_two_context: TEN_LINES, (2, 0), (2, 0), 2, ((0, 0), (4, 2));
    context_range_mid_row_three_context: TEN_LINES, (5, 0), (5, 0), 3, ((2, 0), (8, 2));
    context_range_row_one_two_context: TEN_LINES, (1, 0), (1, 0), 2, ((0, 0), (3, 2));
    context_range_single_line_text_zero_context: "hello", (0, 0), (0, 0), 0, ((0, 0), (0, 5));
    context_range_single_line_text_one_context: "hello", (0, 0), (0, 0), 1, ((0, 0), (0, 5));
    context_range_empty_text_zero_context: "", (0, 0), (0, 0), 0, ((0, 0), (0, 0));
    context_range_empty_text_three_context: "", (0, 0), (0, 0), 3, ((0, 0), (0, 0));
    context_range_longer_lines_end_column: "aaa\nbbbb\ncc", (2, 0), (2, 0), 1, ((1, 0), (2, 2));
    context_range_multiline_end_column_last_line: "aaa\nbbbb\ncc", (0, 0), (1, 0), 0, ((0, 0), (1, 4));
}

#[gpui::test]
fn include_warnings_falls_back_to_project_setting_false(cx: &mut TestAppContext) {
    init_settings(cx);
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings
                    .diagnostics
                    .get_or_insert_default()
                    .include_warnings = Some(false);
            });
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(!IncludeWarnings::current(cx));
        assert!(!ProjectSettings::get_global(cx).diagnostics.include_warnings);
    });
}

#[gpui::test]
fn include_warnings_falls_back_to_project_setting_true(cx: &mut TestAppContext) {
    init_settings(cx);
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings
                    .diagnostics
                    .get_or_insert_default()
                    .include_warnings = Some(true);
            });
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(IncludeWarnings::current(cx));
        assert!(ProjectSettings::get_global(cx).diagnostics.include_warnings);
    });
}

#[gpui::test]
fn include_warnings_global_override_true_beats_setting_false(cx: &mut TestAppContext) {
    init_settings(cx);
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings
                    .diagnostics
                    .get_or_insert_default()
                    .include_warnings = Some(false);
            });
        });
        cx.set_global(IncludeWarnings(true));
    });
    cx.run_until_parked();
    cx.update(|cx| assert!(IncludeWarnings::current(cx)));
}

#[gpui::test]
fn include_warnings_global_override_false_beats_setting_true(cx: &mut TestAppContext) {
    init_settings(cx);
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings
                    .diagnostics
                    .get_or_insert_default()
                    .include_warnings = Some(true);
            });
        });
        cx.set_global(IncludeWarnings(false));
    });
    cx.run_until_parked();
    cx.update(|cx| assert!(!IncludeWarnings::current(cx)));
}
