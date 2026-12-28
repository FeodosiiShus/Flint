use super::*;
use crate::WindowTitleContext;
use gpui::{ResizeEdge, Tiling, point, px, size};

#[gpui::test]
async fn notifications_stay_inside_the_window_and_clear_all_dismisses_them(
    cx: &mut gpui::TestAppContext,
) {
    crate::tests::init_test(cx);
    let fs = fs::FakeFs::new(cx.executor());
    let project = project::Project::test(fs, ["root".as_ref()], cx).await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| crate::Workspace::test_new(project, window, cx));
    workspace.update(cx, |workspace, cx| {
        for index in 0..40 {
            workspace.show_notification(
                NotificationId::named(format!("overflow-{index}").into()),
                cx,
                |cx| {
                    cx.new(|cx| {
                        crate::MessageNotification::new(
                            "A notification that takes room in the stack",
                            cx,
                        )
                    })
                },
            );
        }
    });
    cx.run_until_parked();
    cx.run_until_parked();
    let stack = cx
        .debug_bounds("notification_stack")
        .expect("the stack is drawn");
    let viewport = cx.update(|window, _| window.viewport_size());
    assert!(
        stack.top() >= gpui::px(0.),
        "the stack runs out at the top: {stack:?}"
    );
    assert!(
        stack.bottom() <= viewport.height,
        "the stack runs past the window: {stack:?}"
    );
    let clear_all = cx
        .debug_bounds("clear-all-notifications")
        .expect("Clear All is shown");
    cx.simulate_click(clear_all.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert!(workspace.notification_ids().is_empty());
    });
}

fn describe_parts(template: &str) -> Vec<String> {
    parse_window_title_format(template)
        .into_iter()
        .map(|part| match part {
            WindowTitleTemplatePart::Literal(text) => format!("L:{text}"),
            WindowTitleTemplatePart::Variable(name) => format!("V:{name}"),
            WindowTitleTemplatePart::Separator => "S".to_string(),
        })
        .collect()
}

macro_rules! parse_case {
    ($name:ident, $template:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let expected: Vec<String> = $expected
                .iter()
                .map(|item: &&str| item.to_string())
                .collect();
            assert_eq!(describe_parts($template), expected);
        }
    };
}

parse_case!(parse_empty, "", &[]);
parse_case!(parse_literal_only, "abc", &["L:abc"]);
parse_case!(parse_dollar_only, "$", &["L:$"]);
parse_case!(parse_literal_braces, "a}b", &["L:a}b"]);
parse_case!(parse_project_variable, "${projectName}", &["V:projectName"]);
parse_case!(parse_adjacent_variables, "${a}${b}", &["V:a", "V:b"]);
parse_case!(parse_literal_before_variable, "pre${a}", &["L:pre", "V:a"]);
parse_case!(
    parse_literal_after_variable,
    "${a}suffix",
    &["V:a", "L:suffix"]
);
parse_case!(
    parse_literal_between_variables,
    "${a}x${b}",
    &["V:a", "L:x", "V:b"]
);
parse_case!(
    parse_literal_before_and_after,
    "before${a}after",
    &["L:before", "V:a", "L:after"]
);
parse_case!(parse_separator, "${separator}", &["S"]);
parse_case!(
    parse_variables_around_separator,
    "${a}${separator}${b}",
    &["V:a", "S", "V:b"]
);
parse_case!(
    parse_separator_with_literal,
    "foo${separator}bar",
    &["L:foo", "S", "L:bar"]
);
parse_case!(parse_unclosed_variable, "${a", &["L:${a"]);
parse_case!(parse_only_unclosed_start, "${", &["L:${"]);
parse_case!(
    parse_trailing_unclosed_after_literal,
    "abc${",
    &["L:abc", "L:${"]
);
parse_case!(
    parse_trailing_unclosed_after_variable,
    "${a}${",
    &["V:a", "L:${"]
);
parse_case!(
    parse_trailing_unclosed_after_literal_and_variable,
    "${a}b${",
    &["V:a", "L:b", "L:${"]
);
parse_case!(parse_unclosed_separator, "${separator", &["L:${separator"]);
parse_case!(parse_empty_variable_name, "${}", &["V:"]);
parse_case!(parse_whitespace_variable_name, "${a b}", &["V:a b"]);
parse_case!(parse_nested_start_in_variable, "${a${b}", &["V:a${b"]);
parse_case!(
    parse_extra_closing_brace,
    "${a}}${b}",
    &["V:a", "L:}", "V:b"]
);
parse_case!(
    parse_double_dollar_prefix,
    "${a}$${b}",
    &["V:a", "L:$", "V:b"]
);
parse_case!(
    parse_dollar_without_brace_inside_literal,
    "price $5",
    &["L:price $5"]
);
parse_case!(
    parse_no_variables_many_braces,
    "a{b}c${}",
    &["L:a{b}c", "V:"]
);
parse_case!(
    parse_three_variables,
    "${a}${b}${c}",
    &["V:a", "V:b", "V:c"]
);

