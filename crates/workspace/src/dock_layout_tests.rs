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

    for window_height in [380., 300.] {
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

    // At 240 px the window cannot hold the tool window's minimum and the
    // editor's together; the tool window keeps its minimum.
    cx.simulate_resize(gpui::size(px(900.), px(240.)));
    cx.run_until_parked();
    let bottom = bounds_of("tool_window_bottom", cx);
    assert!(
        bottom.size.height >= px(160.),
        "the tool window keeps its usable height in the smallest window: {bottom:?}"
    );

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
    cx.simulate_resize(gpui::size(px(360.), px(300.)));
    cx.run_until_parked();

    let center_height = cx
        .debug_bounds("center_island")
        .map(|bounds| bounds.size.height)
        .unwrap_or(px(0.));
    assert!(
        center_height >= px(80.),
        "the editor keeps its tabs and some lines after a restart in a low window: \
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
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, [], cx).await;

    let database_id = {
        let (workspace, cx) =
            cx.add_window_view(|window, cx| Workspace::test_new(project.clone(), window, cx));
        workspace.update(cx, |workspace, _| workspace.set_random_database_id());
        let database_id = workspace
            .read_with(cx, |workspace, _| workspace.database_id())
            .expect("the workspace has a database id");
        let panel = add_test_panel(&workspace, DockPosition::Bottom, 100, cx);
        let dock = workspace.read_with(cx, |workspace, _| workspace.bottom_dock().clone());
        // Seed the size an older version saved, bypassing the floor a resize applies today,
        // and persist it the way an older version would have.
        dock.update_in(cx, |dock, window, cx| {
            dock.activate_panel(0, window, cx);
            dock.set_panel_size_state(
                &panel,
                PanelSizeState {
                    size: Some(px(1.)),
                    flex: None,
                },
                cx,
            );
        });
        workspace.update_in(cx, |workspace, _window, cx| {
            workspace.persist_panel_size_state(
                TestPanel::panel_key(),
                DockPosition::Bottom,
                PanelSizeState {
                    size: Some(px(1.)),
                    flex: None,
                },
                cx,
            );
        });
        cx.run_until_parked();
        workspace.read_with(cx, |workspace, cx| {
            let dock = workspace.bottom_dock().read(cx);
            assert_eq!(
                dock.stored_panel_size_state(&panel)
                    .and_then(|state| state.size),
                Some(px(1.)),
                "the tiny saved size is there before the tool window opens"
            );
            assert!(
                !dock.is_open(),
                "the tool window is closed with the tiny size"
            );
        });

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
        workspace.read_with(cx, |workspace, cx| {
            let dock = workspace.bottom_dock().read(cx);
            assert_eq!(
                dock.stored_panel_size_state(&panel)
                    .and_then(|state| state.size),
                Some(px(160.)),
                "opening raises the tiny saved size to the usable minimum instead of keeping it"
            );
            assert_eq!(
                workspace
                    .persisted_panel_size_state(TestPanel::panel_key(), DockPosition::Bottom, cx)
                    .and_then(|state| state.size),
                Some(px(160.)),
                "the correction is saved, so the tiny size does not come back on a later open"
            );
        });
        database_id
    };

    // After a restart the corrected size is what opens, not the tiny one an older version saved.
    let (workspace, cx) = cx.add_window_view(|window, cx| Workspace::test_new(project, window, cx));
    workspace.update(cx, |workspace, _| workspace.set_database_id(database_id));
    let panel = add_test_panel(&workspace, DockPosition::Bottom, 100, cx);
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.bottom_dock().read(cx);
        assert_eq!(
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.size),
            Some(px(160.)),
            "after a restart the corrected size is restored instead of the tiny one"
        );
    });
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.toggle_dock(DockPosition::Bottom, window, cx);
    });
    cx.run_until_parked();
    let bottom = bounds_of("tool_window_bottom", cx);
    assert!(
        bottom.size.height > ui::TAB_ROW_HEIGHT,
        "after a restart the tool window opens at its corrected size: {bottom:?}"
    );
}

