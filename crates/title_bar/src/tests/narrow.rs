use super::*;
use project::trusted_worktrees::{self, DbTrustedPaths};

async fn open_restricted_title_bar(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let app_state = cx.update(|cx| {
        let app_state = AppState::test(cx);
        PlatformTitleBar::init(cx);
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.session.get_or_insert_default().trust_all_worktrees = Some(false);
            });
        });
        trusted_worktrees::init(DbTrustedPaths::default(), cx);
        app_state
    });
    let dot_git = Path::new(PROJECT_ROOT).join(".git");
    app_state
        .fs
        .create_dir(&dot_git)
        .await
        .expect("git directory should be created");
    app_state
        .fs
        .as_fake()
        .set_branch_name(&dot_git, Some(LONG_BRANCH));
    let project =
        Project::test_with_worktree_trust(app_state.fs.clone(), [Path::new(PROJECT_ROOT)], cx)
            .await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    workspace.update_in(cx, |workspace, window, cx| {
        let title_bar = cx.new(|cx| TitleBar::new("title-bar", workspace, None, window, cx));
        workspace.set_titlebar_item(title_bar.into(), window, cx);
    });
    open_sidebar(&workspace, cx);
    cx.run_until_parked();
    cx
}

#[gpui::test]
async fn a_narrow_restricted_window_keeps_the_branch_readable_beside_the_warning(
    cx: &mut TestAppContext,
) {
    let cx = open_restricted_title_bar(cx).await;

    for window_width in [560., 720., 1512.] {
        cx.simulate_resize(size(px(window_width), px(800.)));
        cx.run_until_parked();

        let tab = project_tab_bounds(cx, "PROJECT_TAB-flint");
        let warning = project_tab_bounds(cx, "RESTRICTED_MODE");
        let branch = project_tab_bounds(cx, LONG_BRANCH_WIDGET);
        assert!(
            branch.size.width >= px(100.) && branch.right() <= px(window_width),
            "the branch is cut off at {window_width} px: {branch:?}"
        );
        assert!(
            tab.right() <= warning.left() && warning.right() <= branch.left(),
            "nothing overlaps at {window_width} px: {tab:?}, {warning:?}, {branch:?}"
        );
        assert_eq!(
            warning.size.width > px(100.),
            window_width >= 800.,
            "the words give way first at {window_width} px: {warning:?}"
        );
    }
}

#[gpui::test]
async fn project_tabs_start_at_the_drawn_sidebar_edge_in_a_narrow_window(cx: &mut TestAppContext) {
    let (workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;
    workspace.update_in(cx, |workspace, window, cx| {
        let panel = cx.new(|cx| {
            workspace::dock::test::TestPanel::new(workspace::dock::DockPosition::Right, 0, cx)
        });
        workspace.add_panel(panel, window, cx);
        workspace.toggle_dock(workspace::dock::DockPosition::Right, window, cx);
    });
    let left_dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    left_dock.update_in(cx, |dock, window, cx| {
        dock.resize_panel_sizes(Some(px(600.)), None, window, cx);
    });
    cx.run_until_parked();
    cx.simulate_resize(size(px(640.), px(800.)));
    draw_title_bar(cx);

    let sidebar = cx
        .debug_bounds("tool_window_left")
        .expect("the sidebar is drawn");
    let tab = project_tab_bounds(cx, "PROJECT_TAB-flint");
    assert_eq!(
        tab.left(),
        sidebar.size.width + PROJECT_TABS_START_GAP,
        "in a narrow window the tabs start at the drawn edge of the sidebar, \\
         not at its chosen width: the sidebar is drawn {sidebar:?}, the tab {tab:?}"
    );
}
