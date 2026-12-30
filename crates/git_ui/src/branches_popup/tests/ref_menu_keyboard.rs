use super::*;

#[gpui::test]
async fn enter_after_opening_a_ref_menu_with_the_keyboard_runs_checkout(cx: &mut TestAppContext) {
    // With accessibility on, focusing a menu selects its first entry by itself;
    // the reported path is the keyboard opening it without accessibility.
    cx.disable_accessibility();
    let mut fixture = Fixture::open(
        cx,
        path!("/branches-popup-keyboard-menu"),
        standard_repository,
    )
    .await;
    fixture.open_in_modal_layer();
    fixture.set_query("topic");
    assert_eq!(fixture.selected().as_deref(), Some("  ref:topic"));

    fixture
        .popup
        .update_in(&mut fixture.cx, |popup, window, cx| {
            popup.select_child(&menu::SelectChild, window, cx)
        });
    fixture.cx.run_until_parked();
    draw_window(&mut fixture);
    for _ in 0..2 {
        fixture.cx.update(|window, cx| {
            window.simulate_next_frame(cx);
        });
        draw_window(&mut fixture);
    }
    fixture.cx.run_until_parked();

    assert!(
        fixture.cx.debug_bounds("MENU_ITEM-Checkout").is_some(),
        "the menu of topic is open"
    );

    fixture.cx.dispatch_action(menu::Confirm);
    fixture.cx.run_until_parked();

    let current = fixture.repository.read_with(&fixture.cx, |repository, _| {
        repository
            .branch
            .as_ref()
            .map(|branch| branch.name().to_string())
    });
    assert_eq!(
        current.as_deref(),
        Some("topic"),
        "Enter runs the first entry of a menu opened with the keyboard"
    );
}

#[gpui::test]
async fn a_ref_menu_opens_four_pixels_beside_the_popup_right_edge(cx: &mut TestAppContext) {
    let mut fixture =
        Fixture::open(cx, path!("/branches-popup-submenu"), standard_repository).await;
    fixture.open_in_modal_layer();
    fixture.select("  ref:topic");
    draw_window(&mut fixture);
    let index = fixture.index_of("  ref:topic");
    let popup = bounds_of(&mut fixture.cx, DEBUG_SELECTOR.to_string());
    let arrow = bounds_of(&mut fixture.cx, format!("branches-popup-ref-arrow-{index}"));
    let offset = delegate::ref_menu_offset();
    assert_eq!(arrow.right() + offset.x, popup.right() + px(4.));
}