fn full_context() -> WindowTitleContext {
    WindowTitleContext {
        project_name: "project".to_string(),
        file_name: Some("main.rs".to_string()),
        file_path: Some("/tmp/project/src/main.rs".to_string()),
        relative_path: Some("src/main.rs".to_string()),
        file_stem: Some("main".to_string()),
        app_name: "Flint",
        branch: Some("feature/x".to_string()),
    }
}

macro_rules! render_case {
    ($name:ident, $template:expr, $separator:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let context = full_context();
            assert_eq!(
                render_window_title_format($template, $separator, &context),
                $expected
            );
        }
    };
}

render_case!(render_empty_template, "", " — ", "");
render_case!(render_literal_only, "Flint", " — ", "Flint");
render_case!(render_project_name, "${projectName}", " — ", "project");
render_case!(render_file_name, "${fileName}", " — ", "main.rs");
render_case!(
    render_file_path,
    "${filePath}",
    " — ",
    "/tmp/project/src/main.rs"
);
render_case!(
    render_relative_path,
    "${relativePath}",
    " — ",
    "src/main.rs"
);
render_case!(render_file_stem, "${fileStem}", " — ", "main");
render_case!(render_app_name, "${appName}", " — ", "Flint");
render_case!(render_branch, "${branch}", " — ", "feature/x");
render_case!(
    render_project_and_file,
    "${projectName}${separator}${fileName}",
    " — ",
    "project — main.rs"
);
render_case!(
    render_file_and_branch,
    "${fileName}${separator}${branch}",
    " — ",
    "main.rs — feature/x"
);
render_case!(
    render_all_variables,
    "${projectName}${separator}${fileName}${separator}${filePath}${separator}${relativePath}${separator}${fileStem}${separator}${appName}${separator}${branch}",
    " — ",
    "project — main.rs — /tmp/project/src/main.rs — src/main.rs — main — Flint — feature/x"
);
render_case!(render_unknown_only, "${unknown}", " — ", "");
render_case!(
    render_unknown_between,
    "${projectName}${separator}${unknown}${separator}${fileName}",
    " — ",
    "project — main.rs"
);
render_case!(render_empty_variable_name, "${}", " — ", "");
render_case!(render_separator_only, "${separator}", " — ", "");
render_case!(
    render_separator_before_project,
    "${separator}${projectName}",
    " — ",
    "project"
);
render_case!(
    render_separator_after_project,
    "${projectName}${separator}",
    " — ",
    "project"
);
render_case!(
    render_repeated_separators,
    "${projectName}${separator}${separator}${branch}",
    " — ",
    "project — feature/x"
);
render_case!(
    render_literal_around_app,
    "app:${appName}!",
    " — ",
    "app:Flint!"
);
render_case!(
    render_literal_around_separator,
    "a${separator}b",
    " — ",
    "a — b"
);
render_case!(
    render_custom_short_separator,
    "${projectName}${separator}${branch}",
    " - ",
    "project - feature/x"
);
render_case!(
    render_custom_slash_separator,
    "${projectName}${separator}${branch}",
    " / ",
    "project / feature/x"
);
render_case!(
    render_empty_separator,
    "${projectName}${separator}${branch}",
    "",
    "projectfeature/x"
);
render_case!(
    render_newline_separator,
    "${projectName}${separator}${branch}",
    "\n",
    "project\nfeature/x"
);
render_case!(
    render_unmatched_start_literal,
    "literal ${",
    " — ",
    "literal ${"
);
render_case!(
    render_duplicate_variable_same_segment,
    "${projectName}${projectName}",
    " — ",
    "projectproject"
);
render_case!(
    render_literal_prefixed_variable,
    "a${projectName}",
    " — ",
    "aproject"
);
render_case!(
    render_branch_and_stem,
    "${branch}${separator}${fileStem}",
    " — ",
    "feature/x — main"
);
render_case!(
    render_unknown_then_project,
    "${typo}${separator}${projectName}",
    " — ",
    "project"
);
render_case!(
    render_multiple_separators_then_app,
    "${separator}${separator}${appName}",
    " — ",
    "Flint"
);
render_case!(
    render_literal_three_segments,
    "x${separator}y${separator}z",
    " — ",
    "x — y — z"
);
render_case!(
    render_project_with_spaces,
    "${projectName}${separator}${fileName}",
    " - ",
    "project - main.rs"
);
render_case!(
    render_trailing_literal_separator,
    "${projectName}${separator}x",
    " — ",
    "project — x"
);

