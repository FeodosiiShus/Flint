use super::*;

const SHORT_NAME: &str = "demo";
const MODERATE_NAME: &str = "feature_wt-one";
const LONG_NAME: &str = "an-extraordinarily-long-project-name";
const OTHER_LONG_NAME: &str = "another-extraordinarily-long-project-name";

fn drawn(cx: &mut VisualTestContext, selector: String) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(selector.leak())
}

#[track_caller]
fn assert_hover_keeps_the_name(cx: &mut VisualTestContext, name: &str) {
    cx.simulate_mouse_move(point(px(1.), px(300.)), None, Modifiers::none());
    cx.run_until_parked();
    let label = drawn(cx, format!("PROJECT_TAB_LABEL-{name}"))
        .unwrap_or_else(|| panic!("the {name} name is drawn"));
    assert!(
        drawn(cx, format!("PROJECT_TAB_CLOSE-{name}")).is_none(),
        "the cross of {name} is hidden while the mouse is away"
    );

    let tab = drawn(cx, format!("PROJECT_TAB-{name}"))
        .unwrap_or_else(|| panic!("the {name} tab is drawn"));
    cx.simulate_mouse_move(
        point(tab.left() + px(4.), tab.center().y),
        None,
        Modifiers::none(),
    );
    cx.run_until_parked();

    let hovered_tab = drawn(cx, format!("PROJECT_TAB-{name}"))
        .unwrap_or_else(|| panic!("the hovered {name} tab is drawn"));
    let hovered_label = drawn(cx, format!("PROJECT_TAB_LABEL-{name}"))
        .unwrap_or_else(|| panic!("the hovered {name} name is drawn"));
    let close = drawn(cx, format!("PROJECT_TAB_CLOSE-{name}"))
        .unwrap_or_else(|| panic!("the hovered {name} tab shows its cross"));
    assert!(
        hovered_label.size.width >= label.size.width,
        "hovering {name} keeps its name room: {hovered_label:?} against {label:?}"
    );
    assert!(
        close.left() >= hovered_label.right(),
        "the cross of {name} leaves its whole name readable: {close:?} beside {hovered_label:?}"
    );
    assert!(
        close.right() <= hovered_tab.right(),
        "the cross of {name} stays inside its tab: {close:?} in {hovered_tab:?}"
    );
}

async fn open_tabs(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
    add_project_to_window(&workspace, "/demo", cx).await;
    add_project_to_window(&workspace, "/feature_wt-one", cx).await;
    (workspace, cx)
}

#[gpui::test]
async fn hovering_a_project_tab_keeps_its_name_readable(cx: &mut TestAppContext) {
    let (_workspace, cx) = open_tabs(cx).await;
    cx.simulate_resize(size(px(1400.), px(600.)));
    cx.run_until_parked();

    for name in ["flint", SHORT_NAME, MODERATE_NAME] {
        assert_hover_keeps_the_name(cx, name);
    }
}

#[gpui::test]
async fn a_squeezed_project_tab_keeps_its_name_readable_on_hover(cx: &mut TestAppContext) {
    let (workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
    add_project_to_window(&workspace, "/zed", cx).await;
    add_project_to_window(&workspace, "/an-extraordinarily-long-project-name", cx).await;
    add_project_to_window(&workspace, "/another-extraordinarily-long-project-name", cx).await;
    cx.simulate_resize(size(px(900.), px(600.)));
    cx.run_until_parked();

    let long_tab =
        drawn(cx, format!("PROJECT_TAB-{OTHER_LONG_NAME}")).expect("the last project tab is drawn");
    let tabs =
        drawn(cx, PROJECT_TABS_DEBUG_SELECTOR.to_string()).expect("the project tabs are drawn");
    assert!(
        long_tab.size.width < PROJECT_TAB_MAX_WIDTH && long_tab.right() <= tabs.right(),
        "the long tabs are squeezed and in view: {long_tab:?} in {tabs:?}"
    );

    for name in ["flint", "zed", LONG_NAME, OTHER_LONG_NAME] {
        assert_hover_keeps_the_name(cx, name);
    }
}
