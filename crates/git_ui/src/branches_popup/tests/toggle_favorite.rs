use super::*;

#[gpui::test]
async fn toggle_favorite_follows_the_selection_after_mouse_then_keyboard(cx: &mut TestAppContext) {
    let mut fixture = Fixture::open(
        cx,
        path!("/branches-popup-toggle-favorite-pointer"),
        |fs, dot_git| {
            fs.insert_branches(dot_git, &["main", "topic", "alpha"]);
        },
    )
    .await;
    fixture.open_in_modal_layer();
    fixture.select("  ref:main");
    draw_window(&mut fixture);
    // Makes the popup taller: the mouse can only reach a row that shows.
    let handle = bounds_of(&mut fixture.cx, "branches-popup-resize-bottom".to_string());
    drag(
        &mut fixture.cx,
        handle.center(),
        gpui::point(gpui::px(0.), gpui::px(200.)),
    );
    draw_window(&mut fixture);
    fixture.cx.update(|_, cx| {
        cx.bind_keys([
            gpui::KeyBinding::new("space", ToggleFavorite, None),
            gpui::KeyBinding::new("up", menu::SelectPrevious, None),
        ]);
    });
    let topic_index = fixture.index_of("  ref:topic");
    let row = bounds_of(
        &mut fixture.cx,
        format!("branches-popup-ref-label-{topic_index}"),
    );
    fixture
        .cx
        .simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    fixture.cx.run_until_parked();
    assert_eq!(fixture.selected().as_deref(), Some("  ref:topic"));
    fixture.cx.simulate_keystrokes("up");
    fixture.cx.run_until_parked();
    assert_eq!(fixture.selected().as_deref(), Some("  ref:alpha"));
    fixture.cx.simulate_keystrokes("space");
    fixture.cx.run_until_parked();
    assert!(fixture.ref_row("alpha").is_favorite);
    assert!(
        !fixture.ref_row("topic").is_favorite,
        "space must change the selected row, not the one under the mouse"
    );
}
