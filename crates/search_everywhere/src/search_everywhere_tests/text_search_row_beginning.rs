use gpui::{
    AppContext as _, Bounds, Entity, Pixels, TestAppContext, UpdateGlobal as _, VisualTestContext,
    px,
};
use project::Project;
use serde_json::json;
use settings::{SettingsStore, ThemeColorsContent, ThemeStyleContent};
use theme::ActiveTheme as _;
use util::path;
use workspace::{DeploySearch, Workspace};

use super::{build_workspace, draw, init_test, settle};

const LONG_LINE: &str =
    "return this.lines.reduce((sum, item) => sum + item.product.price * item.quantity, 0);";

const FITTING_LINE: &str = "const total = price * item.quantity;";

fn add_search_panel(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Entity<crate::SearchPanel> {
    workspace.update_in(cx, |workspace, window, cx| {
        let panel = cx.new(|cx| crate::SearchPanel::new(workspace, window, cx));
        workspace.add_panel(panel.clone(), window, cx);
        panel
    })
}

fn colour_matches(cx: &mut TestAppContext) {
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

async fn open_text_results<'a>(
    line: &str,
    width: f32,
    cx: &'a mut TestAppContext,
) -> &'a mut VisualTestContext {
    let app_state = init_test(cx);
    colour_matches(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/dir"),
            json!({ "cart.js": format!("function total() {{\n  {line}\n}}") }),
        )
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/dir").as_ref()], cx).await;
    let (workspace, cx) = build_workspace(project, cx);
    cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(945.)));
    add_search_panel(&workspace, cx);
    cx.dispatch_action(DeploySearch {
        query: Some("price".into()),
        ..Default::default()
    });
    settle(cx);
    cx
}

fn readable_texts(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .flat_map(|node| {
                let label = node.label().map(str::to_string);
                let value = node.value().map(str::to_string);
                label.into_iter().chain(value)
            })
            .collect()
    })
}

fn text_row(cx: &mut VisualTestContext) -> String {
    readable_texts(cx)
        .into_iter()
        .find(|text| text.contains("cart.js"))
        .unwrap_or_else(|| panic!("the text result row is shown"))
}

fn match_highlights(cx: &mut VisualTestContext) -> Vec<Bounds<Pixels>> {
    cx.update(|window, cx| {
        let color = cx.theme().colors().search_match_background;
        let scale = window.scale_factor();
        window
            .painted_quads()
            .into_iter()
            .filter(|quad| quad.background.as_solid() == Some(color))
            .map(|quad| quad.bounds.map(|side| px(side.as_f32() / scale)))
            .collect()
    })
}

#[gpui::test]
async fn a_wide_row_shows_the_beginning_of_a_long_line(cx: &mut TestAppContext) {
    let cx = open_text_results(LONG_LINE, 1512., cx).await;
    let row = text_row(cx);
    assert!(
        row.contains(LONG_LINE),
        "a row with room shows the whole line from its beginning: {row:?}"
    );
}

#[gpui::test]
async fn a_narrow_row_shortens_the_beginning_to_keep_the_match_visible(cx: &mut TestAppContext) {
    let cx = open_text_results(LONG_LINE, 420., cx).await;
    let row = text_row(cx);
    assert!(
        row.starts_with('…'),
        "a row without room shortens the beginning: {row:?}"
    );
    assert!(
        row.contains("product.price * item.quantity"),
        "the match stays readable: {row:?}"
    );
    draw(cx);
    let row_bounds = cx
        .debug_bounds("search_everywhere_row-0")
        .expect("the text result row is rendered");
    let highlights = match_highlights(cx);
    assert!(!highlights.is_empty(), "the match highlight is painted");
    for highlight in &highlights {
        assert!(
            highlight.left() >= row_bounds.left()
                && highlight.right() <= row_bounds.right()
                && highlight.top() >= row_bounds.top()
                && highlight.bottom() <= row_bounds.bottom(),
            "the match highlight {highlight:?} lies inside the row {row_bounds:?}"
        );
    }
}

#[gpui::test]
async fn a_narrow_row_keeps_a_line_whose_match_is_near_the_beginning_whole(
    cx: &mut TestAppContext,
) {
    let cx = open_text_results(FITTING_LINE, 420., cx).await;
    let row = text_row(cx);
    assert!(
        row.starts_with(FITTING_LINE),
        "a match near the start keeps the line complete: {row:?}"
    );
}