#[gpui::test]
async fn a_narrow_window_shrinks_a_sidebar_and_gives_it_back_its_width(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    show_left_panel(&workspace, 0, cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.resize_left_dock(px(400.), window, cx);
    });
    cx.run_until_parked();
    let chosen_width = bounds_of("tool_window_left", cx).size.width;

    cx.simulate_resize(gpui::size(px(400.), px(800.)));
    cx.run_until_parked();
    let narrow_width = bounds_of("tool_window_left", cx).size.width;
    assert!(
        narrow_width < chosen_width,
        "the sidebar really shrinks in a window too narrow for it: {narrow_width:?}          against the chosen {chosen_width:?}"
    );
    let center = bounds_of("center_island", cx);
    assert!(
        center.size.width >= px(160.),
        "the editor keeps some room beside the sidebar in a narrow window: {center:?}"
    );
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.left_dock().read(cx);
        assert_eq!(
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.size),
            Some(px(400.)),
            "the smaller drawn width must not overwrite the chosen width while narrow"
        );
    });

    // Dragging the edge in the narrow window must not store the drawn width
    // either: the handle can only be pulled a little way from where it is
    // drawn, well inside the chosen width.
    let handle = bounds_of("dock_resize_handle_left", cx).center();
    let target = point(handle.x + px(20.), handle.y);
    start_drag(handle, target, cx);
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.left_dock().read(cx);
        assert_eq!(
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.size),
            Some(px(400.)),
            "dragging the edge while narrow must not overwrite the chosen width"
        );
    });

    cx.simulate_resize(gpui::size(px(1920.), px(1080.)));
    cx.run_until_parked();
    assert_eq!(
        bounds_of("tool_window_left", cx).size.width,
        chosen_width,
        "the chosen width comes back when there is room again"
    );
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.left_dock().read(cx);
        assert_eq!(
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.size),
            Some(px(400.))
        );
    });
}

#[gpui::test]
async fn a_narrow_window_keeps_both_sidebars_usable_and_the_editor_visible(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = workspace_window(cx).await;
    let left_panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let right_panel = add_test_panel(&workspace, DockPosition::Right, 100, cx);
    show_left_panel(&workspace, 0, cx);
    let right_dock = workspace.read_with(cx, |workspace, _| workspace.right_dock().clone());
    right_dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.resize_left_dock(px(300.), window, cx);
        workspace.resize_right_dock(px(300.), window, cx);
    });
    cx.run_until_parked();
    let chosen_left = bounds_of("tool_window_left", cx).size.width;
    let chosen_right = bounds_of("tool_window_right", cx).size.width;
    assert!(
        chosen_left >= px(160.),
        "the left sidebar starts usable: {chosen_left:?}"
    );
    assert!(
        chosen_right >= px(160.),
        "the right sidebar starts usable: {chosen_right:?}"
    );

    // Both stored widths are usable, but there is no room for both of them plus the
    // editor's minimum in a window this narrow.
    cx.simulate_resize(gpui::size(px(640.), px(800.)));
    cx.run_until_parked();
    let left = bounds_of("tool_window_left", cx);
    let right = bounds_of("tool_window_right", cx);
    let center = bounds_of("center_island", cx);
    assert!(
        left.size.width >= px(160.),
        "the left sidebar stays usable in a narrow window: {left:?}, the right side {right:?}"
    );
    assert!(
        right.size.width >= px(160.),
        "the right sidebar stays usable in a narrow window: {right:?}, the left side {left:?}"
    );
    assert!(
        center.size.width >= px(160.),
        "the editor keeps some room between the sidebars in a narrow window: {center:?}"
    );

    cx.simulate_resize(gpui::size(px(1920.), px(1080.)));
    cx.run_until_parked();
    assert_eq!(
        bounds_of("tool_window_left", cx).size.width,
        chosen_left,
        "the chosen left width comes back when there is room again"
    );
    assert_eq!(
        bounds_of("tool_window_right", cx).size.width,
        chosen_right,
        "the chosen right width comes back when there is room again"
    );
    workspace.read_with(cx, |workspace, cx| {
        let left_dock = workspace.left_dock().read(cx);
        assert_eq!(
            left_dock
                .stored_panel_size_state(&left_panel)
                .and_then(|state| state.size),
            Some(px(300.)),
            "the smaller drawn width must not overwrite the chosen left width"
        );
        let right_dock = workspace.right_dock().read(cx);
        assert_eq!(
            right_dock
                .stored_panel_size_state(&right_panel)
                .and_then(|state| state.size),
            Some(px(300.))
        );
    });
}

