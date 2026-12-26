use super::*;
use crate::dock::test::TestPanel;
use gpui::{Bounds, EventEmitter, FocusHandle, Focusable, Pixels, Render, SharedString};

const CLOSE_GAP: Pixels = px(4.);
const LONG_NAME: &str = "a_very_long_file_name_that_needs_all_of_its_tab.rs";

/// `TestItem` draws no name on its tab, and the name is what the cross must not cover.
struct NamedItem {
    name: SharedString,
    is_dirty: bool,
    focus_handle: FocusHandle,
}

impl EventEmitter<()> for NamedItem {}

impl Focusable for NamedItem {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for NamedItem {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().track_focus(&self.focus_handle)
    }
}

impl crate::Item for NamedItem {
    type Event = ();

    fn tab_content_text(&self, _: usize, _: &App) -> SharedString {
        self.name.clone()
    }

    fn is_dirty(&self, _: &App) -> bool {
        self.is_dirty
    }
}

fn add_named_item(pane: &Entity<Pane>, name: &str, is_dirty: bool, cx: &mut VisualTestContext) {
    let name = SharedString::from(name.to_string());
    pane.update_in(cx, |pane, window, cx| {
        let item = cx.new(|cx| NamedItem {
            name,
            is_dirty,
            focus_handle: cx.focus_handle(),
        });
        pane.add_item(Box::new(item), false, false, None, window, cx);
    });
}

fn names(pane: &Entity<Pane>, cx: &mut VisualTestContext) -> Vec<SharedString> {
    pane.read_with(cx, |pane, cx| {
        pane.items()
            .map(|item| item.tab_content_text(0, cx))
            .collect()
    })
}

async fn open_pane(cx: &mut TestAppContext) -> (Entity<Pane>, &mut VisualTestContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, None, cx).await;
    let (workspace, cx) = cx.add_window_view(|window, cx| Workspace::test_new(project, window, cx));
    let pane = workspace.read_with(cx, |workspace, _| workspace.active_pane().clone());
    cx.simulate_resize(size(px(1200.), px(600.)));
    (pane, cx)
}

fn drawn(cx: &mut VisualTestContext, selector: String) -> Bounds<Pixels> {
    let selector = selector.leak();
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

fn move_away(cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(gpui::point(px(1.), px(500.)), None, Modifiers::none());
    cx.run_until_parked();
}

/// The cross of the last drawn tab, which is the one [`CLOSE_BUTTON-close tab`] names.
fn cross(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    drawn(cx, "CLOSE_BUTTON-close tab".to_string())
}

/// Hovers the last of three tabs, which isn't open, and closes it by its cross.
fn assert_cross_beside_the_name(
    pane: &Entity<Pane>,
    name: &str,
    close_position: ClosePosition,
    cx: &mut VisualTestContext,
) {
    add_named_item(pane, "first.rs", false, cx);
    add_named_item(pane, "second.rs", false, cx);
    add_named_item(pane, name, false, cx);
    pane.update_in(cx, |pane, window, cx| {
        pane.activate_item(0, false, false, window, cx)
    });
    cx.run_until_parked();
    move_away(cx);
    let drawn_row = |cx: &mut VisualTestContext| {
        [0, 1, 2].map(|index| {
            (
                drawn(cx, format!("TAB-{index}")),
                drawn(cx, format!("TAB_CONTENT-{index}")),
            )
        })
    };
    let at_rest = drawn_row(cx);
    let (tab, content) = at_rest[2];
    assert!(
        content.size.width > px(0.),
        "the name is drawn: {content:?}"
    );

    cx.simulate_mouse_move(content.center(), None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(drawn_row(cx), at_rest, "hovering moves nothing");
    let close = cross(cx);
    let gap = match close_position {
        ClosePosition::Left => content.left() - close.right(),
        ClosePosition::Right => close.left() - content.right(),
    };
    assert!(
        gap >= CLOSE_GAP,
        "the cross leaves a gap beside the name: {content:?}, {close:?}"
    );
    assert!(tab.contains(&close.center()), "{close:?} in {tab:?}");

    cx.simulate_click(close.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(names(pane, cx), ["first.rs", "second.rs"]);
}

#[gpui::test]
async fn the_cross_never_covers_a_short_file_name(cx: &mut TestAppContext) {
    let (pane, cx) = open_pane(cx).await;
    assert_cross_beside_the_name(&pane, "a.rs", ClosePosition::Right, cx);
}

#[gpui::test]
async fn the_cross_never_covers_a_long_file_name(cx: &mut TestAppContext) {
    let (pane, cx) = open_pane(cx).await;
    assert_cross_beside_the_name(&pane, LONG_NAME, ClosePosition::Right, cx);
}

#[gpui::test]
async fn a_cross_at_the_left_never_covers_the_name(cx: &mut TestAppContext) {
    let (pane, cx) = open_pane(cx).await;
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.tabs.get_or_insert_default().close_position = Some(ClosePosition::Left);
        });
    });
    assert_cross_beside_the_name(&pane, "a.rs", ClosePosition::Left, cx);
}

#[gpui::test]
async fn the_dot_and_the_cross_share_one_place(cx: &mut TestAppContext) {
    let (pane, cx) = open_pane(cx).await;
    add_named_item(&pane, "same.rs", true, cx);
    add_named_item(&pane, "same.rs", false, cx);
    add_named_item(&pane, "open.rs", false, cx);
    pane.update_in(cx, |pane, window, cx| {
        pane.activate_item(2, false, false, window, cx)
    });
    cx.run_until_parked();
    move_away(cx);

    let unsaved = drawn(cx, "TAB-0".to_string());
    let saved = drawn(cx, "TAB-1".to_string());
    assert_eq!(
        unsaved.size.width, saved.size.width,
        "a saved tab keeps the room that the dot of an unsaved one takes"
    );
    let dot = drawn(cx, "TAB_DIRTY_DOT-0".to_string());
    cx.simulate_mouse_move(saved.center(), None, Modifiers::none());
    cx.run_until_parked();
    pane.update_in(cx, |pane, window, cx| {
        pane.activate_item(1, false, false, window, cx)
    });
    cx.run_until_parked();
    let close = cross(cx);
    assert_eq!(
        close.center().x - saved.left(),
        dot.center().x - unsaved.left()
    );
}

#[gpui::test]
async fn tool_window_tabs_keep_room_for_their_cross(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, None, cx).await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| Workspace::test_new(project.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(700.)));
    let pane = workspace.update_in(cx, |workspace, window, cx| {
        let pane = cx.new(|cx| {
            let mut pane = Pane::new(
                workspace.weak_handle(),
                project.clone(),
                Default::default(),
                None,
                NewFile.boxed_clone(),
                false,
                window,
                cx,
            );
            pane.set_tab_bar_in_tool_window_header(true);
            pane
        });
        let panel = cx.new(|cx| {
            let mut panel = TestPanel::new(crate::dock::DockPosition::Bottom, 100, cx);
            panel.pane = Some(pane.clone());
            panel
        });
        workspace.add_panel(panel, window, cx);
        workspace.toggle_dock(crate::dock::DockPosition::Bottom, window, cx);
        pane
    });
    assert_cross_beside_the_name(&pane, "a.rs", ClosePosition::Right, cx);
}
