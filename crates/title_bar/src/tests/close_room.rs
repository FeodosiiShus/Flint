use super::*;

/// From the cross to the right edge of its tab.
const CLOSE_FROM_EDGE: Pixels = px(7.);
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

/// Hovers each tab in turn: nothing moves, and the cross lies at the end of the tab, past its
/// middle.
#[track_caller]
fn assert_crosses_lie_at_the_ends(cx: &mut VisualTestContext) {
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
    for (index, (name, (tab, label))) in names.into_iter().zip(at_rest).enumerate() {
        let (Some(tab), Some(_)) = (tab, label) else {
            panic!("the {name} tab is drawn");
        };
        cx.simulate_mouse_move(
            point(tab.left() + px(4.), tab.center().y),
            None,
            Modifiers::none(),
        );
        cx.run_until_parked();
        let hovered = drawn_tabs(cx);
        let hovered_tab = hovered[index]
            .0
            .unwrap_or_else(|| panic!("the hovered {name} tab is drawn"));
        let close = drawn(cx, format!("PROJECT_TAB_CLOSE-{name}"))
            .unwrap_or_else(|| panic!("the hovered {name} tab shows its cross"));
        assert_eq!(
            hovered_tab.right() - close.right(),
            CLOSE_FROM_EDGE,
            "{name}"
        );
        assert!(
            close.left() > hovered_tab.center().x,
            "a click in the middle of {name} opens it: {close:?} in {hovered_tab:?}"
        );
        if name == SHORT_NAME {
            assert_eq!(
                hovered_tab.left(),
                tab.left(),
                "hovering {name} keeps its place"
            );
            let hovered_label = hovered[index]
                .1
                .unwrap_or_else(|| panic!("the hovered {name} label is drawn"));
            assert!(
                hovered_tab.left() <= hovered_label.left()
                    && hovered_label.right() <= hovered_tab.right(),
                "the label of {name} stays inside its tab: {hovered_label:?} in {hovered_tab:?}"
            );
        } else {
            assert_eq!(hovered, at_rest, "hovering {name} moves nothing");
        }
    }
}

#[gpui::test]
async fn the_cross_of_a_project_tab_lies_at_its_end(cx: &mut TestAppContext) {
    let (workspace, cx) = open_tabs(cx).await;
    cx.simulate_resize(size(px(1400.), px(600.)));
    cx.run_until_parked();
    assert_crosses_lie_at_the_ends(cx);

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
async fn a_squeezed_project_tab_keeps_its_cross_in_view(cx: &mut TestAppContext) {
    let (_workspace, cx) = open_tabs(cx).await;
    cx.simulate_resize(size(px(900.), px(600.)));
    cx.run_until_parked();
    let long_tab = drawn(cx, format!("PROJECT_TAB-{OTHER_LONG_NAME}")).expect("the last tab");
    let tabs = drawn(cx, PROJECT_TABS_DEBUG_SELECTOR.to_string()).expect("the tabs");
    assert!(
        long_tab.size.width < PROJECT_TAB_MAX_WIDTH && long_tab.right() <= tabs.right(),
        "the long tabs are squeezed and in view: {long_tab:?} in {tabs:?}"
    );
    assert_crosses_lie_at_the_ends(cx);
}

#[gpui::test]
async fn a_click_in_the_middle_of_a_short_project_tab_opens_it(cx: &mut TestAppContext) {
    let (workspace, cx) = open_tabs(cx).await;
    cx.simulate_resize(size(px(1400.), px(600.)));
    cx.run_until_parked();
    let multi_workspace = multi_workspace_of(&workspace, cx);
    multi_workspace.update_in(cx, |multi_workspace, window, cx| {
        multi_workspace.activate(workspace.clone(), None, window, cx);
    });
    cx.run_until_parked();
    let tab = drawn(cx, format!("PROJECT_TAB-{SHORT_NAME}")).expect("the short tab");
    cx.simulate_mouse_move(tab.center(), None, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_click(tab.center(), Modifiers::none());
    cx.run_until_parked();
    let shown = multi_workspace.read_with(cx, |multi_workspace, cx| {
        multi_workspace
            .project_tabs(cx)
            .into_iter()
            .find(|tab| &tab.workspace == multi_workspace.workspace())
            .map(|tab| tab.title.to_string())
    });
    assert_eq!(shown.as_deref(), Some(SHORT_NAME));
    assert_eq!(titles(&workspace, cx).len(), 4, "no project was closed");
}