#[gpui::test]
async fn a_bottom_tool_window_keeps_its_chosen_height_when_the_app_quits_in_a_low_window(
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
        cx.simulate_resize(gpui::size(px(360.), px(300.)));
        cx.run_until_parked();
        let low_height = bounds_of("tool_window_bottom", cx).size.height;
        assert!(
            low_height < chosen_height,
            "the tool window really shrinks while the window is low: \
             {low_height:?} against the chosen {chosen_height:?}"
        );
        workspace.read_with(cx, |workspace, cx| {
            let dock = workspace.bottom_dock().read(cx);
            assert_eq!(
                dock.stored_panel_size_state(&panel)
                    .and_then(|state| state.size),
                Some(px(300.)),
                "the smaller drawn height must not overwrite the chosen height while low"
            );
        });

        // Dragging the edge in the low window must not store the drawn height
        // either: the handle can only be pulled a little way from where it is
        // drawn, well inside the chosen height. Quitting now persists whatever
        // is stored, so the restart below would come back at the drawn height
        // if the drag overwrote it.
        let handle = bounds_of("dock_resize_handle_bottom", cx).center();
        let target = point(handle.x, handle.y - px(20.));
        start_drag(handle, target, cx);
        cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        workspace.read_with(cx, |workspace, cx| {
            let dock = workspace.bottom_dock().read(cx);
            assert_eq!(
                dock.stored_panel_size_state(&panel)
                    .and_then(|state| state.size),
                Some(px(300.)),
                "dragging the edge while low must not overwrite the chosen height"
            );
        });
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
    assert_eq!(
        bounds_of("tool_window_bottom", cx).size.height,
        chosen_height,
        "the chosen height survives quitting while the window is low"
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
async fn switching_to_a_tool_window_with_a_tiny_saved_size_makes_it_usable(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = workspace_window(cx).await;
    let first = add_test_panel(&workspace, DockPosition::Bottom, 100, cx);
    add_test_panel(&workspace, DockPosition::Bottom, 200, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.bottom_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
    });
    cx.run_until_parked();
    dock.update_in(cx, |dock, window, cx| {
        dock.set_panel_size_state(
            &first,
            PanelSizeState {
                size: Some(px(1.)),
                flex: None,
            },
            cx,
        );
        dock.activate_panel(1, window, cx);
        dock.activate_panel(0, window, cx);
    });
    cx.run_until_parked();

    let bottom = bounds_of("tool_window_bottom", cx);
    assert!(
        bottom.size.height > ui::TAB_ROW_HEIGHT,
        "switching back to a tool window with a tiny saved size makes it usable: {bottom:?}"
    );
}

#[gpui::test]
async fn a_flexible_side_panel_keeps_its_minimum_and_leaves_the_editor_room(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = cx.new(|cx| TestPanel::new_flexible(DockPosition::Right, 500, cx));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_panel(panel.clone(), window, cx);
    });
    cx.run_until_parked();
    let right_dock = workspace.read_with(cx, |workspace, _| workspace.right_dock().clone());
    right_dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
    });
    cx.run_until_parked();

    // Drag the edge to the left window edge, so the panel takes nearly all the
    // width and its ratio is large.
    let handle = bounds_of("dock_resize_handle_right", cx).center();
    let target = point(px(0.), handle.y);
    start_drag(handle, target, cx);
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let chosen_width = bounds_of("tool_window_right", cx).size.width;
    assert!(
        chosen_width > px(800.),
        "dragging to the edge makes the flexible panel wide: {chosen_width:?}"
    );

    // Narrow the window: the drawn width is capped beside the editor, and the
    // panel keeps its usable minimum; the ratio is untouched.
    cx.simulate_resize(gpui::size(px(640.), px(800.)));
    cx.run_until_parked();
    let narrow = bounds_of("tool_window_right", cx);
    let center = bounds_of("center_island", cx);
    assert!(
        narrow.size.width >= px(160.),
        "the flexible panel stays usable in a narrow window: {narrow:?}"
    );
    assert!(
        center.size.width >= px(160.),
        "the editor keeps some room beside the flexible panel: {center:?}"
    );
    let flex_while_narrow = right_dock.read_with(cx, |dock, _| {
        dock.stored_panel_size_state(&panel)
            .and_then(|state| state.flex)
    });
    assert!(flex_while_narrow.is_some(), "the ratio survives narrowing");

    cx.simulate_resize(gpui::size(px(1920.), px(1080.)));
    cx.run_until_parked();
    assert_eq!(
        bounds_of("tool_window_right", cx).size.width,
        chosen_width,
        "the chosen share comes back when there is room again"
    );

    // A small ratio the other way: choose the minimum width, then narrow.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.resize_right_dock(px(160.), window, cx);
    });
    cx.run_until_parked();
    cx.simulate_resize(gpui::size(px(640.), px(800.)));
    cx.run_until_parked();
    let narrow = bounds_of("tool_window_right", cx);
    assert!(
        narrow.size.width >= px(160.),
        "a flexible panel at its minimum stays usable when the window narrows: {narrow:?}"
    );
}

