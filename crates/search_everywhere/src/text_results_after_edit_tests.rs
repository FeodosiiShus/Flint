use std::{ops::Range, time::Duration};

use editor::Editor;
use gpui::{
    App, AppContext as _, Bounds, Entity, Focusable as _, FontWeight, HighlightStyle, Modifiers,
    Pixels, Role, SharedString, TestAppContext, TextStyle, UpdateGlobal as _, VisualTestContext,
    px, relative,
};
use language::Point;
use picker::Picker;
use project::{Project, ProjectPath};
use serde_json::json;
use settings::{Settings as _, SettingsStore, ThemeColorsContent, ThemeStyleContent};
use theme::ActiveTheme as _;
use theme_settings::ThemeSettings;
use util::{path, rel_path::rel_path_buf};
use workspace::Workspace;
use zed_actions::search_panel::ToggleFocus;

use crate::{
    SearchPanel,
    delegate::SearchEverywhereDelegate,
    search_everywhere_tests::{build_workspace, entries, init_test, settle, type_query},
};

const TEXT_ROW_TEXT_INSET: Pixels = px(16.);

struct PaintedRowHighlight {
    snippet: String,
    text_left: f64,
    quad_left: f64,
    quad_right: f64,
    scale: f64,
}

struct PaintedHighlight {
    left: f64,
    right: f64,
    scale: f64,
}

