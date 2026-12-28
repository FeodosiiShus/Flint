use super::*;
use gpui::{TestAppContext, UpdateGlobal as _, VisualTestContext};
use project::FakeFs;
use settings::SettingsStore;
use workspace::MultiWorkspace;

#[gpui::test]
async fn with_the_tab_bar_hidden_the_buttons_of_the_diagnostics_stay(cx: &mut TestAppContext) {
    diagnostics_tests::init_test(cx);
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.tab_bar.get_or_insert_default().show = Some(false);
            });
        });
    });
    let project = Project::test(FakeFs::new(cx.executor()), [], cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window is open");

    workspace.update_in(cx, |workspace, window, cx| {
        let handle = cx.entity().downgrade();
        let diagnostics =
            cx.new(|cx| ProjectDiagnosticsEditor::new(true, project.clone(), handle, window, cx));
        workspace.add_item_to_active_pane(Box::new(diagnostics), None, true, window, cx);
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("tab_bar_actions_row").is_some());
}
