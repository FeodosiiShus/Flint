use super::*;

const CLOSE_GAP: Pixels = px(4.);
const SHORT_NAME: &str = "zed";
const LONG_NAME: &str = "an-extraordinarily-long-project-name";
const OTHER_LONG_NAME: &str = "another-extraordinarily-long-project-name";

async fn open_tabs(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
    add_project_to_window(&workspace, "/zed", cx).await;
    add_project_to_window(&workspace, "/an-extraordinarily-long-project-name", cx).await;
    add_project_to_window(&workspace, "/another-extraordinarily-long-project-name", cx).await;
    (workspace, cx)
}

fn drawn(cx: &mut VisualTestContext, selector: String) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(selector.leak())
}

fn titles(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    let multi_workspace = multi_workspace_of(workspace, cx);
    multi_workspace.read_with(cx, |multi_workspace, cx| {
        multi_workspace
            .project_tabs(cx)
            .into_iter()
            .map(|tab| tab.title.to_string())
            .collect()
    })
}

/// Hovers each tab in turn: nothing moves, and the cross stands beside the name.
#[track_caller]
fn assert_crosses_stand_beside_the_names(cx: &mut VisualTestContext) {
    let names = ["flint", SHORT_NAME, LONG_NAME, OTHER_LONG_NAME];
    let drawn_tabs = |cx: &mut VisualTestContext| {
        names.map(|name| {
            (
                drawn(cx, format!("PROJECT_TAB-{name}")),
                drawn(cx, format!("PROJECT_TAB_LABEL-{name}")),
            )
        })
    };
    cx.simulate_mouse_move(point(px(1.), px(300.)), None, Modifiers::none());
    cx.run_until_parked();
    let at_rest = drawn_tabs(cx);
    for (name, (tab, label)) in names.into_iter().zip(at_rest) {
        let (Some(tab), Some(label)) = (tab, label) else {
            panic!("the {name} tab is drawn");
        };
        cx.simulate_mouse_move(
            point(tab.left() + px(4.), tab.center().y),
            None,
            Modifiers::none(),
        );
        cx.run_until_parked();
        assert_eq!(drawn_tabs(cx), at_rest, "hovering {name} moves nothing");
        let close = drawn(cx, format!("PROJECT_TAB_CLOSE-{name}"))
            .unwrap_or_else(|| panic!("the hovered {name} tab shows its cross"));
        assert!(
            close.left() - label.right() >= CLOSE_GAP,
            "the cross of {name} leaves a gap after the name: {label:?}, {close:?}"
        );
        assert!(close.right() <= tab.right(), "{close:?} in {tab:?}");
    }
}

#[gpui::test]
async fn the_cross_of_a_project_tab_never_covers_its_name(cx: &mut TestAppContext) {
    let (workspace, cx) = open_tabs(cx).await;
    cx.simulate_resize(size(px(1400.), px(600.)));
    cx.run_until_parked();
    assert_crosses_stand_beside_the_names(cx);

    for name in [SHORT_NAME, LONG_NAME] {
        let tab = drawn(cx, format!("PROJECT_TAB-{name}")).expect("the tab is drawn");
        cx.simulate_mouse_move(tab.center(), None, Modifiers::none());
        cx.run_until_parked();
        let close = drawn(cx, format!("PROJECT_TAB_CLOSE-{name}")).expect("the cross shows");
        cx.simulate_click(close.center(), Modifiers::none());
        cx.run_until_parked();
        let left = titles(&workspace, cx);
        assert!(
            !left.iter().any(|title| title == name),
            "the cross closes its own tab: {left:?}"
        );
    }
    assert_eq!(titles(&workspace, cx), ["flint", OTHER_LONG_NAME]);
}

#[gpui::test]
async fn a_squeezed_project_tab_cuts_its_name_before_the_cross(cx: &mut TestAppContext) {
    let (_workspace, cx) = open_tabs(cx).await;
    cx.simulate_resize(size(px(900.), px(600.)));
    cx.run_until_parked();
    let long_tab = drawn(cx, format!("PROJECT_TAB-{OTHER_LONG_NAME}")).expect("the last tab");
    let tabs = drawn(cx, PROJECT_TABS_DEBUG_SELECTOR.to_string()).expect("the tabs");
    assert!(
        long_tab.size.width < PROJECT_TAB_MAX_WIDTH && long_tab.right() <= tabs.right(),
        "the long tabs are squeezed and in view: {long_tab:?} in {tabs:?}"
    );
    assert_crosses_stand_beside_the_names(cx);
}
