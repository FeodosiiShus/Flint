use gpui::TestAppContext;
use zed_actions::search_everywhere::{Tab, Toggle};

use super::{bounds, draw, entries, open_over_files, selected_entry, type_query};

fn many_files() -> serde_json::Value {
    let files: serde_json::Map<String, serde_json::Value> = (0..30)
        .map(|index| (format!("qzresult{index:02}.txt"), serde_json::json!("")))
        .collect();
    serde_json::json!(files)
}

fn assert_inside(
    window: gpui::Size<gpui::Pixels>,
    surface: gpui::Bounds<gpui::Pixels>,
    last_row: gpui::Bounds<gpui::Pixels>,
    selected_row: gpui::Bounds<gpui::Pixels>,
) {
    assert!(
        surface.top() >= gpui::px(0.)
            && surface.bottom() <= window.height
            && surface.left() >= gpui::px(0.)
            && surface.right() <= window.width
            && last_row.top() >= surface.top()
            && last_row.bottom() <= surface.bottom()
            && selected_row.top() >= surface.top()
            && selected_row.bottom() <= surface.bottom(),
        "the painted popup {surface:?} and its last entry {last_row:?} / {selected_row:?} \
         lie inside the {window:?} window"
    );
}

#[gpui::test]
async fn in_the_smallest_window_the_results_stay_inside_the_window(cx: &mut TestAppContext) {
    let (_, picker, cx) = open_over_files(many_files(), cx).await;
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
    assert_inside(smallest_window, surface, last_row, selected_row);
}

#[gpui::test]
async fn in_the_smallest_window_with_the_preview_below_the_results_stay_inside(
    cx: &mut TestAppContext,
) {
    let (_, picker, cx) = open_over_files(many_files(), cx).await;
    let smallest_window = gpui::size(gpui::px(405.), gpui::px(277.));
    cx.simulate_resize(smallest_window);
    cx.dispatch_action(Toggle {
        tab: Some(Tab::Files),
    });
    cx.run_until_parked();
    type_query(cx, "qzresult");
    cx.dispatch_action(picker::TogglePreview);
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    let preview = bounds(cx, "picker_preview");
    let surface = bounds(cx, "picker_shell_surface");
    assert!(
        preview.top() >= surface.top() && preview.bottom() <= surface.bottom(),
        "the preview {preview:?} is painted inside the popup {surface:?}"
    );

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
    assert_inside(smallest_window, surface, last_row, selected_row);
}

#[gpui::test]
async fn in_a_wide_low_window_with_the_preview_beside_the_results_stay_inside(
    cx: &mut TestAppContext,
) {
    let (_, picker, cx) = open_over_files(many_files(), cx).await;
    let wide_low_window = gpui::size(gpui::px(1512.), gpui::px(277.));
    cx.simulate_resize(wide_low_window);
    cx.dispatch_action(Toggle {
        tab: Some(Tab::Files),
    });
    cx.run_until_parked();
    type_query(cx, "qzresult");
    cx.dispatch_action(picker::TogglePreview);
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    let preview = bounds(cx, "picker_preview");
    let surface = bounds(cx, "picker_shell_surface");
    assert_eq!(surface.size.width, gpui::px(1080.), "the preview is beside");
    assert!(
        preview.top() >= surface.top() && preview.bottom() <= surface.bottom(),
        "the preview {preview:?} is painted inside the popup {surface:?}"
    );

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
    assert_inside(wide_low_window, surface, last_row, selected_row);
}

#[gpui::test]
async fn in_a_wide_low_window_the_results_get_only_what_is_left_with_a_small_gap(
    cx: &mut TestAppContext,
) {
    let (_, picker, cx) = open_over_files(many_files(), cx).await;
    let wide_low_window = gpui::size(gpui::px(800.), gpui::px(277.));
    cx.simulate_resize(wide_low_window);
    cx.dispatch_action(Toggle {
        tab: Some(Tab::Files),
    });
    cx.run_until_parked();
    type_query(cx, "qzresult");
    draw(cx);
    draw(cx);

    let surface = bounds(cx, "picker_shell_surface");
    let margin = ui::SurfaceKind::Popup.standard().viewport_margin;
    assert!(
        surface.bottom() <= wide_low_window.height - margin
            && wide_low_window.height - surface.bottom() <= margin + gpui::px(2.),
        "the popup {surface:?} leaves only the small gap to the {wide_low_window:?} window"
    );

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
    assert_inside(wide_low_window, surface, last_row, selected_row);
}
