use super::*;

struct SecondPanel {
    focus_handle: FocusHandle,
}

impl EventEmitter<PanelEvent> for SecondPanel {}

impl Focusable for SecondPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SecondPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().id("second-panel").track_focus(&self.focus_handle(cx))
    }
}

impl Panel for SecondPanel {
    fn persistent_name() -> &'static str {
        "SecondPanel"
    }

    fn panel_key() -> &'static str {
        "SecondPanel"
    }

    fn position(&self, _window: &Window, _cx: &App) -> DockPosition {
        DockPosition::Left
    }

    fn position_is_valid(&self, position: DockPosition) -> bool {
        position == DockPosition::Left
    }

    fn set_position(&mut self, _: DockPosition, _: &mut Window, _: &mut Context<Self>) {}

    fn default_size(&self, _window: &Window, _cx: &App) -> Pixels {
        px(420.)
    }

    fn icon(&self, _window: &Window, _cx: &App) -> Option<ui::IconName> {
        None
    }

    fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
        None
    }

    fn toggle_action(&self) -> Box<dyn Action> {
        ToggleTestPanel.boxed_clone()
    }

    fn activation_priority(&self) -> u32 {
        200
    }
}

fn add_two_left_panels(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Entity<TestPanel>, Entity<SecondPanel>) {
    let first = add_test_panel(workspace, DockPosition::Left, 100, cx);
    let second = cx.new(|cx| SecondPanel {
        focus_handle: cx.focus_handle(),
    });
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_panel(second.clone(), window, cx);
    });
    cx.run_until_parked();
    (first, second)
}

fn show_left_panel(workspace: &Entity<Workspace>, index: usize, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.left_dock().update(cx, |dock, cx| {
            dock.activate_panel(index, window, cx);
            dock.set_open(true, window, cx);
        });
    });
    cx.run_until_parked();
}

fn bounds_of(selector: &'static str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is painted"))
}

fn paints_fill(bounds: Bounds<Pixels>, color: Hsla, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| {
        let bounds = bounds.scale(window.scale_factor());
        window
            .painted_quads()
            .iter()
            .any(|quad| quad.bounds == bounds && quad.background == gpui::Background::from(color))
    })
}

fn paints_accent_inside(bounds: Bounds<Pixels>, color: Hsla, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| {
        let bounds = bounds.scale(window.scale_factor());
        window.painted_quads().iter().any(|quad| {
            quad.background == gpui::Background::from(color)
                && bounds.contains(&quad.bounds.center())
                && quad.bounds.size.width < bounds.size.width
                && quad.bounds.size.height < bounds.size.height
        })
    })
}

fn start_drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        from + point(px(10.), px(0.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
async fn a_dock_opens_and_closes_in_one_frame(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    add_test_panel(&workspace, DockPosition::Bottom, 100, cx);
    let island_color = cx.update(|_, cx| cx.theme().colors().editor_background);
    let dock = workspace.read_with(cx, |workspace, _| workspace.bottom_dock().clone());

    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
    });
    let first_frame = bounds_of("tool_window_bottom", cx);
    assert!(paints_fill(first_frame, island_color, cx));

    cx.executor().advance_clock(Duration::from_secs(1));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(bounds_of("tool_window_bottom", cx), first_frame);
    assert!(paints_fill(first_frame, island_color, cx));

    dock.update_in(cx, |dock, window, cx| dock.set_open(false, window, cx));
    assert_eq!(cx.debug_bounds("tool_window_bottom"), None);
    assert!(!paints_fill(first_frame, island_color, cx));
}

#[gpui::test]
async fn left_dock_panels_share_one_width_that_survives_a_reload(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, [], cx).await;

    let (database_id, resized_width) = {
        let (workspace, cx) =
            cx.add_window_view(|window, cx| Workspace::test_new(project.clone(), window, cx));
        workspace.update(cx, |workspace, _| workspace.set_random_database_id());
        let database_id = workspace
            .read_with(cx, |workspace, _| workspace.database_id())
            .expect("the workspace has a database id");
        let (first, second) = add_two_left_panels(&workspace, cx);

        show_left_panel(&workspace, 0, cx);
        let default_width = bounds_of("tool_window_left", cx).size.width;
        show_left_panel(&workspace, 1, cx);
        assert_eq!(bounds_of("tool_window_left", cx).size.width, default_width);

        workspace.update_in(cx, |workspace, window, cx| {
            workspace.resize_left_dock(px(260.), window, cx);
        });
        cx.run_until_parked();
        let resized_width = bounds_of("tool_window_left", cx).size.width;
        assert!(resized_width < default_width);

        show_left_panel(&workspace, 0, cx);
        assert_eq!(bounds_of("tool_window_left", cx).size.width, resized_width);
        workspace.read_with(cx, |workspace, cx| {
            let dock = workspace.left_dock().read(cx);
            for state in [
                dock.stored_panel_size_state(&first),
                dock.stored_panel_size_state(&second),
            ] {
                assert_eq!(state.and_then(|state| state.size), Some(px(260.)));
            }
        });
        (database_id, resized_width)
    };

    let (workspace, cx) = cx.add_window_view(|window, cx| Workspace::test_new(project, window, cx));
    workspace.update(cx, |workspace, _| workspace.set_database_id(database_id));
    let (first, second) = add_two_left_panels(&workspace, cx);
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.left_dock().read(cx);
        for state in [
            dock.stored_panel_size_state(&first),
            dock.stored_panel_size_state(&second),
        ] {
            assert_eq!(state.and_then(|state| state.size), Some(px(260.)));
        }
    });
    for index in [0, 1] {
        show_left_panel(&workspace, index, cx);
        assert_eq!(bounds_of("tool_window_left", cx).size.width, resized_width);
    }
}

