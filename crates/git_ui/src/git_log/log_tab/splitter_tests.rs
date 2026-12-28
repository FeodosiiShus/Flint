use std::time::{Duration, Instant};

use gpui::{Modifiers, MouseButton, MouseUpEvent, TestAppContext, point, px};

use super::super::scenario_tests::open_branched;

#[gpui::test]
async fn dragging_a_splitter_moves_it_and_double_clicking_centres_it(cx: &mut TestAppContext) {
    let (mut scenario, _history) = open_branched(cx).await;
    let _centre = scenario.center_of("git-log-tab").await;
    let root = scenario
        .cx
        .debug_bounds("git-log-tab")
        .expect("the log tab is rendered");
    let zone = scenario.center_of("git-log-branches-splitter-zone").await;
    let initial_offset = zone.x - root.left();
    assert!(
        (initial_offset - px(248.)).abs() < px(2.),
        "the branches pane starts 248 px wide, its splitter is at {initial_offset:?}"
    );

    let drag_distance = px(80.);
    let target = point(zone.x + drag_distance, zone.y);
    scenario
        .cx
        .simulate_mouse_down(zone, MouseButton::Left, Modifiers::none());
    scenario
        .cx
        .simulate_mouse_move(target, Some(MouseButton::Left), Modifiers::none());
    scenario
        .cx
        .simulate_mouse_move(target, Some(MouseButton::Left), Modifiers::none());
    scenario
        .cx
        .simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    scenario.cx.run_until_parked();
    let dragged = scenario.center_of("git-log-branches-splitter-zone").await;
    let dragged_offset = dragged.x - root.left();
    assert!(
        (dragged_offset - (initial_offset + drag_distance)).abs() < px(3.),
        "dragging 80 px moves the splitter to {dragged_offset:?}"
    );

    scenario
        .cx
        .simulate_mouse_move(dragged, None, Modifiers::none());
    scenario
        .cx
        .simulate_mouse_down(dragged, MouseButton::Left, Modifiers::none());
    scenario.cx.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position: dragged,
        modifiers: Modifiers::none(),
        click_count: 2,
    });
    scenario.cx.run_until_parked();
    let centred = scenario.center_of("git-log-branches-splitter-zone").await;
    let expected = root.left() + root.size.width * 0.5;
    assert!(
        (centred.x - expected).abs() < px(2.),
        "double clicking centres the splitter at {expected:?}, it is at {:?}",
        centred.x
    );
}

#[gpui::test]
async fn a_narrow_log_tab_keeps_the_commits_and_splitters_inside_it(cx: &mut TestAppContext) {
    let (mut scenario, _history) = open_branched(cx).await;
    let deadline = Instant::now() + Duration::from_secs(10);
    let commit_row = loop {
        scenario.cx.run_until_parked();
        let row = scenario
            .cx
            .debug_bounds_with_prefix("COMMIT_ROW-")
            .into_iter()
            .next()
            .map(|(name, _)| name);
        if let Some(row) = row {
            break row;
        }
        assert!(Instant::now() < deadline, "the commits load");
        scenario
            .cx
            .executor()
            .timer(Duration::from_millis(20))
            .await;
    };

    scenario.cx.simulate_resize(gpui::size(px(480.), px(600.)));
    scenario.cx.update(|window, _| window.refresh());
    scenario.cx.run_until_parked();
    let root = scenario
        .cx
        .debug_bounds("git-log-tab")
        .expect("the log tab is rendered");
    assert!(
        scenario
            .cx
            .debug_bounds("git-log-branches-splitter-zone")
            .is_none(),
        "the branch tree yields to the commits in a narrow tab"
    );
    let changes_splitter = scenario.center_of("git-log-changes-splitter-zone").await;
    assert!(
        changes_splitter.x > root.left() && changes_splitter.x < root.right(),
        "the changes splitter stays inside the tab: {changes_splitter:?} in {root:?}"
    );
    let row = scenario
        .cx
        .debug_bounds_with_prefix("COMMIT_ROW-")
        .into_iter()
        .find(|(name, _)| name == &commit_row)
        .map(|(_, bounds)| bounds)
        .expect("the commit row is painted");
    assert!(
        row.size.width >= px(120.),
        "the commits keep room in a narrow tab: {row:?}"
    );
    assert!(
        row.left() >= root.left() && row.right() <= root.right(),
        "the commit row stays inside the tab: {row:?} in {root:?}"
    );

    for expected in [true, false] {
        let selector = if expected {
            "git-log-branches-expand"
        } else {
            "git-log-branches-splitter-zone"
        };
        let button = scenario.center_of(selector).await;
        if expected {
            scenario.cx.simulate_click(button, gpui::Modifiers::none());
        } else {
            scenario.tab.update(&mut scenario.cx, |tab, cx| {
                tab.branches_pane
                    .update(cx, |pane, cx| pane.hide_for_test(cx));
            });
        }
        for _ in 0..2 {
            scenario.cx.run_until_parked();
            scenario.cx.update(|window, _| window.refresh());
        }
        scenario.cx.run_until_parked();
        assert_eq!(
            scenario
                .cx
                .debug_bounds("git-log-branches-splitter-zone")
                .is_some(),
            expected,
            "the user opens and closes the tree of a narrow log"
        );
        let subjects = scenario
            .cx
            .debug_bounds_with_prefix("COMMIT_ROW-")
            .into_iter()
            .all(|(_, row)| row.size.width >= px(96.));
        assert!(subjects, "the commits stay readable");
    }

    scenario.cx.simulate_resize(gpui::size(px(1200.), px(600.)));
    scenario.cx.update(|window, _| window.refresh());
    scenario.cx.run_until_parked();
    scenario.cx.update(|window, _| window.refresh());
    scenario.cx.run_until_parked();
    assert!(
        scenario
            .cx
            .debug_bounds("git-log-branches-splitter-zone")
            .is_some(),
        "the branch tree comes back with the room"
    );
}

#[gpui::test]
async fn an_opened_tree_of_a_narrow_log_is_wide_enough_to_read(cx: &mut gpui::TestAppContext) {
    let (mut scenario, _history) = crate::git_log::scenario_tests::open_authored(cx).await;
    for width in [560., 300.] {
        scenario.cx.simulate_resize(gpui::size(px(width), px(600.)));
        for open in [true, false] {
            scenario.settle();
            if open {
                let button = scenario.center_of("git-log-branches-expand").await;
                scenario.cx.simulate_click(button, gpui::Modifiers::none());
            } else {
                scenario.tab.update(&mut scenario.cx, |tab, cx| {
                    tab.branches_pane
                        .update(cx, |pane, cx| pane.hide_for_test(cx));
                });
            }
            scenario.settle();
            let root = scenario
                .cx
                .debug_bounds("git-log-tab")
                .expect("the log tab is rendered");
            let rows = scenario.cx.debug_bounds_with_prefix("COMMIT_ROW-");
            assert!(!rows.is_empty());
            for (_, row) in rows {
                assert!(row.size.width >= px(96.), "{width}: {row:?}");
                assert!(row.right() <= root.right(), "{width}: {row:?} in {root:?}");
            }
            if !open {
                let changes = scenario.center_of("git-log-changes-splitter-zone").await;
                assert!(root.right() - changes.x >= px(36.), "{width}: {changes:?}");
            }
            if open {
                let splitter = scenario.center_of("git-log-branches-splitter-zone").await;
                assert!(
                    splitter.x - root.left() >= px(158.),
                    "{width}: {splitter:?}"
                );
            }
        }
    }
}
