//! Where the list stands when the popup opens.

use super::*;
use crate::register_branch_popup_actions;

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

#[gpui::test]
async fn in_the_smallest_window_the_popup_stays_below_the_title_bar(cx: &mut TestAppContext) {
    let names = (0..40)
        .map(|index| format!("branch-{index:02}"))
        .collect::<Vec<_>>();
    let mut fixture = Fixture::open(
        cx,
        path!("/branches-popup-smallest-window"),
        |fs, dot_git| {
            let names = names.iter().map(String::as_str).collect::<Vec<_>>();
            open_with_local_branches(fs, dot_git, &names, "branch-05");
        },
    )
    .await;
    fixture.cx.update(|_, cx| {
        git_ui_core::set_branch_picker_builder(
            |workspace, repository, window, cx| popover(workspace, repository, window, cx),
            cx,
        );
    });
    let workspace = fixture.workspace.downgrade();
    let repository = Some(fixture.repository.clone());
    let (host, visual_cx) = fixture.cx.add_window_view(|_, cx| BranchPopoverHost {
        handle: PopoverMenuHandle::default(),
        workspace,
        repository,
        previous_focus: cx.focus_handle(),
    });
    let smallest_window = gpui::size(px(405.), px(277.));
    visual_cx.simulate_resize(smallest_window);
    visual_cx.update(|window, _| window.refresh());
    visual_cx.run_until_parked();
    visual_cx.update(|window, cx| window.draw(cx).clear(cx));

    let trigger_bounds = visual_cx
        .debug_bounds("branch-popover-trigger")
        .expect("the trigger is painted");
    visual_cx.simulate_click(trigger_bounds.center(), gpui::Modifiers::none());
    visual_cx.run_until_parked();
    visual_cx.update(|window, cx| window.draw(cx).clear(cx));
    for _ in 0..2 {
        visual_cx.update(|window, cx| window.simulate_next_frame(cx));
        visual_cx.update(|window, cx| window.draw(cx).clear(cx));
    }
    assert!(visual_cx.update(|_, cx| host.read(cx).handle.is_deployed()));
    let title_bar_height =
        visual_cx.update(|window, cx| ui::utils::platform_title_bar_height(window, cx));
    assert!(
        visual_cx.update(|window, cx| host.read(cx).handle.is_focused(window, cx)),
        "the popup has focus, so SelectLast reaches its last entry"
    );
    visual_cx.dispatch_action(menu::SelectLast);
    visual_cx.run_until_parked();
    visual_cx.update(|window, cx| window.draw(cx).clear(cx));

    let painted_labels = visual_cx.debug_bounds_with_prefix("branches-popup-ref-label-");
    let last_painted_index = painted_labels
        .iter()
        .filter_map(|(name, _)| {
            name.rsplit('-')
                .next()
                .and_then(|suffix| suffix.parse::<usize>().ok())
        })
        .max()
        .unwrap_or_else(|| panic!("ref rows are painted: {painted_labels:?}"));
    assert_eq!(
        last_painted_index, 48,
        "SelectLast paints the last entry: {painted_labels:?}"
    );
    let last_label = bounds_of(visual_cx, "branches-popup-ref-label-48".to_string());
    let popup = bounds_of(visual_cx, DEBUG_SELECTOR.to_string());
    assert!(
        popup.top() >= title_bar_height
            && popup.bottom() <= smallest_window.height
            && popup.left() >= px(0.)
            && popup.right() <= smallest_window.width
            && last_label.top() >= popup.top()
            && last_label.bottom() <= popup.bottom(),
        "the popup {popup:?} stays below the {title_bar_height:?} title bar inside \
         the {smallest_window:?} window and the last entry {last_label:?} is painted inside it"
    );
}

#[gpui::test]
async fn in_the_smallest_window_the_modal_popup_stays_inside_the_window(cx: &mut TestAppContext) {
    let names = (0..40)
        .map(|index| format!("branch-{index:02}"))
        .collect::<Vec<_>>();
    let mut fixture = Fixture::open(
        cx,
        path!("/branches-popup-smallest-window-modal"),
        |fs, dot_git| {
            let names = names.iter().map(String::as_str).collect::<Vec<_>>();
            open_with_local_branches(fs, dot_git, &names, "branch-05");
        },
    )
    .await;
    let smallest_window = gpui::size(px(405.), px(277.));
    fixture.cx.simulate_resize(smallest_window);
    fixture
        .workspace
        .update_in(&mut fixture.cx, |workspace, _, _| {
            register_branch_popup_actions(workspace)
        });
    draw_window(&mut fixture);
    fixture.focus_workspace();
    fixture.cx.dispatch_action(zed_actions::git::Branch);
    fixture.cx.run_until_parked();
    fixture.popup = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, cx| {
            workspace.active_modal::<BranchesPopup>(cx)
        })
        .expect("the Branch action opens the popup as a modal");
    draw_window(&mut fixture);
    assert!(
        fixture
            .popup
            .update_in(&mut fixture.cx, |popup, window, cx| {
                popup.focus_handle(cx).is_focused(window)
            }),
        "the popup has focus, so SelectLast reaches its last entry"
    );
    fixture.cx.dispatch_action(menu::SelectLast);
    fixture.cx.run_until_parked();
    draw_window(&mut fixture);

    let painted_labels = fixture
        .cx
        .debug_bounds_with_prefix("branches-popup-ref-label-");
    let last_painted_index = painted_labels
        .iter()
        .filter_map(|(name, _)| {
            name.rsplit('-')
                .next()
                .and_then(|suffix| suffix.parse::<usize>().ok())
        })
        .max()
        .unwrap_or_else(|| panic!("ref rows are painted: {painted_labels:?}"));
    assert_eq!(
        last_painted_index, 48,
        "SelectLast paints the last entry: {painted_labels:?}"
    );
    let last_label = bounds_of(&mut fixture.cx, "branches-popup-ref-label-48".to_string());
    let popup = bounds_of(&mut fixture.cx, DEBUG_SELECTOR.to_string());
    assert!(
        popup.top() >= ui::DIALOG_TOP_OFFSET
            && popup.bottom() <= smallest_window.height
            && popup.left() >= px(0.)
            && popup.right() <= smallest_window.width
            && last_label.top() >= popup.top()
            && last_label.bottom() <= popup.bottom(),
        "the modal popup {popup:?} stays inside the {smallest_window:?} window and \
         the last entry {last_label:?} is painted inside it"
    );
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
