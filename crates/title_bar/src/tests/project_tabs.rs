use super::*;
use gpui::MouseUpEvent;

const MANY_PROJECTS: [&str; 8] = [
    "/a-project-with-a-really-long-folder-name-number-one",
    "/a-project-with-a-really-long-folder-name-number-two",
    "/a-project-with-a-really-long-folder-name-number-three",
    "/a-project-with-a-really-long-folder-name-number-four",
    "/a-project-with-a-really-long-folder-name-number-five",
    "/a-project-with-a-really-long-folder-name-number-six",
    "/a-project-with-a-really-long-folder-name-number-seven",
    "/a-project-with-a-really-long-folder-name-number-eight",
];

#[gpui::test]
async fn double_clicking_a_project_tab_does_not_zoom_the_window(cx: &mut TestAppContext) {
    let (workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;
    let zed = add_project_to_window(&workspace, "/zed", cx).await;
    let tab = project_tab_bounds(cx, "PROJECT_TAB-zed");
    cx.simulate_mouse_move(tab.center(), None, Modifiers::none());
    for click_count in 1..=2 {
        cx.simulate_event(MouseDownEvent {
            position: tab.center(),
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position: tab.center(),
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count,
        });
    }
    cx.run_until_parked();
    assert_eq!(
        cx.window_drag_requests(cx.window_handle()).1,
        0,
        "a double click on a project tab does not zoom the window"
    );
    let (_, active) = projects_of_window(&workspace, cx);
    assert_eq!(active, zed);
}

#[gpui::test]
async fn the_project_tabs_fade_only_cut_tabs(cx: &mut TestAppContext) {
    let (workspace, title_bar, cx) = open_project_title_bar(cx, Some("main")).await;
    cx.simulate_resize(size(px(900.), px(600.)));
    cx.run_until_parked();
    draw_title_bar(cx);
    assert!(
        cx.debug_bounds("PROJECT_TABS_FADE_LEFT").is_none()
            && cx.debug_bounds("PROJECT_TABS_FADE_RIGHT").is_none(),
        "nothing is painted while all tabs fit"
    );

    for root in MANY_PROJECTS {
        add_project_to_window(&workspace, root, cx).await;
    }
    let multi_workspace = multi_workspace_of(&workspace, cx);
    multi_workspace.update_in(cx, |multi_workspace, window, cx| {
        multi_workspace.activate(workspace.clone(), None, window, cx);
    });
    cx.run_until_parked();
    draw_title_bar(cx);

    let max_offset = title_bar.read_with(cx, |title_bar, _| {
        title_bar.project_tabs_scroll_handle.max_offset().x
    });
    assert!(max_offset > Pixels::ZERO, "the tabs overflow the row");
    assert!(
        cx.debug_bounds("PROJECT_TABS_FADE_RIGHT").is_some(),
        "the tab cut off at the right end fades"
    );

    title_bar.update(cx, |title_bar, _| {
        title_bar
            .project_tabs_scroll_handle
            .set_offset(point(-max_offset, px(0.)));
    });
    draw_title_bar(cx);
    assert!(
        cx.debug_bounds("PROJECT_TABS_FADE_RIGHT").is_none(),
        "the last tab does not fade when the row is scrolled to its end"
    );
    assert!(
        cx.debug_bounds("PROJECT_TABS_FADE_LEFT").is_some(),
        "the tab cut off at the left end fades"
    );
}
