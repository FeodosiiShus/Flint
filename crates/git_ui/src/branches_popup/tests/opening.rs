//! Where the list stands when the popup opens.

use super::*;

/// Only local branches and no recent ones, so the Local section opens to show the current one.
fn open_with_local_branches(fs: &FakeFs, dot_git: &Path, branches: &[&str], current: &str) {
    fs.insert_branches(dot_git, branches);
    fs.set_branch_name(dot_git, Some(current));
}

fn assert_first_row_is_fully_visible(fixture: &mut Fixture) {
    fixture.cx.update(|window, _| window.refresh());
    fixture.cx.run_until_parked();
    let separator = bounds_of(
        &mut fixture.cx,
        "branches-popup-search-separator".to_string(),
    );
    let first_row = bounds_of(&mut fixture.cx, "branches-popup-action-0".to_string());
    assert!(
        first_row.top() >= separator.bottom(),
        "the first row is cut off: {first_row:?} under {separator:?}"
    );
}

#[gpui::test]
async fn the_popup_opens_tall_enough_to_show_the_first_row_and_the_current_branch(
    cx: &mut TestAppContext,
) {
    let mut fixture = Fixture::open(cx, path!("/branches-popup-local"), |fs, dot_git| {
        open_with_local_branches(fs, dot_git, &["main", "topic"], "topic")
    })
    .await;
    fixture.open_in_modal_layer();

    assert_eq!(fixture.selected().as_deref(), Some("  ref:topic"));
    assert_first_row_is_fully_visible(&mut fixture);
}

#[gpui::test]
async fn a_long_popup_opens_at_the_top_when_the_current_branch_fits(cx: &mut TestAppContext) {
    let names = (0..40)
        .map(|index| format!("branch-{index:02}"))
        .collect::<Vec<_>>();
    let mut fixture = Fixture::open(cx, path!("/branches-popup-long"), |fs, dot_git| {
        let names = names.iter().map(String::as_str).collect::<Vec<_>>();
        open_with_local_branches(fs, dot_git, &names, "branch-05")
    })
    .await;
    fixture.open_in_modal_layer();

    assert_eq!(fixture.selected().as_deref(), Some("  ref:branch-05"));
    assert_first_row_is_fully_visible(&mut fixture);
}

#[test]
fn packed_sizes_hug_their_rows_and_stop_at_the_twenty_row_cap() {
    let minimum = packed_size(px(100.), 3, px(4.));
    assert_eq!(minimum.width, px(DEFAULT_WIDTH_PX));
    assert_eq!(
        minimum.height,
        chrome_height(px(4.)) + px(ROW_HEIGHT_PX) * 3.
    );
    let wide = packed_size(px(500.), 3, px(4.));
    assert_eq!(wide.width, px(502.));
    assert_eq!(packed_size(px(2000.), 3, px(4.)).width, MAX_WIDTH);
    assert_eq!(
        packed_size(px(0.), 40, px(4.)).height,
        packed_size(px(0.), MAX_VISIBLE_ROWS, px(4.)).height
    );
}
