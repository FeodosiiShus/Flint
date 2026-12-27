use fs::FakeFs;
use gpui::{AppContext as _, Modifiers, TestAppContext};
use project::Project;
use settings::SettingsStore;

use crate::{Workspace, invalid_item_view::InvalidItemView};

#[cfg(unix)]
#[gpui::test]
async fn a_program_behind_a_link_is_shown_in_its_folder_instead_of_opened(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let directory = tempfile::tempdir().expect("a temporary folder");
    let program = directory.path().join("tool.sh");
    let link = directory.path().join("holiday.mp4");
    std::fs::write(&program, "#!/bin/sh\n").expect("the program can be written");
    std::os::unix::fs::symlink(&program, &link).expect("the link can be made");
    let program = std::fs::canonicalize(program).expect("the program is there");

    let project = Project::test(FakeFs::new(cx.executor()), [], cx).await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| Workspace::test_new(project.clone(), window, cx));
    workspace.update_in(cx, |workspace, window, cx| {
        let error = anyhow::anyhow!("unsupported");
        let view = cx.new(|cx| InvalidItemView::new(&link, true, &error, window, cx));
        workspace.add_item_to_active_pane(Box::new(view), None, true, window, cx);
    });
    cx.run_until_parked();
    let button = cx
        .debug_bounds("invalid-item-open-with-system")
        .expect("the button is shown");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();

    assert!(cx.opened_with_system().is_empty());
    assert_eq!(cx.revealed_paths(), [program]);
}

#[cfg(unix)]
#[gpui::test]
async fn a_file_link_to_a_program_is_not_handed_to_the_system(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let directory = tempfile::tempdir().expect("a temporary folder");
    let program = directory.path().join("tool.sh");
    std::fs::write(&program, "#!/bin/sh\n").expect("the program can be written");
    let program = std::fs::canonicalize(program).expect("the program is there");

    let project = Project::test(FakeFs::new(cx.executor()), [], cx).await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| Workspace::test_new(project.clone(), window, cx));
    // Nothing here can show the file, so the workspace falls back to the system.
    let link = format!("FILE://{}", program.display());
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_url_or_file(&link, None, window, cx);
    });
    cx.run_until_parked();

    assert_eq!(cx.opened_url(), None);
    assert_eq!(cx.revealed_paths(), [program]);
}