#[test]
fn render_missing_optional_values_collapses_their_segments() {
    let context = WindowTitleContext {
        project_name: "proj".to_string(),
        app_name: "Flint",
        ..Default::default()
    };
    assert_eq!(
        render_window_title_format(
            "${projectName}${separator}${filePath}${separator}${fileName}",
            " — ",
            &context,
        ),
        "proj"
    );
    assert_eq!(
        render_window_title_format(
            "${filePath}${separator}${relativePath}${separator}${fileStem}${separator}${branch}",
            " — ",
            &context,
        ),
        ""
    );
}

#[test]
fn render_preserves_empty_strings_as_missing_segments() {
    let context = WindowTitleContext {
        project_name: String::new(),
        file_name: Some(String::new()),
        branch: Some(String::new()),
        app_name: "",
        ..Default::default()
    };
    assert_eq!(
        render_window_title_format(
            "${projectName}${separator}${fileName}${separator}${branch}${separator}${appName}",
            " — ",
            &context,
        ),
        ""
    );
}

#[test]
fn render_keeps_whitespace_values_as_non_empty_segments() {
    let context = WindowTitleContext {
        project_name: "project".to_string(),
        branch: Some(" ".to_string()),
        app_name: "Flint",
        ..Default::default()
    };
    assert_eq!(
        render_window_title_format("${projectName}${separator}${branch}", " — ", &context),
        "project —  "
    );
}

#[test]
fn render_does_not_reparse_variable_values() {
    let context = WindowTitleContext {
        project_name: "project".to_string(),
        branch: Some("${fileName}${separator}literal".to_string()),
        app_name: "Flint",
        ..Default::default()
    };
    assert_eq!(
        render_window_title_format("${branch}${separator}${appName}", " — ", &context),
        "${fileName}${separator}literal — Flint"
    );
}

#[test]
fn render_separator_literal_in_value_is_not_treated_as_template_syntax() {
    let context = WindowTitleContext {
        project_name: "a — b".to_string(),
        app_name: "Flint",
        ..Default::default()
    };
    assert_eq!(
        render_window_title_format("${projectName}", " — ", &context),
        "a — b"
    );
}

#[test]
fn render_literal_spaces_are_preserved_around_separator() {
    let context = full_context();
    assert_eq!(
        render_window_title_format("a ${separator} b", "-", &context),
        "a - b"
    );
}