#[gpui::test]
async fn dragging_the_edge_of_the_editor_island_resizes_the_sidebar(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    add_test_panel(&workspace, DockPosition::Left, 100, cx);
    show_left_panel(&workspace, 0, cx);

    let island = bounds_of("tool_window_left", cx);
    let center = bounds_of("center_island", cx);
    // The sidebar lies on the frame, so the editor island starts where it ends.
    assert_eq!(center.left(), island.right());
    let middle = point((island.right() + center.left()) / 2., island.center().y);
    assert_eq!(
        bounds_of("dock_resize_handle_left", cx).center().x,
        middle.x
    );

    let target = middle + point(px(60.), px(0.));
    start_drag(middle, target, cx);
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();

    assert_eq!(
        bounds_of("tool_window_left", cx).size.width,
        island.size.width + px(60.)
    );
}

#[gpui::test]
async fn the_resize_handle_is_accented_only_while_hovered_or_dragged(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    add_test_panel(&workspace, DockPosition::Left, 100, cx);
    show_left_panel(&workspace, 0, cx);
    let accent = cx.update(|_, cx| cx.theme().colors().text_accent);

    let handle_bounds = bounds_of("dock_resize_handle_left", cx);
    assert!(!paints_accent_inside(handle_bounds, accent, cx));

    let handle = handle_bounds.center();
    cx.simulate_mouse_move(handle, None, Modifiers::none());
    cx.run_until_parked();
    assert!(paints_accent_inside(
        bounds_of("dock_resize_handle_left", cx),
        accent,
        cx
    ));

    let target = point(px(0.), handle.y);
    start_drag(handle, target, cx);
    assert!(!bounds_of("dock_resize_handle_left", cx).contains(&target));
    assert!(paints_accent_inside(
        bounds_of("dock_resize_handle_left", cx),
        accent,
        cx
    ));

    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    let away = bounds_of("center_island", cx).center();
    cx.simulate_mouse_move(away, None, Modifiers::none());
    cx.run_until_parked();
    assert!(!paints_accent_inside(
        bounds_of("dock_resize_handle_left", cx),
        accent,
        cx
    ));
}

#[gpui::test]
async fn a_low_window_shrinks_the_bottom_tool_window_and_gives_it_back_its_height(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Bottom, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.bottom_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.resize_bottom_dock(px(300.), window, cx);
    });
    cx.run_until_parked();
    let chosen_height = bounds_of("tool_window_bottom", cx).size.height;
    assert!(chosen_height > px(80.), "{chosen_height:?}");

    for window_height in [380., 240.] {
        cx.simulate_resize(gpui::size(px(900.), px(window_height)));
        cx.run_until_parked();
        let center = bounds_of("center_island", cx);
        let bottom = bounds_of("tool_window_bottom", cx);
        assert!(
            center.size.height >= px(80.),
            "the editor keeps its tabs and some lines at a window height of \
             {window_height}: the editor is {center:?}, the tool window {bottom:?}"
        );
    }

    cx.simulate_resize(gpui::size(px(1100.), px(760.)));
    cx.run_until_parked();
    assert_eq!(
        bounds_of("tool_window_bottom", cx).size.height,
        chosen_height,
        "the chosen height comes back when there is room again"
    );
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.bottom_dock().read(cx);
        assert_eq!(
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.size),
            Some(px(300.)),
            "the smaller size in the low window must not overwrite the chosen height"
        );
    });
}

