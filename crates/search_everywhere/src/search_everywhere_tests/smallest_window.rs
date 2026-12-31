use gpui::TestAppContext;
use zed_actions::search_everywhere::{Tab, Toggle};

use super::{bounds, draw, entries, open_over_files, selected_entry, type_query};

#[gpui::test]
async fn in_the_smallest_window_the_results_stay_inside_the_window(cx: &mut TestAppContext) {
    let files: serde_json::Map<String, serde_json::Value> = (0..30)
        .map(|index| (format!("qzresult{index:02}.txt"), serde_json::json!("")))
        .collect();
    let (_, picker, cx) = open_over_files(serde_json::json!(files), cx).await;
    let smallest_window = gpui::size(gpui::px(405.), gpui::px(277.));
    cx.simulate_resize(smallest_window);
    cx.dispatch_action(Toggle {
        tab: Some(Tab::Files),
    });
    cx.run_until_parked();
    type_query(cx, "qzresult");
    let mut all_entries = entries(&picker, cx);
    assert_eq!(all_entries.len(), 30, "the query matches many files");
    let last_entry = all_entries.pop().unwrap_or_default();
    let last_index = all_entries.len();
    cx.dispatch_action(menu::SelectLast);
    cx.run_until_parked();
    draw(cx);
    assert_eq!(selected_entry(&picker, cx), last_entry);
    let last_row = bounds(cx, &format!("search_everywhere_row-{last_index}"));
    let selected_row = bounds(cx, "search_everywhere_selected_row");
    let surface = bounds(cx, "picker_shell_surface");
    assert!(
        surface.top() >= gpui::px(0.)
            && surface.bottom() <= smallest_window.height
            && surface.left() >= gpui::px(0.)
            && surface.right() <= smallest_window.width
            && last_row.top() >= surface.top()
            && last_row.bottom() <= surface.bottom()
            && selected_row.top() >= surface.top()
            && selected_row.bottom() <= surface.bottom(),
        "the painted popup {surface:?} and its last entry {last_row:?} / {selected_row:?} \
         lie inside the {smallest_window:?} window"
    );
}