#[gpui::test]
async fn a_bottom_tool_window_with_a_tiny_default_opens_at_a_usable_height(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = cx.new(|cx| {
        let mut panel = TestPanel::new(DockPosition::Bottom, 100, cx);
        panel.default_size = px(10.);
        panel
    });
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_panel(panel, window, cx);
    });
    cx.run_until_parked();
    let dock = workspace.read_with(cx, |workspace, _| workspace.bottom_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
    });
    cx.run_until_parked();
    let bottom = bounds_of("tool_window_bottom", cx);
    assert!(
        bottom.size.height >= px(160.),
        "a tool window whose default height is tiny opens usable: {bottom:?}"
    );
}

#[gpui::test]
async fn growing_a_sidebar_by_keyboard_while_narrow_keeps_its_chosen_width(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    show_left_panel(&workspace, 0, cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.resize_left_dock(px(400.), window, cx);
    });
    cx.run_until_parked();
    let chosen_width = bounds_of("tool_window_left", cx).size.width;

    // Narrow the window so the sidebar is drawn below its chosen width, then
    // grow it by keyboard: the chosen width must survive.
    cx.simulate_resize(gpui::size(px(400.), px(800.)));
    cx.run_until_parked();
    let drawn_width = bounds_of("tool_window_left", cx).size.width;
    assert!(
        drawn_width < chosen_width,
        "the sidebar is drawn smaller while narrow: {drawn_width:?}"
    );
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.toggle_panel_focus::<TestPanel>(window, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.resize_pane(Axis::Horizontal, px(10.), window, cx);
    });
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.left_dock().read(cx);
        assert_eq!(
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.size),
            Some(px(400.)),
            "growing by keyboard while narrow must not overwrite the chosen width"
        );
    });

    cx.simulate_resize(gpui::size(px(1920.), px(1080.)));
    cx.run_until_parked();
    assert_eq!(
        bounds_of("tool_window_left", cx).size.width,
        chosen_width,
        "the chosen width comes back when there is room again"
    );
}

