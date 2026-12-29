use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use project::Project;
use serde_json::json;
use util::path;
use workspace::{DeploySearch, Workspace};

use super::{build_workspace, init_test, settle};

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

async fn open_text_results<'a>(
    line: &str,
    width: f32,
    cx: &'a mut TestAppContext,
) -> &'a mut VisualTestContext {
    let app_state = init_test(cx);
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