macro_rules! needs_case {
    ($name:ident, $template:expr, $fp:expr, $rp:expr, $fs:expr, $an:expr, $br:expr) => {
        #[test]
        fn $name() {
            let needs = WindowTitleNeeds::from_template($template);
            assert_eq!(needs.file_path, $fp);
            assert_eq!(needs.relative_path, $rp);
            assert_eq!(needs.file_stem, $fs);
            assert_eq!(needs.app_name, $an);
            assert_eq!(needs.branch, $br);
        }
    };
}

needs_case!(needs_empty_template, "", false, false, false, false, false);
needs_case!(
    needs_project_only,
    "${projectName}",
    false,
    false,
    false,
    false,
    false
);
needs_case!(
    needs_file_path,
    "${filePath}",
    true,
    false,
    false,
    false,
    false
);
needs_case!(
    needs_relative_path,
    "${relativePath}",
    false,
    true,
    false,
    false,
    false
);
needs_case!(
    needs_file_stem,
    "${fileStem}",
    false,
    false,
    true,
    false,
    false
);
needs_case!(
    needs_app_name,
    "${appName}",
    false,
    false,
    false,
    true,
    false
);
needs_case!(needs_branch, "${branch}", false, false, false, false, true);
needs_case!(
    needs_all_five,
    "${filePath}${relativePath}${fileStem}${appName}${branch}",
    true,
    true,
    true,
    true,
    true
);
needs_case!(
    needs_plain_words_do_not_trigger,
    "filePath relativePath fileStem appName branch",
    false,
    false,
    false,
    false,
    false
);
needs_case!(
    needs_prefix_substring_does_not_trigger,
    "${xfilePath}${relativePathx}",
    false,
    false,
    false,
    false,
    false
);
needs_case!(
    needs_adjacent_tokens_trigger_each,
    "${filePath}${fileStem}${branch}",
    true,
    false,
    true,
    false,
    true
);
needs_case!(
    needs_duplicate_tokens_still_true,
    "${appName}${appName}${relativePath}${relativePath}",
    false,
    true,
    false,
    true,
    false
);

macro_rules! position_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let expected: Option<(usize, usize)> = $expected;
            let expected = expected.map(|(x, y)| point(px(x as f32), px(y as f32)));
            assert_eq!(parse_pixel_position_env_var($input), expected);
        }
    };
}

position_case!(position_zero_zero, "0,0", Some((0, 0)));
position_case!(position_one_two, "1,2", Some((1, 2)));
position_case!(position_ten_twenty, "10,20", Some((10, 20)));
position_case!(position_window_coords, "400,300", Some((400, 300)));
position_case!(position_leading_zeros, "007,009", Some((7, 9)));
position_case!(position_extra_segment_ignored, "10,20,30", Some((10, 20)));
position_case!(position_trailing_comma_invalid, "10,", None);
position_case!(position_leading_comma_invalid, ",10", None);
position_case!(position_single_number_invalid, "10", None);
position_case!(position_empty_invalid, "", None);
position_case!(position_negative_invalid, "-1,2", None);
position_case!(position_float_invalid, "1.5,2", None);
position_case!(position_leading_space_invalid, " 1,2", None);
position_case!(position_space_after_comma_invalid, "1, 2", None);
position_case!(position_semicolon_invalid, "1;2", None);

macro_rules! size_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let expected: Option<(usize, usize)> = $expected;
            let expected = expected.map(|(w, h)| size(px(w as f32), px(h as f32)));
            assert_eq!(parse_pixel_size_env_var($input), expected);
        }
    };
}

size_case!(size_zero_zero, "0,0", Some((0, 0)));
size_case!(size_one_two, "1,2", Some((1, 2)));
size_case!(size_window_800_600, "800,600", Some((800, 600)));
size_case!(size_leading_zeros, "0080,0060", Some((80, 60)));
size_case!(size_extra_segment_ignored, "800,600,12", Some((800, 600)));
size_case!(size_trailing_comma_invalid, "800,", None);
size_case!(size_leading_comma_invalid, ",600", None);
size_case!(size_single_number_invalid, "800", None);
size_case!(size_empty_invalid, "", None);
size_case!(size_negative_invalid, "-800,600", None);
size_case!(size_float_invalid, "800.5,600", None);
size_case!(size_spaces_invalid, "800, 600", None);