#[gpui::test]
async fn switching_fixed_and_flexible_while_narrow_keeps_the_chosen_share(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = cx.new(|cx| TestPanel::new_flexible(DockPosition::Right, 500, cx));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_panel(panel.clone(), window, cx);
    });
    cx.run_until_parked();
    let right_dock = workspace.read_with(cx, |workspace, _| workspace.right_dock().clone());
    right_dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
    });
    cx.run_until_parked();

    // Drag the edge to the left window edge, so the panel takes nearly all the
    // width and its ratio is large.
    let handle = bounds_of("dock_resize_handle_right", cx).center();
    let target = point(px(0.), handle.y);
    start_drag(handle, target, cx);
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let chosen_width = bounds_of("tool_window_right", cx).size.width;
    assert!(
        chosen_width > px(800.),
        "dragging to the edge makes the flexible panel wide: {chosen_width:?}"
    );
    let chosen_flex = right_dock
        .read_with(cx, |dock, _| {
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.flex)
        })
        .expect("dragging to the edge stores a flex ratio");
    let panel_handle = panel.clone();

    // Narrow the window so the panel is drawn far below its chosen share, then
    // switch it to a fixed width. The toggle goes through the workspace, as the
    // panel's menu does. A flexible panel's chosen share is its ratio, so the
    // fixed width stored must give that same ratio back in this narrower
    // window, not the width the editor reserve leaves for drawing.
    cx.simulate_resize(gpui::size(px(640.), px(800.)));
    cx.run_until_parked();
    let center = bounds_of("center_island", cx);
    assert!(
        center.size.width >= px(160.),
        "the editor keeps its minimum beside the flexible panel while narrow: {center:?}"
    );
    let drawn_width = bounds_of("tool_window_right", cx).size.width;
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.toggle_dock_panel_flexible_size(
            &workspace.right_dock().clone(),
            &panel_handle,
            window,
            cx,
        );
    });
    cx.run_until_parked();
    let fixed_size = right_dock
        .read_with(cx, |dock, _| {
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.size)
        })
        .expect("switching to fixed stores a width");
    assert_ne!(
        fixed_size, drawn_width,
        "switching to fixed while narrow does not store the drawn width"
    );
    let flex_back = workspace
        .update_in(cx, |workspace, window, cx| {
            workspace.dock_flex_for_size(DockPosition::Right, fixed_size, window, cx)
        })
        .expect("the stored fixed width has a flex ratio");
    assert!(
        (flex_back - chosen_flex).abs() < 0.01,
        "switching to fixed while narrow keeps the chosen share: the stored width \
         {fixed_size:?} gives ratio {flex_back:?} against {chosen_flex:?}, drawn \
         {drawn_width:?}"
    );

    // And back to flexible, again while narrow: the ratio must describe the
    // chosen share, so regrowing shows the chosen width.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.toggle_dock_panel_flexible_size(
            &workspace.right_dock().clone(),
            &panel_handle,
            window,
            cx,
        );
    });
    cx.run_until_parked();
    let round_trip_flex = right_dock
        .read_with(cx, |dock, _| {
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.flex)
        })
        .expect("switching to flexible stores a ratio");
    assert!(
        (round_trip_flex - chosen_flex).abs() < 0.01,
        "switching to flexible while narrow keeps the chosen ratio: \
         {round_trip_flex:?} against {chosen_flex:?}"
    );
    cx.simulate_resize(gpui::size(px(1920.), px(1080.)));
    cx.run_until_parked();
    assert_eq!(
        bounds_of("tool_window_right", cx).size.width,
        chosen_width,
        "the chosen share comes back after the round trip"
    );
}

#[gpui::test]
async fn switching_fixed_and_flexible_while_closed_keeps_the_chosen_size(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let left_dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    left_dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.resize_left_dock(px(460.), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        bounds_of("tool_window_left", cx).size.width,
        px(460.),
        "the chosen width is shown while the dock is open"
    );
    left_dock.update_in(cx, |dock, window, cx| {
        dock.set_open(false, window, cx);
    });
    cx.run_until_parked();
    assert!(
        !left_dock.read_with(cx, |dock, _| dock.is_open()),
        "the dock is closed before toggling"
    );

    // Toggling while closed (the header is still drawn during the fade-out)
    // must start from the chosen size, not from nothing.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.toggle_dock_panel_flexible_size(
            &workspace.left_dock().clone(),
            &panel,
            window,
            cx,
        );
    });
    cx.run_until_parked();
    let flex = left_dock
        .read_with(cx, |dock, _| dock.stored_panel_size_state(&panel))
        .and_then(|state| state.flex)
        .expect("switching to flexible while closed stores a ratio");
    assert!(
        flex > 0.1,
        "switching to flexible while closed keeps the chosen width: {flex:?}"
    );
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.toggle_dock_panel_flexible_size(
            &workspace.left_dock().clone(),
            &panel,
            window,
            cx,
        );
    });
    cx.run_until_parked();
    let size = left_dock
        .read_with(cx, |dock, _| dock.stored_panel_size_state(&panel))
        .and_then(|state| state.size)
        .expect("switching back to fixed while closed stores a width");
    assert!(
        (size - px(460.)).abs() < px(1.),
        "switching back to fixed while closed keeps the chosen width: {size:?}"
    );

    left_dock.update_in(cx, |dock, window, cx| {
        dock.set_open(true, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        bounds_of("tool_window_left", cx).size.width,
        px(460.),
        "the chosen width comes back when the dock reopens"
    );
}

#[gpui::test]
async fn a_tool_window_keeps_its_own_minimum_size(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    panel.update(cx, |panel, _| panel.min_size = Some(px(240.)));
    show_left_panel(&workspace, 0, cx);

    let handle = bounds_of("dock_resize_handle_left", cx).center();
    let target = point(px(0.), handle.y);
    start_drag(handle, target, cx);
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();

    let left = bounds_of("tool_window_left", cx);
    assert!(
        left.size.width >= px(240.),
        "the tool window keeps the minimum its panel asks for: {left:?}"
    );
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.left_dock().read(cx);
        assert_eq!(
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.size),
            Some(px(240.))
        );
    });
}