fn color_search_matches(cx: &mut TestAppContext) {
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.theme.experimental_theme_overrides = Some(ThemeStyleContent {
                    colors: ThemeColorsContent {
                        search_match_background: Some("#00ff00ff".into()),
                        ..Default::default()
                    },
                    ..Default::default()
                });
            });
        });
    });
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn draw_without_refresh(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

fn add_search_panel(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Entity<SearchPanel> {
    workspace.update_in(cx, |workspace, window, cx| {
        let panel = cx.new(|cx| SearchPanel::new(workspace, window, cx));
        workspace.add_panel(panel.clone(), window, cx);
        panel
    })
}

fn panel_picker(
    panel: &Entity<SearchPanel>,
    cx: &mut VisualTestContext,
) -> Entity<Picker<SearchEverywhereDelegate>> {
    panel.read_with(cx, |panel, cx| panel.search.read(cx).picker.clone())
}

fn open_text_search(
    panel: &Entity<SearchPanel>,
    query: &str,
    cx: &mut VisualTestContext,
) -> Entity<Picker<SearchEverywhereDelegate>> {
    cx.dispatch_action(ToggleFocus);
    cx.run_until_parked();
    draw(cx);
    let text_tab = cx
        .debug_bounds("search_everywhere_tab-5")
        .expect("the search panel shows the Text tab");
    cx.simulate_click(text_tab.center(), Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    let field = cx
        .debug_bounds("search_everywhere_field")
        .expect("the search panel shows its query field");
    cx.simulate_click(field.center(), Modifiers::none());
    cx.run_until_parked();
    let picker = panel_picker(panel, cx);
    type_query(cx, query);
    picker
}

fn settle_after_edit(cx: &mut VisualTestContext) {
    settle(cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    draw_without_refresh(cx);
    draw_without_refresh(cx);
}

fn buffer_text_style(cx: &App) -> TextStyle {
    let settings = ThemeSettings::get_global(cx);
    TextStyle {
        color: cx.theme().colors().text,
        font_family: settings.buffer_font.family.clone(),
        font_features: settings.buffer_font.features.clone(),
        font_fallbacks: settings.buffer_font.fallbacks.clone(),
        font_size: settings.buffer_font_size(cx).into(),
        font_weight: settings.buffer_font.weight,
        line_height: relative(1.),
        ..Default::default()
    }
}

fn shaped_match_x(
    cx: &mut VisualTestContext,
    snippet: &str,
    match_range: Range<usize>,
) -> (Pixels, Pixels) {
    cx.update(|window, cx| {
        let style = buffer_text_style(cx);
        let font_size = ThemeSettings::get_global(cx).buffer_font_size(cx);
        let match_style = style.clone().highlight(HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        });
        let mut runs = Vec::new();
        if match_range.start > 0 {
            runs.push(style.to_run(match_range.start));
        }
        runs.push(match_style.to_run(match_range.len()));
        if match_range.end < snippet.len() {
            runs.push(style.to_run(snippet.len() - match_range.end));
        }
        let lines = window
            .text_system()
            .shape_text(
                SharedString::from(snippet.to_string()),
                font_size,
                &runs,
                None,
                None,
            )
            .expect("the row line shapes");
        let line = lines.first().expect("the row line is one line");
        (
            line.unwrapped_layout.x_for_index(match_range.start),
            line.unwrapped_layout.x_for_index(match_range.end),
        )
    })
}

fn row_bounds(cx: &mut VisualTestContext, row_index: usize) -> Bounds<Pixels> {
    let selectors = cx.debug_bounds_with_prefix("search_everywhere_row-");
    let selector = format!("search_everywhere_row-{row_index}");
    selectors
        .into_iter()
        .find_map(|(name, bounds)| (name == selector).then_some(bounds))
        .expect("the text result row is on screen")
}

fn has_location(cx: &mut VisualTestContext, location: &str) -> bool {
    let selector = format!("text-location:{location}");
    cx.debug_bounds_with_prefix("text-location:")
        .into_iter()
        .any(|(name, _)| name == selector)
}

fn painted_highlight(cx: &mut VisualTestContext, row_index: usize) -> PaintedHighlight {
    let row = row_bounds(cx, row_index);
    let (quads, scale) = cx.update(|window, _| (window.painted_quads(), window.scale_factor()));
    let scale = f64::from(scale);
    let row_left = f64::from(row.left().as_f32()) * scale;
    let row_right = f64::from(row.right().as_f32()) * scale;
    let row_top = f64::from(row.top().as_f32()) * scale;
    let row_bottom = f64::from(row.bottom().as_f32()) * scale;
    let highlight_color = cx.update(|_, cx| cx.theme().colors().search_match_background);
    let highlight_quads = quads
        .iter()
        .filter_map(|quad| {
            if quad.background.as_solid() != Some(highlight_color) {
                return None;
            }
            let left = f64::from(quad.bounds.left().as_f32());
            let right = f64::from(quad.bounds.right().as_f32());
            let top = f64::from(quad.bounds.top().as_f32());
            let bottom = f64::from(quad.bounds.bottom().as_f32());
            let inside_row =
                right >= row_left && left <= row_right && bottom >= row_top && top <= row_bottom;
            inside_row.then_some((left, right))
        })
        .collect::<Vec<_>>();
    let [highlight] = highlight_quads.as_slice() else {
        panic!("the row paints one highlight: {highlight_quads:?}");
    };
    PaintedHighlight {
        left: highlight.0,
        right: highlight.1,
        scale,
    }
}

fn painted_row_highlight(
    cx: &mut VisualTestContext,
    row_index: usize,
    location: &str,
) -> PaintedRowHighlight {
    let nodes = cx.update(|window, cx| window.read_accessibility_tree(cx));
    let row = row_bounds(cx, row_index);
    let painted = painted_highlight(cx, row_index);
    let scale = painted.scale;
    let row_left = f64::from(row.left().as_f32()) * scale;
    let row_right = f64::from(row.right().as_f32()) * scale;
    let row_top = f64::from(row.top().as_f32()) * scale;
    let row_bottom = f64::from(row.bottom().as_f32()) * scale;
    let margin = 2.0 * scale;
    let label = nodes
        .iter()
        .find_map(|node| {
            if node.role() != Role::ListBoxOption {
                return None;
            }
            let rect = node.bounds()?;
            let inside_row = rect.x0 >= row_left - margin
                && rect.x1 <= row_right + margin
                && rect.y0 >= row_top - margin
                && rect.y1 <= row_bottom + margin;
            if !inside_row {
                return None;
            }
            let text = node.label().or_else(|| node.value())?;
            text.to_ascii_lowercase()
                .contains("price")
                .then(|| text.to_string())
        })
        .expect("the row shows the matched line");
    let suffix = format!(" {location}");
    let snippet = label
        .strip_suffix(suffix.as_str())
        .map(str::to_string)
        .unwrap_or(label);
    let text_left = f64::from((row.left() + TEXT_ROW_TEXT_INSET).as_f32()) * scale;
    PaintedRowHighlight {
        snippet,
        text_left,
        quad_left: painted.left,
        quad_right: painted.right,
        scale,
    }
}

fn assert_close(actual: f64, expected: f64, scale: f64, message: &str) {
    let tolerance = 2.0 * scale;
    assert!(
        (actual - expected).abs() <= tolerance,
        "{message}: painted {actual}, expected {expected}"
    );
}

fn assert_price_is_highlighted(
    cx: &mut VisualTestContext,
    row_index: usize,
    location: &str,
) -> PaintedRowHighlight {
    let painted = painted_row_highlight(cx, row_index, location);
    let price_start = painted
        .snippet
        .to_ascii_lowercase()
        .find("price")
        .expect("the row line contains the matched word");
    let price_end = price_start + "price".len();
    let (x_start, x_end) = shaped_match_x(cx, &painted.snippet, price_start..price_end);
    let expected_left = painted.text_left + f64::from(x_start.as_f32()) * painted.scale;
    let expected_right = painted.text_left + f64::from(x_end.as_f32()) * painted.scale;
    assert_close(
        painted.quad_left,
        expected_left,
        painted.scale,
        "the highlight starts on the match",
    );
    assert_close(
        painted.quad_right,
        expected_right,
        painted.scale,
        "the highlight ends on the match",
    );
    painted
}

fn focus_editor(editor: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.focus(&editor.focus_handle(cx), cx));
    cx.update(|window, cx| {
        assert!(
            editor.focus_handle(cx).is_focused(window),
            "the editor has focus"
        )
    });
    cx.dispatch_action(editor::actions::MoveToBeginning);
    cx.run_until_parked();
    draw(cx);
}

#[gpui::test]
async fn text_rows_follow_a_new_line_and_open_the_match(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    color_search_matches(cx);
    let content =
        "header line\nsecond line\n    let grand = compute(formatPrice(2));\nfooter line\n";
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/dir"),
            json!({ "alpha.txt": content, "beta.txt": content }),
        )
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/dir").as_ref()], cx).await;
    let worktree_id = project.update(cx, |project, cx| {
        project
            .worktrees(cx)
            .next()
            .expect("the project has a worktree")
            .read(cx)
            .id()
    });
    let (workspace, cx) = build_workspace(project, cx);
    let panel = add_search_panel(&workspace, cx);
    let picker = open_text_search(&panel, "price", cx);
    let listed = entries(&picker, cx);
    assert_eq!(
        listed.len(),
        3,
        "the Text tab lists both matches and the text finder row"
    );
    assert!(listed[0].ends_with(":3"));
    assert!(listed[1].ends_with(":3"));
    assert_eq!(listed[2], "open in text finder");
    let previewed_file = listed[0]
        .rsplit_once(':')
        .expect("the match row names its line")
        .0
        .to_string();
    let edited_file = listed[1]
        .rsplit_once(':')
        .expect("the match row names its line")
        .0
        .to_string();
    assert_ne!(previewed_file, edited_file);
    let edited_row = 1;
    workspace
        .update_in(cx, |workspace, window, cx| {
            let file = ProjectPath {
                worktree_id,
                path: rel_path_buf(&edited_file).into(),
            };
            workspace.open_path(file, None, true, window, cx)
        })
        .await
        .expect("the edited file opens");
    cx.run_until_parked();
    let editor = workspace
        .read_with(cx, |workspace, cx| workspace.active_item_as::<Editor>(cx))
        .expect("the edited file opens in an editor");
    assert_eq!(
        editor.update(cx, |editor, cx| editor.title(cx).to_string()),
        edited_file
    );
    focus_editor(&editor, cx);
    let location = format!("{edited_file}:3");
    assert!(
        has_location(cx, &location),
        "the edited file's row shows its match before the edit"
    );
    let baseline = assert_price_is_highlighted(cx, edited_row, &location);
    cx.simulate_input("added");
    cx.dispatch_action(editor::actions::Newline);
    cx.run_until_parked();
    settle_after_edit(cx);
    assert!(
        editor
            .update(cx, |editor, cx| editor.text(cx))
            .starts_with("added\n"),
        "the editor has a new first line"
    );
    let new_location = format!("{edited_file}:4");
    assert!(
        has_location(cx, &new_location),
        "the row shows the match's new line number without focusing the panel"
    );
    assert!(
        !has_location(cx, &location),
        "the row no longer shows the old line number"
    );
    let after = painted_highlight(cx, edited_row);
    assert_close(
        after.left,
        baseline.quad_left,
        baseline.scale,
        "the highlight stays on the match after the new line",
    );
    assert_close(
        after.right,
        baseline.quad_right,
        baseline.scale,
        "the highlight keeps covering the match after the new line",
    );
    let row = row_bounds(cx, edited_row);
    cx.simulate_click(row.center(), Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    let active_editor = workspace
        .read_with(cx, |workspace, cx| workspace.active_item_as::<Editor>(cx))
        .expect("the match row opens its file");
    active_editor.update(cx, |editor, cx| {
        assert_eq!(editor.title(cx), edited_file.as_str())
    });
    let caret = active_editor.update(cx, |editor, cx| {
        let snapshot = editor.display_snapshot(cx);
        editor.selections.newest::<Point>(&snapshot).head()
    });
    assert_eq!(
        caret,
        Point::new(3, 30),
        "opening the row goes to the match's current line and column"
    );
}

#[gpui::test]
async fn text_rows_follow_text_inserted_before_the_match_and_open_the_match(
    cx: &mut TestAppContext,
) {
    let app_state = init_test(cx);
    color_search_matches(cx);
    let content = "let x = formatPrice(2);\nsecond line\n";
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/dir"),
            json!({ "alpha.txt": content, "beta.txt": content }),
        )
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/dir").as_ref()], cx).await;
    let worktree_id = project.update(cx, |project, cx| {
        project
            .worktrees(cx)
            .next()
            .expect("the project has a worktree")
            .read(cx)
            .id()
    });
    let (workspace, cx) = build_workspace(project, cx);
    let panel = add_search_panel(&workspace, cx);
    let picker = open_text_search(&panel, "price", cx);
    let listed = entries(&picker, cx);
    assert_eq!(
        listed.len(),
        3,
        "the Text tab lists both matches and the text finder row"
    );
    assert!(listed[0].ends_with(":1"));
    assert!(listed[1].ends_with(":1"));
    let previewed_file = listed[0]
        .rsplit_once(':')
        .expect("the match row names its line")
        .0
        .to_string();
    let edited_file = listed[1]
        .rsplit_once(':')
        .expect("the match row names its line")
        .0
        .to_string();
    assert_ne!(previewed_file, edited_file);
    let edited_row = 1;
    workspace
        .update_in(cx, |workspace, window, cx| {
            let file = ProjectPath {
                worktree_id,
                path: rel_path_buf(&edited_file).into(),
            };
            workspace.open_path(file, None, true, window, cx)
        })
        .await
        .expect("the edited file opens");
    cx.run_until_parked();
    let editor = workspace
        .read_with(cx, |workspace, cx| workspace.active_item_as::<Editor>(cx))
        .expect("the edited file opens in an editor");
    focus_editor(&editor, cx);
    let location = format!("{edited_file}:1");
    assert!(
        has_location(cx, &location),
        "the edited file's row shows its match before the edit"
    );
    let baseline = assert_price_is_highlighted(cx, edited_row, &location);
    cx.simulate_input("big ");
    cx.run_until_parked();
    settle_after_edit(cx);
    assert!(
        editor
            .update(cx, |editor, cx| editor.text(cx))
            .starts_with("big let x = formatPrice"),
        "the editor has the prefix before the match"
    );
    assert!(
        has_location(cx, &location),
        "the row keeps the match's line number"
    );
    let price = "price";
    let before_price = baseline
        .snippet
        .to_ascii_lowercase()
        .find(price)
        .expect("the row line contains the matched word");
    let after_snippet = format!("big {}", baseline.snippet);
    let after_price = after_snippet
        .to_ascii_lowercase()
        .find(price)
        .expect("the moved row line contains the matched word");
    let before_range = before_price..before_price + price.len();
    let after_range = after_price..after_price + price.len();
    let (before_x_start, before_x_end) = shaped_match_x(cx, &baseline.snippet, before_range);
    let (after_x_start, after_x_end) = shaped_match_x(cx, &after_snippet, after_range);
    let delta_left = f64::from(after_x_start.as_f32() - before_x_start.as_f32()) * baseline.scale;
    let delta_right = f64::from(after_x_end.as_f32() - before_x_end.as_f32()) * baseline.scale;
    let after = painted_highlight(cx, edited_row);
    assert_close(
        after.left,
        baseline.quad_left + delta_left,
        baseline.scale,
        "the highlight moves right with the inserted prefix",
    );
    assert_close(
        after.right,
        baseline.quad_right + delta_right,
        baseline.scale,
        "the highlight keeps covering the match after the inserted prefix",
    );
    let row = row_bounds(cx, edited_row);
    cx.simulate_click(row.center(), Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    let active_editor = workspace
        .read_with(cx, |workspace, cx| workspace.active_item_as::<Editor>(cx))
        .expect("the match row opens its file");
    let caret = active_editor.update(cx, |editor, cx| {
        let snapshot = editor.display_snapshot(cx);
        editor.selections.newest::<Point>(&snapshot).head()
    });
    assert_eq!(
        caret,
        Point::new(0, 18),
        "opening the row goes to the match's current column"
    );
}