fn tiling(top: bool, bottom: bool, left: bool, right: bool) -> Tiling {
    Tiling {
        top,
        bottom,
        left,
        right,
    }
}

macro_rules! resize_case {
    ($name:ident, $x:expr, $y:expr, $shadow:expr, $w:expr, $h:expr, $tiling:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let tiling: Tiling = $tiling;
            let expected: Option<ResizeEdge> = $expected;
            assert_eq!(
                resize_edge(
                    point(px($x), px($y)),
                    px($shadow),
                    size(px($w), px($h)),
                    tiling
                ),
                expected
            );
        }
    };
}

resize_case!(
    resize_center_is_none,
    200.,
    150.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_inside_top_left_corner_boundary_is_none,
    15.,
    15.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_inside_top_right_boundary_is_none,
    384.,
    149.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_inside_bottom_band_is_none,
    200.,
    284.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_top_left_corner_origin,
    0.,
    0.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::TopLeft)
);
resize_case!(
    resize_top_left_corner_inner,
    14.,
    14.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::TopLeft)
);
resize_case!(
    resize_top_left_corner_on_top_edge,
    14.,
    0.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::TopLeft)
);
resize_case!(
    resize_top_left_corner_on_left_edge,
    0.,
    14.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::TopLeft)
);
resize_case!(
    resize_top_left_corner_just_past_x,
    15.,
    14.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_top_left_corner_just_past_y,
    14.,
    15.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_corner_precedes_side,
    9.,
    14.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::TopLeft)
);
resize_case!(
    resize_corner_precedes_top_side,
    14.,
    9.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::TopLeft)
);
resize_case!(
    resize_top_right_corner_origin,
    399.,
    0.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::TopRight)
);
resize_case!(
    resize_top_right_corner_inner,
    386.,
    14.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::TopRight)
);
resize_case!(
    resize_top_right_corner_boundary,
    385.,
    14.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::TopRight)
);
resize_case!(
    resize_top_right_corner_past_boundary_is_top,
    384.,
    9.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::Top)
);
resize_case!(
    resize_bottom_left_corner_origin,
    0.,
    299.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::BottomLeft)
);
resize_case!(
    resize_bottom_left_corner_inner,
    14.,
    286.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::BottomLeft)
);
resize_case!(
    resize_bottom_left_corner_boundary,
    14.,
    285.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::BottomLeft)
);
resize_case!(
    resize_bottom_left_corner_just_above,
    14.,
    284.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_bottom_right_corner_origin,
    399.,
    299.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::BottomRight)
);
resize_case!(
    resize_bottom_right_corner_inner,
    386.,
    286.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::BottomRight)
);
resize_case!(
    resize_bottom_right_corner_boundary,
    385.,
    285.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::BottomRight)
);
resize_case!(
    resize_bottom_right_corner_past_top_is_bottom,
    384.,
    291.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::Bottom)
);
resize_case!(
    resize_top_side_origin,
    200.,
    0.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::Top)
);
resize_case!(
    resize_top_side_inner,
    200.,
    9.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::Top)
);
resize_case!(
    resize_top_side_boundary_is_none,
    200.,
    10.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_top_side_outside_band,
    200.,
    11.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_bottom_side_origin,
    200.,
    299.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::Bottom)
);
resize_case!(
    resize_bottom_side_inner,
    200.,
    291.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::Bottom)
);
resize_case!(
    resize_bottom_side_boundary_is_none,
    200.,
    290.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_bottom_side_outside_band,
    200.,
    289.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_left_side_origin,
    0.,
    150.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::Left)
);
resize_case!(
    resize_left_side_inner,
    9.,
    150.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::Left)
);
resize_case!(
    resize_left_side_boundary_is_none,
    10.,
    150.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_left_side_outside_band,
    11.,
    150.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_right_side_origin,
    399.,
    150.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::Right)
);
resize_case!(
    resize_right_side_inner,
    391.,
    150.,
    10.,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::Right)
);
resize_case!(
    resize_right_side_boundary_is_none,
    390.,
    150.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_right_side_outside_band,
    389.,
    150.,
    10.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_fractional_shadow_top,
    200.,
    5.,
    5.5,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::Top)
);
resize_case!(
    resize_fractional_shadow_past_top,
    200.,
    6.,
    5.5,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_fractional_shadow_corner_inner,
    8.,
    8.,
    5.5,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::TopLeft)
);
resize_case!(
    resize_fractional_shadow_inside_bounds,
    9.,
    9.,
    5.5,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_fractional_shadow_left_side,
    5.,
    9.,
    5.5,
    400.,
    300.,
    Tiling::default(),
    Some(ResizeEdge::Left)
);
resize_case!(
    resize_top_tiled_disables_top_side,
    200.,
    5.,
    10.,
    400.,
    300.,
    tiling(true, false, false, false),
    None
);
resize_case!(
    resize_top_tiled_keeps_bottom_side,
    200.,
    299.,
    10.,
    400.,
    300.,
    tiling(true, false, false, false),
    Some(ResizeEdge::Bottom)
);
resize_case!(
    resize_bottom_tiled_disables_bottom_side,
    200.,
    299.,
    10.,
    400.,
    300.,
    tiling(false, true, false, false),
    None
);
resize_case!(
    resize_bottom_tiled_keeps_top_side,
    200.,
    5.,
    10.,
    400.,
    300.,
    tiling(false, true, false, false),
    Some(ResizeEdge::Top)
);
resize_case!(
    resize_left_tiled_disables_left_side,
    5.,
    150.,
    10.,
    400.,
    300.,
    tiling(false, false, true, false),
    None
);
resize_case!(
    resize_left_tiled_keeps_right_side,
    399.,
    150.,
    10.,
    400.,
    300.,
    tiling(false, false, true, false),
    Some(ResizeEdge::Right)
);
resize_case!(
    resize_right_tiled_disables_right_side,
    399.,
    150.,
    10.,
    400.,
    300.,
    tiling(false, false, false, true),
    None
);
resize_case!(
    resize_right_tiled_keeps_left_side,
    5.,
    150.,
    10.,
    400.,
    300.,
    tiling(false, false, false, true),
    Some(ResizeEdge::Left)
);
resize_case!(
    resize_all_sides_tiled_corner_none,
    0.,
    0.,
    10.,
    400.,
    300.,
    Tiling::tiled(),
    None
);
resize_case!(
    resize_all_sides_tiled_top_none,
    200.,
    5.,
    10.,
    400.,
    300.,
    Tiling::tiled(),
    None
);
resize_case!(
    resize_all_sides_tiled_left_none,
    5.,
    150.,
    10.,
    400.,
    300.,
    Tiling::tiled(),
    None
);
resize_case!(
    resize_all_sides_tiled_right_none,
    399.,
    150.,
    10.,
    400.,
    300.,
    Tiling::tiled(),
    None
);
resize_case!(
    resize_all_sides_tiled_bottom_none,
    200.,
    299.,
    10.,
    400.,
    300.,
    Tiling::tiled(),
    None
);
resize_case!(
    resize_top_bottom_tiled_left_resize,
    5.,
    150.,
    10.,
    400.,
    300.,
    tiling(true, true, false, false),
    Some(ResizeEdge::Left)
);
resize_case!(
    resize_top_bottom_tiled_right_resize,
    399.,
    150.,
    10.,
    400.,
    300.,
    tiling(true, true, false, false),
    Some(ResizeEdge::Right)
);
resize_case!(
    resize_left_right_tiled_top_resize,
    200.,
    5.,
    10.,
    400.,
    300.,
    tiling(false, false, true, true),
    Some(ResizeEdge::Top)
);
resize_case!(
    resize_left_right_tiled_bottom_resize,
    200.,
    299.,
    10.,
    400.,
    300.,
    tiling(false, false, true, true),
    Some(ResizeEdge::Bottom)
);
resize_case!(
    resize_top_left_tiled_bottom_resize,
    200.,
    299.,
    10.,
    400.,
    300.,
    tiling(true, false, true, false),
    Some(ResizeEdge::Bottom)
);
resize_case!(
    resize_top_left_tiled_right_resize,
    399.,
    150.,
    10.,
    400.,
    300.,
    tiling(true, false, true, false),
    Some(ResizeEdge::Right)
);
resize_case!(
    resize_top_right_tiled_bottom_resize,
    200.,
    299.,
    10.,
    400.,
    300.,
    tiling(true, false, false, true),
    Some(ResizeEdge::Bottom)
);
resize_case!(
    resize_top_right_tiled_left_resize,
    5.,
    150.,
    10.,
    400.,
    300.,
    tiling(true, false, false, true),
    Some(ResizeEdge::Left)
);
resize_case!(
    resize_bottom_left_tiled_top_resize,
    200.,
    5.,
    10.,
    400.,
    300.,
    tiling(false, true, true, false),
    Some(ResizeEdge::Top)
);
resize_case!(
    resize_bottom_left_tiled_right_resize,
    399.,
    150.,
    10.,
    400.,
    300.,
    tiling(false, true, true, false),
    Some(ResizeEdge::Right)
);
resize_case!(
    resize_bottom_right_tiled_top_resize,
    200.,
    5.,
    10.,
    400.,
    300.,
    tiling(false, true, false, true),
    Some(ResizeEdge::Top)
);
resize_case!(
    resize_bottom_right_tiled_left_resize,
    5.,
    150.,
    10.,
    400.,
    300.,
    tiling(false, true, false, true),
    Some(ResizeEdge::Left)
);
resize_case!(
    resize_tiny_corner_top_left,
    0.,
    0.,
    10.,
    20.,
    20.,
    Tiling::default(),
    Some(ResizeEdge::TopLeft)
);
resize_case!(
    resize_tiny_corner_top_right,
    19.,
    0.,
    10.,
    20.,
    20.,
    Tiling::default(),
    Some(ResizeEdge::TopRight)
);
resize_case!(
    resize_tiny_corner_bottom_left,
    0.,
    19.,
    10.,
    20.,
    20.,
    Tiling::default(),
    Some(ResizeEdge::BottomLeft)
);
resize_case!(
    resize_tiny_corner_bottom_right,
    19.,
    19.,
    10.,
    20.,
    20.,
    Tiling::default(),
    Some(ResizeEdge::BottomRight)
);
resize_case!(
    resize_zero_shadow_center_none,
    200.,
    150.,
    0.,
    400.,
    300.,
    Tiling::default(),
    None
);
resize_case!(
    resize_zero_shadow_top_left_none,
    0.,
    0.,
    0.,
    400.,
    300.,
    Tiling::default(),
    None
);

#[test]
fn window_bounds_env_override_is_evaluated_without_panicking() {
    let _ = window_bounds_env_override();
}

#[test]
fn window_title_default_context_is_empty() {
    let context = WindowTitleContext::default();
    assert_eq!(context.value_for("projectName"), Some(""));
    assert_eq!(context.value_for("fileName"), None);
    assert_eq!(context.value_for("branch"), None);
    assert_eq!(context.value_for("unknown"), None);
}

#[test]
fn window_title_context_reads_all_known_variables() {
    let context = full_context();
    assert_eq!(context.value_for("projectName"), Some("project"));
    assert_eq!(context.value_for("fileName"), Some("main.rs"));
    assert_eq!(
        context.value_for("filePath"),
        Some("/tmp/project/src/main.rs")
    );
    assert_eq!(context.value_for("relativePath"), Some("src/main.rs"));
    assert_eq!(context.value_for("fileStem"), Some("main"));
    assert_eq!(context.value_for("appName"), Some("Flint"));
    assert_eq!(context.value_for("branch"), Some("feature/x"));
}
