use std::time::Duration;

use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};
use ui::SurfaceKind;

use super::*;

const TOOLTIP_SHOW_WAIT: Duration = Duration::from_secs(2);

fn finish_opening_tree_menu(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
    }
    draw(cx);
    draw(cx);
}

fn right_click_tree_row_before_tooltip(cx: &mut VisualTestContext, selector: &str) {
    draw(cx);
    let position = assert_bounds(cx, selector).center();
    cx.simulate_mouse_move(position, None, Modifiers::none());
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    finish_opening_tree_menu(cx);
}

fn wait_for_tooltip_delay(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(TOOLTIP_SHOW_WAIT);
    cx.run_until_parked();
    draw(cx);
    draw(cx);
}

fn assert_tree_menu_open(cx: &mut VisualTestContext) {
    assert_bounds(cx, "MENU_ITEM-Add to Message");
    assert_bounds(cx, "MENU_ITEM-New File…");
}

fn tooltip_shown(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(SurfaceKind::Tooltip.debug_selector())
        .is_some()
}

#[gpui::test]
async fn a_pending_folder_tooltip_is_not_shown_over_its_open_menu(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (_inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();

    right_click_tree_row_before_tooltip(cx, "inspector-tree-src");
    assert_tree_menu_open(cx);

    wait_for_tooltip_delay(cx);
    assert_tree_menu_open(cx);
    assert!(
        !tooltip_shown(cx),
        "the folder's tooltip must not appear over its open menu"
    );

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "MENU_ITEM-Add to Message"),
        "Escape closes the folder's menu"
    );

    let other_row = assert_bounds(cx, "inspector-tree-b.txt").center();
    cx.simulate_mouse_move(other_row, None, Modifiers::none());
    draw(cx);
    draw(cx);
    let folder_row = assert_bounds(cx, "inspector-tree-src").center();
    cx.simulate_mouse_move(folder_row, None, Modifiers::none());
    wait_for_tooltip_delay(cx);
    assert!(
        tooltip_shown(cx),
        "the folder's tooltip appears again once its menu is closed"
    );
}

#[gpui::test]
async fn a_pending_file_tooltip_is_not_shown_over_its_open_menu(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (_inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();

    right_click_tree_row_before_tooltip(cx, "inspector-tree-b.txt");
    assert_tree_menu_open(cx);

    wait_for_tooltip_delay(cx);
    assert_tree_menu_open(cx);
    assert!(
        !tooltip_shown(cx),
        "the file's tooltip must not appear over its open menu"
    );
}

#[gpui::test]
async fn a_tooltip_shown_before_the_right_click_does_not_cover_the_menu(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (_inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();
    draw(cx);

    let position = assert_bounds(cx, "inspector-tree-src").center();
    cx.simulate_mouse_move(position, None, Modifiers::none());
    wait_for_tooltip_delay(cx);
    assert!(tooltip_shown(cx), "hovering the folder shows its tooltip");

    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    finish_opening_tree_menu(cx);
    assert_tree_menu_open(cx);

    wait_for_tooltip_delay(cx);
    assert_tree_menu_open(cx);
    assert!(
        !tooltip_shown(cx),
        "the tooltip shown before the right click must not cover the opened menu"
    );
}

#[gpui::test]
async fn hovering_a_row_beside_its_open_menu_shows_no_tooltip(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (_inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();
    draw(cx);

    let position = assert_bounds(cx, "inspector-tree-src").center();
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    finish_opening_tree_menu(cx);
    assert_tree_menu_open(cx);

    cx.simulate_mouse_move(
        point(position.x - px(8.), position.y),
        None,
        Modifiers::none(),
    );
    wait_for_tooltip_delay(cx);
    assert_tree_menu_open(cx);
    assert!(
        !tooltip_shown(cx),
        "the folder's tooltip must not appear beside its open menu"
    );
}

#[gpui::test]
async fn another_row_shows_no_tooltip_while_a_tree_menu_is_open(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (_inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();
    draw(cx);

    let position = assert_bounds(cx, "inspector-tree-src").center();
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    finish_opening_tree_menu(cx);
    assert_tree_menu_open(cx);

    let neighbour = assert_bounds(cx, "inspector-tree-target");
    cx.simulate_mouse_move(
        point(neighbour.left() - px(8.), neighbour.center().y),
        None,
        Modifiers::none(),
    );
    wait_for_tooltip_delay(cx);
    assert_tree_menu_open(cx);
    assert!(
        !tooltip_shown(cx),
        "another row's tooltip must not appear while a tree menu is open"
    );

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert!(
        !has_bounds(cx, "MENU_ITEM-Add to Message"),
        "Escape closes the tree menu"
    );

    let neighbour = assert_bounds(cx, "inspector-tree-target").center();
    cx.simulate_mouse_move(neighbour, None, Modifiers::none());
    wait_for_tooltip_delay(cx);
    assert!(
        tooltip_shown(cx),
        "the row shows its tooltip again once the menu is closed"
    );
}