#[gpui::test]
async fn a_bottom_tool_window_keeps_its_chosen_height_after_a_restart_in_a_low_window(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, [], cx).await;

    let (database_id, chosen_height) = {
        let (workspace, cx) =
            cx.add_window_view(|window, cx| Workspace::test_new(project.clone(), window, cx));
        workspace.update(cx, |workspace, _| workspace.set_random_database_id());
        let database_id = workspace
            .read_with(cx, |workspace, _| workspace.database_id())
            .expect("the workspace has a database id");
        add_test_panel(&workspace, DockPosition::Bottom, 100, cx);
        let dock = workspace.read_with(cx, |workspace, _| workspace.bottom_dock().clone());
        dock.update_in(cx, |dock, window, cx| {
            dock.activate_panel(0, window, cx);
            dock.set_open(true, window, cx);
        });
        cx.run_until_parked();
        workspace.update_in(cx, |workspace, window, cx| {
            workspace.resize_bottom_dock(px(300.), window, cx);
        });
        cx.run_until_parked();
        let chosen_height = bounds_of("tool_window_bottom", cx).size.height;
        assert!(chosen_height > px(80.), "{chosen_height:?}");
        (database_id, chosen_height)
    };

    let (workspace, cx) = cx.add_window_view(|window, cx| Workspace::test_new(project, window, cx));
    workspace.update(cx, |workspace, _| workspace.set_database_id(database_id));
    let panel = add_test_panel(&workspace, DockPosition::Bottom, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.bottom_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
    });
    cx.run_until_parked();
    cx.simulate_resize(gpui::size(px(360.), px(240.)));
    cx.run_until_parked();

    let center_height = cx
        .debug_bounds("center_island")
        .map(|bounds| bounds.size.height)
        .unwrap_or(px(0.));
    assert!(
        center_height >= px(80.),
        "the editor keeps its tabs and some lines after a restart in the smallest window: \
         its height is {center_height:?}"
    );

    cx.simulate_resize(gpui::size(px(1100.), px(760.)));
    cx.run_until_parked();
    assert_eq!(
        bounds_of("tool_window_bottom", cx).size.height,
        chosen_height,
        "the chosen height survives a restart in between"
    );
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.bottom_dock().read(cx);
        assert_eq!(
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.size),
            Some(px(300.))
        );
    });
}

#[gpui::test]
async fn dragging_the_bottom_edge_to_the_top_keeps_the_editor_and_a_usable_tool_window(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = workspace_window(cx).await;
    add_test_panel(&workspace, DockPosition::Bottom, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.bottom_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
    });
    cx.run_until_parked();

    let handle = bounds_of("dock_resize_handle_bottom", cx).center();
    let target = point(handle.x, px(0.));
    start_drag(handle, target, cx);
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();

    let center_height = cx
        .debug_bounds("center_island")
        .map(|bounds| bounds.size.height)
        .unwrap_or(px(0.));
    assert!(
        center_height >= px(80.),
        "the editor tabs and some lines stay visible when the bottom edge is dragged to \
         the top: the editor is {center_height:?} high"
    );
    let bottom = bounds_of("tool_window_bottom", cx);
    assert!(
        bottom.size.height > ui::TAB_ROW_HEIGHT,
        "the tool window stays usable, more than its tab row: {bottom:?}"
    );
}

#[gpui::test]
async fn dragging_the_sidebar_edges_to_the_window_edges_keeps_them_usable(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    add_test_panel(&workspace, DockPosition::Left, 100, cx);
    add_test_panel(&workspace, DockPosition::Right, 100, cx);
    show_left_panel(&workspace, 0, cx);
    let right_dock = workspace.read_with(cx, |workspace, _| workspace.right_dock().clone());
    right_dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
    });
    cx.run_until_parked();

    let handle = bounds_of("dock_resize_handle_left", cx).center();
    let target = point(px(0.), handle.y);
    start_drag(handle, target, cx);
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let left = bounds_of("tool_window_left", cx);
    assert!(
        left.size.width >= px(160.),
        "the sidebar dragged to the window edge stays usable: {left:?}"
    );

    let viewport_width = cx.update(|window, _| window.viewport_size().width);
    let handle = bounds_of("dock_resize_handle_right", cx).center();
    let target = point(viewport_width, handle.y);
    start_drag(handle, target, cx);
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let right = bounds_of("tool_window_right", cx);
    assert!(
        right.size.width >= px(160.),
        "the right side dragged to the window edge stays usable: {right:?}"
    );
    let center = bounds_of("center_island", cx);
    assert!(
        center.size.width >= px(160.),
        "the editor keeps some room beside the side tool windows: {center:?}"
    );
}

#[gpui::test]
async fn a_tiny_size_saved_by_an_older_version_is_corrected_when_the_tool_window_opens(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = workspace_window(cx).await;
    add_test_panel(&workspace, DockPosition::Bottom, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.bottom_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
        dock.resize_panel_sizes(Some(px(1.)), None, window, cx);
    });
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.toggle_dock(DockPosition::Bottom, window, cx);
    });
    cx.run_until_parked();
    assert!(
        !workspace.read_with(cx, |workspace, cx| workspace
            .bottom_dock()
            .read(cx)
            .is_open()),
        "the tool window tool button closes it"
    );
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.toggle_dock(DockPosition::Bottom, window, cx);
    });
    cx.run_until_parked();

    let bottom = bounds_of("tool_window_bottom", cx);
    assert!(
        bottom.size.height > ui::TAB_ROW_HEIGHT,
        "a tiny saved size is corrected on opening, so the tool window is usable again: \
         {bottom:?}"
    );
}
